use crate::adjust::Adjustment;

pub const SERIAL_ADDRESS: u16 = 0x0644;
pub const SERIAL_LENGTH: u16 = 10;
pub const PASS_TOTAL_ADDRESS: u16 = 0x0082;
pub const SCAN_TOTAL_ADDRESS: u16 = 0x0730;
pub const MEMORY_SIZE: u16 = 0x0800;

pub struct WasteCounter {
    pub name: &'static str,
    pub low: u16,
    pub high: u16,
    pub maximum: u32,
}

/// Everything model specific. Only the addresses accepted by `is_writable` can ever be written.
/// Values come from the published research of the reinkpy and epson_print_conf projects.
pub struct Profile {
    pub family: &'static str,
    pub models: &'static [&'static str],
    pub read_key: u16,
    pub write_key: &'static str,
    pub counters: &'static [WasteCounter],
    pub reset_values: &'static [(u16, u8)],
    /// The cleaning levels were taken from the adjustment program of this family only.
    pub has_cleaning_levels: bool,
    /// Models whose memory map matches the history and the mechanical settings exactly.
    pub service_models: &'static [&'static str],
}

pub static ALL: [Profile; 2] = [
    Profile {
        family: "L3210 / L3250",
        models: &["L1210", "L3210", "L3250", "L3251", "L3260", "L5290"],
        read_key: 0x364A,
        write_key: "Maribaya",
        has_cleaning_levels: true,
        service_models: &["L3210", "L3250", "L3251"],
        counters: &[
            WasteCounter { name: "Bantalan utama", low: 0x30, high: 0x31, maximum: 6345 },
            WasteCounter { name: "Bantalan tanpa tepi", low: 0x32, high: 0x33, maximum: 3416 },
            WasteCounter { name: "Bantalan tambahan", low: 0xFC, high: 0xFD, maximum: 1300 },
        ],
        reset_values: &[
            (0x1C, 0), (0x2F, 0), (0x30, 0), (0x31, 0), (0x32, 0), (0x33, 0), (0x34, 0), (0x35, 0),
            (0x36, 0x5E), (0x37, 0x5E), (0xFC, 0), (0xFD, 0), (0xFE, 0), (0xFF, 0x5E),
        ],
    },
    Profile {
        family: "L3110 / L3150",
        models: &["L3110", "L3150"],
        read_key: 0x0797,
        write_key: "Maribaya",
        has_cleaning_levels: false,
        service_models: &[],
        counters: &[
            WasteCounter { name: "Bantalan utama", low: 0x30, high: 0x31, maximum: 6345 },
            WasteCounter { name: "Bantalan tanpa tepi", low: 0x32, high: 0x33, maximum: 3416 },
        ],
        reset_values: &[
            (0x1C, 0), (0x2F, 0), (0x30, 0), (0x31, 0), (0x32, 0), (0x33, 0), (0x34, 0), (0x35, 0),
            (0x36, 0x5E), (0x37, 0x5E),
        ],
    },
];

impl Profile {
    pub fn is_writable(&self, model: &str, address: u16) -> bool {
        self.reset_values.iter().any(|v| v.0 == address)
            || (self.service_models.contains(&model)
                && Adjustment::all().iter().any(|a| a.addresses.contains(&address)))
    }
}

/// Exact model match only: a similar name must never receive another model's values.
pub fn find(name: &str) -> Option<(&'static Profile, &'static str)> {
    let model = model_number(name)?;
    ALL.iter().find_map(|p| p.models.iter().find(|m| **m == model).map(|m| (p, *m)))
}

/// The first whole word made of an L and four digits.
pub fn model_number(name: &str) -> Option<String> {
    name.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map(|word| word.to_ascii_uppercase())
        .find(|w| w.len() == 5 && w.starts_with('L') && w[1..].bytes().all(|b| b.is_ascii_digit()))
}
