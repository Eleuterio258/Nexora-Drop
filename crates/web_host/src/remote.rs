//! Outros computadores com o Nexora Drop: descoberta na rede e ligação ao servidor de cada um.

use crate::hub::Outbound;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket as StdUdpSocket},
    time::Duration,
};
use tokio::{net::UdpSocket, sync::mpsc, time::timeout};
use tokio_tungstenite::tungstenite::Message;

const DISCOVERY_PORT: u16 = 48787;
const ANNOUNCE_EVERY: Duration = Duration::from_secs(3);
const DIAL_TIMEOUT: Duration = Duration::from_secs(8);
/// O servidor envia um ping a cada 20 segundos.
const SILENCE_LIMIT: Duration = Duration::from_secs(50);

#[derive(Serialize, Deserialize)]
struct Beacon {
    app: String,
    instance: String,
    port: u16,
}

pub struct Found {
    pub instance: String,
    pub address: SocketAddr,
}

pub enum Received {
    Json(u64, Value),
    Binary(u64, Vec<u8>),
    Closed(u64),
}

fn socket(bind: SocketAddrV4) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.set_broadcast(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddr::V4(bind).into())?;
    UdpSocket::from_std(StdUdpSocket::from(socket))
}

/// Anuncia este computador e avisa dos que forem aparecendo. Só revela um número aleatório e a porta.
pub async fn discover(instance: String, port: u16, found: mpsc::UnboundedSender<Found>) {
    let beacon = Beacon {
        app: "nexora-drop".to_owned(),
        instance: instance.clone(),
        port,
    };
    let message = serde_json::to_vec(&beacon).expect("serializável");
    let Ok(listener) = socket(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT)) else {
        return; // sem descoberta, continua a ser possível escrever o endereço do outro
    };
    let everyone = SocketAddr::from((Ipv4Addr::BROADCAST, DISCOVERY_PORT));
    let mut tick = tokio::time::interval(ANNOUNCE_EVERY);
    let mut buffer = [0; 512];
    loop {
        tokio::select! {
            _ = tick.tick() => {
                // Sair pelo endereço da rede evita que o Windows escolha uma placa virtual.
                let from = crate::lan_address().unwrap_or(Ipv4Addr::UNSPECIFIED);
                if let Ok(sender) = socket(SocketAddrV4::new(from, 0)) {
                    let _ = sender.send_to(&message, everyone).await;
                    // Há redes que só deixam passar o anúncio dirigido à própria rede.
                    let [a, b, c, _] = from.octets();
                    let subnet = SocketAddr::from(([a, b, c, 255], DISCOVERY_PORT));
                    let _ = sender.send_to(&message, subnet).await;
                }
            }
            received = listener.recv_from(&mut buffer) => {
                // No Windows, um erro aqui diz respeito a um envio anterior e não ao socket.
                let Ok((n, from)) = received else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                let Ok(other) = serde_json::from_slice::<Beacon>(&buffer[..n]) else {
                    continue;
                };
                let valid = other.app == "nexora-drop"
                    && other.instance.len() == 32
                    && other.instance != instance
                    && crate::server::is_local(from.ip());
                if valid {
                    let address = SocketAddr::new(from.ip(), other.port);
                    if found.send(Found { instance: other.instance, address }).is_err() {
                        return;
                    }
                }
            }
        }
    }
}

/// Entra no servidor de outro computador como um dispositivo e mantém a ligação aberta.
pub async fn dial(
    conn: u64,
    address: SocketAddr,
    hello: Value,
    mut out: mpsc::UnboundedReceiver<Outbound>,
    events: mpsc::UnboundedSender<Received>,
) {
    let _ = exchange(conn, address, hello, &mut out, &events).await;
    let _ = events.send(Received::Closed(conn));
}

async fn exchange(
    conn: u64,
    address: SocketAddr,
    hello: Value,
    out: &mut mpsc::UnboundedReceiver<Outbound>,
    events: &mpsc::UnboundedSender<Received>,
) -> Option<()> {
    let url = format!("ws://{address}/ws");
    let connecting = tokio_tungstenite::connect_async(url);
    let (socket, _) = timeout(DIAL_TIMEOUT, connecting).await.ok()?.ok()?;
    let (mut sink, mut stream) = socket.split();
    sink.send(Message::text(hello.to_string())).await.ok()?;
    let writer = async move {
        while let Some(message) = out.recv().await {
            let message = match message {
                Outbound::Json(value) => Message::text(value.to_string()),
                Outbound::Binary(data, _) => Message::binary(data),
                Outbound::Replaced => break,
            };
            if sink.send(message).await.is_err() {
                return;
            }
        }
        let _ = sink.close().await;
    };
    let reader = async {
        while let Ok(Some(Ok(message))) = timeout(SILENCE_LIMIT, stream.next()).await {
            let event = match message {
                Message::Text(text) => match serde_json::from_str(&text) {
                    Ok(value) => Received::Json(conn, value),
                    Err(_) => return,
                },
                Message::Binary(data) => Received::Binary(conn, data.into()),
                Message::Close(_) => return,
                _ => continue,
            };
            if events.send(event).is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = writer => {}
        () = reader => {}
    }
    Some(())
}
