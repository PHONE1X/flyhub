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

/// Is the pad sending input right now? The dock and the pad's dongle share one
/// USB hub: a 125 ms dock write can starve the pad's link, which shows as a
/// yellow-blinking pad and lost input. While a game is being played, the light
/// must yield.
struct PadBusy {
    pad: Option<flyhub_core::input::EvdevPad>,
    last: std::time::Instant,
}

impl PadBusy {
    fn new() -> Self {
        Self { pad: None, last: std::time::Instant::now() - std::time::Duration::from_secs(5) }
    }
    fn busy(&mut self) -> bool {
        if self.pad.is_none() {
            self.pad = flyhub_core::input::EvdevPad::open().ok();
        }
        let Some(pad) = self.pad.as_mut() else { return false };
        let e = pad.poll();
        if !e.pressed.is_empty() || !e.released.is_empty() || !e.held.is_empty() {
            self.last = std::time::Instant::now();
        }
        // Sticks and triggers move without button edges; a held button is the
        // cheapest signal that a game is being played.
        self.last.elapsed() < std::time::Duration::from_secs(4)
    }
}
use flyhub_core::proto::dock;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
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
    /// "level" — a rising meter over the picture; "flash" — the whole panel.
    pub style: String,
}

impl Default for MusicCfg {
    fn default() -> Self {
        Self { enabled: false, sensitivity: 1.0, colour: [200, 240, 74], brightness: 100, keep_frames: true, style: "wave".into() }
    }
}

pub const FILE: &str = "dock-music.json";

pub fn load() -> MusicCfg {
    crate::load_json(FILE)
}

pub fn save(c: &MusicCfg) {
    let _ = crate::save_json(FILE, c);
}

/// What the service is showing right now: the window reads this to animate its
/// preview, so the look can be judged without watching the dock.
pub const LIVE_FILE: &str = "music-live.json";

#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub struct Live {
    pub level: f32,
    pub beat: u64,
    pub at: u64,
}

pub fn live() -> Option<Live> {
    let text = std::fs::read_to_string(crate::config_dir().join(LIVE_FILE)).ok()?;
    let v: Live = serde_json::from_str(&text).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // Stale means the service is not running; show a still preview then.
    if now.saturating_sub(v.at) > 5 {
        return None;
    }
    Some(v)
}

fn publish(level: f32, beat: u64) {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let _ = crate::save_json(LIVE_FILE, &Live { level, beat, at });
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

/// The dock is a wedge: sixteen rows, 14 LEDs at the top down to 3 at the
/// bottom. A level meter therefore reads as a rising glow from the narrow end,
/// and the picture above it stays visible — unlike a whole-panel flash, which
/// just washes it out.
fn level_frame(base: &[(u8, u8, u8)], tint: [u8; 3], level: f32, edge: f32, lift: u8) -> Vec<(u8, u8, u8)> {
    let rows = &flyhub_core::proto::pad::ROW_LENGTHS;
    let fill = level.clamp(0.0, 1.0) * rows.len() as f32;
    let mut out = Vec::with_capacity(base.len());
    let mut index = 0usize;
    for r in 0..rows.len() {
        // 0 at the bottom row, growing upwards.
        let d = (rows.len() - 1 - r) as f32;
        // Each row lights fully, with the row under the edge softened.
        let k = (fill - d).clamp(0.0, 1.0);
        let k = k * k * (3.0 - 2.0 * k);
        // A brighter cap right at the edge of the fill.
        let cap = if edge > 0.0 && (fill - d).abs() < 0.75 { edge.clamp(0.0, 1.0) } else { 0.0 };
        for _ in 0..rows[r] {
            let (br, bg, bb) = base[index];
            index += 1;
            let mix = |b: u8, t: u8| -> u8 {
                let v = b as f32 * (1.0 - k) + t as f32 * k;
                let v = v + t as f32 * cap * 0.55;
                (v.min(255.0) as u8).max(lift)
            };
            out.push((mix(br, tint[0]), mix(bg, tint[1]), mix(bb, tint[2])));
        }
    }
    out
}

/// A band of light travelling up the wedge: reads as a wave running through the
/// shape on every beat, which suits a wedge far better than a flat wash.
fn wave_frame(base: &[(u8, u8, u8)], tint: [u8; 3], phase: f32, level: f32, lift: u8) -> Vec<(u8, u8, u8)> {
    let rows = &flyhub_core::proto::pad::ROW_LENGTHS;
    let pos = (phase.fract() * (rows.len() as f32 + 4.0)) - 2.0;
    let width = 2.2;
    let mut out = Vec::with_capacity(base.len());
    let mut index = 0usize;
    for r in 0..rows.len() {
        // Bottom row is last; the wave travels from the bottom up.
        let d = (rows.len() - 1 - r) as f32;
        let dist = (d - pos).abs();
        let band = (-(dist * dist) / (2.0 * width * width)).exp();
        let k = (band * (0.45 + 0.55 * level)).clamp(0.0, 1.0);
        for _ in 0..rows[r] {
            let (br, bg, bb) = base[index];
            index += 1;
            let mix = |b: u8, t: u8| -> u8 {
                let v = b as f32 * (1.0 - k) + t as f32 * k;
                (v.min(255.0) as u8).max(lift)
            };
            out.push((mix(br, tint[0]), mix(bg, tint[1]), mix(bb, tint[2])));
        }
    }
    out
}

/// The old whole-panel flash, kept as a style.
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
                if !crate::dockcharge::active() {
                    restore();
                }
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
    pub rise: f32,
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

/// Where the sound may be: every sink monitor plus the virtual sources
/// EasyEffects and friends insert. On this machine the default sink's monitor
/// reads all zeros while the audible path goes through EasyEffects, so one
/// fixed target is not enough — the service listens to several and takes the
/// loudest.
fn sources() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(o) = std::env::var("FLYHUB_MUSIC_TARGET") {
        out.push(resolve_target(&o));
        return out;
    }
    if let Ok(o) = std::process::Command::new("pactl").args(["list", "short", "sources"]).output() {
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            let mut f = line.split_whitespace();
            let (Some(id), Some(name)) = (f.next(), f.next()) else { continue };
            if name.ends_with(".monitor")
                || name == "easyeffects_source"
                || name.starts_with("easyeffects_sink")
                || name.ends_with(".output")
            {
                out.push(id.to_string());
            }
        }
    }
    if out.is_empty() {
        out.push("@DEFAULT_MONITOR@".into());
    }
    out.truncate(6);
    out
}

fn run(cfg: &MusicCfg) -> Result<(), String> {
    // Live settings: the writer reads colour/style/brightness on every frame and
    // the analyser reads sensitivity on every chunk, so moving a slider shows up
    // on the next frame instead of after a restart of the whole audio pipeline.
    let live = std::sync::Arc::new(std::sync::Mutex::new(cfg.clone()));
    let live_w = live.clone();
    let live_a = live.clone();
    let off = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let off_w = off.clone();
    let targets = sources();
    if std::env::var_os("FLYHUB_MUSIC_TRACE").is_some() {
        eprintln!("[flyhub-music] sources {targets:?}");
    }
    let mut children = Vec::new();
    let mut outs: Vec<std::process::ChildStdout> = Vec::new();
    for t in &targets {
        if let Ok(mut c) = Command::new("pw-record")
            .args(["--raw", "--target", t, "--rate", &RATE.to_string(), "--channels", "1", "--format", "s16", "--latency", "10ms", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(o) = c.stdout.take() {
                outs.push(o);
            }
            children.push(c);
        }
    }
    if outs.is_empty() {
        return Err("no audio source could be opened".into());
    }
    let monitor = std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(400));
        if off_w.load(std::sync::atomic::Ordering::Relaxed) { return; }
        let now = load();
        if !now.enabled {
            off_w.store(true, std::sync::atomic::Ordering::Relaxed);
            return;
        }
        *live_w.lock().unwrap() = now;
    });
    // Read each stream on its own thread into a shared per-source level.
    let levels: Vec<std::sync::Arc<std::sync::atomic::AtomicU32>> =
        (0..outs.len()).map(|_| std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0f32.to_bits()))).collect();
    for (mut out, slot) in outs.into_iter().zip(levels.iter().cloned()) {
        std::thread::spawn(move || {
            let mut lp = LowPass::new(150.0);
            let mut buf = [0u8; CHUNK * 2];
            while out.read_exact(&mut buf).is_ok() {
                let mut low = 0.0f32;
                for i in 0..CHUNK {
                    let x = i16::from_le_bytes([buf[i * 2], buf[i * 2 + 1]]) as f32 / 32768.0;
                    let l = lp.run(x);
                    low += l * l;
                }
                slot.store((low / CHUNK as f32).sqrt().to_bits(), std::sync::atomic::Ordering::Relaxed);
            }
        });
    }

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

    // One write costs ~125 ms, so the light is drawn at that pace by its own
    // thread. The audio thread only publishes a level; writing on every beat
    // meant three writes per beat and a light that lagged the music.
    let level = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0f32.to_bits()));
    let beat_pulse = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0f32.to_bits()));
    let running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    // Bumped on every beat: the wave starts again from the narrow end.
    let beat_seq = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));

    let level_w = level.clone();
    let pulse_w = beat_pulse.clone();
    let running_w = running.clone();
    let beat_seq_w = beat_seq.clone();
    let base_for_writer = frames.clone();
    let keep_brightness = keep.brightness.max(20);
    let writer = std::thread::spawn(move || {
        let mut dock = Dock { handle: None };
        let mut busy = PadBusy::new();
        let mut next = 0usize;
        let mut last_written = Instant::now() - Duration::from_secs(1);
        let mut quiet_since: Option<Instant> = None;
        let mut phase = 0.0f32;
        let mut seen_beat = beat_seq_w.load(std::sync::atomic::Ordering::Relaxed);
        let mut charge_check = Instant::now() - Duration::from_secs(1);
        let mut charge_override = false;
        while running_w.load(std::sync::atomic::Ordering::Relaxed) {
            if charge_check.elapsed() >= Duration::from_millis(200) {
                charge_override = crate::dockcharge::active();
                charge_check = Instant::now();
            }
            if charge_override {
                // Charging confirmation and the stock wave have priority over
                // beat writes from this separate process.
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            let l = f32::from_bits(level_w.load(std::sync::atomic::Ordering::Relaxed));
            let p = f32::from_bits(pulse_w.load(std::sync::atomic::Ordering::Relaxed));
            let under = &base_for_writer[next % base_for_writer.len()];
            let (style, tint, brightness) = {
                let c = live.lock().unwrap();
                (c.style.clone(), c.colour, c.brightness.max(20))
            };
            let frame = match style.as_str() {
                "flash" => flash_frame(under, tint, p.max(l), lift),
                "wave" => wave_frame(under, tint, phase, l, lift),
                _ => level_frame(under, tint, l, 0.0, lift),
            };
            let showing = if style == "flash" { p > 0.02 || l > 0.02 } else { l > 0.02 };
            if showing {
                quiet_since = None;
                // While the pad is in use, do not write to the dock at all.
                if busy.busy() {
                    std::thread::sleep(Duration::from_millis(60));
                    continue;
                }
                if last_written.elapsed() >= Duration::from_millis(200) {
                    // The wave is restarted by each beat and advances one step
                    // per written frame, so it can never outrun the dock.
                    let b = beat_seq_w.load(std::sync::atomic::Ordering::Relaxed);
                    if b != seen_beat {
                        seen_beat = b;
                        phase = 0.0;
                    } else {
                        phase += 0.22;
                    }
                    let showed = dock.write(&frame, brightness);
                    if let Err(e) = &showed {
                        eprintln!("[flyhub-music] write: {e}");
                    }
                    if showed.is_ok() {
                        next += 1;
                        if std::env::var_os("FLYHUB_MUSIC_TRACE").is_some() {
                            eprintln!("[flyhub-music] frame {next} level {l:.2}");
                        }
                    }
                    last_written = Instant::now();
                }
            } else {
                // Quiet: show the picture once, then wait for sound again. The
                // thread stays alive — music usually starts after it does.
                let q = *quiet_since.get_or_insert_with(Instant::now);
                if q.elapsed() > Duration::from_millis(400) && next > 0 {
                    let _ = dock.write(&base_for_writer[(next - 1) % base_for_writer.len()], keep_brightness);
                    next = 0;
                    last_written = Instant::now();
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !crate::dockcharge::active() {
            let _ = dock.write(&base_for_writer[next % base_for_writer.len()], keep_brightness);
        }
    });

    let mut beat = Beat::new(cfg.sensitivity);
    let mut last_beat = Instant::now() - Duration::from_secs(1);
    let mut smooth_level = 0.0f32;
    let mut pulse = 0.0f32;
    let mut peak = 0.02f32;
    let mut last_publish = Instant::now();

    loop {
        std::thread::sleep(Duration::from_millis(10));
        let failed = writer.is_finished() || children.iter_mut().any(|c| !matches!(c.try_wait(), Ok(None)));
        if failed || off.load(std::sync::atomic::Ordering::Relaxed) {
            off.store(true, std::sync::atomic::Ordering::Relaxed);
            for c in &mut children {
                let _ = c.kill();
                let _ = c.wait();
            }
            running.store(false, std::sync::atomic::Ordering::Relaxed);
            let _ = writer.join();
            let _ = monitor.join();
            if failed { return Err("audio capture or dock writer stopped".into()); }
            return Ok(());
        }
        // Sensitivity is read live too, so the slider takes effect at once.
        let sens = live_a.lock().unwrap().sensitivity;
        if (beat.rise - (1.25 + 0.55 * (sens.clamp(0.3, 2.5) / 2.5))).abs() > 0.001 {
            beat = Beat::new(sens);
        }

        // The loudest source wins: whichever path carries the music.
        let low = levels.iter().map(|l| f32::from_bits(l.load(std::sync::atomic::Ordering::Relaxed))).fold(0.0f32, f32::max);
        if last_publish.elapsed() > Duration::from_millis(120) {
            last_publish = Instant::now();
            publish(smooth_level, beat_seq.load(std::sync::atomic::Ordering::Relaxed));
        }
        let full = low;

        // Level: normalised against the loudest thing heard lately, so a quiet
        // track still fills the meter and a loud one does not slam it shut.
        peak = (peak * 0.99985).max(low).max(0.01);
        let target = (low / (peak * 1.05)).clamp(0.0, 1.0);
        let up = target > smooth_level;
        smooth_level += (target - smooth_level) * if up { 0.7 } else { 0.09 };
        pulse = (pulse * 0.90).max(if full > 0.02 { smooth_level } else { 0.0 });

        let now = Instant::now();
        if let Some(strength) = beat.push(low) {
            if now.duration_since(last_beat) > Duration::from_millis(170) {
                last_beat = now;
                pulse = pulse.max(strength);
                beat_seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if std::env::var_os("FLYHUB_MUSIC_TRACE").is_some() {
                    eprintln!("[flyhub-music] beat {strength:.2} level {smooth_level:.2}");
                }
            }
        }
        level.store(smooth_level.to_bits(), std::sync::atomic::Ordering::Relaxed);
        beat_pulse.store(pulse.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
}

/// A small wedge preview of what the dock shows at this level — the same maths
/// as `level_frame`, so the window can show the look without the hardware.
pub fn preview_frame(style: &str, level: f32, tint: [u8; 3]) -> Vec<(u8, u8, u8)> {
    let base = vec![(26u8, 26u8, 24u8); 162];
    match style {
        "flash" => flash_frame(&base, tint, level, 6),
        "wave" => wave_frame(&base, tint, 0.45, level, 6),
        _ => level_frame(&base, tint, level, 0.0, 6),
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
