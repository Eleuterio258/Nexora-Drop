//! HTTP e WebSocket para os outros dispositivos da rede.

use crate::hub::{Hello, Hub, Outbound};
use axum::{
    body::Body,
    extract::{
        ws::{close_code, CloseFrame, Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, State,
    },
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use futures_util::{stream::SplitSink, SinkExt, StreamExt};
use serde_json::Value;
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::mpsc,
    time::{timeout, Instant},
};

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

const MAX_MESSAGE: usize = 128 * 1024;
const MAX_JSON: usize = 64 * 1024;
const PING_EVERY: Duration = Duration::from_secs(20);
const SILENCE_LIMIT: Duration = Duration::from_secs(50);
const CLOSE_REPLACED: u16 = 4001;

const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
    style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; connect-src 'self' ws: wss:; \
    media-src 'self' blob:; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub fn has_page() -> bool {
    !ASSETS.is_empty()
}

pub async fn serve(listener: TcpListener, hub: Hub) -> std::io::Result<()> {
    let app = Router::new()
        .route("/ws", get(upgrade))
        .fallback(page)
        .with_state(hub)
        .into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app).await
}

/// Só a rede local: este servidor não foi feito para estar exposto na Internet.
pub fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let shared = v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]);
            v4.is_private() || v4.is_loopback() || v4.is_link_local() || shared
        }
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

/// Exigir um IP impede que um site da Internet aponte o seu próprio domínio para esta máquina.
fn valid_host(headers: &HeaderMap) -> Option<&str> {
    let host = headers.get(header::HOST)?.to_str().ok()?;
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    (name == "localhost" || name.parse::<IpAddr>().is_ok()).then_some(host)
}

async fn page(
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    if !is_local(from.ip()) || valid_host(&headers).is_none() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !has_page() {
        let text = "Este executável foi compilado sem a página web. Use a app móvel, ou compile de novo depois de `npm run build`.";
        return (StatusCode::NOT_FOUND, text).into_response();
    }
    let name = match uri.path().trim_start_matches('/') {
        "" => "index.html",
        "healthz" => return "ok".into_response(),
        name => name,
    };
    let Some((_, bytes)) = ASSETS.iter().find(|(path, _)| *path == name) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let kind = match name.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "webmanifest" => "application/manifest+json",
        _ => "application/octet-stream",
    };
    let cache = if name.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, cache),
            (header::CONTENT_SECURITY_POLICY, CSP),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        Body::from(*bytes),
    )
        .into_response()
}

async fn upgrade(
    State(hub): State<Hub>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let origin = headers.get(header::ORIGIN).and_then(|o| o.to_str().ok());
    let allowed = is_local(from.ip())
        && valid_host(&headers).is_some_and(|host| {
            // A app móvel não envia Origin; uma página só pode ser a que este servidor serviu.
            origin.is_none_or(|o| o.strip_prefix("http://") == Some(host))
        });
    if !allowed {
        return StatusCode::FORBIDDEN.into_response();
    }
    ws.max_message_size(MAX_MESSAGE)
        .on_upgrade(move |socket| connection(socket, hub, from.ip()))
}

async fn connection(socket: WebSocket, hub: Hub, ip: IpAddr) {
    let (mut sink, mut stream) = socket.split();
    let hello = match timeout(Duration::from_secs(10), stream.next()).await {
        Ok(Some(Ok(Message::Text(text)))) if text.len() <= MAX_JSON => {
            serde_json::from_str::<Hello>(&text).ok()
        }
        _ => None,
    };
    let (out, inbox) = mpsc::unbounded_channel();
    let Some(session) = hello.and_then(|hello| hub.connect(&hello, out)) else {
        let _ = sink.close().await;
        return;
    };
    let mut writer = tokio::spawn(write(sink, inbox));

    let mut heard = Instant::now();
    let mut tokens = 250.0_f64;
    let mut refilled = Instant::now();
    loop {
        let message = tokio::select! {
            _ = &mut writer => break,
            next = timeout(PING_EVERY, stream.next()) => match next {
                Ok(Some(Ok(message))) => message,
                Ok(_) => break,
                Err(_) if heard.elapsed() > SILENCE_LIMIT => break,
                Err(_) => continue,
            },
        };
        heard = Instant::now();
        match message {
            Message::Binary(data) => hub.relay(&session.id, data.into()).await,
            Message::Text(text) => {
                tokens = (tokens + refilled.elapsed().as_secs_f64() * 50.0).min(250.0) - 1.0;
                refilled = Instant::now();
                let parsed = serde_json::from_str::<Value>(&text);
                match parsed {
                    Ok(value) if text.len() <= MAX_JSON && tokens > 0.0 => {
                        hub.handle(&session.id, ip, &value);
                    }
                    _ => break,
                }
            }
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => {}
        }
    }
    writer.abort();
    hub.disconnect(session).await;
}

async fn write(
    mut sink: SplitSink<WebSocket, Message>,
    mut inbox: mpsc::UnboundedReceiver<Outbound>,
) {
    let mut ping = tokio::time::interval(PING_EVERY);
    loop {
        let message = tokio::select! {
            next = inbox.recv() => match next {
                Some(Outbound::Json(value)) => Message::Text(value.to_string().into()),
                Some(Outbound::Binary(data, permit)) => {
                    let sent = sink.send(Message::Binary(data.into())).await;
                    drop(permit);
                    if sent.is_err() {
                        return;
                    }
                    continue;
                }
                Some(Outbound::Replaced) => {
                    let frame = CloseFrame { code: CLOSE_REPLACED, reason: "substituída".into() };
                    let _ = sink.send(Message::Close(Some(frame))).await;
                    return;
                }
                None => {
                    let frame = CloseFrame { code: close_code::AWAY, reason: "".into() };
                    let _ = sink.send(Message::Close(Some(frame))).await;
                    return;
                }
            },
            _ = ping.tick() => Message::Ping(Vec::new().into()),
        };
        if sink.send(message).await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_local_addresses_and_ip_hosts() {
        for ip in ["192.168.1.4", "10.0.0.1", "127.0.0.1", "172.16.3.4"] {
            assert!(is_local(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "41.94.0.1", "2001:db8::1"] {
            assert!(!is_local(ip.parse().unwrap()), "{ip}");
        }
        let host = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::HOST, value.parse().unwrap());
            valid_host(&headers).is_some()
        };
        assert!(host("192.168.1.4:8787") && host("localhost:8787") && host("127.0.0.1"));
        assert!(!host("site-malicioso.example:8787"));
    }
}
