//! Encontro entre dispositivos: o mesmo protocolo de `server/signaling/src/hub.ts`, só para a rede local.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, OwnedSemaphorePermit, Semaphore};

pub const ID_BYTES: usize = 16;
/// Identificador deste computador. Sendo o menor possível, é sempre ele a iniciar as ligações.
pub const LOCAL_ID: &str = "00000000000000000000000000000000";

const RECONNECT_GRACE: Duration = Duration::from_secs(5);
const CODE_TTL: Duration = Duration::from_secs(300);
const JOIN_ATTEMPTS_PER_MINUTE: u32 = 10;
const MAX_DEVICES: usize = 200;
const MAX_PAIRS: usize = 50;
/// Dados reencaminhados à espera de sair para um dispositivo, em KiB.
const RELAY_BUFFER_KIB: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub os: String,
    pub epoch: u64,
    /// Identifica um executável, para o mesmo PC não aparecer duas vezes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
}

pub enum Outbound {
    Json(Value),
    /// O segundo campo liberta espaço no destino quando o bloco acaba de ser enviado.
    Binary(Vec<u8>, #[allow(dead_code)] Option<OwnedSemaphorePermit>),
    /// O identificador foi assumido por outra ligação.
    Replaced,
}

type Sender = mpsc::UnboundedSender<Outbound>;

struct Device {
    info: PeerInfo,
    visible: bool,
    out: Option<Sender>,
    room: Arc<Semaphore>,
    last_peers: Vec<PeerInfo>,
}

#[derive(Default)]
struct State {
    devices: HashMap<String, Device>,
    pairs: HashMap<String, Vec<String>>,
    codes: HashMap<String, (String, Instant)>,
    attempts: HashMap<IpAddr, (u32, Instant)>,
    epoch: u64,
}

#[derive(Clone)]
pub struct Hub {
    /// Endereço que os outros dispositivos conseguem abrir.
    share_origin: Option<String>,
    instance: String,
    state: Arc<Mutex<State>>,
}

#[derive(Deserialize)]
pub struct Hello {
    token: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    os: String,
    #[serde(default)]
    visible: bool,
    #[serde(default)]
    instance: Option<String>,
}

/// Uma ligação aberta: `epoch` distingue-a de outra posterior do mesmo dispositivo.
pub struct Session {
    pub id: String,
    pub epoch: u64,
}

pub fn clean_text(value: &str, max: usize) -> String {
    let visible: String = value.chars().filter(|c| !c.is_control()).collect();
    visible.trim().chars().take(max).collect()
}

pub fn system_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "Mac",
        _ => "Linux",
    }
}

fn random_code() -> String {
    loop {
        let mut bytes = [0; 4];
        getrandom::fill(&mut bytes).expect("o sistema não forneceu números aleatórios");
        let n = u32::from_le_bytes(bytes);
        // Sem isto, os códigos mais baixos sairiam ligeiramente mais vezes.
        if n < u32::MAX - u32::MAX % 1_000_000 {
            return format!("{:06}", n % 1_000_000);
        }
    }
}

impl State {
    fn can_reach(&self, a: &str, b: &str) -> bool {
        let paired = |x: &str, y: &str| {
            self.pairs
                .get(x)
                .is_some_and(|list| list.iter().any(|id| id == y))
        };
        match (self.devices.get(a), self.devices.get(b)) {
            (Some(da), Some(db)) if a != b => {
                (da.visible && db.visible) || (paired(a, b) && paired(b, a))
            }
            _ => false,
        }
    }

    fn send(&self, id: &str, message: Value) {
        if let Some(out) = self.devices.get(id).and_then(|d| d.out.as_ref()) {
            let _ = out.send(Outbound::Json(message));
        }
    }

    fn error(&self, id: &str, error: &str, peer: Option<&str>) {
        self.send(id, json!({ "t": "error", "error": error, "peer": peer }));
    }

    /// Envia a lista de dispositivos a quem a tenha desactualizada.
    fn publish(&mut self) {
        let ids: Vec<String> = self.devices.keys().cloned().collect();
        for id in &ids {
            let mut peers: Vec<PeerInfo> = ids
                .iter()
                .filter(|other| self.can_reach(id, other))
                .map(|other| self.devices[other].info.clone())
                .collect();
            peers.sort_by_key(|p| p.epoch);
            let device = self.devices.get_mut(id).expect("existe");
            if device.last_peers == peers {
                continue;
            }
            device.last_peers.clone_from(&peers);
            self.send(id, json!({ "t": "peers", "peers": peers }));
        }
    }

    fn pair(&mut self, a: &str, b: &str) {
        let list = self.pairs.entry(a.to_owned()).or_default();
        list.retain(|id| id != b);
        list.push(b.to_owned());
        if list.len() > MAX_PAIRS {
            list.remove(0);
        }
    }

    fn create_code(&mut self, id: &str) {
        self.codes.retain(|_, (owner, _)| owner != id);
        let code = loop {
            let code = random_code();
            if !self.codes.contains_key(&code) {
                break code;
            }
        };
        self.codes
            .insert(code.clone(), (id.to_owned(), Instant::now() + CODE_TTL));
        self.send(
            id,
            json!({ "t": "code", "code": code, "ttlMs": CODE_TTL.as_millis() as u64 }),
        );
    }

    fn join_code(&mut self, id: &str, ip: IpAddr, code: &str) {
        let now = Instant::now();
        self.attempts.retain(|_, (_, reset)| *reset > now);
        self.codes.retain(|_, (_, expires)| *expires > now);
        let attempts = self
            .attempts
            .entry(ip)
            .or_insert((0, now + Duration::from_secs(60)));
        if attempts.0 >= JOIN_ATTEMPTS_PER_MINUTE {
            return self.error(id, "rate-limited", None);
        }
        let owner = self.codes.get(code).map(|(owner, _)| owner.clone());
        let Some(owner) = owner.filter(|o| self.devices.get(o).is_some_and(|d| d.out.is_some()))
        else {
            attempts.0 += 1; // só as tentativas falhadas contam
            return self.error(id, "code-invalid", None);
        };
        if owner == id {
            return self.error(id, "code-own", None);
        }
        self.codes.remove(code); // cada código serve uma única vez
        self.pair(id, &owner);
        self.pair(&owner, id);
        for (to, other) in [(id, owner.as_str()), (owner.as_str(), id)] {
            self.send(
                to,
                json!({ "t": "paired", "peer": self.devices[other].info }),
            );
        }
        self.publish();
    }
}

impl Hub {
    pub fn new(share_origin: Option<String>, instance: String) -> Self {
        Self {
            instance,
            share_origin,
            state: Arc::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn register(
        &self,
        id: String,
        mut info: PeerInfo,
        visible: bool,
        out: Sender,
    ) -> Option<Session> {
        let mut state = self.lock();
        if state.devices.len() >= MAX_DEVICES && !state.devices.contains_key(&id) {
            return None;
        }
        state.epoch += 1;
        let epoch = state.epoch;
        info.epoch = epoch;
        if let Some(old) = state.devices.remove(&id) {
            old.room.close();
            if let Some(old_out) = old.out {
                let _ = old_out.send(Outbound::Replaced);
            }
        }
        let _ = out.send(Outbound::Json(json!({
            "t": "welcome",
            "id": id,
            "iceServers": [],
            // Aqui o "servidor" é um computador da mesma rede: não há tráfego de Internet a limitar.
            "relayMaxBytes": 1_u64 << 50,
            "shareOrigin": self.share_origin,
            "instance": self.instance,
        })));
        let _ = out.send(Outbound::Json(json!({ "t": "peers", "peers": [] })));
        state.devices.insert(
            id.clone(),
            Device {
                info,
                visible,
                out: Some(out),
                room: Arc::new(Semaphore::new(RELAY_BUFFER_KIB)),
                last_peers: Vec::new(),
            },
        );
        state.publish();
        Some(Session { id, epoch })
    }

    pub fn connect(&self, hello: &Hello, out: Sender) -> Option<Session> {
        if hello.token.len() != 64 || !hello.token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        // O identificador público deriva do token, por isso ninguém pode assumir o de outro.
        let id = hex::encode(&Sha256::digest(hello.token.as_bytes())[..ID_BYTES]);
        let name = clean_text(&hello.name, 40);
        let info = PeerInfo {
            id: id.clone(),
            name: if name.is_empty() {
                "Dispositivo".to_owned()
            } else {
                name
            },
            kind: match hello.kind.as_str() {
                "phone" | "tablet" => hello.kind.clone(),
                _ => "computer".to_owned(),
            },
            os: clean_text(&hello.os, 24),
            epoch: 0,
            instance: hello
                .instance
                .clone()
                .filter(|i| i.len() == 32 && i.bytes().all(|b| b.is_ascii_hexdigit())),
        };
        self.register(id, info, hello.visible, out)
    }

    pub fn connect_local(&self, name: &str, visible: bool, out: Sender) {
        let info = PeerInfo {
            id: LOCAL_ID.to_owned(),
            name: name.to_owned(),
            kind: "computer".to_owned(),
            os: system_name().to_owned(),
            epoch: 0,
            instance: Some(self.instance.clone()),
        };
        self.register(LOCAL_ID.to_owned(), info, visible, out);
    }

    /// Mensagens que qualquer dispositivo pode enviar depois de se apresentar.
    pub fn handle(&self, id: &str, ip: IpAddr, message: &Value) {
        let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or("");
        match text("t") {
            "update" => {
                let visible = message
                    .get("visible")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                self.update(id, text("name"), visible);
            }
            "code-create" => self.lock().create_code(id),
            "code-join" => self.lock().join_code(id, ip, text("code")),
            "signal" => self.signal(
                id,
                text("to"),
                message.get("data").cloned().unwrap_or_default(),
            ),
            _ => {}
        }
    }

    pub fn update(&self, id: &str, name: &str, visible: bool) {
        let mut state = self.lock();
        let name = clean_text(name, 40);
        if let Some(device) = state.devices.get_mut(id) {
            if !name.is_empty() {
                device.info.name = name;
            }
            device.visible = visible;
        }
        state.publish();
    }

    pub fn signal(&self, from: &str, to: &str, data: Value) {
        let state = self.lock();
        if state.can_reach(from, to) {
            state.send(to, json!({ "t": "signal", "from": from, "data": data }));
        } else {
            let peer: String = to.chars().take(32).collect();
            state.error(from, "peer-unavailable", Some(&peer));
        }
    }

    fn route(&self, from: &str, to: &str) -> Option<(Sender, Arc<Semaphore>)> {
        let state = self.lock();
        if !state.can_reach(from, to) {
            return None;
        }
        let device = state.devices.get(to)?;
        Some((device.out.clone()?, device.room.clone()))
    }

    /// Reencaminha um bloco cifrado de ponta a ponta, esperando se o destino estiver lento.
    pub async fn relay(&self, from: &str, mut frame: Vec<u8>) {
        if frame.len() <= ID_BYTES {
            return;
        }
        let to = hex::encode(&frame[..ID_BYTES]);
        let Some((out, room)) = self.route(from, &to) else {
            return;
        };
        hex::decode_to_slice(from, &mut frame[..ID_BYTES]).expect("identificador válido");
        let kib = u32::try_from(frame.len() / 1024 + 1).unwrap_or(u32::MAX);
        if let Ok(permit) = room.acquire_many_owned(kib).await {
            let _ = out.send(Outbound::Binary(frame, Some(permit)));
        }
    }

    /// Envio a partir deste computador, já limitado pela janela do protocolo.
    pub fn relay_local(&self, to: &str, sealed: &[u8]) -> bool {
        let Some((out, _)) = self.route(LOCAL_ID, to) else {
            return false;
        };
        let mut frame = Vec::with_capacity(ID_BYTES + sealed.len());
        frame.extend_from_slice(&[0; ID_BYTES]);
        frame.extend_from_slice(sealed);
        out.send(Outbound::Binary(frame, None)).is_ok()
    }

    /// Marca a saída. O dispositivo só desaparece se não voltar em poucos segundos: ao abrir o
    /// selector de ficheiros, os telemóveis cortam a ligação por instantes.
    pub async fn disconnect(&self, session: Session) {
        let grace = {
            let mut state = self.lock();
            match state.devices.get_mut(&session.id) {
                Some(device) if device.info.epoch == session.epoch => {
                    device.out = None;
                    device.room.close();
                    // As aplicações não têm esse problema: se saíram, saíram.
                    device.info.instance.is_none()
                }
                _ => return,
            }
        };
        if grace {
            tokio::time::sleep(RECONNECT_GRACE).await;
        }
        let mut state = self.lock();
        if state
            .devices
            .get(&session.id)
            .is_some_and(|d| d.info.epoch == session.epoch)
        {
            state.devices.remove(&session.id);
            state.codes.retain(|_, (owner, _)| *owner != session.id);
            state.publish();
        }
    }
}
