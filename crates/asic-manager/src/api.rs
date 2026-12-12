//! Client for the cgminer RPC API, also spoken by most ASIC firmware
//! derived from cgminer (default TCP port 4028).
//!
//! Protocol: one request per TCP connection. The request is JSON,
//! `{"command":"summary"}` or `{"command":"switchpool","parameter":"1"}`.
//! The reply is JSON terminated by a NUL byte, and starts with a `STATUS`
//! section whose `STATUS` is S(uccess), I(nfo), W(arning), E(rror) or
//! F(atal).
//!
//! Only the commands below can be sent: read-only queries, and pool
//! actions that firmware allows only to privileged API clients.

use crate::json::{self, Json};
use std::fmt;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 4028;
const MAX_REPLY_BYTES: u64 = 2 * 1024 * 1024;

/// Read-only commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    Version,
    Summary,
    Pools,
    Stats,
    Devs,
}

impl Query {
    fn command(self) -> &'static str {
        match self {
            Query::Version => "version",
            Query::Summary => "summary",
            Query::Pools => "pools",
            Query::Stats => "stats",
            Query::Devs => "devs",
        }
    }
}

/// Privileged pool actions. Stock firmware often refuses these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolAction {
    SwitchTo(u32),
    Enable(u32),
    Disable(u32),
}

impl PoolAction {
    fn command(self) -> (&'static str, String) {
        match self {
            PoolAction::SwitchTo(n) => ("switchpool", n.to_string()),
            PoolAction::Enable(n) => ("enablepool", n.to_string()),
            PoolAction::Disable(n) => ("disablepool", n.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ApiError {
    Unreachable(String),
    Io(String),
    Malformed(String),
    AccessDenied(String),
    Refused(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Unreachable(e) => write!(f, "miner not reachable: {e}"),
            ApiError::Io(e) => write!(f, "connection problem: {e}"),
            ApiError::Malformed(e) => write!(f, "unreadable reply from the miner: {e}"),
            ApiError::AccessDenied(m) => write!(
                f,
                "the miner refused this command ({m}). Its API allows read-only access from this computer; \
                 change pools in the miner's web page instead"
            ),
            ApiError::Refused(m) => write!(f, "the miner reported an error: {m}"),
        }
    }
}

impl std::error::Error for ApiError {}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn send(addr: SocketAddr, command: &str, parameter: Option<&str>, timeout: Duration) -> Result<Json, ApiError> {
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(|e| ApiError::Unreachable(e.to_string()))?;
    stream
        .set_read_timeout(Some(timeout))
        .and_then(|_| stream.set_write_timeout(Some(timeout)))
        .map_err(|e| ApiError::Io(e.to_string()))?;

    let request = match parameter {
        Some(p) => format!(r#"{{"command":"{}","parameter":"{}"}}"#, escape(command), escape(p)),
        None => format!(r#"{{"command":"{}"}}"#, escape(command)),
    };
    stream.write_all(request.as_bytes()).map_err(|e| ApiError::Io(e.to_string()))?;

    let mut raw = Vec::new();
    let mut limited = (&mut stream).take(MAX_REPLY_BYTES);
    let mut buf = [0u8; 8192];
    loop {
        match limited.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if raw.contains(&0) {
                    break;
                }
            }
            Err(e) if raw.is_empty() => return Err(ApiError::Io(e.to_string())),
            Err(_) => break,
        }
    }
    if let Some(end) = raw.iter().position(|&b| b == 0) {
        raw.truncate(end);
    }
    let text = String::from_utf8_lossy(&raw);
    let reply = json::parse(&text).map_err(|e| ApiError::Malformed(e.to_string()))?;
    check_status(&reply)?;
    Ok(reply)
}

/// Inspect the STATUS section: S, I and W are fine; E and F are errors.
pub fn check_status(reply: &Json) -> Result<(), ApiError> {
    let status = reply
        .get("STATUS")
        .and_then(|s| s.at(0))
        .ok_or_else(|| ApiError::Malformed("no STATUS section".into()))?;
    let code = status.get("STATUS").and_then(Json::as_str).unwrap_or("");
    let msg = status.get("Msg").and_then(Json::as_str).unwrap_or("").to_string();
    match code {
        "S" | "I" | "W" => Ok(()),
        _ if msg.to_ascii_lowercase().contains("access denied") => Err(ApiError::AccessDenied(msg)),
        _ => Err(ApiError::Refused(if msg.is_empty() { code.to_string() } else { msg })),
    }
}

pub fn query(addr: SocketAddr, q: Query, timeout: Duration) -> Result<Json, ApiError> {
    send(addr, q.command(), None, timeout)
}

/// Run a privileged pool action. Returns the miner's message.
pub fn pool_action(addr: SocketAddr, action: PoolAction, timeout: Duration) -> Result<String, ApiError> {
    let (command, parameter) = action.command();
    let reply = send(addr, command, Some(&parameter), timeout)?;
    Ok(reply
        .get("STATUS")
        .and_then(|s| s.at(0))
        .and_then(|s| s.get("Msg"))
        .and_then(Json::as_str)
        .unwrap_or("done")
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_requests() {
        assert_eq!(escape(r#"a"b\c"#), r#"a\"b\\c"#);
    }

    #[test]
    fn status_codes() {
        let ok = json::parse(r#"{"STATUS":[{"STATUS":"S","Msg":"Summary"}]}"#).unwrap();
        assert_eq!(check_status(&ok), Ok(()));
        let denied = json::parse(r#"{"STATUS":[{"STATUS":"E","Code":45,"Msg":"Access denied to 'switchpool' command"}]}"#).unwrap();
        assert!(matches!(check_status(&denied), Err(ApiError::AccessDenied(_))));
        let err = json::parse(r#"{"STATUS":[{"STATUS":"E","Code":14,"Msg":"Invalid command"}]}"#).unwrap();
        assert_eq!(check_status(&err), Err(ApiError::Refused("Invalid command".into())));
        assert!(matches!(check_status(&json::parse("{}").unwrap()), Err(ApiError::Malformed(_))));
    }
}
