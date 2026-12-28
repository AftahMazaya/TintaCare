//! Plain-text copy of the values a change may touch. It is tied to one printer unit, so the values of
//! one printer can not be restored to another. The serial number itself is not stored.
//! The format is the same as in version 1, so older backups stay usable.

use crate::clock;
use crate::control::Values;
use crate::{Done, Fail};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const SIGNATURE: &str = "TintaCare cadangan versi 1";

pub struct Backup {
    pub model: String,
    pub unit_id: String,
    pub values: Values,
}

impl Backup {
    pub fn save(&self, folder: &Path) -> Done<PathBuf> {
        fs::create_dir_all(folder)?;
        let mut text = format!("{SIGNATURE}\r\nModel={}\r\nUnit={}\r\n", self.model, self.unit_id);
        for (address, value) in &self.values {
            text += &format!("0x{address:04X}=0x{value:02X}\r\n");
        }
        let path = folder.join(format!("{}_{}.txt", self.model, clock::now().stamp()));
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        file.write_all(text.as_bytes())?;
        // The backup must be on disk before the first change is sent to the printer.
        file.sync_all()?;
        Ok(path)
    }

    pub fn load(path: &Path) -> Done<Backup> {
        if fs::metadata(path)?.len() > 4096 {
            return invalid();
        }
        parse(&String::from_utf8_lossy(&fs::read(path)?)).map_or_else(invalid, Ok)
    }
}

fn parse(text: &str) -> Option<Backup> {
    let mut lines = text.trim_start_matches('\u{FEFF}').lines();
    if lines.next()?.trim() != SIGNATURE {
        return None;
    }
    let mut backup = Backup { model: String::new(), unit_id: String::new(), values: Values::new() };
    for line in lines.filter(|l| !l.trim().is_empty()) {
        let (key, value) = line.split_once('=')?;
        let (key, value) = (key.trim(), value.trim());
        match key {
            "Model" => backup.model = value.to_string(),
            "Unit" => backup.unit_id = value.to_string(),
            _ => {
                let address = u16::from_str_radix(hex_digits(key)?, 16).ok()?;
                let data = u8::from_str_radix(hex_digits(value)?, 16).ok()?;
                if backup.values.insert(address, data).is_some() {
                    return None;
                }
            }
        }
    }
    (!backup.model.is_empty() && !backup.unit_id.is_empty() && !backup.values.is_empty()).then_some(backup)
}

/// Rust's own parser also takes a plus sign, which does not belong in a backup.
fn hex_digits(text: &str) -> Option<&str> {
    text.strip_prefix("0x").filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn invalid<T>() -> Done<T> {
    Fail::printer("File ini bukan cadangan TintaCare atau isinya rusak.")
}
