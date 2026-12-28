use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Small notes kept on this computer only, one "name=value" per line.
/// Losing one must never stop the work, so file problems are ignored here.
pub struct Settings {
    path: PathBuf,
    values: BTreeMap<String, String>,
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        let small = fs::metadata(path).is_ok_and(|m| m.len() <= 65536);
        let text = if small { fs::read_to_string(path).unwrap_or_default() } else { String::new() };
        let values = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter(|(name, _)| !name.is_empty())
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        Settings { path: path.to_path_buf(), values }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    pub fn set(&mut self, name: &str, value: &str) {
        debug_assert!(!name.contains(['=', '\r', '\n']) && !value.contains(['\r', '\n']));
        self.values.insert(name.to_string(), value.to_string());
        let text: String = self.values.iter().map(|(n, v)| format!("{n}={v}\r\n")).collect();
        if let Some(folder) = self.path.parent() {
            let _ = fs::create_dir_all(folder);
        }
        let _ = fs::write(&self.path, text);
    }
}
