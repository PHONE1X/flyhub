//! FlyHub — a companion app for Flydigi controllers and the CD2 charging dock.
//!
//! Everything here is built on four things measured on the hardware: the pad's
//! `5A A5` command channel, its four rumble motors, the dock's lighting frame
//! format, and the dock's status report. The Python tools in
//! `~/WORKSPACE/projects/vader5-mode` and `~/WORKSPACE/projects/flydigi-dock`
//! are the reference these modules were ported from.

mod cli;
mod commands;
mod commands_extra;
mod engine;
mod hid;
mod input;
mod output;
mod service;
mod proto;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::Manager;

/// Fire one action through the platform output, for a live check.
pub fn output_open() -> Result<output::Output, String> {
    output::Output::open()
}

pub fn output_fire(out: &mut output::Output, key: &str) -> Result<(), String> {
    use proto::remap::Action;
    output::Sink::fire(out, &Action::Key { key: key.into() })
}

pub fn output_test(key: &str) -> Result<String, String> {
    use proto::remap::Action;
    let mut out = output::Output::open()?;
    output::Sink::fire(&mut out, &Action::Key { key: key.into() })?;
    Ok(format!("typed {key}"))
}

/// Put the pad back into plain XInput. Called from the signal handler.
pub fn restore_xinput_now() {
    proto::pad::stop_raw_data_now()
}

/// Parse one live report, for the CLI and the tests.
pub fn debug_parse(report: &[u8]) -> Option<proto::motion::Input> {
    proto::motion::parse(report)
}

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
        .plugin(tauri_plugin_store::Builder::new().build())
        .manage(commands_extra::ServiceState::default());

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
        commands_extra::motion_get,
        commands_extra::motion_set,
        commands_extra::motion_status,
        commands_extra::service_status,
        commands_extra::service_live,
        commands_extra::service_start,
        commands_extra::service_stop,
        commands_extra::remap_get,
        commands_extra::remap_set,
        commands_extra::remap_buttons,
        commands_extra::padled_get,
        commands_extra::padled_off,
        commands_extra::padled_solid,
        commands_extra::padled_rainbow,
        commands_extra::padled_write,
        commands_extra::profiles_read,
        commands_extra::profiles_summary,
        commands_extra::profile_write,
        commands_extra::profile_active,
        commands_extra::profile_apply,
        commands_extra::profile_keys,
        commands_extra::pad_sleep_get,
        commands_extra::pad_sleep_set,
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
        commands_extra::motion_get,
        commands_extra::motion_set,
        commands_extra::motion_status,
        commands_extra::service_status,
        commands_extra::service_live,
        commands_extra::service_start,
        commands_extra::service_stop,
        commands_extra::remap_get,
        commands_extra::remap_set,
        commands_extra::remap_buttons,
        commands_extra::padled_get,
        commands_extra::padled_off,
        commands_extra::padled_solid,
        commands_extra::padled_rainbow,
        commands_extra::padled_write,
        commands_extra::profiles_read,
        commands_extra::profiles_summary,
        commands_extra::profile_write,
        commands_extra::profile_active,
        commands_extra::profile_apply,
        commands_extra::profile_keys,
        commands_extra::pad_sleep_get,
        commands_extra::pad_sleep_set,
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
