//! Music-reactive light on the dock: flashes in time with whatever is playing.
//!
//! The dock accepts one frame in about 125 ms, so this is a beat machine, not a
//! 60 fps visualiser: a beat shows the picture brightened in the chosen colour,
//! then the picture comes back. Two writes per beat, at most about three beats a
//! second — enough for music, and no queue ever builds up.
//!
//! The picture underneath is whatever the dock keeper last sent (the cat, a
//! photo), so the flashes happen "on top of" it: the shape stays readable and
//! the light moves with the bass.

use crate::dockview::DockKeep;
use flyhub_core::proto::{dock, effects};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MusicCfg {
    pub enabled: bool,
    /// 0.3..2.5 — how hard a beat has to hit to flash.
    pub sensitivity: f32,
    /// Flash tint.
    pub colour: [u8; 3],
    /// Brightness 1..100.
    pub brightness: u8,
    /// Keep the picture animating between beats when it is an animation.
    pub keep_frames: bool,
}

impl Default for MusicCfg {
    fn default() -> Self {
        Self { enabled: false, sensitivity: 1.0, colour: [200, 240, 74], brightness: 100, keep_frames: true }
    }
}

pub const FILE: &str = "dock-music.json";

pub fn load() -> MusicCfg {
    crate::load_json(FILE)
}

pub fn save(c: &MusicCfg) {
    let _ = crate::save_json(FILE, c);
}

const RATE: u32 = 4000;
const CHUNK: usize = 40; // 10 ms

/// Second-order low-pass, for the kick drum's band.
struct LowPass {
    b0: f32, b1: f32, b2: f32, a1: f32, a2: f32,
    x1: f32, x2: f32, y1: f32, y2: f32,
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
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
        }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1; self.x1 = x; self.y2 = self.y1; self.y1 = y;
        y
    }
}

/// pw-record resolves a node *name* badly ("sink.monitor" lands on the sink, not
/// the monitor), but a node id always works. Ask pw-dump for the id of the named
/// source; anything that already looks like an id or @default passes through.
fn resolve_target(name: &str) -> String {
    if name.starts_with('@') || name.chars().all(|c| c.is_ascii_digit()) {
        return name.to_string();
    }
    // pw-dump does not list monitor sources, so ask pactl, which does.
    if let Ok(out) = std::process::Command::new("pactl").args(["list", "short", "sources"]).output() {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let mut f = line.split_whitespace();
            let (Some(id), Some(node)) = (f.next(), f.next()) else { continue };
            if node == name {
                return id.to_string();
            }
        }
    }
    name.to_string()
}

/// A frame of the picture, brightened, with the flash colour added.
fn flash_frame(base: &[(u8, u8, u8)], tint: [u8; 3], amount: f32, lift: u8) -> Vec<(u8, u8, u8)> {
    let a = amount.clamp(0.0, 1.0);
    base.iter()
        .map(|&(r, g, b)| {
            let r = (r as f32 * (1.0 + 0.9 * a) + tint[0] as f32 * 0.55 * a).min(255.0) as u8;
            let g = (g as f32 * (1.0 + 0.9 * a) + tint[1] as f32 * 0.55 * a).min(255.0) as u8;
            let b = (b as f32 * (1.0 + 0.9 * a) + tint[2] as f32 * 0.55 * a).min(255.0) as u8;
            // Keep the sparks rule: every channel is 0 or at least the floor.
            (r.max(lift), g.max(lift), b.max(lift))
        })
        .collect()
}

struct Dock {
    handle: Option<dock::DockHandle>,
}

impl Dock {
    fn write(&mut self, frame: &[(u8, u8, u8)], brightness: u8) -> Result<(), String> {
        if self.handle.is_none() {
            self.handle = Some(dock::DockHandle::open()?);
        }
        let h = self.handle.as_ref().unwrap();
        match h.write_led_config(dock::MODE_CUSTOM, brightness, 2, 0, &[], &[frame.to_vec()], false) {
            Ok(_) => Ok(()),
            Err(e) => {
                // A failed write can leave the handle dead; reopen next time.
                self.handle = None;
                Err(e)
            }
        }
    }
}

/// The service loop. Reads `dock-music.json` every couple of seconds, so the
/// toggle in the window takes effect without restarting anything.
pub fn music_loop() {
    let mut was_on = false;
    loop {
        let cfg = load();
        if !cfg.enabled {
            if was_on {
                // Left the picture frozen on one frame: put the whole thing back.
                restore();
                was_on = false;
            }
            std::thread::sleep(Duration::from_secs(3));
            continue;
        }
        was_on = true;
        if let Err(e) = run(&cfg) {
            eprintln!("[flyhub-music] {e}");
            std::thread::sleep(Duration::from_secs(3));
        }
    }
}

/// Beat detector: a hit is the fast envelope rising well above the slow one.
/// Kept separate so it can be tested without an audio device.
pub struct Beat {
    fast: f32,
    slow: f32,
    rise: f32,
    /// A beat fires on the rising edge only: the sound has to fall back down
    /// before the next one counts, or one kick reads as four.
    armed: bool,
}

impl Beat {
    pub fn new(sensitivity: f32) -> Self {
        // 1.25 at 0.3 (more beats), 2.6 at 2.5 (only hard hits).
        Self { fast: 0.0, slow: 0.0, rise: 1.25 + 0.55 * (sensitivity.clamp(0.3, 2.5) / 2.5), armed: true }
    }

    /// One 10 ms window of low-band energy. Some(strength) on a beat.
    pub fn push(&mut self, low: f32) -> Option<f32> {
        self.fast += (low - self.fast) * if low > self.fast { 0.6 } else { 0.12 };
        self.slow += (low - self.slow) * 0.004;
        let threshold = (self.slow * self.rise).max(0.0025);
        if self.fast > threshold && self.armed {
            self.armed = false;
            return Some(((self.fast - threshold) / threshold.max(0.01)).clamp(0.25, 1.0));
        }
        if self.fast < threshold * 0.55 {
            self.armed = true;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kick(t: f32) -> f32 {
        // 60 Hz hit every 0.5 s with a 60 ms decay, like the test tone.
        let ph = t % 0.5;
        (2.0 * std::f32::consts::PI * 60.0 * t).sin() * (-ph * 18.0).exp() * 0.5
    }

    #[test]
    fn beats_follow_a_kick_pattern() {
        let mut b = Beat::new(1.0);
        let mut beats = 0;
        let mut last = false;
        for i in 0..800 {
            let t = i as f32 * 0.01;
            let hit = b.push(kick(t).abs()).is_some();
            if hit && !last {
                beats += 1;
            }
            last = hit;
        }
        // 8 s of a 120 bpm kick: about 16 hits.
        assert!((12..=18).contains(&beats), "beats {beats}");
    }

    #[test]
    fn a_steady_tone_is_not_a_beat_storm() {
        let mut b = Beat::new(1.0);
        let mut rises = 0;
        let mut last = false;
        for _ in 0..800 {
            let hit = b.push(0.2).is_some();
            if hit && !last {
                rises += 1;
            }
            last = hit;
        }
        assert!(rises <= 1, "steady tone produced {rises} beats");
    }
}

fn run(cfg: &MusicCfg) -> Result<(), String> {
    let target = resolve_target(&std::env::var("FLYHUB_MUSIC_TARGET").unwrap_or_else(|_| "@DEFAULT_MONITOR@".into()));
    if std::env::var_os("FLYHUB_MUSIC_TRACE").is_some() {
        eprintln!("[flyhub-music] target {target}");
    }
    let mut child = Command::new("pw-record")
        .args(["--raw", "--target", &target, "--rate", &RATE.to_string(), "--channels", "1", "--format", "s16", "--latency", "10ms", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("pw-record: {e}"))?;
    let mut out = child.stdout.take().ok_or("no audio stream")?;

    let keep: DockKeep = crate::load_json("dock-keep.json");
    // What sits under the flashes: the last picture, or a dim plate if none.
    // An animated picture keeps moving: one more frame of it per beat, so the
    // cat walks while the light pulses.
    let frames: Vec<Vec<(u8, u8, u8)>> = if keep.frames.is_empty() || !cfg.keep_frames {
        vec![vec![(keep.background.max(10), keep.background.max(10), keep.background.max(10)); 162]]
    } else {
        keep.frames.clone()
    };
    let base = frames[0].clone();
    let lift = keep.background.max(8);

    // Writes take ~125 ms each and must not stall the audio analysis: a beat
    // tells the writer thread, which does flash -> pause -> picture.
    let (tx, rx) = std::sync::mpsc::sync_channel::<f32>(1);
    let base_for_writer = frames.clone();
    let brightness = cfg.brightness.max(20);
    let keep_brightness = keep.brightness.max(20);
    let tint = cfg.colour;
    let writer = std::thread::spawn(move || {
        let mut dock = Dock { handle: None };
        let mut next = 0usize;
        while let Ok(strength) = rx.recv() {
            let under = &base_for_writer[next % base_for_writer.len()];
            next += 1;
            let a = dock.write(&flash_frame(under, tint, strength, lift), brightness);
            std::thread::sleep(Duration::from_millis(90));
            let b = dock.write(under, keep_brightness);
            if std::env::var_os("FLYHUB_MUSIC_TRACE").is_some() {
                if let (Err(e), _) | (_, Err(e)) = (a, b) {
                    eprintln!("[flyhub-music] write failed: {e}");
                }
            }
        }
        let _ = dock.write(&base_for_writer[next % base_for_writer.len()], keep_brightness);
    });

    let mut lp = LowPass::new(150.0);
    let mut beat = Beat::new(cfg.sensitivity);
    let mut last_beat = Instant::now() - Duration::from_secs(1);
    let mut last_cfg_check = Instant::now();
    let mut buf = [0u8; CHUNK * 2];

    loop {
        if out.read_exact(&mut buf).is_err() {
            drop(tx);
            let _ = writer.join();
            return Err("audio stream ended".into());
        }
        if last_cfg_check.elapsed() > Duration::from_secs(2) {
            last_cfg_check = Instant::now();
            if !load().enabled {
                let _ = child.kill();
                drop(tx);
                let _ = writer.join();
                return Ok(());
            }
        }

        let mut low = 0.0f32;
        for i in 0..CHUNK {
            let x = i16::from_le_bytes([buf[i * 2], buf[i * 2 + 1]]) as f32 / 32768.0;
            let l = lp.run(x);
            low += l * l;
        }
        let low = (low / CHUNK as f32).sqrt();

        let now = Instant::now();
        if let Some(strength) = beat.push(low) {
            if now.duration_since(last_beat) > Duration::from_millis(170) {
                last_beat = now;
                if std::env::var_os("FLYHUB_MUSIC_TRACE").is_some() {
                    eprintln!("[flyhub-music] beat: {strength:.2}");
                }
                // A full channel means the previous flash is still being
                // written; dropping the beat is right, the dock is behind.
                let _ = tx.try_send(strength);
            }
        }
    }
}

/// One bright frame in the given colour, for the "flash now" button.
pub fn flash_probe(colour: [u8; 3]) -> Vec<(u8, u8, u8)> {
    let base = base_preview();
    flash_frame(&base, colour, 0.9, 10)
}

/// Frames of the kept picture (for the window: a preview of what flashes over).
pub fn base_preview() -> Vec<(u8, u8, u8)> {
    let keep: DockKeep = crate::load_json("dock-keep.json");
    keep.frames
        .first()
        .cloned()
        .unwrap_or_else(|| (0..162).map(|_| (12, 12, 12)).collect())
}

/// Write the picture back, as the keeper would, when music mode is turned off.
pub fn restore() {
    let k: DockKeep = crate::load_json("dock-keep.json");
    if !k.frames.is_empty() {
        let _ = crate::dockview::send(&k);
    }
}
