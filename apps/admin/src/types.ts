export interface Org {
  id: string
  name: string
  slug: string
  created_at: string
}

export interface AgentEventSettings {
  resolve_issues: boolean
  review_prs: boolean
  respond_comments: boolean
  auto_index: boolean
  scanner: boolean
}

export interface OrgSettings {
  events: AgentEventSettings
  retention_days?: number | null
  custom_instructions?: string | null
  min_password_length?: number | null
  announcement?: string | null
  announcement_type?: string | null
  logo_url?: string | null
}

export interface User {
  id: string
  org_id: string
  email: string
  name: string
  role: string
  status: 'active' | 'invited' | 'suspended'
  created_at: string
  last_active?: string | null
  disabled_at?: string | null
  // v32 admin note (admin-only, never returned to agents)
  admin_note?: string | null
  // v33 last login tracking
  last_login_at?: string | null
  // permissions derived from the user's role (returned by /me)
  permissions?: string[]
}

export interface CustomRole {
  id: string
  org_id: string | null
  name: string
  display_name: string
  description: string | null
  extends: string[]
  permissions: string[]
  color: string | null
  icon: string | null
  version: number
  enabled: boolean
  is_template: boolean
  created_at: string
  updated_at: string
}

export interface AuthSession {
  org: Org
  user: User
}

export type AutonomousAgentTemplateKey = 'qa' | 'github_issue_resolver' | 'github_pr_reviewer' | 'lead_generation' | 'judge' | 'ai_content_manager' | 'ux_review' | 'product_strategist' | 'domain_research' | 'error_audit' | 'business_automation'
export interface AutonomousAgentTemplate { key: AutonomousAgentTemplateKey; version: number; name: string; description: string; capabilities: string[]; default_budgets: Record<string, unknown>; config_schema:Record<string,unknown>; workflow:string[] }
export interface AutonomousAgentDefinition { id:string; org_id:string; name:string; description:string|null; template_key:AutonomousAgentTemplateKey; template_version:number; status:'disabled'|'enabled'|'archived'; current_revision:number; created_by:string; created_at:string; updated_at:string; validation_status:'pending'|'valid'|'invalid' }
export interface AutonomousAgentRevision { id:string; definition_id:string; revision:number; config:Record<string,unknown>; config_hash:string; capabilities:string[]; budgets:Record<string,unknown>; policy_generation:number; validation_status:'pending'|'valid'|'invalid'; validation:Record<string,unknown>|null; validated_at:string|null; created_by:string; created_at:string }
export interface AutonomousAgentDetail extends AutonomousAgentDefinition { revision: AutonomousAgentRevision; judge_repositories?: string[] }
export interface AutonomousAgentSchedule { id:string; definition_id:string; kind:'manual'|'daily'|'interval'|'weekly'; expression:string|null; timezone:string; misfire_policy:'run_once'|'skip'; next_run_at:string|null; enabled:boolean; created_at:string; updated_at:string }
export interface AutonomousAgentRun { trigger_origin?:{kind:string;delivery_id?:string;scan_id?:string;source_run_id?:string}|null; id:string; definition_id:string; revision_id:string; trigger_kind:string; occurrence_key:string; scheduled_for:string|null; snapshot_sha:string|null; status:string; budget:Record<string,unknown>; started_at:string|null; finished_at:string|null; created_at:string; archived_at:string|null }
export interface QAScenarioResult { project_id:string|null; application:string; environment:string; run_id:string; attempt_id?:string; key:string; description:string; status:'passed'|'failed'|'blocked'; evidence:unknown; tested_at:string; checkpoint?:boolean }
export interface QABatchPlan { run_id?:string;attempt_id:string;key:string;description:string;reason:string;status:string;planned_at:string }
export interface QAScenarioInventory {project_id:string|null;application:string;environment:string;module:string;key:string;description:string;critical:boolean;last_status:'passed'|'failed'|'blocked'|null;last_tested_at:string|null;blocker_changed:boolean}
export interface QAScenarioInventorySummary {application:string;environment:string;total:number;never_tested:number;passed:number;failed:number;blocked:number;blocker_changed:number}
export interface QACoveragePage { scenarios: QAScenarioResult[]; checkpoints: QAScenarioResult[]; plans: QABatchPlan[]; inventory:QAScenarioInventory[]; inventory_summary:QAScenarioInventorySummary[]; next_cursor: string | null; next_checkpoint_cursor:string|null; next_plan_cursor:string|null; next_inventory_cursor:string|null }
export interface AutonomousRuntimeHealth { status:'ready'|'degraded'|'reauth_required'|'unavailable'; reason_code:string|null; claude_version:string|null; checked_at:string|null; last_success_at:string|null; last_failure_at:string|null }
export interface PiRuntimeHealth { status:'ready'|'blocked'|'unavailable'; reason_code:string|null }
export interface AutonomousAgentConnector { id:string; kind:'github_app'|'slack'|'target_secret'|'linkedin'|BusinessConnectorKind; name:string; metadata:Record<string,unknown>; scopes:string[]; health:string; revocation_generation:number; secret_configured:boolean; created_at:string; updated_at:string }
export interface AutonomousAgentFinding { id:string;definition_id:string;run_id:string;fingerprint:string;title:string;severity:string;status:string;summary:string;evidence:Record<string,unknown>;occurrence_count:number;created_at:string;updated_at:string }
export interface AutonomousAgentDelivery { id:string;run_id:string;finding_id:string|null;channel:string;status:string;external_id:string|null;external_url:string|null;attempts:number;last_error_code:string|null;created_at:string;updated_at:string }
export interface AutonomousAgentEvent { sequence:number;kind:string;payload:Record<string,unknown>;created_at:string }
/** F1 verification gate: one check of a report (command in the sandbox or CI check). */
export interface VerificationCheck { name:string;status:'PASS'|'FAIL'|'SKIP'|'ERROR';duration_ms?:number;artifact?:string|null }
export interface VerificationReport { schema_version:number;task_id:string;head_sha:string;passed:boolean;checks:VerificationCheck[];blocking_failures:string[];eligible_for_merge:boolean;human_approval_required:boolean }
export interface StoredVerificationReport { head_sha:string;created_at:string;report:VerificationReport }
export interface AutonomousAgentTarget { id:string;definition_id:string;kind:string;name:string;config:Record<string,unknown>;credential_connector_id:string|null;enabled:boolean;created_at:string;updated_at:string }
export interface QaRepositoryGrant { repository:string;can_read:boolean;can_publish:boolean }
export interface QaProjectRepositories { candidates:string[];grants:QaRepositoryGrant[] }
export interface AutonomousAgentOrgSettings { enabled:boolean;retention_days:number }
export interface AutonomousAgentMetrics { queued:number;running:number;blocked:number;open_findings:number;failed_deliveries:number;dead_letters:number;estimated_cost_usd:number }

export interface Memory {
  id: string
  org_id: string
  user_id: string
  project: string
  tool: string
  content: string
  tags: string[]
  created_at: string
  // v2 fields
  title?: string
  type?: string
  scope?: string
  topic_key?: string
  session_id?: string
  revision_count?: number
  normalized_hash?: string
  project_id?: string
  // v17 soft-archive
  archived_at?: string | null
  // v19 pinning
  pinned?: boolean
  // v25 collections
  collection_id?: string | null
  // v29 admin note (admin-only, never returned to agents)
  admin_note?: string | null
  // v30 scheduled deletion
  delete_after?: string | null
}

export interface Project {
  id: string
  org_id: string
  name: string
  description: string | null
  parent_id: string | null
  created_at: string
  archived_at?: string | null
  /** Owning client. null/absent = an internal u2s project (not unassigned). */
  client_id?: string | null
}

export interface ProjectMember {
  id: string
  project_id: string
  user_id: string
  email: string
  name: string
  role: string
  created_at: string
}

// ── Clients (consultancy grouping) ────────────────────────────────────────────

export type ClientStatus = 'active' | 'paused' | 'offboarded'

/** The statuses a client may hold — mirrors backend `CLIENT_STATUSES`. */
export const CLIENT_STATUSES: ClientStatus[] = ['active', 'paused', 'offboarded']

/** A client of the consultancy. Sits between the org and its projects. */
export interface Client {
  id: string
  org_id: string
  name: string
  slug: string
  status: ClientStatus
  archived_at?: string | null
  created_at: string
}

export interface ClientMember {
  id: string
  client_id: string
  user_id: string
  email: string
  name: string
  role: string
  created_at: string
}

export interface AuditEntry {
  id: string
  org_id: string
  user_id: string
  timestamp: string
  action: string
  resource_type: string
  resource_id: string | null
  metadata: Record<string, unknown>
}

export interface OrgStats {
  total_memories: number
  active_users_24h: number
  searches_today: number
  top_tools: { tool: string; count: number }[]
}

export interface ApiError {
  error: string
  code: string
}

export interface MemoryFilters {
  user_id?: string
  tool?: string
  project?: string
  type?: string
  scope?: string
  session_id?: string
  limit?: number
  offset?: number
  include_archived?: boolean
  /** ISO 8601 date string (e.g. "2025-01-01"). Only memories created on or after this date. */
  from_date?: string
  /** ISO 8601 date string (e.g. "2025-01-31"). Only memories created on or before this date (inclusive). */
  to_date?: string
  /** When set, only memories belonging to this collection are returned. */
  collection_id?: string
}

export interface UsageStats {
  memories: number
  sessions: number
  users: number
  projects: number
  code_repos: number
}

// ── Usage Metrics (tokens + execution time) ───────────────────────────────────
//
// Backs the Usage page. Mirrors the backend `usage-metrics` contract: a rollup
// at one of four levels (task → project → client → org), each row keyed by the
// grouped entity plus additive token/time/count aggregates, and org-wide totals.

/** The additive rollup granularities the summary can be grouped by. */
export type UsageLevel = 'task' | 'project' | 'client' | 'org' | 'model' | 'user' | 'agent'

/** Time-bucket granularities of `GET /v1/usage/timeseries`. */
export type UsageBucketSize = 'hour' | 'day' | 'week'

/** One rollup row. `key_id`/`key_name` identify the grouped entity at `level`. */
export interface UsageSummaryRow {
  key_id: string | null
  key_name: string
  tokens_in: number
  tokens_out: number
  tokens_total: number
  duration_ms: number
  event_count: number
  /** USD; only agent runs carry a cost. */
  cost_usd: number
}

/**
 * One time bucket. `bucket_ts` is the bucket's leading edge in the same
 * lexicographically-sortable shape the backend stores: `YYYY-MM-DD` for
 * day/week, `YYYY-MM-DD HH` for hour.
 */
export interface UsageBucket {
  bucket_ts: string
  tokens_in: number
  tokens_out: number
  tokens_total: number
  duration_ms: number
  event_count: number
  cost_usd: number
}

/**
 * Response of `GET /v1/usage/timeseries`. Only non-empty buckets are returned —
 * the caller gap-fills against the range it requested.
 */
export interface UsageTimeseriesResponse {
  bucket: UsageBucketSize
  buckets: UsageBucket[]
}

/** Response of `GET /v1/usage/summary` — rows plus org-wide totals. */
export interface UsageSummaryResponse {
  rows: UsageSummaryRow[]
  totals: {
    tokens_in: number
    tokens_out: number
    tokens_total: number
    duration_ms: number
    event_count: number
    cost_usd: number
  }
}

export interface DashboardData {
  stats: OrgStats
  usage: UsageStats | null
  trends: MemoryTrends
  activity: AuditEntry[]
  agent_activity: AgentActivity[] | null
  heatmap: HeatmapDay[] | null
  contributors: ContributorStat[] | null
  health: { total_memories: number; duplicate_count: number; stale_count: number; untagged_count: number } | null
  users: User[] | null
  onboarding: OnboardingStatus | null
  conventions: Convention[] | null
  availability: DashboardAvailability
}

export interface DashboardAvailability {
  usage: boolean
  users: boolean
  onboarding: boolean
  agent_activity: boolean
  health: boolean
  contributors: boolean
  heatmap: boolean
  conventions: boolean
}

export interface AuditFilters {
  user_id?: string
  action?: string
  resource_type?: string
  resource_id?: string
  from?: string
  to?: string
  search?: string
  limit?: number
  offset?: number
}

export type ProjectAccess =
  | { type: 'all' }
  | { type: 'specific'; project_ids: string[] }

export interface CodeProject {
  id: string
  org_id: string
  name: string
  root_path: string
  repo_url: string | null
  file_count: number
  chunk_count: number
  last_indexed: string | null
  created_at: string
  reindex_interval_hours?: number | null
  last_indexed_at?: string | null
  last_index_error?: string | null
  indexed_files_count?: number | null
  index_status?: string | null
  archived_at?: string | null
  /** v34: glob-like patterns to exclude from indexing */
  exclude_patterns?: string[]
}

export interface RetentionPreview {
  would_delete: number
  retention_days: number | null
}

export interface CodeIndexResponse {
  project: string
  status: string
  file_count: number
  chunk_count: number
  last_indexed: string
}

export interface FacetCount {
  value: string
  count: number
}

export interface MemoryFacets {
  types: FacetCount[]
  scopes: FacetCount[]
  projects: FacetCount[]
}

export interface BulkDeleteResponse {
  deleted: number
}

export interface CodeSearchResult {
  file_path: string
  symbol: string | null
  start_line: number
  end_line: number
  content: string
  score: number
  /**
   * The compact text that was embedded for this chunk — symbol name + signature
   * + doc-comment. Optional/backward-compatible: an older backend omits it, so
   * every read site must tolerate it being absent.
   */
  skeleton?: string
}

/**
 * One ranked distinct file path from `POST /v1/code/locate` — the lean,
 * token-cheap "jump to the right file" view. A file's `score` is its single
 * best-scoring chunk; `top_symbol` is that chunk's symbol (null if none).
 */
export interface LocateResult {
  file_path: string
  top_symbol: string | null
  score: number
}

export interface SessionSummary {
  id: string
  org_id: string
  project: string
  directory: string
  started_at: string
  ended_at: string | null
  summary: string | null
  memory_count: number
}

export interface Webhook {
  id: string
  org_id: string
  name: string
  target_url: string
  secret: string | null
  events: string[]
  active: boolean
  created_at: string
}

export interface CreateWebhookRequest {
  name: string
  target_url: string
  secret?: string
  events?: string[]
}

export interface UpdateWebhookRequest {
  active?: boolean
  secret?: string
  events?: string[]
}

export interface UserSummary {
  id: string
  email: string
  name: string
  role: string
}

export interface GlobalSearchResult {
  memories: Memory[]
  users: UserSummary[]
  projects: Project[]
  policies: Policy[]
  conventions: Convention[]
  /** Additive facet. Empty — never a 403 — for a caller without `sdd:read`
   *  (design.md A4). An older backend omits the key entirely, so every read site
   *  must default it to `[]`. */
  sdd_changes: SddChangeSummary[]
  /** The living specifications. Gated on exactly the same `sdd:read` as
   *  `sdd_changes` — empty, never a 403 — and likewise absent from an older
   *  backend's response, so read sites must default it to `[]`. */
  sdd_specs: SddSpecSummary[]
}

export interface DailyCount {
  date: string  // "YYYY-MM-DD"
  count: number
}

export interface NameCount {
  name: string
  count: number
}

export interface MemoryTrends {
  daily_counts: DailyCount[]
  by_type: NameCount[]
  by_project: NameCount[]
  total: number
  this_week: number
  this_month: number
}

export interface ProjectEventOverrides {
  resolve_issues?: boolean
  review_prs?: boolean
  respond_comments?: boolean
  auto_index?: boolean
  scanner?: boolean
}

export interface UpdateProjectEventOverridesRequest {
  overrides: ProjectEventOverrides
}

export interface ApiKeyWithUser {
  id: string
  user_id: string
  user_name: string
  user_email: string
  label: string
  last_used: string | null
  created_at: string
  revoked: boolean
  expires_at: string | null
  // v32 usage tracking
  times_used?: number
  last_used_at?: string | null
}

export interface OnboardingItem {
  key: string
  label: string
  description: string
  done: boolean
}

export interface OnboardingStatus {
  items: OnboardingItem[]
}

export interface WebhookTestResult {
  success: boolean
  status_code: number | null
  error: string | null
}

export interface WebhookDelivery {
  id: string
  webhook_id: string
  org_id: string
  event_type: string
  payload: string
  status_code: number | null
  success: boolean
  error: string | null
  delivered_at: string
}

export interface InviteLinkResponse {
  token: string
  invite_url: string
  expires_at: string
  role: string
}

export interface ImportMemory {
  content: string
  project?: string
  scope?: string
  type?: string
  tags?: string[]
  session_id?: string
}

export interface ImportMemoriesResponse {
  imported: number
  skipped: number
  errors: string[]
}

export interface AgentActivity {
  tool: string
  total_memories: number
  memories_last_24h: number
  memories_last_7d: number
  last_seen: string
}

export interface HeatmapDay {
  day: string    // "YYYY-MM-DD"
  count: number
}

export interface ContributorStat {
  user_id: string
  memory_count: number
  last_activity: string
  user_name: string | null
  user_email: string | null
}

export interface MergeMemoriesRequest {
  keep_id: string
  merge_id: string
}

export interface BulkTagRequest {
  ids: string[]
  action: 'add' | 'remove'
  tag: string
}

export interface BulkTagResponse {
  updated: number
}

export interface NotificationItem {
  id: string
  message: string
  action: string
  resource_type: string | null
  created_at: string
  actor: string | null
}

export interface ProjectStats {
  total_memories: number
  memories_this_week: number
  last_memory_at: string | null
  top_tags: string[]
}

// ── Collections ───────────────────────────────────────────────────────────────

export interface Collection {
  id: string
  org_id: string
  name: string
  description?: string | null
  created_at: string
  memory_count?: number | null
}

export interface AssignCollectionRequest {
  collection_id: string | null
}

export interface RenameTagResponse {
  updated_count: number
}

export interface RetryDeliveryResponse {
  delivery_id: string
  status: string
}

export interface ImportConfigResponse {
  applied_fields: string[]
  skipped_fields: string[]
}

// ── Policies ──────────────────────────────────────────────────────────────────

export interface Policy {
  id: string
  org_id: string
  name: string
  rule_type: 'model_whitelist' | 'budget_limit' | 'pii_redact'
  config: Record<string, unknown>
  enabled: boolean
  created_at: string
  updated_at: string
}

export interface CreatePolicyRequest {
  name: string
  rule_type: 'model_whitelist' | 'budget_limit' | 'pii_redact'
  config: Record<string, unknown>
  enabled?: boolean
}

export interface UpdatePolicyRequest {
  name?: string
  enabled?: boolean
}

export interface Convention {
  id: number
  org_id: string
  project_id?: string | null
  title: string
  content: string
  category: string
  weight: number
  tags: string[]
  created_at: string
  updated_at: string
  archived_at?: string | null
}

export interface CreateConventionRequest {
  title: string
  content: string
  category?: string
  weight?: number
  tags?: string[]
  project_id?: string
}

export interface UpdateConventionRequest {
  title?: string
  content?: string
  category?: string
  weight?: number
  tags?: string[]
  /**
   * Project scope. Three states, and the difference matters: omit the key to
   * leave the scope untouched, send `null` to make the convention org-wide,
   * send an id to scope it to that project.
   */
  project_id?: string | null
}

// ── Code Knowledge Graph (v41/v42) ────────────────────────────────────────────

export interface GraphNode {
  id: number
  type: string
  name: string
  qualified_name: string
  file_path: string | null
  start_line?: number | null
  end_line?: number | null
  language?: string | null
}

export interface GraphEdge {
  id: number
  from_id: number
  to_id: number
  type: string
}

export interface CodeGraph {
  project: string
  node_count: number
  edge_count: number
  nodes: GraphNode[]
  edges: GraphEdge[]
}

export interface CodeSnippet {
  file_path: string
  symbol: string | null
  language: string | null
  start_line: number
  end_line: number
  content: string
}

// ── Memory Knowledge Graph (v45+) ─────────────────────────────────────────────

export interface MemGraphNode {
  id: string        // namespaced: "memory:uuid", "project:uuid", "tag:name", etc.
  type: string      // "Memory" | "Project" | "Session" | "User" | "Collection" | "Tag" | "AuditEvent"
  label: string     // display label (truncated content, name, etc.)
}

export interface MemGraphEdge {
  id: string
  from_id: string
  to_id: string
  type: string      // "belongs_to" | "in_session" | "created_by" | "in_collection" | "tagged" | "performed_by" | "targets" | "child_of"
}

/**
 * One project that contributed to a memory-graph response. The backend
 * picks a stable color from its 8-color palette (FNV-1a hash of the id,
 * mod 8) and ships it here so the frontend never has to know the palette.
 */
export interface ProjectGraphInfo {
  id: string
  name: string
  color: string          // CSS hex like "#2997ff"
  parent_id: string | null
}

export interface MemoryGraphResponse {
  project: string
  node_count: number
  edge_count: number
  nodes: MemGraphNode[]
  edges: MemGraphEdge[]
  /**
   * Projects that contributed to this response. For a family-scoped fetch
   * (via `?project_id=...`), this is the resolved family (root + descendants).
   * For a legacy single-project fetch (`?project=name`), it's a one-element
   * array. The frontend uses this to color the legend and to set per-node
   * border colors by the memory's owning project.
   */
  projects: ProjectGraphInfo[]
}

// ── Postgres backups (admin) ──────────────────────────────────────────────────

export type BackupKind = 'manual' | 'scheduled' | string
export type BackupStatus = 'pending' | 'running' | 'completed' | 'failed' | string

export interface Backup {
  id: string
  org_id: string
  created_at: string
  kind: BackupKind
  status: BackupStatus
  size_bytes: number
  metadata?: Record<string, unknown> | null
}

export interface BackupTableInfo {
  table_name: string
  row_count: number
}

export interface BackupDetail extends Backup {
  table_list: BackupTableInfo[]
}

export interface BackupRestoreSummary {
  backup_id: string
  restored_at: string
  tables_restored: number
  rows_restored: number
}

// ── Harness Library (admin) ───────────────────────────────────────────────────

export interface HarnessVersionSummary {
  id: string
  version: string
  manifest_hash: string
  targets: string[]
  format?: HarnessFormat
  warning_metadata?: Record<string, unknown> | null
  status: string
  published_at: string
}

export type HarnessFormat = 'agent' | 'skill' | 'command' | 'hook' | 'output_style' | 'claude_code_plugin' | 'theme'
export interface AgentRuntimeComponent {
  id: string
  kind: 'instructions' | 'skill' | 'script' | 'plugin' | 'extension' | 'prompt_template' | 'mcp'
  enabled?: boolean
  tools?: string[]
  files?: Record<string, string>
  server?: { command?: string; args?: string[]; url?: string; env?: Record<string, string>; headers?: Record<string, string> }
}
export interface AgentRuntimeConfig {
  nexusmind_profile?: string
  acknowledge_executable?: boolean
  harnesses?: { id: string; version: string; manifest_hash: string; components: string[] }[]
  components?: AgentRuntimeComponent[]
}

export type HarnessComponentKind = 'file' | 'folder' | 'plugin_marketplace' | 'theme_json'

export interface HarnessOwner {
  id: string
  name: string
  email: string
}

export interface HarnessManifestEntry {
  kind: 'file'
  path: string
  media_type: string
  size_bytes: number
  sha256: string
  content?: string
}

export interface HarnessManifestComponent {
  kind: HarnessComponentKind
  path: string
  media_type?: string
  size_bytes?: number
  sha256?: string
  content?: string
  entries?: HarnessManifestEntry[]
}

export interface HarnessManifest {
  schema_version: '1.1'
  targets: Array<'claude' | 'codex' | 'cursor' | 'pi'>
  format: HarnessFormat
  components: HarnessManifestComponent[]
  provenance: { source: string }
  security: { requires_approval: true; executable?: boolean; secret_scan_status?: 'passed' }
}

export interface Harness {
  id: string
  org_id: string
  project_id?: string | null
  slug: string
  name: string
  description?: string | null
  visibility: string
  status: string
  created_by: string
  owner_user_id: string
  owner?: HarnessOwner | null
  created_at: string
  updated_at: string
  latest_version?: HarnessVersionSummary | null
}

export interface CreateHarnessRequest {
  initial_version?: PublishHarnessVersionRequest
  slug: string
  name: string
  description?: string
  project_id?: string
  visibility?: string
  owner_user_id?: string
}

export interface PublishHarnessVersionRequest {
  version: string
  manifest: HarnessManifest | Record<string, unknown>
  manifest_hash?: string
}

export interface HarnessVersion {
  id: string
  harness_id: string
  version: string
  manifest: Record<string, unknown>
  manifest_hash: string
  targets: string[]
  format?: HarnessFormat
  provenance: Record<string, unknown>
  status: string
  published_by: string
  published_at: string
  revoked_at?: string | null
}

export interface HarnessApprovalRequest {
  target_tool: string
  target_scope: string
  manifest_hash: string
  metadata?: Record<string, unknown>
}

export interface HarnessInstallResultRequest {
  approval_id: string
  manifest_hash: string
  status: string
  metadata?: Record<string, unknown>
}

export interface HarnessApproval {
  id: string
  org_id: string
  user_id: string
  harness_version_id: string
  target_tool: string
  target_scope: string
  manifest_hash: string
  status: string
  metadata: Record<string, unknown>
  approved_at: string
}

export interface HarnessDownloadResponse {
  harness_id: string
  version: string
  manifest: Record<string, unknown>
  manifest_hash: string
  approval_required: boolean
}

export interface HarnessRecommendation {
  harness_id: string
  version: string
  name: string
  description?: string | null
  targets: string[]
  owner?: HarnessOwner | null
  format?: HarnessFormat
  warning_metadata?: Record<string, unknown> | null
  manifest_hash: string
  approval_required: boolean
  download_url: string
  required_permissions: string[]
}

export interface CreateHarnessConfigReviewRequest {
  source_tool: string
  redacted_config: Record<string, unknown>
  redaction_report: Record<string, unknown>
  content_hash: string
  status?: string
}

export interface HarnessConfigReviewAuthor {
  id: string
  name: string
  email: string
}

export interface HarnessConfigReview {
  id: string
  org_id: string
  user_id: string
  source_tool: string
  redacted_config: Record<string, unknown>
  redaction_report: Record<string, unknown>
  content_hash: string
  status: string
  created_at: string
  shared_at?: string | null
  author?: HarnessConfigReviewAuthor | null
}

export interface HarnessConfigReviewComment {
  id: string
  org_id: string
  review_id: string
  user_id: string
  body: string
  created_at: string
  author?: HarnessConfigReviewAuthor | null
}

export interface CreateHarnessConfigReviewCommentRequest {
  body: string
}

// ── Team Tasks (admin UI) ─────────────────────────────────────────────────────

export type TaskStatus = 'backlog' | 'todo' | 'in_progress' | 'in_review' | 'done' | 'cancelled'
export type TaskPriority = 'low' | 'medium' | 'high' | 'urgent'

export interface TaskAssignee {
  id: string
  name: string
  email: string
}

export interface Task {
  id: string
  org_id: string
  project: string
  title: string
  description?: string | null
  status: TaskStatus
  priority: TaskPriority
  due_date?: string | null
  parent_id?: string | null
  sprint_id?: string | null
  created_by: string
  created_at: string
  updated_at: string
  archived_at?: string | null
  assignees: TaskAssignee[]
  labels: string[]
  comment_count: number
  spec_links: string[]
  subtask_count: number
}

export interface TaskComment {
  id: string
  task_id: string
  user_id: string
  author_name: string
  body: string
  created_at: string
}

export type SprintStatus = 'planned' | 'active' | 'completed'

export interface Sprint {
  id: string
  org_id: string
  project: string
  name: string
  goal?: string | null
  starts_at?: string | null
  ends_at?: string | null
  status: SprintStatus
  created_by: string
  created_at: string
  archived_at?: string | null
  task_count: number
}

export interface ListTasksParams {
  project?: string
  assignee?: string
  status?: TaskStatus
  sprint?: string
  label?: string
  parent_id?: string
  include_archived?: boolean
  limit?: number
  offset?: number
}

export interface CreateTaskRequest {
  project: string
  title: string
  description?: string
  status?: TaskStatus
  priority?: TaskPriority
  due_date?: string
  parent_id?: string
  sprint_id?: string
}

export interface PatchTaskRequest {
  title?: string
  description?: string
  status?: TaskStatus
  priority?: TaskPriority
  due_date?: string
  sprint_id?: string
}

export interface AssignTaskRequest {
  user_ids: string[]
}

export interface AddLabelRequest {
  label: string
}

export interface LinkSpecRequest {
  spec_change_name: string
}

export interface ListSprintsParams {
  project?: string
  status?: SprintStatus
  include_archived?: boolean
  limit?: number
  offset?: number
}

export interface CreateSprintRequest {
  project: string
  name: string
  goal?: string
  starts_at?: string
  ends_at?: string
}

// ── SDD Artifacts ─────────────────────────────────────────────────────────────
//
// Hand-written mirrors of `apps/backend/src/models/types.rs`. Three shapes here
// are load-bearing and easy to get wrong:
//
//  1. `SddArtifactDetail` is `#[serde(flatten)]`-ed on the wire — the artifact's
//     own fields are INLINE alongside `change_name`/`project`/`content`. Modelling
//     it as `{ artifact: SddArtifact, ... }` compiles and silently yields
//     `undefined` content at runtime. Hence `extends SddArtifact`.
//  2. `SddRevisionMeta` has NO `content` field, on purpose — the revision *list*
//     endpoint physically cannot leak a 36 KB document.
//  3. `SddArtifact` itself carries no content either; content is fetched by id.

/** Advisory pipeline marker on a change. The artifact inventory — not this — is
 *  the ground truth for what a change actually has. */
export type SddPhase =
  | 'explore' | 'propose' | 'spec' | 'design' | 'tasks' | 'apply' | 'verify' | 'archive'

export type SddStatus = 'active' | 'archived' | 'abandoned'

export type SddArtifactKind =
  | 'exploration' | 'proposal' | 'spec' | 'design' | 'tasks'
  | 'apply-progress' | 'verify-report' | 'archive-report' | 'state'

/** One artifact file within a change. Carries NO content. */
export interface SddArtifact {
  id: string
  change_id: string
  kind: SddArtifactKind
  /** Empty string for every kind except `spec`. Never null. */
  capability: string
  path?: string | null
  latest_revision: number
  created_at: string
  updated_at: string
}

/** An artifact plus the content of its latest revision. Serde-FLATTENED on the
 *  wire: the `SddArtifact` fields arrive inline, not nested under `artifact`. */
export interface SddArtifactDetail extends SddArtifact {
  change_name: string
  project: string
  content?: string | null
  content_hash?: string | null
}

/** A full, immutable revision — with content. */
export interface SddRevision {
  id: string
  artifact_id: string
  revision: number
  content: string
  content_hash: string
  byte_size: number
  git_commit?: string | null
  git_path?: string | null
  source: string
  created_by: string
  created_at: string
}

/** Revision metadata. No `content` field, deliberately. */
export interface SddRevisionMeta {
  id: string
  artifact_id: string
  revision: number
  content_hash: string
  byte_size: number
  git_commit?: string | null
  git_path?: string | null
  source: string
  created_by: string
  created_at: string
}

/** An SDD change — one `openspec/changes/{name}/` folder. */
export interface SddChange {
  id: string
  org_id: string
  project: string
  name: string
  title?: string | null
  status: SddStatus
  phase: SddPhase
  repo_url?: string | null
  repo_ref?: string | null
  sprint_id?: string | null
  created_by: string
  created_at: string
  updated_at: string
  archived_at?: string | null
  /** Metadata-only inventory. Hydrated on list AND detail reads. */
  artifacts: SddArtifact[]
  /** Hydrated on detail reads only. */
  task_links: Task[]
  /** Hydrated on detail reads only. */
  memory_links: Memory[]
}

/** Thin projection carried by `GlobalSearchResult` — no content, no inventory. */
export interface SddChangeSummary {
  id: string
  project: string
  name: string
  title?: string | null
  phase: SddPhase
  status: SddStatus
}

/** An FTS5 hit — a snippet, never the whole document. */
export interface SddSearchHit {
  artifact_id: string
  change_id: string
  change_name: string
  project: string
  kind: SddArtifactKind
  capability: string
  snippet: string
}

export interface ListSddChangesParams {
  project?: string
  status?: SddStatus
  phase?: SddPhase
  sprint_id?: string
  include_archived?: boolean
}

/** Body for `PATCH /v1/sdd/changes/:id`.
 *
 *  The identity tuple `(project, name)` is deliberately absent: the backend
 *  declares `#[serde(deny_unknown_fields)]`, so sending `project` or `name` is a
 *  422, not a silent no-op. A rename is a delete-and-recreate. */
export interface PatchSddChangeRequest {
  title?: string
  status?: SddStatus
  phase?: SddPhase
  sprint_id?: string | null
}

/** Body for `POST /v1/sdd/changes/:id/memories`. */
export interface LinkSddChangeMemoryRequest {
  memory_id: string
  /** `produced` (default) or `informed`. */
  relation?: string
}

// ── SDD Specs — the living specification ──────────────────────────────────────
//
// `openspec/specs/{capability}/spec.md`: the SOURCE OF TRUTH, as opposed to the
// in-flight drafts under `openspec/changes/{name}/`.
//
// A spec is NOT an artifact of a change — it belongs to the project and outlives
// the changes that amend it, so it is its own root entity with its own id, its own
// revision history and its own routes. `last_merged_from_change_*` /
// `merged_from_change_*` are what tie the two trees together.
//
// The same two traps as above: `SddSpecDetail` and `SddSpecMerge` are serde-FLATTENED
// (hence `extends SddSpec`), and `SddSpecRevisionMeta` has no `content` field on
// purpose.

/** One living specification — one `openspec/specs/{capability}/spec.md`. No content. */
export interface SddSpec {
  id: string
  org_id: string
  project: string
  capability: string
  title?: string | null
  path?: string | null
  latest_revision: number
  created_by: string
  created_at: string
  updated_at: string
  archived_at?: string | null
  /** The change whose deltas produced the LATEST revision. Metadata, so the list
   *  read carries it too. */
  last_merged_from_change_id?: string | null
  last_merged_from_change_name?: string | null
}

/** A spec plus the content of its latest revision. FLATTENED on the wire. */
export interface SddSpecDetail extends SddSpec {
  content?: string | null
  content_hash?: string | null
}

/** A spec a change has merged into, and the revision that merge produced.
 *  FLATTENED on the wire. Backs `GET /v1/sdd/changes/:id/specs`. */
export interface SddSpecMerge extends SddSpec {
  merged_revision: number
}

/** A full, immutable spec revision — with content. */
export interface SddSpecRevision {
  id: string
  spec_id: string
  revision: number
  content: string
  content_hash: string
  byte_size: number
  merged_from_change_id?: string | null
  merged_from_change_name?: string | null
  git_commit?: string | null
  git_path?: string | null
  source: string
  created_by: string
  created_at: string
}

/** Spec revision metadata. No `content` field, deliberately. */
export interface SddSpecRevisionMeta {
  id: string
  spec_id: string
  revision: number
  content_hash: string
  byte_size: number
  merged_from_change_id?: string | null
  merged_from_change_name?: string | null
  git_commit?: string | null
  git_path?: string | null
  source: string
  created_by: string
  created_at: string
}

/** Thin projection carried by `GlobalSearchResult`. */
export interface SddSpecSummary {
  id: string
  project: string
  capability: string
  title?: string | null
  latest_revision: number
}

/** One hit from `GET /v1/sdd/search`, which spans BOTH trees. `hit_type` says which
 *  one — a spec hit has no `change_id`, an artifact hit has no `spec_id`. */
export interface SddSearchResult {
  hit_type: 'spec' | 'artifact'
  project: string
  capability: string
  snippet: string
  artifact_id?: string | null
  change_id?: string | null
  change_name?: string | null
  kind?: SddArtifactKind | null
  spec_id?: string | null
  title?: string | null
}

export interface ListSddSpecsParams {
  project?: string
  include_archived?: boolean
}

// ── Knowledge migration ──────────────────────────────────────────────────────

export type MigrationDestinationKind =
  | 'memory'
  | 'convention'
  | 'task'
  | 'sdd_artifact'
  | 'harness'
  | 'harness_config_review'

export type MigrationSourceKind =
  | 'repo-docs'
  | 'git-history'
  | 'claude-memories'
  | 'db-schema'
  | 'noop'

export interface MigrationRun {
  id: string
  org_id: string
  client_id?: string | null
  project_id?: string | null
  source_kind: MigrationSourceKind
  status: string
  source_ref?: string | null
  runner_version?: string | null
  attestation: unknown
  created_by: string
  created_at: string
  updated_at: string
}

/** `client_attested` candidates must be approved one at a time — their
 *  truthfulness rests on somebody's word rather than a verified manifest. */
export type MigrationProvenanceKind = 'client_attested' | 'verified_manifest'

export interface MigrationCandidate {
  id: string
  run_id: string
  source_identity: string
  destination_kind: MigrationDestinationKind
  destination_hint: Record<string, unknown>
  content: string
  source_excerpt?: string | null
  confidence?: number | null
  normalized_metadata: Record<string, unknown>
  attestation: Record<string, unknown>
  provenance_kind: MigrationProvenanceKind
  status: string
  version: number
  indexed_at?: string | null
  created_at: string
  updated_at: string
}

export type MigrationVerdict = 'approved' | 'rejected' | 'restaged'

export interface MigrationReviewAction {
  candidate_id: string
  action: MigrationVerdict
  /** Mandatory: the optimistic-concurrency guard only works if the reviewer
   *  declares the version they actually read. */
  expected_version: number
  reason?: string
}

export interface MigrationReviewResultEntry {
  candidate_id: string
  outcome: string
  new_version?: number
  actual_version?: number
}

export interface MigrationReviewResponse {
  applied: number
  conflicts: number
  results: MigrationReviewResultEntry[]
}

export interface MigrationCommitResultEntry {
  candidate_id: string
  outcome: string
  destination_id?: string
  reason?: string
}

export interface MigrationCommitResponse {
  committed: number
  skipped: number
  failed: number
  indexed: number
  pending_index: number
  results: MigrationCommitResultEntry[]
}

export interface MigrationRunReportEntry {
  candidate_id: string
  source_identity: string
  destination_kind: MigrationDestinationKind
  status: string
  reason?: string
}

export interface MigrationRunReport {
  run_id: string
  staged: number
  approved: number
  rejected: number
  committed: number
  skipped: number
  failed: number
  pending_index: number
  outcomes: MigrationRunReportEntry[]
}

// ── Software factory ─────────────────────────────────────────────────────────
// Mirrors `schemas/factory/action-policy-v1.schema.json` plus the row identity.

export type FactoryAction =
  | 'fix' | 'publish' | 'open_pr' | 'reply' | 'close'
  | 'approve' | 'merge' | 'deploy' | 'notify' | 'recover'

export type FactoryPolicyMode = 'never' | 'manual' | 'criteria' | 'after_fix' | 'after_merge' | 'always'

export type FactoryTaskClass =
  | 'docs' | 'tests' | 'ui' | 'backend' | 'bugfix'
  | 'refactor' | 'migration' | 'infra' | 'security' | 'unknown'

export interface FactoryActionPolicy {
  schema_version: 1
  action: FactoryAction
  mode: FactoryPolicyMode
  scope: { project?: string; task_class?: FactoryTaskClass }
  allow: string[]
  stop: string[]
  version: number
}

export interface FactoryPolicy extends FactoryActionPolicy {
  id: string
  updated_by: string
  updated_at: string
}

/** One task class in the decision-model shadow report (factory F3, OD-5). */
export interface ShadowClassReport {
  task_class: string
  decisions: number
  allowed: number
  settled_allowed: number
  false_low: number
  false_low_rate: number | null
  meets_od5: boolean
}

export interface ShadowReport {
  classes: ShadowClassReport[]
  min_settled_allows: number
  max_false_low_rate: number
}

export type ShadowOutcome = 'pending' | 'clean' | 'high_risk' | 'not_merged' | 'superseded' | 'unresolvable'

export interface ShadowDecision {
  id: string
  repository: string
  pull_number: number
  head_sha: string
  task_class: string
  risk: number
  risk_confidence: number
  verdict: 'allow' | 'hold'
  floor: string | null
  outcome: ShadowOutcome
  outcome_signals: string[]
  merged_at: string | null
  human_label: 'low' | 'high' | null
  created_at: string
}

/** Factory operator digest: everything waiting on a person (F3). */
export interface FactoryHeldMerge { subject: string; reason: string; source: string; created_at: string }
export interface FactoryBlockedRun {
  run_id: string
  agent: string
  template_key: string
  status: string
  reason: string | null
  finished_at: string | null
}
export interface FactoryWaitingTask { id: string; project: string; title: string; status: string; created_at: string }
export interface FactoryApprovedMerge { subject: string; approved_at: string; merges_after: string | null }
export interface FactoryDigest {
  held_merges: FactoryHeldMerge[]
  approved_merges: FactoryApprovedMerge[]
  /** null when the viewer may not read agent runs. */
  blocked_runs: FactoryBlockedRun[] | null
  factory_tasks: FactoryWaitingTask[]
  unlabeled_shadow: number
  unlabeled_shadow_allows: number
}

export interface FactoryTrajectoryReviewItem {
  run_id: string
  agent_name: string
  run_status: string
  outcome: string | null
  created_at: string
}

export interface FactoryLookbackEvidenceTask {
  id: string
  title: string
  updated_at: string
}

export interface FactoryLookbackRecommendation {
  memory_id: string
  memory_title: string
  memory_project: string
  recurring_terms: string[]
  recurrence_count: number
  task_evidence: FactoryLookbackEvidenceTask[]
  explanation: string
}

export interface FactoryLookbackResponse {
  recommendations: FactoryLookbackRecommendation[]
  completed_tasks_scanned: number
  bugfix_memories_scanned: number
  history_limit: number
  history_truncated: boolean
}

export interface FactoryModelSpend { model: string | null; runs: number; cost_usd: number; input_tokens: number; output_tokens: number }
export interface FactoryEconomics {
  days: number
  runs: number
  cost_usd: number
  by_model: FactoryModelSpend[]
  tier_choices: [string, number][]
  frontier_avoidance: number | null
  proposed_changes: number
  cost_per_proposed_change: number | null
  accepted_changes_tracked: boolean
}

/**
 * Frozen specialist evaluation contract for the Factory admin page.
 * The backend discovers source JSONL files in its persistent eval directory;
 * these shapes deliberately do not expose that filesystem path to the browser.
 */
export type FactoryEvaluationStatus = 'queued' | 'running' | 'complete' | 'failed'
export type FactoryEvaluationSetStatus = 'ready' | 'missing'

export interface FactoryEvaluationArmSummary {
  arm: 'baseline' | 'specialist'
  tasks: number
  accepted: number
  acceptance_rate: number
  cost_usd: number | null
  cost_per_accepted_change: number | null
  judge_cost_usd: number
}

export interface FactoryEvaluationSummary {
  arms: FactoryEvaluationArmSummary[]
  specialist_beats_baseline: boolean | null
}

export interface FactoryEvaluationSet {
  /** Stable dataset key, e.g. `docs`, `tests`, or `ui`. */
  id: string
  name: string
  status: FactoryEvaluationSetStatus
  task_count: number | null
  completed_tasks: number
  base_commit: string | null
  summary: FactoryEvaluationSummary | null
}

export interface FactoryEvaluationRun {
  id: string
  status: FactoryEvaluationStatus
  set_ids: string[]
  started_at: string | null
  updated_at: string
  finished_at: string | null
  error: string | null
  /** Latest per-set results as read from the runner's JSONL outputs. */
  sets: FactoryEvaluationSet[]
}

/** GET /v1/factory/evaluations returns discovered frozen sets and run history. */
export interface FactoryEvaluationsResponse {
  sets: FactoryEvaluationSet[]
  runs: FactoryEvaluationRun[]
}

/** POST /v1/factory/evaluations starts or resumes the selected frozen sets. */
export interface StartFactoryEvaluationRequest {
  set_ids: string[]
}

export interface StartFactoryEvaluationResponse {
  run: FactoryEvaluationRun
}

/** Provider/modmin config. Tokens are never returned by this API. */
export type FactoryModelProvider = 'anthropic' | 'openai_api' | 'chatgpt_plan'
export type FactoryModelRoleName = 'planner' | 'reviewer' | 'implementer'

export interface FactoryModelRole {
  provider: FactoryModelProvider
  model: string
}

export type FactoryModelRoles = Record<FactoryModelRoleName, FactoryModelRole>

export interface FactoryModelCredentials {
  anthropic: 'unknown'
  openai_api: 'unknown'
  chatgpt_plan: 'not_connected'
}

/** GET /v1/factory/model-config; credential values are status only, never secrets. */
export interface FactoryModelConfig {
  roles: FactoryModelRoles
  credentials: FactoryModelCredentials
  /** False while selected providers are not wired into the runtime; do not fall back implicitly. */
  execution_ready: boolean
  updated_by: string | null
  updated_at: string | null
}

/** PUT /v1/factory/model-config accepts role assignments only. */
export interface UpdateFactoryModelConfigRequest {
  roles: FactoryModelRoles
}

/** The per-organization identity sandboxed agents use to call NexusMind. */
export interface FactoryBot {
  user_id: string
  role: string
  role_permissions: string[]
  status: string
  key_created_at: string | null
}

/** Factory intake source that feeds one issue-resolver agent. */
export type FactoryIntakeKind = 'slack' | 'sentry' | 'gmail' | 'notion' | 'drive'
export type FactoryPrivacyClass = 'public' | 'internal' | 'confidential' | 'restricted'
export interface FactoryIntakeSource {
  id: string
  kind: FactoryIntakeKind
  name: string
  project: string
  resolver_definition_id: string
  repository: string | null
  base_ref: string
  privacy_class: FactoryPrivacyClass
  connector_id: string
  config: Record<string, unknown>
  enabled: boolean
  last_polled_at: string | null
  last_error: string | null
  created_by: string
  created_at: string
  updated_at: string
}
export interface FactoryIntakeSourceInput {
  kind?: FactoryIntakeKind
  name: string
  project: string
  resolver_definition_id: string
  base_ref?: string
  privacy_class?: FactoryPrivacyClass
  connector_id: string
  config: Record<string, unknown>
  enabled?: boolean
}
export interface FactoryIntakeItem {
  task_id: string
  source_id: string | null
  source_ref: string
  nexus_task_id: string | null
  task_class: string
  origin_trust: 'trusted' | 'untrusted'
  repository: string
  start_decision: 'started' | 'backlog'
  start_reason: string
  jev: Record<string, unknown> | null
  issue_number: number | null
  run_id: string | null
  created_at: string
}
export interface FactoryWatchdog {
  slack_connector_id: string | null
  enabled: boolean
  daily_hour_utc: number
  last_sent_at: string | null
  last_daily_on: string | null
}

// ---------------------------------------------------------------- runtime error monitoring

export interface MonitorSource {
  id: string
  org_id: string
  project: string
  name: string
  service_account: string
  slack_connector_id: string | null
  /** Channel ID when Slack goes through the server's Slack MCP. */
  slack_channel: string | null
  github_connector_id: string | null
  github_repo: string | null
  throttle_minutes: number
  enabled: boolean
  created_at: string
  /** The audience the Pub/Sub push subscription must be created with. */
  audience: string
  /** Executor of the error audit; null = no audit. */
  audit_executor: MonitorAuditExecutor | null
  audit_model: string | null
  /** The managed `error_audit` agent (Factory › Agents). */
  audit_agent_id: string | null
  provider: MonitorProvider
  /** Supabase project ref or Vercel team slug (log links only). */
  provider_ref: string | null
  /** A drain's bearer token: only in the create response, never again. */
  ingest_token?: string
  /** Each opened issue goes to an agent that opens a draft PR. */
  autofix: boolean
  /** The `github_issue_resolver` that resolves issues (Factory › Agents). */
  autofix_agent_id: string | null
  /** Whether each agent was created by Monitoring for this project (false: an existing agent that was picked). */
  audit_agent_managed: boolean
  autofix_agent_managed: boolean
  /** Automatic audits and fixes per day; fixes from the Resolve issue button are not capped. */
  audit_daily_limit: number
  autofix_daily_limit: number
}

/** Where errors come from: GCP Pub/Sub push, or a Supabase/Vercel log drain. */
export type MonitorProvider = 'gcp' | 'supabase' | 'vercel'

export type MonitorAuditExecutor = 'claude' | 'codex' | 'pi' | 'nexus'


export interface MonitorSourceInput {
  /** Fixed after creation. */
  provider: MonitorProvider
  provider_ref: string | null
  project: string
  name: string
  service_account: string
  slack_connector_id: string | null
  slack_channel: string | null
  github_connector_id: string | null
  github_repo: string | null
  throttle_minutes: number
  enabled: boolean
  audit_executor: MonitorAuditExecutor | null
  audit_model: string | null
  /** `new` = Monitoring creates one; an id = an existing `error_audit` agent. */
  audit_agent: string | null
  /** Resolve each opened issue automatically with `autofix_agent`. */
  autofix: boolean
  /** null = none, `new` = Monitoring creates one (server gh only), an id = an existing resolver. */
  autofix_agent: string | null
  audit_daily_limit: number
  autofix_daily_limit: number
}

/** What the connect form may offer: the server's own Slack MCP and `gh` are
 *  only available to the operator's organization. */
export interface MonitorOptions {
  server_slack_mcp: boolean
  server_github: boolean
}

export type MonitorGroupStatus = 'open' | 'resolved' | 'muted'

export interface MonitorGroup {
  id: string
  source_id: string
  service: string
  title: string
  severity: string
  count: number
  first_seen: string
  last_seen: string
  /** JSON: { message, stack } (redacted). */
  sample: string
  log_url: string | null
  /** The service's logs around the latest occurrence (GCP only). */
  context_log_url: string | null
  issue_number: number | null
  status: MonitorGroupStatus
  audit_run_id: string | null
  audit_status: 'pending' | 'done' | 'failed' | null
  audit_summary: string | null
  /** Where the issue was opened (the audit may route it). */
  issue_repo: string | null
  /** The Slack alert follow-ups reply to (server Slack MCP only). */
  slack_ts: string | null
  /** The auto-fix run: `pending`, `pr_open` or `failed`, and its draft PR. */
  fix_run_id: string | null
  fix_status: 'pending' | 'pr_open' | 'failed' | null
  fix_pr_url: string | null
}

export interface MonitorTestResult {
  slack: string
  github: string
}

/* ---- Business automations (recipes, connectors, approvals) ---- */
export type BusinessConnectorKind = 'gmail' | 'whatsapp_kapso' | 'twenty_crm' | 'doblesaque_backoffice' | 'resend' | 'slack'
export type BusinessOrgProfile = 'doblesaque' | 'smartcoderlabs' | 'generic'
export interface BusinessRecipeInput { type: 'string' | 'text' | 'integer'; label: string; default?: string | number | null; required?: boolean }
export interface BusinessRecipeKpi { key: string; label: string; unit: string }
export interface BusinessRecipe {
  key: string
  number: number
  title_es: string
  area: string
  summary: string
  needs: string[]
  optional: string[]
  org_profiles: BusinessOrgProfile[]
  profile_availability: Partial<Record<BusinessOrgProfile, string>>
  default_schedule: { kind: 'manual' | 'interval' | 'daily' | 'weekly'; expression: string | null }
  web_research: boolean
  inputs: Record<string, BusinessRecipeInput>
  reads: Record<string, unknown>
  instructions: string
  profile_notes: Partial<Record<BusinessOrgProfile, string>>
  actions: BusinessActionKind[]
  internal_auto_deliver: boolean
  auto_reply_supported: boolean
  kpis: BusinessRecipeKpi[]
}
export interface BusinessProfile { name: string; description: string; copy_rules: string[] }
export interface BusinessConnectorKindInfo { kind: BusinessConnectorKind; label: string; how: 'oauth' | 'paste'; help: string; fields: { key: string; label: string; secret?: boolean; placeholder?: string }[] }
export interface BusinessRecipeCatalog {
  catalog: { version: number; source: string; golden_rule: string; profiles: Record<BusinessOrgProfile, BusinessProfile>; recipes: BusinessRecipe[] }
  connector_kinds: BusinessConnectorKindInfo[]
  gmail: { configured: boolean; missing_env: string[]; redirect_path: string }
}
export type BusinessActionKind = 'email_draft' | 'whatsapp_draft' | 'crm_update' | 'report'
export type BusinessActionStatus = 'pending' | 'approved' | 'executing' | 'done' | 'failed' | 'rejected'
export interface BusinessAction {
  id: string
  definition_id: string
  definition_name: string | null
  run_id: string | null
  recipe: string
  kind: BusinessActionKind
  title: string
  rationale: string
  payload: Record<string, unknown>
  approved_payload: Record<string, unknown> | null
  status: BusinessActionStatus
  auto_policy: string | null
  decided_by: string | null
  decided_at: string | null
  decision_note: string | null
  external_id: string | null
  error_code: string | null
  attempts: number
  created_at: string
  updated_at: string
}
export interface BusinessActionEvent { kind: string; actor: string; detail: Record<string, unknown>; created_at: string }
export interface ConnectorTestResult { ok: boolean; detail?: string; error?: string; read_only_tools?: string[] }
