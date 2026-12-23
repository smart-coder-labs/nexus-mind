//! The approval queue for actions business-automation agents propose.
//!
//! State machine (`transition`):
//!
//! ```text
//! pending ──approve──▶ approved ──claim──▶ executing ──succeed──▶ done
//!    │                    ▲                    │
//!    └──reject──▶ rejected│                    └──fail──▶ failed ──approve──┘
//! ```
//!
//! `claim` is a compare-and-set (`UPDATE … WHERE status='approved'`), so two
//! approvals racing on the same action execute it once. Proposals are keyed by
//! `idempotency_key` (definition + kind + the agent's fingerprint), so a run
//! that repeats a draft never queues it twice. Every change appends to the
//! append-only `autonomous_agent_action_events`.

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentAction {
    pub id: String,
    pub definition_id: String,
    pub definition_name: Option<String>,
    pub run_id: Option<String>,
    pub recipe: String,
    pub kind: String,
    pub title: String,
    pub rationale: String,
    pub payload: serde_json::Value,
    pub approved_payload: Option<serde_json::Value>,
    pub status: String,
    pub auto_policy: Option<String>,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub decision_note: Option<String>,
    pub external_id: Option<String>,
    pub error_code: Option<String>,
    pub attempts: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ActionEvent {
    pub kind: String,
    pub actor: String,
    pub detail: serde_json::Value,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Approve,
    Reject,
    Claim,
    Succeed,
    Fail,
}

/// The pure state machine. Anything not listed is `invalid_action_transition`.
pub fn transition(from: &str, event: Event) -> Result<&'static str> {
    Ok(match (from, event) {
        ("pending", Event::Approve) | ("failed", Event::Approve) => "approved",
        ("pending", Event::Reject) | ("failed", Event::Reject) => "rejected",
        ("approved", Event::Claim) => "executing",
        ("executing", Event::Succeed) => "done",
        ("executing", Event::Fail) => "failed",
        _ => anyhow::bail!("invalid_action_transition"),
    })
}

pub fn idempotency_key(definition_id: &str, kind: &str, fingerprint: &str) -> String {
    hex::encode(Sha256::digest(
        format!("{definition_id}|{kind}|{fingerprint}").as_bytes(),
    ))
}

const SELECT: &str = "SELECT a.id,a.definition_id,d.name,a.run_id,a.recipe,a.kind,a.title,a.rationale,a.payload_json,a.approved_payload_json,
    a.status,a.auto_policy,a.decided_by,a.decided_at,a.decision_note,a.external_id,a.error_code,a.attempts,a.created_at,a.updated_at
    FROM autonomous_agent_actions a LEFT JOIN autonomous_agent_definitions d ON d.id=a.definition_id AND d.org_id=a.org_id";

fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentAction> {
    let payload: String = row.get(8)?;
    let approved: Option<String> = row.get(9)?;
    Ok(AgentAction {
        id: row.get(0)?,
        definition_id: row.get(1)?,
        definition_name: row.get(2)?,
        run_id: row.get(3)?,
        recipe: row.get(4)?,
        kind: row.get(5)?,
        title: row.get(6)?,
        rationale: row.get(7)?,
        payload: serde_json::from_str(&payload).unwrap_or(serde_json::Value::Null),
        approved_payload: approved.and_then(|value| serde_json::from_str(&value).ok()),
        status: row.get(10)?,
        auto_policy: row.get(11)?,
        decided_by: row.get(12)?,
        decided_at: row.get(13)?,
        decision_note: row.get(14)?,
        external_id: row.get(15)?,
        error_code: row.get(16)?,
        attempts: row.get(17)?,
        created_at: row.get(18)?,
        updated_at: row.get(19)?,
    })
}

pub struct NewAction<'a> {
    pub definition_id: &'a str,
    pub run_id: Option<&'a str>,
    pub recipe: &'a str,
    pub kind: &'a str,
    pub title: &'a str,
    pub rationale: &'a str,
    pub fingerprint: &'a str,
    pub payload: &'a serde_json::Value,
}

/// Queue a proposed action. Returns `None` when the same proposal already
/// exists (idempotent replays) or the definition is not in the org.
pub fn propose(
    conn: &Connection,
    org_id: &str,
    action: &NewAction<'_>,
) -> Result<Option<AgentAction>> {
    if !crate::automation::business::recipes::ACTION_KINDS.contains(&action.kind) {
        anyhow::bail!("invalid_action_kind");
    }
    let belongs: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM autonomous_agent_definitions WHERE id=?1 AND org_id=?2)",
        rusqlite::params![action.definition_id, org_id],
        |row| row.get(0),
    )?;
    if !belongs {
        return Ok(None);
    }
    let id = Uuid::new_v4().to_string();
    let key = idempotency_key(action.definition_id, action.kind, action.fingerprint);
    let inserted = conn.execute(
        "INSERT OR IGNORE INTO autonomous_agent_actions
         (id,org_id,definition_id,run_id,recipe,kind,title,rationale,payload_json,idempotency_key)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        rusqlite::params![
            id,
            org_id,
            action.definition_id,
            action.run_id,
            action.recipe,
            action.kind,
            action.title.chars().take(240).collect::<String>(),
            action.rationale.chars().take(2000).collect::<String>(),
            serde_json::to_string(action.payload)?,
            key
        ],
    )?;
    if inserted == 0 {
        return Ok(None);
    }
    append_event(
        conn,
        org_id,
        &id,
        "proposed",
        "agent",
        &serde_json::json!({"run_id": action.run_id}),
    )?;
    get(conn, org_id, &id)
}

pub fn append_event(
    conn: &Connection,
    org_id: &str,
    action_id: &str,
    kind: &str,
    actor: &str,
    detail: &serde_json::Value,
) -> Result<()> {
    conn.execute(
        "INSERT INTO autonomous_agent_action_events (id,org_id,action_id,kind,actor,detail_json) VALUES (?1,?2,?3,?4,?5,?6)",
        rusqlite::params![Uuid::new_v4().to_string(), org_id, action_id, kind, actor, serde_json::to_string(detail)?],
    )?;
    Ok(())
}

pub fn get(conn: &Connection, org_id: &str, id: &str) -> Result<Option<AgentAction>> {
    conn.query_row(
        &format!("{SELECT} WHERE a.org_id=?1 AND a.id=?2"),
        rusqlite::params![org_id, id],
        from_row,
    )
    .optional()
    .map_err(Into::into)
}

pub fn list(
    conn: &Connection,
    org_id: &str,
    status: Option<&str>,
    limit: i64,
) -> Result<Vec<AgentAction>> {
    let mut stmt = conn.prepare(&format!(
        "{SELECT} WHERE a.org_id=?1 AND (?2 IS NULL OR a.status=?2) ORDER BY a.created_at DESC, a.id DESC LIMIT ?3"
    ))?;
    let rows = stmt.query_map(
        rusqlite::params![org_id, status, limit.clamp(1, 500)],
        from_row,
    )?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

pub fn events(conn: &Connection, org_id: &str, action_id: &str) -> Result<Vec<ActionEvent>> {
    let mut stmt = conn.prepare(
        "SELECT kind,actor,detail_json,created_at FROM autonomous_agent_action_events
         WHERE org_id=?1 AND action_id=?2 ORDER BY created_at, rowid",
    )?;
    let rows = stmt.query_map(rusqlite::params![org_id, action_id], |row| {
        let detail: String = row.get(2)?;
        Ok(ActionEvent {
            kind: row.get(0)?,
            actor: row.get(1)?,
            detail: serde_json::from_str(&detail).unwrap_or(serde_json::Value::Null),
            created_at: row.get(3)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

/// A person (or an org policy, for `actor` = `policy:…`) approves, optionally
/// with an edited payload that replaces the agent's proposal.
pub fn approve(
    conn: &Connection,
    org_id: &str,
    id: &str,
    actor: &str,
    edited: Option<&serde_json::Value>,
    note: Option<&str>,
) -> Result<Option<AgentAction>> {
    let Some(current) = get(conn, org_id, id)? else {
        return Ok(None);
    };
    let next = transition(&current.status, Event::Approve)?;
    let payload = edited.cloned().unwrap_or_else(|| {
        current
            .approved_payload
            .clone()
            .unwrap_or(current.payload.clone())
    });
    if !payload.is_object() {
        anyhow::bail!("invalid_action_payload");
    }
    let auto_policy = actor.strip_prefix("policy:");
    let changed = conn.execute(
        "UPDATE autonomous_agent_actions SET status=?4,approved_payload_json=?5,decided_by=?6,decided_at=datetime('now'),
         decision_note=?7,auto_policy=?8,error_code=NULL,updated_at=datetime('now') WHERE org_id=?1 AND id=?2 AND status=?3",
        rusqlite::params![org_id, id, current.status, next, serde_json::to_string(&payload)?, actor, note, auto_policy],
    )?;
    if changed == 0 {
        anyhow::bail!("invalid_action_transition");
    }
    append_event(
        conn,
        org_id,
        id,
        "approved",
        actor,
        &serde_json::json!({"edited": edited.is_some(), "note": note}),
    )?;
    get(conn, org_id, id)
}

pub fn reject(
    conn: &Connection,
    org_id: &str,
    id: &str,
    actor: &str,
    note: Option<&str>,
) -> Result<Option<AgentAction>> {
    let Some(current) = get(conn, org_id, id)? else {
        return Ok(None);
    };
    let next = transition(&current.status, Event::Reject)?;
    let changed = conn.execute(
        "UPDATE autonomous_agent_actions SET status=?4,decided_by=?5,decided_at=datetime('now'),decision_note=?6,updated_at=datetime('now')
         WHERE org_id=?1 AND id=?2 AND status=?3",
        rusqlite::params![org_id, id, current.status, next, actor, note],
    )?;
    if changed == 0 {
        anyhow::bail!("invalid_action_transition");
    }
    append_event(
        conn,
        org_id,
        id,
        "rejected",
        actor,
        &serde_json::json!({"note": note}),
    )?;
    get(conn, org_id, id)
}

/// Compare-and-set approved → executing. `false` means someone else has it.
pub fn claim(conn: &Connection, org_id: &str, id: &str, actor: &str) -> Result<bool> {
    transition("approved", Event::Claim)?;
    let claimed = conn.execute(
        "UPDATE autonomous_agent_actions SET status='executing',attempts=attempts+1,updated_at=datetime('now')
         WHERE org_id=?1 AND id=?2 AND status='approved'",
        rusqlite::params![org_id, id],
    )? == 1;
    if claimed {
        append_event(conn, org_id, id, "executing", actor, &serde_json::json!({}))?;
    }
    Ok(claimed)
}

pub fn finish(
    conn: &Connection,
    org_id: &str,
    id: &str,
    actor: &str,
    outcome: Result<String, String>,
) -> Result<Option<AgentAction>> {
    let (event, status) = match &outcome {
        Ok(_) => (Event::Succeed, transition("executing", Event::Succeed)?),
        Err(_) => (Event::Fail, transition("executing", Event::Fail)?),
    };
    let (external, error) = match &outcome {
        Ok(external) => (Some(external.as_str()), None),
        Err(code) => (None, Some(code.as_str())),
    };
    conn.execute(
        "UPDATE autonomous_agent_actions SET status=?3,external_id=COALESCE(?4,external_id),error_code=?5,updated_at=datetime('now')
         WHERE org_id=?1 AND id=?2 AND status='executing'",
        rusqlite::params![org_id, id, status, external, error],
    )?;
    append_event(
        conn,
        org_id,
        id,
        if event == Event::Succeed {
            "done"
        } else {
            "failed"
        },
        actor,
        &serde_json::json!({"external_id": external, "error_code": error}),
    )?;
    get(conn, org_id, id)
}

/// Pending actions per org, for the nav badge.
pub fn pending_count(conn: &Connection, org_id: &str) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM autonomous_agent_actions WHERE org_id=?1 AND status='pending'",
        [org_id],
        |row| row.get(0),
    )?)
}

pub fn update_connector_secret(
    conn: &Connection,
    org_id: &str,
    connector_id: &str,
    plaintext: &str,
) -> Result<()> {
    let ciphertext =
        crate::crypto::encrypt(plaintext).ok_or_else(|| anyhow::anyhow!("encryption_required"))?;
    conn.execute(
        "UPDATE autonomous_agent_connectors SET secret_ciphertext=?3,health='ready',updated_at=datetime('now')
         WHERE org_id=?1 AND id=?2 AND health!='revoked'",
        rusqlite::params![org_id, connector_id, ciphertext],
    )?;
    Ok(())
}

/// Store (or refresh) the org's Gmail connection from the OAuth callback.
pub fn upsert_gmail_connector(
    conn: &Connection,
    org_id: &str,
    user_id: &str,
    email: &str,
    bundle: &str,
) -> Result<String> {
    let ciphertext =
        crate::crypto::encrypt(bundle).ok_or_else(|| anyhow::anyhow!("encryption_required"))?;
    let name = if email.is_empty() {
        "gmail".to_string()
    } else {
        email.to_string()
    };
    let metadata = serde_json::json!({"email": email});
    conn.execute(
        "INSERT INTO autonomous_agent_connectors (id,org_id,kind,name,secret_ciphertext,metadata_json,scopes_json,health,created_by)
         VALUES (?1,?2,'gmail',?3,?4,?5,?6,'ready',?7)
         ON CONFLICT(org_id,kind,name) DO UPDATE SET secret_ciphertext=excluded.secret_ciphertext,metadata_json=excluded.metadata_json,
           health='ready',revocation_generation=autonomous_agent_connectors.revocation_generation+1,updated_at=datetime('now')",
        rusqlite::params![
            Uuid::new_v4().to_string(), org_id, name, ciphertext, serde_json::to_string(&metadata)?,
            serde_json::to_string(&["gmail.readonly", "gmail.compose"])?, user_id
        ],
    )?;
    Ok(conn.query_row(
        "SELECT id FROM autonomous_agent_connectors WHERE org_id=?1 AND kind='gmail' AND name=?2",
        rusqlite::params![org_id, name],
        |row| row.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{connection::connect, migrations, queries};
    use crate::models::types::CreateAutonomousAgentRequest;

    fn fixture() -> (Connection, String, String, String) {
        let conn = connect(":memory:").unwrap();
        migrations::run_all(&conn).unwrap();
        let (org, user, _) =
            queries::bootstrap(&conn, "Acme", "acme", "admin@acme.com", "Admin").unwrap();
        let detail = queries::create_autonomous_agent_definition(
            &conn,
            &org.id,
            &user.id,
            &CreateAutonomousAgentRequest {
                name: "Informe".into(),
                description: None,
                template_key: "business_automation".into(),
                config: serde_json::json!({"recipe":"informe_lunes","org_profile":"generic"}),
                budgets: serde_json::json!({}),
            },
        )
        .unwrap();
        (conn, org.id, user.id, detail.definition.id)
    }

    fn new_action<'a>(definition: &'a str, payload: &'a serde_json::Value) -> NewAction<'a> {
        NewAction {
            definition_id: definition,
            run_id: None,
            recipe: "informe_lunes",
            kind: "report",
            title: "Informe",
            rationale: "",
            fingerprint: "informe-2026-12-21",
            payload,
        }
    }

    #[test]
    fn transitions_follow_the_state_machine() {
        assert_eq!(transition("pending", Event::Approve).unwrap(), "approved");
        assert_eq!(transition("pending", Event::Reject).unwrap(), "rejected");
        assert_eq!(transition("approved", Event::Claim).unwrap(), "executing");
        assert_eq!(transition("executing", Event::Succeed).unwrap(), "done");
        assert_eq!(transition("executing", Event::Fail).unwrap(), "failed");
        assert_eq!(transition("failed", Event::Approve).unwrap(), "approved");
        for (from, event) in [
            ("done", Event::Approve),
            ("rejected", Event::Approve),
            ("pending", Event::Claim),
            ("approved", Event::Reject),
            ("done", Event::Fail),
        ] {
            assert!(transition(from, event).is_err(), "{from} {event:?}");
        }
    }

    #[test]
    fn proposals_are_idempotent_and_approval_executes_once() {
        let (conn, org, user, definition) = fixture();
        let payload = serde_json::json!({"title":"Informe","body":"…"});
        let action = propose(&conn, &org, &new_action(&definition, &payload))
            .unwrap()
            .unwrap();
        assert_eq!(action.status, "pending");
        assert!(
            propose(&conn, &org, &new_action(&definition, &payload))
                .unwrap()
                .is_none(),
            "replay must not queue twice"
        );
        let edited = serde_json::json!({"title":"Informe editado","body":"x"});
        let approved = approve(&conn, &org, &action.id, &user, Some(&edited), None)
            .unwrap()
            .unwrap();
        assert_eq!(approved.status, "approved");
        assert_eq!(
            approved.approved_payload.unwrap()["title"],
            "Informe editado"
        );
        assert!(claim(&conn, &org, &action.id, &user).unwrap());
        assert!(
            !claim(&conn, &org, &action.id, &user).unwrap(),
            "only one executor wins"
        );
        let done = finish(&conn, &org, &action.id, &user, Ok("msg-1".into()))
            .unwrap()
            .unwrap();
        assert_eq!(done.status, "done");
        assert!(
            approve(&conn, &org, &action.id, &user, None, None).is_err(),
            "done is final"
        );
        let trail: Vec<String> = events(&conn, &org, &action.id)
            .unwrap()
            .into_iter()
            .map(|e| e.kind)
            .collect();
        assert_eq!(trail, vec!["proposed", "approved", "executing", "done"]);
        assert!(
            conn.execute("UPDATE autonomous_agent_action_events SET actor='x'", [])
                .is_err(),
            "audit is append-only"
        );
    }

    #[test]
    fn failed_actions_can_be_retried_or_rejected() {
        let (conn, org, user, definition) = fixture();
        let payload = serde_json::json!({"body":"x"});
        let action = propose(&conn, &org, &new_action(&definition, &payload))
            .unwrap()
            .unwrap();
        approve(&conn, &org, &action.id, &user, None, None).unwrap();
        claim(&conn, &org, &action.id, &user).unwrap();
        let failed = finish(&conn, &org, &action.id, &user, Err("kapso_http_401".into()))
            .unwrap()
            .unwrap();
        assert_eq!(
            (failed.status.as_str(), failed.error_code.as_deref()),
            ("failed", Some("kapso_http_401"))
        );
        assert_eq!(
            reject(&conn, &org, &action.id, &user, Some("no"))
                .unwrap()
                .unwrap()
                .status,
            "rejected"
        );
        assert!(approve(&conn, &org, &action.id, &user, None, None).is_err());
    }

    #[test]
    fn actions_never_cross_organizations() {
        let (conn, org, user, definition) = fixture();
        let payload = serde_json::json!({"body":"x"});
        let action = propose(&conn, &org, &new_action(&definition, &payload))
            .unwrap()
            .unwrap();
        let (other, other_user, _) =
            queries::create_org(&conn, "Other", "other", "admin@other.com", "Admin").unwrap();
        assert!(get(&conn, &other.id, &action.id).unwrap().is_none());
        assert!(list(&conn, &other.id, None, 50).unwrap().is_empty());
        assert!(
            approve(&conn, &other.id, &action.id, &other_user.id, None, None)
                .unwrap()
                .is_none()
        );
        assert!(reject(&conn, &other.id, &action.id, &other_user.id, None)
            .unwrap()
            .is_none());
        assert!(!claim(&conn, &other.id, &action.id, &other_user.id).unwrap());
        assert!(
            propose(&conn, &other.id, &new_action(&definition, &payload))
                .unwrap()
                .is_none(),
            "a foreign definition cannot queue into another org"
        );
        assert_eq!(
            get(&conn, &org, &action.id).unwrap().unwrap().status,
            "pending"
        );
        let _ = user;
    }
}
