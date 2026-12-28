#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod notice;
mod system;
mod web;

use commands::Shared;
use std::fs::{self, File};
use std::sync::atomic::Ordering;
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

fn main() {
    let demo = std::env::args().any(|a| a.eq_ignore_ascii_case("--demo"));
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::start,
            commands::find_printers,
            commands::read_printer,
            commands::reset,
            commands::backups,
            commands::restore,
            commands::save_memory,
            commands::adjustments,
            commands::write_adjustments,
            commands::paper_feed,
            commands::nozzle_check,
            commands::clean,
            commands::print_image,
            commands::is_printing,
            commands::open_place,
            commands::notify,
            web::web_open,
            web::web_go,
            web::web_place,
            web::web_trust,
        ])
        .setup(move |app| {
            let data = app.path().app_local_data_dir()?;
            fs::create_dir_all(&data)?;
            // Two programs talking to one printer would disturb each other. The demo has no printer.
            let lock = File::create(data.join(if demo { "demo.lock" } else { "printer.lock" }))?;
            if lock.try_lock().is_err() {
                notice::show("TintaCare sudah terbuka", "Pakai jendela yang sudah ada.");
                std::process::exit(0);
            }
            app.manage(lock);
            app.manage(Shared::new(demo, app.path().document_dir()?.join("TintaCare")));
            app.manage(web::Web::new(data.join("web")));
            WebviewWindowBuilder::new(app, "utama", WebviewUrl::App("index.html".into()))
                .title(if demo { "TintaCare (demo)" } else { "TintaCare" })
                .inner_size(1040.0, 780.0)
                .min_inner_size(420.0, 480.0)
                .center()
                .build()?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<Shared>().working.load(Ordering::SeqCst) {
                    api.prevent_close();
                    let _ = window.emit("closing", ());
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("TintaCare tidak bisa dijalankan");
}
