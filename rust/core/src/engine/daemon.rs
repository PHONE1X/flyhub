//! Where the engine lives, per platform, and how the GUI talks to it.
//!
//! * Linux: a root service (`flyhub-engine`) owns tracefs and the pad socket.
//!   The GUI sends settings over a line-delimited JSON Unix socket and reads
//!   stats back. Nothing in the GUI needs root.
//! * Windows: the whole engine runs inside the app — ViGEm's callback and the
//!   pad handle are process-local, so there is no socket and no service.

use crate::engine::{Stats, Shared};
use crate::proto::triggers::TriggerSettings;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Settings { settings: TriggerSettings, enabled: bool },
    Stats,
    Ping,
    Rumble { grip_l: u8, grip_r: u8, trig_l: u8, trig_r: u8 },
    /// Pretend the game sent `level` for `ms`, through the current settings.
    Test { level: u8, ms: u32, pull: bool },
    /// Motor levels derived from the game's sound, sent ~100 times a second.
    Audio { strong: u8, weak: u8 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    Stats { stats: Stats, settings: TriggerSettings, enabled: bool },
    Ok { message: String },
    Error { message: String },
}

/// What a GUI shows about the engine.
#[derive(Debug, Clone, serde::Serialize)]
pub struct TriggerStats {
    pub running: bool,
    pub stats: crate::engine::Stats,
    pub settings: crate::proto::triggers::TriggerSettings,
    pub enabled: bool,
    pub platform: String,
}

/// The in-process engine, used on Windows and by the daemon itself.
pub fn local() -> Arc<Shared> {
    static LOCAL: std::sync::OnceLock<Arc<Shared>> = std::sync::OnceLock::new();
    LOCAL
        .get_or_init(|| {
            let shared = Shared::new(load_settings());
            start_platform_source(shared.clone());
            shared
        })
        .clone()
}

#[cfg(target_os = "linux")]
fn start_platform_source(_shared: Arc<Shared>) {
    // On Linux the GUI does not run the probe; the service does.
}

#[cfg(windows)]
fn start_platform_source(shared: Arc<Shared>) {
    let _ = crate::engine::windows::start(shared.clone());
    // The writer lives here too, since there is no service to host it.
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stats = shared.clone();
    std::thread::spawn(move || {
        let mut pad: Option<crate::proto::pad::PadHandle> = None;
        crate::engine::writer_loop(stats.clone(), stop, |bytes| {
            if pad.is_none() {
                pad = crate::proto::pad::PadHandle::open().ok();
                if let Some(p) = pad.as_ref() {
                    let _ = p.assert_xinput();
                }
            }
            match pad.as_ref() {
                Some(p) => p.write_frame(bytes),
                None => Err("pad not connected".into()),
            }
        });
    });
}

#[cfg(unix)]
pub fn socket_path() -> std::path::PathBuf {
    if let Ok(dir) = std::env::var("FLYHUB_RUNTIME") {
        return std::path::PathBuf::from(dir).join("engine.sock");
    }
    std::path::PathBuf::from("/run/flyhub/engine.sock")
}

/// Settings file. The daemon writes it on the daemon side so a settings change
/// survives a reboot even if the GUI never runs again.
pub fn settings_path() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("FLYHUB_SETTINGS") {
        return std::path::PathBuf::from(p);
    }
    if cfg!(unix) {
        std::path::PathBuf::from("/var/lib/flyhub/triggers.json")
    } else {
        let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        std::path::PathBuf::from(base).join("FlyHub").join("triggers.json")
    }
}

pub fn load_settings() -> TriggerSettings {
    // Prefer the user's own copy when the system one is unreadable (the GUI runs
    // unprivileged, /var/lib is root's).
    let candidates = [user_settings_path(), settings_path()];
    for path in candidates {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(s) = serde_json::from_str(&text) {
                return s;
            }
        }
    }
    TriggerSettings::default()
}

pub fn user_settings_path() -> std::path::PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            std::path::PathBuf::from(home).join(".config")
        });
    base.join("flyhub").join("triggers.json")
}

pub fn save_user_settings(s: &TriggerSettings) {
    let path = user_settings_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(path, text);
    }
}

pub fn apply_settings(settings: TriggerSettings, enabled: bool) -> Result<(), String> {
    save_user_settings(&settings);
    #[cfg(unix)]
    {
        match request(&Request::Settings { settings: settings.clone(), enabled }) {
            Ok(Reply::Ok { .. }) => Ok(()),
            Ok(Reply::Error { message }) => Err(message),
            Ok(Reply::Stats { .. }) => Ok(()),
            Err(e) => {
                // The service may not be installed; the settings are still saved
                // for when it is. Say so rather than pretending.
                Err(format!("saved, but the engine is not reachable: {e}"))
            }
        }
    }
    #[cfg(not(unix))]
    {
        let shared = local();
        *shared.settings.lock().unwrap() = settings;
        shared.enabled.store(enabled, Ordering::Relaxed);
        Ok(())
    }
}

pub fn stats() -> Result<TriggerStats, String> {
    #[cfg(unix)]
    {
        match request(&Request::Stats) {
            Ok(Reply::Stats { stats, settings, enabled }) => Ok(TriggerStats {
                running: true,
                stats,
                settings,
                enabled,
                platform: platform_name(),
            }),
            Ok(other) => Err(format!("unexpected reply: {other:?}")),
            Err(e) => {
                // Report the engine as down, with the settings the GUI knows, so
                // the page still renders and says what to start.
                Ok(TriggerStats {
                    running: false,
                    stats: Stats {
                        source: "engine service".into(),
                        last_error: Some(e),
                        ..Default::default()
                    },
                    settings: load_settings(),
                    enabled: true,
                    platform: platform_name(),
                })
            }
        }
    }
    #[cfg(not(unix))]
    {
        // Bind the Arc to a named local first: `local()` returns a temporary, and
        // locking through it in an expression that outlives the statement is what
        // the borrow checker rejects.
        let shared: std::sync::Arc<crate::engine::Shared> = local();
        let stats = shared.stats.lock().unwrap().clone();
        let settings = shared.settings.lock().unwrap().clone();
        let enabled = shared.enabled.load(Ordering::Relaxed);
        Ok(TriggerStats {
            running: true,
            stats,
            settings,
            enabled,
            platform: platform_name(),
        })
    }
}

fn platform_name() -> String {
    if cfg!(windows) {
        "Windows".into()
    } else {
        "Linux".into()
    }
}

// ---------------------------------------------------------------------------
// The daemon itself (Linux only)
// ---------------------------------------------------------------------------

#[cfg(unix)]
pub fn run_service() -> Result<(), String> {
    use std::io::{BufRead, BufReader, Write};
    use std::sync::atomic::AtomicBool;

    let path = socket_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{dir:?}: {e}"))?;
    }
    let _ = std::fs::remove_file(&path);

    let shared = Shared::new(load_settings());
    let stop = Arc::new(AtomicBool::new(false));

    let writer_shared = shared.clone();
    let writer_stop = stop.clone();
    std::thread::spawn(move || {
        let mut pad: Option<crate::proto::pad::PadHandle> = None;
        crate::engine::writer_loop(writer_shared.clone(), writer_stop, |bytes| {
            if pad.is_none() {
                // 300 ms, not an unbounded spin: the pad is asleep most of the
                // time this is called, and a busy loop here burned a whole core.
                match crate::proto::pad::PadHandle::open_wait(std::time::Duration::from_millis(300)) {
                    Ok(p) => {
                        // Keep-XInput on every attach: a pad that woke up in
                        // another mode is put right without a service restart.
                        writer_shared.stats.lock().unwrap().last_error =
                            Some(format!("pad {}", p.path()));
                        pad = Some(p);
                    }
                    Err(e) => return Err(e),
                }
            }
            match pad.as_ref() {
                Some(p) => p.write_frame(bytes).map_err(|e| {
                    pad = None;
                    e
                }),
                None => Err("pad not connected".into()),
            }
        });
    });

    #[cfg(target_os = "linux")]
    crate::engine::linux::start(shared.clone());

    let listener = std::os::unix::net::UnixListener::bind(&path)
        .map_err(|e| format!("bind {path:?}: {e}"))?;
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666));
    eprintln!("[flyhub-engine] ready on {}", path.display());

    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let shared = shared.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(match stream.try_clone() {
                Ok(s) => s,
                Err(_) => return,
            });
            let mut out = stream;
            for line in reader.lines() {
                let Ok(line) = line else { return };
                let reply = match serde_json::from_str::<Request>(&line) {
                    Ok(Request::Ping) => Reply::Ok { message: "pong".into() },
                    Ok(Request::Settings { settings, enabled }) => {
                        *shared.settings.lock().unwrap() = settings.clone();
                        shared.enabled.store(enabled, Ordering::Relaxed);
                        // The service also persists, so the settings outlive a
                        // UI that never runs again.
                        let path = settings_path();
                        if let Some(dir) = path.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        if let Ok(text) = serde_json::to_string_pretty(&settings) {
                            let _ = std::fs::write(path, text);
                        }
                        Reply::Ok { message: "settings applied".into() }
                    }
                    Ok(Request::Stats) => Reply::Stats {
                        stats: {
                            let mut st = shared.stats.lock().unwrap().clone();
                            st.pos = *shared.pos.lock().unwrap();
                            st
                        },
                        settings: shared.settings.lock().unwrap().clone(),
                        enabled: shared.enabled.load(Ordering::Relaxed),
                    },
                    Ok(Request::Audio { strong, weak }) => {
                        *shared.audio.lock().unwrap() = (strong, weak, std::time::Instant::now());
                        Reply::Ok { message: String::new() }
                    }
                    Ok(Request::Test { level, ms, pull }) => {
                        *shared.test_start.lock().unwrap() = std::time::Instant::now();
                        *shared.test.lock().unwrap() = Some((
                            std::time::Instant::now() + std::time::Duration::from_millis(ms as u64),
                            level,
                            pull,
                        ));
                        Reply::Ok { message: "test running".into() }
                    }
                    Ok(Request::Rumble { grip_l, grip_r, trig_l, trig_r }) => {
                        match crate::proto::pad::PadHandle::open() {
                            Ok(p) => {
                                let r = p.rumble(grip_l, grip_r, trig_l, trig_r);
                                std::thread::sleep(std::time::Duration::from_millis(600));
                                let _ = p.rumble(0, 0, 0, 0);
                                match r {
                                    Ok(()) => Reply::Ok { message: "rumble sent".into() },
                                    Err(e) => Reply::Error { message: e },
                                }
                            }
                            Err(e) => Reply::Error { message: e },
                        }
                    }
                    Err(e) => Reply::Error { message: e.to_string() },
                };
                if writeln!(out, "{}", serde_json::to_string(&reply).unwrap()).is_err() {
                    return;
                }
            }
        });
    }
    Ok(())
}

#[cfg(not(unix))]
pub fn run_service() -> Result<(), String> {
    Err("the engine service is a Linux thing; Windows runs it in-process".into())
}

#[cfg(unix)]
pub fn request(req: &Request) -> Result<Reply, String> {
    use std::io::{BufRead, BufReader, Write};
    let mut stream = std::os::unix::net::UnixStream::connect(socket_path())
        .map_err(|e| format!("engine not running ({e})"))?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(3)))
        .ok();
    let line = serde_json::to_string(req).map_err(|e| e.to_string())?;
    writeln!(stream, "{line}").map_err(|e| e.to_string())?;
    let mut out = String::new();
    BufReader::new(stream)
        .read_line(&mut out)
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&out).map_err(|e| format!("bad reply: {e}"))
}

pub fn triggers_rumble_test(grip_l: u8, grip_r: u8, trig_l: u8, trig_r: u8) -> Result<String, String> {
    #[cfg(unix)]
    {
        match request(&Request::Rumble { grip_l, grip_r, trig_l, trig_r })? {
            Reply::Ok { message } => Ok(message),
            Reply::Error { message } => Err(message),
            Reply::Stats { .. } => Ok(String::new()),
        }
    }
    #[cfg(not(unix))]
    {
        let pad = crate::proto::pad::PadHandle::open()?;
        pad.rumble(grip_l, grip_r, trig_l, trig_r)?;
        std::thread::sleep(std::time::Duration::from_millis(600));
        pad.rumble(0, 0, 0, 0)?;
        Ok("rumble sent".into())
    }
}

/// Run a test through the engine: the game is pretended to send `level` for
/// `ms`, optionally with both triggers held fully down.
pub fn test(level: u8, ms: u32, pull: bool) -> Result<(), String> {
    #[cfg(unix)]
    {
        match request(&Request::Test { level, ms, pull })? {
            Reply::Error { message } => Err(message),
            _ => Ok(()),
        }
    }
    #[cfg(not(unix))]
    {
        let shared = local();
        *shared.test.lock().unwrap() = Some((
            std::time::Instant::now() + std::time::Duration::from_millis(ms as u64),
            level,
            pull,
        ));
        Ok(())
    }
}
