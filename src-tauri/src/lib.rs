//! FlyHub — a companion app for Flydigi controllers and the CD2 charging dock.
//!
//! Everything here is built on four things measured on the hardware: the pad's
//! `5A A5` command channel, its four rumble motors, the dock's lighting frame
//! format, and the dock's status report. The Python tools in
//! `~/WORKSPACE/projects/vader5-mode` and `~/WORKSPACE/projects/flydigi-dock`
//! are the reference these modules were ported from.

mod cli;
mod commands;
mod engine;
mod hid;
mod proto;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::Manager;

/// Entry point for the service mode (`flyhub --engine`).
pub fn engine_entry() -> Result<(), String> {
    engine::daemon::run_service()
}

/// Entry point for the command line (`flyhub dock show`, ...).
pub fn cli_entry(args: &[String]) -> Result<(), String> {
    cli::run(args)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_store::Builder::new().build());

    #[cfg(not(windows))]
    {
        builder = builder.invoke_handler(tauri::generate_handler![
        commands::devices,
        commands::dock_info,
        commands::dock_set_switch,
        commands::dock_lighting,
        commands::dock_apply_effect,
        commands::dock_close_light,
        commands::dock_show_cat,
        commands::dock_show_clock,
        commands::dock_status,
        commands::pad_status,
        commands::pad_assert_xinput,
        commands::pad_rumble_test,
        commands::triggers_get,
        commands::triggers_set,
        commands::triggers_stats,
        engine::daemon::triggers_rumble_test,
        ]);
    }
    #[cfg(windows)]
    {
        builder = builder.invoke_handler(tauri::generate_handler![
        commands::devices,
        commands::dock_info,
        commands::dock_set_switch,
        commands::dock_lighting,
        commands::dock_apply_effect,
        commands::dock_close_light,
        commands::dock_show_cat,
        commands::dock_show_clock,
        commands::dock_status,
        commands::pad_status,
        commands::pad_assert_xinput,
        commands::pad_rumble_test,
        commands::triggers_get,
        commands::triggers_set,
        commands::triggers_stats,
        commands::windows_deps,
        engine::daemon::triggers_rumble_test,
        ]);
    }

    builder
        .setup(|app| {
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let show = MenuItem::with_id(app, "show", "Open FlyHub", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let _tray = TrayIconBuilder::new()
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "quit" => app.exit(0),
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    _ => {}
                })
                .build(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running FlyHub");
}
