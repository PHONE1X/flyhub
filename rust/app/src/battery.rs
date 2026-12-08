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

/// Run the watcher: poll the pad, record what it says, warn on the way down.
pub fn watch_loop() {
    let mut last_level: Option<u8> = None;
    let mut warned_low = false;
    let mut warned_empty = false;
    // The pad leaves USB when it sleeps, so "missing" is normal and not a warning.
    loop {
        if let Ok(pad) = flyhub_core::proto::pad::PadHandle::open() {
            if let Ok(s) = pad.status() {
                let rec = Record {
                    level: s.battery.min(6),
                    percent: s.percent,
                    charging: s.charging,
                    at: now(),
                    firmware: s.firmware.clone(),
                };
                store(&rec);

                if !s.charging {
                    // Reset the warnings once the pad is back above the line.
                    if rec.level >= 3 {
                        warned_low = false;
                        warned_empty = false;
                    }
                    if rec.level <= 1 && warned_low {
                        // Already said it; do not nag every 20 seconds.
                    } else if rec.level == 2 && !warned_low {
                        warned_low = true;
                        notify(
                            "Геймпад: заряд ниже половины",
                            "Осталось около 40%. Мигание начнётся на 20%.",
                        );
                    }
                    if rec.level <= 1 && !warned_empty {
                        warned_low = true;
                        warned_empty = true;
                        notify(
                            "Геймпад разряжен: около 20%",
                            "Пад мигает красным — это индикатор питания, подсветка тут не при чём. Поставь на док.",
                        );
                    }
                } else {
                    warned_low = false;
                    warned_empty = false;
                }
                last_level = Some(rec.level);
            }
        } else {
            let _ = last_level;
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
