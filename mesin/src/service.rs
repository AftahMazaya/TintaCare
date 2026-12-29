//! The complete actions offered by the application.

use crate::adjust::Adjustment;
use crate::backup::Backup;
use crate::cleaning::CleaningLevel;
use crate::clock::{self, Now};
use crate::control::{Control, Reading, Status, Values};
use crate::history::History;
use crate::profile::{self, Profile};
use crate::{BytePort, Done, Fail};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

pub type OpenPort = Arc<dyn Fn() -> Done<Box<dyn BytePort>> + Send + Sync>;
pub type Progress<'a> = &'a mut dyn FnMut(usize, usize);

const LEAVE_PACKET_MODE: &[u8] = b"\0\0\0\x1B\x01@EJL 1284.4\n@EJL     \n";
const RESET_PRINTER: &[u8] = b"\x1B@\x1B@";
pub(crate) const ENTER_REMOTE: &[u8] = b"\x1B(R\x08\0\0REMOTE1";
pub(crate) const EXIT_REMOTE: &[u8] = b"\x1B\0\0\0";

pub struct Report {
    pub status: Status,
    pub counters: Vec<Reading>,
    pub firmware: Option<String>,
    pub scans: Option<u32>,
    pub head_passes: Option<u32>,
    /// Absent when this model keeps its history elsewhere.
    pub history: Option<History>,
}

impl Report {
    pub fn highest_percent(&self) -> f64 {
        self.counters.iter().map(Reading::percent).fold(0.0, f64::max)
    }
}

#[derive(Clone)]
pub struct Service {
    pub model: &'static str,
    pub profile: &'static Profile,
    open_port: OpenPort,
    folder: PathBuf,
    /// Pause between two status checks while the printer cleans.
    pub status_interval: Duration,
}

impl Service {
    pub fn new(name: &str, open_port: OpenPort, folder: &Path) -> Done<Service> {
        let Some((profile, model)) = profile::find(name) else {
            return Fail::printer(format!("Model {name} belum didukung."));
        };
        Ok(Service { model, profile, open_port, folder: folder.to_path_buf(), status_interval: Duration::from_secs(1) })
    }

    pub fn read(&self) -> Done<Report> {
        let mut control = self.connect()?;
        let mut report = Report {
            status: control.status()?,
            counters: control.counters()?,
            firmware: None,
            scans: None,
            head_passes: None,
            history: None,
        };
        // These extras are optional: a model that refuses them still shows its waste counters.
        let _ = self.read_extras(&mut control, &mut report);
        Ok(report)
    }

    fn read_extras(&self, control: &mut Control, report: &mut Report) -> Done<()> {
        report.firmware = control.firmware()?;
        if self.profile.has_totals {
            report.head_passes = Some(control.number(profile::PASS_TOTAL_ADDRESS, 4)?);
            report.scans = Some(control.number(profile::SCAN_TOTAL_ADDRESS, 4)?);
        }
        if self.has_adjustments() {
            report.history = Some(History::read(control)?);
        }
        Ok(())
    }

    /// Backs up, resets and verifies. Returns the path of the backup.
    pub fn reset(&self, progress: Progress) -> Done<PathBuf> {
        let mut control = self.connect()?;
        require_idle(&mut control)?;
        self.change(&mut control, &self.profile.reset_values.iter().copied().collect(), progress)
    }

    pub fn restore(&self, path: &Path, progress: Progress) -> Done<PathBuf> {
        let backup = Backup::load(path)?;
        if !backup.model.eq_ignore_ascii_case(self.model) {
            return Fail::printer(format!("Cadangan ini milik {}, bukan {}.", backup.model, self.model));
        }
        let mut control = self.connect()?;
        if control.unit_id()? != backup.unit_id {
            return Fail::printer("Cadangan ini milik unit printer lain, jadi tidak dipulihkan.");
        }
        require_idle(&mut control)?;
        self.change(&mut control, &backup.values, progress)
    }

    pub fn has_cleaning_levels(&self) -> bool {
        self.profile.cleaning_models.contains(&self.model)
    }

    pub fn has_adjustments(&self) -> bool {
        self.profile.service_models.contains(&self.model)
    }

    /// The current value of every mechanical setting, in the order of `Adjustment::all`.
    pub fn read_adjustments(&self) -> Done<Vec<f64>> {
        self.require_adjustments()?;
        let mut control = self.connect()?;
        Adjustment::all().iter().map(|a| Ok(a.decode(control.read_byte(a.addresses[0])?))).collect()
    }

    /// Backs up, writes and verifies the settings given by their index. Returns the path of the backup.
    pub fn write_adjustments(&self, changes: &BTreeMap<usize, i32>, progress: Progress) -> Done<PathBuf> {
        self.require_adjustments()?;
        let mut target = Values::new();
        for (&index, &value) in changes {
            let Some(setting) = Adjustment::all().get(index) else {
                return Fail::printer("Penyetelan ini tidak dikenal.");
            };
            let raw = setting.encode(value)?;
            target.extend(setting.addresses.iter().map(|&a| (a, raw)));
        }
        let mut control = self.connect()?;
        require_idle(&mut control)?;
        self.change(&mut control, &target, progress)
    }

    /// Pulls blank sheets through the printer, with the same data as the adjustment program.
    pub fn test_paper_feed(&self, sheets: usize) -> Done<()> {
        self.require_adjustments()?;
        if !(1..=20).contains(&sheets) {
            return Fail::printer("Jumlah lembar harus antara 1 dan 20.");
        }
        let mut job = b"\x1B@".to_vec();
        for setting in [remote("SN", &[0]), remote("PP", &[0, 1, 1]), remote("MI", &[0, 1, 0, 0])] {
            job.extend([ENTER_REMOTE, &setting, EXIT_REMOTE].concat());
        }
        job.extend(b"\x1B(m\x01\0\x20");
        job.extend(b"\n\x0C".repeat(sheets));
        let mut control = self.connect()?;
        require_ready(&mut control)?;
        control.send_service_data(&job)
    }

    /// Copies the readable memory to a text file. Nothing is written to the printer.
    pub fn save_memory(&self, progress: Progress) -> Done<PathBuf> {
        let mut text = format!(
            "TintaCare salinan memori, hanya untuk dibaca\r\nModel={}\r\nNomor seri disamarkan dengan **\r\n",
            self.model
        );
        let serial = profile::SERIAL_ADDRESS..profile::SERIAL_ADDRESS + profile::SERIAL_LENGTH;
        let mut control = self.connect()?;
        require_idle(&mut control)?;
        for row in (0..profile::MEMORY_SIZE).step_by(16) {
            text += &format!("{row:04X}:");
            for address in row..row + 16 {
                if serial.contains(&address) {
                    text += " **";
                } else {
                    text += &format!(" {:02X}", control.read_byte(address)?);
                }
            }
            text += "\r\n";
            progress(row as usize + 16, profile::MEMORY_SIZE as usize);
        }
        drop(control);
        fs::create_dir_all(&self.folder)?;
        let path = self.folder.join(format!("Memori_{}_{}.txt", self.model, clock::now().stamp()));
        fs::write(&path, text)?;
        Ok(path)
    }

    /// Byte for byte the job that Epson's own L3250 driver sends for its nozzle check.
    pub fn print_nozzle_check(&self) -> Done<()> {
        require_idle(self.connect()?.as_mut())?;
        self.open_port_and_write(&nozzle_check_job(clock::now()))
    }

    /// Cleans the head and returns when the printer reports that it is ready again.
    pub fn clean_head(&self, level: &CleaningLevel) -> Done<()> {
        if !self.has_cleaning_levels() {
            return Fail::printer(format!("Tingkat pembersihan belum didukung untuk {}.", self.model));
        }
        let mut control = self.connect()?;
        require_ready(&mut control)?;
        control.start_cleaning(level)?;
        self.wait_until_cleaned(control, level.time_limit_seconds)
    }

    fn wait_until_cleaned(&self, control: Box<Control>, limit_seconds: u64) -> Done<()> {
        // Another program can break the conversation for a moment, for example Epson's status window.
        const START_SECONDS: u64 = 15;
        const ALLOWED_FAILURES: u32 = 5;
        let mut control = Some(control);
        let (mut started, mut failures) = (false, 0);
        let clock = Instant::now();
        while clock.elapsed().as_secs() < limit_seconds {
            sleep(self.status_interval);
            let answer = match control.as_mut() {
                Some(open) => open.status(),
                None => self.connect().and_then(|mut fresh| {
                    let status = fresh.status();
                    control = Some(fresh);
                    status
                }),
            };
            let status = match answer {
                Ok(status) => status,
                Err(_) => {
                    control = None;
                    failures += 1;
                    if failures <= ALLOWED_FAILURES {
                        continue;
                    }
                    // The command is already on its way, so the usual advice to switch off would do harm.
                    return Fail::printer(
                        "Perintah sudah dikirim, tapi status printer tidak terbaca. \
                         Jangan matikan printer, tunggu sampai lampunya berhenti berkedip.",
                    );
                }
            };
            failures = 0;
            if status.error.is_some() || status.state == Some(0) {
                return Fail::printer(format!("Pembersihan berhenti: {}.", status.describe()));
            }
            if status.state != Some(4) {
                started = true;
            } else if started {
                return Ok(());
            } else if clock.elapsed().as_secs() > START_SECONDS {
                return Fail::printer("Printer tidak mulai membersihkan head. Perintahnya mungkin tidak didukung firmware ini.");
            }
        }
        Fail::printer(
            "Printer masih bekerja lebih lama dari perkiraan. \
             Jangan matikan printer, tunggu sampai lampunya berhenti berkedip.",
        )
    }

    /// Sends a complete ESC/P-R job. It is written in pieces so a large page does not need one giant
    /// transfer, and refused when the printer is not ready so it never collides with other work.
    pub fn print_escpr(&self, job: &[u8], progress: Progress) -> Done<()> {
        require_ready(self.connect()?.as_mut())?;
        let mut port = (self.open_port)()?;
        let mut sent = 0;
        for part in job.chunks(64 * 1024) {
            port.write(part, 120_000).map_err(|_| {
                Fail::Printer(
                    "Printer berhenti menerima data di tengah halaman. Matikan printer, keluarkan kertasnya, lalu nyalakan lagi.".into(),
                )
            })?;
            sent += part.len();
            progress(sent, job.len());
        }
        Ok(())
    }

    fn connect(&self) -> Done<Box<Control>> {
        Ok(Box::new(Control::open((self.open_port)()?, self.profile)?))
    }

    fn open_port_and_write(&self, job: &[u8]) -> Done<()> {
        (self.open_port)()?.write(job, 10_000)
    }

    /// The only way to change the memory: back up what will change, write it, read it back.
    fn change(&self, control: &mut Control, target: &Values, progress: Progress) -> Done<PathBuf> {
        let backup = Backup {
            model: self.model.to_string(),
            unit_id: control.unit_id()?,
            values: control.values(target.keys().copied())?,
        };
        let path = backup.save(&self.folder)?;
        control.apply(self.model, target, &backup.values, progress)?;
        Ok(path)
    }

    fn require_adjustments(&self) -> Done<()> {
        if self.has_adjustments() {
            return Ok(());
        }
        Fail::printer(format!("Menu mekanik belum didukung untuk {}.", self.model))
    }
}

fn require_ready(control: &mut Control) -> Done<()> {
    let status = control.status()?;
    if status.is_ready() {
        return Ok(());
    }
    Fail::printer(format!("Printer belum siap ({}). Tidak ada perintah yang dikirim.", status.describe()))
}

fn require_idle(control: &mut Control) -> Done<()> {
    let status = control.status()?;
    if !status.is_busy() {
        return Ok(());
    }
    Fail::printer(format!("Printer masih bekerja ({}). Tunggu sampai selesai, lalu coba lagi.", status.describe()))
}

fn nozzle_check_job(now: Now) -> Vec<u8> {
    let [year_high, year_low] = now.year.to_be_bytes();
    let clock = [0, year_high, year_low, now.month, now.day, now.hour, now.minute, now.second];
    [
        LEAVE_PACKET_MODE,
        RESET_PRINTER,
        ENTER_REMOTE,
        &remote("TI", &clock),
        &remote("JS", &[0, 0, 0, 0]),
        &remote("NC", &[0, 0]),
        EXIT_REMOTE,
        b"\r\n\r\n",
        // VI prints the printer information below the pattern.
        ENTER_REMOTE,
        &remote("VI", &[0, 0]),
        &remote("LD", &[]),
        EXIT_REMOTE,
        // Without this form feed the sheet stays in the printer and it appears stuck.
        b"\x0C",
        RESET_PRINTER,
        ENTER_REMOTE,
        &remote("JE", &[0]),
        EXIT_REMOTE,
    ]
    .concat()
}

/// One REMOTE1 command: name, length (little-endian), data. The data starts with a zero byte.
pub(crate) fn remote(name: &str, data: &[u8]) -> Vec<u8> {
    [name.as_bytes(), &(data.len() as u16).to_le_bytes(), data].concat()
}
