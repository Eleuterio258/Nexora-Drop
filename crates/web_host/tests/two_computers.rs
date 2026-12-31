//! Dois computadores com o executável aberto, sem navegador nem servidor à parte.
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tokio::runtime::Runtime;
use web_host::{Command, Host, Settings, Status, View};

fn start(runtime: &Runtime, name: &str, root: &Path, port: u16) -> Host {
    let settings = Settings {
        name: name.to_owned(),
        visible: true,
        folder: root.join(name),
        port,
        share_origin: None,
    };
    Host::start(runtime.handle(), settings, || {}).unwrap()
}

fn until<T>(what: &str, host: &Host, check: impl Fn(&View) -> Option<T>) -> T {
    let limit = Instant::now() + Duration::from_secs(30);
    loop {
        let view = host.view();
        if let Some(value) = check(&view) {
            return value;
        }
        assert!(Instant::now() < limit, "{what}: {view:#?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn exchange(from: &Host, to: &Host, file: &Path) -> PathBuf {
    let peer = until("não vê o outro", from, |v| v.peers.first().cloned());
    from.send(Command::Send {
        peer: peer.id,
        paths: vec![file.to_owned()],
    });
    let waiting = |v: &View, sending: bool| {
        let mut list = v.transfers.iter();
        list.find(|t| t.sending == sending && t.status == Status::Waiting)
            .cloned()
    };
    let request = until("o pedido não chegou", to, |v| waiting(v, false));
    let sent = until("o envio não começou", from, |v| waiting(v, true));
    assert_eq!(sent.words, request.words);
    to.send(Command::Accept(request.key));
    let finished = |v: &View, key: u64| {
        let t = v.transfers.iter().find(|t| t.key == key)?;
        (!t.status.is_running()).then(|| t.clone())
    };
    let received = until("a recepção não terminou", to, |v| {
        finished(v, request.key)
    });
    assert_eq!(received.status, Status::Done);
    let sent = until("o envio não terminou", from, |v| finished(v, sent.key));
    assert_eq!(sent.status, Status::Done);
    received.saved[0].clone()
}

#[test]
fn two_computers_exchange_files_in_both_directions() {
    let runtime = Runtime::new().unwrap();
    let root = std::env::temp_dir().join(format!("nexora-dois-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let a = start(&runtime, "Escritório", &root, 28787);
    let b = start(&runtime, "Sala", &root, 28797);
    // Os dois ao mesmo tempo: tem de sobrar uma só ligação.
    a.send(Command::Connect(format!("127.0.0.1:{}", b.port())));
    b.send(Command::Connect(format!("http://127.0.0.1:{}/", a.port())));
    std::thread::sleep(Duration::from_millis(1500));
    let names = |host: &Host| {
        let view = host.view();
        view.peers.into_iter().map(|p| p.name).collect::<Vec<_>>()
    };
    assert_eq!(names(&a), ["Sala"]);
    assert_eq!(names(&b), ["Escritório"]);

    let file = root.join("vídeo.bin");
    let data: Vec<u8> = (0..30_000_000_u32).map(|i| (i * 7 % 253) as u8).collect();
    fs::write(&file, &data).unwrap();
    for (from, to) in [(&a, &b), (&b, &a), (&a, &b)] {
        let saved = exchange(from, to, &file);
        assert!(fs::read(saved).unwrap() == data);
    }

    b.send(Command::Profile {
        name: "Sala".into(),
        visible: false,
    });
    until("B continua visível", &a, |v| {
        v.peers.is_empty().then_some(())
    });
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn reports_wrong_addresses() {
    let runtime = Runtime::new().unwrap();
    let host = start(&runtime, "Um", &std::env::temp_dir(), 28807);
    let port = host.port();
    for (address, expected) in [
        ("8.8.8.8:80".to_owned(), "não é válido"),
        (format!("127.0.0.1:{port}"), "deste computador"),
        ("127.0.0.1:1".to_owned(), "Não foi possível ligar"),
    ] {
        host.send(Command::Connect(address));
        until(expected, &host, |v| {
            let notice = v.notice.as_ref()?;
            notice.text.contains(expected).then_some(())
        });
    }
}
