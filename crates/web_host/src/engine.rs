//! Este computador como dispositivo: envia e recebe ficheiros sem precisar de navegador.

use crate::{
    files::{self, Source},
    hub::{Hub, Outbound, PeerInfo, LOCAL_ID},
    Command, Notice, Status, Transfer, View,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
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

pub struct Engine {
    hub: Hub,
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

pub async fn run(
    hub: Hub,
    view: Arc<Mutex<View>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    folder: PathBuf,
    mut inbox: mpsc::UnboundedReceiver<Outbound>,
    mut commands: mpsc::UnboundedReceiver<Command>,
) {
    let (internal, mut events) = mpsc::unbounded_channel();
    let mut engine = Engine {
        hub,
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
                Outbound::Json(value) => engine.on_server(&value),
                // Soltar a autorização só depois de tratar o bloco trava quem envia depressa demais.
                Outbound::Binary(frame, _permit) => engine.on_relay(&frame),
                Outbound::Replaced => {}
            },
            Some(event) = events.recv() => engine.on_internal(event),
            command = commands.recv() => match command {
                Some(command) => engine.on_command(command),
                None => return,
            },
            _ = tick.tick() => engine.on_tick(),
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
            .filter(|(_, l)| l.secure.is_none() && l.started.elapsed() > CONNECT_TIMEOUT)
            .map(|(peer, _)| peer.clone())
            .collect();
        for peer in stuck {
            self.drop_link(&peer, "Não foi possível ligar. Confirme que o Nexora Drop está aberto no outro dispositivo.", true);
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
                self.edit(|view| {
                    view.name = name;
                    view.visible = visible;
                });
            }
            Command::Folder(folder) => {
                self.folder.clone_from(&folder);
                self.edit(|view| view.folder = folder);
            }
        }
    }

    fn peer(&self, id: &str) -> Option<PeerInfo> {
        let view = self.view.lock().unwrap_or_else(|p| p.into_inner());
        view.peers.iter().find(|p| p.id == id).cloned()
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
            Some(link) if link.secure.is_some() => self.offer(key),
            Some(_) => {}
            None => self.start_link(&peer),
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

    fn start_link(&mut self, peer: &str) {
        self.drop_link(peer, LINK_LOST, false);
        let keys = KeyPair::generate();
        let sid = random_hex::<16>();
        let commit = commitment(&keys.public_hex()).expect("a própria chave é válida");
        let link = Link {
            sid: sid.clone(),
            keys,
            secure: None,
            decoder: FrameDecoder::default(),
            words: Vec::new(),
            next_id: 1,
            window: Arc::new(Semaphore::new(WINDOW_BYTES)),
            in_flight: 0,
            started: Instant::now(),
        };
        self.links.insert(peer.to_owned(), link);
        self.signal(peer, json!({ "k": "start", "sid": sid, "commit": commit }));
    }

    fn signal(&self, peer: &str, data: Value) {
        self.hub.signal(LOCAL_ID, peer, data);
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
            .filter(|(_, a)| a.peer == peer && (a.id != 0 || link.secure.is_none()))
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
        if !self.hub.relay_local(peer, &sealed) {
            self.drop_link(peer, LINK_LOST, false);
        }
    }

    fn on_server(&mut self, message: &Value) {
        let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or("");
        match text("t") {
            "peers" => {
                let next: Vec<PeerInfo> = message
                    .get("peers")
                    .and_then(|p| serde_json::from_value(p.clone()).ok())
                    .unwrap_or_default();
                let old = {
                    let view = self.view.lock().unwrap_or_else(|p| p.into_inner());
                    view.peers.clone()
                };
                for peer in old {
                    // Sair ou voltar a ligar-se perde blocos: a ligação acabou.
                    if !next
                        .iter()
                        .any(|p| p.id == peer.id && p.epoch == peer.epoch)
                    {
                        self.drop_link(&peer.id, LINK_LOST, true);
                    }
                }
                self.edit(|view| view.peers = next);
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
                let from = text("from").to_owned();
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
                    let peer = text("peer").to_owned();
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
            let connecting = self.links.get(from).is_some_and(|l| l.secure.is_none());
            if !connecting {
                self.start_link(from);
            }
            return;
        }
        let Some(link) = self.links.get_mut(from).filter(|l| l.sid == text("sid")) else {
            return;
        };
        match text("k") {
            "key" if link.secure.is_none() => {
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
                let mut waiting: Vec<u64> = self
                    .active
                    .iter()
                    .filter(|(_, a)| a.peer == from && a.id == 0)
                    .map(|(key, _)| *key)
                    .collect();
                waiting.sort_unstable();
                for key in waiting {
                    self.offer(key);
                }
            }
            "bye" => self.drop_link(from, LINK_LOST, false),
            _ => {}
        }
    }

    // ---- blocos recebidos ----

    fn on_relay(&mut self, frame: &[u8]) {
        let (id, sealed) = frame.split_at(crate::hub::ID_BYTES);
        let peer = hex::encode(id);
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
