use crate::FileMeta;
use std::collections::HashSet;

pub const MAX_FILES: usize = 5000;
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// Caracteres invisíveis (categoria Unicode Cf), que podem disfarçar a extensão de um ficheiro.
fn is_format(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}' | '\u{890}'..='\u{891}'
        | '\u{8e2}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
        | '\u{110bd}' | '\u{110cd}' | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}' | '\u{e0001}' | '\u{e0020}'..='\u{e007f}')
}

fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || ((stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit())
}

fn clean_part(part: &str) -> String {
    let replaced: String = part
        .chars()
        .map(|c| {
            if c.is_control() || is_format(c) || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced
        .trim_start()
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    let mut units = 0;
    let short: String = trimmed
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 180
        })
        .collect();
    if is_reserved(&short) {
        format!("_{short}")
    } else {
        short
    }
}

/// Os nomes vêm do outro dispositivo: nunca podem sair da pasta nem ser inválidos no Windows.
pub fn safe_path(path: &str) -> String {
    let parts: Vec<String> = path
        .split(['/', '\\'])
        .map(clean_part)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        return "ficheiro".to_owned();
    }
    parts[parts.len().saturating_sub(32)..].join("/")
}

/// "foto.jpg" → "foto (2).jpg" quando o nome já existe.
pub fn numbered(path: &str, n: usize) -> String {
    let name_start = path.rfind('/').map_or(0, |i| i + 1);
    match path.rfind('.') {
        Some(dot) if dot > name_start => format!("{} ({n}){}", &path[..dot], &path[dot..]),
        _ => format!("{path} ({n})"),
    }
}

/// Limpa os nomes e recusa ofertas impossíveis.
pub fn validate_offer(files: Vec<FileMeta>) -> Option<Vec<FileMeta>> {
    if files.is_empty() || files.len() > MAX_FILES {
        return None;
    }
    let mut used = HashSet::new();
    let mut total = 0_u64;
    files
        .into_iter()
        .map(|file| {
            total = total.checked_add(file.size)?;
            if total > MAX_SAFE_INTEGER || file.path.len() > 8192 {
                return None;
            }
            let base = safe_path(&file.path);
            let mut path = base.clone();
            let mut n = 2;
            while !used.insert(path.to_lowercase()) {
                path = numbered(&base, n);
                n += 1;
            }
            Some(FileMeta { path, ..file })
        })
        .collect()
}
