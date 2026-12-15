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
                pad = crate::proto::pad::PadHandle::open_wait(std::time::Duration::from_millis(300)).ok();
            }
            let result = pad.as_ref().ok_or_else(|| "pad not connected".to_string())
                .and_then(|p| p.write_frame(bytes));
            if result.is_err() { pad = None; }
            result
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
        let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("AppData/Roaming")));
        base.map(|p| p.join("FlyHub/triggers.json")).unwrap_or_default()
    }
}

fn legacy_path() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    dir.is_absolute().then(|| dir.join("flyhub/triggers.json"))
}

pub fn user_settings_path() -> std::path::PathBuf {
    if cfg!(windows) { settings_path() } else { legacy_path().unwrap_or_default() }
}

fn read_one(path: &std::path::Path) -> Result<Option<TriggerSettings>, String> {
    if !path.is_absolute() { return Err(format!("invalid trigger path: {path:?}")); }
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<TriggerSettings>(&bytes).map(Some)
            .map_err(|e| format!("{path:?}: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{path:?}: {e}")),
    }
}

pub fn try_load_user() -> Result<TriggerSettings, String> {
    if let Some(s) = read_one(&user_settings_path())? { return Ok(s); }
    #[cfg(unix)]
    if let Some(s) = read_one(&settings_path())? { return Ok(s); }
    #[cfg(windows)]
    if std::env::var_os("FLYHUB_SETTINGS").is_none() {
        if let Some(old) = legacy_path() {
            if let Some(s) = read_one(&old)? { return Ok(s); }
        }
    }
    Ok(TriggerSettings::default())
}

pub fn load_settings() -> TriggerSettings {
    try_load_user().unwrap_or_else(|e| {
        eprintln!("trigger settings: {e}");
        TriggerSettings::default()
    })
}

fn commit(path: &std::path::Path, value: &TriggerSettings) -> Result<(), String> {
    use std::io::Write;
    use std::sync::atomic::AtomicU64;
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if !path.is_absolute() { return Err(format!("invalid trigger path: {path:?}")); }
    let dir = path.parent().ok_or("missing settings directory")?;
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{dir:?}: {e}"))?;
    let tmp = dir.join(format!(".trigger-{}-{}-{}.tmp", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos(),
        SEQ.fetch_add(1, Ordering::Relaxed)));
    let mut f = std::fs::OpenOptions::new().create_new(true).write(true).open(&tmp)
        .map_err(|e| format!("{tmp:?}: {e}"))?;
    let r = f.write_all(&bytes).and_then(|_| f.sync_all());
    drop(f);
    if let Err(e) = r.and_then(|_| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{path:?}: {e}"));
    }
    #[cfg(unix)]
    std::fs::File::open(dir).and_then(|d| d.sync_all()).map_err(|e| format!("{dir:?}: {e}"))?;
    Ok(())
}

pub fn save_user_settings(s: &TriggerSettings) -> Result<(), String> {
    commit(&user_settings_path(), s)
}

pub fn apply_settings(mut settings: TriggerSettings, enabled: bool) -> Result<(), String> {
    static APPLY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = APPLY.lock().map_err(|e| e.to_string())?;
    settings.enabled = enabled;
    save_user_settings(&settings)?;
    #[cfg(unix)]
    {
        match request(&Request::Settings { settings, enabled }) {
            Ok(Reply::Ok { .. }) => Ok(()),
            Ok(Reply::Error { message }) => Err(format!("local only: {message}")),
            Ok(_) => Err("local only: unexpected reply".into()),
            Err(e) => Err(format!("local only: {e}")),
        }
    }
    #[cfg(not(unix))]
    {
        let shared = local();
        *shared.settings.lock().map_err(|e| e.to_string())? = settings;
        shared.enabled.store(enabled, Ordering::Relaxed);
        Ok(())
    }
}

#[cfg(test)]
mod persistence {
    use super::*;
    #[test]
    fn replace_roundtrip_and_reject_bad_json() {
        let d = std::env::temp_dir().join(format!("flyhub-check-{}-{:?}",std::process::id(),std::thread::current().id()));
        std::fs::create_dir(&d).unwrap();
        let p = d.join("settings.json");
        assert!(read_one(&p).unwrap().is_none());
        for v in [false,true] {
            let s = TriggerSettings {enabled: true, auto:true, only_pressed:v, ..Default::default()};
            commit(&p,&s).unwrap();
            let r = read_one(&p).unwrap().unwrap();
            assert!(r.enabled && r.auto && r.only_pressed==v);
        }
        std::fs::write(&p,b"{").unwrap();
        assert!(read_one(&p).is_err());
        assert!(commit(&d,&TriggerSettings::default()).is_err());
        std::fs::remove_file(p).unwrap();
        std::fs::remove_dir(d).unwrap();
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
        let mut stats = shared.stats.lock().unwrap().clone();
        stats.pos = *shared.pos.lock().unwrap();
        stats.triggers_ok = shared.triggers_ok.load(Ordering::Relaxed);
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
fn persist_received(shared: &Shared, path: &std::path::Path, mut settings: TriggerSettings, enabled: bool) -> Reply {
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    settings.enabled = enabled;
    if let Err(message) = commit(path, &settings) { return Reply::Error { message }; }
    let mut slot = shared.settings.lock().unwrap_or_else(|e| e.into_inner());
    *slot = settings;
    shared.enabled.store(enabled, Ordering::Relaxed);
    Reply::Ok { message: "settings applied".into() }
}

#[cfg(all(unix,test))]
#[test]
fn four_settings_wire_commit_load_and_reject_failed_commit() {
    let dir = std::env::temp_dir().join(format!("fh-daemon-{}-{:?}",std::process::id(),std::thread::current().id()));
    std::fs::create_dir(&dir).unwrap();
    let path=dir.join("engine.json");
    let shared=Shared::new(TriggerSettings::default());
    for (enabled,auto,only_pressed) in [(true,true,true),(false,false,false),(true,false,false),(true,true,false)] {
        let expected=TriggerSettings{enabled,auto,only_pressed,..Default::default()};
        let wire=serde_json::to_string(&Request::Settings{settings:expected.clone(),enabled}).unwrap();
        let Request::Settings{settings,enabled}=serde_json::from_str(&wire).unwrap() else {panic!()};
        assert!(matches!(persist_received(&shared,&path,settings,enabled),Reply::Ok{..}));
        assert_eq!(read_one(&path).unwrap().unwrap(),expected);
        assert_eq!(shared.enabled.load(Ordering::Relaxed),enabled);
        assert_eq!(*shared.settings.lock().unwrap(),expected);
        let invalid=TriggerSettings{enabled:!enabled,..Default::default()};
        assert!(matches!(persist_received(&shared,&dir,invalid,!enabled),Reply::Error{..}));
        assert_eq!(*shared.settings.lock().unwrap(),expected);
    }
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[cfg(unix)]
pub fn run_service() -> Result<(), String> {
    use std::io::{BufRead, BufReader, Write};
    use std::sync::atomic::AtomicBool;

    let path = socket_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{dir:?}: {e}"))?;
    }
    let _ = std::fs::remove_file(&path);

    let shared = Shared::new(read_one(&settings_path())?.unwrap_or_default());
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
                        // Reopen only. Do not send a vendor mode switch.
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
        use std::sync::atomic::AtomicUsize;
        static CLIENTS: AtomicUsize = AtomicUsize::new(0);
        struct Permit;
        impl Drop for Permit {
            fn drop(&mut self) { CLIENTS.fetch_sub(1, Ordering::Relaxed); }
        }
        if CLIENTS.fetch_update(Ordering::Relaxed, Ordering::Relaxed,
            |n| (n < 32).then_some(n + 1)).is_err() { continue; }
        let permit = Permit;
        let shared = shared.clone();
        let _ = std::thread::Builder::new().name("engine-client".into()).spawn(move || {
            use std::io::Read;
            let _permit = permit;
            let timeout = Some(std::time::Duration::from_secs(5));
            if stream.set_read_timeout(timeout).is_err() || stream.set_write_timeout(timeout).is_err() { return; }
            let mut reader = BufReader::new(match stream.try_clone() {
                Ok(s) => s,
                Err(_) => return,
            });
            let mut out = stream;
            loop {
                let mut line = String::new();
                if reader.by_ref().take(16384).read_line(&mut line).is_err() || !line.ends_with('\n') { return; }
                let reply = match serde_json::from_str::<Request>(&line) {
                    Ok(Request::Ping) => Reply::Ok { message: "pong".into() },
                    Ok(Request::Settings { settings, enabled }) =>
                        persist_received(&shared, &settings_path(), settings, enabled),
                    Ok(Request::Stats) => Reply::Stats {
                        stats: {
                            let mut st = shared.stats.lock().unwrap().clone();
                            st.pos = *shared.pos.lock().unwrap();
                            st.triggers_ok = shared.triggers_ok.load(Ordering::Relaxed);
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
        .map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(std::time::Duration::from_secs(3))).map_err(|e| e.to_string())?;
    let line = serde_json::to_string(req).map_err(|e| e.to_string())?;
    writeln!(stream, "{line}").map_err(|e| e.to_string())?;
    let mut out = String::new();
    use std::io::Read;
    BufReader::new(stream).take(65_536)
        .read_line(&mut out)
        .map_err(|e| e.to_string())?;
    if !out.ends_with('\n') {return Err("incomplete or oversized engine reply".into());}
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
        let started=std::time::Instant::now();
        *shared.test_start.lock().unwrap()=started;
        *shared.test.lock().unwrap() = Some((
            started + std::time::Duration::from_millis(ms as u64),
            level,
            pull,
        ));
        Ok(())
    }
}
