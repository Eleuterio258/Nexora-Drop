//! `web_vectors.json` foi gerado pelo código TypeScript de `apps/web`.
use serde_json::Value;
use web_protocol::*;

fn vectors() -> Value {
    serde_json::from_str(include_str!(
        "../../../apps/flutter_app/test/data/web_vectors.json"
    ))
    .unwrap()
}

fn text<'a>(v: &'a Value, path: &str) -> &'a str {
    v.pointer(path).and_then(Value::as_str).unwrap()
}

fn key_pair(v: &Value, who: &str) -> KeyPair {
    let secret = hex::decode(text(v, &format!("/{who}/secret"))).unwrap();
    KeyPair::from_secret(secret.try_into().unwrap())
}

#[test]
fn keys_words_and_sealed_frames_match_the_web_application() {
    let v = vectors();
    let (a, b) = (key_pair(&v, "a"), key_pair(&v, "b"));
    let sid = text(&v, "/sid");
    assert_eq!(a.public_hex(), text(&v, "/a/pub"));
    assert_eq!(commitment(&a.public_hex()).unwrap(), text(&v, "/commit"));
    let ka = a.agree(&b.public_hex(), true, sid).unwrap();
    let kb = b.agree(&a.public_hex(), false, sid).unwrap();
    assert_eq!(hex::encode(ka.send), text(&v, "/send"));
    assert_eq!(hex::encode(ka.receive), text(&v, "/receive"));
    assert_eq!(serde_json::to_value(&ka.words).unwrap(), v["words"]);
    assert_eq!(ka.words, kb.words);

    let data: Vec<u8> = (0..100_u32).map(|i| (i % 251) as u8).collect();
    let mut sealer = Sealer::new(&ka.send);
    let accept = sealer.seal(&encode_control(&Control::Accept { id: 1 })[0]);
    let chunk = sealer.seal(&encode_chunk(7, &data));
    assert_eq!(hex::encode(&accept), text(&v, "/sealed/0"));
    assert_eq!(hex::encode(&chunk), text(&v, "/sealed/1"));

    let mut opener = Opener::new(&kb.receive);
    let mut decoder = FrameDecoder::default();
    assert_eq!(
        decoder.push(opener.open(&accept).unwrap()).unwrap(),
        Frame::Control(Control::Accept { id: 1 })
    );
    assert_eq!(
        decoder.push(opener.open(&chunk).unwrap()).unwrap(),
        Frame::Chunk { id: 7, data }
    );
    assert!(opener.open(&chunk).is_err(), "bloco repetido");
    let mut changed = accept;
    changed[0] ^= 1;
    assert!(Opener::new(&kb.receive).open(&changed).is_err());
}

#[test]
fn rejects_weak_public_keys() {
    let keys = KeyPair::generate();
    assert!(keys.agree(&"00".repeat(32), true, "00").is_err());
    assert!(keys.agree("abcd", true, "00").is_err());
}

#[test]
fn file_names_match_the_web_application() {
    let v = vectors();
    for (from, to) in v["paths"].as_object().unwrap() {
        assert_eq!(safe_path(from), to.as_str().unwrap(), "{from}");
    }
    for pair in v["numbered"].as_array().unwrap() {
        assert_eq!(
            numbered(pair[0].as_str().unwrap(), 2),
            pair[1].as_str().unwrap()
        );
    }
    assert_eq!(safe_path("factura\u{202e}fdp.exe"), "factura_fdp.exe");
}

#[test]
fn large_offers_are_split_and_joined() {
    let files: Vec<FileMeta> = (0..4000)
        .map(|i| FileMeta {
            path: format!("pasta/ção {i}.txt"),
            size: i,
            kind: "text/plain".into(),
        })
        .collect();
    let offer = Control::Offer { id: 1, files };
    let frames = encode_control(&offer);
    assert!(frames.len() > 1 && frames.iter().all(|f| f.len() < 65_000));
    let mut decoder = FrameDecoder::default();
    let last = frames.into_iter().map(|f| decoder.push(f).unwrap()).last();
    assert_eq!(last, Some(Frame::Control(offer)));
}

#[test]
fn validates_offers() {
    let file = |path: &str, size| FileMeta {
        path: path.into(),
        size,
        kind: String::new(),
    };
    assert!(validate_offer(vec![]).is_none());
    assert!(validate_offer(vec![file("a", u64::MAX)]).is_none());
    let names: Vec<_> = validate_offer(vec![file("a.txt", 1), file("A.txt", 2)])
        .unwrap()
        .into_iter()
        .map(|f| f.path)
        .collect();
    assert_eq!(names, ["a.txt", "A (2).txt"]);
}
