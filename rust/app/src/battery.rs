//! Battery watch: a record of the pad's charge over time, and a warning when it
//! gets low.
//!
//! The pad reports five steps, not a fuel gauge, so everything here is honest
//! about being coarse: 1/5 means "about 20%", and the red blink that starts at
//! that point is drawn by the firmware, not by this app.
//!
//! A file is used because the watcher is a separate process: the keeper has to
//! outlive the window, and the window has to be able to show what the watcher
//! last saw even when the pad is asleep and cannot be asked.

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Record {
    /// Steps 0..5, as the pad counts them.
    pub level: u8,
    pub percent: u8,
    pub charging: bool,
    /// Unix seconds when this was read.
    pub at: u64,
    pub firmware: String,
}

fn path() -> std::path::PathBuf {
    crate::config_dir().join("battery.json")
}

pub fn load() -> Option<Record> {
    let text = std::fs::read_to_string(path()).ok()?;
    serde_json::from_str(&text).ok()
}

fn store(r: &Record) {
    let _ = crate::save_json("battery.json", r);
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Desktop notification. Best effort: a missing notifier is not an error.
fn notify(title: &str, body: &str) {
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("notify-send")
            .arg("-a").arg("FlyHub")
            .arg("-i").arg("input-gaming")
            .arg(title)
            .arg(body)
            .status();
    }
    #[cfg(windows)]
    {
        // A balloon through PowerShell keeps this dependency-free. The app has
        // its own window, so this is only for when it is minimised.
        let ps = format!(
            "[reflection.assembly]::LoadWithPartialName('System.Windows.Forms')|Out-Null;\
             $n=New-Object System.Windows.Forms.NotifyIcon;\
             $n.Icon=[System.Drawing.SystemIcons]::Information;\
             $n.Visible=$true;\
             $n.ShowBalloonTip(5000,'{}','{}','Info')",
            title.replace('\'', ""),
            body.replace('\'', "")
        );
        let _ = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ps]).status();
    }
    let _ = (title, body);
}

/// Warnings are off unless asked for, and even then they are rate-limited: the
/// dock's "charging" flag flickers at 100%, which used to re-arm them on every
/// poll, and so did every service restart.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct WarnPrefs {
    pub enabled: bool,
    /// Unix seconds of the last notification, per threshold.
    pub low_at: u64,
    pub empty_at: u64,
}

const WARN_FILE: &str = "battery-warn.json";
/// At most one warning per threshold per 6 hours.
const EVERY: u64 = 6 * 3600;

fn prefs() -> WarnPrefs {
    crate::load_json(WARN_FILE)
}

pub fn warnings_enabled() -> bool {
    prefs().enabled
}

pub fn set_warnings(on: bool) {
    let mut p = prefs();
    p.enabled = on;
    let _ = crate::save_json(WARN_FILE, &p);
}

fn warn(kind: &str, title: &str, body: &str) {
    let mut p = prefs();
    if !p.enabled {
        return;
    }
    let at = now();
    let last = if kind == "low" { p.low_at } else { p.empty_at };
    if at.saturating_sub(last) < EVERY {
        return;
    }
    if kind == "low" {
        p.low_at = at;
    } else {
        p.empty_at = at;
    }
    let _ = crate::save_json(WARN_FILE, &p);
    notify(title, body);
}

/// Run the watcher: poll the pad, record what it says, warn when asked.
pub fn watch_loop() {
    loop {
        let read=||->Result<_,String>{
            let _lock=flyhub_core::proto::pad::legacy_led::transaction_lock()?;
            flyhub_core::proto::pad::PadHandle::open()?.status()
        };
        {
            if let Ok(s) = read() {
                let rec = Record {
                    level: s.battery.min(6),
                    percent: s.percent,
                    charging: s.charging,
                    at: now(),
                    firmware: s.firmware.clone(),
                };
                store(&rec);
                if !s.charging {
                    if rec.level == 2 {
                        warn("low", "Геймпад: заряд ниже половины", "Осталось около 40%. Мигание начнётся на 20%.");
                    } else if rec.level <= 1 {
                        warn(
                            "empty",
                            "Геймпад разряжен: около 20%",
                            "Пад мигает красным — это индикатор питания, подсветка тут не при чём. Поставь на док.",
                        );
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(20));
    }
}

/// How long ago the record was written, for the UI to be honest about staleness.
pub fn age(r: &Record) -> Duration {
    Duration::from_secs(now().saturating_sub(r.at))
}

/// A fresh reading, for the window: cheap, and works whether or not the watcher
/// is running.
pub fn read_now() -> Option<Record> {
    let pad = flyhub_core::proto::pad::PadHandle::open().ok()?;
    let s = pad.status().ok()?;
    let rec = Record {
        level: s.battery.min(6),
        percent: s.percent,
        charging: s.charging,
        at: now(),
        firmware: s.firmware.clone(),
    };
    store(&rec);
    Some(rec)
}

pub fn _unused(_: Instant) {}
