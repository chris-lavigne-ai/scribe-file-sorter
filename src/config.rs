//! What the app remembers between runs, and the move log.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Config {
    #[serde(default)]
    pub last_folder: String,
    /// Folder (lower case path) -> file type -> sub folder name chosen last time.
    #[serde(default)]
    pub rules: HashMap<String, HashMap<String, String>>,
}

/// `%APPDATA%\Scribe File Sorter`
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Scribe File Sorter")
}

fn key(root: &Path) -> String {
    root.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
}

impl Config {
    pub fn load_from(path: &Path) -> Config {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(tmp, path)
    }

    pub fn rule(&self, root: &Path, ext: &str) -> Option<&String> {
        self.rules.get(&key(root)).and_then(|m| m.get(ext))
    }

    pub fn set_rule(&mut self, root: &Path, ext: &str, folder: &str) {
        self.rules.entry(key(root)).or_default().insert(ext.to_string(), folder.to_string());
    }
}

/// Adds lines to `move-log.csv`: when, what, from, to.
pub fn log_moves(log: &Path, action: &str, moves: &[crate::Moved]) {
    if moves.is_empty() {
        return;
    }
    if let Some(d) = log.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let new = !log.exists();
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) else { return };
    if new {
        let _ = writeln!(f, "time,action,from,to");
    }
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let q = |p: &Path| format!("\"{}\"", p.to_string_lossy().replace('"', "\"\""));
    for m in moves {
        let _ = writeln!(f, "{now},{action},{},{}", q(&m.from), q(&m.to));
    }
}
