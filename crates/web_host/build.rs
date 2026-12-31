//! Inclui no executável a página já compilada (`npm run build`), se existir.
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn collect(root: &Path, dir: &Path, out: &mut String) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .expect("pasta legível")
        .map(|entry| entry.expect("entrada legível").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect(root, &path, out);
        } else {
            let name = path
                .strip_prefix(root)
                .expect("dentro da raiz")
                .to_string_lossy()
                .replace('\\', "/");
            out.push_str(&format!("    ({name:?}, include_bytes!({path:?})),\n"));
        }
    }
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("definido pelo Cargo"));
    let dist = manifest.join("../../apps/web/dist");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", dist.display());
    let mut files = String::new();
    if dist.join("index.html").is_file() {
        let dist = dist.canonicalize().expect("caminho válido");
        collect(&dist, &dist, &mut files);
    } else {
        println!("cargo:warning=apps/web/dist não existe: corra `npm ci && npm run build` antes de compilar, para os telemóveis poderem abrir a página");
    }
    let out = PathBuf::from(env::var("OUT_DIR").expect("definido pelo Cargo")).join("assets.rs");
    fs::write(
        out,
        format!("pub static ASSETS: &[(&str, &[u8])] = &[\n{files}];\n"),
    )
    .expect("pasta de saída gravável");
}
