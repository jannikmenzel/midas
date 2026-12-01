use std::time::Duration;

use serde_json::{json, Value};

use crate::error::{msg, AppError, AppResult};
use crate::i18n::tr;

const PROTOCOL: &str = "2025-06-18";

pub fn endpoint(url: &str) -> String {
    let base = url.trim().trim_end_matches('/');
    if base.ends_with("/mcp") {
        base.to_string()
    } else {
        format!("{base}/mcp")
    }
}

fn private_host(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host == "localhost" || host.ends_with(".local") || host == "::1" {
        return true;
    }
    let parts: Vec<u8> = host.split('.').filter_map(|p| p.parse().ok()).collect();
    match parts[..] {
        [127, ..] | [10, ..] | [192, 168, ..] => parts.len() == 4,
        [172, b, ..] => parts.len() == 4 && (16..=31).contains(&b),
        _ => false,
    }
}

pub fn normalize_url(url: &str) -> AppResult<String> {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix("/mcp").unwrap_or(url);
    let host = url
        .split_once("://")
        .map(|(_, rest)| rest.split(['/', '?']).next().unwrap_or_default())
        .map(|h| match h.rsplit_once(':') {
            Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) => name,
            _ => h,
        })
        .unwrap_or_default();
    let secure = url.starts_with("https://") || (url.starts_with("http://") && private_host(host));
    if host.is_empty() || !secure {
        return Err(msg(tr!(
            "Enter the https address of Wealthfolio, for example https://wealthfolio.example.com",
            "Gib die https-Adresse von Wealthfolio an, zum Beispiel https://wealthfolio.example.com"
        )));
    }
    Ok(url.to_string())
}

fn unreachable(e: ureq::Error) -> AppError {
    match e {
        ureq::Error::Status(401 | 403, _) => msg(tr!(
            "Wealthfolio did not accept the API key. It needs accounts:read, activities:read and holdings:read.",
            "Wealthfolio hat den API-Key nicht angenommen. Er braucht accounts:read, activities:read und holdings:read."
        )),
        ureq::Error::Status(404, _) => msg(tr!(
            "Wealthfolio was found, but its MCP endpoint is off. Turn on WF_MCP_ENABLED.",
            "Wealthfolio ist erreichbar, aber der MCP-Zugang ist aus. Schalte WF_MCP_ENABLED ein."
        )),
        ureq::Error::Status(code, _) => msg(tr!(
            "Wealthfolio answered with error {code}",
            "Wealthfolio hat mit Fehler {code} geantwortet"
        )),
        ureq::Error::Transport(t) => msg(tr!(
            "Wealthfolio is not reachable: {t}",
            "Wealthfolio ist nicht erreichbar: {t}"
        )),
    }
}

pub fn parse_reply(body: &str, id: u64) -> AppResult<Value> {
    let messages: Vec<Value> = if body.trim_start().starts_with('{') {
        vec![serde_json::from_str(body)?]
    } else {
        body.lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .filter_map(|d| serde_json::from_str(d.trim()).ok())
            .collect()
    };
    let reply = messages
        .into_iter()
        .find(|m| m.get("id").and_then(Value::as_u64) == Some(id))
        .ok_or_else(|| {
            msg(tr!(
                "Wealthfolio sent no answer",
                "Wealthfolio hat nicht geantwortet"
            ))
        })?;
    if let Some(error) = reply.get("error") {
        let text = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        return Err(msg(tr!("Wealthfolio: {text}", "Wealthfolio: {text}")));
    }
    Ok(reply.get("result").cloned().unwrap_or(Value::Null))
}

pub fn tool_value(result: Value) -> AppResult<Value> {
    let text = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return Err(msg(tr!("Wealthfolio: {text}", "Wealthfolio: {text}")));
    }
    match result.get("structuredContent") {
        Some(v) if !v.is_null() => Ok(v.clone()),
        _ => Ok(serde_json::from_str(&text)?),
    }
}

pub struct Client {
    agent: ureq::Agent,
    url: String,
    auth: String,
    session: Option<String>,
    next: u64,
}

impl Client {
    pub fn connect(url: &str, key: &str) -> AppResult<Self> {
        let mut client = Client {
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(60))
                .redirects(0)
                .build(),
            url: endpoint(&normalize_url(url)?),
            auth: format!("Bearer {}", key.trim()),
            session: None,
            next: 0,
        };
        client.rpc(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL,
                "capabilities": {},
                "clientInfo": { "name": "midas", "version": env!("CARGO_PKG_VERSION") }
            }),
        )?;
        client.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        Ok(client)
    }

    fn send(&mut self, body: Value) -> AppResult<String> {
        let mut request = self
            .agent
            .post(&self.url)
            .set("Authorization", &self.auth)
            .set("Content-Type", "application/json")
            .set("Accept", "application/json, text/event-stream");
        if let Some(session) = &self.session {
            request = request
                .set("Mcp-Session-Id", session)
                .set("MCP-Protocol-Version", PROTOCOL);
        }
        let response = request
            .send_string(&body.to_string())
            .map_err(unreachable)?;
        if let Some(session) = response.header("mcp-session-id") {
            self.session = Some(session.to_string());
        }
        Ok(response.into_string()?)
    }

    fn rpc(&mut self, method: &str, params: Value) -> AppResult<Value> {
        self.next += 1;
        let id = self.next;
        let body =
            self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        parse_reply(&body, id)
    }

    pub fn tool(&mut self, name: &str, arguments: Value) -> AppResult<Value> {
        tool_value(self.rpc(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )?)
    }

    pub fn close(self) {
        if let Some(session) = &self.session {
            let _ = self
                .agent
                .delete(&self.url)
                .set("Authorization", &self.auth)
                .set("Mcp-Session-Id", session)
                .call();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_come_as_json_or_as_event_stream() {
        let sse =
            "data: \nid: 0\n\ndata: {\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"ok\":true}}\n\n";
        assert_eq!(parse_reply(sse, 3).unwrap(), json!({ "ok": true }));
        let plain = "{\"jsonrpc\":\"2.0\",\"id\":4,\"error\":{\"message\":\"nope\"}}";
        assert!(parse_reply(plain, 4).is_err());
        let tool =
            json!({ "content": [{ "type": "text", "text": "{\"a\":1}" }], "isError": false });
        assert_eq!(tool_value(tool).unwrap(), json!({ "a": 1 }));
        let failed =
            json!({ "content": [{ "type": "text", "text": "missing scope" }], "isError": true });
        assert!(tool_value(failed).is_err());
    }

    #[test]
    fn the_key_only_travels_over_https_or_inside_the_home_network() {
        assert_eq!(
            normalize_url("https://wf.example.com/mcp/").unwrap(),
            "https://wf.example.com"
        );
        assert!(normalize_url("http://wf.example.com").is_err());
        assert!(normalize_url("wf.example.com").is_err());
        assert!(normalize_url("http://192.168.1.20:8088").is_ok());
        assert!(normalize_url("http://localhost:8088").is_ok());
        assert!(normalize_url("http://nas.local").is_ok());
        assert!(normalize_url("http://172.32.0.1").is_err());
        assert_eq!(
            endpoint("https://wf.example.com/"),
            "https://wf.example.com/mcp"
        );
    }
}
