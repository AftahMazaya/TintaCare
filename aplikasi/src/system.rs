//! Opening things outside the application.

#[cfg(windows)]
pub fn open(place: &str) -> Result<(), String> {
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let code = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(place), None, None, SW_SHOWNORMAL) };
    // Windows returns a number up to 32 when it fails.
    if code.0 as usize > 32 { Ok(()) } else { Err(format!("Tidak bisa membuka {place}.")) }
}

#[cfg(unix)]
pub fn open(place: &str) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let started = std::process::Command::new(program).arg(place).spawn();
    started.map(|_| ()).map_err(|_| format!("Tidak bisa membuka {place}."))
}

/// Epson's own settings window for the queue, which holds its maintenance tab.
#[cfg(windows)]
pub fn open_epson_tools(queue: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    if queue.contains('"') {
        return Err("Nama printer di Windows tidak bisa dipakai.".into());
    }
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    std::process::Command::new(format!(r"{root}\System32\rundll32.exe"))
        .raw_arg(format!("printui.dll,PrintUIEntry /e /n \"{queue}\""))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Alat Epson tidak bisa dibuka: {e}"))
}

#[cfg(unix)]
pub fn open_epson_tools(_queue: &str) -> Result<(), String> {
    Err("Alat Epson hanya tersedia di Windows.".into())
}
