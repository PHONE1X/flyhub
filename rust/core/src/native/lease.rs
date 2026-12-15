//! Only the child process (or an explicit recovery invocation) may mutate
//! the pad's mode. The same lock protects recovery, profile changes and hotkeys.
use super::{NativeGyroConfig, NativeStatus, PadHandle};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

type R<T> = Result<T, String>;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Intent {
    device: String,
    raw_maybe_on: bool,
    resume_service: bool,
}

fn path() -> R<PathBuf> {
    let path = crate::engine::daemon::user_settings_path();
    if !path.is_absolute() {
        return Err("invalid config path".into());
    }
    Ok(path.with_file_name("gyro-recovery-v1.json"))
}

fn read(p: &Path) -> R<Option<Intent>> {
    match std::fs::read(p) {
        Ok(b) => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|e| format!("invalid recovery file {p:?}: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{p:?}: {e}")),
    }
}

fn save(p: &Path, intent: Option<&Intent>) -> R<()> {
    if let Some(i) = intent {
        let tmp = p.with_extension(format!(
            "{}.{}.tmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let mut f = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        let bytes = serde_json::to_vec(i).map_err(|e| e.to_string())?;
        let result = f.write_all(&bytes).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = result.and_then(|_| std::fs::rename(&tmp, p)) {
            let _ = std::fs::remove_file(tmp);
            return Err(e.to_string());
        }
    } else {
        std::fs::remove_file(p).map_err(|e| e.to_string())?;
    }
    #[cfg(unix)]
    std::fs::File::open(p.parent().ok_or("no config dir")?)
        .and_then(|d| d.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn ctl(action: &str) -> R<String> {
    use std::process::{Command, Stdio};
    // No inherited lease pipe, no unbounded wait for a prompt. Only "show"
    // emits output, limited to two short, fixed systemd properties.
    let mut cmd = Command::new("systemctl");
    cmd.args(["--user", "--no-ask-password", "--no-pager", action]);
    if action == "show" {
        cmd.args(["-p", "LoadState", "-p", "ActiveState"]);
    }
    let mut child = cmd
        .arg("vader5-mode.service")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(if action == "show" {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .map_err(|e| format!("systemctl {action}: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => {
                if action != "show" {
                    return Ok(String::new());
                }
                let o = child.wait_with_output().map_err(|e| e.to_string())?;
                return Ok(String::from_utf8_lossy(&o.stdout).into_owned());
            }
            Ok(Some(s)) => return Err(format!("systemctl {action}: {s}")),
            Ok(None) if start.elapsed() < Duration::from_secs(3) => {
                std::thread::sleep(Duration::from_millis(25))
            }
            _ => {
                let _ = child.kill();
                // Do not wait on a stuck helper in the transaction.
                let _ = std::thread::Builder::new().spawn(move || child.wait());
                return Err(format!(
                    "timeout systemctl {action} (job may still be queued)"
                ));
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn service_active() -> R<bool> {
    let state = ctl("show")?;
    parse_state(&state)
}
#[cfg(any(test, target_os = "linux"))]
fn parse_state(s: &str) -> R<bool> {
    let has = |p: &str| s.lines().any(|line| line == p);
    if has("LoadState=loaded") && has("ActiveState=active") {
        Ok(true)
    } else if has("ActiveState=inactive") && (has("LoadState=loaded") || has("LoadState=not-found"))
    {
        Ok(false)
    } else {
        Err(format!("vader5-mode: ambiguous state {s:?}"))
    }
}
#[cfg(not(target_os = "linux"))]
fn service_active() -> R<bool> {
    Ok(false)
}

fn set_service(on: bool) -> R<()> {
    #[cfg(target_os = "linux")]
    {
        ctl(if on { "start" } else { "stop" })?;
        if service_active()? == on {
            return Ok(());
        }
    }
    let _ = on;
    Err("vader5-mode: transition not confirmed".into())
}

fn attempt(f: impl FnOnce() -> R<()>) -> R<()> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err("native worker panic".into()))
}

// Preserve independent debts: a missing pad must not skip the service restart,
// a failed restart must not turn a successful RAW_OFF into another RAW_ON.
fn settle(i: &mut Intent, off: impl FnOnce() -> R<()>, start: impl FnOnce() -> R<()>) -> R<()> {
    let mut errors = Vec::new();
    if i.raw_maybe_on {
        match attempt(off) {
            Ok(()) => i.raw_maybe_on = false,
            Err(e) => errors.push(format!("raw-off: {e}")),
        }
    }
    if i.resume_service {
        match attempt(start) {
            Ok(()) => i.resume_service = false,
            Err(e) => errors.push(format!("vader5-mode: {e}")),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

fn finish(p: &Path, mut i: Intent, off: impl FnOnce() -> R<()>) -> R<()> {
    let result = settle(&mut i, off, || set_service(true));
    let state = save(p, result.is_err().then_some(&i));
    combine(result, state)
}
fn combine(a: R<()>, b: R<()>) -> R<()> {
    match (a, b) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(e), Ok(())) => Err(e),
        (Ok(()), Err(e)) => Err(format!("recovery pending: {e}")),
        (Err(e), Err(r)) => Err(format!("{e}; recovery pending: {r}")),
    }
}
pub fn pending() -> R<bool> {
    Ok(read(&path()?)?.is_some())
}

fn acquire() -> R<std::fs::File> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match crate::proto::pad::legacy_led::transaction_lock() {
            Ok(lock) => return Ok(lock),
            Err(e) if e.starts_with("profile busy:") && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(40))
            }
            Err(e) => return Err(e),
        }
    }
}

/// Explicit opt-in for users upgrading from builds that left no intent.
/// Never called during startup or by ExecStopPost. Do not select or persist a profile.
pub fn reset_current() -> R<()> {
    let _owner = acquire()?;
    if pending()? {
        return Err("existing recovery intent: use --gyro-recover".into());
    }
    PadHandle::open_native()?.set_raw_data(false)
}

/// No mode command and no profile write. Not meaningful if another reader is active.
pub fn probe_current() -> R<usize> {
    let _owner = acquire()?;
    let pad = PadHandle::open_native()?;
    let mut count = 0usize;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        if pad.read_input(20)?.is_some_and(|r| r.has_motion) {
            count += 1
        }
    }
    Ok(count)
}

/// Read marker once as a fast no-op, then again *under lock*. Never change
/// hardware or start a service without intent; never open a family fallback.
pub fn recover(accept_new_path: bool) -> R<()> {
    let p = path()?;
    if read(&p)?.is_none() {
        return Ok(());
    }
    let _owner = acquire()?;
    let Some(i) = read(&p)? else { return Ok(()) };
    let expected = i.device.clone();
    finish(&p, i, || {
        let pad = PadHandle::open_native()?;
        if !accept_new_path && pad.path() != expected {
            return Err("different HID path; check identity before --gyro-recover-current".into());
        }
        pad.set_raw_data(false)
    })
}

/// No automatic startup reset. Check cancellation before every irreversible
/// boundary. If a driver write fails, we cannot assume the pad rejected it.
pub(super) fn own(
    config: Arc<Mutex<NativeGyroConfig>>,
    status: Arc<Mutex<NativeStatus>>,
    cancel: Arc<AtomicBool>,
) -> R<()> {
    let _owner = acquire()?;
    let p = path()?;
    if read(&p)?.is_some() {
        return Err("recovery pending: flyhub --gyro-recover".into());
    }
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    let pad = PadHandle::open_native()?;
    let mut i = Intent {
        device: pad.path(),
        raw_maybe_on: false,
        resume_service: service_active()?,
    };
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    save(&p, Some(&i))?;
    let result = attempt(|| {
        if i.resume_service {
            set_service(false)?;
        }
        if cancel.load(Ordering::Acquire) {
            return Ok(());
        }
        i.raw_maybe_on = true;
        save(&p, Some(&i))?;
        if cancel.load(Ordering::Acquire) {
            return Ok(());
        }
        pad.set_raw_data(true)?;
        super::stream(&pad, config, status, cancel)
    });
    let cleanup = finish(&p, i, || pad.set_raw_data(false));
    combine(result, cleanup)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn intent() -> Intent {
        Intent {
            device: "fake".into(),
            raw_maybe_on: true,
            resume_service: true,
        }
    }
    #[test]
    fn readback_no_guess() {
        assert_eq!(
            parse_state("LoadState=loaded\nActiveState=active\n"),
            Ok(true)
        );
        assert_eq!(
            parse_state("LoadState=not-found\nActiveState=inactive\n"),
            Ok(false)
        );
        for s in [
            "",
            "LoadState=loaded\nActiveState=deactivating",
            "LoadState=error\nActiveState=failed",
        ] {
            assert!(parse_state(s).is_err())
        }
    }
    #[test]
    fn two_failures_and_independent_retry() {
        let mut i = intent();
        assert!(settle(&mut i, || Err("device gone".into()), || Err("bus".into())).is_err());
        assert_eq!(i, intent());
        assert!(settle(&mut i, || panic!("mock HID"), || Ok(())).is_err());
        assert!(i.raw_maybe_on && !i.resume_service);
        settle(&mut i, || Ok(()), || panic!("must not start")).unwrap();
        assert!(!i.raw_maybe_on && !i.resume_service);
        let mut i = intent();
        assert!(settle(&mut i, || Ok(()), || Err("bus".into())).is_err());
        settle(&mut i, || panic!("must not touch HID"), || Ok(())).unwrap();
    }
    #[test]
    fn intent_survives_replace_and_corruption_fails_closed() {
        let p = std::env::temp_dir().join(format!("fh-lease-{}.json", std::process::id()));
        let mut i = intent();
        save(&p, Some(&i)).unwrap();
        assert_eq!(read(&p).unwrap(), Some(i.clone()));
        i.resume_service = false;
        save(&p, Some(&i)).unwrap();
        assert_eq!(read(&p).unwrap(), Some(i));
        std::fs::write(&p, b"{").unwrap();
        assert!(read(&p).is_err());
        save(&p, None).unwrap();
        assert_eq!(read(&p).unwrap(), None);
    }
}
