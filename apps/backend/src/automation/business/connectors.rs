//! Connector kinds for business automations: what each one needs, which API
//! hosts it reaches, a "Probar conexión" check, and the bounded read-only
//! snapshots the worker takes before a run.
//!
//! The agent never holds a connector credential. The worker reads a bounded
//! snapshot with the secret and hands the agent only the data; outward actions
//! come back as pending actions that a person approves, and only then does the
//! server use the secret again (see `executor.rs`).

use anyhow::Result;
use serde_json::{json, Value};

pub const CONNECTOR_KINDS: [&str; 6] = [
    "gmail",
    "whatsapp_kapso",
    "twenty_crm",
    "doblesaque_backoffice",
    "resend",
    "slack",
];

/// Kinds added by this feature (the `slack` kind already existed).
pub const NEW_CONNECTOR_KINDS: [&str; 5] = [
    "gmail",
    "whatsapp_kapso",
    "twenty_crm",
    "doblesaque_backoffice",
    "resend",
];

pub const KAPSO_BASE: &str = "https://api.kapso.ai/meta/whatsapp/v24.0";
pub const GMAIL_BASE: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
const MAX_SOURCE_BYTES: usize = 60_000;
const READ_ONLY_PREFIXES: [&str; 12] = [
    "list_",
    "get_",
    "ver_",
    "listar_",
    "consultar_",
    "buscar_",
    "resumen_",
    "kpis_",
    "estado_",
    "informe_",
    "search_",
    "read_",
];

/// What the admin UI shows for each kind: how to connect it and what to paste.
pub fn kind_catalog() -> Value {
    json!([
        {"kind":"gmail","label":"Gmail","how":"oauth","help":"Abre Google, elige la cuenta de la empresa y acepta. Solo pedimos leer correos y crear borradores; nada se envía sin tu aprobación.","fields":[]},
        {"kind":"whatsapp_kapso","label":"WhatsApp (Kapso)","how":"paste","help":"En Kapso: Integrations → API keys → crea una clave. El Phone number ID está en WhatsApp → Phone numbers.","fields":[
            {"key":"secret","label":"API key de Kapso","secret":true},
            {"key":"phone_number_id","label":"Phone number ID","placeholder":"123456789012345"}]},
        {"kind":"twenty_crm","label":"Twenty CRM","how":"paste","help":"En Twenty: Settings → APIs & Webhooks → crea una API key. La URL es la de tu espacio, por ejemplo https://crm.tuempresa.com.","fields":[
            {"key":"api_url","label":"URL de Twenty","placeholder":"https://crm.tuempresa.com"},
            {"key":"secret","label":"API key","secret":true}]},
        {"kind":"doblesaque_backoffice","label":"Backoffice DobleSaque (MCP)","how":"paste","help":"En el backoffice de DobleSaque: Automatizaciones → Conectar NexusMind. Copia la URL MCP y la clave.","fields":[
            {"key":"mcp_url","label":"URL MCP","placeholder":"https://backoffice.doblesaque.com/mcp"},
            {"key":"secret","label":"Clave","secret":true}]},
        {"kind":"resend","label":"Resend (correo)","how":"paste","help":"En Resend: API Keys → Create (permiso Sending access). El remitente debe ser de un dominio verificado.","fields":[
            {"key":"secret","label":"API key (empieza por re_)","secret":true},
            {"key":"from","label":"Remitente","placeholder":"Equipo <hola@tuempresa.com>"}]},
        {"kind":"slack","label":"Slack","how":"paste","help":"En Slack: crea un Incoming Webhook para el canal de los administradores.","fields":[
            {"key":"secret","label":"Webhook URL","secret":true,"placeholder":"https://hooks.slack.com/services/…"}]}
    ])
}

fn str_field<'a>(metadata: &'a Value, key: &str) -> Option<&'a str> {
    metadata
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// A public `https` URL whose host passes the egress host rules.
pub fn https_host(raw: &str) -> Result<String> {
    let url = reqwest::Url::parse(raw).map_err(|_| anyhow::anyhow!("invalid_connector_url"))?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        anyhow::bail!("invalid_connector_url");
    }
    let host = url
        .host_str()
        .map(str::to_ascii_lowercase)
        .filter(|host| crate::factory::egress::valid_host(host))
        .ok_or_else(|| anyhow::anyhow!("invalid_connector_url"))?;
    Ok(host)
}

fn plain_email(raw: &str) -> bool {
    let address = raw
        .rsplit_once('<')
        .map(|(_, rest)| rest.trim_end_matches('>'))
        .unwrap_or(raw)
        .trim();
    !raw.contains(['\r', '\n'])
        && address.split_once('@').is_some_and(|(user, domain)| {
            !user.is_empty() && domain.contains('.') && !address.contains(char::is_whitespace)
        })
}

pub fn valid_email(raw: &str) -> bool {
    plain_email(raw)
}

/// Shape checks run when a connector is saved (in `put_autonomous_agent_connector`).
pub fn validate(kind: &str, metadata: &Value, secret: Option<&str>) -> Result<()> {
    match kind {
        // Gmail is connected only through Google's consent screen, never pasted.
        "gmail" => anyhow::bail!("gmail_requires_oauth"),
        "whatsapp_kapso" => {
            if !str_field(metadata, "phone_number_id").is_some_and(|id| {
                id.chars().all(|c| c.is_ascii_digit()) && (5..=30).contains(&id.len())
            }) {
                anyhow::bail!("invalid_connector");
            }
        }
        "twenty_crm" => {
            https_host(str_field(metadata, "api_url").unwrap_or(""))?;
        }
        "doblesaque_backoffice" => {
            https_host(str_field(metadata, "mcp_url").unwrap_or(""))?;
        }
        "resend" => {
            if !str_field(metadata, "from").is_some_and(plain_email) {
                anyhow::bail!("invalid_connector");
            }
            if secret.is_some_and(|value| !value.starts_with("re_")) {
                anyhow::bail!("invalid_connector_secret");
            }
        }
        _ => {}
    }
    Ok(())
}

/// The API hosts a connector reaches. Merged into the agent's egress allowlist
/// so a sandboxed executor can reach them through the proxy.
pub fn hosts_for(kind: &str, metadata: &Value) -> Vec<String> {
    let mut hosts: Vec<String> = match kind {
        "gmail" => vec![
            "gmail.googleapis.com".into(),
            "oauth2.googleapis.com".into(),
        ],
        "whatsapp_kapso" => vec!["api.kapso.ai".into()],
        "resend" => vec!["api.resend.com".into()],
        "slack" => vec!["hooks.slack.com".into()],
        "twenty_crm" => str_field(metadata, "api_url")
            .and_then(|url| https_host(url).ok())
            .into_iter()
            .collect(),
        "doblesaque_backoffice" => str_field(metadata, "mcp_url")
            .and_then(|url| https_host(url).ok())
            .into_iter()
            .collect(),
        _ => Vec::new(),
    };
    hosts.dedup();
    hosts
}

/// `existing` (the agent's own `sandbox_allowed_hosts`) plus the connector
/// hosts, deduplicated, order kept, never more than the sandbox limit.
pub fn merge_hosts(existing: &[String], extra: &[String]) -> Result<Vec<String>> {
    let mut merged: Vec<String> = Vec::new();
    for host in existing.iter().chain(extra.iter()) {
        let host = host.to_ascii_lowercase();
        if !crate::factory::egress::valid_host(&host) {
            anyhow::bail!("invalid_sandbox_allowed_hosts");
        }
        if !merged.contains(&host) {
            merged.push(host);
        }
    }
    if merged.len() > crate::factory::sandbox::MAX_SANDBOX_HOSTS {
        anyhow::bail!("too_many_sandbox_hosts");
    }
    Ok(merged)
}

pub fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_default()
}

/// Admin-provided URLs (Twenty, the backoffice MCP) must resolve to public
/// addresses: the server calls them, so a private one would be an SSRF.
pub async fn ensure_public(raw: &str) -> Result<reqwest::Url> {
    https_host(raw)?;
    let url = reqwest::Url::parse(raw)?;
    if !crate::automation::worker::is_public_http_url(&url).await {
        anyhow::bail!("connector_url_not_public");
    }
    Ok(url)
}

fn cap(value: Value) -> Value {
    let text = value.to_string();
    if text.len() <= MAX_SOURCE_BYTES {
        return value;
    }
    json!({"truncated": true, "text": text.chars().take(MAX_SOURCE_BYTES).collect::<String>()})
}

async fn checked(response: reqwest::Response, code: &str) -> Result<Value> {
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        // Provider bodies can echo request data; keep only the status.
        anyhow::bail!("{code}_http_{}", status.as_u16());
    }
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn twenty_base(metadata: &Value) -> String {
    str_field(metadata, "api_url")
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string()
}

/// "Probar conexión": one cheap read per kind. Returns what the UI shows.
pub async fn test_connection(kind: &str, metadata: &Value, secret: &str) -> Result<Value> {
    let client = http();
    match kind {
        "gmail" => {
            let token = super::gmail::bundle_access_token(secret)?;
            let profile = checked(
                client
                    .get(format!("{GMAIL_BASE}/profile"))
                    .bearer_auth(token)
                    .send()
                    .await?,
                "gmail",
            )
            .await?;
            Ok(
                json!({"ok":true,"detail":format!("Conectado como {}", profile.get("emailAddress").and_then(Value::as_str).unwrap_or("(sin correo)"))}),
            )
        }
        "whatsapp_kapso" => {
            let id = str_field(metadata, "phone_number_id").unwrap_or("");
            checked(
                client
                    .get(format!("{KAPSO_BASE}/{id}/messages?limit=1"))
                    .header("X-API-Key", secret)
                    .send()
                    .await?,
                "kapso",
            )
            .await?;
            Ok(json!({"ok":true,"detail":"Kapso respondió y el número está disponible."}))
        }
        "twenty_crm" => {
            let base = twenty_base(metadata);
            ensure_public(&base).await?;
            checked(
                client
                    .get(format!("{base}/rest/companies?limit=1"))
                    .bearer_auth(secret)
                    .send()
                    .await?,
                "twenty",
            )
            .await?;
            Ok(json!({"ok":true,"detail":"Twenty respondió: el CRM está conectado."}))
        }
        "doblesaque_backoffice" => {
            let url = str_field(metadata, "mcp_url").unwrap_or("");
            ensure_public(url).await?;
            let mut session = Mcp::connect(url, secret).await?;
            let tools = session.read_only_tools().await?;
            Ok(
                json!({"ok":true,"detail":format!("Backoffice conectado: {} herramientas de solo lectura.", tools.len()),"read_only_tools":tools}),
            )
        }
        "resend" => {
            let response = client
                .get("https://api.resend.com/domains")
                .bearer_auth(secret)
                .send()
                .await?;
            // A send-only key cannot list domains; Resend answers 401 with
            // `restricted_api_key`, which still proves the key exists.
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            if status.is_success() || body.contains("restricted_api_key") {
                Ok(json!({"ok":true,"detail":"Resend aceptó la clave."}))
            } else {
                anyhow::bail!("resend_http_{}", status.as_u16())
            }
        }
        "slack" => {
            crate::automation::connectors::validate_slack_webhook(secret)?;
            Ok(
                json!({"ok":true,"detail":"El webhook de Slack tiene el formato correcto (no enviamos mensajes de prueba)."}),
            )
        }
        _ => anyhow::bail!("invalid_connector_kind"),
    }
}

/// Minimal MCP (streamable HTTP) client: initialize, then JSON-RPC calls.
pub struct Mcp {
    url: String,
    key: String,
    session: Option<String>,
    next_id: i64,
}

fn parse_rpc(body: &str, id: i64) -> Option<Value> {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        return Some(value);
    }
    body.lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
        .find(|value| value.get("id").and_then(Value::as_i64) == Some(id))
}

impl Mcp {
    pub async fn connect(url: &str, key: &str) -> Result<Self> {
        let mut mcp = Self {
            url: url.to_string(),
            key: key.to_string(),
            session: None,
            next_id: 0,
        };
        mcp.request("initialize", json!({"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"nexusmind-business-automations","version":"1"}})).await?;
        let _ = mcp
            .post(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .await;
        Ok(mcp)
    }

    async fn post(&mut self, body: Value) -> Result<(reqwest::header::HeaderMap, String)> {
        let mut request = http()
            .post(&self.url)
            .bearer_auth(&self.key)
            .header("Accept", "application/json, text/event-stream")
            .json(&body);
        if let Some(session) = &self.session {
            request = request.header("Mcp-Session-Id", session);
        }
        let response = request.send().await?;
        if !response.status().is_success() {
            anyhow::bail!("mcp_http_{}", response.status().as_u16());
        }
        let headers = response.headers().clone();
        Ok((headers, response.text().await.unwrap_or_default()))
    }

    pub async fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        let (headers, body) = self
            .post(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        if let Some(session) = headers.get("mcp-session-id").and_then(|v| v.to_str().ok()) {
            self.session = Some(session.to_string());
        }
        let value = parse_rpc(&body, id).ok_or_else(|| anyhow::anyhow!("mcp_invalid_response"))?;
        if value.get("error").is_some() {
            anyhow::bail!("mcp_error");
        }
        Ok(value.get("result").cloned().unwrap_or(Value::Null))
    }

    /// Tools that declare `readOnlyHint` or whose name reads as a query.
    pub async fn read_only_tools(&mut self) -> Result<Vec<String>> {
        let result = self.request("tools/list", json!({})).await?;
        Ok(result
            .get("tools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|tool| is_read_only_tool(tool))
            .filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_string))
            .take(100)
            .collect())
    }
}

pub fn is_read_only_tool(tool: &Value) -> bool {
    if tool
        .pointer("/annotations/readOnlyHint")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return true;
    }
    if tool
        .pointer("/annotations/destructiveHint")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return false;
    }
    tool.get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| {
            READ_ONLY_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix))
        })
}

fn read_number(spec: &Value, key: &str, default: u64, max: u64) -> u64 {
    spec.get(key)
        .and_then(Value::as_u64)
        .unwrap_or(default)
        .clamp(1, max)
}

/// Gmail search for a read: the recipe's fixed query or the agent's input.
pub fn gmail_query(spec: &Value, inputs: &Value) -> Option<String> {
    spec.get("query_input")
        .and_then(Value::as_str)
        .and_then(|name| inputs.get(name))
        .and_then(Value::as_str)
        .or_else(|| spec.get("query").and_then(Value::as_str))
        .map(str::trim)
        .filter(|query| !query.is_empty())
        .map(|query| query.chars().take(300).collect())
}

/// One bounded, read-only snapshot of a connector for a run.
pub async fn read_source(
    kind: &str,
    metadata: &Value,
    secret: &str,
    spec: &Value,
    inputs: &Value,
    config: &Value,
) -> Result<Value> {
    let client = http();
    match kind {
        "gmail" => {
            let token = super::gmail::bundle_access_token(secret)?;
            let query = gmail_query(spec, inputs).unwrap_or_else(|| "newer_than:2d".into());
            let max = read_number(spec, "max_messages", 20, 40);
            super::gmail::read_messages(&client, &token, &query, max)
                .await
                .map(|messages| json!({"query":query,"messages":messages}))
        }
        "whatsapp_kapso" => {
            let id = str_field(metadata, "phone_number_id").unwrap_or("");
            let limit = read_number(spec, "limit", 30, 60);
            let url = format!("{KAPSO_BASE}/{id}/messages?limit={limit}&fields=kapso(direction,contact_name,whatsapp_conversation_id)");
            let value = checked(
                client.get(url).header("X-API-Key", secret).send().await?,
                "kapso",
            )
            .await?;
            Ok(cap(
                json!({"messages": value.get("data").cloned().unwrap_or(value)}),
            ))
        }
        "twenty_crm" => {
            let base = twenty_base(metadata);
            ensure_public(&base).await?;
            let limit = read_number(spec, "limit", 40, 100);
            let mut out = serde_json::Map::new();
            for object in spec
                .get("objects")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .take(6)
            {
                if !object
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    continue;
                }
                let value = match client
                    .get(format!("{base}/rest/{object}?limit={limit}"))
                    .bearer_auth(secret)
                    .send()
                    .await
                {
                    Ok(response) => checked(response, "twenty")
                        .await
                        .map(|v| v.pointer(&format!("/data/{object}")).cloned().unwrap_or(v)),
                    Err(error) => Err(error.into()),
                };
                out.insert(
                    object.into(),
                    match value {
                        Ok(value) => cap(value),
                        Err(error) => json!({"unavailable": error.to_string()}),
                    },
                );
            }
            Ok(Value::Object(out))
        }
        "doblesaque_backoffice" => {
            let url = str_field(metadata, "mcp_url").unwrap_or("");
            ensure_public(url).await?;
            let mut session = Mcp::connect(url, secret).await?;
            let allowed = session.read_only_tools().await?;
            // The agent config chooses which read-only tools feed the run
            // (`backoffice_tools`), falling back to the recipe's suggestions.
            let wanted: Vec<String> = config
                .get("backoffice_tools")
                .and_then(Value::as_array)
                .or_else(|| spec.get("tools").and_then(Value::as_array))
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .take(8)
                .collect();
            let mut out = serde_json::Map::new();
            for tool in wanted.iter().filter(|tool| allowed.contains(tool)) {
                let value = session
                    .request("tools/call", json!({"name": tool, "arguments": {}}))
                    .await
                    .map(cap)
                    .unwrap_or_else(|error| json!({"unavailable": error.to_string()}));
                out.insert(tool.clone(), value);
            }
            Ok(json!({"available_read_only_tools": allowed, "results": out}))
        }
        _ => Ok(Value::Null),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_merge_dedupes_and_respects_the_limit() {
        let existing = vec!["api.kapso.ai".to_string(), "Example.com".to_string()];
        let merged = merge_hosts(&existing, &hosts_for("whatsapp_kapso", &json!({}))).unwrap();
        assert_eq!(merged, vec!["api.kapso.ai", "example.com"]);
        let many: Vec<String> = (0..15).map(|i| format!("h{i}.acme.test")).collect();
        assert!(merge_hosts(&many, &["api.resend.com".into()]).is_ok());
        assert_eq!(
            merge_hosts(&many, &hosts_for("gmail", &json!({})))
                .unwrap_err()
                .to_string(),
            "too_many_sandbox_hosts"
        );
        assert!(merge_hosts(&["*.evil.test".into()], &[]).is_err());
    }

    #[test]
    fn url_connectors_contribute_their_own_host() {
        assert_eq!(
            hosts_for("twenty_crm", &json!({"api_url":"https://crm.acme.com/"})),
            vec!["crm.acme.com"]
        );
        assert_eq!(
            hosts_for(
                "doblesaque_backoffice",
                &json!({"mcp_url":"https://bo.doblesaque.com/mcp"})
            ),
            vec!["bo.doblesaque.com"]
        );
        assert!(hosts_for("twenty_crm", &json!({"api_url":"http://10.0.0.1"})).is_empty());
    }

    #[test]
    fn connector_shapes_are_checked_on_save() {
        assert_eq!(
            validate("gmail", &json!({}), Some("x"))
                .unwrap_err()
                .to_string(),
            "gmail_requires_oauth"
        );
        assert!(validate(
            "whatsapp_kapso",
            &json!({"phone_number_id":"1234567890"}),
            Some("k")
        )
        .is_ok());
        assert!(validate(
            "whatsapp_kapso",
            &json!({"phone_number_id":"abc"}),
            Some("k")
        )
        .is_err());
        assert!(validate(
            "twenty_crm",
            &json!({"api_url":"https://crm.acme.com"}),
            Some("k")
        )
        .is_ok());
        assert!(validate(
            "twenty_crm",
            &json!({"api_url":"http://crm.acme.com"}),
            Some("k")
        )
        .is_err());
        assert!(validate(
            "twenty_crm",
            &json!({"api_url":"https://user:pw@crm.acme.com"}),
            Some("k")
        )
        .is_err());
        assert!(validate(
            "doblesaque_backoffice",
            &json!({"mcp_url":"https://127.0.0.1/mcp"}),
            Some("k")
        )
        .is_err());
        assert!(validate(
            "resend",
            &json!({"from":"Equipo <hola@acme.com>"}),
            Some("re_123")
        )
        .is_ok());
        assert!(validate("resend", &json!({"from":"hola@acme.com"}), Some("sk_123")).is_err());
        assert!(validate(
            "resend",
            &json!({"from":"a@b.com\r\nBcc: x@y.com"}),
            Some("re_1")
        )
        .is_err());
    }

    #[test]
    fn read_only_tools_are_recognised_conservatively() {
        assert!(is_read_only_tool(
            &json!({"name":"crear_reserva","annotations":{"readOnlyHint":true}})
        ));
        assert!(is_read_only_tool(&json!({"name":"listar_clubes"})));
        assert!(!is_read_only_tool(
            &json!({"name":"listar_y_borrar","annotations":{"destructiveHint":true}})
        ));
        assert!(!is_read_only_tool(&json!({"name":"cancelar_plan"})));
    }

    #[test]
    fn mcp_responses_parse_as_json_or_sse() {
        assert_eq!(parse_rpc("{\"id\":1,\"result\":{}}", 1).unwrap()["id"], 1);
        let sse =
            "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"ok\":true}}\n\n";
        assert_eq!(parse_rpc(sse, 2).unwrap()["result"]["ok"], true);
        assert!(parse_rpc("data: {\"id\":3}", 2).is_none());
    }

    #[test]
    fn gmail_query_prefers_the_agent_input() {
        let spec = json!({"query_input":"gmail_query","query":"fallback"});
        assert_eq!(
            gmail_query(&spec, &json!({"gmail_query":"label:facturas"})).unwrap(),
            "label:facturas"
        );
        assert_eq!(gmail_query(&spec, &json!({})).unwrap(), "fallback");
    }
}
