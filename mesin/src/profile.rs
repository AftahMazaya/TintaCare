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
/// Values come from the published research of the reinkpy and epson_print_conf projects. A model belongs to a
/// family only when reinkpy lists it with the same keys and the same addresses. A printer that expects
/// another key refuses the first read, so nothing is ever written to it.
pub struct Profile {
    pub family: &'static str,
    pub models: &'static [&'static str],
    pub read_key: u16,
    pub write_key: &'static str,
    pub counters: &'static [WasteCounter],
    pub reset_values: &'static [(u16, u8)],
    /// Where the total scans and head passes are kept is known for this family.
    pub has_totals: bool,
    /// Models named in the adjustment program that the cleaning levels were taken from.
    pub cleaning_models: &'static [&'static str],
    /// Models whose memory map matches the history and the mechanical settings exactly.
    pub service_models: &'static [&'static str],
}

pub static ALL: [Profile; 2] = [
    Profile {
        family: "L3210 / L3250",
        models: &[
            "L1210", "L1216", "L1218", "L1219", "L1230", "L1236", "L1238", "L1239", "L1250", "L1256",
            "L1258", "L1259", "L1270", "L1276", "L1278", "L1279", "L3200", "L3201", "L3203", "L3205",
            "L3206", "L3207", "L3208", "L3209", "L3210", "L3211", "L3213", "L3215", "L3216", "L3217",
            "L3218", "L3219", "L3230", "L3231", "L3233", "L3235", "L3236", "L3237", "L3238", "L3239",
            "L3250", "L3251", "L3253", "L3255", "L3256", "L3257", "L3258", "L3259", "L3260", "L3261",
            "L3263", "L3265", "L3266", "L3267", "L3268", "L3269", "L3270", "L3271", "L3273", "L3275",
            "L3276", "L3277", "L3278", "L3279", "L3280", "L3281", "L3283", "L3285", "L3286", "L3287",
            "L3288", "L3289", "L5290", "L5296", "L5298", "L5310", "L5316", "L5318",
        ],
        read_key: 0x364A,
        write_key: "Maribaya",
        has_totals: true,
        cleaning_models: &["L1210", "L3210", "L3250", "L3251", "L3260", "L5290"],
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
        models: &[
            "L1110", "L1118", "L1119", "L3100", "L3101", "L3104", "L3105", "L3106", "L3107", "L3108",
            "L3109", "L3110", "L3111", "L3114", "L3115", "L3116", "L3117", "L3118", "L3119", "L3150",
            "L3151", "L3152", "L3153", "L3156", "L3158", "L3160", "L3161", "L3163", "L3165", "L3166",
            "L3168", "L5190", "L5196", "L5198",
        ],
        read_key: 0x0797,
        write_key: "Maribaya",
        has_totals: false,
        cleaning_models: &[],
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

/// Models that this program has really been used with. Every other one rests on published research.
pub const TRIED: &[&str] = &["L3250"];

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
