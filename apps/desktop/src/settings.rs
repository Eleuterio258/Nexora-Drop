//! Preferências guardadas entre utilizações.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub name: String,
    pub visible: bool,
    pub folder: PathBuf,
}

impl Default for Settings {
    fn default() -> Self {
        let name = ["COMPUTERNAME", "HOSTNAME"]
            .into_iter()
            .find_map(|key| std::env::var(key).ok())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Computador".to_owned());
        let downloads = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(std::env::temp_dir);
        Self {
            name,
            visible: true,
            folder: downloads.join("Nexora Drop"),
        }
    }
}

fn file() -> Option<PathBuf> {
    Some(
        dirs::config_dir()?
            .join("Nexora Drop")
            .join("settings.json"),
    )
}

impl Settings {
    pub fn load() -> Self {
        file()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Devolve false se não for possível guardar; as escolhas valem até fechar a aplicação.
    pub fn save(&self) -> bool {
        let Some(path) = file() else {
            return false;
        };
        let write = || {
            std::fs::create_dir_all(path.parent()?).ok()?;
            std::fs::write(&path, serde_json::to_vec_pretty(self).ok()?).ok()
        };
        write().is_some()
    }
}
