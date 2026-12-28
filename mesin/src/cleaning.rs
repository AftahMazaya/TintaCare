/// One head cleaning strength, with the code used by Epson's own adjustment program.
pub struct CleaningLevel {
    pub name: &'static str,
    pub description: &'static str,
    pub code: u8,
    pub time_limit_seconds: u64,
    /// True when the process empties a large amount of ink into the waste pad.
    pub is_heavy: bool,
}

/// One heavy cleaning raised the main pad of a real L3250 from 35.4% to 64.3%.
pub const HEAVY_PAD_PERCENT: f64 = 29.0;

pub static ALL: [CleaningLevel; 5] = [
    CleaningLevel {
        name: "Ringan",
        description: "Untuk garis nozzle yang putus sedikit. Coba ini dulu.",
        code: 1,
        time_limit_seconds: 300,
        is_heavy: false,
    },
    CleaningLevel {
        name: "Sedang",
        description: "Kalau pembersihan ringan belum cukup.",
        code: 2,
        time_limit_seconds: 300,
        is_heavy: false,
    },
    CleaningLevel {
        name: "Kuat",
        description: "Memakai tinta lebih banyak. Pakai kalau tingkat sedang belum cukup.",
        code: 3,
        time_limit_seconds: 300,
        is_heavy: false,
    },
    CleaningLevel {
        name: "Kuras selang",
        description: "Power flushing: menghabiskan sekitar 12 g tinta hitam dan 5 g tiap warna.",
        code: 4,
        time_limit_seconds: 1200,
        is_heavy: true,
    },
    CleaningLevel {
        name: "Isi tinta awal",
        description: "Ink charge: mengisi ulang seluruh selang. Menghabiskan sekitar 13 g tinta hitam dan 7 g tiap warna.",
        code: 0xFF,
        time_limit_seconds: 1200,
        is_heavy: true,
    },
];

impl CleaningLevel {
    /// First guess for the remaining time, until the real duration has been measured.
    pub fn typical_seconds(&self) -> u64 {
        if self.is_heavy { 600 } else { 150 }
    }
}
