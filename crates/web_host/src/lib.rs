//! Serve a página web na rede local e faz deste computador mais um dispositivo, com o mesmo
//! protocolo da versão web e da app móvel. Não depende de nenhuma interface gráfica.

mod engine;
mod files;
mod hub;
mod remote;
mod server;

pub use hub::PeerInfo;
pub use server::has_page;

use anyhow::Context;
use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio::{net::TcpListener, runtime::Handle, sync::mpsc};
use web_protocol::FileMeta;

pub const DEFAULT_PORT: u16 = 8787;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Waiting,
    Active,
    Done,
    Rejected,
    Cancelled,
    Failed(String),
}

impl Status {
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Connecting | Self::Waiting | Self::Active)
    }
}

#[derive(Debug, Clone)]
pub struct Transfer {
    pub key: u64,
    pub peer: PeerInfo,
    pub sending: bool,
    pub files: Vec<FileMeta>,
    pub done: Vec<bool>,
    pub saved: Vec<PathBuf>,
    pub total: u64,
    pub bytes: u64,
    /// Bytes por segundo.
    pub speed: f64,
    pub status: Status,
    /// Têm de ser iguais nos dois ecrãs.
    pub words: Vec<&'static str>,
}

impl Transfer {
    fn new(key: u64, peer: PeerInfo, sending: bool, files: impl Iterator<Item = FileMeta>) -> Self {
        let files: Vec<FileMeta> = files.collect();
        Self {
            key,
            peer,
            sending,
            done: vec![false; files.len()],
            saved: Vec::new(),
            total: files.iter().map(|f| f.size).sum(),
            files,
            bytes: 0,
            speed: 0.0,
            status: Status::Connecting,
            words: Vec::new(),
        }
    }

    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            1.0
        } else {
            (self.bytes as f64 / self.total as f64) as f32
        }
    }
}

#[derive(Debug, Clone)]
pub struct Notice {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

/// O que a interface mostra.
#[derive(Debug, Clone, Default)]
pub struct View {
    pub name: String,
    pub visible: bool,
    pub folder: PathBuf,
    pub code: String,
    pub peers: Vec<PeerInfo>,
    /// A mais recente primeiro.
    pub transfers: Vec<Transfer>,
    pub notice: Option<Notice>,
}

#[derive(Debug)]
pub enum Command {
    Send {
        peer: String,
        paths: Vec<PathBuf>,
    },
    Accept(u64),
    Reject(u64),
    Cancel(u64),
    Retry(u64),
    Dismiss(u64),
    Join(String),
    /// Liga ao Nexora Drop de outro computador, pelo endereço que ele mostra.
    Connect(String),
    Profile {
        name: String,
        visible: bool,
    },
    Folder(PathBuf),
}

pub struct Settings {
    pub name: String,
    pub visible: bool,
    pub folder: PathBuf,
    /// Primeira porta a tentar; se estiver ocupada, usa uma das seguintes.
    pub port: u16,
    /// Substitui o endereço detectado, para o QR Code da página aberta neste computador.
    pub share_origin: Option<String>,
}

pub struct Host {
    view: Arc<Mutex<View>>,
    commands: mpsc::UnboundedSender<Command>,
    port: u16,
}

/// Endereço IPv4 da interface que o sistema usa para sair. Não envia nada.
pub fn lan_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// "192.168.1.20", "192.168.1.20:8787" ou "http://192.168.1.20:8787/". Só a rede local.
fn parse_address(text: &str) -> Option<SocketAddr> {
    let text = text.trim();
    let text = text.strip_prefix("http://").unwrap_or(text);
    let text = text.split(['/', '#']).next()?;
    let address = text
        .parse()
        .or_else(|_| text.parse().map(|ip| SocketAddr::new(ip, DEFAULT_PORT)))
        .ok()?;
    server::is_local(address.ip()).then_some(address)
}

async fn bind(first: u16) -> anyhow::Result<TcpListener> {
    let last = first.saturating_add(9);
    for port in first..=last {
        if let Ok(listener) = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port))).await {
            return Ok(listener);
        }
    }
    anyhow::bail!("as portas {first} a {last} estão ocupadas")
}

impl Host {
    /// `wake` é chamada sempre que a vista muda.
    pub fn start(
        runtime: &Handle,
        settings: Settings,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> anyhow::Result<Self> {
        let _guard = runtime.enter();
        let listener = runtime
            .block_on(bind(settings.port))
            .context("Não foi possível abrir o servidor local")?;
        let port = listener.local_addr()?.port();
        let share_origin = settings
            .share_origin
            .or_else(|| lan_address().map(|ip| format!("http://{ip}:{port}")));
        let instance = web_protocol::random_hex::<16>();
        let hub = hub::Hub::new(share_origin, instance.clone());
        let view = Arc::new(Mutex::new(View {
            name: settings.name.clone(),
            visible: settings.visible,
            folder: settings.folder.clone(),
            ..View::default()
        }));
        let (out, inbox) = mpsc::unbounded_channel();
        let (commands, received) = mpsc::unbounded_channel();
        hub.connect_local(&settings.name, settings.visible, out);
        runtime.spawn(server::serve(listener, hub.clone()));
        let (finder, found) = mpsc::unbounded_channel();
        runtime.spawn(remote::discover(instance.clone(), port, finder));
        runtime.spawn(engine::run(
            hub,
            instance,
            view.clone(),
            Arc::new(wake),
            settings.folder,
            inbox,
            received,
            found,
        ));
        Ok(Self {
            view,
            commands,
            port,
        })
    }

    pub fn view(&self) -> View {
        self.view.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}
