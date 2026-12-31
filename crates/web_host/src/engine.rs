//! Este computador como dispositivo: envia e recebe ficheiros sem precisar de navegador.

use crate::{
    files::{self, Source},
    hub::{Hub, Outbound, PeerInfo, LOCAL_ID},
    remote::{self, Found, Received},
    Command, Notice, Status, Transfer, View,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::AsyncReadExt,
    sync::{mpsc, Semaphore},
    task::JoinHandle,
};
use web_protocol::{
    commitment, encode_chunk, encode_control, random_hex, validate_offer, Control, FileMeta, Frame,
    FrameDecoder, KeyPair, Opener, Sealer, CHUNK_BYTES, WINDOW_BYTES,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
const DECISION_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_PENDING_OFFERS: usize = 3;
const NO_ANSWER: &str =
    "Não foi possível ligar. Confirme que o Nexora Drop está aberto no outro dispositivo.";
const MAX_REMOTES: usize = 32;
const LINK_LOST: &str =
    "A ligação caiu. Confirme que os dois dispositivos têm o Nexora Drop aberto e tente de novo.";

/// Avisos das tarefas que lêem e escrevem no disco.
pub enum Internal {
    Chunk { key: u64, data: Vec<u8> },
    FileStart { key: u64, i: usize },
    FileEnd { key: u64, i: usize, hash: String },
    ReadFailed { key: u64, name: String },
    Written { key: u64, n: usize },
    Saved { key: u64, i: usize, path: PathBuf },
    WriteFailed { key: u64, corrupt: bool },
}

struct Link {
    sid: String,
    keys: KeyPair,
    /// Compromisso recebido em `start`; ausente quando é este computador a iniciar.
    peer_commit: Option<String>,
    /// O canal já pode levar dados nos dois sentidos.
    ready: bool,
    secure: Option<(Sealer, Opener)>,
    decoder: FrameDecoder,
    words: Vec<&'static str>,
    next_id: u32,
    window: Arc<Semaphore>,
    in_flight: usize,
    started: Instant,
}

enum Role {
    Send {
        sources: Vec<Source>,
        /// Preenchido depois de o outro lado aceitar.
        reader: Option<JoinHandle<()>>,
        waiting_since: Instant,
    },
    Receive {
        metas: Vec<FileMeta>,
        writer: Option<mpsc::UnboundedSender<files::Work>>,
        unwritten: usize,
    },
}

struct Active {
    peer: String,
    /// Número da transferência na ligação; 0 enquanto espera por ela.
    id: u32,
    role: Role,
    mark: (Instant, u64),
}

/// Ligação ao Nexora Drop de outro computador, onde este entra como dispositivo.
struct Remote {
    out: mpsc::UnboundedSender<Outbound>,
    instance: Option<String>,
    address: SocketAddr,
    /// Pedida pela pessoa: vale a pena dizer-lhe se falhar.
    manual: bool,
    own_id: String,
    peers: Vec<PeerInfo>,
}

pub struct Engine {
    hub: Hub,
    instance: String,
    remotes: HashMap<u64, Remote>,
    next_conn: u64,
    received: mpsc::UnboundedSender<Received>,
    local_peers: Vec<PeerInfo>,
    /// Dispositivos a quem se pediu que iniciassem a ligação.
    knocks: HashMap<String, Instant>,
    view: Arc<Mutex<View>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    folder: PathBuf,
    links: HashMap<String, Link>,
    active: HashMap<u64, Active>,
    /// Origem dos envios terminados sem sucesso, para os poder repetir.
    finished: HashMap<u64, Vec<Source>>,
    next_key: u64,
    internal: mpsc::UnboundedSender<Internal>,
    code_expires: Instant,
}

#[allow(clippy::too_many_arguments)]
pub async fn run(
    hub: Hub,
    instance: String,
    view: Arc<Mutex<View>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    folder: PathBuf,
    mut inbox: mpsc::UnboundedReceiver<Outbound>,
    mut commands: mpsc::UnboundedReceiver<Command>,
    mut found: mpsc::UnboundedReceiver<Found>,
) {
    let (received, mut arrivals) = mpsc::unbounded_channel();
    let (internal, mut events) = mpsc::unbounded_channel();
    let mut engine = Engine {
        hub,
        instance,
        remotes: HashMap::new(),
        next_conn: 1,
        received,
        local_peers: Vec::new(),
        knocks: HashMap::new(),
        view,
        wake,
        folder,
        links: HashMap::new(),
        active: HashMap::new(),
        finished: HashMap::new(),
        next_key: 1,
        internal,
        code_expires: Instant::now(),
    };
    engine.new_code();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            Some(message) = inbox.recv() => match message {
                Outbound::Json(value) => engine.on_server(None, &value),
                // Soltar a autorização só depois de tratar o bloco trava quem envia depressa demais.
                Outbound::Binary(frame, _permit) => engine.on_relay(None, &frame),
                Outbound::Replaced => {}
            },
            Some(event) = events.recv() => engine.on_internal(event),
            Some(found) = found.recv() => engine.on_found(found),
            Some(arrival) = arrivals.recv() => match arrival {
                Received::Json(conn, value) => engine.on_server(Some(conn), &value),
                Received::Binary(conn, frame) => engine.on_relay(Some(conn), &frame),
                Received::Closed(conn) => engine.on_remote_closed(conn),
            },
            command = commands.recv() => match command {
                Some(command) => engine.on_command(command),
                None => return,
            },
            _ = tick.tick() => engine.on_tick(),
        }
    }
}

/// Os dispositivos de outro computador levam o número da ligação antes do identificador.
fn split(peer: &str) -> (Option<u64>, &str) {
    match peer.split_once(':') {
        Some((conn, id)) => (conn.parse().ok(), id),
        None => (None, peer),
    }
}

fn join(conn: Option<u64>, id: &str) -> String {
    conn.map_or_else(|| id.to_owned(), |conn| format!("{conn}:{id}"))
}

/// Um token cujo identificador começa por 0000: assim é quase sempre este computador a iniciar a
/// ligação aos telemóveis, sem a espera pela tentativa de WebRTC deles.
fn low_token() -> String {
    loop {
        let token = random_hex::<32>();
        if Sha256::digest(token.as_bytes())[..2] == [0, 0] {
            return token;
        }
    }
}

impl Engine {
    fn edit(&self, change: impl FnOnce(&mut View)) {
        change(&mut self.view.lock().unwrap_or_else(|p| p.into_inner()));
        (self.wake)();
    }

    fn edit_transfer(&self, key: u64, change: impl FnOnce(&mut Transfer)) {
        self.edit(|view| {
            if let Some(t) = view.transfers.iter_mut().find(|t| t.key == key) {
                change(t);
            }
        });
    }

    fn notify(&self, text: impl Into<String>, error: bool) {
        let notice = Notice {
            text: text.into(),
            error,
            at: Instant::now(),
        };
        self.edit(|view| view.notice = Some(notice));
    }

    fn new_code(&mut self) {
        self.code_expires = Instant::now() + Duration::from_secs(290);
        self.hub.handle(
            LOCAL_ID,
            std::net::Ipv4Addr::LOCALHOST.into(),
            &json!({ "t": "code-create" }),
        );
    }

    fn on_tick(&mut self) {
        if Instant::now() >= self.code_expires {
            self.new_code();
        }
        let stuck: Vec<String> = self
            .links
            .iter()
            .filter(|(_, l)| !l.ready && l.started.elapsed() > CONNECT_TIMEOUT)
            .map(|(peer, _)| peer.clone())
            .collect();
        for peer in stuck {
            self.drop_link(&peer, NO_ANSWER, true);
        }
        let ignored: Vec<String> = self
            .knocks
            .iter()
            .filter(|(_, since)| since.elapsed() > CONNECT_TIMEOUT)
            .map(|(peer, _)| peer.clone())
            .collect();
        for peer in ignored {
            self.knocks.remove(&peer);
            for key in self.waiting_for(&peer) {
                self.end(key, Status::Failed(NO_ANSWER.to_owned()));
            }
        }
        let unanswered: Vec<u64> = self
            .active
            .iter()
            .filter(|(_, a)| {
                a.id != 0
                    && matches!(&a.role, Role::Send { reader: None, waiting_since, .. }
                        if waiting_since.elapsed() > DECISION_TIMEOUT)
            })
            .map(|(key, _)| *key)
            .collect();
        for key in unanswered {
            self.tell_cancel(key, Some("user"));
            self.end(
                key,
                Status::Failed("O outro dispositivo não respondeu.".into()),
            );
        }
    }

    // ---- pedidos da pessoa ----

    fn on_command(&mut self, command: Command) {
        match command {
            Command::Send { peer, paths } => {
                let (sources, skipped) = files::expand(paths);
                if skipped > 0 {
                    self.notify(
                        format!("{skipped} ficheiro(s) não puderam ser lidos."),
                        true,
                    );
                }
                self.send(peer, sources);
            }
            Command::Accept(key) => self.accept(key),
            Command::Reject(key) => {
                if let Some(a) = self.active.get(&key) {
                    let (peer, id) = (a.peer.clone(), a.id);
                    self.control(&peer, &Control::Reject { id });
                }
                self.forget(key);
            }
            Command::Cancel(key) => {
                self.tell_cancel(key, Some("user"));
                self.end(key, Status::Cancelled);
            }
            Command::Retry(key) => self.retry(key),
            Command::Dismiss(key) => self.forget(key),
            Command::Join(code) => self.hub.handle(
                LOCAL_ID,
                std::net::Ipv4Addr::LOCALHOST.into(),
                &json!({ "t": "code-join", "code": code }),
            ),
            Command::Profile { name, visible } => {
                self.hub.update(LOCAL_ID, &name, visible);
                let update = json!({ "t": "update", "name": name, "visible": visible });
                for remote in self.remotes.values() {
                    let _ = remote.out.send(Outbound::Json(update.clone()));
                }
                self.edit(|view| {
                    view.name = name;
                    view.visible = visible;
                });
            }
            Command::Connect(text) => match crate::parse_address(&text) {
                Some(address) => self.dial(address, None, true),
                None => self.notify(
                    "Esse endereço não é válido. Exemplo: 192.168.1.20:8787",
                    true,
                ),
            },
            Command::Folder(folder) => {
                self.folder.clone_from(&folder);
                self.edit(|view| view.folder = folder);
            }
        }
    }

    fn peer(&self, peer: &str) -> Option<PeerInfo> {
        let (conn, id) = split(peer);
        let list = match conn {
            Some(conn) => &self.remotes.get(&conn)?.peers,
            None => &self.local_peers,
        };
        let info = list.iter().find(|p| p.id == id)?.clone();
        Some(PeerInfo {
            id: peer.to_owned(),
            ..info
        })
    }

    // ---- outros computadores ----

    fn on_found(&mut self, found: Found) {
        // Só um dos dois liga, para não haver duas ligações entre o mesmo par.
        let known = self
            .remotes
            .values()
            .any(|r| r.instance.as_deref() == Some(&found.instance) || r.address == found.address);
        if self.instance < found.instance && !known {
            self.dial(found.address, Some(found.instance), false);
        }
    }

    fn dial(&mut self, address: SocketAddr, instance: Option<String>, manual: bool) {
        if self.remotes.len() >= MAX_REMOTES || self.remotes.values().any(|r| r.address == address)
        {
            return;
        }
        let conn = self.next_conn;
        self.next_conn += 1;
        let (out, inbox) = mpsc::unbounded_channel();
        let hello = {
            let view = self.view.lock().unwrap_or_else(|p| p.into_inner());
            json!({
                "token": low_token(),
                "name": view.name,
                "kind": "computer",
                "os": crate::hub::system_name(),
                "visible": view.visible,
                "instance": self.instance,
            })
        };
        let remote = Remote {
            out,
            instance,
            address,
            manual,
            own_id: String::new(),
            peers: Vec::new(),
        };
        self.remotes.insert(conn, remote);
        tokio::spawn(remote::dial(
            conn,
            address,
            hello,
            inbox,
            self.received.clone(),
        ));
    }

    fn on_welcome(&mut self, conn: u64, message: &Value) {
        let text = |key: &str| message.get(key).and_then(Value::as_str);
        let instance = text("instance").map(str::to_owned);
        if instance.as_deref() == Some(&self.instance) {
            self.close_remote(conn);
            return self.notify("Esse é o endereço deste computador.", true);
        }
        let Some(remote) = self.remotes.get_mut(&conn) else {
            return;
        };
        text("id").unwrap_or("").clone_into(&mut remote.own_id);
        remote.instance = instance;
        self.drop_duplicates();
    }

    /// Dois computadores que se ligaram um ao outro ficam só com a ligação pedida pelo de menor número.
    fn drop_duplicates(&mut self) {
        let mut seen: HashSet<&str> = self
            .local_peers
            .iter()
            .filter_map(|p| p.instance.as_deref())
            .filter(|other| self.instance.as_str() > *other)
            .collect();
        let mut remotes: Vec<_> = self.remotes.iter().collect();
        remotes.sort_by_key(|(conn, _)| **conn);
        let extra: Vec<u64> = remotes
            .into_iter()
            .filter(|(_, r)| !r.own_id.is_empty())
            .filter_map(|(conn, r)| Some((*conn, r.instance.as_deref()?)))
            .filter(|(_, instance)| !seen.insert(instance))
            .map(|(conn, _)| conn)
            .collect();
        for conn in extra {
            self.close_remote(conn);
        }
    }

    fn close_remote(&mut self, conn: u64) {
        let peers = self.remotes.get(&conn).map(|r| r.peers.clone());
        for peer in peers.unwrap_or_default() {
            self.drop_link(&join(Some(conn), &peer.id), LINK_LOST, true);
        }
        self.remotes.remove(&conn); // largar `out` fecha a ligação
        self.publish();
    }

    fn on_remote_closed(&mut self, conn: u64) {
        let failed = self
            .remotes
            .get(&conn)
            .is_some_and(|r| r.manual && r.own_id.is_empty());
        if !self.remotes.contains_key(&conn) {
            return;
        }
        self.close_remote(conn);
        if failed {
            self.notify("Não foi possível ligar a esse endereço. Confirme que o outro computador tem o Nexora Drop aberto e a firewall autorizada.", true);
        }
    }

    /// Junta os dispositivos de todas as ligações, cada computador uma só vez.
    fn publish(&self) {
        let local = self.local_peers.iter().map(|p| (None, p));
        let direct = |own: bool| {
            self.remotes.iter().flat_map(move |(conn, remote)| {
                remote
                    .peers
                    .iter()
                    .filter(move |p| (p.id == LOCAL_ID) == own)
                    .map(move |p| (Some(*conn), p))
            })
        };
        let mut seen = HashSet::from([self.instance.clone()]);
        let mut list: Vec<PeerInfo> = local
            .chain(direct(true))
            .chain(direct(false))
            .filter(|(_, p)| p.instance.as_ref().is_none_or(|i| seen.insert(i.clone())))
            .map(|(conn, p)| PeerInfo {
                id: join(conn, &p.id),
                ..p.clone()
            })
            .collect();
        list.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        self.edit(|view| view.peers = list);
    }

    fn waiting_for(&self, peer: &str) -> Vec<u64> {
        let mut keys: Vec<u64> = self
            .active
            .iter()
            .filter(|(_, a)| a.peer == peer && a.id == 0)
            .map(|(key, _)| *key)
            .collect();
        keys.sort_unstable();
        keys
    }

    fn add(&mut self, transfer: Transfer, active: Active) {
        self.active.insert(transfer.key, active);
        self.edit(|view| view.transfers.insert(0, transfer));
    }

    fn send(&mut self, peer: String, sources: Vec<Source>) {
        let Some(info) = self.peer(&peer) else {
            return self.notify("Esse dispositivo já não está disponível.", true);
        };
        if sources.is_empty() {
            return;
        }
        if sources.len() > web_protocol::MAX_FILES {
            return self.notify(
                format!(
                    "Envie no máximo {} ficheiros de cada vez.",
                    web_protocol::MAX_FILES
                ),
                true,
            );
        }
        let key = self.next_key;
        self.next_key += 1;
        let transfer = Transfer::new(key, info, true, sources.iter().map(|s| s.meta.clone()));
        let active = Active {
            peer: peer.clone(),
            id: 0,
            role: Role::Send {
                sources,
                reader: None,
                waiting_since: Instant::now(),
            },
            mark: (Instant::now(), 0),
        };
        self.add(transfer, active);
        match self.links.get(&peer) {
            Some(link) if link.ready => self.offer(key),
            Some(_) => {}
            None => self.connect(&peer),
        }
    }

    /// Volta a enviar só os ficheiros que o outro lado ainda não guardou.
    fn retry(&mut self, key: u64) {
        let peer = {
            let view = self.view.lock().unwrap_or_else(|p| p.into_inner());
            view.transfers
                .iter()
                .find(|t| t.key == key)
                .map(|t| t.peer.id.clone())
        };
        let (Some(peer), Some(sources)) = (peer, self.finished.get(&key).cloned()) else {
            return;
        };
        if self.peer(&peer).is_none() {
            return self.notify(
                "Esse dispositivo já não está disponível. Volte a ligá-lo.",
                true,
            );
        }
        self.forget(key);
        self.send(peer, sources);
    }

    fn offer(&mut self, key: u64) {
        let Some(active) = self.active.get_mut(&key) else {
            return;
        };
        let Some(link) = self.links.get_mut(&active.peer) else {
            return;
        };
        let Role::Send {
            sources,
            waiting_since,
            ..
        } = &mut active.role
        else {
            return;
        };
        active.id = link.next_id;
        link.next_id += 1;
        *waiting_since = Instant::now();
        let words = link.words.clone();
        let offer = Control::Offer {
            id: active.id,
            files: sources.iter().map(|s| s.meta.clone()).collect(),
        };
        let peer = active.peer.clone();
        self.edit_transfer(key, |t| {
            t.status = Status::Waiting;
            t.words = words;
        });
        self.control(&peer, &offer);
    }

    fn accept(&mut self, key: u64) {
        let Some(active) = self.active.get_mut(&key) else {
            return;
        };
        let Role::Receive { metas, writer, .. } = &mut active.role else {
            return;
        };
        if writer.is_some() {
            return;
        }
        let (work, inbox) = mpsc::unbounded_channel();
        *writer = Some(work);
        active.mark = (Instant::now(), 0);
        tokio::spawn(files::write_all(
            key,
            self.folder.clone(),
            metas.clone(),
            inbox,
            self.internal.clone(),
        ));
        let (peer, id) = (active.peer.clone(), active.id);
        self.edit_transfer(key, |t| t.status = Status::Active);
        self.control(&peer, &Control::Accept { id });
    }

    fn tell_cancel(&mut self, key: u64, reason: Option<&str>) {
        let Some(active) = self.active.get(&key) else {
            return;
        };
        if active.id == 0 {
            return;
        }
        let by = match active.role {
            Role::Send { .. } => "sender",
            Role::Receive { .. } => "receiver",
        };
        let message = Control::Cancel {
            id: active.id,
            by: by.into(),
            reason: reason.map(Into::into),
        };
        let peer = active.peer.clone();
        self.control(&peer, &message);
    }

    /// Termina uma transferência. Largar `writer` faz a tarefa apagar o ficheiro incompleto.
    fn end(&mut self, key: u64, status: Status) {
        let Some(active) = self.active.remove(&key) else {
            return;
        };
        if let Role::Send {
            sources, reader, ..
        } = active.role
        {
            if let Some(task) = reader {
                task.abort();
            }
            if status != Status::Done {
                let view = self.view.lock().unwrap_or_else(|p| p.into_inner());
                let done = view
                    .transfers
                    .iter()
                    .find(|t| t.key == key)
                    .map(|t| &t.done);
                let left = sources
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| !done.is_some_and(|d| d[*i]))
                    .map(|(_, source)| source)
                    .collect();
                self.finished.insert(key, left);
            }
        }
        self.edit_transfer(key, |t| t.status = status);
    }

    fn forget(&mut self, key: u64) {
        if let Some(Active {
            role: Role::Send {
                reader: Some(task), ..
            },
            ..
        }) = self.active.remove(&key)
        {
            task.abort();
        }
        self.finished.remove(&key);
        self.edit(|view| view.transfers.retain(|t| t.key != key));
    }

    // ---- ligações ----

    fn initiates(&self, peer: &str) -> bool {
        let (conn, id) = split(peer);
        let own = conn.map_or(LOCAL_ID, |conn| {
            self.remotes.get(&conn).map_or("", |r| r.own_id.as_str())
        });
        own < id
    }

    fn connect(&mut self, peer: &str) {
        if self.initiates(peer) {
            self.start_link(peer);
        } else if !self.knocks.contains_key(peer) {
            self.knocks.insert(peer.to_owned(), Instant::now());
            self.signal(peer, json!({ "k": "knock" }));
        }
    }

    fn insert_link(&mut self, peer: &str, sid: String, peer_commit: Option<String>) -> String {
        self.drop_link(peer, LINK_LOST, false);
        self.knocks.remove(peer);
        let keys = KeyPair::generate();
        let public = keys.public_hex();
        let link = Link {
            sid,
            keys,
            peer_commit,
            ready: false,
            secure: None,
            decoder: FrameDecoder::default(),
            words: Vec::new(),
            next_id: 1,
            window: Arc::new(Semaphore::new(WINDOW_BYTES)),
            in_flight: 0,
            started: Instant::now(),
        };
        self.links.insert(peer.to_owned(), link);
        public
    }

    fn start_link(&mut self, peer: &str) {
        let sid = random_hex::<16>();
        let public = self.insert_link(peer, sid.clone(), None);
        let commit = commitment(&public).expect("a própria chave é válida");
        self.signal(peer, json!({ "k": "start", "sid": sid, "commit": commit }));
    }

    fn signal(&self, peer: &str, data: Value) {
        match split(peer) {
            (None, id) => self.hub.signal(LOCAL_ID, id, data),
            (Some(conn), id) => {
                if let Some(remote) = self.remotes.get(&conn) {
                    let message = json!({ "t": "signal", "to": id, "data": data });
                    let _ = remote.out.send(Outbound::Json(message));
                }
            }
        }
    }

    fn relay(&self, peer: &str, sealed: &[u8]) -> bool {
        match split(peer) {
            (None, id) => self.hub.relay_local(id, sealed),
            (Some(conn), id) => {
                let (Some(remote), Ok(mut frame)) = (self.remotes.get(&conn), hex::decode(id))
                else {
                    return false;
                };
                frame.extend_from_slice(sealed);
                remote.out.send(Outbound::Binary(frame, None)).is_ok()
            }
        }
    }

    fn on_ready(&mut self, peer: &str) {
        if let Some(link) = self.links.get_mut(peer) {
            link.ready = true;
        }
        for key in self.waiting_for(peer) {
            self.offer(key);
        }
    }

    fn drop_link(&mut self, peer: &str, reason: &str, tell: bool) {
        let Some(link) = self.links.remove(peer) else {
            return;
        };
        if tell {
            self.signal(peer, json!({ "k": "bye", "sid": link.sid }));
        }
        let affected: Vec<(u64, bool)> = self
            .active
            .iter()
            .filter(|(_, a)| a.peer == peer && (a.id != 0 || !link.ready))
            .map(|(key, a)| {
                let unanswered = matches!(&a.role, Role::Receive { writer: None, .. });
                (*key, unanswered)
            })
            .collect();
        for (key, unanswered) in affected {
            if unanswered {
                self.forget(key); // um pedido nunca aceite não deixa rasto
            } else {
                self.end(key, Status::Failed(reason.to_owned()));
            }
        }
    }

    fn control(&mut self, peer: &str, message: &Control) {
        for frame in encode_control(message) {
            self.transmit(peer, &frame);
        }
    }

    fn transmit(&mut self, peer: &str, plain: &[u8]) {
        let Some((sealer, _)) = self.links.get_mut(peer).and_then(|l| l.secure.as_mut()) else {
            return;
        };
        let sealed = sealer.seal(plain);
        if !self.relay(peer, &sealed) {
            self.drop_link(peer, LINK_LOST, false);
        }
    }

    fn on_server(&mut self, conn: Option<u64>, message: &Value) {
        let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or("");
        match text("t") {
            "welcome" => {
                if let Some(conn) = conn {
                    self.on_welcome(conn, message);
                }
            }
            "peers" => {
                let next: Vec<PeerInfo> = message
                    .get("peers")
                    .and_then(|p| serde_json::from_value(p.clone()).ok())
                    .unwrap_or_default();
                let list = match conn {
                    Some(conn) => match self.remotes.get_mut(&conn) {
                        Some(remote) => &mut remote.peers,
                        None => return,
                    },
                    None => &mut self.local_peers,
                };
                let old = std::mem::replace(list, next.clone());
                for peer in old {
                    // Sair ou voltar a ligar-se perde blocos: a ligação acabou.
                    if !next
                        .iter()
                        .any(|p| p.id == peer.id && p.epoch == peer.epoch)
                    {
                        self.drop_link(&join(conn, &peer.id), LINK_LOST, true);
                    }
                }
                self.drop_duplicates();
                self.publish();
            }
            "code" => {
                let code = text("code").to_owned();
                self.edit(|view| view.code = code);
            }
            "paired" => {
                let name = message.pointer("/peer/name").and_then(Value::as_str);
                self.notify(
                    format!("Ligado a {}", name.unwrap_or("outro dispositivo")),
                    false,
                );
                self.new_code();
            }
            "signal" => {
                let from = join(conn, text("from"));
                self.on_signal(&from, message.get("data").unwrap_or(&Value::Null));
            }
            "error" => match text("error") {
                "code-invalid" => self.notify(
                    "Esse código não existe ou já expirou. Peça um novo no outro dispositivo.",
                    true,
                ),
                "code-own" => self.notify(
                    "Esse é o código deste computador. Escreva-o no outro dispositivo.",
                    true,
                ),
                "rate-limited" => self.notify(
                    "Demasiadas tentativas. Espere um minuto e tente de novo.",
                    true,
                ),
                "peer-unavailable" => {
                    let peer = join(conn, text("peer"));
                    self.drop_link(&peer, LINK_LOST, false);
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn on_signal(&mut self, from: &str, data: &Value) {
        let text = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or("");
        if text("k") == "knock" {
            let connecting = self.links.get(from).is_some_and(|l| !l.ready);
            if !connecting && self.initiates(from) {
                self.start_link(from);
            }
            return;
        }
        if text("k") == "start" {
            let sid = text("sid");
            let valid = sid.len() == 32 && sid.bytes().all(|b| b.is_ascii_hexdigit());
            if valid && !self.initiates(from) && self.peer(from).is_some() {
                let commit = Some(text("commit").to_owned());
                let public = self.insert_link(from, sid.to_owned(), commit);
                self.signal(from, json!({ "k": "key", "sid": sid, "pub": public }));
            }
            return;
        }
        let Some(link) = self.links.get_mut(from).filter(|l| l.sid == text("sid")) else {
            return;
        };
        match text("k") {
            "key" if link.secure.is_none() && link.peer_commit.is_none() => {
                let Ok(keys) = link.keys.agree(text("pub"), true, &link.sid) else {
                    return self.drop_link(from, LINK_LOST, true);
                };
                link.secure = Some((Sealer::new(&keys.send), Opener::new(&keys.receive)));
                link.words = keys.words;
                let reveal =
                    json!({ "k": "reveal", "sid": link.sid, "pub": link.keys.public_hex() });
                // Este computador é o próprio servidor: passar por ele já é o caminho mais curto.
                let relay = json!({ "k": "relay", "sid": link.sid });
                self.signal(from, reveal);
                self.signal(from, relay);
                self.on_ready(from);
            }
            "reveal" if link.secure.is_none() && link.peer_commit.is_some() => {
                let genuine = commitment(text("pub")).ok() == link.peer_commit;
                match link.keys.agree(text("pub"), false, &link.sid) {
                    Ok(keys) if genuine => {
                        link.secure = Some((Sealer::new(&keys.send), Opener::new(&keys.receive)));
                        link.words = keys.words;
                    }
                    _ => self.drop_link(from, LINK_LOST, true),
                }
            }
            "relay" if link.secure.is_some() && !link.ready => self.on_ready(from),
            "bye" => self.drop_link(from, LINK_LOST, false),
            _ => {}
        }
    }

    // ---- blocos recebidos ----

    fn on_relay(&mut self, conn: Option<u64>, frame: &[u8]) {
        if frame.len() <= crate::hub::ID_BYTES {
            return;
        }
        let (id, sealed) = frame.split_at(crate::hub::ID_BYTES);
        let peer = join(conn, &hex::encode(id));
        let Some(link) = self.links.get_mut(&peer) else {
            return;
        };
        let Some((_, opener)) = link.secure.as_mut() else {
            return;
        };
        let decoded = opener
            .open(sealed)
            .and_then(|plain| link.decoder.push(plain));
        match decoded {
            Ok(Frame::Control(message)) => self.on_control(&peer, message),
            Ok(Frame::Chunk { id, data }) => self.on_chunk(&peer, id, data),
            Ok(Frame::Nothing) => {}
            Err(_) => self.drop_link(&peer, LINK_LOST, true),
        }
    }

    fn find(&self, peer: &str, id: u32, sending: bool) -> Option<u64> {
        self.active
            .iter()
            .find(|(_, a)| {
                a.peer == peer && a.id == id && matches!(a.role, Role::Send { .. }) == sending
            })
            .map(|(key, _)| *key)
    }

    fn on_chunk(&mut self, peer: &str, id: u32, data: Vec<u8>) {
        let n = data.len();
        if let Some(key) = self.find(peer, id, false) {
            if let Some(Active {
                role:
                    Role::Receive {
                        writer: Some(writer),
                        unwritten,
                        ..
                    },
                ..
            }) = self.active.get_mut(&key)
            {
                *unwritten += n;
                if *unwritten > 2 * WINDOW_BYTES {
                    return self.drop_link(
                        peer,
                        "O outro dispositivo não respeitou o protocolo.",
                        true,
                    );
                }
                let _ = writer.send(files::Work::Chunk(data));
                return;
            }
        }
        // Bloco ainda a caminho de uma transferência cancelada: confirmar liberta a janela do outro lado.
        self.control(peer, &Control::Ack { id, n });
    }

    fn work(&mut self, peer: &str, id: u32, work: files::Work) {
        if let Some(Active {
            role:
                Role::Receive {
                    writer: Some(writer),
                    ..
                },
            ..
        }) = self
            .find(peer, id, false)
            .and_then(|key| self.active.get(&key))
        {
            let _ = writer.send(work);
        }
    }

    fn on_control(&mut self, peer: &str, message: Control) {
        match message {
            Control::Offer { id, files } => self.on_offer(peer, id, files),
            Control::Accept { id } => {
                if let Some(key) = self.find(peer, id, true) {
                    self.start_reading(key);
                }
            }
            Control::Reject { id } => {
                if let Some(key) = self.find(peer, id, true) {
                    self.end(key, Status::Rejected);
                }
            }
            Control::File { id, i } => self.work(peer, id, files::Work::Begin(i)),
            Control::FileEnd { id, i, hash } => self.work(peer, id, files::Work::End(i, hash)),
            Control::Ack { id, n } => {
                if let Some(link) = self.links.get_mut(peer) {
                    let n = n.min(link.in_flight);
                    link.in_flight -= n;
                    link.window.add_permits(n);
                }
                if let Some(key) = self.find(peer, id, true) {
                    self.progress(key, n as u64);
                }
            }
            Control::Saved { id, i } => {
                let Some(key) = self.find(peer, id, true) else {
                    return;
                };
                let mut all = false;
                self.edit_transfer(key, |t| {
                    if let Some(done) = t.done.get_mut(i) {
                        *done = true;
                    }
                    all = t.done.iter().all(|d| *d);
                });
                if all {
                    self.end(key, Status::Done);
                }
            }
            Control::Cancel { id, by, reason } => {
                self.on_cancel(peer, id, by == "sender", reason.as_deref());
            }
        }
    }

    fn on_cancel(&mut self, peer: &str, id: u32, by_sender: bool, reason: Option<&str>) {
        let Some(key) = self.find(peer, id, !by_sender) else {
            return;
        };
        let unanswered = matches!(
            self.active.get(&key),
            Some(Active {
                role: Role::Receive { writer: None, .. },
                ..
            })
        );
        if unanswered {
            self.forget(key);
            return self.notify("O outro dispositivo cancelou o envio.", false);
        }
        let failed = |text: &str| Status::Failed(text.to_owned());
        let status = match reason {
            Some("read") => failed("Um ficheiro deixou de estar disponível no outro dispositivo."),
            Some("write") => failed(
                "O outro dispositivo não conseguiu guardar os ficheiros. Pode não ter espaço.",
            ),
            Some("corrupt") => failed("Um ficheiro chegou alterado e foi descartado."),
            _ => Status::Cancelled,
        };
        self.end(key, status);
    }

    fn on_offer(&mut self, peer: &str, id: u32, files: Vec<FileMeta>) {
        let pending = self
            .active
            .values()
            .filter(|a| a.peer == peer && matches!(a.role, Role::Receive { writer: None, .. }))
            .count();
        let known = self.find(peer, id, false).is_some();
        let (Some(metas), Some(info)) = (validate_offer(files), self.peer(peer)) else {
            return self.control(peer, &Control::Reject { id });
        };
        if known || pending >= MAX_PENDING_OFFERS {
            return self.control(peer, &Control::Reject { id });
        }
        let key = self.next_key;
        self.next_key += 1;
        let mut transfer = Transfer::new(key, info, false, metas.iter().cloned());
        transfer.status = Status::Waiting;
        transfer.words = self
            .links
            .get(peer)
            .map(|l| l.words.clone())
            .unwrap_or_default();
        let active = Active {
            peer: peer.to_owned(),
            id,
            role: Role::Receive {
                metas,
                writer: None,
                unwritten: 0,
            },
            mark: (Instant::now(), 0),
        };
        self.add(transfer, active);
    }

    // ---- disco ----

    fn start_reading(&mut self, key: u64) {
        let Some(active) = self.active.get_mut(&key) else {
            return;
        };
        let Some(link) = self.links.get(&active.peer) else {
            return;
        };
        let Role::Send {
            sources, reader, ..
        } = &mut active.role
        else {
            return;
        };
        if reader.is_some() {
            return;
        }
        active.mark = (Instant::now(), 0);
        *reader = Some(tokio::spawn(read_all(
            key,
            sources.clone(),
            link.window.clone(),
            self.internal.clone(),
        )));
        self.edit_transfer(key, |t| t.status = Status::Active);
    }

    fn on_internal(&mut self, event: Internal) {
        let (Internal::Chunk { key, .. }
        | Internal::FileStart { key, .. }
        | Internal::FileEnd { key, .. }
        | Internal::ReadFailed { key, .. }
        | Internal::Written { key, .. }
        | Internal::Saved { key, .. }
        | Internal::WriteFailed { key, .. }) = &event;
        let key = *key;
        let Some(active) = self.active.get_mut(&key) else {
            return;
        };
        let (peer, id) = (active.peer.clone(), active.id);
        match event {
            Internal::Chunk { data, .. } => {
                if let Some(link) = self.links.get_mut(&peer) {
                    link.in_flight += data.len();
                }
                self.transmit(&peer, &encode_chunk(id, &data));
            }
            Internal::FileStart { i, .. } => self.control(&peer, &Control::File { id, i }),
            Internal::FileEnd { i, hash, .. } => {
                self.control(&peer, &Control::FileEnd { id, i, hash });
            }
            Internal::ReadFailed { name, .. } => {
                self.tell_cancel(key, Some("read"));
                let text = format!("Não foi possível ler \"{name}\". Foi movido ou alterado?");
                self.end(key, Status::Failed(text));
            }
            Internal::Written { n, .. } => {
                if let Role::Receive { unwritten, .. } = &mut active.role {
                    *unwritten = unwritten.saturating_sub(n);
                }
                self.control(&peer, &Control::Ack { id, n });
                self.progress(key, n as u64);
            }
            Internal::Saved { i, path, .. } => {
                self.control(&peer, &Control::Saved { id, i });
                let mut all = false;
                self.edit_transfer(key, |t| {
                    t.done[i] = true;
                    t.saved.push(path);
                    all = t.done.iter().all(|d| *d);
                });
                if all {
                    self.end(key, Status::Done);
                }
            }
            Internal::WriteFailed { corrupt, .. } => {
                self.tell_cancel(key, Some(if corrupt { "corrupt" } else { "write" }));
                let text = if corrupt {
                    "Um ficheiro chegou alterado e foi descartado."
                } else {
                    "Não foi possível guardar. Confirme a pasta e o espaço livre."
                };
                self.end(key, Status::Failed(text.into()));
            }
        }
    }

    fn progress(&mut self, key: u64, n: u64) {
        let Some(active) = self.active.get_mut(&key) else {
            return;
        };
        let mark = &mut active.mark;
        let mut speed = None;
        let mut view = self.view.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(t) = view.transfers.iter_mut().find(|t| t.key == key) {
            t.bytes = (t.bytes + n).min(t.total);
            let elapsed = mark.0.elapsed().as_secs_f64();
            if elapsed >= 0.5 {
                let rate = (t.bytes - mark.1) as f64 / elapsed;
                speed = Some(if t.speed == 0.0 {
                    rate
                } else {
                    t.speed * 0.6 + rate * 0.4
                });
                *mark = (Instant::now(), t.bytes);
            }
            if let Some(speed) = speed {
                t.speed = speed;
            }
        }
        drop(view);
        (self.wake)();
    }
}

/// Lê os ficheiros ao ritmo a que o outro lado os confirma.
async fn read_all(
    key: u64,
    sources: Vec<Source>,
    window: Arc<Semaphore>,
    events: mpsc::UnboundedSender<Internal>,
) {
    for (i, source) in sources.into_iter().enumerate() {
        let _ = events.send(Internal::FileStart { key, i });
        match read_one(key, &source, &window, &events).await {
            Some(hash) => {
                let _ = events.send(Internal::FileEnd { key, i, hash });
            }
            None => {
                let name = source.meta.path.rsplit('/').next().unwrap_or("").to_owned();
                let _ = events.send(Internal::ReadFailed { key, name });
                return;
            }
        }
    }
}

async fn read_one(
    key: u64,
    source: &Source,
    window: &Arc<Semaphore>,
    events: &mpsc::UnboundedSender<Internal>,
) -> Option<String> {
    let mut file = tokio::fs::File::open(&source.file).await.ok()?;
    let mut hasher = blake3::Hasher::new();
    let mut left = source.meta.size;
    while left > 0 {
        let want = CHUNK_BYTES.min(usize::try_from(left).unwrap_or(CHUNK_BYTES));
        let mut data = vec![0; want];
        file.read_exact(&mut data).await.ok()?;
        hasher.update(&data);
        left -= want as u64;
        window
            .acquire_many(u32::try_from(want).ok()?)
            .await
            .ok()?
            .forget(); // devolvido quando chegar a confirmação
        events.send(Internal::Chunk { key, data }).ok()?;
    }
    // Se cresceu entretanto, já não é o ficheiro que foi oferecido.
    if file.read(&mut [0; 1]).await.ok()? != 0 {
        return None;
    }
    Some(hasher.finalize().to_hex().to_string())
}
