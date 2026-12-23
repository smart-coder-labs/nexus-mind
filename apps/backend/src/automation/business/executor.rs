//! Server-side half of business automations: the read-only snapshot before a
//! run, queueing the run's proposed actions, and performing an action once a
//! person (or an explicit org policy for internal reports / FAQ replies)
//! approved it. The database lock is never held across a network call.

use anyhow::Result;
use serde_json::{json, Value};

use sha2::{Digest, Sha256};

use super::{connectors, gmail};
use crate::db::business_actions::{self as actions, AgentAction, NewAction};
use crate::db::queries;
use crate::store::sqlite::SqliteStore;

/// Run `f` with the connection locked; the guard is dropped before returning.
pub fn with_conn<T>(
    store: &SqliteStore,
    f: impl FnOnce(&rusqlite::Connection) -> Result<T>,
) -> Result<T> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| anyhow::anyhow!("database_lock"))?;
    f(&conn)
}

/// A connector's metadata and decrypted secret, checked against the org and
/// the expected kind. Gmail tokens are refreshed (and re-stored) when needed.
pub async fn connector_secret(
    store: &SqliteStore,
    org_id: &str,
    connector_id: &str,
    kind: &str,
) -> Result<(Value, String)> {
    let (connector, secret) = with_conn(store, |conn| {
        queries::get_autonomous_agent_connector_secret(conn, org_id, connector_id)?
            .ok_or_else(|| anyhow::anyhow!("connector_not_found"))
    })?;
    if connector.kind != kind {
        anyhow::bail!("connector_kind_mismatch");
    }
    if kind == "gmail" {
        if let Some(fresh) = gmail::refreshed(&secret).await? {
            with_conn(store, |conn| {
                actions::update_connector_secret(conn, org_id, connector_id, &fresh)
            })?;
            return Ok((connector.metadata, fresh));
        }
    }
    Ok((connector.metadata, secret))
}

fn connector_for(config: &Value, kind: &str) -> Option<String> {
    super::bound_connectors(config)
        .into_iter()
        .find(|(k, _)| k == kind)
        .map(|(_, id)| id)
}

/// The run's `connector_data` and `knowledge`, plus every secret used (so the
/// worker can redact them from the transcript and result).
pub async fn fetch_context(
    store: &SqliteStore,
    org_id: &str,
    viewer: &str,
    config: &Value,
) -> (Value, Value, Vec<String>) {
    let mut data = serde_json::Map::new();
    let mut secrets = Vec::new();
    let Ok(recipe) = super::recipe_of(config) else {
        return (json!({}), json!([]), secrets);
    };
    let inputs = config.get("inputs").cloned().unwrap_or_else(|| json!({}));
    for (kind, spec) in &recipe.reads {
        if kind == "knowledge" {
            continue;
        }
        let Some(id) = connector_for(config, kind) else {
            continue;
        };
        let value = match connector_secret(store, org_id, &id, kind).await {
            Ok((metadata, secret)) => {
                secrets.push(secret.clone());
                if kind == "gmail" {
                    if let Ok(token) = gmail::bundle_access_token(&secret) {
                        secrets.push(token);
                    }
                }
                connectors::read_source(kind, &metadata, &secret, spec, &inputs, config)
                    .await
                    .unwrap_or_else(|error| json!({"unavailable": error.to_string()}))
            }
            Err(error) => json!({"unavailable": error.to_string()}),
        };
        data.insert(kind.clone(), value);
    }
    let limit = recipe
        .reads
        .get("knowledge")
        .and_then(|spec| spec.get("limit"))
        .and_then(Value::as_i64)
        .unwrap_or(20)
        .clamp(1, 50);
    let knowledge = with_conn(store, |conn| {
        Ok(super::knowledge(conn, org_id, viewer, config, limit))
    })
    .unwrap_or_else(|_| json!([]));
    (Value::Object(data), knowledge, secrets)
}

/// Queue the run's proposed actions; auto-approve the policy-allowed ones and
/// perform them. Returns a summary for the run result.
pub async fn queue_actions(
    store: &SqliteStore,
    org_id: &str,
    definition_id: &str,
    run_id: &str,
    config: &Value,
    structured: &Value,
) -> Value {
    let Ok(recipe) = super::recipe_of(config) else {
        return Value::Null;
    };
    let profile = super::profile_of(config);
    let mut queued = Vec::new();
    let mut auto = Vec::new();
    for action in structured
        .get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(50)
    {
        let kind = action.get("kind").and_then(Value::as_str).unwrap_or("");
        if !recipe.actions.iter().any(|allowed| allowed == kind) {
            continue;
        }
        let mut payload = action.get("payload").cloned().unwrap_or(Value::Null);
        if super::validate_payload(kind, &payload).is_err() {
            continue;
        }
        let warnings = super::apply_profile_rules(profile, kind, &mut payload);
        let mut rationale = action
            .get("rationale")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        for warning in warnings {
            rationale = format!("⚠️ {warning}. {rationale}");
        }
        let title = action
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(kind)
            .to_string();
        let fingerprint = action
            .get("fingerprint")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| hex::encode(Sha256::digest(payload.to_string().as_bytes())));
        let proposed = with_conn(store, |conn| {
            actions::propose(
                conn,
                org_id,
                &NewAction {
                    definition_id,
                    run_id: Some(run_id),
                    recipe: &recipe.key,
                    kind,
                    title: &title,
                    rationale: &rationale,
                    fingerprint: &fingerprint,
                    payload: &payload,
                },
            )
        });
        let Ok(Some(proposed)) = proposed else {
            continue;
        };
        let policy = if kind == "report"
            && recipe.internal_auto_deliver
            && config.get("auto_deliver_reports").and_then(Value::as_bool) == Some(true)
        {
            Some("policy:internal_report")
        } else if kind == "whatsapp_draft"
            && recipe.auto_reply_supported
            && config
                .get("whatsapp_auto_reply_faq")
                .and_then(Value::as_bool)
                == Some(true)
            && payload.get("faq_only").and_then(Value::as_bool) == Some(true)
        {
            Some("policy:faq_auto_reply")
        } else {
            None
        };
        if let Some(policy) = policy {
            if with_conn(store, |conn| {
                actions::approve(conn, org_id, &proposed.id, policy, None, None)
            })
            .is_ok()
            {
                let _ = execute(store, org_id, &proposed.id, policy).await;
                auto.push(proposed.id.clone());
                continue;
            }
        }
        queued.push(proposed.id);
    }
    json!({"pending": queued, "auto_delivered": auto})
}

fn str_of<'a>(payload: &'a Value, key: &str) -> &'a str {
    payload.get(key).and_then(Value::as_str).unwrap_or("")
}

async fn send_email(
    store: &SqliteStore,
    org_id: &str,
    config: &Value,
    action_id: &str,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<String> {
    if let Some(id) = connector_for(config, "gmail") {
        let (_, secret) = connector_secret(store, org_id, &id, "gmail").await?;
        return gmail::send_via_draft(&gmail::bundle_access_token(&secret)?, to, subject, body)
            .await;
    }
    if let Some(id) = connector_for(config, "resend") {
        let (metadata, secret) = connector_secret(store, org_id, &id, "resend").await?;
        let response = connectors::http()
            .post("https://api.resend.com/emails")
            .bearer_auth(secret)
            // Resend dedupes on this key, so a retried approval sends once.
            .header("Idempotency-Key", action_id)
            .json(&json!({"from": str_of(&metadata, "from"), "to": [to], "subject": subject, "text": body}))
            .send()
            .await?;
        if !response.status().is_success() {
            anyhow::bail!("resend_http_{}", response.status().as_u16());
        }
        let value: Value = response.json().await.unwrap_or(Value::Null);
        return Ok(str_of(&value, "id").to_string());
    }
    anyhow::bail!("no_email_connector")
}

async fn perform(
    store: &SqliteStore,
    org_id: &str,
    action: &AgentAction,
    config: &Value,
) -> Result<String> {
    let payload = action
        .approved_payload
        .clone()
        .unwrap_or_else(|| action.payload.clone());
    super::validate_payload(&action.kind, &payload)?;
    match action.kind.as_str() {
        "email_draft" => {
            send_email(
                store,
                org_id,
                config,
                &action.id,
                str_of(&payload, "to"),
                str_of(&payload, "subject"),
                str_of(&payload, "body"),
            )
            .await
        }
        "whatsapp_draft" => {
            let id = connector_for(config, "whatsapp_kapso")
                .ok_or_else(|| anyhow::anyhow!("no_whatsapp_connector"))?;
            let (metadata, secret) = connector_secret(store, org_id, &id, "whatsapp_kapso").await?;
            let phone_number_id = str_of(&metadata, "phone_number_id");
            let response = connectors::http()
                .post(format!("{}/{phone_number_id}/messages", connectors::KAPSO_BASE))
                .header("X-API-Key", secret)
                .json(&json!({"messaging_product":"whatsapp","recipient_type":"individual","to": str_of(&payload, "to").trim_start_matches('+'),"type":"text","text":{"preview_url":false,"body": str_of(&payload, "body")}}))
                .send()
                .await?;
            if !response.status().is_success() {
                anyhow::bail!("kapso_http_{}", response.status().as_u16());
            }
            let value: Value = response.json().await.unwrap_or(Value::Null);
            Ok(value
                .pointer("/messages/0/id")
                .and_then(Value::as_str)
                .unwrap_or("sent")
                .to_string())
        }
        "crm_update" => {
            let id = connector_for(config, "twenty_crm")
                .ok_or_else(|| anyhow::anyhow!("no_crm_connector"))?;
            let (metadata, secret) = connector_secret(store, org_id, &id, "twenty_crm").await?;
            let base = str_of(&metadata, "api_url")
                .trim_end_matches('/')
                .to_string();
            connectors::ensure_public(&base).await?;
            let object = str_of(&payload, "object");
            let fields = payload.get("fields").cloned().unwrap_or_else(|| json!({}));
            let client = connectors::http();
            let request = match payload.get("id").and_then(Value::as_str) {
                Some(record) => client.patch(format!("{base}/rest/{object}/{record}")),
                None => client.post(format!("{base}/rest/{object}")),
            };
            let response = request.bearer_auth(secret).json(&fields).send().await?;
            if !response.status().is_success() {
                anyhow::bail!("twenty_http_{}", response.status().as_u16());
            }
            let value: Value = response.json().await.unwrap_or(Value::Null);
            Ok(value
                .pointer("/data")
                .and_then(|data| data.as_object())
                .and_then(|data| data.values().next())
                .and_then(|record| record.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("updated")
                .to_string())
        }
        "report" => {
            // Internal only: recipients come from the admin's own config, never
            // from what the model wrote.
            let title = str_of(&payload, "title");
            let body = str_of(&payload, "body");
            let mut delivered = Vec::new();
            if let Some(id) = connector_for(config, "slack") {
                let (_, webhook) = connector_secret(store, org_id, &id, "slack").await?;
                let base = std::env::var("APP_BASE_URL").unwrap_or_default();
                crate::automation::connectors::send_slack(
                    &webhook,
                    &format!("*{title}*\n{body}"),
                    &format!("{}/factory/approvals", base.trim_end_matches('/')),
                )
                .await?;
                delivered.push("slack".to_string());
            }
            let recipients: Vec<String> = config
                .pointer("/inputs/recipients")
                .and_then(Value::as_str)
                .unwrap_or("")
                .split(',')
                .map(str::trim)
                .filter(|email| connectors::valid_email(email))
                .take(10)
                .map(str::to_string)
                .collect();
            if !recipients.is_empty()
                && (connector_for(config, "gmail").is_some()
                    || connector_for(config, "resend").is_some())
            {
                for (index, to) in recipients.iter().enumerate() {
                    send_email(
                        store,
                        org_id,
                        config,
                        &format!("{}-{index}", action.id),
                        to,
                        title,
                        body,
                    )
                    .await?;
                }
                delivered.push(format!("email:{}", recipients.len()));
            }
            if delivered.is_empty() {
                delivered.push("nexusmind".into());
            }
            Ok(delivered.join(","))
        }
        _ => anyhow::bail!("invalid_action_kind"),
    }
}

/// Perform an approved action exactly once. `actor` is the approving user id
/// or `policy:…`.
pub async fn execute(
    store: &SqliteStore,
    org_id: &str,
    action_id: &str,
    actor: &str,
) -> Result<AgentAction> {
    let (action, config) = with_conn(store, |conn| {
        let action = actions::get(conn, org_id, action_id)?
            .ok_or_else(|| anyhow::anyhow!("action_not_found"))?;
        let detail = queries::get_autonomous_agent_detail(conn, org_id, &action.definition_id)?
            .ok_or_else(|| anyhow::anyhow!("action_not_found"))?;
        if !actions::claim(conn, org_id, action_id, actor)? {
            anyhow::bail!("action_not_approved");
        }
        Ok((action, detail.revision.config))
    })?;
    let outcome = perform(store, org_id, &action, &config)
        .await
        .map_err(|error| {
            // Error codes only: provider bodies and URLs can carry secrets.
            let text = error.to_string();
            text.split(':')
                .next()
                .unwrap_or("action_failed")
                .chars()
                .take(80)
                .collect::<String>()
        });
    with_conn(store, |conn| {
        actions::finish(conn, org_id, action_id, actor, outcome)
    })?
    .ok_or_else(|| anyhow::anyhow!("action_not_found"))
}
