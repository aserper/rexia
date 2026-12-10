//! Reaching saved tailnet hosts through this computer's Rex server, as Rex for Mac's
//! "Connect through this server's Tailscale" does. When the local server's built-in
//! Tailscale runs with `outbound` on, a connection to a host on the tailnet asks the server
//! to open it: `GET /api/tailnet/dial?host=…&port=…` over its Unix socket, upgraded to
//! `rex.bytes.v1` (`rex.tailnet.tcp.v1` on older servers, which say which they want), after
//! which the socket carries the bytes to and from the host. TLS and
//! the WebSocket then run over it as they would over TCP. The server only reaches hosts in
//! its host list, which is where rexia saves remote hosts.
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::{net::IpAddr, sync::RwLock};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
};

/// An API revision whose `server.tailscale.enable` takes `outbound`: the earliest known to,
/// since `enable` rejects arguments it doesn't know.
pub const OUTBOUND_REVISION: u32 = 32;
/// The longest response head the server sends before switching protocols.
const MAX_HEAD: usize = 16 * 1024;
/// The protocol to ask for first; servers that want another name it in their answer.
const PROTOCOL: &str = "rex.bytes.v1";

/// Where to ask for tailnet connections, while the local server offers them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relay {
    /// The local server's Unix socket.
    pub socket: String,
    /// The tailnet's MagicDNS suffix, such as `tail1234.ts.net` or a Headscale domain.
    pub suffix: Option<String>,
}

static RELAY: RwLock<Option<Relay>> = RwLock::new(None);

/// Reach tailnet hosts through `relay` from now on, or directly with `None`.
pub fn set(relay: Option<Relay>) {
    *RELAY.write().unwrap_or_else(|e| e.into_inner()) = relay;
}

pub fn current() -> Option<Relay> {
    RELAY.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The relay the local server at `socket` offers, from its `server.status`: one while its
/// built-in Tailscale runs with outbound connections on.
pub fn offered(socket: &str, status: &Value) -> Option<Relay> {
    let tailscale = &status["tailscale"];
    if tailscale["outbound"] != true || tailscale["state"] != "running" {
        return None;
    }
    let suffix = tailscale["dns_name"]
        .as_str()
        .map(|name| name.trim_end_matches('.'))
        .and_then(|name| name.split_once('.'))
        .map(|(_, suffix)| suffix.to_owned())
        .filter(|suffix| !suffix.is_empty());
    Some(Relay {
        socket: socket.to_owned(),
        suffix,
    })
}

/// Whether `host` is on the tailnet: a Tailscale address, or a name under `.ts.net` or the
/// tailnet's own MagicDNS suffix.
pub fn on_tailnet(host: &str, suffix: Option<&str>) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = host.parse::<IpAddr>() {
        return match ip {
            // 100.64.0.0/10, Tailscale's carrier-grade NAT range.
            IpAddr::V4(v4) => v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64,
            // fd7a:115c:a1e0::/48, Tailscale's IPv6 range.
            IpAddr::V6(v6) => v6.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
        };
    }
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let under = |domain: &str| {
        let domain = domain.trim_end_matches('.').to_ascii_lowercase();
        host.len() > domain.len() + 1
            && host.ends_with(&domain)
            && host.as_bytes()[host.len() - domain.len() - 1] == b'.'
    };
    under("ts.net") || suffix.is_some_and(under)
}

/// Open a connection to `host`:`port` on the tailnet through `relay`.
pub async fn dial(relay: &Relay, host: &str, port: u16) -> Result<UnixStream> {
    match request(relay, host, port, PROTOCOL).await? {
        Answer::Open(stream) => Ok(stream),
        // An older or newer server names the protocol it speaks; ask again in it.
        Answer::Wants(protocol) if protocol != PROTOCOL => {
            match request(relay, host, port, &protocol).await? {
                Answer::Open(stream) => Ok(stream),
                Answer::Wants(protocol) => bail!("the Rex server wants {protocol} again"),
                Answer::Refused(reason) => bail!("{reason}"),
            }
        }
        Answer::Wants(protocol) => bail!("the Rex server wants {protocol} again"),
        Answer::Refused(reason) => bail!("{reason}"),
    }
}

/// How the server answered a request to reach a tailnet host.
enum Answer {
    Open(UnixStream),
    /// It speaks another protocol, which it named.
    Wants(String),
    Refused(String),
}

async fn request(relay: &Relay, host: &str, port: u16, protocol: &str) -> Result<Answer> {
    let mut stream = UnixStream::connect(&relay.socket)
        .await
        .with_context(|| format!("no Rex server at {} to reach the tailnet", relay.socket))?;
    let query: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("host", host)
        .append_pair("port", &port.to_string())
        .finish();
    let request = format!(
        "GET /api/tailnet/dial?{query} HTTP/1.1\r\nHost: localhost\r\n\
         Connection: Upgrade\r\nUpgrade: {protocol}\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await?;
    // Read the head a byte at a time, so nothing past it, which is the host's, is taken.
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        anyhow::ensure!(
            head.len() < MAX_HEAD,
            "the Rex server's answer was too long"
        );
        let byte = stream
            .read_u8()
            .await
            .context("the Rex server closed the tailnet connection")?;
        head.push(byte);
    }
    let head = String::from_utf8_lossy(&head);
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    if status == 101 {
        return Ok(Answer::Open(stream));
    }
    // A refusal carries a JSON body with the server's reason.
    let length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0)
        .min(MAX_HEAD);
    let mut body = vec![0; length];
    let _ = stream.read_exact(&mut body).await;
    if let Some(protocol) = wanted(&body) {
        return Ok(Answer::Wants(protocol));
    }
    Ok(Answer::Refused(refusal(status, &body)))
}

/// The protocol a server asks for instead, from its answer: "ask to upgrade to …".
fn wanted(body: &[u8]) -> Option<String> {
    let error = serde_json::from_slice::<Value>(body).ok()?;
    let protocol = error["error"]
        .as_str()?
        .strip_prefix("ask to upgrade to ")?;
    let valid = !protocol.is_empty()
        && protocol
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    valid.then(|| protocol.to_owned())
}

/// The server's reason for refusing a tailnet connection, in words.
fn refusal(status: u16, body: &[u8]) -> String {
    let reason = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| value["error"].as_str().map(str::to_owned));
    match reason {
        Some(reason) => format!("this computer's Rex server couldn't reach it: {reason}"),
        None => format!("this computer's Rex server couldn't reach it (HTTP {status})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tailnet_hosts_are_told_from_others() {
        assert!(on_tailnet("studio.tail1234.ts.net", None));
        assert!(on_tailnet("Studio.Tail1234.TS.net.", None));
        assert!(on_tailnet("100.101.102.103", None));
        assert!(on_tailnet("[fd7a:115c:a1e0::1]", None));
        assert!(on_tailnet(
            "workstation.tailnet.example.com",
            Some("tailnet.example.com")
        ));
        assert!(!on_tailnet("ts.net", None));
        assert!(!on_tailnet("nots.net", None));
        assert!(!on_tailnet("100.128.0.1", None), "outside 100.64.0.0/10");
        assert!(!on_tailnet("192.168.1.5", None));
        assert!(!on_tailnet("example.com", Some("tailnet.example.com")));
    }

    #[test]
    fn the_relay_is_offered_only_with_outbound_on_and_running() {
        let status = |tailscale: Value| json!({ "tailscale": tailscale });
        let on = status(
            json!({"state": "running", "outbound": true, "dns_name": "rex.tail1234.ts.net."}),
        );
        assert_eq!(
            offered("/run/rex.sock", &on),
            Some(Relay {
                socket: "/run/rex.sock".into(),
                suffix: Some("tail1234.ts.net".into()),
            })
        );
        assert_eq!(
            offered("/s", &status(json!({"state": "running"}))),
            None,
            "outbound left out means off"
        );
        assert_eq!(
            offered(
                "/s",
                &status(json!({"state": "needs_login", "outbound": true}))
            ),
            None
        );
        assert_eq!(offered("/s", &json!({})), None, "an older server");
    }

    #[tokio::test]
    async fn after_the_upgrade_the_socket_carries_the_hosts_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("rex.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(stream.read_u8().await.unwrap());
            }
            // The host's first bytes come right behind the head.
            stream
                .write_all(
                    b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: rex.bytes.v1\r\n\r\nhello",
                )
                .await
                .unwrap();
            let mut reply = [0; 4];
            stream.read_exact(&mut reply).await.unwrap();
            (String::from_utf8_lossy(&request).into_owned(), reply)
        });
        let relay = Relay {
            socket: socket.display().to_string(),
            suffix: None,
        };
        let mut stream = dial(&relay, "studio.tail1234.ts.net", 7297).await.unwrap();
        let mut greeting = [0; 5];
        stream.read_exact(&mut greeting).await.unwrap();
        assert_eq!(&greeting, b"hello");
        stream.write_all(b"ping").await.unwrap();
        let (request, reply) = server.await.unwrap();
        assert!(
            request.starts_with(
                "GET /api/tailnet/dial?host=studio.tail1234.ts.net&port=7297 HTTP/1.1\r\n"
            ),
            "{request}"
        );
        assert!(request.contains("Upgrade: rex.bytes.v1\r\n"));
        assert_eq!(&reply, b"ping");
    }

    #[test]
    fn refusals_carry_the_servers_reason() {
        let body = br#"{"error":"studio:443 is not an address of a host in this server's host list; add the host first","code":"refused"}"#;
        assert_eq!(
            refusal(403, body),
            "this computer's Rex server couldn't reach it: studio:443 is not an address of a \
             host in this server's host list; add the host first"
        );
        assert!(refusal(502, b"").contains("HTTP 502"));
        assert_eq!(
            wanted(br#"{"error":"ask to upgrade to rex.tailnet.tcp.v1"}"#).as_deref(),
            Some("rex.tailnet.tcp.v1")
        );
        assert_eq!(wanted(br#"{"error":"ask to upgrade to a\r\nb"}"#), None);
        assert_eq!(wanted(body), None);
    }
}
