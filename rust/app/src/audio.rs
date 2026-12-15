//! Haptics from the game's sound.
//!
//! Most games under Proton send weak, rare rumble. Their sound, though, has every
//! hit, shot and blast in it, ~10 ms after it happens. While a game runs, this
//! records the game's own audio streams (not the whole desktop: browsers, chat
//! and music players are skipped), and turns them into two motor levels:
//!
//! - strong (heavy motor): the low end, 0–120 Hz — engines, blasts, bass hits;
//! - weak (fast motor): onsets — the moment something new and loud starts.
//!
//! Both are judged against the loudest the game has been lately, so a quiet game
//! and a loud one feel the same. The engine mixes these with the game's rumble
//! and its auto mode turns the onsets into trigger kicks.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RATE: u32 = 4000;
const CHUNK: usize = 40; // 10 ms

/// Apps whose sound is never a game.
const SKIP: [&str; 16] = [
    "firefox", "chromium", "chrome", "brave", "discord", "vesktop", "telegram", "spotify",
    "mpv", "vlc", "celluloid", "easyeffects", "obs", "zoom", "speech-dispatcher", "electron",
];

fn game_running() -> bool {
    let Ok(dir) = std::fs::read_dir("/proc") else { return false };
    for e in dir.flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str() else { continue };
        if !pid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(cmd) = std::fs::read(format!("/proc/{pid}/cmdline")) {
            let cmd = String::from_utf8_lossy(&cmd);
            if cmd.contains("SteamLaunch") && cmd.contains("AppId=") && cmd.contains("reaper") {
                return true;
            }
        }
    }
    false
}

/// Serials of playback streams that could be the game.
fn game_streams() -> Vec<u64> {
    let Ok(out) = Command::new("pw-dump").stderr(Stdio::null()).output() else { return vec![] };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else { return vec![] };
    let mut found = Vec::new();
    for o in v.as_array().into_iter().flatten() {
        let props = &o["info"]["props"];
        if props["media.class"].as_str() != Some("Stream/Output/Audio") {
            continue;
        }
        let who = format!(
            "{} {} {}",
            props["application.name"].as_str().unwrap_or(""),
            props["application.process.binary"].as_str().unwrap_or(""),
            props["node.name"].as_str().unwrap_or("")
        )
        .to_lowercase();
        if SKIP.iter().any(|s| who.contains(s)) {
            continue;
        }
        if let Some(serial) = props["object.serial"].as_u64() {
            found.push(serial);
        }
    }
    found.sort();
    found.truncate(4);
    found
}

/// Second-order low-pass (RBJ cookbook), for the 0–120 Hz band.
struct LowPass {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl LowPass {
    fn new(cutoff: f32) -> Self {
        let w = 2.0 * std::f32::consts::PI * cutoff / RATE as f32;
        let alpha = w.sin() / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let cos = w.cos();
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 - cos) / 2.0 / a0,
            b1: (1.0 - cos) / a0,
            b2: (1.0 - cos) / 2.0 / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Per-stream energy of the last 10 ms: (low band RMS, full RMS).
type Levels = Arc<Mutex<(f32, f32, Instant)>>;

fn record(serial: u64, levels: Levels) -> Option<Child> {
    let mut child = Command::new("pw-record")
        .args(["--raw", "--target", &serial.to_string(), "--rate", &RATE.to_string(), "--channels", "1", "--format", "s16", "--latency", "10ms", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    std::thread::spawn(move || {
        let mut lp = LowPass::new(120.0);
        let mut buf = [0u8; CHUNK * 2];
        while out.read_exact(&mut buf).is_ok() {
            let (mut lo, mut all) = (0.0f32, 0.0f32);
            for i in 0..CHUNK {
                let x = i16::from_le_bytes([buf[i * 2], buf[i * 2 + 1]]) as f32 / 32768.0;
                let l = lp.run(x);
                lo += l * l;
                all += x * x;
            }
            *levels.lock().unwrap() = ((lo / CHUNK as f32).sqrt(), (all / CHUNK as f32).sqrt(), Instant::now());
        }
    });
    Some(child)
}

struct Engine {
    stream: Option<std::os::unix::net::UnixStream>,
}

impl Engine {
    fn send(&mut self, strong: u8, weak: u8) {
        if self.stream.is_none() {
            self.stream = std::os::unix::net::UnixStream::connect(flyhub_core::engine::daemon::socket_path()).ok();
            if let Some(s) = &self.stream {
                let _ = s.set_write_timeout(Some(Duration::from_millis(200)));
                let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
            }
        }
        let Some(s) = self.stream.as_mut() else { return };
        let line = format!("{{\"cmd\":\"audio\",\"strong\":{strong},\"weak\":{weak}}}\n");
        let ok = s.write_all(line.as_bytes()).is_ok() && {
            let mut r = BufReader::new(&*s);
            let mut reply = String::new();
            r.read_line(&mut reply).map(|n| n > 0).unwrap_or(false)
        };
        if !ok {
            self.stream = None;
        }
    }
}

/// Engine settings: (audio on, strength).
fn engine_wants() -> (bool, f32) {
    match flyhub_core::engine::daemon::stats() {
        Ok(st) if st.running => (st.settings.audio && st.settings.enabled && st.enabled, st.settings.audio_strength),
        _ => (false, 1.0),
    }
}

pub fn watch_loop() {
    let mut engine = Engine { stream: None };
    loop {
        let (on, _) = engine_wants();
        if !on || !game_running() {
            std::thread::sleep(Duration::from_secs(3));
            continue;
        }
        let serials = game_streams();
        if serials.is_empty() {
            std::thread::sleep(Duration::from_secs(3));
            continue;
        }
        let mut children = Vec::new();
        let mut taps: Vec<Levels> = Vec::new();
        for s in &serials {
            let l: Levels = Arc::new(Mutex::new((0.0, 0.0, Instant::now())));
            if let Some(c) = record(*s, l.clone()) {
                children.push(c);
                taps.push(l);
            }
        }
        eprintln!("[flyhub-audio] listening to {} stream(s): {serials:?}", taps.len());

        let (mut pk_lo, mut pk_all) = (0.02f32, 0.02f32);
        let (mut slow_all, mut slow_lo) = (0.0f32, 0.0f32);
        let mut kick = 0.0f32;
        let mut checked = Instant::now();
        let mut strength = 1.0f32;
        loop {
            let started = Instant::now();
            let (mut lo, mut all) = (0.0f32, 0.0f32);
            for t in &taps {
                let (l, a, at) = *t.lock().unwrap();
                if at.elapsed() < Duration::from_millis(100) {
                    lo = lo.max(l);
                    all = all.max(a);
                }
            }
            // Loudest lately, falling with a ~15 s half-life.
            pk_lo = (pk_lo * 0.99954).max(lo).max(0.02);
            pk_all = (pk_all * 0.99954).max(all).max(0.02);
            let nl = lo / pk_lo;
            let na = all / pk_all;
            // Onsets: how far above its own recent average the sound jumped.
            let rise_all = (na - slow_all * 1.3).max(0.0);
            let rise_lo = (nl - slow_lo * 1.3).max(0.0);
            slow_all += (na - slow_all) * 0.04; // ~250 ms
            slow_lo += (nl - slow_lo) * 0.04;
            kick = (kick * 0.88).max(rise_lo * 1.6 + rise_all * 0.7);
            let body = ((nl - 0.2) / 0.8).max(0.0).powf(1.3);
            let strong = ((body * 190.0 + kick * 90.0) * strength).clamp(0.0, 255.0);
            let weak = (kick * 255.0 * strength).clamp(0.0, 255.0);
            let strong = if strong < 25.0 { 0 } else { strong as u8 };
            let weak = if weak < 25.0 { 0 } else { weak as u8 };
            engine.send(strong, weak);

            if checked.elapsed() > Duration::from_secs(3) {
                checked = Instant::now();
                let (on, s) = engine_wants();
                strength = s.clamp(0.2, 2.5);
                if !on || !game_running() || game_streams() != serials || children.is_empty()
                    || children.iter_mut().any(|c| !matches!(c.try_wait(), Ok(None))) {
                    break;
                }
            }
            let spent = started.elapsed();
            if spent < Duration::from_millis(10) {
                std::thread::sleep(Duration::from_millis(10) - spent);
            }
        }
        for mut c in children {
            let _ = c.kill();
            let _ = c.wait();
        }
        engine.send(0, 0);
    }
}
