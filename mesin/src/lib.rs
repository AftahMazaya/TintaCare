//! Everything TintaCare does with a printer, independent of the user interface.

pub mod adjust;
pub mod backup;
pub mod cleaning;
pub mod clock;
pub mod control;
pub mod d4;
pub mod escpr;
pub mod history;
pub mod network;
pub mod profile;
pub mod service;
pub mod settings;
pub mod sim;
pub mod spool;
pub mod usb;
pub mod webfile;

use std::fmt;

/// Why something stopped. The text is shown to the user as it is.
#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    Printer(String),
    /// A local file could not be read or saved, so the printer was not touched.
    File(String),
}

pub type Done<T> = Result<T, Fail>;

impl Fail {
    pub fn printer<T>(text: impl Into<String>) -> Done<T> {
        Err(Fail::Printer(text.into()))
    }

    pub fn text(&self) -> &str {
        match self {
            Fail::Printer(text) | Fail::File(text) => text,
        }
    }
}

impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.text())
    }
}

impl std::error::Error for Fail {}

impl From<std::io::Error> for Fail {
    fn from(error: std::io::Error) -> Self {
        Fail::File(format!("File cadangan tidak bisa dibaca atau disimpan, jadi printer tidak diubah. {error}"))
    }
}

/// One open line to a printer.
pub trait BytePort: Send {
    fn write(&mut self, data: &[u8], timeout_ms: u32) -> Done<()>;

    /// Returns nothing when no data arrived before the timeout.
    fn read(&mut self, timeout_ms: u32) -> Done<Vec<u8>>;
}

/// Text as Windows wants it: UTF-16 with a zero at the end.
#[cfg(windows)]
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}