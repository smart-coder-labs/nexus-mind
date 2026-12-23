//! Gmail for business automations: Google OAuth (authorization code, offline)
//! modeled on `automation/linkedin.rs`, a bounded inbox read, and draft→send
//! for an approved email. Scopes are `gmail.readonly` (read the inbox) and
//! `gmail.compose` (create a draft and send it once a person approved it).
//!
//! Instance configuration (env): `GOOGLE_OAUTH_CLIENT_ID`,
//! `GOOGLE_OAUTH_CLIENT_SECRET` and `PUBLIC_API_BASE_URL`; the redirect URI is
//! `{PUBLIC_API_BASE_URL}/v1/business-automations/gmail/callback`.

use anyhow::Result;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};

use super::connectors::GMAIL_BASE;

pub const SCOPES: &str =
    "https://www.googleapis.com/auth/gmail.readonly https://www.googleapis.com/auth/gmail.compose";
pub const ENV_VARS: [&str; 3] = [
    "GOOGLE_OAUTH_CLIENT_ID",
    "GOOGLE_OAUTH_CLIENT_SECRET",
    "PUBLIC_API_BASE_URL",
];
/// How long a consent link stays valid.
pub const STATE_TTL_SECONDS: i64 = 15 * 60;

pub struct GoogleApp {
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
}

/// The env vars that are missing, so the UI can say exactly what to set.
pub fn missing_env() -> Vec<&'static str> {
    ENV_VARS
        .iter()
        .copied()
        .filter(|name| {
            std::env::var(name)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .is_none()
        })
        .collect()
}

pub fn app_from_env() -> Result<GoogleApp> {
    if !missing_env().is_empty() {
        anyhow::bail!("gmail_not_configured");
    }
    let base = std::env::var("PUBLIC_API_BASE_URL")?;
    Ok(GoogleApp {
        client_id: std::env::var("GOOGLE_OAUTH_CLIENT_ID")?,
        client_secret: std::env::var("GOOGLE_OAUTH_CLIENT_SECRET")?,
        redirect_uri: format!(
            "{}/v1/business-automations/gmail/callback",
            base.trim_end_matches('/')
        ),
    })
}

pub fn authorize_url(app: &GoogleApp, state: &str) -> Result<String> {
    Ok(reqwest::Url::parse_with_params(
        "https://accounts.google.com/o/oauth2/v2/auth",
        &[
            ("response_type", "code"),
            ("client_id", app.client_id.as_str()),
            ("redirect_uri", app.redirect_uri.as_str()),
            ("scope", SCOPES),
            ("access_type", "offline"),
            // Always show consent so Google returns a refresh token.
            ("prompt", "consent"),
            ("state", state),
        ],
    )?
    .to_string())
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
}

async fn token_request(app: &GoogleApp, extra: &[(&str, &str)]) -> Result<TokenResponse> {
    let mut form: Vec<(&str, &str)> = extra.to_vec();
    form.push(("client_id", app.client_id.as_str()));
    form.push(("client_secret", app.client_secret.as_str()));
    let response = super::connectors::http()
        .post("https://oauth2.googleapis.com/token")
        .form(&form)
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!("gmail_oauth_{}", status.as_u16());
    }
    Ok(serde_json::from_str(&text)?)
}

/// Exchange the consent code; returns the token bundle JSON to encrypt.
pub async fn exchange_code(app: &GoogleApp, code: &str) -> Result<String> {
    let token = token_request(
        app,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", app.redirect_uri.as_str()),
        ],
    )
    .await?;
    let refresh = token
        .refresh_token
        .ok_or_else(|| anyhow::anyhow!("gmail_no_refresh_token"))?;
    Ok(bundle(&token.access_token, &refresh, token.expires_in))
}

fn bundle(access: &str, refresh: &str, expires_in: Option<i64>) -> String {
    json!({
        "access_token": access,
        "refresh_token": refresh,
        "expires_at": chrono::Utc::now().timestamp() + expires_in.unwrap_or(3600).max(0),
    })
    .to_string()
}

pub fn bundle_access_token(secret: &str) -> Result<String> {
    let value: Value =
        serde_json::from_str(secret).map_err(|_| anyhow::anyhow!("gmail_token_invalid"))?;
    value
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| anyhow::anyhow!("gmail_token_invalid"))
}

pub fn needs_refresh(secret: &str, now: i64) -> bool {
    serde_json::from_str::<Value>(secret)
        .ok()
        .and_then(|value| value.get("expires_at").and_then(Value::as_i64))
        .is_none_or(|expires_at| expires_at - 120 <= now)
}

/// A new token bundle when the stored one is about to expire, else None.
pub async fn refreshed(secret: &str) -> Result<Option<String>> {
    if !needs_refresh(secret, chrono::Utc::now().timestamp()) {
        return Ok(None);
    }
    let value: Value =
        serde_json::from_str(secret).map_err(|_| anyhow::anyhow!("gmail_token_invalid"))?;
    let refresh = value
        .get("refresh_token")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("gmail_reconnect_required"))?;
    let app = app_from_env()?;
    let token = token_request(
        &app,
        &[("grant_type", "refresh_token"), ("refresh_token", refresh)],
    )
    .await?;
    Ok(Some(bundle(
        &token.access_token,
        token.refresh_token.as_deref().unwrap_or(refresh),
        token.expires_in,
    )))
}

pub async fn profile_email(access_token: &str) -> Result<String> {
    let response = super::connectors::http()
        .get(format!("{GMAIL_BASE}/profile"))
        .bearer_auth(access_token)
        .send()
        .await?;
    if !response.status().is_success() {
        anyhow::bail!("gmail_http_{}", response.status().as_u16());
    }
    let value: Value = response.json().await?;
    Ok(value
        .get("emailAddress")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string())
}

fn header<'a>(payload: &'a Value, name: &str) -> &'a str {
    payload
        .get("headers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|h| {
            h.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
        .and_then(|h| h.get("value").and_then(Value::as_str))
        .unwrap_or("")
}

fn text_body(part: &Value, attachments: &mut Vec<String>) -> String {
    if let Some(name) = part
        .get("filename")
        .and_then(Value::as_str)
        .filter(|n| !n.is_empty())
    {
        attachments.push(name.chars().take(200).collect());
    }
    let mut out = String::new();
    if part.get("mimeType").and_then(Value::as_str) == Some("text/plain") {
        if let Some(data) = part.pointer("/body/data").and_then(Value::as_str) {
            if let Ok(bytes) =
                base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(data.trim_end_matches('='))
            {
                out.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
    }
    for child in part
        .get("parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        out.push_str(&text_body(child, attachments));
    }
    out
}

/// A compact view of one Gmail message: headers, snippet, text, attachment names.
pub fn summarize_message(message: &Value) -> Value {
    let payload = message.get("payload").cloned().unwrap_or(Value::Null);
    let mut attachments = Vec::new();
    let text = text_body(&payload, &mut attachments);
    json!({
        "message_id": message.get("id"),
        "thread_id": message.get("threadId"),
        "from": header(&payload, "From"),
        "to": header(&payload, "To"),
        "subject": header(&payload, "Subject"),
        "date": header(&payload, "Date"),
        "snippet": message.get("snippet"),
        "text": text.chars().take(3000).collect::<String>(),
        "attachments": attachments,
    })
}

pub async fn read_messages(
    client: &reqwest::Client,
    token: &str,
    query: &str,
    max: u64,
) -> Result<Vec<Value>> {
    let list = client
        .get(format!("{GMAIL_BASE}/messages"))
        .query(&[("q", query), ("maxResults", &max.to_string())])
        .bearer_auth(token)
        .send()
        .await?;
    if !list.status().is_success() {
        anyhow::bail!("gmail_http_{}", list.status().as_u16());
    }
    let list: Value = list.json().await?;
    let mut out = Vec::new();
    for id in list
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("id").and_then(Value::as_str))
        .take(max as usize)
    {
        let response = client
            .get(format!("{GMAIL_BASE}/messages/{id}?format=full"))
            .bearer_auth(token)
            .send()
            .await?;
        if response.status().is_success() {
            let message: Value = response.json().await?;
            out.push(summarize_message(&message));
        }
    }
    Ok(out)
}

fn encoded_subject(subject: &str) -> String {
    let clean: String = subject
        .chars()
        .filter(|c| *c != '\r' && *c != '\n')
        .take(300)
        .collect();
    format!(
        "=?UTF-8?B?{}?=",
        base64::engine::general_purpose::STANDARD.encode(clean)
    )
}

/// RFC 2822 message (base64url) for Gmail's `raw` field. `to` is validated by
/// the caller; CR/LF can never reach a header.
pub fn raw_message(to: &str, subject: &str, body: &str) -> Result<String> {
    if !super::connectors::valid_email(to) {
        anyhow::bail!("invalid_recipient");
    }
    let message = format!(
        "To: {to}\r\nSubject: {}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=\"UTF-8\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}",
        encoded_subject(subject),
        base64::engine::general_purpose::STANDARD.encode(body)
    );
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(message))
}

/// Create the draft, then send it. Returns the sent message id.
pub async fn send_via_draft(token: &str, to: &str, subject: &str, body: &str) -> Result<String> {
    let client = super::connectors::http();
    let raw = raw_message(to, subject, body)?;
    let draft = client
        .post(format!("{GMAIL_BASE}/drafts"))
        .bearer_auth(token)
        .json(&json!({"message":{"raw":raw}}))
        .send()
        .await?;
    if !draft.status().is_success() {
        anyhow::bail!("gmail_http_{}", draft.status().as_u16());
    }
    let draft: Value = draft.json().await?;
    let draft_id = draft
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("gmail_invalid_response"))?;
    let sent = client
        .post(format!("{GMAIL_BASE}/drafts/send"))
        .bearer_auth(token)
        .json(&json!({"id":draft_id}))
        .send()
        .await?;
    if !sent.status().is_success() {
        anyhow::bail!("gmail_http_{}", sent.status().as_u16());
    }
    let sent: Value = sent.json().await?;
    Ok(sent
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or(draft_id)
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_message_never_lets_a_header_be_injected() {
        assert!(raw_message("cliente@acme.com\r\nBcc: x@evil.test", "hola", "x").is_err());
        let raw = raw_message(
            "cliente@acme.com",
            "Asunto\r\nBcc: x@evil.test",
            "Hola ñandú",
        )
        .unwrap();
        let decoded = String::from_utf8(
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(raw)
                .unwrap(),
        )
        .unwrap();
        assert!(!decoded.contains("Bcc:"));
        assert!(decoded.starts_with("To: cliente@acme.com\r\nSubject: =?UTF-8?B?"));
    }

    #[test]
    fn refresh_is_needed_near_expiry_or_when_unknown() {
        let now = 1_000_000;
        assert!(needs_refresh(
            &json!({"access_token":"a","expires_at":now + 60}).to_string(),
            now
        ));
        assert!(!needs_refresh(
            &json!({"access_token":"a","expires_at":now + 3000}).to_string(),
            now
        ));
        assert!(needs_refresh("{}", now));
    }

    #[test]
    fn messages_are_summarised_with_text_and_attachment_names() {
        let data = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("Factura 123 por $100");
        let message = json!({"id":"m1","threadId":"t1","snippet":"Factura","payload":{"headers":[{"name":"From","value":"prov@acme.com"},{"name":"Subject","value":"Factura"}],"parts":[{"mimeType":"text/plain","body":{"data":data}},{"mimeType":"application/pdf","filename":"factura.pdf","body":{}}]}});
        let summary = summarize_message(&message);
        assert_eq!(summary["from"], "prov@acme.com");
        assert_eq!(summary["text"], "Factura 123 por $100");
        assert_eq!(summary["attachments"][0], "factura.pdf");
    }

    #[test]
    fn missing_env_lists_exact_variable_names() {
        for name in missing_env() {
            assert!(ENV_VARS.contains(&name));
        }
    }
}
