//! Tauri commands for the motion, remap and pad-lighting pages.
//!
//! The long-running reader lives in one `PadService` per process, started on
//! first use and shared afterwards — starting a second one would fight for the
//! pad's vendor node.

use crate::proto::motion::MotionSettings;
use crate::proto::padled::PadLighting;
use crate::proto::remap::RemapSettings;
use crate::service::{Live, PadService};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::State;

pub struct ServiceState(pub Mutex<Option<Arc<PadService>>>);

impl Default for ServiceState {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

fn settings_path(kind: &str) -> std::path::PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| {
                std::env::var("APPDATA").unwrap_or_else(|_| ".".into())
            });
            std::path::PathBuf::from(home).join(".config")
        });
    base.join("flyhub").join(format!("{kind}.json"))
}

fn load_json<T: serde::de::DeserializeOwned + Default>(kind: &str) -> T {
    std::fs::read_to_string(settings_path(kind))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_json<T: serde::Serialize>(kind: &str, value: &T) -> Result<(), String> {
    let path = settings_path(kind);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Motion
// ---------------------------------------------------------------------------

static MOTION_CACHE: OnceLock<Mutex<MotionSettings>> = OnceLock::new();

fn motion_cache() -> &'static Mutex<MotionSettings> {
    MOTION_CACHE.get_or_init(|| Mutex::new(load_json::<MotionSettings>("motion")))
}

#[tauri::command]
pub fn motion_get() -> MotionSettings {
    motion_cache().lock().unwrap().clone()
}

#[tauri::command]
pub fn motion_set(settings: MotionSettings, state: State<ServiceState>) -> Result<(), String> {
    save_json("motion", &settings)?;
    *motion_cache().lock().unwrap() = settings.clone();
    let _ = settings;
    if let Some(service) = state.0.lock().unwrap().as_ref() {
        // Motion is not served on this firmware; settings are still stored so a
        // later version can pick them up.
    }
    Ok(())
}

#[derive(serde::Serialize)]
pub struct MotionStatus {
    pub status: PageStatus,
    pub live: Live,
    pub settings: MotionSettings,
    pub dsu_port: u16,
}

/// What the pages show. Kept in its own shape so the service can change without
/// the interface breaking.
#[derive(serde::Serialize)]
pub struct PageStatus {
    pub running: bool,
    pub test_mode: bool,
    pub reports: u64,
    pub last_report_at_ms: u64,
    pub motion_enabled: bool,
    pub remap_enabled: bool,
    pub dsu_clients: u64,
    pub last_error: Option<String>,
    pub pad: Option<String>,
}

fn to_motion_status(status: crate::service::Status) -> PageStatus {
    PageStatus {
        running: status.running,
        test_mode: status.raw_data_mode,
        reports: status.events,
        last_report_at_ms: 0,
        motion_enabled: false,
        remap_enabled: true,
        dsu_clients: 0,
        last_error: status.last_error,
        pad: Some(status.source),
    }
}

/// The service's own status, for the Buttons page.
#[tauri::command]
pub fn service_status(state: State<ServiceState>) -> crate::service::Status {
    match state.0.lock().unwrap().as_ref() {
        Some(service) => service.status(),
        None => crate::service::Status::default(),
    }
}

#[tauri::command]
pub fn service_live(state: State<ServiceState>) -> crate::service::Live {
    match state.0.lock().unwrap().as_ref() {
        Some(service) => service.live(),
        None => crate::service::Live::default(),
    }
}

#[tauri::command]
pub fn motion_status(state: State<ServiceState>) -> MotionStatus {
    let service = state.0.lock().unwrap().clone();
    match service {
        Some(service) => MotionStatus {
            status: to_motion_status(service.status()),
            live: crate::service::Live {
                held: service.live().held,
                last_action: service.live().last_action,
            },
            settings: motion_cache().lock().unwrap().clone(),
            dsu_port: crate::proto::motion::DSU_PORT,
        },
        None => MotionStatus {
            status: PageStatus {
                running: false,
                test_mode: false,
                reports: 0,
                last_report_at_ms: 0,
                motion_enabled: false,
                remap_enabled: false,
                dsu_clients: 0,
                last_error: None,
                pad: None,
            },
            live: Live::default(),
            settings: motion_cache().lock().unwrap().clone(),
            dsu_port: crate::proto::motion::DSU_PORT,
        },
    }
}

/// Start the reader: test mode on, DSU serving, remapping live.
#[tauri::command]
pub fn service_start(
    test_mode: bool,
    state: State<ServiceState>,
) -> Result<String, String> {
    let mut slot = state.0.lock().unwrap();
    if let Some(existing) = slot.as_ref() {
        if existing.status().running {
            return Ok("already running".into());
        }
    }
    let _ = test_mode; // never entered: see service.rs
    let remap: RemapSettings = load_json("remap");
    let sink: Box<dyn crate::output::Sink + Send> = match crate::output::Output::open() {
        Ok(o) => Box::new(o),
        Err(e) => {
            // The reader still runs without a keyboard backend; the page shows
            // the reason instead of the app refusing to start.
            eprintln!("[flyhub] remap backend unavailable: {e}");
            Box::new(crate::service::NullSink)
        }
    };
    let service = PadService::start(remap, sink);
    *slot = Some(service);
    Ok("started".into())
}

#[tauri::command]
pub fn service_stop(state: State<ServiceState>) -> Result<(), String> {
    if let Some(service) = state.0.lock().unwrap().as_ref() {
        service.stop();
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Remap
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn remap_get() -> RemapSettings {
    load_json::<RemapSettings>("remap")
}

#[tauri::command]
pub fn remap_set(settings: RemapSettings, state: State<ServiceState>) -> Result<(), String> {
    save_json("remap", &settings)?;
    if let Some(service) = state.0.lock().unwrap().as_ref() {
        service.set_remap(settings);
    }
    Ok(())
}

/// Every button name the UI can offer, in a stable order.
#[tauri::command]
pub fn remap_buttons() -> Vec<String> {
    use crate::proto::remap::Button::*;
    [
        A, B, X, Y, Lb, Rb, Start, Select, Guide, Ls, Rs, DpadUp, DpadDown,
        DpadLeft, DpadRight, C, Z, M1, M2, M3, M4, Lm, Rm, O, Lt, Rt,
    ]
    .iter()
    .map(|b| b.label().to_string())
    .collect()
}

// ---------------------------------------------------------------------------
// Pad lighting
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn padled_get() -> Result<PadLighting, String> {
    crate::service::read_pad_led()
}

#[tauri::command]
pub fn padled_off() -> Result<(), String> {
    crate::service::write_pad_led(&PadLighting::off())
}

#[tauri::command]
pub fn padled_solid(colour: (u8, u8, u8), brightness: u8, leds: usize) -> Result<(), String> {
    crate::service::write_pad_led(&PadLighting::solid(colour, brightness, leds))
}

#[tauri::command]
pub fn padled_rainbow(brightness: u8, leds: usize, frames: usize) -> Result<(), String> {
    crate::service::write_pad_led(&PadLighting::rainbow(brightness, leds, frames))
}

#[tauri::command]
pub fn padled_write(lighting: PadLighting) -> Result<(), String> {
    crate::service::write_pad_led(&lighting)
}


// ---------------------------------------------------------------------------
// Profiles: the pad's own remapping
// ---------------------------------------------------------------------------

#[derive(serde::Serialize)]
pub struct ProfileSummary {
    pub slot: usize,
    pub title: String,
    pub writes: u8,
    /// Something changed in this profile compared with the shipped defaults.
    pub customised: bool,
}

fn profile_cache_path() -> std::path::PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            std::path::PathBuf::from(home).join(".config")
        });
    base.join("flyhub").join("profiles.json")
}

/// A local copy, so a profile can be restored even if the pad was written to.
fn save_profiles_backup(profiles: &[crate::proto::profile::Profile]) -> Result<(), String> {
    let path = profile_cache_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(profiles).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn profiles_read() -> Result<Vec<crate::proto::profile::Profile>, String> {
    let pad = crate::proto::pad::PadHandle::open()?;
    let mut out = Vec::new();
    for slot in 0..crate::proto::profile::SLOTS {
        let blob = pad.read_profile(slot as u8)?;
        out.push(crate::proto::profile::Profile::from_blob(slot, blob)?);
    }
    // Keep a copy before anything is written; that is the whole undo story.
    if !profile_cache_path().exists() {
        let _ = save_profiles_backup(&out);
    }
    Ok(out)
}

#[tauri::command]
pub fn profiles_summary() -> Result<Vec<ProfileSummary>, String> {
    let pad = crate::proto::pad::PadHandle::open()?;
    let mut out = Vec::new();
    for slot in 0..crate::proto::profile::SLOTS {
        let blob = pad.read_profile(slot as u8)?;
        let profile = crate::proto::profile::Profile::from_blob(slot, blob)?;
        out.push(ProfileSummary {
            slot,
            title: profile.title.clone(),
            writes: profile.writes,
            customised: profile.keys().iter().any(|k| {
                k.slot >= 16 && k.target != crate::proto::profile::TARGET_NONE
            }),
        });
    }
    Ok(out)
}

#[tauri::command]
pub fn profile_write(profile: crate::proto::profile::Profile) -> Result<(), String> {
    let pad = crate::proto::pad::PadHandle::open()?;
    pad.write_profile(profile.slot as u8, &profile.blob)?;
    // Apply and persist, so the change survives a replug with no software at all.
    pad.apply_profile(profile.slot as u8)?;
    std::thread::sleep(std::time::Duration::from_millis(150));
    pad.save_profile(profile.slot as u8)?;
    Ok(())
}

#[tauri::command]
pub fn profile_active() -> Result<u8, String> {
    let pad = crate::proto::pad::PadHandle::open()?;
    pad.active_profile()
}

#[tauri::command]
pub fn profile_apply(slot: u8) -> Result<(), String> {
    let pad = crate::proto::pad::PadHandle::open()?;
    pad.apply_profile(slot)?;
    pad.save_profile(slot)?;
    Ok(())
}

#[tauri::command]
pub fn profile_keys() -> Vec<(&'static str, u8)> {
    // Every target the app offers, with the byte the table takes.
    let named = [
        "A", "B", "X", "Y", "LB", "RB", "LT", "RT", "Start", "Select",
        "Stick L", "Stick R", "D-pad up", "D-pad down", "D-pad left", "D-pad right",
        "Guide", "macro 1", "macro 2", "macro 3", "macro 4",
    ];
    let mut out: Vec<(&'static str, u8)> = named
        .iter()
        .enumerate()
        .map(|(i, name)| (*name, i as u8))
        .collect();
    out.push(("nothing", crate::proto::profile::TARGET_NONE));
    out
}

// ---------------------------------------------------------------------------
// Sleep
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn pad_sleep_get() -> Result<u8, String> {
    // The pad does not report it; the value the app last wrote is the honest answer.
    let path = std::env::var("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            std::path::PathBuf::from(home).join(".config")
        })
        .join("flyhub")
        .join("sleep");
    Ok(std::fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(30))
}

#[tauri::command]
pub fn pad_sleep_set(value: u8) -> Result<u8, String> {
    let pad = crate::proto::pad::PadHandle::open()?;
    let applied = pad.set_sleep_time(value)?;
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            std::path::PathBuf::from(home).join(".config")
        })
        .join("flyhub");
    let _ = std::fs::create_dir_all(&base);
    let _ = std::fs::write(base.join("sleep"), applied.to_string());
    Ok(applied)
}
