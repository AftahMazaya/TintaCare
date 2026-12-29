//! The printer's own web pages. On Windows they open inside the application; elsewhere in the browser,
//! because only WebView2 lets a program check the self-made certificate of one printer.

use crate::commands::{hold, Shared};
use mesin::network::parse_host;
use serde::Deserialize;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, State};

const HOME: &str = "/PRESENTATION/HTML/TOP/INDEX.HTML";
const ADVANCED: &str = "/PRESENTATION/ADVANCED/COMMON/TOP";

#[derive(Default)]
pub struct Page {
    host: String,
    /// SHA-256 of the certificate that the user accepted for this host.
    pinned: Option<String>,
}

pub struct Web {
    page: Arc<Mutex<Page>>,
    #[cfg_attr(unix, allow(dead_code))]
    folder: PathBuf,
}

/// Where the page sits inside the window, in the same units as the page itself uses.
#[derive(Deserialize)]
#[cfg_attr(unix, allow(dead_code))]
pub struct Room {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Web {
    pub fn new(folder: PathBuf) -> Web {
        Web { page: Arc::default(), folder }
    }
}

fn pin_note(host: &str) -> String {
    format!("Sertifikat.{host}")
}

fn address(host: &str, path: &str) -> String {
    format!("https://{host}{path}")
}

#[tauri::command(async)]
pub fn web_open(app: AppHandle, web: State<Web>, shared: State<Shared>, host: String, room: Room) -> Result<String, String> {
    let host = parse_host(&host).ok_or("Alamatnya belum benar. Contoh: 192.168.1.20")?;
    if !answers(&host) {
        return Err(format!("{host} tidak menjawab. Pastikan printer menyala dan komputer ini memakai Wi-Fi yang sama."));
    }
    let pinned = hold(&shared.settings).get(&pin_note(&host)).map(str::to_string);
    hold(&shared.settings).set("WebPrinter", &host);
    *hold(&web.page) = Page { host: host.clone(), pinned };
    inside::open(&app, &web, &room, &address(&host, HOME))?;
    Ok(host)
}

/// The web engine waits far longer for a printer that is off, so this looks first.
fn answers(host: &str) -> bool {
    let found = (host, 443).to_socket_addrs();
    found.is_ok_and(|mut all| all.any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(5)).is_ok()))
}

#[tauri::command(async)]
pub fn web_go(app: AppHandle, web: State<Web>, to: String) -> Result<(), String> {
    let host = hold(&web.page).host.clone();
    match to.as_str() {
        "home" => inside::navigate(&app, &address(&host, HOME)),
        "advanced" => inside::navigate(&app, &address(&host, ADVANCED)),
        "back" | "reload" => inside::history(&app, &to),
        _ => Err("Halaman tidak dikenal.".into()),
    }
}

#[tauri::command(async)]
pub fn web_place(app: AppHandle, room: Option<Room>) -> Result<(), String> {
    inside::place(&app, room.as_ref())
}

/// Remembers the certificate that the user just accepted, then opens the page again.
#[tauri::command(async)]
pub fn web_trust(app: AppHandle, web: State<Web>, shared: State<Shared>, fingerprint: String) -> Result<(), String> {
    if fingerprint.len() != 64 || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Sidik sertifikat tidak valid.".into());
    }
    let host = {
        let mut page = hold(&web.page);
        page.pinned = Some(fingerprint.clone());
        page.host.clone()
    };
    hold(&shared.settings).set(&pin_note(&host), &fingerprint);
    inside::start(&app, &address(&host, HOME))
}

#[cfg(unix)]
mod inside {
    use super::*;
    use crate::system;

    pub fn open(_: &AppHandle, _: &Web, _: &Room, address: &str) -> Result<(), String> {
        system::open(address)
    }

    pub fn navigate(_: &AppHandle, address: &str) -> Result<(), String> {
        system::open(address)
    }

    pub fn start(app: &AppHandle, address: &str) -> Result<(), String> {
        navigate(app, address)
    }

    pub fn history(_: &AppHandle, _: &str) -> Result<(), String> {
        Ok(())
    }

    pub fn place(_: &AppHandle, _: Option<&Room>) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(windows)]
mod inside {
    use super::*;
    use base64::Engine;
    use mesin::webfile;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;
    use tauri::webview::{NewWindowResponse, PlatformWebview, WebviewBuilder};
    use tauri::{Emitter, LogicalPosition, LogicalSize, Manager, Url, Webview, WebviewUrl};
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{
        take_pwstr, ClearBrowsingDataCompletedHandler, ContentLoadingEventHandler, DOMContentLoadedEventHandler,
        NavigationCompletedEventHandler,
        ServerCertificateErrorDetectedEventHandler, WebResourceRequestedEventHandler,
        WebResourceResponseReceivedEventHandler, WebResourceResponseViewGetContentCompletedHandler,
    };
    use windows::core::{Interface, HSTRING, PWSTR};
    use windows::Win32::System::Com::IStream;
    use windows::Win32::UI::Shell::SHCreateMemStream;

    const LABEL: &str = "web";
    const MAX_FILES: usize = 200;
    const MAX_BYTES: usize = 1 << 20;
    const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

    /// Pictures and styles of the printer that is open now. They follow its certificate.
    struct Kept {
        root: PathBuf,
        owner: Option<String>,
        files: HashMap<String, Vec<u8>>,
    }

    impl Kept {
        fn turn_to(&mut self, page: &Page) {
            let owner = webfile::folder_of(page.pinned.as_deref()).map(str::to_string);
            if owner != self.owner {
                self.files = owner.as_ref().map(|o| load(&self.root.join(o))).unwrap_or_default();
                self.owner = owner;
            }
        }

        fn wants(&self, name: &str) -> bool {
            self.owner.is_some() && self.files.len() < MAX_FILES && !self.files.contains_key(name)
        }

        /// The answer may arrive after another printer was opened, so the owner is compared again.
        fn add(&mut self, owner: Option<String>, name: String, content: Vec<u8>) {
            if owner != self.owner || !self.wants(&name) {
                return;
            }
            let Some(folder) = owner.map(|o| self.root.join(o)) else { return };
            let _ = fs::create_dir_all(&folder);
            let _ = fs::write(folder.join(&name), &content);
            self.files.insert(name, content);
        }

        fn clear(&mut self) {
            if let Some(owner) = &self.owner {
                let _ = fs::remove_dir_all(self.root.join(owner));
            }
            self.files.clear();
        }
    }

    type Shelf = Arc<Mutex<Kept>>;
    fn text(error: impl std::fmt::Display) -> String {
        format!("Web printer tidak bisa dibuka: {error}")
    }

    fn webview(app: &AppHandle) -> Result<Webview, String> {
        app.get_webview(LABEL).ok_or_else(|| "Buka halaman printer dulu.".to_string())
    }

    pub fn open(app: &AppHandle, web: &Web, room: &Room, address: &str) -> Result<(), String> {
        if app.get_webview(LABEL).is_none() {
            create(app, web, room)?;
        }
        navigate(app, address)
    }

    pub fn navigate(app: &AppHandle, address: &str) -> Result<(), String> {
        webview(app)?.navigate(address.parse::<Url>().map_err(text)?).map_err(text)
    }

    /// Opens a printer whose certificate was just accepted, without anything the browser kept from before.
    pub fn start(app: &AppHandle, address: &str) -> Result<(), String> {
        let address = address.to_string();
        without_browser_cache(app, move |app| navigate(app, &address))
    }

    /// Reloading fetches every picture and style again, so a page that looks wrong can always be mended.
    pub fn history(app: &AppHandle, to: &str) -> Result<(), String> {
        if to == "back" {
            return webview(app)?.eval("history.back()").map_err(text);
        }
        if let Some(shelf) = app.try_state::<Shelf>() {
            hold(&shelf).clear();
        }
        without_browser_cache(app, |app| webview(app)?.eval("location.reload()").map_err(text))
    }

    fn without_browser_cache(
        app: &AppHandle,
        next: impl FnOnce(&AppHandle) -> Result<(), String> + Send + 'static,
    ) -> Result<(), String> {
        let app = app.clone();
        webview(&app)?
            .with_webview(move |platform| {
                let failed = app.clone();
                let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |_| {
                    if let Err(error) = next(&app) {
                        let _ = app.emit("web", json!({ "state": "failed", "text": error }));
                    }
                    Ok(())
                }));
                let clear = || unsafe {
                    let core = platform.controller().CoreWebView2()?.cast::<ICoreWebView2_13>()?;
                    let profile = core.Profile()?.cast::<ICoreWebView2Profile2>()?;
                    profile.ClearBrowsingData(COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE, &done)
                };
                if let Err(error) = clear() {
                    let _ = failed.emit("web", json!({ "state": "failed", "text": text(error) }));
                }
            })
            .map_err(text)
    }
    pub fn place(app: &AppHandle, room: Option<&Room>) -> Result<(), String> {
        let Ok(view) = webview(app) else { return Ok(()) };
        let Some(room) = room else { return view.hide().map_err(text) };
        view.set_position(LogicalPosition::new(room.x, room.y)).map_err(text)?;
        view.set_size(LogicalSize::new(room.width, room.height)).map_err(text)?;
        view.show().map_err(text)
    }

    fn create(app: &AppHandle, web: &Web, room: &Room) -> Result<(), String> {
        let window = app.get_window("utama").ok_or("Jendela tidak ditemukan.")?;
        let (page, handle) = (web.page.clone(), app.clone());
        let blank: Url = "about:blank".parse().map_err(text)?;
        let again = app.clone();
        let builder = WebviewBuilder::new(LABEL, WebviewUrl::External(blank))
            .on_navigation(move |url| {
                if url.scheme() == "about" {
                    return true;
                }
                let host = hold(&page).host.clone();
                let same = url.host_str().is_some_and(|h| h.eq_ignore_ascii_case(&host));
                if same && url.scheme() == "https" {
                    let _ = handle.emit("web", json!({ "state": "loading" }));
                    return true;
                }
                if same && url.scheme() == "http" {
                    // The printer links to plain addresses now and then; the same page exists encrypted.
                    let _ = navigate(&handle, &url.as_str().replacen("http:", "https:", 1));
                } else {
                    let _ = handle.emit("web", json!({ "state": "refused", "host": url.host_str() }));
                }
                false
            })
            .on_new_window(move |url, _| {
                let _ = navigate(&again, url.as_str());
                NewWindowResponse::Deny
            });
        let view = window
            .add_child(builder, LogicalPosition::new(room.x, room.y), LogicalSize::new(room.width, room.height))
            .map_err(text)?;
        view.hide().map_err(text)?;
        let (page, handle, folder) = (web.page.clone(), app.clone(), web.folder.clone());
        view.with_webview(move |platform| {
            if let Err(error) = unsafe { attach(platform, page, handle.clone(), folder) } {
                let _ = handle.emit("web", json!({ "state": "failed", "text": text(error) }));
            }
        })
        .map_err(text)
    }

    unsafe fn attach(
        platform: PlatformWebview,
        page: Arc<Mutex<Page>>,
        app: AppHandle,
        folder: PathBuf,
    ) -> windows::core::Result<()> {
        let core = platform.controller().CoreWebView2()?;
        let environment = platform.environment();
        let mut token = 0;

        // Only the accepted certificate of this one printer passes. Everything else is stopped.
        let (known, events) = (page.clone(), app.clone());
        core.cast::<ICoreWebView2_14>()?.add_ServerCertificateErrorDetected(
            &ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, arguments| {
                let Some(arguments) = arguments else { return Ok(()) };
                let mut pem = PWSTR::null();
                arguments.ServerCertificate()?.ToPemEncoding(&mut pem)?;
                let fingerprint = fingerprint(&take_pwstr(pem));
                let page = hold(&known);
                let accepted = fingerprint.is_some() && page.pinned == fingerprint;
                arguments.SetAction(if accepted {
                    COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW
                } else {
                    COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL
                })?;
                if !accepted {
                    let _ = events.emit(
                        "web",
                        json!({ "state": "certificate", "host": page.host, "fingerprint": fingerprint, "changed": page.pinned.is_some() }),
                    );
                }
                Ok(())
            })),
            &mut token,
        )?;

        let error_page = Arc::new(Mutex::new(false));
        let mark = error_page.clone();
        core.add_ContentLoading(
            &ContentLoadingEventHandler::create(Box::new(move |_, arguments| {
                if let Some(arguments) = arguments {
                    let mut is_error = Default::default();
                    arguments.IsErrorPage(&mut is_error)?;
                    *hold(&mark) = is_error.as_bool();
                }
                Ok(())
            })),
            &mut token,
        )?;

        let (events, mark) = (app.clone(), error_page.clone());
        core.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
            &DOMContentLoadedEventHandler::create(Box::new(move |sender, _| {
                if !*hold(&mark) && sender.is_some_and(|core| source(&core).starts_with("https:")) {
                    let _ = events.emit("web", json!({ "state": "shown" }));
                }
                Ok(())
            })),
            &mut token,
        )?;

        let events = app.clone();
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, arguments| {
                let Some(arguments) = arguments else { return Ok(()) };
                let (mut success, mut status) = (Default::default(), COREWEBVIEW2_WEB_ERROR_STATUS::default());
                arguments.IsSuccess(&mut success)?;
                arguments.WebErrorStatus(&mut status)?;
                // Both are our own doing: a refused certificate, and a page left for another one.
                let own = [
                    COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED,
                    COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED,
                    COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT,
                    COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID,
                ]
                .contains(&status);
                if !success.as_bool() && !own {
                    let _ = events.emit(
                        "web",
                        json!({ "state": "failed", "text": "Printer tidak menjawab. Pastikan printer menyala dan komputer ini memakai Wi-Fi yang sama." }),
                    );
                }
                Ok(())
            })),
            &mut token,
        )?;

        let shelf: Shelf = Arc::new(Mutex::new(Kept { root: folder, owner: None, files: HashMap::new() }));
        app.manage(shelf.clone());
        let (kept, open) = (shelf.clone(), page.clone());
        core.AddWebResourceRequestedFilter(
            &HSTRING::from("https://*/PRESENTATION/*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        )?;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, arguments| {
                let Some(arguments) = arguments else { return Ok(()) };
                let mut uri = PWSTR::null();
                arguments.Request()?.Uri(&mut uri)?;
                let page = hold(&open);
                let Some(name) = kept_name(&take_pwstr(uri), &page.host) else { return Ok(()) };
                let mut kept = hold(&kept);
                kept.turn_to(&page);
                let Some(content) = kept.files.get(&name) else { return Ok(()) };
                let stream = SHCreateMemStream(Some(content));
                let headers = format!("Content-Type: {}\r\nContent-Length: {}", webfile::type_of(&name), content.len());
                let answer = environment.CreateWebResourceResponse(
                    stream.as_ref(),
                    200,
                    &HSTRING::from("OK"),
                    &HSTRING::from(headers),
                )?;
                arguments.SetResponse(&answer)
            })),
            &mut token,
        )?;

        core.cast::<ICoreWebView2_2>()?.add_WebResourceResponseReceived(
            &WebResourceResponseReceivedEventHandler::create(Box::new(move |_, arguments| {
                let Some(arguments) = arguments else { return Ok(()) };
                let mut uri = PWSTR::null();
                arguments.Request()?.Uri(&mut uri)?;
                let (name, owner) = {
                    let page = hold(&page);
                    let Some(name) = kept_name(&take_pwstr(uri), &page.host) else { return Ok(()) };
                    let mut kept = hold(&shelf);
                    kept.turn_to(&page);
                    if !kept.wants(&name) {
                        return Ok(());
                    }
                    (name, kept.owner.clone())
                };
                let response = arguments.Response()?;
                let mut status = 0;
                response.StatusCode(&mut status)?;
                if status != 200 {
                    return Ok(());
                }
                let headers = response.Headers()?;
                let kind = header(&headers, "Content-Type");
                let packed = header(&headers, "Content-Encoding").is_some_and(|e| !e.eq_ignore_ascii_case("identity"));
                let expected = header(&headers, "Content-Length").and_then(|l| l.parse().ok());
                let shelf = shelf.clone();
                response.GetContent(&WebResourceResponseViewGetContentCompletedHandler::create(Box::new(
                    move |result, stream| {
                        result?;
                        let Some(content) = stream.and_then(|s| unsafe { read(&s) }) else { return Ok(()) };
                        if webfile::is_sound(kind.as_deref(), packed, expected, content.len()) {
                            hold(&shelf).add(owner, name, content);
                        }
                        Ok(())
                    },
                )))
            })),
            &mut token,
        )
    }

    unsafe fn header(headers: &ICoreWebView2HttpResponseHeaders, name: &str) -> Option<String> {
        let mut value = PWSTR::null();
        headers.GetHeader(&HSTRING::from(name), &mut value).ok()?;
        Some(take_pwstr(value)).filter(|v| !v.is_empty())
    }
    fn source(core: &ICoreWebView2) -> String {
        let mut uri = PWSTR::null();
        match unsafe { core.Source(&mut uri) } {
            Ok(()) => take_pwstr(uri),
            Err(_) => String::new(),
        }
    }

    /// The name under which a file is kept, or nothing when it must come from the printer.
    fn kept_name(address: &str, owner: &str) -> Option<String> {
        webfile::name_of(address.strip_prefix("https://")?.strip_prefix(owner)?)
    }

    fn load(folder: &Path) -> HashMap<String, Vec<u8>> {
        let fresh = |entry: &fs::DirEntry| {
            entry.metadata().is_ok_and(|m| {
                (1..=MAX_BYTES as u64).contains(&m.len())
                    && m.modified().is_ok_and(|t| t.elapsed().is_ok_and(|age| age < MAX_AGE))
            })
        };
        fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(fresh)
            .take(MAX_FILES)
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                (webfile::name_of(&format!("/{}", name.replace('-', "/")))? == name).then_some(())?;
                Some((name, fs::read(entry.path()).ok()?))
            })
            .collect()
    }

    unsafe fn read(stream: &IStream) -> Option<Vec<u8>> {
        let mut content = Vec::new();
        let mut part = [0u8; 16384];
        loop {
            let mut count = 0;
            stream.Read(part.as_mut_ptr().cast(), part.len() as u32, Some(&mut count)).ok().ok()?;
            if count == 0 {
                return Some(content);
            }
            content.extend_from_slice(&part[..count as usize]);
            if content.len() > MAX_BYTES {
                return None;
            }
        }
    }

    fn fingerprint(pem: &str) -> Option<String> {
        let body: String = pem.lines().filter(|l| !l.starts_with("-----")).flat_map(|l| l.trim().chars()).collect();
        let certificate = base64::engine::general_purpose::STANDARD.decode(body).ok()?;
        (!certificate.is_empty()).then(|| Sha256::digest(certificate).iter().map(|b| format!("{b:02X}")).collect())
    }
}
