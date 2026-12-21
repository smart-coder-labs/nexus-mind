//! Business automations API: the recipe catalog, Gmail OAuth, "Probar
//! conexión" for connectors, and the approval queue for proposed actions.
//!
//! Permissions (explicit, no admin bypass): reading needs
//! `autonomous_agent:read`; connecting needs `autonomous_agent:manage_connectors`;
//! approving or rejecting an action needs `autonomous_agent:enable` — the same
//! authority that lets an agent run on its own.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Extension, Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    api::helpers::{require_explicit_permission, AppJson},
    automation::business::{self, connectors, executor, gmail, recipes},
    db::business_actions as actions,
    db::queries,
    models::types::{ApiError, AuthContext},
    store::sqlite::SqliteStore,
};

type ApiResult<T> = Result<T, (StatusCode, Json<ApiError>)>;

fn error(status: StatusCode, code: &str, message: &str) -> (StatusCode, Json<ApiError>) {
    (
        status,
        Json(ApiError {
            error: message.to_string(),
            code: code.to_string(),
        }),
    )
}

fn internal(value: anyhow::Error) -> (StatusCode, Json<ApiError>) {
    let code = value.to_string();
    match code.as_str() {
        "invalid_action_transition" => error(
            StatusCode::CONFLICT,
            &code,
            "La acción ya no está pendiente.",
        ),
        "invalid_action_payload" => error(
            StatusCode::UNPROCESSABLE_ENTITY,
            &code,
            "El contenido editado no es válido para este tipo de acción.",
        ),
        "action_not_approved" => error(
            StatusCode::CONFLICT,
            &code,
            "Otra persona ya está ejecutando esta acción.",
        ),
        _ => {
            tracing::error!(code = %code, "business automation operation failed");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Database error",
            )
        }
    }
}

fn lock_error() -> (StatusCode, Json<ApiError>) {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        "Database lock error",
    )
}

fn not_found() -> (StatusCode, Json<ApiError>) {
    error(StatusCode::NOT_FOUND, "not_found", "Not found")
}

fn permit(store: &SqliteStore, auth: &AuthContext, permission: &str) -> ApiResult<()> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, auth, None, permission)
}

fn gmail_status() -> Value {
    let missing = gmail::missing_env();
    json!({"configured": missing.is_empty(), "missing_env": missing, "redirect_path": "/v1/business-automations/gmail/callback"})
}

/// GET /v1/business-automations/recipes
pub async fn list_recipes(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<Value>> {
    permit(&store, &auth, "autonomous_agent:read")?;
    Ok(Json(json!({
        "catalog": recipes::catalog(),
        "connector_kinds": connectors::kind_catalog(),
        "gmail": gmail_status(),
    })))
}

/// GET /v1/business-automations/gmail/authorize — the Google consent URL.
pub async fn gmail_authorize(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<Value>> {
    permit(&store, &auth, "autonomous_agent:manage_connectors")?;
    let app = gmail::app_from_env().map_err(|_| {
        let missing = gmail::missing_env().join(", ");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "gmail_not_configured",
            &format!("Gmail no está configurado en este servidor. El administrador debe definir: {missing}."),
        )
    })?;
    let state = json!({
        "org_id": auth.org_id,
        "user_id": auth.user_id,
        "purpose": "gmail_business_automation",
        "exp": chrono::Utc::now().timestamp() + gmail::STATE_TTL_SECONDS,
    })
    .to_string();
    let state = crate::crypto::encrypt(&state).ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "encryption_required",
            "Encryption key not configured.",
        )
    })?;
    let url = gmail::authorize_url(&app, &state).map_err(|_| {
        error(
            StatusCode::BAD_GATEWAY,
            "gmail_error",
            "No se pudo armar el enlace de Google.",
        )
    })?;
    Ok(Json(json!({"url": url})))
}

#[derive(Deserialize)]
pub struct GmailCallbackQuery {
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

fn page(ok: bool, message: &str) -> axum::response::Html<String> {
    let escaped = message
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    axum::response::Html(format!(
        "<!doctype html><meta charset=utf-8><title>Gmail</title><body style=\"font-family:system-ui;background:#0b0b0d;color:#e6e6e6;display:grid;place-items:center;height:100vh;margin:0\"><div style=\"text-align:center;max-width:30rem;padding:2rem\"><h2 style=\"margin:0 0 .5rem\">{}</h2><p style=\"color:#9aa0a6\">{escaped}</p><p style=\"color:#6b7178;font-size:.85rem;margin-top:1rem\">Puedes cerrar esta pestaña y volver a NexusMind.</p></div></body>",
        if ok { "Gmail conectado" } else { "No se pudo conectar Gmail" },
    ))
}

/// Parses and checks the signed OAuth state: purpose and expiry.
pub fn verify_state(state: &str, now: i64) -> Option<(String, String)> {
    let plain = crate::crypto::decrypt(state)?;
    let value: Value = serde_json::from_str(&plain).ok()?;
    if value.get("purpose").and_then(Value::as_str) != Some("gmail_business_automation")
        || value
            .get("exp")
            .and_then(Value::as_i64)
            .is_none_or(|exp| exp < now)
    {
        return None;
    }
    let org = value
        .get("org_id")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())?;
    let user = value
        .get("user_id")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())?;
    Some((org.to_string(), user.to_string()))
}

/// GET /v1/business-automations/gmail/callback — public; Google redirects here.
pub async fn gmail_callback(
    State(store): State<SqliteStore>,
    Query(query): Query<GmailCallbackQuery>,
) -> axum::response::Html<String> {
    if let Some(err) = query.error {
        return page(false, &format!("Google respondió: {err}"));
    }
    let (Some(code), Some(state)) = (query.code, query.state) else {
        return page(false, "Falta el código de autorización.");
    };
    let Some((org_id, user_id)) = verify_state(&state, chrono::Utc::now().timestamp()) else {
        return page(false, "El enlace venció o no es válido. Vuelve a NexusMind y pulsa «Conectar Gmail» otra vez.");
    };
    let app = match gmail::app_from_env() {
        Ok(app) => app,
        Err(_) => return page(false, "Gmail no está configurado en este servidor."),
    };
    let bundle = match gmail::exchange_code(&app, &code).await {
        Ok(bundle) => bundle,
        Err(_) => return page(false, "Google no aceptó el código. Intenta de nuevo."),
    };
    let email = match gmail::bundle_access_token(&bundle) {
        Ok(token) => gmail::profile_email(&token).await.unwrap_or_default(),
        Err(_) => String::new(),
    };
    let stored = {
        let db = store.conn();
        let result = match db.lock() {
            Ok(conn) => {
                actions::upsert_gmail_connector(&conn, &org_id, &user_id, &email, &bundle).is_ok()
            }
            Err(_) => false,
        };
        result
    };
    if !stored {
        return page(false, "No se pudo guardar la conexión.");
    }
    page(true, &format!("Conectado como {email}. Solo podemos leer correos y crear borradores; nada se envía sin tu aprobación."))
}

/// POST /v1/autonomous-agent-connectors/:id/test — "Probar conexión".
pub async fn test_connector(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    permit(&store, &auth, "autonomous_agent:manage_connectors")?;
    let kind = {
        let db = store.conn();
        let conn = db.lock().map_err(|_| lock_error())?;
        let connector = queries::list_autonomous_agent_connectors(&conn, &auth.org_id)
            .map_err(internal)?
            .into_iter()
            .find(|connector| connector.id == id && connector.health != "revoked")
            .ok_or_else(not_found)?;
        connector.kind
    };
    if !connectors::CONNECTOR_KINDS.contains(&kind.as_str()) {
        return Err(error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "unsupported_connector_test",
            "Este tipo de conector no tiene prueba.",
        ));
    }
    let outcome = match executor::connector_secret(&store, &auth.org_id, &id, &kind).await {
        Ok((metadata, secret)) => connectors::test_connection(&kind, &metadata, &secret).await,
        Err(error) => Err(error),
    };
    let health = if outcome.is_ok() { "ready" } else { "degraded" };
    if let Ok(conn) = store.conn().lock() {
        let _ = conn.execute(
            "UPDATE autonomous_agent_connectors SET health=?3,updated_at=datetime('now') WHERE org_id=?1 AND id=?2 AND health!='revoked'",
            rusqlite::params![auth.org_id, id, health],
        );
    }
    Ok(Json(match outcome {
        Ok(value) => value,
        // Only the error code: provider responses can echo request data.
        Err(error) => {
            json!({"ok": false, "error": error.to_string().split(':').next().unwrap_or("connection_failed")})
        }
    }))
}

#[derive(Deserialize)]
pub struct ListActionsQuery {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    limit: Option<i64>,
}

/// GET /v1/autonomous-agent-actions
pub async fn list_actions(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Query(query): Query<ListActionsQuery>,
) -> ApiResult<Json<Vec<actions::AgentAction>>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    let status = query.status.filter(|s| {
        matches!(
            s.as_str(),
            "pending" | "approved" | "executing" | "done" | "failed" | "rejected"
        )
    });
    Ok(Json(
        actions::list(
            &conn,
            &auth.org_id,
            status.as_deref(),
            query.limit.unwrap_or(100),
        )
        .map_err(internal)?,
    ))
}

/// GET /v1/autonomous-agent-actions/summary
pub async fn actions_summary(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
) -> ApiResult<Json<Value>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    Ok(Json(
        json!({"pending": actions::pending_count(&conn, &auth.org_id).map_err(internal)?}),
    ))
}

/// GET /v1/autonomous-agent-actions/:id — the action and its audit trail.
pub async fn get_action(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:read")?;
    let action = actions::get(&conn, &auth.org_id, &id)
        .map_err(internal)?
        .ok_or_else(not_found)?;
    let events = actions::events(&conn, &auth.org_id, &id).map_err(internal)?;
    Ok(Json(json!({"action": action, "events": events})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideActionRequest {
    #[serde(default)]
    payload: Option<Value>,
    #[serde(default)]
    note: Option<String>,
}

/// POST /v1/autonomous-agent-actions/:id/approve — optionally with an edited
/// payload; performs the action right away and returns its final state.
pub async fn approve_action(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
    AppJson(req): AppJson<DecideActionRequest>,
) -> ApiResult<Json<actions::AgentAction>> {
    {
        let db = store.conn();
        let conn = db.lock().map_err(|_| lock_error())?;
        require_explicit_permission(&conn, &auth, None, "autonomous_agent:enable")?;
        let current = actions::get(&conn, &auth.org_id, &id)
            .map_err(internal)?
            .ok_or_else(not_found)?;
        if let Some(payload) = &req.payload {
            business::validate_payload(&current.kind, payload).map_err(internal)?;
        }
        let note = req
            .note
            .as_deref()
            .map(|note| note.chars().take(1000).collect::<String>());
        actions::approve(
            &conn,
            &auth.org_id,
            &id,
            &auth.user_id,
            req.payload.as_ref(),
            note.as_deref(),
        )
        .map_err(internal)?
        .ok_or_else(not_found)?;
    }
    let action = executor::execute(&store, &auth.org_id, &id, &auth.user_id)
        .await
        .map_err(internal)?;
    Ok(Json(action))
}

/// POST /v1/autonomous-agent-actions/:id/reject
pub async fn reject_action(
    State(store): State<SqliteStore>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
    AppJson(req): AppJson<DecideActionRequest>,
) -> ApiResult<Json<actions::AgentAction>> {
    let db = store.conn();
    let conn = db.lock().map_err(|_| lock_error())?;
    require_explicit_permission(&conn, &auth, None, "autonomous_agent:enable")?;
    let note = req
        .note
        .as_deref()
        .map(|note| note.chars().take(1000).collect::<String>());
    Ok(Json(
        actions::reject(&conn, &auth.org_id, &id, &auth.user_id, note.as_deref())
            .map_err(internal)?
            .ok_or_else(not_found)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_state_must_be_signed_unexpired_and_for_gmail() {
        if crate::crypto::encrypt("probe").is_none() {
            return; // no encryption key in this environment
        }
        let now = 1_000_000;
        let make = |purpose: &str, exp: i64| {
            crate::crypto::encrypt(
                &json!({"org_id":"o","user_id":"u","purpose":purpose,"exp":exp}).to_string(),
            )
            .unwrap()
        };
        assert_eq!(
            verify_state(&make("gmail_business_automation", now + 60), now),
            Some(("o".into(), "u".into()))
        );
        assert!(verify_state(&make("gmail_business_automation", now - 1), now).is_none());
        assert!(verify_state(&make("linkedin", now + 60), now).is_none());
        assert!(verify_state("tampered", now).is_none());
    }
}
