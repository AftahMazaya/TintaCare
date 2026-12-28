//! The USB line to the printer, one implementation per operating system.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{list_epson, UsbPort};

#[cfg(any(unix, feature = "periksa-nusb"))]
#[cfg_attr(windows, allow(dead_code))]
mod unix;
#[cfg(unix)]
pub use unix::{list_epson, UsbPort};

#[derive(Clone, Debug)]
pub struct UsbPrinter {
    pub path: String,
    /// Absent when another program keeps the printer busy.
    pub model: Option<String>,
}
/// The model name out of an IEEE 1284 id such as "MFG:EPSON;MDL:L3250 Series;".
pub fn model_of(id: &str) -> Option<String> {
    id.split(';').filter_map(|part| part.split_once(':')).find_map(|(key, value)| {
        let known = ["MDL", "MODEL"].iter().any(|k| key.trim().eq_ignore_ascii_case(k));
        (known && !value.trim().is_empty()).then(|| value.trim().to_string())
    })
}
