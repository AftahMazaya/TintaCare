use crate::{Done, Fail};
use std::sync::OnceLock;

/// One mechanical setting. Addresses, limits and scales come from the table in Epson's own
/// adjustment program; the printer stores the entered value multiplied by the scale.
pub struct Adjustment {
    pub group: &'static str,
    pub name: String,
    pub description: &'static str,
    /// More than one address means the program stores the same value in each of them.
    pub addresses: Vec<u16>,
    pub limit: i32,
    pub scale: i32,
}

impl Adjustment {
    pub fn all() -> &'static [Adjustment] {
        static ALL: OnceLock<Vec<Adjustment>> = OnceLock::new();
        ALL.get_or_init(create)
    }

    pub fn encode(&self, value: i32) -> Done<u8> {
        if value.abs() > self.limit {
            return Fail::printer(format!("{} harus antara -{} dan {}.", self.name, self.limit, self.limit));
        }
        Ok((value * self.scale) as i8 as u8)
    }

    pub fn decode(&self, raw: u8) -> f64 {
        raw as i8 as f64 / self.scale as f64
    }
}

fn create() -> Vec<Adjustment> {
    let item = |group, name: &str, description, limit, scale, addresses: &[u16]| Adjustment {
        group,
        name: name.to_string(),
        description,
        addresses: addresses.to_vec(),
        limit,
        scale,
    };
    let mut list = vec![
        item("Posisi kertas", "Margin atas (TOF)", "Jarak cetakan dari tepi atas kertas.", 12, 4, &[0x70]),
        item("Posisi kertas", "Margin bawah (BOF)", "Jarak cetakan dari tepi bawah kertas.", 12, 4, &[0x71]),
        item("Posisi kertas", "Titik pertama (First dot)", "Jarak cetakan dari tepi kiri kertas.", 7, 8, &[0x6D]),
        item("Gerak kertas", "Langkah kertas (PF)", "Panjang tarikan kertas. Pengaruhnya ke garis tipis mendatar.", 24, 4, &[0x6E]),
        item("Gerak kertas", "Langkah keluar (EJ)", "Tarikan kertas di bagian akhir lembar.", 24, 4, &[0x6F]),
        item("Gerak kertas", "Garis pita (PF band)", "Rapatnya sambungan antar pita cetak.", 15, 4, &[0x69, 0x6A]),
        item("Print head", "Kemiringan head (Head angular)", "Koreksi untuk print head yang terpasang sedikit miring.", 6, 2, &[0x6B]),
    ];
    for i in 0..4u16 {
        let mode = format!("Bi-D mode {}", i + 1);
        list.push(item("Cetak dua arah (Bi-D)", &format!("{mode} hitam"), "Lurusnya garis tegak hitam saat head bolak-balik.", 40, 1, &[0x5F + 2 * i]));
        list.push(item("Cetak dua arah (Bi-D)", &format!("{mode} warna"), "Lurusnya garis tegak warna saat head bolak-balik.", 40, 1, &[0x60 + 2 * i]));
    }
    list
}
