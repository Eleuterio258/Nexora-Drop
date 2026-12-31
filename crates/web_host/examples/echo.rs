//! Aceita tudo e devolve os mesmos ficheiros. Usado por `apps/web/test/desktop.mjs`.
use std::{
    collections::HashSet,
    env,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use web_host::{Command, Host, Settings, Status};

fn main() -> anyhow::Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    // O número do processo pode repetir-se, e a pasta teria ficheiros de outra vez.
    let started = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let folder = env::temp_dir().join(format!("nexora-echo-{started}"));
    let port = env::var("PORT").ok().and_then(|p| p.parse().ok());
    let settings = Settings {
        name: "Computador Rust".into(),
        visible: true,
        folder: folder.clone(),
        port: port.unwrap_or(web_host::DEFAULT_PORT),
        share_origin: env::var("PUBLIC_URL")
            .ok()
            .map(|url| url.trim_end_matches('/').to_owned()),
    };
    let host = Host::start(runtime.handle(), settings, || {})?;
    println!("porta {}, pasta {}", host.port(), folder.display());
    // Liga a outra app, em vez de esperar que ela se ligue.
    if let Ok(address) = env::var("CONNECT") {
        host.send(Command::Connect(address));
    }
    let mut returned = HashSet::new();
    loop {
        std::thread::sleep(Duration::from_millis(20));
        for t in host.view().transfers.into_iter().filter(|t| !t.sending) {
            match t.status {
                Status::Waiting => host.send(Command::Accept(t.key)),
                Status::Done if returned.insert(t.key) => {
                    // Uma pasta volta como pasta; um ficheiro solto volta sozinho.
                    let mut paths: Vec<PathBuf> = t
                        .saved
                        .iter()
                        .filter_map(|p| p.strip_prefix(&folder).ok()?.components().next())
                        .map(|first| folder.join(first))
                        .collect();
                    paths.dedup();
                    host.send(Command::Send {
                        peer: t.peer.id,
                        paths,
                    });
                }
                _ => {}
            }
        }
    }
}
