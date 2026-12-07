//! Tauri commands: what the interface can ask the backend to do.
//!
//! Everything returns `Result<T, String>` so the UI can show a real message
//! instead of a silent failure — the dock acknowledges almost nothing, so a
//! write is confirmed by reading it back.

use crate::proto::triggers::TriggerSettings;
use serde::Serialize;
use tauri::Emitter;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Serialize, Clone)]
pub struct DeviceInfo {
    pub path: String,
    pub product: String,
    pub product_id: u16,
    pub kind: String,
}

#[tauri::command]
pub fn devices() -> Result<Vec<DeviceInfo>, String> {
    let nodes = crate::hid::list_flydigi().map_err(err)?;
    Ok(nodes
        .into_iter()
        .map(|n| DeviceInfo {
            path: n.path,
            product: n.product,
            product_id: n.product_id,
            kind: match n.product_id >> 12 {
                2 => "pad".into(),
                6 => "dock".into(),
                _ => "other".into(),
            },
        })
        .collect())
}

// ---------------------------------------------------------------------------
// Dock
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn dock_info() -> Result<crate::proto::dock::DockInfo, String> {
    let dock = crate::proto::dock::DockHandle::open()?;
    dock.full_info()
}

#[tauri::command]
pub fn dock_set_switch(name: String, value: bool) -> Result<(), String> {
    let dock = crate::proto::dock::DockHandle::open()?;
    match name.as_str() {
        "power_display" => dock.set_power_display(value),
        "led_sync" => dock.set_led_sync(value),
        "sleep_when_charging" => dock.set_sleep_when_charging(value),
        "close_with_system" => dock.set_close_with_system(value),
        other => Err(format!("unknown dock switch {other}")),
    }
}

#[derive(Serialize)]
pub struct LightingState {
    pub config: crate::proto::dock::LedConfig,
    pub status: Option<crate::proto::dock::DockStatus>,
}

#[tauri::command]
pub fn dock_lighting() -> Result<LightingState, String> {
    let dock = crate::proto::dock::DockHandle::open()?;
    let config = dock.read_led()?;
    let status = dock.read_status().unwrap_or(None);
    Ok(LightingState { config, status })
}

/// Arguments for a generated effect, from the slider panel.
#[derive(serde::Deserialize)]
pub struct EffectArgs {
    pub mode: String,
    pub brightness: u8,
    pub period: u8,
    pub direction: u8,
    pub colours: Vec<(u8, u8, u8)>,
    /// Extra "no green sparks" floor applied after the gamma encode. 0 = off.
    #[serde(default)]
    pub spark_floor: u8,
}

#[tauri::command]
pub fn dock_apply_effect(args: EffectArgs, app: tauri::AppHandle) -> Result<usize, String> {
    let dock = crate::proto::dock::DockHandle::open()?;
    let mode = crate::proto::dock::mode_from_name(&args.mode)
        .ok_or_else(|| format!("unknown mode {}", args.mode))?;
    let mut frames = crate::proto::effects::generate(mode, &args.colours, args.direction)?;
    if args.spark_floor > 0 {
        crate::proto::effects::apply_spark_floor(&mut frames, args.spark_floor);
    }
    let (lo, hi) = crate::proto::dock::mode_period_range(mode);
    let _ = app.emit("dock-upload-start", ());
    let total = dock.write_led_config(
        mode,
        args.brightness.clamp(1, 100),
        args.period.clamp(lo, hi),
        args.direction,
        &args.colours,
        &frames,
        true,
    )?;
    let _ = app.emit("dock-upload-done", total);
    Ok(total)
}

#[tauri::command]
pub fn dock_close_light() -> Result<(), String> {
    let dock = crate::proto::dock::DockHandle::open()?;
    dock.write_led_config(
        crate::proto::dock::MODE_CLOSE,
        1,
        3,
        0,
        &[],
        &crate::proto::effects::close_frames(&[]),
        false,
    )?;
    Ok(())
}

/// Upload the cat animation. `encode=false` is deliberate: the frames are
/// gamma-encoded here, and a second pass would crush them.
#[tauri::command]
pub fn dock_show_cat(brightness: u8, period: u8) -> Result<usize, String> {
    let dock = crate::proto::dock::DockHandle::open()?;
    let raw = crate::proto::effects::cat_frames(crate::proto::effects::CAT_LOOP * 4);
    let frames = crate::proto::effects::encode_frames(&raw);
    let frames: Vec<_> = frames
        .into_iter()
        .map(|mut f| {
            // The cat is drawn on a dark grey floor for a reason: a pure-zero
            // band sparkles green when frames change. Keep it.
            for c in f.iter_mut() {
                if c.0 == 0 && c.1 == 0 && c.2 == 0 {
                    *c = (6, 6, 6);
                }
            }
            f
        })
        .collect();
    dock.write_led_config(
        crate::proto::dock::MODE_CUSTOM,
        brightness.clamp(1, 100),
        period.clamp(1, 10),
        0,
        &[],
        &frames,
        false,
    )
}

#[tauri::command]
pub fn dock_status() -> Result<Option<crate::proto::dock::DockStatus>, String> {
    let dock = crate::proto::dock::DockHandle::open()?;
    dock.read_status()
}

/// Digital clock on the dock: big digits from the host, because the dock has no
/// text of its own. Five columns per digit, 3x5 font, useful as a desk clock.
#[tauri::command]
pub fn dock_show_clock(hours: u8, minutes: u8, brightness: u8) -> Result<usize, String> {
    let dock = crate::proto::dock::DockHandle::open()?;
    let raw = crate::proto::effects::clock_frames(hours, minutes);
    let frames = crate::proto::effects::encode_frames(&raw);
    dock.write_led_config(
        crate::proto::dock::MODE_CUSTOM,
        brightness.clamp(1, 100),
        1,
        0,
        &[],
        &frames,
        false,
    )
}

// ---------------------------------------------------------------------------
// Pad
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn pad_status() -> Result<crate::proto::pad::PadStatus, String> {
    let pad = crate::proto::pad::PadHandle::open()?;
    pad.status()
}

#[tauri::command]
pub fn pad_assert_xinput() -> Result<(), String> {
    let pad = crate::proto::pad::PadHandle::open()?;
    pad.assert_xinput().map(|_| ())
}

#[tauri::command]
pub fn pad_rumble_test(grip_l: u8, grip_r: u8, trig_l: u8, trig_r: u8) -> Result<(), String> {
    let pad = crate::proto::pad::PadHandle::open()?;
    pad.rumble(grip_l, grip_r, trig_l, trig_r)?;
    std::thread::sleep(std::time::Duration::from_millis(500));
    pad.rumble(0, 0, 0, 0)
}

// ---------------------------------------------------------------------------
// Triggers
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn triggers_get() -> Result<TriggerSettings, String> {
    Ok(crate::engine::daemon::load_settings())
}

#[tauri::command]
pub fn triggers_set(settings: TriggerSettings, enabled: bool) -> Result<(), String> {
    crate::engine::daemon::apply_settings(settings, enabled)
}

#[derive(Serialize)]
pub struct TriggerStats {
    pub running: bool,
    pub stats: crate::engine::Stats,
    pub settings: TriggerSettings,
    pub enabled: bool,
    pub platform: String,
}

#[tauri::command]
pub fn triggers_stats() -> Result<TriggerStats, String> {
    crate::engine::daemon::stats()
}

#[cfg(windows)]
#[tauri::command]
pub fn windows_deps() -> Result<crate::engine::windows::WindowsDeps, String> {
    Ok(crate::engine::windows::check_deps())
}
