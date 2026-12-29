//! Reads and writes the settings of one connected printer.

use crate::cleaning::CleaningLevel;
use crate::d4::D4Link;
use crate::profile::{Profile, WasteCounter, SERIAL_ADDRESS, SERIAL_LENGTH};
use crate::{BytePort, Done, Fail};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub type Values = BTreeMap<u16, u8>;

#[derive(Default, Clone, Debug)]
pub struct Status {
    pub state: Option<u8>,
    pub error: Option<u8>,
    /// Sheets printed so far. A real L3250 adds one for every nozzle check.
    pub total_pages: Option<u32>,
    pub inks: Vec<Ink>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ink {
    pub color: u8,
    /// What the printer estimates from its own use, in percent. A real L3250 does not track its tanks and
    /// sends 0x69 for every color, so anything above 100 counts as not known.
    pub level: Option<u8>,
}

impl Ink {
    pub fn name(&self) -> String {
        match self.color {
            0 => "Hitam".into(),
            1 => "Cyan".into(),
            2 => "Magenta".into(),
            3 => "Kuning".into(),
            other => format!("Warna {other}"),
        }
    }
}

impl Status {
    pub fn is_ready(&self) -> bool {
        self.state == Some(4) && self.error.is_none()
    }

    pub fn is_busy(&self) -> bool {
        self.error.is_none() && matches!(self.state, Some(1 | 2 | 3 | 7))
    }

    pub fn describe(&self) -> String {
        match (self.error, self.state) {
            (Some(0x04), _) => "Kertas macet",
            (Some(0x05), _) => "Tinta habis",
            (Some(0x06), _) => "Kertas habis",
            (Some(0x10), _) => "Bantalan tinta penuh",
            (Some(code), _) => return format!("Ada kesalahan (kode 0x{code:02X})"),
            (_, Some(0)) => "Ada kesalahan",
            (_, Some(1)) => "Mencetak uji mandiri",
            (_, Some(2)) => "Sibuk",
            (_, Some(3)) => "Sedang mencetak",
            (_, Some(4)) => "Siap",
            (_, Some(5)) => "Dijeda",
            (_, Some(7)) => "Membersihkan head",
            _ => "Terhubung",
        }
        .to_string()
    }
}

pub struct Reading {
    pub counter: &'static WasteCounter,
    pub value: u32,
}

impl Reading {
    pub fn percent(&self) -> f64 {
        self.value as f64 * 100.0 / self.counter.maximum as f64
    }
}

pub struct Control {
    link: D4Link,
    profile: &'static Profile,
}

impl Control {
    pub fn open(port: Box<dyn BytePort>, profile: &'static Profile) -> Done<Control> {
        Ok(Control { link: D4Link::open(port)?, profile })
    }

    pub fn status(&mut self) -> Done<Status> {
        Ok(parse_status(&self.link.transact(&[b's', b't', 1, 0, 1], is_status_complete)?))
    }

    pub fn read_byte(&mut self, address: u16) -> Done<u8> {
        let [low, high] = address.to_le_bytes();
        let reply = self.factory(&[0x41, 0xBE, 0xA0, low, high])?;
        match memory_answer(&reply) {
            None => Fail::printer("Printer menolak pembacaan. Firmware model ini mungkin belum didukung."),
            Some((at, _)) if at != address => {
                Fail::printer("Printer menjawab alamat yang salah. Proses dihentikan demi keamanan.")
            }
            Some((_, value)) => Ok(value),
        }
    }

    pub fn counters(&mut self) -> Done<Vec<Reading>> {
        self.profile
            .counters
            .iter()
            .map(|counter| {
                let value = self.read_byte(counter.low)? as u32 | (self.read_byte(counter.high)? as u32) << 8;
                Ok(Reading { counter, value })
            })
            .collect()
    }

    pub fn firmware(&mut self) -> Done<Option<String>> {
        let reply = text(&self.link.transact(&[b'v', b'i', 1, 0, 0], is_text_complete)?);
        Ok(reply.split_once("vi:00:").and_then(|(_, rest)| rest.split_once(';')).map(|(version, _)| version).and_then(
            |v| ((1..=16).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| v.to_string()),
        ))
    }

    /// Reads up to four bytes as one number, lowest address first.
    pub fn number(&mut self, low: u16, length: u16) -> Done<u32> {
        let mut total = 0;
        for i in (0..length).rev() {
            total = total << 8 | self.read_byte(low + i)? as u32;
        }
        Ok(total)
    }

    /// Starts a head cleaning. The printer works on it after this call returns.
    pub fn start_cleaning(&mut self, level: &CleaningLevel) -> Done<()> {
        let [low, high] = self.profile.read_key.to_le_bytes();
        self.send_service_data(&[0x1B, b'|', 0, 6, 0, low, high, 0x84, 0x7B, 0x42, level.code])
    }

    /// Sends print data after the preparation that the adjustment program always sends first.
    pub fn send_service_data(&mut self, data: &[u8]) -> Done<()> {
        // The program ignores the answer to this one.
        self.factory(&[0xA7, 0x58, 0xD3, 0])?;
        self.link.send_data(data)
    }

    /// A one-way fingerprint of the serial number, so backups never contain the serial itself.
    pub fn unit_id(&mut self) -> Done<String> {
        let mut serial = Vec::new();
        for i in 0..SERIAL_LENGTH {
            serial.push(self.read_byte(SERIAL_ADDRESS + i)?);
        }
        if serial.iter().any(|b| !b.is_ascii_digit() && !b.is_ascii_uppercase()) {
            return Fail::printer("Identitas printer tidak terbaca, jadi cadangan tidak bisa dibuat dengan aman.");
        }
        Ok(Sha256::digest(&serial)[..8].iter().map(|b| format!("{b:02X}")).collect())
    }

    pub fn values(&mut self, addresses: impl Iterator<Item = u16>) -> Done<Values> {
        addresses.map(|a| Ok((a, self.read_byte(a)?))).collect()
    }

    /// Applies values one by one and reads each back. Any failure restores what was already changed.
    pub fn apply(
        &mut self,
        model: &str,
        target: &Values,
        original: &Values,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Done<()> {
        for address in target.keys() {
            if !self.profile.is_writable(model, *address) || !original.contains_key(address) {
                return Fail::printer(format!("Alamat 0x{address:04X} tidak diizinkan untuk model ini."));
            }
        }
        let mut touched = Vec::new();
        for (step, (&address, &value)) in target.iter().enumerate() {
            if original[&address] != value {
                touched.push(address);
                if let Err(error) = self.write_and_verify(address, value) {
                    return Fail::printer(format!("{error} {}", self.rollback(&touched, original)));
                }
            }
            progress(step + 1, target.len());
        }
        Ok(())
    }

    fn rollback(&mut self, touched: &[u16], original: &Values) -> &'static str {
        let mut restored = true;
        for address in touched.iter().rev() {
            restored &= self.write_and_verify(*address, original[address]).is_ok();
        }
        if restored {
            "Nilai lama sudah dikembalikan."
        } else {
            "Sebagian nilai lama belum kembali. Nyalakan ulang printer, lalu pulihkan dari cadangan terbaru."
        }
    }

    fn write_and_verify(&mut self, address: u16, value: u8) -> Done<()> {
        let [low, high] = address.to_le_bytes();
        let mut payload = vec![0x42, 0xBD, 0x21, low, high, value];
        payload.extend(self.profile.write_key.bytes().map(|b| b + 1));
        if !self.factory(&payload)?.contains(":OK;") {
            return Fail::printer(format!("Printer menolak perubahan pada alamat 0x{address:04X}."));
        }
        if self.read_byte(address)? != value {
            return Fail::printer(format!("Perubahan pada alamat 0x{address:04X} tidak tersimpan."));
        }
        Ok(())
    }

    /// Sends one factory command, which always starts with the key of the model.
    fn factory(&mut self, command: &[u8]) -> Done<String> {
        let [low, high] = self.profile.read_key.to_le_bytes();
        let [size_low, size_high] = (command.len() as u16 + 2).to_le_bytes();
        let mut message = vec![b'|', b'|', size_low, size_high, low, high];
        message.extend_from_slice(command);
        Ok(text(&self.link.transact(&message, is_text_complete)?))
    }
}

/// Finds "EE:" followed by an address, a value and a semicolon.
fn memory_answer(reply: &str) -> Option<(u16, u8)> {
    reply.match_indices("EE:").find_map(|(at, _)| {
        let field = reply.as_bytes().get(at + 3..at + 10)?;
        let digits = std::str::from_utf8(&field[..6]).ok()?;
        if field[6] != b';' || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        Some((u16::from_str_radix(&digits[..4], 16).ok()?, u8::from_str_radix(&digits[4..], 16).ok()?))
    })
}

pub fn parse_status(reply: &[u8]) -> Status {
    let mut status = Status::default();
    let Some((start, size)) = status_body(reply) else { return status };
    let end = reply.len().min(start + size);
    let mut i = start;
    while i + 1 < end {
        let (kind, length) = (reply[i], reply[i + 1] as usize);
        if i + 2 + length > end {
            break;
        }
        let field = &reply[i + 2..i + 2 + length];
        match kind {
            0x01 if length > 0 => status.state = Some(field[0]),
            0x02 if length > 0 => status.error = Some(field[0]),
            // The first byte tells how long each entry is: ink slot, color, level.
            0x0F if length > 0 && field[0] >= 3 => {
                status.inks = field[1..]
                    .chunks_exact(field[0] as usize)
                    .map(|ink| Ink { color: ink[1], level: Some(ink[2]).filter(|level| *level <= 100) })
                    .collect();
            }
            0x36 if length >= 12 => {
                let pages = i32::from_le_bytes([field[8], field[9], field[10], field[11]]);
                status.total_pages = u32::try_from(pages).ok().or(status.total_pages);
            }
            _ => {}
        }
        i += 2 + length;
    }
    status
}

fn is_status_complete(reply: &[u8]) -> bool {
    match status_body(reply) {
        Some((start, size)) => reply.len() >= start + size,
        None => is_text_complete(reply) && !text(reply).contains("ST2"),
    }
}

/// Where the fields begin, and how many bytes they take.
fn status_body(reply: &[u8]) -> Option<(usize, usize)> {
    const HEADER: &[u8] = b"@BDC ST2\r\n";
    let start = reply.windows(HEADER.len()).position(|w| w == HEADER)? + HEADER.len();
    let size = reply.get(start..start + 2)?;
    Some((start + 2, size[0] as usize | (size[1] as usize) << 8))
}

fn is_text_complete(reply: &[u8]) -> bool {
    reply.last() == Some(&0x0C)
}

fn text(data: &[u8]) -> String {
    data.iter().map(|&b| if b.is_ascii() { b as char } else { '?' }).collect()
}
