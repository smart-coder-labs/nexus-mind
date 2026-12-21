use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
    Extension, Json,
};
use serde::Deserialize;
use rusqlite::OptionalExtension;
use std::sync::Arc;

use crate::{
    api::helpers::{require_explicit_permission, AppJson},
    config::Config,
    db::queries,
    models::types::{
        ApiError, AuthContext, AutonomousAgentConnector, AutonomousAgentDefinition,
        AutonomousAgentDelivery, AutonomousAgentDetail, AutonomousAgentEvent,
        AutonomousAgentFinding, AutonomousAgentMetrics, AutonomousAgentOrgSettings,
        AutonomousAgentRun, AutonomousAgentSchedule, AutonomousAgentTarget,
        AutonomousAgentTemplate, CreateAutonomousAgentRequest, PatchAutonomousAgentFindingRequest,
        PatchAutonomousAgentOrgSettingsRequest, PutAutonomousAgentConnectorRequest,
        PutAutonomousAgentScheduleRequest, PutAutonomousAgentTargetRequest,
        UpdateAutonomousAgentRequest,
    },
    store::sqlite::SqliteStore,
};

type ApiResult<T> = Result<T, (StatusCode, Json<ApiError>)>;

fn lock_error() -> (StatusCode, Json<ApiError>) {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        "Database lock error",
    )
}

fn error(status: StatusCode, code: &str, message: &str) -> (StatusCode, Json<ApiError>) {
    (
        status,
        Json(ApiError {
            error: message.to_string(),
            code: code.to_string(),
        }),
    )
}

fn store_error(value: anyhow::Error) -> (StatusCode, Json<ApiError>) {
    let message = value.to_string();
    let (status, code) = match message.as_str() {
        "invalid_template"
        | "invalid_name"
        | "invalid_configuration"
        | "invalid_status"
        | "invalid_schedule_kind"
        | "project_reviewer_requires_pr"
        | "schedule_expression_required"
        | "interval_too_short"
        | "invalid_timezone"
        | "invalid_daily_time"
        | "invalid_weekly_expression"
        | "unknown_recipe"
        | "invalid_org_profile"
        | "recipe_not_available_for_profile"
        | "auto_reply_not_supported"
        | "invalid_recipe_inputs"
        | "invalid_baseline"
        | "invalid_business_connector"
        | "invalid_misfire_policy"
        | "invalid_executor"
        | "invalid_agent_model"
        | "invalid_model_source"
        | "invalid_isolation"
        | "sandbox_unsupported_template"
        | "sandbox_unsupported_executor"
        | "codex_unsupported_template"
        | "codex_requires_sandbox"
        | "pi_unsupported_template"
        | "pi_requires_local"
        | "invalid_sandbox_allowed_hosts"
        | "too_many_sandbox_hosts" => (StatusCode::UNPROCESSABLE_ENTITY, message.as_str()),
        "invalid_agent_runtime" | "invalid_nexusmind_profile" | "too_many_runtime_components"
        | "runtime_config_too_large" | "invalid_or_duplicate_runtime_component"
        | "runtime_component_unsupported_for_executor" | "missing_mcp_server"
        | "invalid_mcp_transport" | "invalid_mcp_args" | "invalid_mcp_command"
        | "invalid_mcp_headers" | "invalid_mcp_url" | "unsafe_mcp_url"
        | "invalid_http_mcp_config" | "mcp_secrets_require_environment_references"
        | "runtime_executable_acknowledgement_required" | "invalid_runtime_files"
        | "unsafe_runtime_file" | "skill_requires_SKILL_md" | "extension_requires_index" | "invalid_extension_tools" | "invalid_skill_frontmatter" | "instruction_files_must_be_markdown"
        | "invalid_harness_selection" | "harness_not_found" | "harness_hash_or_status_mismatch"
        | "harness_executor_incompatible" | "approval_required" | "unsupported_harness_format"
        | "unsupported_harness_format_for_runtime" | "harness_component_not_found"
        | "duplicate_harness_component" | "harness_content_missing" | "secret_scan_failed"
        | "component_content_too_large" | "nexus_runtime_credentials_require_provider"
        | "runtime_mcp_credentials_require_sandbox_proxy" => (StatusCode::UNPROCESSABLE_ENTITY, message.as_str()),
        "invalid_connector_kind"
        | "gmail_requires_oauth"
        | "invalid_connector_url"
        | "insufficient_connector_scopes"
        | "invalid_connector"
        | "invalid_connector_secret"
        | "connector_binding_requires_new_secret" => {
            (StatusCode::UNPROCESSABLE_ENTITY, message.as_str())
        }
        "invalid_github_app_metadata"
        | "invalid_github_app_secret"
        | "invalid_slack_webhook"
        | "invalid_target_kind"
        | "invalid_target"
        | "invalid_project_scope"
        | "ambiguous_reviewer_scope"
        | "project_repository_required"
        | "repository_not_allowed"
        | "invalid_target_connector"
        | "invalid_finding_status"
        | "invalid_retention_days" => (StatusCode::UNPROCESSABLE_ENTITY, message.as_str()),
        "encryption_required" => (StatusCode::SERVICE_UNAVAILABLE, message.as_str()),
        "validation_required"
        | "agent_archived"
        | "agent_not_enabled"
        | "agent_must_be_disabled"
        | "agent_has_active_runs"
        | "run_still_active" => (StatusCode::CONFLICT, message.as_str()),
        _ if message.contains("UNIQUE constraint failed") => {
            (StatusCode::CONFLICT, "agent_name_exists")
        }
        _ => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
    };
    if status == StatusCode::INTERNAL_SERVER_ERROR {
        // Log the real cause server-side while returning a generic message to the
        // client. A masked "Database error" (e.g. a CHECK-constraint failure on an
        // unknown template_key) is otherwise undiagnosable from outside the process.
        tracing::error!(code, error = %message, "autonomous agent operation failed");
    }
    error(
        status,
        code,
        if status == StatusCode::INTERNAL_SERVER_ERROR {
            "Database error"
        } else if code == "invalid_agent_model" {
            "El modelo no es compatible con el harness o, para Codex, no tiene un precio aprobado. Elige un modelo admitido o deja selección automática."
        } else if code == "invalid_model_source" {
            "La fuente del modelo debe ser agent o factory_roles; no se cambiará de proveedor como fallback."
        } else {
            &message
        },
    )
}

fn not_found() -> (StatusCode, Json<ApiError>) {
    error(
        StatusCode::NOT_FOUND,
        "not_found",
        "Autonomous agent not found",
    )
}

fn require_project_id_permission(conn:&rusqlite::Connection,auth:&AuthContext,project_id:&str,permission:&str)->ApiResult<()> {
    let project_name:Option<String>=conn.query_row("SELECT name FROM projects WHERE org_id=?1 AND id=?2",rusqlite::params![auth.org_id,project_id],|row|row.get(0)).optional().map_err(|error|store_error(error.into()))?;
    require_explicit_permission(conn,auth,Some(&project_name.ok_or_else(not_found)?),permission)
}

fn require_definition_project_permission(conn:&rusqlite::Connection,auth:&AuthContext,definition_id:&str,permission:&str)->ApiResult<()> {
    let project_id:Option<String>=conn.query_row("SELECT json_extract(revision.config_json,'$.project_id') FROM autonomous_agent_definitions definition JOIN autonomous_agent_revisions revision ON revision.definition_id=definition.id AND revision.revision=definition.current_revision WHERE definition.org_id=?1 AND definition.id=?2",rusqlite::params![auth.org_id,definition_id],|row|row.get(0)).optional().map_err(|error|store_error(error.into()))?.flatten();
    if let Some(project_id)=project_id{require_project_id_permission(conn,auth,&project_id,permission)?;}
    Ok(())
}

fn require_run_project_permission(
    conn: &rusqlite::Connection,
    auth: &AuthContext,
    run_id: &str,
    permission: &str,
) -> ApiResult<()> {
    let project_id: Option<String> = conn.query_row(
        "SELECT json_extract(revision.config_json,'$.project_id') FROM autonomous_agent_runs run JOIN autonomous_agent_revisions revision ON revision.id=run.revision_id WHERE run.org_id=?1 AND run.id=?2",
        rusqlite::params![auth.org_id,run_id], |row|row.get(0),
    ).optional().map_err(|error|store_error(error.into()))?.flatten();
    if let Some(project_id)=project_id { require_project_id_permission(conn,auth,&project_id,permission)?; }
    Ok(())
}

fn require_finding_project_permission(
    conn: &rusqlite::Connection,
    auth: &AuthContext,
    finding_id: &str,
    permission: &str,
) -> ApiResult<()> {
    let run_id: Option<String> = conn.query_row(
        "SELECT run_id FROM autonomous_agent_findings WHERE org_id=?1 AND id=?2 AND redaction_verified=1",
        rusqlite::params![auth.org_id,finding_id], |row|row.get(0),
    ).optional().map_err(|error|store_error(error.into()))?;
    let run_id=run_id.ok_or_else(not_found)?;
    require_run_project_permission(conn,auth,&run_id,permission)
}

pub fn managed_templates() -> Vec<AutonomousAgentTemplate> {
    vec![
        AutonomousAgentTemplate {
            key: "lead_generation".into(),
            version: 1,
            name: "Lead Generation".into(),
            description: "Finds companies matching your ICP via web search and drafts personalized outreach emails for your review — it never sends anything.".into(),
            capabilities: vec![
                "web:search".into(),
                "lead:write".into(),
                "delivery:write".into(),
            ],
            default_budgets: serde_json::json!({"wall_time_seconds": 1800, "max_attempts": 1, "max_cost_usd": 10, "max_definition_concurrency": 1, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({"outputs":{"type":"array","items":["nexusmind","slack"]},"product":{"type":"string","required":true,"description":"What you sell — name plus a one-line value prop or URL"},"icp":{"type":"string","required":true,"description":"Ideal customer profile: industry, size, role, geography to target"},"count":{"type":"integer","default":10,"description":"How many leads to find per run"},"custom_instructions":{"type":"string"}}),
            workflow: vec![
                "search".into(),
                "qualify".into(),
                "draft_outreach".into(),
                "record_leads".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "qa".into(),
            version: 1,
            name: "QA".into(),
            description: "Runs bounded tests and records canonical findings.".into(),
            capabilities: vec![
                "repository:read".into(),
                "tests:run".into(),
                "finding:write".into(),
                "delivery:write".into(),
            ],
            default_budgets: serde_json::json!({"wall_time_seconds": 1800, "max_attempts": 2, "max_cost_usd": 10, "max_definition_concurrency": 1, "max_repository_concurrency": 1, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({"outputs":{"type":"array","items":["nexusmind","slack","github_issue"]},"project_id":{"type":"project_id","description":"Optional organization-scoped project for coverage history"},"repository":{"type":"owner/repo"},"github_publication_connector_id":{"type":"string","description":"Optional shared Workflow GitHub publisher; never changes the gh reviewer identity"},"server_integrations":{"github":"gh_cli","slack":"claude_mcp:slack"},"test_adapter":{"enum":["playwright","allowlisted_command"]},"test_command":{"type":"argv","shell":false}}),
            workflow: vec![
                "checkout".into(),
                "health_check".into(),
                "test".into(),
                "evaluate".into(),
                "record_findings".into(),
                "deliver".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "security_scan".into(),
            version: 1,
            name: "Security Scan".into(),
            description: "Runs SAST (Semgrep) and dependency audit (SCA, osv-scanner) over a repository checkout and records canonical findings with file+line evidence. Read-only; never modifies code.".into(),
            capabilities: vec![
                "repository:read".into(),
                "finding:write".into(),
                "delivery:write".into(),
            ],
            default_budgets: serde_json::json!({"wall_time_seconds": 1800, "max_attempts": 1, "max_cost_usd": 8, "max_definition_concurrency": 1, "max_repository_concurrency": 1, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({"outputs":{"type":"array","items":["nexusmind","slack","github_issue"]},"repository":{"type":"owner/repo","required":true},"github_auth":{"const":"server_gh_cli"},"server_integrations":{"github":"gh_cli","slack":"claude_mcp:slack"},"sast":{"ruleset":{"enum":["auto","p/ci","p/owasp-top-ten"],"default":"p/ci","description":"Semgrep ruleset; a bundled name or a checkout-relative .yml path. Default p/ci avoids the registry telemetry that auto emits"}},"sca":{"enabled":{"type":"boolean","default":true,"description":"Run the dependency audit (osv-scanner over lockfiles)"}},"custom_instructions":{"type":"string","description":"Optional triage guidance; cannot expand scope"}}),
            workflow: vec![
                "checkout".into(),
                "sast_scan".into(),
                "sca_audit".into(),
                "evaluate".into(),
                "record_findings".into(),
                "deliver".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "product_strategist".into(),
            version: 1,
            name: "Product Strategist".into(),
            description: "Studies a repository and its product docs and files improvements and new features as ready-to-build GitHub issues with acceptance criteria. Read-only; never modifies code.".into(),
            capabilities: vec![
                "repository:read".into(),
                "finding:write".into(),
                "delivery:write".into(),
            ],
            default_budgets: serde_json::json!({"wall_time_seconds": 1800, "max_attempts": 1, "max_cost_usd": 8, "max_definition_concurrency": 1, "max_repository_concurrency": 1, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({"repository":{"type":"owner/repo","required":true},"outputs":{"type":"array","items":["nexusmind","github_issue"],"default":["nexusmind","github_issue"]},"issues_per_run":{"type":"integer","default":3,"minimum":1,"maximum":10,"description":"Most issues proposed per run"},"issue_labels":{"type":"array","items":{"type":"string"},"default":["enhancement"],"description":"Labels on each filed issue; add the resolver's label (e.g. status:approved) to have it built automatically"},"focus":{"type":"string","description":"Optional area or goal to prioritize (e.g. onboarding, admin UX)"},"assign_to_resolver":{"type":"boolean","default":true,"description":"Assign each filed issue to the server gh account, which the Issue Resolver requires"},"github_auth":{"const":"server_gh_cli"},"server_integrations":{"github":"gh_cli"},"custom_instructions":{"type":"string","description":"Optional guidance; cannot expand scope"}}),
            workflow: vec![
                "checkout".into(),
                "study".into(),
                "propose".into(),
                "record_findings".into(),
                "deliver".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "error_audit".into(),
            version: 1,
            name: "Error Audit".into(),
            description: "Managed by Monitoring: reads the code of the candidate repositories to find why a runtime error happens and which repository causes it. Read-only; Monitoring opens the GitHub issue.".into(),
            capabilities: vec!["repository:read".into()],
            default_budgets: serde_json::json!({"wall_time_seconds": 1200, "max_attempts": 1, "max_cost_usd": 3, "max_definition_concurrency": 2, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({"github_owner":{"type":"string","required":true,"description":"GitHub owner whose repositories may be audited"},"monitor_source_id":{"type":"string","required":true,"description":"The Monitoring source this agent audits"}}),
            workflow: vec![
                "checkout_candidates".into(),
                "investigate".into(),
                "route".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "domain_research".into(),
            version: 1,
            name: "Domain Research".into(),
            description: "Researches the project's business domain on the web (datasets, papers, regulation, market, processes, competitors) and saves each topic once, with its sources, as project memory the other agents read. Never modifies code.".into(),
            capabilities: vec![
                "web:search".into(),
                "memory:write".into(),
            ],
            default_budgets: serde_json::json!({"wall_time_seconds": 2700, "max_attempts": 1, "max_cost_usd": 10, "max_definition_concurrency": 1, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({"domain":{"type":"string","required":true,"description":"The business to research, e.g. life and health insurance sales in Colombia"},"topics":{"type":"array","items":{"type":"string"},"description":"Optional areas to cover first (e.g. regulation, pricing, open datasets)"},"entries_per_run":{"type":"integer","default":8,"minimum":1,"maximum":15,"description":"Most topics saved per run; topics already saved are never repeated"},"custom_instructions":{"type":"string","description":"Optional guidance; cannot expand scope"}}),
            workflow: vec![
                "load_known".into(),
                "research".into(),
                "verify_sources".into(),
                "save_memories".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "ux_review".into(),
            version: 1,
            name: "UI/UX Reviewer".into(),
            description: "Logs into the live app, reviews each screen across viewports and themes against WCAG 2.2 (axe-core) and a UX/UI rubric, and files the verified problems as GitHub issues with rule, selector and screenshot. Read-only; never modifies code.".into(),
            capabilities: vec![
                "repository:read".into(),
                "finding:write".into(),
                "delivery:write".into(),
            ],
            default_budgets: serde_json::json!({"wall_time_seconds": 2700, "max_attempts": 1, "max_cost_usd": 12, "max_definition_concurrency": 1, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({"outputs":{"type":"array","items":["nexusmind","slack","github_issue"]},"repository":{"type":"owner/repo","description":"Where issues are filed; its DESIGN.md / design rules are read when present"},"github_publication_connector_id":{"type":"string","description":"Optional shared Workflow GitHub publisher"},"routes":{"type":"array","items":{"type":"string"},"description":"Paths to review (e.g. /dashboard); empty = discover from the primary navigation"},"max_pages":{"type":"integer","default":8,"minimum":1,"maximum":30},"viewports":{"type":"array","items":{"type":"string"},"default":["390x844","1440x900"]},"themes":{"type":"array","items":["light","dark"],"default":["light","dark"]},"max_findings":{"type":"integer","default":10,"minimum":1,"maximum":25,"description":"Most findings reported per run, highest impact first"},"domain_pack":{"enum":["none","saas_admin","fintech","marketplace","ecommerce","ai_chat","content"],"default":"none"},"server_integrations":{"github":"gh_cli","slack":"claude_mcp:slack"},"custom_instructions":{"type":"string","description":"Optional focus (e.g. onboarding flow); cannot expand scope"}}),
            workflow: vec![
                "login".into(),
                "inspect".into(),
                "measure".into(),
                "verify".into(),
                "record_findings".into(),
                "deliver".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "security_dast".into(),
            version: 1,
            name: "Security DAST".into(),
            description: "Runs an authorized active security scan (Nuclei) against a pre-registered web_application target and records findings with request/response evidence. Only scans allowlisted, owner-authorized environments.".into(),
            capabilities: vec![
                "scan:active".into(),
                "finding:write".into(),
                "delivery:write".into(),
            ],
            default_budgets: serde_json::json!({"wall_time_seconds": 2700, "max_attempts": 1, "max_cost_usd": 15, "requests_per_second": 20, "max_definition_concurrency": 1, "max_organization_concurrency": 2}),
            config_schema: serde_json::json!({"outputs":{"type":"array","items":["nexusmind","slack"]},"target_name":{"type":"string","description":"Optional: restrict the scan to the named web_application target; otherwise every enabled web_application target of this agent is scanned. The scan URL always comes from the registered target, never from run input"},"severity":{"type":"string","default":"medium,high,critical","description":"Comma-separated Nuclei severity filter (info,low,medium,high,critical)"},"rate_limit":{"type":"integer","default":20,"description":"Max requests per second sent to the target"},"custom_instructions":{"type":"string","description":"Optional triage guidance; cannot expand scope"}}),
            workflow: vec![
                "select_target".into(),
                "authorize_scope".into(),
                "active_scan".into(),
                "collect_evidence".into(),
                "evaluate".into(),
                "record_findings".into(),
                "deliver".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "github_issue_resolver".into(),
            version: 1,
            name: "GitHub Issue Resolver".into(),
            description: "Implements eligible issues and opens tested draft pull requests.".into(),
            capabilities: vec![
                "repository:read".into(),
                "repository:branch".into(),
                "tests:run".into(),
                "github:draft_pr".into(),
            ],
            default_budgets: serde_json::json!({"wall_time_seconds": 3600, "max_attempts": 2, "max_cost_usd": 20, "max_changed_files": 20, "max_changed_lines": 800, "max_definition_concurrency": 1, "max_repository_concurrency": 1, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({"repository":{"type":"owner/repo","required":true},"github_auth":{"const":"server_gh_cli"},"github_publication_connector_id":{"type":"string","description":"Optional shared Workflow GitHub publisher for PRs; repo scope is enforced, reviewer identity stays on gh"},"base_branch":{"type":"string","default":"main"},"context_repos":{"type":"array","items":{"type":"owner/repo"},"description":"Additional repos of the same project cloned read-only for cross-repo context"},"custom_instructions":{"type":"string","description":"Optional free-text guidance for how to approach the issue; cannot expand scope"},"labels":{"type":"array"},"excluded_paths":{"type":"array"},"limits":{"type":"object"},"review_after_deploy":{"type":"boolean","default":false,"description":"Mark opened PRs so your deploy workflow can deploy the branch and trigger the Judge to review the running preview"},"judge_agent_id":{"type":"string","description":"The Judge agent that reviews the deployed PR (required when review_after_deploy is on)"}}),
            workflow: vec![
                "eligible_issue".into(),
                "pinned_checkout".into(),
                "bounded_edit".into(),
                "verify".into(),
                "authority_recheck".into(),
                "draft_pr".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "github_pr_reviewer".into(),
            version: 1,
            name: "GitHub PR Reviewer".into(),
            description: "Reviews a pinned pull-request head without approving or merging.".into(),
            capabilities: vec![
                "repository:read".into(),
                "tests:run".into(),
                "github:review".into(),
            ],
            default_budgets: serde_json::json!({"wall_time_seconds": 1800, "max_attempts": 1, "max_cost_usd": 10, "max_changed_lines": 1200, "max_definition_concurrency": 1, "max_repository_concurrency": 1, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({"repository":{"type":"owner/repo","description":"Fixed repository; mutually exclusive with project_id"},"project_id":{"type":"string","description":"NexusMind project id; reviews only its explicitly linked, active GitHub code repositories"},"github_auth":{"const":"server_gh_cli"},"publish":{"enum":["comment_or_request_changes"]},"include_drafts":{"type":"boolean","default":false},"context_repos":{"type":"array","items":{"type":"owner/repo"},"description":"Additional repos (e.g. internal docs) cloned read-only as reference for the review"},"custom_instructions":{"type":"string","description":"Optional free-text guidance for what the review should focus on; cannot approve, merge, or publish"}}),
            workflow: vec![
                "pin_head".into(),
                "bounded_diff".into(),
                "optional_checks".into(),
                "evaluate".into(),
                "head_recheck".into(),
                "comment_or_request_changes".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "judge".into(),
            version: 1,
            name: "Judge".into(),
            description: "Verifies whether the given PRs/issues actually delivered their claim, testing only what they touch against the live application, and records findings with evidence.".into(),
            capabilities: vec![
                "repository:read".into(),
                "tests:run".into(),
                "finding:write".into(),
                "delivery:write".into(),
                "github:review".into(),
            ],
            default_budgets: serde_json::json!({"wall_time_seconds": 1800, "max_attempts": 1, "max_cost_usd": 12, "max_definition_concurrency": 1, "max_repository_concurrency": 1, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({"judge_mode":{"type":"string","enum":["auto","live","code","both"],"default":"auto","description":"How targets are verified: live (drive the deployed app with Playwright), code (review each PR diff and repository, e.g. judgment-day style), or both. auto uses live when the run has an app URL and code otherwise"},"outputs":{"type":"array","items":["nexusmind","slack"]},"repositories":{"type":"array","required":true,"items":{"type":"owner/repo"},"description":"Repos the PRs/issues may live in — read via gh to scope what each claim touches. The concrete PRs/issues are chosen per run."},"github_auth":{"const":"server_gh_cli"},"publish":{"enum":["none","comment"],"default":"none","description":"Whether to post the verdict as a GitHub comment on each target"},"trigger_workflow":{"type":"string","description":"GitHub Actions workflow name; separate several with commas and use * as a wildcard (e.g. Deploy*, GCP beta deploy). When one finishes on the default branch after a merge, the Judge runs on the merged PRs and the issues they close (needs the workflow_run webhook event)"},"slack_channel":{"type":"string","description":"Slack channel where failures are posted mentioning the people responsible; without it they get a DM"},"server_integrations":{"github":"gh_cli","slack":"claude_mcp:slack"},"custom_instructions":{"type":"string","description":"Optional guidance for what to prioritize; cannot expand scope"}}),
            workflow: vec![
                "select_pr_issue".into(),
                "scope_to_diff".into(),
                "drive_live_app".into(),
                "evaluate".into(),
                "record_findings".into(),
                "deliver".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "ai_content_manager".into(),
            version: 1,
            name: "AI Content Manager".into(),
            description: "Writes LinkedIn posts about the topics you set — tuned to your voice and audience — and illustrates each one under your brand's design system. Posts wait for your approval by default; turn on auto-publish and the agent posts them itself, within a daily cap.".into(),
            capabilities: vec!["content:write".into(), "delivery:write".into()],
            default_budgets: serde_json::json!({"wall_time_seconds": 600, "max_attempts": 1, "max_cost_usd": 4, "max_definition_concurrency": 1, "max_repository_concurrency": 1, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({
                "topics":{"type":"array","required":true,"items":{"type":"string"},"description":"Themes/areas to post about"},
                "audience":{"type":"string","required":true,"description":"Target audience / ICP the content should speak to and capture as leads"},
                "language":{"type":"string","default":"English","description":"Language to write in"},
                "tone":{"type":"string","description":"Brand voice / tone (e.g. practical, bold, friendly-expert)"},
                "cta":{"type":"string","description":"Call to action / lead magnet URL to weave in"},
                "hashtags":{"type":"array","items":{"type":"string"},"description":"Preferred hashtags (the agent may add relevant ones)"},
                "posts_per_run":{"type":"number","default":3,"description":"How many post drafts to generate per run (1-10)"},
                "destinations":{"type":"array","items":["personal","organization"],"description":"LinkedIn destinations these posts are for"},
                "auto_publish":{"type":"boolean","default":false,"description":"Publish each generated post to LinkedIn automatically, with no human approval. Off by default; a published post is public and cannot be unpublished from here."},
                "auto_publish_daily_limit":{"type":"number","default":3,"description":"Ceiling on posts auto-published per rolling 24 hours (1-10)"},
                "images":{"type":"object","description":"Post imagery","properties":{"enabled":{"type":"boolean","default":false},"per_post":{"type":"number","default":1,"description":"Images generated per post (1-4)"},"provider":{"enum":["higgsfield","cloudflare"],"default":"higgsfield","description":"Where images are generated. Chosen explicitly, never chained: two providers render the same design system differently, so mixing them would make the feed's look depend on which one answered."},"model":{"type":"string","default":"gpt_image_2","description":"Higgsfield job type (ignored for cloudflare, which uses FLUX.1 schnell). Credit cost per image varies ~6.5x between them."}}},
                "design_system":{"type":"object","required_when":"images.enabled","description":"The brand contract applied unchanged to every generated image, so the whole feed looks like one brand","properties":{"palette":{"type":"array","items":{"type":"hex colour"}},"typography":{"type":"string"},"visual_style":{"type":"string"},"imagery_rules":{"type":"string"},"avoid":{"type":"string"},"aspect_ratio":{"enum":["auto","1:1","4:3","3:4","16:9","21:9","9:16","3:2","2:3"],"default":"1:1"},"logo_url":{"type":"string","description":"Public URL of the logo, used as a visual reference on every image"}}},
                "outputs":{"type":"array","items":["nexusmind","slack"]},
                "custom_instructions":{"type":"string","description":"Optional extra guidance; cannot expand scope"}
            }),
            workflow: vec![
                "plan_topics".into(),
                "draft_posts".into(),
                "generate_images".into(),
                "record_drafts".into(),
                "deliver".into(),
                "auto_publish".into(),
            ],
        },
        AutonomousAgentTemplate {
            key: "business_automation".into(),
            version: 1,
            name: "Automatización de negocio".into(),
            description: "Runs one recipe of the guide «12 automatizaciones de IA para dueños y gerentes» (invoices, month close, lead scoring, outreach, WhatsApp FAQ, Monday report…) over read-only snapshots of the org's Gmail, WhatsApp (Kapso), Twenty CRM or DobleSaque backoffice. Everything that would leave the company becomes a pending action a person approves.".into(),
            capabilities: vec!["connector:read".into(), "finding:write".into(), "action:propose".into()],
            default_budgets: serde_json::json!({"wall_time_seconds": 900, "max_attempts": 1, "max_cost_usd": 3, "max_definition_concurrency": 1, "max_organization_concurrency": 4}),
            config_schema: serde_json::json!({
                "recipe":{"type":"string","required":true,"description":"Recipe key from GET /v1/business-automations/recipes"},
                "org_profile":{"enum":["doblesaque","smartcoderlabs","generic"],"default":"generic","description":"Adapts the recipe and the copy rules to the company"},
                "connectors":{"type":"object","description":"{connector kind: connector id} of this org"},
                "inputs":{"type":"object","description":"The recipe's inputs"},
                "baseline":{"type":"object","description":"{kpi key: number} measured before enabling"},
                "approval_required":{"const":true,"description":"Always true: outward actions wait for a person"},
                "auto_deliver_reports":{"type":"boolean","default":false,"description":"Internal reports go to the admins' Slack/email without approval (recipes 10-12)"},
                "whatsapp_auto_reply_faq":{"type":"boolean","default":false,"description":"Recipe 8 only: FAQ-only WhatsApp replies are sent without approval"},
                "knowledge_project":{"type":"string","description":"NexusMind project whose memories are the org knowledge"},
                "backoffice_tools":{"type":"array","items":{"type":"string"},"description":"Read-only DobleSaque backoffice MCP tools read before each run"},
                "instructions_extra":{"type":"string","description":"Optional guidance; cannot expand scope"}
            }),
            workflow: vec![
                "read_snapshots".into(),
                "apply_recipe".into(),
                "record_findings".into(),
                "propose_actions".into(),
                "await_approval".into(),
            ],
        },
    ]
}

pub async fn list_templates(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<Vec<AutonomousAgentTemplate>>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    Ok(Json(managed_templates()))
}

pub async fn list_definitions(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<Vec<AutonomousAgentDefinition>>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    let definitions=queries::list_autonomous_agent_definitions(&conn,&auth.org_id).map_err(store_error)?;
    Ok(Json(definitions.into_iter().filter(|definition|require_definition_project_permission(&conn,&auth,&definition.id,"autonomous_agent:read").is_ok()).collect()))
}

pub async fn get_definition(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<AutonomousAgentDetail>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    require_definition_project_permission(&conn,&auth,&id,"autonomous_agent:read")?;
    Ok(Json(
        queries::get_autonomous_agent_detail(&conn, &auth.org_id, &id)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

pub async fn create_definition(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    AppJson(req): AppJson<CreateAutonomousAgentRequest>,
) -> ApiResult<(StatusCode, Json<AutonomousAgentDetail>)> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:create")?;
    if let Some(project_id)=req.config.get("project_id").and_then(serde_json::Value::as_str){require_project_id_permission(&conn,&auth,project_id,"autonomous_agent:create")?;}
    let value =
        queries::create_autonomous_agent_definition(&conn, &auth.org_id, &auth.user_id, &req)
            .map_err(store_error)?;
    Ok((StatusCode::CREATED, Json(value)))
}

pub async fn update_definition(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
    AppJson(req): AppJson<UpdateAutonomousAgentRequest>,
) -> ApiResult<Json<AutonomousAgentDetail>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:update")?;
    require_definition_project_permission(&conn,&auth,&id,"autonomous_agent:update")?;
    if let Some(project_id)=req.config.as_ref().and_then(|config|config.get("project_id")).and_then(serde_json::Value::as_str){require_project_id_permission(&conn,&auth,project_id,"autonomous_agent:update")?;}
    Ok(Json(
        queries::update_autonomous_agent_definition(&conn, &auth.org_id, &auth.user_id, &id, &req)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

pub async fn validate_definition(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<AutonomousAgentDetail>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:enable")?;
    require_definition_project_permission(&conn,&auth,&id,"autonomous_agent:enable")?;
    Ok(Json(
        queries::validate_autonomous_agent_definition(&conn, &auth.org_id, &auth.user_id, &id)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

async fn set_status(
    store: SqliteStore,
    auth: AuthContext,
    id: String,
    status: &str,
) -> ApiResult<Json<AutonomousAgentDetail>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    let permission=if status=="archived"{"autonomous_agent:update"}else{"autonomous_agent:enable"};
    require_explicit_permission(
        &conn,
        &auth,
        None,
        if status == "archived" {
            "autonomous_agent:update"
        } else {
            "autonomous_agent:enable"
        },
    )?;
    require_definition_project_permission(&conn,&auth,&id,permission)?;
    Ok(Json(
        queries::set_autonomous_agent_status(&conn, &auth.org_id, &id, status)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

pub async fn enable_definition(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<AutonomousAgentDetail>> {
    set_status(store, auth, id, "enabled").await
}
pub async fn disable_definition(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<AutonomousAgentDetail>> {
    set_status(store, auth, id, "disabled").await
}
pub async fn archive_definition(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<AutonomousAgentDetail>> {
    set_status(store, auth, id, "archived").await
}

pub async fn get_runtime_health(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<crate::automation::runtime::RuntimeHealth>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    let value = queries::get_autonomous_runtime_health(&conn)
        .map_err(store_error)?
        .unwrap_or(crate::automation::runtime::RuntimeHealth {
            status: "unavailable".into(),
            reason_code: Some("runtime_not_checked".into()),
            claude_version: None,
            checked_at: None,
            last_success_at: None,
            last_failure_at: None,
        });
    Ok(Json(value))
}

/// Checks whether the worker's local Pi executor has a usable ChatGPT OAuth
/// identity. Only readiness metadata leaves the worker; command output is never
/// returned or persisted.
pub async fn get_pi_runtime_health(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<crate::automation::pi::PiRuntimeHealth>> {
    {
        let db = store.conn();
        let conn = db.lock().map_err(|_| lock_error())?;
        require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    }
    Ok(Json(crate::automation::pi::probe_runtime().await))
}

pub async fn check_runtime_health(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Extension(config): Extension<Arc<Config>>,
) -> ApiResult<Json<crate::automation::runtime::RuntimeHealth>> {
    {
        let db = store.conn();
        let conn = db.lock().map_err(|_| lock_error())?;
        require_explicit_permission(&conn, &auth, None, "autonomous_agent:enable")?;
    }
    let probed = crate::automation::runtime::probe_claude(&config.claude_code_bin).await;
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    queries::save_autonomous_runtime_health(&conn, &probed).map_err(store_error)?;
    Ok(Json(
        queries::get_autonomous_runtime_health(&conn)
            .map_err(store_error)?
            .unwrap_or(probed),
    ))
}

pub async fn get_org_settings(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<AutonomousAgentOrgSettings>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    Ok(Json(
        queries::get_autonomous_agent_org_settings(&conn, &auth.org_id)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

pub async fn get_metrics(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<AutonomousAgentMetrics>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    Ok(Json(
        queries::get_autonomous_agent_metrics(&conn, &auth.org_id).map_err(store_error)?,
    ))
}

pub async fn patch_org_settings(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    AppJson(req): AppJson<PatchAutonomousAgentOrgSettingsRequest>,
) -> ApiResult<Json<AutonomousAgentOrgSettings>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:enable")?;
    if req.enabled.is_some() {
        require_explicit_permission(&conn, &auth, None, "factory_policy:write")?;
    }
    Ok(Json(
        queries::patch_autonomous_agent_org_settings(
            &conn,
            &auth.org_id,
            req.enabled,
            req.retention_days,
        )
        .map_err(store_error)?
        .ok_or_else(not_found)?,
    ))
}

pub async fn get_schedule(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<AutonomousAgentSchedule>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    require_definition_project_permission(&conn,&auth,&id,"autonomous_agent:read")?;
    Ok(Json(
        queries::get_autonomous_agent_schedule(&conn, &auth.org_id, &id)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

pub async fn put_schedule(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
    AppJson(req): AppJson<PutAutonomousAgentScheduleRequest>,
) -> ApiResult<Json<AutonomousAgentSchedule>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:update")?;
    require_definition_project_permission(&conn,&auth,&id,"autonomous_agent:update")?;
    Ok(Json(
        queries::put_autonomous_agent_schedule(&conn, &auth.org_id, &id, &req)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

#[derive(Deserialize)]
pub struct RunTargetInput {
    repository: String,
    #[serde(rename = "type")]
    kind: String,
    number: u64,
}

#[derive(Deserialize)]
pub struct ResolverIssueInput {
    repository: String,
    number: u64,
}

#[derive(Deserialize, Default)]
pub struct RunNowRequest {
    #[serde(default)]
    targets: Vec<RunTargetInput>,
    /// Judge only: the live app URL to verify against for THIS run (e.g. a PR
    /// preview deployment). Overrides the agent's fixed target URL; credentials
    /// still come from the configured target connector.
    #[serde(default)]
    app_base_url: Option<String>,
    /// Issue-resolver only: resolve ONE specific thing this run (from a
    /// "Resolve with agent" action). `finding` carries the QA finding content;
    /// `issue` (optional) links the existing GitHub issue to close.
    #[serde(default)]
    finding: Option<serde_json::Value>,
    /// The NexusMind finding id being resolved, so a successful run marks it
    /// `resolved` (covers the content-only case with no linked GitHub issue).
    #[serde(default)]
    finding_id: Option<String>,
    #[serde(default)]
    issue: Option<ResolverIssueInput>,
}

pub async fn run_now(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
    body: Option<Json<RunNowRequest>>,
) -> ApiResult<(StatusCode, Json<AutonomousAgentRun>)> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:run")?;
    let definition = queries::get_autonomous_agent_definition(&conn, &auth.org_id, &id)
        .map_err(store_error)?
        .ok_or_else(not_found)?;
    if let Some(revision)=queries::get_autonomous_agent_revision(&conn,&id,definition.current_revision).map_err(store_error)? {
        if let Some(project_id)=revision.config.get("project_id").and_then(|value|value.as_str()) {
            let project_name: Option<String>=conn.query_row("SELECT name FROM projects WHERE org_id=?1 AND id=?2",rusqlite::params![auth.org_id,project_id],|row|row.get(0)).optional().map_err(|error|store_error(error.into()))?;
            let project_name=project_name.ok_or_else(not_found)?;
            require_explicit_permission(&conn,&auth,Some(&project_name),"autonomous_agent:run")?;
        }
    }
    // The Judge template picks its PR/issue targets at run time (not at creation),
    // scoped to the repositories configured on the agent. Other templates ignore
    // run inputs and behave exactly as before.
    let body = body.map(|Json(value)| value);
    let input = if definition.template_key == "judge" {
        let targets: &[RunTargetInput] = body.as_ref().map(|b| b.targets.as_slice()).unwrap_or(&[]);
        if targets.is_empty() {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "judge_targets_required",
                "Provide at least one PR or issue to judge.",
            ));
        }
        let revision =
            queries::get_autonomous_agent_revision(&conn, &id, definition.current_revision)
                .map_err(store_error)?
                .ok_or_else(not_found)?;
        let allowed = crate::db::autonomous_scope::judge_repositories(
            &conn,
            &auth.org_id,
            &id,
            &revision.config,
        )
        .map_err(store_error)?;
        let mut resolved = Vec::new();
        for target in targets {
            if !allowed.iter().any(|repo| repo.eq_ignore_ascii_case(&target.repository)) {
                return Err(error(
                    StatusCode::BAD_REQUEST,
                    "repository_not_allowed",
                    "A target repository is not in the agent's configured or project repositories.",
                ));
            }
            if !matches!(target.kind.as_str(), "pr" | "issue") || target.number == 0 {
                return Err(error(
                    StatusCode::BAD_REQUEST,
                    "invalid_target",
                    "Each target needs type pr|issue and a positive number.",
                ));
            }
            resolved.push(serde_json::json!({
                "repository": target.repository,
                "type": target.kind,
                "number": target.number,
            }));
        }
        let mut input_obj = serde_json::Map::new();
        input_obj.insert("judge_targets".into(), serde_json::json!(resolved));
        if let Some(url) = body
            .as_ref()
            .and_then(|b| b.app_base_url.as_deref())
            .map(str::trim)
            .filter(|url| !url.is_empty())
        {
            input_obj.insert("app_base_url".into(), serde_json::json!(url));
        }
        Some(serde_json::Value::Object(input_obj))
    } else if definition.template_key == "github_issue_resolver"
        && (body.as_ref().and_then(|b| b.finding.as_ref()).is_some()
            || body.as_ref().and_then(|b| b.issue.as_ref()).is_some())
    {
        // "Resolve with agent" from a finding: resolve exactly ONE thing this run
        // (explicit → single-issue path, bypassing the assignee/label gates the
        // autonomous fanout uses). Links the GitHub issue when one exists.
        let issue = body.as_ref().and_then(|b| b.issue.as_ref());
        let revision =
            queries::get_autonomous_agent_revision(&conn, &id, definition.current_revision)
                .map_err(store_error)?
                .ok_or_else(not_found)?;
        let repository = issue.map(|value| value.repository.clone()).or_else(|| {
            revision
                .config
                .get("repository")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        });
        let Some(repository) = repository else {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "repository_required",
                "No repository is set on this resolver and none was provided.",
            ));
        };
        let mut trigger = serde_json::json!({
            "explicit": true,
            "kind": "github_issue",
            "repository": repository,
        });
        if let Some(issue) = issue {
            trigger["number"] = serde_json::json!(issue.number);
        }
        if let Some(finding) = body.as_ref().and_then(|b| b.finding.clone()) {
            trigger["finding"] = finding;
        }
        if let Some(finding_id) = body.as_ref().and_then(|b| b.finding_id.clone()) {
            trigger["finding_id"] = serde_json::json!(finding_id);
        }
        Some(serde_json::json!({ "trigger": trigger }))
    } else if definition.template_key == "github_pr_reviewer" {
        let revision = queries::get_autonomous_agent_revision(&conn, &id, definition.current_revision)
            .map_err(store_error)?.ok_or_else(not_found)?;
        let targets = body.as_ref().map(|body| body.targets.as_slice()).unwrap_or_default();
        if targets.len() > 1 || (targets.is_empty() && revision.config.get("project_id").is_some()) {
            return Err(error(StatusCode::BAD_REQUEST, "review_target_required", "Choose one PR and its repository for this project reviewer."));
        }
        if let Some(target) = targets.first() {
            if target.kind != "pr" || target.number == 0 {
                return Err(error(StatusCode::BAD_REQUEST, "invalid_target", "Choose a PR with a positive number."));
            }
            crate::db::autonomous_scope::authorize_review(&conn, &auth.org_id, &revision.config, &target.repository).map_err(store_error)?;
        }
        // The PR to review is chosen per run, bounded to the current project/repo scope.
        targets.first().map(|target| {
            serde_json::json!({
                "trigger": {
                    "kind": "github_pr",
                    "repository": target.repository,
                    "number": target.number,
                }
            })
        })
    } else {
        None
    };
    let occurrence = format!("manual:{}", uuid::Uuid::new_v4());
    let run = queries::enqueue_autonomous_agent_run_as(
        &conn,
        &auth.org_id,
        &id,
        "manual",
        &occurrence,
        None,
        input.as_ref(),
        Some(&auth.user_id),
    )
    .map_err(store_error)?
    .ok_or_else(not_found)?;
    Ok((StatusCode::ACCEPTED, Json(run)))
}

/// Public, unauthenticated evidence redirect: `/evidence/{run_id}/{name}` 302s to a
/// freshly presigned R2 GET URL for that run's screenshot. Stored finding URLs were
/// time-limited presigned links that expired after 7 days (SigV4's hard limit), so
/// old evidence images broke; this stable path re-signs on every request, so the
/// admin and GitHub-embedded images never rot. `run_id`+`name` are opaque, and the
/// object key is derived server-side from the run's org, so it cannot be used to
/// read arbitrary objects.
pub async fn get_evidence(
    State(store): State<SqliteStore>,
    Path((run_id, name)): Path<(String, String)>,
) -> Response {
    // Reject anything that could escape the run's evidence prefix.
    if name.is_empty() || name.len() > 256 || name.contains('/') || name.contains("..") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(cfg) = crate::automation::r2::R2Config::from_env() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let org_id: Option<String> = {
        let db = store.conn();
        let Ok(conn) = db.lock() else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        conn.query_row(
            "SELECT org_id FROM autonomous_agent_runs WHERE id=?1",
            [&run_id],
            |row| row.get::<_, String>(0),
        )
        .ok()
    };
    let Some(org_id) = org_id else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let key = format!("qa-evidence/{org_id}/{run_id}/{name}");
    let url = crate::automation::r2::object_url(&cfg, &key, 3600);
    Redirect::temporary(&url).into_response()
}

/// Continue an incomplete run: enqueue a fresh run that resumes the prior run's
/// pushed WIP work (the resolver fanout reads `continue_from_run_id` and picks up
/// each `nexusmind/wip-<prev>-<issue>` branch).
pub async fn continue_run(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(run_id): Path<String>,
) -> ApiResult<(StatusCode, Json<AutonomousAgentRun>)> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:run")?;
    require_run_project_permission(&conn,&auth,&run_id,"autonomous_agent:run")?;
    let prev = queries::get_autonomous_agent_run(&conn, &auth.org_id, &run_id)
        .map_err(store_error)?
        .ok_or_else(not_found)?;
    if !matches!(
        prev.status.as_str(),
        "budget_exhausted" | "partial" | "blocked_policy" | "failed" | "cancelled"
    ) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "run_not_resumable",
            "Only an incomplete run can be continued.",
        ));
    }
    let occurrence = format!("continue:{run_id}:{}", uuid::Uuid::new_v4());
    let input = queries::autonomous_continue_input(&conn, &auth.org_id, &run_id).map_err(store_error)?;
    let run = queries::enqueue_autonomous_agent_run_as(
        &conn,
        &auth.org_id,
        &prev.definition_id,
        "manual",
        &occurrence,
        None,
        Some(&input),
        Some(&auth.user_id),
    )
    .map_err(store_error)?
    .ok_or_else(not_found)?;
    Ok((StatusCode::ACCEPTED, Json(run)))
}

#[derive(Deserialize)]
pub struct RunFilters {
    definition_id: Option<String>,
}

pub async fn list_runs(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Query(filters): Query<RunFilters>,
) -> ApiResult<Json<Vec<AutonomousAgentRun>>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    let runs=queries::list_autonomous_agent_runs(&conn,&auth.org_id,filters.definition_id.as_deref()).map_err(store_error)?;
    Ok(Json(runs.into_iter().filter(|run|require_run_project_permission(&conn,&auth,&run.id,"autonomous_agent:read").is_ok()).collect()))
}

pub async fn get_run(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<AutonomousAgentRun>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    require_run_project_permission(&conn,&auth,&id,"autonomous_agent:read")?;
    Ok(Json(
        queries::get_autonomous_agent_run(&conn, &auth.org_id, &id)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

#[derive(Deserialize, Default)]
pub struct QACoverageQuery {
    pub project_id: Option<String>,
    pub application: Option<String>,
    pub environment: Option<String>,
    pub cursor: Option<String>,
    pub plan_cursor: Option<String>,
    pub checkpoint_cursor: Option<String>,
    pub inventory_cursor: Option<String>,
    pub limit: Option<u32>,
}

/// Retained outcomes are readable without the source run, but always within authorized scope.
#[derive(Deserialize)]
pub struct PutQaRepositoryGrant {
    repository: String,
    can_read: bool,
    can_publish: bool,
}

fn require_org_admin(auth: &AuthContext) -> ApiResult<()> {
    if auth.role.is_admin() { Ok(()) } else { Err(error(StatusCode::FORBIDDEN, "org_admin_required", "Only an organization admin may manage QA repository grants.")) }
}

pub async fn list_qa_repository_grants(
    State(store): State<SqliteStore>, Extension(auth): Extension<AuthContext>, Path(project_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let db = store.conn(); let conn = db.lock().map_err(|_| lock_error())?;
    require_project_id_permission(&conn,&auth,&project_id,"autonomous_agent:read")?;
    let candidates = crate::db::qa_coverage::linked_repositories(&conn,&auth.org_id,&project_id).map_err(store_error)?;
    let grants = crate::db::qa_coverage::list_repository_grants(&conn,&auth.org_id,&project_id).map_err(store_error)?;
    let grants=grants.into_iter().map(|grant|serde_json::json!({"repository":grant.repository,"can_read":grant.can_read,"can_publish":grant.can_publish})).collect::<Vec<_>>();
    Ok(Json(serde_json::json!({"candidates":candidates,"grants":grants})))
}

pub async fn put_qa_repository_grant(
    State(store): State<SqliteStore>, Extension(auth): Extension<AuthContext>, Path(project_id): Path<String>, AppJson(req): AppJson<PutQaRepositoryGrant>,
) -> ApiResult<Json<serde_json::Value>> {
    require_org_admin(&auth)?;
    crate::automation::connectors::validate_repository(&req.repository).map_err(|_| error(StatusCode::BAD_REQUEST,"invalid_repository","Use owner/repository format."))?;
    if !req.can_read || (req.can_publish && !req.can_read) { return Err(error(StatusCode::BAD_REQUEST,"invalid_capability","Publishing requires explicit read access.")); }
    let token = crate::automation::worker::server_github_token().await.map_err(|_| error(StatusCode::CONFLICT,"github_capability_unknown","GitHub capability could not be verified; no grant was saved."))?;
    let access = crate::automation::connectors::get_github_repository(&token,&req.repository).await.map_err(|_| error(StatusCode::CONFLICT,"github_capability_unknown","GitHub repository access could not be verified; no grant was saved."))?;
    let permissions = access.get("permissions").and_then(serde_json::Value::as_object);
    let can_read = permissions.and_then(|p|p.get("pull")).and_then(serde_json::Value::as_bool).unwrap_or(false);
    let can_publish = permissions.is_some_and(|p| ["push","maintain","admin"].iter().any(|k|p.get(*k).and_then(serde_json::Value::as_bool)==Some(true)));
    if !can_read || !req.can_read || (req.can_publish && !can_publish) { return Err(error(StatusCode::FORBIDDEN,"github_capability_insufficient","The current GitHub credential does not have the requested repository capability.")); }
    let identity = crate::automation::worker::server_github_identity().await.map_err(|_| error(StatusCode::CONFLICT,"github_capability_unknown","GitHub credential identity could not be verified."))?;
    let db=store.conn(); let conn=db.lock().map_err(|_|lock_error())?;
    let project: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE org_id=?1 AND id=?2)", [&auth.org_id,&project_id], |r|r.get(0)).map_err(|error| store_error(error.into()))?;
    if !project { return Err(not_found()); }
    crate::db::qa_coverage::set_repository_grant(&conn,&auth.org_id,&project_id,&req.repository,req.can_read,req.can_publish,&identity,&auth.user_id).map_err(store_error)?;
    Ok(Json(serde_json::json!({"repository":req.repository,"can_read":req.can_read,"can_publish":req.can_publish,"credential_identity":identity})))
}

pub async fn delete_qa_repository_grant(
    State(store): State<SqliteStore>, Extension(auth): Extension<AuthContext>, Path((project_id, repository)): Path<(String,String)>,
) -> ApiResult<StatusCode> {
    require_org_admin(&auth)?;
    let db=store.conn(); let conn=db.lock().map_err(|_|lock_error())?;
    let project: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE org_id=?1 AND id=?2)", [&auth.org_id,&project_id], |r|r.get(0)).map_err(|error| store_error(error.into()))?;
    if !project { return Err(not_found()); }
    crate::db::qa_coverage::revoke_repository_grant(&conn,&auth.org_id,&project_id,&repository).map_err(store_error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_agent_qa_coverage(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
    Query(query): Query<QACoverageQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    if let Some(project_id) = query.project_id.as_deref() {
        let project_name: Option<String> = conn.query_row("SELECT name FROM projects WHERE org_id=?1 AND id=?2", [&auth.org_id, project_id], |row| row.get(0)).optional().map_err(|error| store_error(error.into()))?;
        let project_name = project_name.ok_or_else(not_found)?;
        require_explicit_permission(&conn, &auth, Some(&project_name), "autonomous_agent:read")?;
    }
    let (scenarios, next_cursor) = crate::db::qa_coverage::list_for_agent_page(&conn, &auth.org_id, &id, query.project_id.as_deref(), query.application.as_deref(), query.environment.as_deref(), query.cursor.as_deref(), query.limit.unwrap_or(50)).map_err(store_error)?;
    let (plans,next_plan_cursor)=crate::db::qa_coverage::list_plans_for_agent_page(&conn,&auth.org_id,&id,query.project_id.as_deref(),query.application.as_deref(),query.environment.as_deref(),query.plan_cursor.as_deref(),query.limit.unwrap_or(50)).map_err(store_error)?;
    let (inventory,next_inventory_cursor)=crate::db::qa_coverage::list_inventory_for_agent_page(&conn,&auth.org_id,&id,query.project_id.as_deref(),query.application.as_deref(),query.environment.as_deref(),query.inventory_cursor.as_deref(),query.limit.unwrap_or(50)).map_err(store_error)?;
    let inventory_summary=crate::db::qa_coverage::inventory_summary_for_agent_scope(&conn,&auth.org_id,&id,query.project_id.as_deref(),query.application.as_deref(),query.environment.as_deref()).map_err(store_error)?;
    let (checkpoints,next_checkpoint_cursor)=crate::db::qa_coverage::list_checkpoints_for_agent_page(&conn,&auth.org_id,&id,query.project_id.as_deref(),query.application.as_deref(),query.environment.as_deref(),query.checkpoint_cursor.as_deref(),query.limit.unwrap_or(50)).map_err(store_error)?;
    Ok(Json(serde_json::json!({"scenarios":scenarios,"checkpoints":checkpoints,"plans":plans,"inventory":inventory,"inventory_summary":inventory_summary,"next_cursor":next_cursor,"next_plan_cursor":next_plan_cursor,"next_checkpoint_cursor":next_checkpoint_cursor,"next_inventory_cursor":next_inventory_cursor})))
}

/// Durable QA scenario outcomes for a run.
pub async fn list_run_qa_coverage(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    require_run_project_permission(&conn,&auth,&id,"autonomous_agent:read")?;
    queries::get_autonomous_agent_run(&conn, &auth.org_id, &id)
        .map_err(store_error)?.ok_or_else(not_found)?;
    let scenarios = crate::db::qa_coverage::list_for_run(&conn, &auth.org_id, &id).map_err(store_error)?;
    let plans=crate::db::qa_coverage::list_plans_for_run(&conn,&auth.org_id,&id).map_err(store_error)?;
    Ok(Json(serde_json::json!({"scenarios": scenarios,"plans":plans})))
}

/// The verification reports of a run (F1 gate), newest first.
pub async fn list_run_verification_reports(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    require_run_project_permission(&conn,&auth,&id,"autonomous_agent:read")?;
    // 404 for a run of another org, as get_run does.
    queries::get_autonomous_agent_run(&conn, &auth.org_id, &id)
        .map_err(store_error)?
        .ok_or_else(not_found)?;
    let reports = crate::db::factory_queries::list_verification_reports(&conn, &auth.org_id, &id)
        .map_err(store_error)?;
    Ok(Json(serde_json::json!({ "reports": reports })))
}

pub async fn cancel_run(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<AutonomousAgentRun>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:cancel")?;
    require_run_project_permission(&conn,&auth,&id,"autonomous_agent:cancel")?;
    Ok(Json(
        queries::cancel_autonomous_agent_run(&conn, &auth.org_id, &id)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

pub async fn archive_run(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<AutonomousAgentRun>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:update")?;
    require_run_project_permission(&conn,&auth,&id,"autonomous_agent:update")?;
    Ok(Json(
        queries::set_autonomous_agent_run_archived(&conn, &auth.org_id, &id, true)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

pub async fn unarchive_run(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<AutonomousAgentRun>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:update")?;
    require_run_project_permission(&conn,&auth,&id,"autonomous_agent:update")?;
    Ok(Json(
        queries::set_autonomous_agent_run_archived(&conn, &auth.org_id, &id, false)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

pub async fn archive_all_runs(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<serde_json::Value>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:update")?;
    let mut archived=0usize;
    for run in queries::list_autonomous_agent_runs(&conn,&auth.org_id,None).map_err(store_error)? {
        if require_run_project_permission(&conn,&auth,&run.id,"autonomous_agent:update").is_ok()
            && queries::set_autonomous_agent_run_archived(&conn,&auth.org_id,&run.id,true).map_err(store_error)?.is_some(){archived+=1;}
    }
    Ok(Json(serde_json::json!({ "archived": archived })))
}

pub async fn list_run_events(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<AutonomousAgentEvent>>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    require_run_project_permission(&conn,&auth,&id,"autonomous_agent:read")?;
    if queries::get_autonomous_agent_run(&conn, &auth.org_id, &id)
        .map_err(store_error)?
        .is_none()
    {
        return Err(not_found());
    }
    Ok(Json(
        queries::list_autonomous_agent_events(&conn, &auth.org_id, &id).map_err(store_error)?,
    ))
}

#[derive(serde::Deserialize)]
pub struct TranscriptQuery {
    /// Return turns with sequence strictly greater than this (0 = from start).
    #[serde(default)]
    pub after: i64,
    /// Max turns to return in this page (clamped server-side).
    pub limit: Option<i64>,
}

/// Full turn-by-turn transcript of a run's Claude conversation, paginated by
/// sequence so the UI can poll incrementally while the run streams.
pub async fn list_run_transcript(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
    Query(query): Query<TranscriptQuery>,
) -> ApiResult<Json<Vec<AutonomousAgentEvent>>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    require_run_project_permission(&conn,&auth,&id,"autonomous_agent:read")?;
    if queries::get_autonomous_agent_run(&conn, &auth.org_id, &id)
        .map_err(store_error)?
        .is_none()
    {
        return Err(not_found());
    }
    let limit = query.limit.unwrap_or(2000).clamp(1, 5000);
    Ok(Json(
        queries::list_autonomous_agent_transcript(
            &conn,
            &auth.org_id,
            &id,
            query.after.max(0),
            limit,
        )
        .map_err(store_error)?,
    ))
}

pub async fn list_findings(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<Vec<AutonomousAgentFinding>>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    let findings=queries::list_autonomous_agent_findings(&conn,&auth.org_id).map_err(store_error)?;
    Ok(Json(findings.into_iter().filter(|finding|require_run_project_permission(&conn,&auth,&finding.run_id,"autonomous_agent:read").is_ok()).collect()))
}

pub async fn list_finding_issue_repositories(
    State(store):State<SqliteStore>,Extension(auth):Extension<AuthContext>,Path(id):Path<String>,
)->ApiResult<Json<Vec<String>>>{
    let (run_id,revision_id,config)= {
        let db=store.conn();let conn=db.lock().map_err(|_|lock_error())?;
        require_explicit_permission(&conn,&auth,None,"autonomous_agent:run")?;
        require_finding_project_permission(&conn,&auth,&id,"autonomous_agent:run")?;
        let finding=queries::get_autonomous_agent_finding(&conn,&auth.org_id,&id).map_err(store_error)?.ok_or_else(not_found)?;
        let run_id=finding.run_id.clone();
        let origin:Option<(String,String)>=conn.query_row("SELECT revision.id,revision.config_json FROM autonomous_agent_runs run JOIN autonomous_agent_revisions revision ON revision.id=run.revision_id WHERE run.org_id=?1 AND run.id=?2",rusqlite::params![auth.org_id,run_id],|row|Ok((row.get(0)?,row.get(1)?))).optional().map_err(|error|store_error(error.into()))?;
        let (revision,raw_config)=origin.ok_or_else(not_found)?;
        let config:serde_json::Value=serde_json::from_str(&raw_config).map_err(|error|store_error(error.into()))?;
        (run_id,revision,config)
    };
    let Some(project)=config.get("project_id").and_then(|value|value.as_str()) else {return Ok(Json(Vec::new()))};
    let grants={let db=store.conn();let conn=db.lock().map_err(|_|lock_error())?;crate::db::qa_coverage::snapshot_repositories(&conn,&auth.org_id,project,&run_id,true).map_err(store_error)?};
    let token=crate::automation::worker::server_gh_token().await.map_err(|_|error(StatusCode::SERVICE_UNAVAILABLE,"github_unavailable","Could not verify repository access."))?;
    let mut authorized=Vec::new();
    for grant in grants {
        if crate::automation::worker::validate_project_qa_repository(&store,&auth.org_id,project,&run_id,&revision_id,&grant.repository,&token,true).await.is_ok(){authorized.push(grant.repository);}
    }
    Ok(Json(authorized))
}

pub async fn patch_finding(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
    AppJson(req): AppJson<PatchAutonomousAgentFindingRequest>,
) -> ApiResult<Json<AutonomousAgentFinding>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:update")?;
    require_finding_project_permission(&conn,&auth,&id,"autonomous_agent:update")?;
    Ok(Json(
        queries::patch_autonomous_agent_finding(&conn, &auth.org_id, &id, &req.status)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

#[derive(Deserialize, Default)]
pub struct CreateFindingIssueRequest {
    /// Optional override; defaults to the owning agent's configured repository.
    #[serde(default)]
    repository: Option<String>,
}

/// "Create issue" action: file a GitHub issue for a finding the agent did not
/// file itself. The target repository defaults to the agent's config.
pub async fn create_finding_issue(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
    body: Option<Json<CreateFindingIssueRequest>>,
) -> ApiResult<Json<serde_json::Value>> {
    {
        let db = store.conn();
        let conn = db.lock().map_err(|_| lock_error())?;
        require_explicit_permission(&conn, &auth, None, "autonomous_agent:run")?;
        require_finding_project_permission(&conn,&auth,&id,"autonomous_agent:run")?;
    }
    let repository = body.and_then(|Json(value)| value.repository);
    let issue =
        crate::automation::worker::create_issue_for_finding(&store, &auth.org_id, &id, repository)
            .await
            .map_err(|err| {
                let message = err.to_string();
                if message.contains("finding_not_found") {
                    not_found()
                } else if message.contains("project_repository_authorization_missing") || message.contains("project_repository_snapshot_required") || message.contains("repository_must_match_finding_origin") {
                    error(StatusCode::CONFLICT, "project_repository_authorization_missing", "This project-scoped finding has no authorized repository snapshot; manual publication is disabled.")
                } else if message.contains("repository_required") {
                    error(
                        StatusCode::BAD_REQUEST,
                        "repository_required",
                        "This agent has no repository configured; provide one to file the issue.",
                    )
                } else {
                    error(StatusCode::BAD_GATEWAY, "github_issue_failed", &message)
                }
            })?;
    Ok(Json(issue))
}

pub async fn archive_all_findings(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<serde_json::Value>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:update")?;
    for finding in queries::list_autonomous_agent_findings(&conn,&auth.org_id).map_err(store_error)? {
        require_run_project_permission(&conn,&auth,&finding.run_id,"autonomous_agent:update")?;
    }
    let archived =
        queries::archive_all_autonomous_agent_findings(&conn, &auth.org_id).map_err(store_error)?;
    Ok(Json(serde_json::json!({ "archived": archived })))
}

// ── LinkedIn (AI Content Manager) ────────────────────────────────────────────

fn normalize_destination(value: Option<&str>) -> String {
    match value.map(str::trim) {
        Some("organization") => "organization".to_string(),
        _ => "personal".to_string(),
    }
}

/// Upload a brand asset (today: the design system's logo) and return its URL.
///
/// The image generator takes references as files it can fetch, and a logo
/// normally lives on the designer's laptop rather than on a public URL, so the
/// wizard needs somewhere to put it. R2 already backs the agents' other media, so
/// the asset lands beside it rather than introducing new storage.
///
/// The returned URL goes straight into `design_system.logo_url`, which validation
/// requires to be http(s) — so this endpoint returning a URL is what makes the
/// upload and the paste-a-link path interchangeable.
pub async fn upload_brand_asset(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    mut multipart: axum::extract::Multipart,
) -> ApiResult<Json<serde_json::Value>> {
    {
        let db = store.conn();
        let conn = db.lock().map_err(|_| lock_error())?;
        require_explicit_permission(&conn, &auth, None, "autonomous_agent:create")?;
    }
    // Well under R2's limits and far above any real logo: the ceiling exists so a
    // large upload cannot be used to fill the bucket.
    const MAX_ASSET_BYTES: usize = 4 * 1024 * 1024;
    let allowed: [(&str, &str); 4] = [
        ("image/png", "png"),
        ("image/jpeg", "jpg"),
        ("image/webp", "webp"),
        ("image/svg+xml", "svg"),
    ];

    let mut found: Option<(Vec<u8>, String, String)> = None;
    while let Some(field) = multipart.next_field().await.map_err(|source| {
        error(
            StatusCode::BAD_REQUEST,
            "invalid_upload",
            &source.to_string(),
        )
    })? {
        if field.name() != Some("file") {
            continue;
        }
        let content_type = field
            .content_type()
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let Some((mime, extension)) = allowed
            .iter()
            .find(|(mime, _)| *mime == content_type)
            .copied()
        else {
            return Err(error(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_image_type",
                "Upload a PNG, JPEG, WebP or SVG image.",
            ));
        };
        let bytes = field.bytes().await.map_err(|_| {
            error(
                StatusCode::BAD_REQUEST,
                "invalid_upload",
                "Could not read the uploaded file.",
            )
        })?;
        if bytes.is_empty() || bytes.len() > MAX_ASSET_BYTES {
            return Err(error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "image_too_large",
                "The image must be between 1 byte and 4 MB.",
            ));
        }
        found = Some((bytes.to_vec(), mime.to_string(), extension.to_string()));
        break;
    }
    let Some((bytes, mime, extension)) = found else {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "file_required",
            "Attach the image as the `file` field.",
        ));
    };
    let Some(cfg) = crate::automation::r2::R2Config::from_env() else {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "object_storage_not_configured",
            "Object storage is not configured on this server; paste a public image URL instead.",
        ));
    };
    // Without a permanent public base, the only URL we could hand back is a
    // presigned one, and SigV4 caps those at seven days. A logo is stored in the
    // agent's config and fetched on every run from then on, so that URL would
    // quietly stop resolving and the images would silently lose the brand mark.
    // Better to refuse than to hand over a link with a hidden expiry date.
    if cfg.public_base_url.is_none() {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "public_asset_url_unavailable",
            "This server has no public object-storage base URL (R2_PUBLIC_BASE_URL), so an uploaded logo would stop resolving after seven days. Paste a public image URL instead, or ask an operator to configure one.",
        ));
    }
    let key = format!(
        "brand-assets/{}/{}.{extension}",
        auth.org_id,
        uuid::Uuid::new_v4()
    );
    let stored = crate::automation::r2::put_object(&cfg, &key, &bytes, &mime)
        .await
        .map_err(|source| {
            error(
                StatusCode::BAD_GATEWAY,
                "upload_failed",
                &source.to_string(),
            )
        })?;
    // A permanent public base is guaranteed above, so this returns a stable URL
    // and the expiry argument is never used.
    let url = crate::automation::r2::object_url(
        &cfg,
        &stored,
        crate::automation::r2::MAX_PRESIGN_EXPIRY_SECS,
    );
    Ok(Json(serde_json::json!({ "url": url })))
}

fn linkedin_error(err: anyhow::Error) -> (StatusCode, Json<ApiError>) {
    let message = err.to_string();
    if message.contains("linkedin_not_configured")
        || message.contains("public_api_base_url_missing")
    {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "linkedin_not_configured",
            "LinkedIn is not configured on this server (LINKEDIN_CLIENT_ID/SECRET + PUBLIC_API_BASE_URL).",
        )
    } else if message.contains("finding_not_found") {
        not_found()
    } else {
        error(StatusCode::BAD_GATEWAY, "linkedin_error", &message)
    }
}

#[derive(Deserialize)]
pub struct LinkedinAuthorizeQuery {
    #[serde(default)]
    destination: Option<String>,
}

/// Start the LinkedIn OAuth flow: returns the authorization URL the admin opens
/// in a new tab. The signed `state` carries the org/user/destination so the
/// unauthenticated callback can complete without a session.
pub async fn linkedin_authorize(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Query(query): Query<LinkedinAuthorizeQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    {
        let db = store.conn();
        let conn = db.lock().map_err(|_| lock_error())?;
        require_explicit_permission(&conn, &auth, None, "autonomous_agent:update")?;
    }
    let destination = normalize_destination(query.destination.as_deref());
    let app = crate::automation::linkedin::app_from_env().map_err(linkedin_error)?;
    let state_payload = serde_json::json!({
        "org_id": auth.org_id,
        "user_id": auth.user_id,
        "destination": destination,
    })
    .to_string();
    let state = crate::crypto::encrypt(&state_payload).ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "encryption_required",
            "Encryption key not configured.",
        )
    })?;
    let url = crate::automation::linkedin::authorize_url(
        &app,
        crate::automation::linkedin::scopes_for(&destination),
        &state,
    )
    .map_err(linkedin_error)?;
    Ok(Json(serde_json::json!({ "url": url })))
}

#[derive(Deserialize)]
pub struct LinkedinCallbackQuery {
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

/// OAuth redirect target (unauthenticated — LinkedIn calls it directly). Verifies
/// the signed state, exchanges the code, resolves the author URN, and stores the
/// encrypted token. Renders a small self-close page.
pub async fn linkedin_callback(
    State(store): State<SqliteStore>,
    Query(query): Query<LinkedinCallbackQuery>,
) -> axum::response::Html<String> {
    fn page(ok: bool, message: &str) -> axum::response::Html<String> {
        axum::response::Html(format!(
            "<!doctype html><meta charset=utf-8><title>LinkedIn</title><body style=\"font-family:system-ui;background:#0b0b0d;color:#e6e6e6;display:grid;place-items:center;height:100vh;margin:0\"><div style=\"text-align:center;max-width:30rem;padding:2rem\"><h2 style=\"margin:0 0 .5rem\">{}</h2><p style=\"color:#9aa0a6\">{}</p><p style=\"color:#6b7178;font-size:.85rem;margin-top:1rem\">You can close this tab.</p></div></body>",
            if ok { "✅ LinkedIn connected" } else { "⚠️ Connection failed" },
            message
        ))
    }
    if let Some(err) = query.error {
        return page(
            false,
            &format!("{err}: {}", query.error_description.unwrap_or_default()),
        );
    }
    let (Some(code), Some(state)) = (query.code, query.state) else {
        return page(false, "Missing authorization code.");
    };
    let Some(plain) = crate::crypto::decrypt(&state) else {
        return page(false, "Invalid or tampered state.");
    };
    let Ok(payload) = serde_json::from_str::<serde_json::Value>(&plain) else {
        return page(false, "Invalid state payload.");
    };
    let org_id = payload.get("org_id").and_then(|v| v.as_str()).unwrap_or("");
    let user_id = payload
        .get("user_id")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let destination = payload
        .get("destination")
        .and_then(|v| v.as_str())
        .unwrap_or("personal");
    if org_id.is_empty() || user_id.is_empty() {
        return page(false, "Invalid state.");
    }
    let app = match crate::automation::linkedin::app_from_env() {
        Ok(app) => app,
        Err(err) => return page(false, &err.to_string()),
    };
    let token = match crate::automation::linkedin::exchange_code(&app, &code).await {
        Ok(token) => token,
        Err(err) => return page(false, &err.to_string()),
    };
    // Personal → the member's URN; organization → the first company page the
    // member administers (single-org v1).
    let (author_urn, display_name) = if destination == "organization" {
        match crate::automation::linkedin::admin_organizations(&token.access_token).await {
            Ok(orgs) if !orgs.is_empty() => orgs[0].clone(),
            Ok(_) => return page(false, "No company page found that you administer."),
            Err(err) => return page(false, &err.to_string()),
        }
    } else {
        match crate::automation::linkedin::member_identity(&token.access_token).await {
            Ok(member) => member,
            Err(err) => return page(false, &err.to_string()),
        }
    };
    let expires_at = chrono::Utc::now().timestamp() + token.expires_in.unwrap_or(0).max(0);
    let bundle = serde_json::json!({
        "access_token": token.access_token,
        "refresh_token": token.refresh_token,
        "expires_at": expires_at,
    })
    .to_string();
    let db = store.conn();
    let stored = match db.lock() {
        Ok(conn) => queries::upsert_linkedin_connector(
            &conn,
            org_id,
            user_id,
            destination,
            &author_urn,
            &display_name,
            &bundle,
        )
        .is_ok(),
        Err(_) => false,
    };
    drop(db);
    if !stored {
        return page(false, "Could not store the connection.");
    }
    page(
        true,
        &format!(
            "Connected as {display_name} ({destination}). Approved posts can now be published."
        ),
    )
}

pub async fn linkedin_connections(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<Vec<serde_json::Value>>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    Ok(Json(
        queries::list_linkedin_connectors(&conn, &auth.org_id).map_err(store_error)?,
    ))
}

#[derive(Deserialize, Default)]
pub struct PublishLinkedinRequest {
    #[serde(default)]
    destination: Option<String>,
    /// Optional edited text; defaults to the draft's post body.
    #[serde(default)]
    text: Option<String>,
}

/// Approve & publish a generated post draft to LinkedIn, then mark it resolved.
pub async fn publish_finding_linkedin(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
    body: Option<Json<PublishLinkedinRequest>>,
) -> ApiResult<Json<serde_json::Value>> {
    {
        let db = store.conn();
        let conn = db.lock().map_err(|_| lock_error())?;
        require_explicit_permission(&conn, &auth, None, "autonomous_agent:run")?;
    }
    let body = body.map(|Json(value)| value).unwrap_or_default();
    // The publish itself — token refresh, image upload, the duplicate guard and
    // the delivery bookkeeping — lives in the worker so this manual path and the
    // agent's auto-publish cannot drift apart or race each other into a double post.
    crate::automation::worker::publish_finding_to_linkedin(
        &store,
        &auth.org_id,
        &id,
        body.destination,
        body.text,
    )
    .await
    .map(Json)
    .map_err(publish_linkedin_error)
}

/// Map a publish failure onto a status the admin can act on.
fn publish_linkedin_error(err: anyhow::Error) -> (StatusCode, Json<ApiError>) {
    let message = err.to_string();
    if message.contains("finding_not_found") {
        return not_found();
    }
    if message.contains("linkedin_not_connected") {
        return error(
            StatusCode::BAD_REQUEST,
            "linkedin_not_connected",
            "This LinkedIn destination is not connected yet.",
        );
    }
    linkedin_error(err)
}

pub async fn list_deliveries(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<Vec<AutonomousAgentDelivery>>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    let deliveries=queries::list_autonomous_agent_deliveries(&conn,&auth.org_id).map_err(store_error)?;
    Ok(Json(deliveries.into_iter().filter(|delivery|require_run_project_permission(&conn,&auth,&delivery.run_id,"autonomous_agent:read").is_ok()).collect()))
}

pub async fn retry_delivery(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<AutonomousAgentDelivery>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:run")?;
    let run_id: Option<String>=conn.query_row("SELECT run_id FROM autonomous_agent_deliveries WHERE org_id=?1 AND id=?2",rusqlite::params![auth.org_id,id],|row|row.get(0)).optional().map_err(|error|store_error(error.into()))?;
    let run_id=run_id.ok_or_else(not_found)?;
    require_run_project_permission(&conn,&auth,&run_id,"autonomous_agent:run")?;
    Ok(Json(
        queries::retry_autonomous_agent_delivery(&conn, &auth.org_id, &id)
            .map_err(store_error)?
            .ok_or_else(not_found)?,
    ))
}

pub async fn list_targets(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<AutonomousAgentTarget>>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    require_definition_project_permission(&conn,&auth,&id,"autonomous_agent:read")?;
    if queries::get_autonomous_agent_definition(&conn, &auth.org_id, &id)
        .map_err(store_error)?
        .is_none()
    {
        return Err(not_found());
    }
    Ok(Json(
        queries::list_autonomous_agent_targets(&conn, &auth.org_id, &id).map_err(store_error)?,
    ))
}

pub async fn put_target(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
    AppJson(req): AppJson<PutAutonomousAgentTargetRequest>,
) -> ApiResult<(StatusCode, Json<AutonomousAgentTarget>)> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:update")?;
    require_definition_project_permission(&conn,&auth,&id,"autonomous_agent:update")?;
    let value = queries::put_autonomous_agent_target(&conn, &auth.org_id, &id, &req)
        .map_err(store_error)?
        .ok_or_else(not_found)?;
    Ok((StatusCode::CREATED, Json(value)))
}

pub async fn list_connectors(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<Vec<AutonomousAgentConnector>>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    Ok(Json(
        queries::list_autonomous_agent_connectors(&conn, &auth.org_id).map_err(store_error)?,
    ))
}

pub async fn put_connector(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    AppJson(req): AppJson<PutAutonomousAgentConnectorRequest>,
) -> ApiResult<Json<AutonomousAgentConnector>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:manage_connectors")?;
    Ok(Json(
        queries::put_autonomous_agent_connector(&conn, &auth.org_id, &auth.user_id, &req)
            .map_err(store_error)?,
    ))
}

pub async fn revoke_connector(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:manage_connectors")?;
    if !queries::revoke_autonomous_agent_connector(&conn, &auth.org_id, &id).map_err(store_error)? {
        return Err(not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{connection::connect, migrations};

    fn fixture() -> (rusqlite::Connection, String, String) {
        let conn = connect(":memory:").unwrap();
        migrations::run_all(&conn).unwrap();
        let (org, user, _) =
            queries::bootstrap(&conn, "Acme", "acme", "admin@acme.com", "Admin").unwrap();
        (conn, org.id, user.id)
    }

    #[tokio::test]
    async fn transcript_redaction_collision_is_not_persisted_or_returned_over_http() {
        use axum::{body::Body,http::{Request,StatusCode},routing::get,Extension,Router};
        use tower::ServiceExt;

        let (conn, org_id, user_id) = fixture();
        let project = queries::create_project(&conn, &org_id, "Transcript project", None, None).unwrap();
        let mut req = request();
        req.config["project_id"] = serde_json::json!(project.id);
        let agent = queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &req).unwrap();
        queries::validate_autonomous_agent_definition(&conn, &org_id, &user_id, &agent.definition.id).unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &agent.definition.id, "enabled").unwrap();
        let run = queries::enqueue_autonomous_agent_run(&conn, &org_id, &agent.definition.id, "manual", "transcript-redaction", None, None).unwrap().unwrap();
        conn.execute("INSERT INTO project_members(id,project_id,user_id,role,created_at) VALUES('transcript-member',?1,?2,'admin',datetime('now'))", rusqlite::params![project.id, user_id]).unwrap();
        let auth = AuthContext { org_id: org_id.clone(), user_id, role: crate::models::types::UserRole::Standard(crate::models::types::Role::Admin) };
        let store = crate::store::sqlite::SqliteStore::new(conn);
        let canary = "pod-only-canary-1028";
        let line = br#"[{"[REDACTED]":"prior","\u0070od-only-canary-1028":"collision"},"pod-only-canary-1028"]"#;
        let mut sequence = 0;
        crate::automation::worker::record_transcript_line(&store, &org_id, &run.id, &[canary.to_string()], None, &mut sequence, line);

        let db = store.conn();
        let conn = db.lock().unwrap();
        let (verified, persisted): (i64, String) = conn.query_row(
            "SELECT redaction_verified,payload_json FROM autonomous_agent_run_transcript WHERE run_id=?1",
            [&run.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap();
        assert_eq!(verified, 1);
        assert!(!persisted.contains(canary));
        assert!(persisted.contains("transcript event omitted"));
        drop(conn);

        let app = Router::new().route("/runs/:id/transcript", get(list_run_transcript)).with_state(store);
        let response = app.layer(Extension(auth)).oneshot(Request::builder().uri(format!("/runs/{}/transcript", run.id)).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(!body.contains(canary));
        assert!(body.contains("transcript event omitted"));
    }

    #[test]
    fn project_run_and_finding_permissions_resolve_from_origin_ids() {
        let (conn,org_id,user_id)=fixture();
        let project=queries::create_project(&conn,&org_id,"Restricted project",None,None).unwrap();
        let mut req=request();
        req.config["project_id"]=serde_json::json!(project.id);
        let agent=queries::create_autonomous_agent_definition(&conn,&org_id,&user_id,&req).unwrap();
        queries::validate_autonomous_agent_definition(&conn,&org_id,&user_id,&agent.definition.id).unwrap();
        queries::set_autonomous_agent_status(&conn,&org_id,&agent.definition.id,"enabled").unwrap();
        let run=queries::enqueue_autonomous_agent_run_as(&conn,&org_id,&agent.definition.id,"manual","project-auth",None,None,Some(&user_id)).unwrap().unwrap();
        let requested_by:String=conn.query_row("SELECT requested_by FROM autonomous_agent_runs WHERE id=?1",[&run.id],|row|row.get(0)).unwrap();
        assert_eq!(requested_by,user_id);
        let finding=queries::upsert_redacted_autonomous_agent_finding(&conn,&org_id,&agent.definition.id,&run.id,"api-bug","API bug","low","Observed issue",&serde_json::json!({})).unwrap();
        let outsider=AuthContext{org_id:org_id.clone(),user_id:"outsider-user".into(),role:crate::models::types::UserRole::Standard(crate::models::types::Role::Member)};
        assert!(require_run_project_permission(&conn,&outsider,&run.id,"autonomous_agent:run").is_err());
        assert!(require_finding_project_permission(&conn,&outsider,&finding.id,"autonomous_agent:run").is_err());
        assert!(require_definition_project_permission(&conn,&outsider,&agent.definition.id,"autonomous_agent:read").is_err());
        assert!(require_definition_project_permission(&conn,&outsider,&agent.definition.id,"autonomous_agent:update").is_err());
        conn.execute("INSERT INTO project_members(id,project_id,user_id,role,created_at) VALUES('grant-owner',?1,?2,'admin',datetime('now'))",rusqlite::params![project.id,user_id]).unwrap();
        let owner=AuthContext{org_id:org_id.clone(),user_id,role:crate::models::types::UserRole::Standard(crate::models::types::Role::Admin)};
        assert!(require_run_project_permission(&conn,&owner,&run.id,"autonomous_agent:run").is_ok());
        assert!(require_finding_project_permission(&conn,&owner,&finding.id,"autonomous_agent:run").is_ok());
        assert!(require_definition_project_permission(&conn,&owner,&agent.definition.id,"autonomous_agent:read").is_ok());
        assert!(require_definition_project_permission(&conn,&owner,&agent.definition.id,"autonomous_agent:update").is_ok());
    }

    #[tokio::test]
    async fn run_http_read_allows_project_member_and_denies_outsider() {
        use axum::{body::Body,http::{Request,StatusCode},routing::get,Extension,Router};
        use tower::ServiceExt;
        let (conn,org_id,user_id)=fixture();
        let project=queries::create_project(&conn,&org_id,"HTTP restricted project",None,None).unwrap();
        let mut req=request();req.config["project_id"]=serde_json::json!(project.id);
        let agent=queries::create_autonomous_agent_definition(&conn,&org_id,&user_id,&req).unwrap();
        queries::validate_autonomous_agent_definition(&conn,&org_id,&user_id,&agent.definition.id).unwrap();
        queries::set_autonomous_agent_status(&conn,&org_id,&agent.definition.id,"enabled").unwrap();
        let run=queries::enqueue_autonomous_agent_run(&conn,&org_id,&agent.definition.id,"manual","http-project-auth",None,None).unwrap().unwrap();
        queries::upsert_redacted_autonomous_agent_finding(&conn,&org_id,&agent.definition.id,&run.id,"api-bug","API bug","low","Observed issue",&serde_json::json!({})).unwrap();
        conn.execute("INSERT INTO project_members(id,project_id,user_id,role,created_at) VALUES('http-member',?1,?2,'admin',datetime('now'))",rusqlite::params![project.id,user_id]).unwrap();
        let member=AuthContext{org_id:org_id.clone(),user_id,role:crate::models::types::UserRole::Standard(crate::models::types::Role::Admin)};
        let outsider=AuthContext{org_id:org_id.clone(),user_id:"http-outsider".into(),role:crate::models::types::UserRole::Standard(crate::models::types::Role::Admin)};
        conn.execute("UPDATE autonomous_agent_runs SET status='succeeded' WHERE id=?1",[&run.id]).unwrap();
        let secret="pod-only-canary-1028";
        let checkpoint=serde_json::json!({"key":"nested-secret","description":"Nested secret probe","status":"failed","evidence":[r#"{"echo":"\u0070od-only-canary-1028"}"#]});
        crate::db::qa_coverage::persist_checkpoint(&conn,&org_id,&agent.definition.id,&run.id,"attempt-secret",&req.config,&checkpoint,&[secret.to_string()]).unwrap();
        let store=crate::store::sqlite::SqliteStore::new(conn);
        let app=Router::new().route("/runs/:id",get(get_run)).route("/runs/:id/qa-coverage",get(list_run_qa_coverage)).route("/agents/:id",get(get_definition)).route("/agents/:id/targets",get(list_targets).put(put_target)).route("/agents/:id/qa-coverage",get(list_agent_qa_coverage)).route("/projects/:project_id/qa-repositories",get(list_qa_repository_grants)).route("/archive-all",axum::routing::post(archive_all_runs)).with_state(store.clone());
        let response=app.clone().layer(Extension(member.clone())).oneshot(Request::builder().uri(format!("/runs/{}",run.id)).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::OK);
        let response=app.clone().layer(Extension(member.clone())).oneshot(Request::builder().uri(format!("/runs/{}/qa-coverage",run.id)).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::OK);
        let payload=axum::body::to_bytes(response.into_body(),usize::MAX).await.unwrap();
        let payload=String::from_utf8(payload.to_vec()).unwrap();
        assert!(!payload.contains(secret));
        assert!(payload.contains("[REDACTED]"));
        let response=app.clone().layer(Extension(member.clone())).oneshot(Request::builder().uri(format!("/agents/{}",agent.definition.id)).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::OK);
        let response=app.clone().layer(Extension(member.clone())).oneshot(Request::builder().uri(format!("/agents/{}/targets",agent.definition.id)).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::OK);
        let response=app.clone().layer(Extension(member.clone())).oneshot(Request::builder().uri(format!("/projects/{}/qa-repositories",project.id)).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::OK);
        let response=app.clone().layer(Extension(member)).oneshot(Request::builder().uri(format!("/agents/{}/qa-coverage?project_id={}",agent.definition.id,project.id)).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::OK);
        let payload=axum::body::to_bytes(response.into_body(),usize::MAX).await.unwrap();
        assert!(serde_json::from_slice::<serde_json::Value>(&payload).unwrap()["inventory_summary"].is_array());
        let response=app.clone().layer(Extension(outsider.clone())).oneshot(Request::builder().uri(format!("/runs/{}",run.id)).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::FORBIDDEN);
        let response=app.clone().layer(Extension(outsider.clone())).oneshot(Request::builder().uri(format!("/agents/{}",agent.definition.id)).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::FORBIDDEN);
        let response=app.clone().layer(Extension(outsider.clone())).oneshot(Request::builder().uri(format!("/agents/{}/targets",agent.definition.id)).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::FORBIDDEN);
        let response=app.clone().layer(Extension(outsider.clone())).oneshot(Request::builder().method("PUT").uri(format!("/agents/{}/targets",agent.definition.id)).header("content-type","application/json").body(Body::from(r#"{"kind":"web_application","name":"unauthorized","config":{"url":"https://example.test"}}"#)).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::FORBIDDEN);
        let response=app.layer(Extension(outsider)).oneshot(Request::builder().method("POST").uri("/archive-all").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::OK);
        let db=store.conn();let conn=db.lock().unwrap();
        let archived=queries::get_autonomous_agent_run(&conn,&org_id,&run.id).unwrap().unwrap().archived_at;
        assert!(archived.is_none());
    }

    fn request() -> CreateAutonomousAgentRequest {
        CreateAutonomousAgentRequest {
            name: "Daily QA".into(),
            description: Some("QA agent".into()),
            template_key: "qa".into(),
            config: serde_json::json!({"outputs": ["nexusmind"]}),
            budgets: serde_json::json!({"wall_time_seconds": 300}),
        }
    }

    /// Create an AI Content Manager with `config` and return its validation errors.
    fn content_manager_errors(
        conn: &rusqlite::Connection,
        org_id: &str,
        user_id: &str,
        name: &str,
        config: serde_json::Value,
    ) -> Vec<String> {
        let created = queries::create_autonomous_agent_definition(
            conn,
            org_id,
            user_id,
            &CreateAutonomousAgentRequest {
                name: name.into(),
                description: None,
                template_key: "ai_content_manager".into(),
                config,
                budgets: serde_json::json!({"wall_time_seconds": 300}),
            },
        )
        .unwrap();
        let validated = queries::validate_autonomous_agent_definition(
            conn,
            org_id,
            user_id,
            &created.definition.id,
        )
        .unwrap()
        .unwrap();
        validated
            .revision
            .validation
            .and_then(|value| {
                value.get("errors").and_then(|errors| {
                    errors.as_array().map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_string))
                            .collect::<Vec<_>>()
                    })
                })
            })
            .unwrap_or_default()
    }

    fn base_content_config() -> serde_json::Value {
        serde_json::json!({
            "outputs": ["nexusmind"],
            "topics": ["AI agents"],
            "audience": "CTOs at dev-tool startups",
            "destinations": ["personal"],
        })
    }

    /// Turning images on without a design system is the failure this feature
    /// exists to prevent: every run would render in a different style.
    #[test]
    fn images_without_a_design_system_are_rejected() {
        let (conn, org_id, user_id) = fixture();
        let mut config = base_content_config();
        config["images"] = serde_json::json!({"enabled": true});
        let errors = content_manager_errors(&conn, &org_id, &user_id, "No system", config);
        assert!(
            errors.iter().any(|e| e == "design_system_required"),
            "expected design_system_required, got {errors:?}"
        );

        let mut ok_config = base_content_config();
        ok_config["images"] = serde_json::json!({"enabled": true, "per_post": 2});
        ok_config["design_system"] = serde_json::json!({
            "palette": ["#0B0B0F", "#3B82F6"],
            "visual_style": "editorial dark-tech",
        });
        let errors = content_manager_errors(&conn, &org_id, &user_id, "With system", ok_config);
        assert!(
            errors.is_empty(),
            "expected a clean validation, got {errors:?}"
        );
    }

    /// A malformed design system reaches the image model as prose and skews the
    /// render, so it is caught at save time rather than at generation time.
    #[test]
    fn a_malformed_design_system_is_rejected_at_save_time() {
        let (conn, org_id, user_id) = fixture();
        let mut config = base_content_config();
        config["images"] = serde_json::json!({"enabled": true, "per_post": 9});
        config["design_system"] = serde_json::json!({
            "visual_style": "minimal",
            "palette": ["#0B0B0F", "corporate blue"],
            "logo_url": "not-a-url",
        });
        let errors = content_manager_errors(&conn, &org_id, &user_id, "Bad system", config);
        for expected in [
            "invalid_images_per_post",
            "invalid_palette_colour",
            "invalid_logo_url",
        ] {
            assert!(
                errors.iter().any(|e| e == expected),
                "expected {expected}, got {errors:?}"
            );
        }
    }

    /// Auto-publish takes a public, irreversible action with no human in the loop,
    /// so it must say where it is publishing and stay under a sane cadence.
    #[test]
    fn auto_publish_requires_a_destination_and_a_sane_limit() {
        let (conn, org_id, user_id) = fixture();
        let mut config = base_content_config();
        config["destinations"] = serde_json::json!([]);
        config["auto_publish"] = serde_json::json!(true);
        config["auto_publish_daily_limit"] = serde_json::json!(50);
        let errors = content_manager_errors(&conn, &org_id, &user_id, "Unbounded", config);
        for expected in [
            "auto_publish_destination_required",
            "invalid_auto_publish_daily_limit",
        ] {
            assert!(
                errors.iter().any(|e| e == expected),
                "expected {expected}, got {errors:?}"
            );
        }
    }

    /// The default has to stay "drafts wait for a human", or every agent created
    /// before auto-publish existed would start posting on its own.
    #[test]
    fn auto_publish_is_off_unless_explicitly_enabled() {
        let (conn, org_id, user_id) = fixture();
        let errors =
            content_manager_errors(&conn, &org_id, &user_id, "Default", base_content_config());
        assert!(
            errors.is_empty(),
            "expected a clean validation, got {errors:?}"
        );
        let template = managed_templates()
            .into_iter()
            .find(|t| t.key == "ai_content_manager")
            .expect("ai_content_manager template must be registered");
        assert_eq!(
            template.config_schema.pointer("/auto_publish/default"),
            Some(&serde_json::json!(false))
        );
    }

    /// The whole safety of auto-publish rests on exactly one caller being allowed
    /// to send. Creating the delivery row is NOT that guarantee — every concurrent
    /// caller reads the same `pending` — so the claim is tested directly.
    #[test]
    fn github_issue_delivery_claim_is_exclusive_reclaimable_and_cleared_on_completion() {
        let (conn,org_id,user_id)=fixture();
        let agent=queries::create_autonomous_agent_definition(&conn,&org_id,&user_id,&request()).unwrap();
        queries::validate_autonomous_agent_definition(&conn,&org_id,&user_id,&agent.definition.id).unwrap();
        queries::set_autonomous_agent_status(&conn,&org_id,&agent.definition.id,"enabled").unwrap();
        let run=queries::enqueue_autonomous_agent_run(&conn,&org_id,&agent.definition.id,"manual","github-claim",None,None).unwrap().unwrap();
        let finding=queries::upsert_redacted_autonomous_agent_finding(&conn,&org_id,&agent.definition.id,&run.id,"api-bug","API bug","low","Observed issue",&serde_json::json!({})).unwrap();
        let delivery=queries::create_autonomous_agent_delivery(&conn,&org_id,&run.id,Some(&finding.id),"github_issue","fingerprint:github_issue:acme/api").unwrap();
        let stale=queries::claim_github_issue_delivery(&conn,&org_id,&delivery.id).unwrap().unwrap();
        assert!(queries::claim_github_issue_delivery(&conn,&org_id,&delivery.id).unwrap().is_none());
        assert!(queries::next_pending_autonomous_delivery(&conn).unwrap().is_none());
        conn.execute("UPDATE autonomous_agent_deliveries SET claim_expires_at=datetime('now','-1 second') WHERE id=?1",[&delivery.id]).unwrap();
        assert!(queries::next_pending_autonomous_delivery(&conn).unwrap().is_some());
        let current=queries::claim_github_issue_delivery(&conn,&org_id,&delivery.id).unwrap().unwrap();
        assert!(!queries::renew_github_issue_delivery_claim(&conn,&org_id,&delivery.id,&stale).unwrap());
        assert!(!queries::complete_github_issue_delivery(&conn,&org_id,&delivery.id,&stale,Some("old"),None).unwrap());
        assert!(queries::renew_github_issue_delivery_claim(&conn,&org_id,&delivery.id,&current).unwrap());
        assert!(queries::complete_github_issue_delivery(&conn,&org_id,&delivery.id,&current,Some("42"),Some("https://github.com/acme/api/issues/42")).unwrap());
        assert!(queries::claim_github_issue_delivery(&conn,&org_id,&delivery.id).unwrap().is_none());
    }

    #[test]
    fn only_one_caller_can_claim_a_linkedin_delivery() {
        let (conn, org_id, _user_id) = fixture();
        conn.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
        let delivery = queries::create_autonomous_agent_delivery(
            &conn,
            &org_id,
            "run1",
            Some("f1"),
            "linkedin",
            "f1",
        )
        .unwrap();
        // Creating it twice returns the same row, which is why the row alone
        // cannot decide who sends.
        let again = queries::create_autonomous_agent_delivery(
            &conn,
            &org_id,
            "run1",
            Some("f1"),
            "linkedin",
            "f1",
        )
        .unwrap();
        assert_eq!(delivery.id, again.id);
        assert_eq!(again.status, "pending");

        // Exactly one winner.
        assert!(queries::claim_autonomous_agent_delivery(&conn, &org_id, &delivery.id).unwrap());
        assert!(
            !queries::claim_autonomous_agent_delivery(&conn, &org_id, &delivery.id).unwrap(),
            "a second caller must not be allowed to publish the same post"
        );

        // A failed attempt published nothing, so it becomes claimable again.
        queries::fail_autonomous_agent_delivery(
            &conn,
            &org_id,
            &delivery.id,
            "linkedin_post_failed",
        )
        .unwrap();
        assert!(queries::claim_autonomous_agent_delivery(&conn, &org_id, &delivery.id).unwrap());

        // Once delivered, nothing can claim it again.
        queries::complete_autonomous_agent_delivery(
            &conn,
            &org_id,
            &delivery.id,
            Some("urn:li:share:1"),
            Some("https://www.linkedin.com/feed/update/urn:li:share:1"),
        )
        .unwrap();
        assert!(
            !queries::claim_autonomous_agent_delivery(&conn, &org_id, &delivery.id).unwrap(),
            "a delivered post must never be republished"
        );
    }

    #[test]
    fn ux_review_template_is_registered_read_only_and_browser_driven() {
        let template = managed_templates()
            .into_iter()
            .find(|t| t.key == "ux_review")
            .expect("ux_review template must be registered");
        assert_eq!(
            template.capabilities,
            vec!["repository:read", "finding:write", "delivery:write"]
        );
        assert_eq!(
            template.workflow,
            vec!["login", "inspect", "measure", "verify", "record_findings", "deliver"]
        );
        for key in ["outputs", "repository", "routes", "viewports", "max_findings", "domain_pack"] {
            assert!(template.config_schema.get(key).is_some(), "{key} must be in the schema");
        }
    }

    #[test]
    fn security_scan_template_is_registered_read_only_and_shaped() {
        let template = managed_templates()
            .into_iter()
            .find(|t| t.key == "security_scan")
            .expect("security_scan template must be registered");
        assert_eq!(template.version, 1);
        // Read-only + evidence-only capabilities: never any write/merge/deploy.
        assert_eq!(
            template.capabilities,
            vec!["repository:read", "finding:write", "delivery:write"]
        );
        for forbidden in ["repository:branch", "github:draft_pr", "scan:active"] {
            assert!(
                !template.capabilities.iter().any(|c| c == forbidden),
                "{forbidden} must not be granted to security_scan"
            );
        }
        assert_eq!(
            template.workflow,
            vec![
                "checkout",
                "sast_scan",
                "sca_audit",
                "evaluate",
                "record_findings",
                "deliver"
            ]
        );
        assert_eq!(
            template.config_schema.pointer("/repository/required"),
            Some(&serde_json::json!(true))
        );
    }

    #[test]
    fn security_dast_template_is_registered_active_and_target_scoped() {
        let template = managed_templates()
            .into_iter()
            .find(|t| t.key == "security_dast")
            .expect("security_dast template must be registered");
        assert_eq!(template.version, 1);
        assert!(
            template.capabilities.iter().any(|c| c == "scan:active"),
            "security_dast must carry the active-scan capability tag"
        );
        // Never a write/deploy/repository capability — it is evidence-only.
        for forbidden in [
            "repository:read",
            "repository:branch",
            "github:draft_pr",
            "tests:run",
        ] {
            assert!(
                !template.capabilities.iter().any(|c| c == forbidden),
                "{forbidden} must not be granted to security_dast"
            );
        }
        // The scan URL is never taken from config — no url/repository field exists;
        // it comes from a registered web_application target.
        assert!(template.config_schema.pointer("/repository").is_none());
        assert!(template.config_schema.pointer("/url").is_none());
        assert!(template
            .default_budgets
            .pointer("/requests_per_second")
            .is_some());
    }

    #[test]
    fn create_is_disabled_and_requires_exact_revision_validation() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        assert_eq!(created.definition.status, "disabled");
        assert_eq!(created.revision.validation_status, "pending");
        assert!(queries::set_autonomous_agent_status(
            &conn,
            &org_id,
            &created.definition.id,
            "enabled"
        )
        .is_err());

        let validated = queries::validate_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
        )
        .unwrap()
        .unwrap();
        assert_eq!(validated.revision.validation_status, "valid");
        let enabled =
            queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
                .unwrap()
                .unwrap();
        assert_eq!(enabled.definition.status, "enabled");
    }

    #[test]
    fn material_edit_appends_revision_and_disables() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        queries::validate_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
        )
        .unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
            .unwrap();
        let edited = queries::update_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
            &UpdateAutonomousAgentRequest {
                name: None,
                description: None,
                config: Some(serde_json::json!({"outputs": ["nexusmind", "slack"]})),
                budgets: None,
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(edited.definition.status, "disabled");
        assert_eq!(edited.definition.current_revision, 2);
        assert_eq!(edited.revision.validation_status, "pending");
    }

    #[test]
    fn cross_org_lookup_is_not_found() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        assert!(
            queries::get_autonomous_agent_detail(&conn, "other-org", &created.definition.id)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn occurrence_finding_and_cancellation_are_idempotent() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        queries::validate_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
        )
        .unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
            .unwrap();
        let run = queries::enqueue_autonomous_agent_run(
            &conn,
            &org_id,
            &created.definition.id,
            "manual",
            "same-occurrence",
            None,
            None,
        )
        .unwrap()
        .unwrap();
        assert!(queries::enqueue_autonomous_agent_run(
            &conn,
            &org_id,
            &created.definition.id,
            "manual",
            "same-occurrence",
            None,
            None
        )
        .is_err());
        let first = queries::upsert_autonomous_agent_finding(
            &conn,
            &org_id,
            &created.definition.id,
            &run.id,
            "stable",
            "Failure",
            "high",
            "Summary",
            &serde_json::json!({"bounded":true}),
        )
        .unwrap();
        let second = queries::upsert_autonomous_agent_finding(
            &conn,
            &org_id,
            &created.definition.id,
            &run.id,
            "stable",
            "Failure",
            "high",
            "Summary",
            &serde_json::json!({"bounded":true}),
        )
        .unwrap();
        assert_eq!(first.id, second.id);
        assert_eq!(second.occurrence_count, 2);
        assert_eq!(
            queries::cancel_autonomous_agent_run(&conn, &org_id, &run.id)
                .unwrap()
                .unwrap()
                .status,
            "cancelled"
        );
        assert_eq!(
            queries::cancel_autonomous_agent_run(&conn, &org_id, &run.id)
                .unwrap()
                .unwrap()
                .status,
            "cancelled"
        );
    }

    #[test]
    fn github_delivery_replay_is_idempotent_and_connector_scope_is_enforced() {
        let (conn, org_id, user_id) = fixture();
        conn.execute(
            "INSERT INTO autonomous_agent_connectors
             (id,org_id,kind,name,secret_ciphertext,metadata_json,scopes_json,health,created_by)
             VALUES('github-test',?1,'github_app','GitHub','cipher','{}','[]','ready',?2)",
            rusqlite::params![org_id, user_id],
        )
        .unwrap();
        assert!(queries::record_github_webhook_delivery(
            &conn,
            &org_id,
            "github-test",
            "delivery-1",
            "issues",
            Some("opened"),
            Some("acme/api"),
            "hash-a",
        )
        .unwrap());
        assert!(!queries::record_github_webhook_delivery(
            &conn,
            &org_id,
            "github-test",
            "delivery-1",
            "issues",
            Some("opened"),
            Some("acme/api"),
            "hash-a",
        )
        .unwrap());
        assert!(queries::record_github_webhook_delivery(
            &conn,
            &org_id,
            "github-test",
            "delivery-1",
            "issues",
            Some("opened"),
            Some("acme/api"),
            "hash-b",
        )
        .is_err());
        conn.execute(
            "INSERT INTO organizations(id,name,slug) VALUES('other-org','Other','other')",
            [],
        )
        .unwrap();
        assert!(queries::record_github_webhook_delivery(
            &conn,
            "other-org",
            "github-test",
            "delivery-other",
            "issues",
            Some("opened"),
            Some("acme/api"),
            "hash-c",
        )
        .is_err());
    }

    #[test]
    fn no_op_edit_keeps_revision_and_archive_requires_disabled_without_active_runs() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        let unchanged = queries::update_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
            &UpdateAutonomousAgentRequest {
                name: Some(created.definition.name.clone()),
                description: created.definition.description.clone(),
                config: Some(created.revision.config.clone()),
                budgets: Some(created.revision.budgets.clone()),
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(unchanged.definition.current_revision, 1);
        queries::validate_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
        )
        .unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
            .unwrap();
        assert!(queries::set_autonomous_agent_status(
            &conn,
            &org_id,
            &created.definition.id,
            "archived"
        )
        .is_err());
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "disabled")
            .unwrap();
        assert_eq!(
            queries::set_autonomous_agent_status(
                &conn,
                &org_id,
                &created.definition.id,
                "archived"
            )
            .unwrap()
            .unwrap()
            .definition
            .status,
            "archived"
        );
    }

    #[test]
    fn continue_run_input_reaches_the_worker_config() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        queries::validate_autonomous_agent_definition(&conn, &org_id, &user_id, &created.definition.id)
            .unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
            .unwrap();
        // Same input shape continue_run enqueues, plus a key run input must never override.
        let input = serde_json::json!({"continue_from_run_id": "prev-run", "isolation": "none"});
        queries::enqueue_autonomous_agent_run(
            &conn,
            &org_id,
            &created.definition.id,
            "manual",
            "continue-test",
            None,
            Some(&input),
        )
        .unwrap();
        queries::save_autonomous_runtime_health(
            &conn,
            &crate::automation::runtime::RuntimeHealth {
                status: "ready".into(),
                reason_code: None,
                claude_version: Some("test".into()),
                checked_at: None,
                last_success_at: None,
                last_failure_at: None,
            },
        )
        .unwrap();
        let claim = queries::claim_next_autonomous_agent_run(&conn, "worker", 60)
            .unwrap()
            .unwrap();
        assert_eq!(claim.config["continue_from_run_id"], "prev-run");
        assert_ne!(claim.config["isolation"], "none");
    }

    #[test]
    fn skip_dangerous_merge_follows_the_current_revision_within_the_org() {
        let (conn, org_id, user_id) = fixture();
        let mut req = request();
        req.config = serde_json::json!({"outputs": ["nexusmind"], "skip_dangerous_merge": true});
        let created = queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &req).unwrap();
        let def = created.definition.id;
        queries::validate_autonomous_agent_definition(&conn, &org_id, &user_id, &def).unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &def, "enabled").unwrap();
        let run = queries::enqueue_autonomous_agent_run(&conn, &org_id, &def, "manual", "skip-1", None, None)
            .unwrap()
            .unwrap();
        assert!(queries::autonomous_run_skips_dangerous_merge(&conn, &org_id, &run.id).unwrap());
        assert!(!queries::autonomous_run_skips_dangerous_merge(&conn, "other-org", &run.id).unwrap());
        // Revisions are append-only: turning the flag off is a new current revision.
        queries::update_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &def,
            &UpdateAutonomousAgentRequest {
                name: None,
                description: None,
                config: Some(serde_json::json!({"outputs": ["nexusmind"], "skip_dangerous_merge": false})),
                budgets: None,
            },
        )
        .unwrap()
        .unwrap();
        assert!(!queries::autonomous_run_skips_dangerous_merge(&conn, &org_id, &run.id).unwrap());
    }

    #[test]
    fn runs_cut_off_by_a_worker_restart_requeue_without_spending_attempts() {
        let (conn, org_id, user_id) = fixture();
        let mut req = request();
        req.budgets = serde_json::json!({"wall_time_seconds": 300, "max_attempts": 1});
        let created = queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &req).unwrap();
        let def = created.definition.id;
        queries::validate_autonomous_agent_definition(&conn, &org_id, &user_id, &def).unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &def, "enabled").unwrap();
        queries::save_autonomous_runtime_health(
            &conn,
            &crate::automation::runtime::RuntimeHealth {
                status: "ready".into(),
                reason_code: None,
                claude_version: Some("test".into()),
                checked_at: None,
                last_success_at: None,
                last_failure_at: None,
            },
        )
        .unwrap();
        let run = queries::enqueue_autonomous_agent_run(&conn, &org_id, &def, "manual", "restart-1", None, None)
            .unwrap()
            .unwrap();
        // Another worker's lease is never touched.
        queries::claim_next_autonomous_agent_run(&conn, "other-worker", 60).unwrap().unwrap();
        assert!(queries::recover_interrupted_autonomous_runs(&conn, "local-worker").unwrap().is_empty());
        conn.execute("UPDATE autonomous_agent_leases SET worker_id='local-worker'", []).unwrap();
        for restart in 1..=3 {
            let requeued = queries::recover_interrupted_autonomous_runs(&conn, "local-worker").unwrap();
            let status = queries::get_autonomous_agent_run(&conn, &org_id, &run.id).unwrap().unwrap().status;
            if restart < 3 {
                assert_eq!(requeued, vec![run.id.clone()]);
                assert_eq!(status, "queued");
                // max_attempts is 1, yet the interrupted attempt does not dead-letter it.
                let claim = queries::claim_next_autonomous_agent_run(&conn, "local-worker", 60).unwrap();
                assert_eq!(claim.map(|c| c.run.id), Some(run.id.clone()));
            } else {
                assert!(requeued.is_empty());
                assert_eq!(status, "failed");
            }
        }
    }

    #[test]
    fn agents_on_the_same_repository_do_not_block_each_other_and_get_their_project() {
        let (conn, org_id, user_id) = fixture();
        conn.execute("INSERT INTO projects(id,org_id,name) VALUES ('nm',?1,'memory-project')", [&org_id]).unwrap();
        conn.execute("INSERT INTO code_projects(org_id,name,root_path,project_id,repo_url) VALUES (?1,'nm','/nm','nm','https://github.com/Acme/App.git')", [&org_id]).unwrap();
        queries::save_autonomous_runtime_health(
            &conn,
            &crate::automation::runtime::RuntimeHealth {
                status: "ready".into(),
                reason_code: None,
                claude_version: Some("test".into()),
                checked_at: None,
                last_success_at: None,
                last_failure_at: None,
            },
        )
        .unwrap();
        let mut ids = Vec::new();
        for name in ["First", "Second"] {
            let mut req = request();
            req.name = name.into();
            req.config = serde_json::json!({"outputs": ["nexusmind"], "repository": "acme/app"});
            req.budgets = serde_json::json!({"wall_time_seconds": 300, "max_repository_concurrency": 1});
            let def = queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &req).unwrap().definition.id;
            queries::validate_autonomous_agent_definition(&conn, &org_id, &user_id, &def).unwrap();
            queries::set_autonomous_agent_status(&conn, &org_id, &def, "enabled").unwrap();
            queries::enqueue_autonomous_agent_run(&conn, &org_id, &def, "manual", name, None, None).unwrap();
            ids.push(def);
        }
        let first = queries::claim_next_autonomous_agent_run(&conn, "worker", 60).unwrap().unwrap();
        assert_eq!(first.config["nexusmind_project"], "memory-project");
        // The first agent holds acme/app; the second agent still gets claimed.
        let second = queries::claim_next_autonomous_agent_run(&conn, "worker", 60).unwrap().unwrap();
        assert_ne!(first.run.definition_id, second.run.definition_id);
        // A second run of the same agent on that repository still waits.
        queries::enqueue_autonomous_agent_run(&conn, &org_id, &ids[0], "manual", "again", None, None).unwrap();
        assert!(queries::claim_next_autonomous_agent_run(&conn, "worker", 60).unwrap().is_none());
    }

    #[test]
    fn continue_keeps_the_webhook_trigger_within_the_org() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        let def = created.definition.id;
        queries::validate_autonomous_agent_definition(&conn, &org_id, &user_id, &def).unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &def, "enabled").unwrap();
        let prev = queries::enqueue_autonomous_agent_run(&conn, &org_id, &def, "github_webhook", "wh-1", None, None)
            .unwrap()
            .unwrap();
        conn.execute(
            "INSERT INTO autonomous_agent_work_items(id,org_id,definition_id,run_id,repository,kind,external_number,head_sha,payload_hash,eligibility) VALUES('w1',?1,?2,?3,'acme/app','github_pr',7,'abc','h','eligible')",
            rusqlite::params![org_id, def, prev.id],
        )
        .unwrap();

        let input = queries::autonomous_continue_input(&conn, &org_id, &prev.id).unwrap();
        assert_eq!(input["continue_from_run_id"], prev.id.as_str());
        assert_eq!(input["trigger"]["repository"], "acme/app");
        assert_eq!(input["trigger"]["number"], 7);

        let other = queries::autonomous_continue_input(&conn, "other-org", &prev.id).unwrap();
        assert!(other.get("trigger").is_none());
    }

    #[test]
    fn lease_token_binds_start_and_heartbeat() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        queries::validate_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
        )
        .unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
            .unwrap();
        queries::enqueue_autonomous_agent_run(
            &conn,
            &org_id,
            &created.definition.id,
            "manual",
            "lease-test",
            None,
            None,
        )
        .unwrap();
        queries::save_autonomous_runtime_health(
            &conn,
            &crate::automation::runtime::RuntimeHealth {
                status: "ready".into(),
                reason_code: None,
                claude_version: Some("test".into()),
                checked_at: None,
                last_success_at: None,
                last_failure_at: None,
            },
        )
        .unwrap();
        let claim = queries::claim_next_autonomous_agent_run(&conn, "worker", 60)
            .unwrap()
            .unwrap();
        assert!(!queries::start_autonomous_agent_run(
            &conn,
            &org_id,
            &claim.run.id,
            &claim.attempt_id,
            "wrong"
        )
        .unwrap());
        assert!(queries::start_autonomous_agent_run(
            &conn,
            &org_id,
            &claim.run.id,
            &claim.attempt_id,
            &claim.claim_token
        )
        .unwrap());
        assert!(!queries::heartbeat_autonomous_agent_run(
            &conn,
            &org_id,
            &claim.run.id,
            &claim.attempt_id,
            "wrong",
            60
        )
        .unwrap());
        assert!(queries::heartbeat_autonomous_agent_run(
            &conn,
            &org_id,
            &claim.run.id,
            &claim.attempt_id,
            &claim.claim_token,
            60
        )
        .unwrap());
    }

    #[test]
    fn scheduler_collapses_run_once_misfires_and_skips_skip_policy() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        queries::validate_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
        )
        .unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
            .unwrap();
        let schedule = PutAutonomousAgentScheduleRequest {
            kind: "daily".into(),
            expression: Some("06:00".into()),
            timezone: "America/Bogota".into(),
            misfire_policy: "run_once".into(),
            enabled: true,
        };
        queries::put_autonomous_agent_schedule(&conn, &org_id, &created.definition.id, &schedule)
            .unwrap();
        conn.execute("UPDATE autonomous_agent_schedules SET next_run_at='2020-01-01 11:00:00' WHERE definition_id=?1",[&created.definition.id]).unwrap();
        assert_eq!(
            queries::enqueue_due_autonomous_agent_runs(&conn).unwrap(),
            1
        );
        assert_eq!(
            queries::enqueue_due_autonomous_agent_runs(&conn).unwrap(),
            0
        );
        let skip = PutAutonomousAgentScheduleRequest {
            misfire_policy: "skip".into(),
            ..schedule
        };
        queries::put_autonomous_agent_schedule(&conn, &org_id, &created.definition.id, &skip)
            .unwrap();
        conn.execute("UPDATE autonomous_agent_schedules SET next_run_at='2020-01-02 11:00:00' WHERE definition_id=?1",[&created.definition.id]).unwrap();
        assert_eq!(
            queries::enqueue_due_autonomous_agent_runs(&conn).unwrap(),
            0
        );
    }

    #[test]
    fn concurrent_scheduler_scanners_create_one_occurrence() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("scheduler.db");
        let path_text = path.to_string_lossy().to_string();
        let conn = connect(&path_text).unwrap();
        migrations::run_all(&conn).unwrap();
        let (org, user, _) =
            queries::bootstrap(&conn, "Acme", "acme", "admin@acme.com", "Admin").unwrap();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org.id, &user.id, &request())
                .unwrap();
        queries::validate_autonomous_agent_definition(
            &conn,
            &org.id,
            &user.id,
            &created.definition.id,
        )
        .unwrap();
        queries::set_autonomous_agent_status(&conn, &org.id, &created.definition.id, "enabled")
            .unwrap();
        queries::put_autonomous_agent_schedule(
            &conn,
            &org.id,
            &created.definition.id,
            &PutAutonomousAgentScheduleRequest {
                kind: "daily".into(),
                expression: Some("06:00".into()),
                timezone: "America/Bogota".into(),
                misfire_policy: "run_once".into(),
                enabled: true,
            },
        )
        .unwrap();
        conn.execute(
            "UPDATE autonomous_agent_schedules SET next_run_at='2020-01-01 11:00:00'",
            [],
        )
        .unwrap();
        drop(conn);

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            let barrier = barrier.clone();
            let path = path_text.clone();
            handles.push(std::thread::spawn(move || {
                let conn = connect(&path).unwrap();
                conn.busy_timeout(std::time::Duration::from_secs(5))
                    .unwrap();
                barrier.wait();
                queries::enqueue_due_autonomous_agent_runs(&conn).unwrap()
            }));
        }
        let created_count: usize = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .sum();
        assert_eq!(created_count, 1);

        let conn = connect(&path_text).unwrap();
        let run_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM autonomous_agent_runs WHERE trigger_kind='schedule'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(run_count, 1);
    }

    #[test]
    fn reauth_required_creates_no_attempt_and_ready_resumes_durable_run() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        queries::validate_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
        )
        .unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
            .unwrap();
        queries::enqueue_autonomous_agent_run(
            &conn,
            &org_id,
            &created.definition.id,
            "manual",
            "auth-pause",
            None,
            None,
        )
        .unwrap();
        for status in ["reauth_required", "unavailable"] {
            queries::save_autonomous_runtime_health(
                &conn,
                &crate::automation::runtime::RuntimeHealth {
                    status: status.into(),
                    reason_code: Some("test".into()),
                    claude_version: None,
                    checked_at: None,
                    last_success_at: None,
                    last_failure_at: None,
                },
            )
            .unwrap();
            assert!(
                queries::claim_next_autonomous_agent_run(&conn, "worker", 60)
                    .unwrap()
                    .is_none()
            );
        }
        let attempts: i64 = conn
            .query_row("SELECT COUNT(*) FROM automation_attempts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(attempts, 0);
        queries::save_autonomous_runtime_health(
            &conn,
            &crate::automation::runtime::RuntimeHealth {
                status: "ready".into(),
                reason_code: None,
                claude_version: Some("test".into()),
                checked_at: None,
                last_success_at: None,
                last_failure_at: None,
            },
        )
        .unwrap();
        assert!(
            queries::claim_next_autonomous_agent_run(&conn, "worker", 60)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn nexus_run_can_be_claimed_when_host_claude_needs_reauth() {
        let (conn, org_id, user_id) = fixture();
        let mut nexus_request = request();
        nexus_request.config["executor"] = serde_json::json!("nexus");
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &nexus_request)
                .unwrap();
        queries::validate_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
        )
        .unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
            .unwrap();
        queries::enqueue_autonomous_agent_run(
            &conn,
            &org_id,
            &created.definition.id,
            "manual",
            "nexus-health",
            None,
            None,
        )
        .unwrap();
        queries::save_autonomous_runtime_health(
            &conn,
            &crate::automation::runtime::RuntimeHealth {
                status: "reauth_required".into(),
                reason_code: Some("host_claude_login".into()),
                claude_version: None,
                checked_at: None,
                last_success_at: None,
                last_failure_at: None,
            },
        )
        .unwrap();
        let claim = queries::claim_next_autonomous_agent_run(&conn, "worker", 60)
            .unwrap()
            .expect("Nexus uses sandbox login, not host Claude health");
        assert_eq!(
            queries::autonomous_executor(&claim.config).unwrap(),
            "nexus"
        );
    }

    #[test]
    fn pi_run_can_be_claimed_without_host_claude_login() {
        for template in ["github_pr_reviewer", "qa"] {
            let (conn, org_id, user_id) = fixture();
            let mut pi_request = request();
            pi_request.template_key = template.into();
            pi_request.config = serde_json::json!({"executor":"pi", "repository":"acme/repo", "outputs":["nexusmind"]});
            let created =
                queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &pi_request)
                    .unwrap();
            queries::validate_autonomous_agent_definition(
                &conn,
                &org_id,
                &user_id,
                &created.definition.id,
            )
            .unwrap();
            queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
                .unwrap();
            queries::enqueue_autonomous_agent_run(
                &conn,
                &org_id,
                &created.definition.id,
                "manual",
                "pi-health",
                None,
                None,
            )
            .unwrap();
            let claim = queries::claim_next_autonomous_agent_run(&conn, "worker", 60)
                .unwrap()
                .expect("Pi checks its own OAuth, not host Claude health");
            assert_eq!(queries::autonomous_executor(&claim.config).unwrap(), "pi");
        }
    }

    #[test]
    fn pi_configuration_errors_are_client_errors() {
        for code in ["pi_requires_local", "pi_unsupported_template"] {
            let (status, Json(body)) = store_error(anyhow::anyhow!(code));
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(body.code, code);
        }
    }

    #[test]
    fn expired_lease_is_reclaimed_with_a_new_bound_token() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        queries::validate_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
        )
        .unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
            .unwrap();
        queries::enqueue_autonomous_agent_run(
            &conn,
            &org_id,
            &created.definition.id,
            "manual",
            "reclaim",
            None,
            None,
        )
        .unwrap();
        queries::save_autonomous_runtime_health(
            &conn,
            &crate::automation::runtime::RuntimeHealth {
                status: "ready".into(),
                reason_code: None,
                claude_version: None,
                checked_at: None,
                last_success_at: None,
                last_failure_at: None,
            },
        )
        .unwrap();
        let first = queries::claim_next_autonomous_agent_run(&conn, "worker-a", 60)
            .unwrap()
            .unwrap();
        crate::db::qa_coverage::persist_batch_plan(&conn,&org_id,&created.definition.id,&first.run.id,&first.attempt_id,&first.config,&[serde_json::json!({"key":"login-auth","description":"check login","reason":"pending when worker dies"})]).unwrap();
        conn.execute(
            "UPDATE autonomous_agent_leases SET expires_at='2000-01-01 00:00:00' WHERE run_id=?1",
            [&first.run.id],
        )
        .unwrap();
        let second = queries::claim_next_autonomous_agent_run(&conn, "worker-b", 60)
            .unwrap()
            .unwrap();
        assert_eq!(first.run.id, second.run.id);
        assert_ne!(first.claim_token, second.claim_token);
        assert_eq!(conn.query_row("SELECT status FROM qa_batch_plans WHERE run_id=?1 AND attempt_id=?2",rusqlite::params![first.run.id,first.attempt_id],|row|row.get::<_,String>(0)).unwrap(),"not_run");
    }

    #[test]
    fn claim_enforces_repository_concurrency_without_dropping_queued_work() {
        let (conn, org_id, user_id) = fixture();
        let create_enabled = |name: &str, repository: &str| {
            let mut input = request();
            input.name = name.into();
            input.config = serde_json::json!({"outputs":["nexusmind"],"repository":repository});
            input.budgets = serde_json::json!({
                "wall_time_seconds":300,
                "max_definition_concurrency":1,
                "max_repository_concurrency":1,
                "max_organization_concurrency":4
            });
            let created =
                queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &input)
                    .unwrap();
            queries::validate_autonomous_agent_definition(
                &conn,
                &org_id,
                &user_id,
                &created.definition.id,
            )
            .unwrap();
            queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
                .unwrap();
            created.definition.id
        };
        let first_definition = create_enabled("QA one", "acme/shared");
        let second_definition = create_enabled("QA two", "acme/shared");
        let other_definition = create_enabled("QA other", "acme/other");
        for (definition, occurrence) in [
            (&first_definition, "repo-1"),
            (&second_definition, "repo-2"),
            (&other_definition, "repo-3"),
        ] {
            queries::enqueue_autonomous_agent_run(
                &conn, &org_id, definition, "manual", occurrence, None, None,
            )
            .unwrap();
        }
        conn.execute(
            "UPDATE autonomous_agent_runs SET created_at=CASE occurrence_key
                WHEN 'repo-1' THEN '2026-01-01 00:00:00'
                WHEN 'repo-2' THEN '2026-01-01 00:00:01'
                ELSE '2026-01-01 00:00:02' END
             WHERE org_id=?1",
            [&org_id],
        )
        .unwrap();
        queries::save_autonomous_runtime_health(
            &conn,
            &crate::automation::runtime::RuntimeHealth {
                status: "ready".into(),
                reason_code: None,
                claude_version: None,
                checked_at: None,
                last_success_at: None,
                last_failure_at: None,
            },
        )
        .unwrap();

        let first = queries::claim_next_autonomous_agent_run(&conn, "worker-a", 60)
            .unwrap()
            .unwrap();
        let second = queries::claim_next_autonomous_agent_run(&conn, "worker-b", 60)
            .unwrap()
            .unwrap();
        // Repository concurrency is per agent: another agent on acme/shared is not blocked.
        assert_eq!(first.run.definition_id, first_definition);
        assert_eq!(second.run.definition_id, second_definition);
        let third = queries::claim_next_autonomous_agent_run(&conn, "worker-c", 60)
            .unwrap()
            .unwrap();
        assert_eq!(third.run.definition_id, other_definition);
    }

    #[test]
    fn organization_kill_switch_stops_leasing_and_cancels_active_work() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        queries::validate_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
        )
        .unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
            .unwrap();
        queries::enqueue_autonomous_agent_run(
            &conn,
            &org_id,
            &created.definition.id,
            "manual",
            "kill",
            None,
            None,
        )
        .unwrap();
        queries::save_autonomous_runtime_health(
            &conn,
            &crate::automation::runtime::RuntimeHealth {
                status: "ready".into(),
                reason_code: None,
                claude_version: None,
                checked_at: None,
                last_success_at: None,
                last_failure_at: None,
            },
        )
        .unwrap();
        let claim = queries::claim_next_autonomous_agent_run(&conn, "worker", 60)
            .unwrap()
            .unwrap();
        queries::start_autonomous_agent_run(
            &conn,
            &org_id,
            &claim.run.id,
            &claim.attempt_id,
            &claim.claim_token,
        )
        .unwrap();
        assert!(queries::record_automation_callback(
            &conn,
            &org_id,
            &claim.attempt_id,
            "callback-1",
            "payload-a",
        )
        .unwrap());
        assert!(!queries::record_automation_callback(
            &conn,
            &org_id,
            &claim.attempt_id,
            "callback-1",
            "payload-a",
        )
        .unwrap());
        assert!(queries::record_automation_callback(
            &conn,
            &org_id,
            &claim.attempt_id,
            "callback-1",
            "payload-b",
        )
        .is_err());
        queries::patch_autonomous_agent_org_settings(&conn, &org_id, Some(false), None).unwrap();
        assert_eq!(
            queries::get_autonomous_agent_run(&conn, &org_id, &claim.run.id)
                .unwrap()
                .unwrap()
                .status,
            "cancelled"
        );
        assert!(
            queries::claim_next_autonomous_agent_run(&conn, "worker", 60)
                .unwrap()
                .is_none()
        );
        assert!(queries::record_automation_callback(
            &conn,
            &org_id,
            &claim.attempt_id,
            "callback-after-stop",
            "payload-c",
        )
        .is_err());
        assert!(queries::finish_autonomous_agent_run(
            &conn,
            &org_id,
            &claim.run.id,
            &claim.attempt_id,
            "succeeded",
            &serde_json::json!({}),
        )
        .is_err());
        assert_eq!(
            queries::get_autonomous_agent_run(&conn, &org_id, &claim.run.id)
                .unwrap()
                .unwrap()
                .status,
            "cancelled"
        );
    }

    #[test]
    fn findings_list_newest_first_regardless_of_updates() {
        let (conn, org_id, user_id) = fixture();
        let created = queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request()).unwrap();
        queries::validate_autonomous_agent_definition(&conn, &org_id, &user_id, &created.definition.id).unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled").unwrap();
        let run = queries::enqueue_autonomous_agent_run(&conn, &org_id, &created.definition.id, "manual", "order", None, None).unwrap().unwrap();
        let ids: Vec<String> = ["a", "b", "c"].iter().map(|fp| queries::upsert_redacted_autonomous_agent_finding(&conn, &org_id, &created.definition.id, &run.id, fp, fp, "low", "s", &serde_json::json!({})).unwrap().id).collect();
        // Same-second inserts must still come back newest first, and updating the oldest must not move it.
        queries::patch_autonomous_agent_finding(&conn, &org_id, &ids[0], "resolved").unwrap();
        let listed: Vec<String> = queries::list_autonomous_agent_findings(&conn, &org_id).unwrap().into_iter().map(|f| f.id).collect();
        assert_eq!(listed, vec![ids[2].clone(), ids[1].clone(), ids[0].clone()]);
    }

    #[test]
    fn finding_reads_mutations_and_retries_quarantine_legacy_rows() {
        let (conn, org_id, user_id) = fixture();
        let created = queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request()).unwrap();
        queries::validate_autonomous_agent_definition(&conn, &org_id, &user_id, &created.definition.id).unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled").unwrap();
        let run = queries::enqueue_autonomous_agent_run(&conn, &org_id, &created.definition.id, "manual", "redaction", None, None).unwrap().unwrap();
        let legacy = queries::upsert_autonomous_agent_finding(&conn, &org_id, &created.definition.id, &run.id, "legacy", "Canary", "high", "ROTATED_CANARY", &serde_json::json!({"evidence":"ROTATED_CANARY"})).unwrap();
        assert!(queries::get_autonomous_agent_finding(&conn, &org_id, &legacy.id).unwrap().is_none());
        assert!(queries::patch_autonomous_agent_finding(&conn, &org_id, &legacy.id, "resolved").unwrap().is_none());
        conn.execute("INSERT INTO autonomous_agent_deliveries(id,org_id,run_id,finding_id,channel,status,idempotency_key) VALUES('legacy-delivery',?1,?2,?3,'github_issue','failed','legacy-key')", rusqlite::params![org_id,run.id,legacy.id]).unwrap();
        assert!(queries::retry_autonomous_agent_delivery(&conn, &org_id, "legacy-delivery").unwrap().is_none());
        let delivery_status: String = conn.query_row("SELECT status FROM autonomous_agent_deliveries WHERE id='legacy-delivery'", [], |row| row.get(0)).unwrap();
        assert_eq!(delivery_status, "failed");
        assert!(queries::list_autonomous_agent_findings(&conn, &org_id).unwrap().is_empty());
        let safe = queries::upsert_redacted_autonomous_agent_finding(&conn, &org_id, &created.definition.id, &run.id, "safe", "Safe", "low", "[REDACTED]", &serde_json::json!({"evidence":"[REDACTED]"})).unwrap();
        assert!(queries::get_autonomous_agent_finding(&conn, &org_id, &safe.id).unwrap().is_some());
        assert_eq!(queries::list_autonomous_agent_findings(&conn, &org_id).unwrap().len(), 1);
        queries::append_autonomous_agent_event(&conn, &org_id, &run.id, "legacy", &serde_json::json!({"canary":"ROTATED_CANARY"})).unwrap();
        queries::append_redacted_autonomous_agent_event(&conn, &org_id, &run.id, "run.started", &serde_json::json!({"worker":"local"})).unwrap();
        let events = queries::list_autonomous_agent_events(&conn, &org_id, &run.id).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "run.started");
    }

    #[test]
    fn retention_removes_old_terminal_runs_and_resolved_findings() {
        let (conn, org_id, user_id) = fixture();
        let created =
            queries::create_autonomous_agent_definition(&conn, &org_id, &user_id, &request())
                .unwrap();
        queries::validate_autonomous_agent_definition(
            &conn,
            &org_id,
            &user_id,
            &created.definition.id,
        )
        .unwrap();
        queries::set_autonomous_agent_status(&conn, &org_id, &created.definition.id, "enabled")
            .unwrap();
        let run = queries::enqueue_autonomous_agent_run(
            &conn,
            &org_id,
            &created.definition.id,
            "manual",
            "retention",
            None,
            None,
        )
        .unwrap()
        .unwrap();
        let finding = queries::upsert_redacted_autonomous_agent_finding(
            &conn,
            &org_id,
            &created.definition.id,
            &run.id,
            "old",
            "Old",
            "low",
            "Old",
            &serde_json::json!({}),
        )
        .unwrap();
        queries::patch_autonomous_agent_finding(&conn, &org_id, &finding.id, "resolved").unwrap();
        conn.execute("UPDATE autonomous_agent_runs SET status='succeeded',finished_at='2000-01-01 00:00:00' WHERE id=?1",[&run.id]).unwrap();
        conn.execute(
            "UPDATE autonomous_agent_findings SET updated_at='2000-01-01 00:00:00' WHERE id=?1",
            [&finding.id],
        )
        .unwrap();
        assert_eq!(
            queries::cleanup_autonomous_agent_retention(&conn).unwrap(),
            1
        );
        assert!(queries::get_autonomous_agent_run(&conn, &org_id, &run.id)
            .unwrap()
            .is_none());
    }
}
