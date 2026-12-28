//! Notifications in the style of the operating system.

/// Losing a notification must never stop the work, so failures are ignored.
pub fn show(title: &str, text: &str) {
    let mut notice = notify_rust::Notification::new();
    notice.summary(title).body(text);
    #[cfg(windows)]
    {
        register();
        notice.app_id(APP_ID);
    }
    #[cfg(target_os = "linux")]
    notice.appname("TintaCare").icon("tintacare");
    let _ = notice.show();
}

#[cfg(windows)]
const APP_ID: &str = "AftahMazaya.TintaCare";

/// Windows only shows a notification of a program whose name it knows. This is a note for the present
/// user, not an installation.
#[cfg(windows)]
fn register() {
    use windows::core::{w, HSTRING};
    use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    let key = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{APP_ID}"));
    let name: Vec<u16> = "TintaCare\0".encode_utf16().collect();
    unsafe {
        let _ = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &key,
            w!("DisplayName"),
            REG_SZ.0,
            Some(name.as_ptr().cast()),
            name.len() as u32 * 2,
        );
    }
}
