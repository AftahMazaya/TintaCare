//! The same checks as version 1, against the simulated printer. Nothing here touches a real printer.

use mesin::adjust::Adjustment;
use mesin::cleaning;
use mesin::control::{parse_status, Status};
use mesin::history::{parse_date, Date};
use mesin::service::Service;
use mesin::settings::Settings;
use mesin::sim::Simulated;
use mesin::{escpr, network, profile, usb, Done, Fail};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("TintaCareTest_{}_{number}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn printer() -> Simulated {
    Simulated::new("TEST000001")
}

fn service_for(name: &str, printer: &Simulated, folder: &Path) -> Service {
    let printer = printer.clone();
    let mut service = Service::new(name, Arc::new(move || Ok(printer.connect())), folder).unwrap();
    service.status_interval = Duration::from_millis(1);
    service
}

fn service(printer: &Simulated, folder: &Path) -> Service {
    service_for("L3250 Series", printer, folder)
}

fn quiet() -> impl FnMut(usize, usize) {
    |_, _| {}
}

fn refused<T>(result: Done<T>, part: &str) {
    match result {
        Err(Fail::Printer(text)) => assert!(text.contains(part), "pesan salah: {text}"),
        Err(other) => panic!("jenis kesalahan salah: {other}"),
        Ok(_) => panic!("harusnya ditolak: {part}"),
    }
}

fn setting(part: &str) -> usize {
    let found: Vec<usize> =
        Adjustment::all().iter().enumerate().filter(|(_, a)| a.name.contains(part)).map(|(i, _)| i).collect();
    assert_eq!(found.len(), 1, "{part}");
    found[0]
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02X}")).collect()
}

#[test]
fn baca_counter_dan_status() {
    let (p, f) = (printer(), Folder::new());
    let report = service(&p, &f.0).read().unwrap();
    assert_eq!(report.counters[0].value, 0x1749);
    assert_eq!(report.status.describe(), "Siap");
    assert_eq!(report.status.total_pages, Some(1141));
    assert_eq!(report.firmware.as_deref(), Some("XF26P8"));
    assert_eq!((report.head_passes, report.scans), (Some(86220), Some(186)));
    let history = report.history.unwrap();
    assert_eq!(history.first_print, Some(Date { year: 2022, month: 2, day: 9 }));
    assert_eq!(history.manual_cleanings, 2);
    assert_eq!(history.describe_errors(), "P 1F");
    assert!(p.view().writes.is_empty() && !p.view().service_mode);
}

#[test]
fn reset_menulis_alamat_yang_benar_dan_bisa_dipulihkan() {
    let (p, f) = (printer(), Folder::new());
    let before = p.view().memory.clone();
    let s = service(&p, &f.0);
    let mut steps = Vec::new();
    let backup = s.reset(&mut |step, total| steps.push((step, total))).unwrap();
    assert_eq!(steps.last(), Some(&(14, 14)));
    for (address, value) in s.profile.reset_values {
        assert_eq!(p.view().memory[address], *value);
    }
    assert_eq!(s.read().unwrap().highest_percent(), 0.0);
    assert!(!fs::read_to_string(&backup).unwrap().contains("TEST000001"));
    s.restore(&backup, &mut quiet()).unwrap();
    for (address, value) in &before {
        assert_eq!(p.view().memory[address], *value);
    }
}

#[test]
fn penulisan_gagal_mengembalikan_semua_nilai_lama() {
    let (p, f) = (printer(), Folder::new());
    p.lock().ignored_write = Some(0x34);
    let before = p.view().memory.clone();
    refused(service(&p, &f.0).reset(&mut quiet()), "sudah dikembalikan");
    assert_eq!(p.view().memory, before);
    assert!(!p.view().service_mode);
}

#[test]
fn cadangan_unit_lain_ditolak() {
    let f = Folder::new();
    let backup = service(&printer(), &f.0).reset(&mut quiet()).unwrap();
    let other = Simulated::new("TEST000002");
    refused(service(&other, &f.0).restore(&backup, &mut quiet()), "unit printer lain");
    assert!(other.view().writes.is_empty());
}

#[test]
fn cadangan_yang_diubah_ke_alamat_lain_ditolak() {
    let (p, f) = (printer(), Folder::new());
    let backup = service(&p, &f.0).reset(&mut quiet()).unwrap();
    let text = fs::read_to_string(&backup).unwrap();
    fs::write(&backup, text + "0x0644=0x41\r\n").unwrap();
    let writes = p.view().writes.len();
    refused(service(&p, &f.0).restore(&backup, &mut quiet()), "tidak diizinkan");
    assert_eq!(p.view().writes.len(), writes);
}

#[test]
fn cadangan_versi_satu_tetap_terbaca() {
    let (p, f) = (printer(), Folder::new());
    let made = service(&p, &f.0).reset(&mut quiet()).unwrap();
    // Version 1 wrote exactly this layout, with Windows line ends.
    let text = fs::read_to_string(made).unwrap();
    let lines: Vec<&str> = text.split("\r\n").collect();
    assert_eq!(lines[..2], ["TintaCare cadangan versi 1", "Model=L3250"]);
    assert!(lines[2].starts_with("Unit=") && lines[2].len() == 21);
    assert_eq!((lines[3], lines[5], lines.len()), ("0x001C=0x00", "0x0030=0x49", 3 + 14 + 1));
}

#[test]
fn file_sembarang_bukan_cadangan() {
    let (p, f) = (printer(), Folder::new());
    let path = f.0.join("acak.txt");
    for text in ["halo", "", "TintaCare cadangan versi 1\nModel=L3250\nUnit=A\n0x+1=0x00", "TintaCare cadangan versi 1\nModel=L3250\nUnit=A"] {
        fs::write(&path, text).unwrap();
        refused(service(&p, &f.0).restore(&path, &mut quiet()), "bukan cadangan");
    }
}

#[test]
fn printer_sibuk_tidak_direset() {
    let (p, f) = (printer(), Folder::new());
    p.lock().state = 3;
    refused(service(&p, &f.0).reset(&mut quiet()), "masih bekerja");
    assert!(p.view().writes.is_empty());
}

#[test]
fn tanpa_cadangan_tidak_ada_reset() {
    let (p, f) = (printer(), Folder::new());
    let file = f.0.join("acak.txt");
    fs::write(&file, "halo").unwrap();
    let result = service(&p, &file.join("sub")).reset(&mut quiet());
    assert!(matches!(result, Err(Fail::File(_))));
    assert!(p.view().writes.is_empty());
}

#[test]
fn error_bantalan_penuh_tetap_boleh_direset() {
    let (p, f) = (printer(), Folder::new());
    p.lock().state = 0;
    p.lock().error = Some(0x10);
    let s = service(&p, &f.0);
    assert_eq!(s.read().unwrap().status.describe(), "Bantalan tinta penuh");
    s.reset(&mut quiet()).unwrap();
    assert_eq!(p.view().memory[&0x30], 0);
}

#[test]
fn tes_nozzle_sama_dengan_rekaman_driver_epson() {
    let (p, f) = (printer(), Folder::new());
    service(&p, &f.0).print_nozzle_check().unwrap();
    // Recorded from Epson's own L3250 driver; only the seven clock bytes after TI may differ.
    let before = "0000001B0140454A4C20313238342E340A40454A4C20202020200A1B401B401B285208000052454D4F5445315449080000";
    let after = "4A530400000000004E43020000001B0000000D0A0D0A1B285208000052454D4F5445315649020000004C4400001B0000000C1B401B401B285208000052454D4F5445314A450100001B000000";
    let job = hex(&p.view().last_job);
    assert_eq!(&job[..before.len()], before);
    assert_eq!(&job[before.len() + 14..], after);
}

#[test]
fn tiap_tingkat_pembersihan_memakai_perintah_program_servis() {
    let f = Folder::new();
    for (level, code) in cleaning::ALL.iter().zip(["01", "02", "03", "04", "FF"]) {
        let p = printer();
        service(&p, &f.0).clean_head(level).unwrap();
        assert_eq!(hex(p.view().last_service_data.as_ref().unwrap()), format!("1B7C0006004A36847B42{code}"));
        assert_eq!(p.view().state, 4);
        assert!(p.view().writes.is_empty() && !p.view().service_mode);
    }
}

#[test]
fn status_yang_sempat_hilang_tidak_menghentikan_pemantauan() {
    let (p, f) = (printer(), Folder::new());
    p.lock().lost_replies = 2;
    service(&p, &f.0).clean_head(&cleaning::ALL[0]).unwrap();
    assert_eq!((p.view().lost_replies, p.view().state), (0, 4));
    assert!(!p.view().service_mode);
}

#[test]
fn pembersihan_ditolak_saat_printer_belum_siap() {
    let f = Folder::new();
    for (state, error, message) in [(7, None, "belum siap"), (0, Some(0x05), "Tinta habis")] {
        let p = printer();
        p.lock().state = state;
        p.lock().error = error;
        refused(service(&p, &f.0).clean_head(&cleaning::ALL[0]), message);
        assert!(p.view().last_service_data.is_none());
    }
}

#[test]
fn model_tanpa_data_servis_tidak_dibersihkan() {
    let (p, f) = (printer(), Folder::new());
    for name in ["L3150 Series", "L5296 Series"] {
        refused(service_for(name, &p, &f.0).clean_head(&cleaning::ALL[0]), "belum didukung");
    }
    assert!(p.view().last_service_data.is_none());
}

#[test]
fn nilai_penyetelan_terbaca_sesuai_skala() {
    let (p, f) = (printer(), Folder::new());
    let values = service(&p, &f.0).read_adjustments().unwrap();
    assert_eq!(values.len(), 15);
    for (part, value) in
        [("TOF", 9.0), ("EJ", -8.0), ("PF band", 1.0), ("Head angular", 2.0), ("mode 1 hitam", 16.0), ("mode 4 warna", 19.0)]
    {
        assert_eq!(values[setting(part)], value, "{part}");
    }
    assert!(p.view().writes.is_empty());
}

#[test]
fn penyetelan_hanya_mengubah_alamatnya_dan_bisa_dipulihkan() {
    let (p, f) = (printer(), Folder::new());
    let before = p.view().memory.clone();
    let s = service(&p, &f.0);
    let changes = BTreeMap::from([(setting("TOF"), -12), (setting("PF band"), 3)]);
    let backup = s.write_adjustments(&changes, &mut quiet()).unwrap();
    assert_eq!(p.view().writes, [0x69, 0x6A, 0x70]);
    assert_eq!((p.view().memory[&0x70], p.view().memory[&0x6A]), (0xD0, 12));
    s.restore(&backup, &mut quiet()).unwrap();
    assert_eq!(p.view().memory, before);
}

#[test]
fn penyetelan_di_luar_batas_atau_gagal_tidak_meninggalkan_perubahan() {
    let (p, f) = (printer(), Folder::new());
    p.lock().ignored_write = Some(0x6A);
    let before = p.view().memory.clone();
    let s = service(&p, &f.0);
    refused(s.write_adjustments(&BTreeMap::from([(setting("TOF"), 13)]), &mut quiet()), "antara");
    refused(s.write_adjustments(&BTreeMap::from([(99, 1)]), &mut quiet()), "tidak dikenal");
    assert!(p.view().writes.is_empty());
    refused(s.write_adjustments(&BTreeMap::from([(setting("PF band"), 3)]), &mut quiet()), "sudah dikembalikan");
    assert_eq!(p.view().memory, before);
    for a in Adjustment::all() {
        for value in -a.limit..=a.limit {
            assert_eq!(a.decode(a.encode(value).unwrap()), value as f64);
        }
    }
}

#[test]
fn tes_jalur_kertas_sama_dengan_program_servis() {
    let (p, f) = (printer(), Folder::new());
    let s = service(&p, &f.0);
    s.test_paper_feed(2).unwrap();
    let (enter, exit) = ("1B285208000052454D4F544531", "1B000000");
    let job = format!(
        "1B40{enter}534E010000{exit}{enter}50500300000101{exit}{enter}4D49040000010000{exit}1B286D0100200A0C0A0C"
    );
    assert_eq!(hex(p.view().last_service_data.as_ref().unwrap()), job);
    assert!(!p.view().service_mode);
    refused(s.test_paper_feed(0), "antara");
    refused(s.test_paper_feed(21), "antara");
}

#[test]
fn menu_mekanik_ditolak_untuk_peta_memori_yang_belum_dicek() {
    let (p, f) = (printer(), Folder::new());
    let s = service_for("L5290 Series", &p, &f.0);
    refused(s.read_adjustments(), "belum didukung");
    refused(s.test_paper_feed(1), "belum didukung");
    refused(s.write_adjustments(&BTreeMap::from([(setting("TOF"), 1)]), &mut quiet()), "belum didukung");
    assert!(p.view().writes.is_empty());
}

#[test]
fn alamat_web_printer_dibaca_dari_tautan_atau_alamat_polos() {
    let host = |t| network::parse_host(t);
    assert_eq!(host(" http://192.0.2.7/PRESENTATION/ ").as_deref(), Some("192.0.2.7"));
    assert_eq!(host("192.0.2.7:443").as_deref(), Some("192.0.2.7"));
    assert_eq!(host("EPSON1234").as_deref(), Some("epson1234"));
    assert_eq!(host("printer.local").as_deref(), Some("printer.local"));
    for bad in ["", "file:///C:/Windows", "javascript://x", "dua kata", "https://", "192.0.2", "192.0.2.999", "a@b", "[::1]", "a..b"] {
        assert_eq!(host(bad), None, "{bad}");
    }
}

#[test]
fn setelan_lokal_tersimpan_dan_file_rusak_tidak_mengganggu() {
    let f = Folder::new();
    let path = f.0.join("dalam").join("setelan.txt");
    Settings::load(&path).set("Durasi.L3250.1", "95");
    assert_eq!(Settings::load(&path).get("Durasi.L3250.1"), Some("95"));
    fs::write(&path, "tanpa tanda\n=kosong\nA=1=2").unwrap();
    assert_eq!(Settings::load(&path).get("A"), Some("1=2"));
    assert_eq!(Settings::load(&path).get("B"), None);
}

#[test]
fn tanggal_rusak_tidak_ditampilkan() {
    for packed in [0, 0xFFFF, 22 << 9 | 2 << 5 | 30, 23 << 9 | 2 << 5 | 29, 22 << 9 | 13 << 5 | 1] {
        assert_eq!(parse_date(packed), None);
    }
    assert_eq!(parse_date(24 << 9 | 2 << 5 | 29).unwrap().describe(), "29 Feb 2024");
}

#[test]
fn salinan_memori_lengkap_tanpa_menulis_dan_tanpa_nomor_seri() {
    let (p, f) = (printer(), Folder::new());
    let s = service(&p, &f.0);
    let path = s.save_memory(&mut quiet()).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3 + 128);
    assert_eq!(lines[6], "0030: 49 17 40 02 49 17 5E 5E 00 00 00 00 00 00 00 00");
    assert_eq!(lines[103], "0640: 00 00 00 00 ** ** ** ** ** ** ** ** ** ** 00 00");
    assert!(p.view().writes.is_empty());
    assert!(s.restore(&path, &mut quiet()).is_err());
}

#[test]
fn hanya_model_yang_persis_cocok_yang_didukung() {
    let family = |n| profile::find(n).map(|(p, _)| p.family);
    assert_eq!(family("L3250 Series"), Some("L3210 / L3250"));
    assert_eq!(family("EPSON L3110 Series"), Some("L3110 / L3150"));
    assert_eq!(family("L5296 Series"), Some("L3210 / L3250"));
    assert_eq!(family("L3256 Series"), Some("L3210 / L3250"));
    assert_eq!(family("L5190 Series"), Some("L3110 / L3150"));
    // These use other keys or addresses, so they have to stay out.
    for other in ["L4260 Series", "L6270 Series", "L4150 Series", "L15150 Series"] {
        assert_eq!(family(other), None, "{other}");
    }
    let mut all: Vec<_> = profile::ALL.iter().flat_map(|p| p.models).collect();
    let count = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), count, "satu model tidak boleh ada di dua keluarga");
    for other in ["L3252 Series", "ET-3250", "XL3250", "L32500", ""] {
        assert_eq!(family(other), None, "{other}");
    }
}

#[test]
fn identitas_usb_dan_status_rusak_tidak_membuat_program_berhenti() {
    assert_eq!(usb::model_of("MFG:EPSON;CMD:ESCPL2;MDL:L3250 Series;CLS:PRINTER;").as_deref(), Some("L3250 Series"));
    assert_eq!(usb::model_of(";;MDL:;x"), None);
    let state = |data: &[u8]| -> Status { parse_status(data) };
    assert_eq!(state(b"@BDC ST2\r\n").state, None);
    assert_eq!(state(b"@BDC ST2\r\n\x40\x00\x01").state, None);
    assert_eq!(state(b"@BDC ST2\r\n\x03\x00\x01\xFF\x04").state, None);
    assert_eq!(state(b"@BDC ST2\r\n\x03\x00\x01\x01\x04").state, Some(4));
}

#[test]
fn isi_tinta_dibaca_hanya_kalau_printer_memantaunya() {
    let inks = |data: &[u8]| -> Vec<(String, Option<u8>)> {
        let reply = [&b"@BDC ST2\r\n"[..], &[data.len() as u8, 0], data].concat();
        parse_status(&reply).inks.iter().map(|ink| (ink.name(), ink.level)).collect()
    };
    let named = |levels: [Option<u8>; 4]| -> Vec<(String, Option<u8>)> {
        ["Hitam", "Kuning", "Magenta", "Cyan"].map(String::from).into_iter().zip(levels).collect()
    };
    // Sent by a real L3250, which does not track its tanks.
    let real = [0x0F, 13, 3, 1, 0, 0x69, 5, 3, 0x69, 4, 2, 0x69, 3, 1, 0x69];
    assert_eq!(inks(&real), named([None; 4]));
    let tracked = [0x0F, 13, 3, 1, 0, 100, 5, 3, 0, 4, 2, 80, 3, 1, 35];
    assert_eq!(inks(&tracked), named([Some(100), Some(0), Some(80), Some(35)]));
    // Longer entries, a cut off entry, and entry sizes that make no sense.
    assert_eq!(inks(&[0x0F, 9, 4, 1, 0, 50, 0, 3, 1, 60, 0]), [("Hitam".into(), Some(50)), ("Cyan".into(), Some(60))]);
    assert_eq!(inks(&[0x0F, 6, 3, 1, 0, 50, 5, 3]), [("Hitam".into(), Some(50))]);
    for broken in [&[0x0F, 0][..], &[0x0F, 1, 3], &[0x0F, 4, 0, 1, 0, 50], &[0x0F, 4, 2, 1, 0, 50]] {
        assert!(inks(broken).is_empty());
    }

    let (p, f) = (printer(), Folder::new());
    p.lock().inks = [62, 35, 80, 9];
    let report = service_for("L5290 Series", &p, &f.0).read().unwrap();
    assert_eq!(report.status.inks.iter().map(|ink| ink.level).collect::<Vec<_>>(), [Some(62), Some(9), Some(80), Some(35)]);
}

fn unpack(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let count = data[i] as usize;
        i += 1;
        if count < 128 {
            out.extend(&data[i..i + (count + 1) * 3]);
            i += (count + 1) * 3;
        } else {
            out.extend(data[i..i + 3].repeat(257 - count));
            i += 3;
        }
    }
    out
}

/// The picture that the reference job was made from.
fn picture(width: u32, height: u32) -> Vec<u8> {
    let mut data = Vec::new();
    for y in 0..height {
        for x in 0..width {
            for c in 0..3 {
                let flat = (x * 7 + y * 13) % 5 < 2;
                data.push(if flat { x / 4 * 40 } else { x * y * 31 + c * 17 } as u8);
            }
            data.push(255);
        }
    }
    data
}

#[test]
fn baris_gambar_bisa_dibongkar_balik() {
    let mut rows = vec![vec![], vec![1, 2, 3], vec![9; 9], (1..=9).collect(), vec![7; 3 * 129], vec![7; 3 * 130]];
    rows.push((0..3 * 300u32).map(|i| (i * 37 % 251) as u8).collect());
    rows.push((0..3 * 500u32).map(|i| if i % 45 < 30 { 4 } else { (i % 251) as u8 }).collect());
    for row in rows {
        assert_eq!(unpack(&escpr::run_length_encode(&row)), row);
    }
    assert!(escpr::run_length_encode(&[5; 300]).len() < 20);
}

#[test]
fn job_borderless_sama_persis_dengan_versi_satu() {
    let page = escpr::Page { width_mm: 6.0, height_mm: 4.0, dpi: 300, margin_mm: 0.0, media: 19, quality: 2 };
    let (width, height) = page.print_size();
    let mut made = escpr::job(&page, &picture(width, height)).unwrap();
    let mut wanted = include_bytes!("acuan-escpr.bin").to_vec();
    for job in [&mut made, &mut wanted] {
        let clock = job.windows(2).position(|w| w == b"TI").unwrap() + 5;
        job[clock..clock + 7].fill(0);
    }
    assert_eq!(made.len(), wanted.len());
    assert!(made == wanted, "beda di byte {:?}", made.iter().zip(&wanted).position(|(a, b)| a != b));
}

#[test]
fn ukuran_halaman_dan_gambar_diperiksa() {
    let a4 = escpr::Page { width_mm: 210.0, height_mm: 297.0, dpi: 360, margin_mm: 0.0, media: 0, quality: 1 };
    assert_eq!(a4.print_size(), (2977, 4210));
    assert_eq!(escpr::Page { margin_mm: 3.0, ..a4 }.print_size(), (2977 - 84, 4210 - 84));
    refused(escpr::job(&a4, &[0; 16]), "tidak cocok");
}

#[test]
fn cetak_gambar_ditolak_saat_sibuk_dan_utuh_saat_siap() {
    let (p, f) = (printer(), Folder::new());
    let s = service(&p, &f.0);
    let job: Vec<u8> = (0..200_000u32).map(|i| (i % 253) as u8).collect();
    p.lock().state = 7;
    refused(s.print_escpr(&job, &mut quiet()), "belum siap");
    assert!(p.view().last_job.is_empty());
    p.lock().state = 4;
    s.print_escpr(&job, &mut quiet()).unwrap();
    assert!(p.view().last_job == job);
}

#[test]
fn simpanan_web_dipisah_per_printer() {
    use mesin::webfile::{folder_of, is_sound};
    let (a, b) = ("A1".repeat(32), "B2".repeat(32));
    assert_eq!(folder_of(Some(&a)), Some(a.as_str()));
    assert_ne!(folder_of(Some(&a)), folder_of(Some(&b)));
    for unknown in [None, Some(""), Some("192.0.2.7"), Some("../../lain"), Some(&a[1..])] {
        assert_eq!(folder_of(unknown), None);
    }
    assert!(is_sound(Some("text/css"), false, Some(10), 10) && is_sound(None, false, Some(10), 10));
    assert!(!is_sound(Some("text/HTML; charset=utf-8"), false, Some(10), 10), "halaman error bukan gaya");
    assert!(!is_sound(Some("text/css"), true, Some(10), 10), "berkas terkompresi");
    assert!(!is_sound(Some("text/css"), false, Some(10), 9) && !is_sound(Some("text/css"), false, None, 9));
    assert!(!is_sound(Some("text/css"), false, Some(0), 0));
}

#[test]
fn web_printer_hanya_menyimpan_gambar_dan_gaya() {
    let name = |p| mesin::webfile::name_of(p);
    assert_eq!(name("/PRESENTATION/IMAGE/Icn_low.PNG").as_deref(), Some("PRESENTATION-IMAGE-ICN_LOW.PNG"));
    assert_eq!(name("/PRESENTATION/STYLE/PC.CSS&tm=1766850000000").as_deref(), Some("PRESENTATION-STYLE-PC.CSS"));
    assert_eq!(
        name("/PRESENTATION/ADVANCED/COMMON/STYLE.CSS?tm=24222906").as_deref(),
        Some("PRESENTATION-ADVANCED-COMMON-STYLE.CSS")
    );
    for live in [
        "/PRESENTATION/HTML/TOP/INDEX.HTML",
        "/PRESENTATION/SCRIPT/MENT.JS",
        "/PRESENTATION/ADVANCED/COMMON/TOP",
        "/PRESENTATION/IMAGE/A.PNG?id=1",
        "/A.PNG",
        "/PRESENTATION/A-B.PNG",
        "/PRESENTATION/A%5CB.PNG",
        "/PRESENTATION/../A.PNG",
        "/PRESENTATION//A.PNG",
        "/PRESENTATION/.PNG",
        "/PRESENTATION/A.CSS?tm=x",
        "",
    ] {
        assert_eq!(name(live), None, "{live}");
    }
}

#[test]
fn printer_dengan_kunci_lain_menolak_dan_tidak_pernah_ditulis() {
    let (p, f) = (printer(), Folder::new());
    // The simulated printer has the key of an L3250, so a program that takes it for an L5190 gets nowhere.
    let s = service_for("L5190 Series", &p, &f.0);
    refused(s.read().map(|_| ()), "menolak pembacaan");
    refused(s.reset(&mut quiet()), "menolak pembacaan");
    assert!(p.view().writes.is_empty() && !p.view().service_mode);
}