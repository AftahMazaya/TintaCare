//! What the page may ask for. Every action on the printer goes through `Shared::work`, which lets only
//! one run at a time and never while Windows still prints a document.

use crate::{notice, system};
use mesin::adjust::Adjustment;
use mesin::backup::Backup;
use mesin::cleaning::{self, HEAVY_PAD_PERCENT};
use mesin::service::{Report, Service};
use mesin::settings::Settings;
use mesin::sim::Simulated;
use mesin::usb::{self, UsbPort, UsbPrinter};
use mesin::{clock, escpr, profile, spool, BytePort, Done};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Emitter, State};

type Answer<T> = Result<T, String>;

pub struct Shared {
    pub demo: bool,
    pub working: AtomicBool,
    pub settings: Mutex<Settings>,
    folder: PathBuf,
    simulated: [(UsbPrinter, Simulated); 2],
    printers: Mutex<Vec<UsbPrinter>>,
    service: Mutex<Option<Service>>,
}

struct Sheet {
    name: &'static str,
    page: escpr::Page,
    caution: Option<&'static str>,
}

const SHEETS: [Sheet; 3] = [
    Sheet {
        name: "Foto 4R tanpa pinggir (10 x 15 cm)",
        page: escpr::Page { width_mm: 101.6, height_mm: 152.4, dpi: 720, margin_mm: 0.0, media: 0, quality: 1 },
        caution: None,
    },
    Sheet {
        name: "A4 tanpa pinggir",
        page: escpr::Page { width_mm: 210.0, height_mm: 297.0, dpi: 360, margin_mm: 0.0, media: 0, quality: 1 },
        caution: Some(
            "Epson hanya menyatakan cetak tanpa pinggir sampai 4R untuk L3250. Di A4, tinta di tepi kertas bisa jatuh ke dalam printer dan isi bantalan lebih cepat naik.",
        ),
    },
    Sheet {
        name: "A4 dengan pinggir 3 mm",
        page: escpr::Page { width_mm: 210.0, height_mm: 297.0, dpi: 360, margin_mm: 3.0, media: 0, quality: 1 },
        caution: None,
    },
];

/// A lock that stays usable after a crash inside it: the printer state is read again anyway.
pub fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Working<'a>(&'a AtomicBool);

impl Drop for Working<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Shared {
    pub fn new(demo: bool, home: PathBuf) -> Shared {
        let model = |name: &str| UsbPrinter { path: format!("demo {name}"), model: Some(format!("{name} Series")) };
        // The second one estimates its ink, which a real L3250 does not do.
        let tracking = Simulated::new("DEMO000002");
        tracking.lock().inks = [62, 35, 80, 9];
        let backups = home.join("Cadangan");
        let folder = if demo { backups.join("Demo") } else { backups };
        let settings = if demo { folder.join("setelan.txt") } else { home.join("setelan.txt") };
        Shared {
            demo,
            working: AtomicBool::new(false),
            settings: Mutex::new(Settings::load(&settings)),
            folder,
            simulated: [(model("L3250"), Simulated::new("DEMO000001")), (model("L5290"), tracking)],
            printers: Mutex::new(Vec::new()),
            service: Mutex::new(None),
        }
    }

    fn begin(&self) -> Answer<Working<'_>> {
        if self.working.swap(true, Ordering::SeqCst) {
            return Err("Tunggu proses yang sedang berjalan selesai dulu.".into());
        }
        Ok(Working(&self.working))
    }

    fn service(&self) -> Answer<Service> {
        hold(&self.service).clone().ok_or_else(|| "Hubungkan printer dulu, lalu tekan Baca ulang.".to_string())
    }

    fn documents_waiting(&self, model: &str) -> bool {
        !self.demo && spool::usb_queue(model).ok().and_then(|q| spool::waiting(&q)).is_some_and(|n| n > 0)
    }

    fn work<T>(&self, action: impl FnOnce(&Service) -> Done<T>) -> Answer<T> {
        let _working = self.begin()?;
        let service = self.service()?;
        if self.documents_waiting(service.model) {
            return Err("Masih ada dokumen yang dicetak. Tunggu sampai antreannya kosong, lalu coba lagi.".into());
        }
        action(&service).map_err(|e| e.to_string())
    }
}

fn reporter(app: &AppHandle) -> impl FnMut(usize, usize) + '_ {
    |step, total| {
        let _ = app.emit("progress", (step, total));
    }
}

fn file_name(path: PathBuf) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

#[tauri::command]
pub fn start(shared: State<Shared>) -> Value {
    json!({
        "demo": shared.demo,
        "version": env!("CARGO_PKG_VERSION"),
        "epsonTools": cfg!(windows),
        "webInside": cfg!(windows),
        "heavyPercent": HEAVY_PAD_PERCENT,
        "models": profile::ALL.iter().flat_map(|p| p.models).collect::<Vec<_>>(),
        "network": mesin::network::find().iter().map(|p| json!({ "name": p.name, "host": p.host })).collect::<Vec<_>>(),
        "webHost": hold(&shared.settings).get("WebPrinter"),
        "sheets": SHEETS.iter().map(|s| {
            let (width, height) = s.page.print_size();
            json!({
                "name": s.name, "caution": s.caution, "width": width, "height": height,
                "margin": s.page.margin_mm / s.page.width_mm,
            })
        }).collect::<Vec<_>>(),
    })
}

#[tauri::command(async)]
pub fn find_printers(shared: State<Shared>) -> Answer<Vec<Value>> {
    let _working = shared.begin()?;
    let found = if shared.demo {
        shared.simulated.iter().map(|(printer, _)| printer.clone()).collect()
    } else {
        usb::list_epson()
    };
    let list = found.iter().map(|p| json!({ "path": p.path, "model": p.model })).collect();
    *hold(&shared.printers) = found;
    *hold(&shared.service) = None;
    Ok(list)
}

#[tauri::command(async)]
pub fn read_printer(shared: State<Shared>, path: String) -> Answer<Value> {
    let model = hold(&shared.printers).iter().find(|p| p.path == path).and_then(|p| p.model.clone());
    let model = model.ok_or("Printer sedang dipakai program lain.")?;
    let simulated = shared.simulated.iter().find(|(p, _)| shared.demo && p.path == path).map(|(_, s)| s.clone());
    let open = Arc::new(move || match &simulated {
        Some(printer) => Ok(printer.connect()),
        None => UsbPort::open(&path).map(|port| Box::new(port) as Box<dyn BytePort>),
    });
    let service = Service::new(&model, open, &shared.folder).map_err(|e| e.to_string())?;
    *hold(&shared.service) = Some(service);
    shared.work(|service| Ok(describe(&shared, service, &service.read()?)))
}

fn describe(shared: &Shared, service: &Service, report: &Report) -> Value {
    let settings = hold(&shared.settings);
    let levels: Vec<Value> = cleaning::ALL
        .iter()
        .map(|level| {
            let known = settings.get(&duration_note(service, level.code)).and_then(|s| s.parse::<u64>().ok());
            json!({
                "code": level.code, "name": level.name, "description": level.description, "heavy": level.is_heavy,
                "seconds": known.filter(|s| *s > 0).unwrap_or_else(|| level.typical_seconds()), "measured": known.is_some(),
            })
        })
        .collect();
    json!({
        "model": service.model,
        "status": report.status.describe(),
        "padFull": report.status.error == Some(0x10),
        "percent": report.highest_percent(),
        "readAt": clock::now().hour_minute(),
        "counters": report.counters.iter().map(|r| json!({
            "name": r.counter.name, "value": r.value, "maximum": r.counter.maximum, "percent": r.percent(),
        })).collect::<Vec<_>>(),
        "inks": report.status.inks.iter().map(|ink| json!({
            "name": ink.name(), "color": ink.color, "level": ink.level,
        })).collect::<Vec<_>>(),
        "pages": report.status.total_pages,
        "scans": report.scans,
        "headPasses": report.head_passes,
        "firmware": report.firmware,
        "history": report.history.as_ref().map(|h| json!({
            "firstPrint": h.first_print.map(|d| d.describe()),
            "manual": h.manual_cleanings, "automatic": h.automatic_cleanings, "flushes": h.power_flushes,
            "errors": h.describe_errors(),
        })),
        "levels": if service.has_cleaning_levels() { levels } else { Vec::new() },
        "family": service.profile.family,
        "tried": profile::TRIED.contains(&service.model),
        "mechanics": service.has_adjustments(),
    })
}

fn duration_note(service: &Service, code: u8) -> String {
    format!("Durasi.{}.{}", service.model, code)
}

#[tauri::command(async)]
pub fn reset(app: AppHandle, shared: State<Shared>) -> Answer<String> {
    shared.work(|s| s.reset(&mut reporter(&app))).map(file_name)
}

#[tauri::command(async)]
pub fn backups(shared: State<Shared>) -> Answer<Vec<Value>> {
    let model = shared.service()?.model;
    let mut names: Vec<String> = fs::read_dir(&shared.folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(&format!("{model}_")) && name.ends_with(".txt"))
        .collect();
    names.sort_unstable_by(|a, b| b.cmp(a));
    Ok(names
        .into_iter()
        .take(50)
        .filter_map(|name| {
            let backup = Backup::load(&shared.folder.join(&name)).ok()?;
            let word = |low, high| Some(*backup.values.get(&low)? as u32 | (*backup.values.get(&high)? as u32) << 8);
            let counters = profile::find(model)?.0.counters;
            let highest = counters
                .iter()
                .filter_map(|c| Some(word(c.low, c.high)? as f64 * 100.0 / c.maximum as f64))
                .reduce(f64::max);
            Some(json!({ "name": name, "values": backup.values.len(), "percent": highest }))
        })
        .collect())
}

#[tauri::command(async)]
pub fn restore(app: AppHandle, shared: State<Shared>, name: String) -> Answer<String> {
    if name.contains(['/', '\\', ':']) {
        return Err("Nama cadangan tidak valid.".into());
    }
    let path = shared.folder.join(name);
    shared.work(|s| s.restore(&path, &mut reporter(&app))).map(file_name)
}

#[tauri::command(async)]
pub fn save_memory(app: AppHandle, shared: State<Shared>) -> Answer<String> {
    shared.work(|s| s.save_memory(&mut reporter(&app))).map(file_name)
}

#[tauri::command(async)]
pub fn adjustments(shared: State<Shared>) -> Answer<Vec<Value>> {
    let values = shared.work(|s| s.read_adjustments())?;
    Ok(Adjustment::all()
        .iter()
        .zip(values)
        .map(|(a, value)| {
            json!({ "group": a.group, "name": a.name, "description": a.description, "limit": a.limit, "value": value })
        })
        .collect())
}

#[tauri::command(async)]
pub fn write_adjustments(app: AppHandle, shared: State<Shared>, changes: BTreeMap<usize, i32>) -> Answer<String> {
    shared.work(|s| s.write_adjustments(&changes, &mut reporter(&app))).map(file_name)
}

#[tauri::command(async)]
pub fn paper_feed(shared: State<Shared>, sheets: usize) -> Answer<()> {
    shared.work(|s| s.test_paper_feed(sheets))
}

#[tauri::command(async)]
pub fn nozzle_check(shared: State<Shared>) -> Answer<()> {
    shared.work(|s| s.print_nozzle_check())
}

#[tauri::command(async)]
pub fn clean(shared: State<Shared>, code: u8) -> Answer<()> {
    let level = cleaning::ALL.iter().find(|l| l.code == code).ok_or("Tingkat pembersihan tidak dikenal.")?;
    let clock = Instant::now();
    shared.work(|s| {
        s.clean_head(level)?;
        let seconds = clock.elapsed().as_secs().max(1).to_string();
        hold(&shared.settings).set(&duration_note(s, code), &seconds);
        Ok(())
    })
}

/// The body holds the picture as rows of red, green, blue, alpha, already at the size of the sheet.
#[tauri::command(async)]
pub fn print_image(app: AppHandle, shared: State<Shared>, request: Request) -> Answer<()> {
    let number = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u8>().ok());
    let sheet = number("sheet").and_then(|i| SHEETS.get(i as usize)).ok_or("Ukuran kertas tidak dikenal.")?;
    let media = number("media").filter(|m| [0, 19].contains(m)).ok_or("Jenis kertas tidak dikenal.")?;
    let quality = number("quality").filter(|q| *q <= 2).ok_or("Kualitas cetak tidak dikenal.")?;
    let InvokeBody::Raw(pixels) = request.body() else { return Err("Gambar tidak terbaca.".into()) };
    let job = escpr::job(&escpr::Page { media, quality, ..sheet.page }, pixels).map_err(|e| e.to_string())?;
    shared.work(|s| s.print_escpr(&job, &mut reporter(&app)))
}

#[tauri::command(async)]
pub fn is_printing(shared: State<Shared>) -> bool {
    shared.service().is_ok_and(|s| shared.documents_waiting(s.model))
}

#[tauri::command(async)]
pub fn open_place(shared: State<Shared>, place: String) -> Answer<()> {
    match place.as_str() {
        "folder" => {
            fs::create_dir_all(&shared.folder).map_err(|e| format!("Folder cadangan tidak bisa dibuat: {e}"))?;
            system::open(&shared.folder.to_string_lossy())
        }
        "github" => system::open("https://github.com/AftahMazaya"),
        "epson" => system::open_epson_tools(&spool::usb_queue(shared.service()?.model).map_err(|e| e.to_string())?),
        _ => Err("Tujuan tidak dikenal.".into()),
    }
}

#[tauri::command(async)]
pub fn notify(title: String, text: String) {
    notice::show(&title, &text);
}
