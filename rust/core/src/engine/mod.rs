//! The engine: how a game's rumble becomes four motors.
//!
//! The same writer loop runs on both platforms. What differs is where the two
//! grip levels and the two trigger depths come from:
//!
//! * Linux — a kprobe on `xpad_play_effect` (root daemon) and the pad's evdev
//!   node for the depths.
//! * Windows — a virtual X360 pad through ViGEmBus, whose rumble callback is the
//!   game's request; the physical pad is hidden with HidHide.
//!
//! The shaping itself — [`TriggerSettings`] — is identical, so a preset that
//! feels right on one OS means the same on the other.

pub mod daemon;

#[cfg(target_os = "linux")]
pub mod linux;

/// Is anything that could ask for rumble running? A game under Proton is a
/// reaper/SteamLaunch pair. No game, no rumble — that is what stops a stuck
/// level from buzzing forever after a crash.
#[cfg(target_os = "linux")]
pub fn game_process_running() -> bool {
    let Ok(dir) = std::fs::read_dir("/proc") else { return true };
    for e in dir.flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str() else { continue };
        if !pid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(cmd) = std::fs::read(format!("/proc/{pid}/cmdline")) {
            let cmd = String::from_utf8_lossy(&cmd);
            if cmd.contains("reaper") && cmd.contains("SteamLaunch") {
                return true;
            }
        }
    }
    false
}

#[cfg(not(target_os = "linux"))]
pub fn game_process_running() -> bool {
    true
}

#[cfg(windows)]
pub mod windows;

#[cfg(all(windows, feature = "vigem"))]
pub mod windows_vigem;

use crate::proto::pad::rumble_frame;
use crate::proto::triggers::{Detent, Frame, TriggerSettings};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Minimum gap between frames: about 60 a second, which is what the eye reads
/// as continuous.
/// Measured on this machine: the pad is not on a cable — it talks over the
/// 2.4 GHz dongle that sits inside the dock's USB hub. Every rumble frame shares
/// that link with the input reports, so a high write rate shows up as a pad that
/// blinks amber ("searching") and loses input. 60 ms (about 16 a second) keeps
/// the rumble smooth and the link clear.
pub const MIN_GAP: Duration = Duration::from_millis(60);
/// A click is its own frame and must not wait behind a normal one.
pub const CLICK_GAP: Duration = Duration::from_millis(6);
/// Re-send a non-zero frame this often, because the pad stops a motor that has
/// not been refreshed.
pub const REFRESH: Duration = Duration::from_millis(400);
/// After this long without a game event everything goes quiet.
/// Safety net only. A game sends "start, N ms" once and the kernel sends the
/// stop when N runs out, so a level is held until the next event. The old
/// 400 ms here cut long rumbles short and zeroed the *grip* motors too — that
/// was the "rumble feels weak" bug.
/// The pad holds whatever level it was last sent, so a game that dies without
/// a "stop" must not keep the motors running. Games repeat their rumble about
/// 60 times a second while it lasts; 3 s of silence means it is over.
pub const SILENCE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Default)]
pub struct Levels {
    pub grip_l: u8,
    pub grip_r: u8,
    pub at: Option<Instant>,
}

impl Levels {
    /// `strong` is the heavy motor (left grip), `weak` the light one (right),
    /// exactly as `ff_effect` and XInput name them.
    pub fn set(&mut self, strong: u8, weak: u8) {
        self.grip_l = strong;
        self.grip_r = weak;
        self.at = Some(Instant::now());
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Stats {
    /// The last frame sent: grip L, grip R, trigger L, trigger R.
    pub last_frame: [u8; 4],
    /// Trigger depths as the engine last read them, 0..255.
    pub pos: [u8; 2],
    #[serde(default)]
    pub triggers_ok: bool,
    pub frames: u64,
    pub events: u64,
    pub source: String,
    pub source_ok: bool,
    pub last_error: Option<String>,
}

/// State shared by the source (probe or virtual pad), the writer and the GUI.
pub struct Shared {
    pub levels: Mutex<Levels>,
    pub pos: Mutex<[u8; 2]>,
    pub triggers_ok: AtomicBool,
    pub settings: Mutex<TriggerSettings>,
    pub enabled: AtomicBool,
    pub stats: Mutex<Stats>,
    /// A test in progress: until when, the level to pretend the game sent, and
    /// whether to pretend the triggers are being pulled.
    pub test: Mutex<Option<(Instant, u8, bool)>>,
    /// When that test began, so the pretend pull can ramp.
    pub test_start: Mutex<Instant>,
    /// Latest levels from the game's sound and when they came.
    pub audio: Mutex<(u8, u8, Instant)>,
    /// Bumped on every rumble event from the game. xpad sends the game's own
    /// packet to the pad at that moment and it overwrites the trigger motors,
    /// so the writer re-sends its frame right after.
    pub event_seq: std::sync::atomic::AtomicU64,
}

impl Shared {
    pub fn new(settings: TriggerSettings) -> Arc<Self> {
        Arc::new(Self {
            levels: Mutex::new(Levels::default()),
            pos: Mutex::new([0, 0]),
            triggers_ok: AtomicBool::new(false),
            enabled: AtomicBool::new(settings.enabled),
            settings: Mutex::new(settings),
            stats: Mutex::new(Stats::default()),
            test: Mutex::new(None),
            test_start: Mutex::new(Instant::now()),
            audio: Mutex::new((0, 0, Instant::now())),
            event_seq: std::sync::atomic::AtomicU64::new(0),
        })
    }
}

/// Builds frames from the shared state; keeps the per-side timers so the detent
/// and the accent survive between iterations.
pub struct Composer {
    detent: Detent,
    accent_until: Option<Instant>,
    click_until: [Option<Instant>; 2],
    last_level: u8,
    last_level_at: Instant,
    // Auto mode: a slow average of each motor, the impulse above it, and when
    // the last frame was composed.
    slow: [f32; 2],
    kick: [f32; 2],
    last_tick: Instant,
    phase: [f32; 2],
    smooth: [f32; 2],
    hold_until: [Instant; 2],
    duty_phase: f32,
}

impl Composer {
    pub fn new() -> Self {
        Self {
            detent: Detent::new(),
            accent_until: None,
            click_until: [None, None],
            last_level: 0,
            last_level_at: Instant::now(),
            slow: [0.0; 2],
            kick: [0.0; 2],
            last_tick: Instant::now(),
            phase: [0.0, 0.25],
            smooth: [0.0; 2],
            hold_until: [Instant::now(); 2],
            duty_phase: 0.0,
        }
    }

    /// Auto: the grips keep the game's rumble as it is; the triggers get what
    /// changes in it. A steady drone (engine, rain) reaches them only faintly,
    /// a shot or a hit arrives as a sharp kick that fades in ~90 ms. The left
    /// trigger leans on the heavy motor, the right on the fast one, and both
    /// open up as the trigger is pulled — a finger on the trigger feels the gun.
    fn auto_frame(&mut self, s: &TriggerSettings, gl: u8, gr: u8, pos: [u8; 2], now: Instant) -> Frame {
        let dt = now.duration_since(self.last_tick).as_secs_f32().clamp(0.0, 0.05);
        self.last_tick = now;
        // One duty window: 110 ms reads as a flutter, not as a slow blink.
        self.duty_phase = (self.duty_phase + dt / 0.110).fract();
        let g = [gl as f32, gr as f32];
        let follow = 1.0 - (-dt / 0.35).exp();
        let fade = (-dt / 0.09).exp();
        for i in 0..2 {
            // Pulse rate: 7 Hz for a faint hum, up to 16 Hz for full rumble.
            let rate = 7.0 + 9.0 * (self.slow[i] / 255.0).clamp(0.0, 1.0);
            self.phase[i] = (self.phase[i] + dt * rate).fract();
            self.slow[i] += (g[i] - self.slow[i]) * follow;
            let rise = (g[i] - self.slow[i]).max(0.0);
            self.kick[i] = (self.kick[i] * fade).max(rise * 1.6);
        }
        let k = s.auto_strength.clamp(0.2, 2.0);
        let mut out = [0.0f32; 2];
        for i in 0..2 {
            if s.only_pressed && pos[i] < s.rest.max(1) {
                self.smooth[i] = 0.0;
                self.hold_until[i] = now;
                continue;
            }
            let o = 1 - i;
            // The grips carry the game's rumble as is; the triggers get a
            // texture of it — a pulse whose rate rises with the sustained level
            // (a long attack flutters, a heavy one hammers) — plus the sharp
            // kicks of anything new. Felt together, not a copy of each other.
            let sustained = self.slow[i].max(0.6 * self.slow[o]);
            let body = 0.55 * g[i].max(0.6 * g[o]);
            // A shallow wave, not on/off: a deep swing rattles the trigger.
            let pulse = 0.8 + 0.2 * (2.0 * std::f32::consts::PI * self.phase[i]).sin();
            let impulse = 0.6 * self.kick[i].max(0.7 * self.kick[o]);
            let p = (pos[i] as f32 / 170.0).clamp(0.0, 1.0);
            // A released trigger stays silent (it rattles in the hand otherwise).
            let depth = if !s.adaptive {
                if s.only_pressed && pos[i] < s.rest { 0.0 } else { 1.0 }
            } else if pos[i] < s.rest {
                0.0
            } else {
                0.3 + 0.7 * p * p * (3.0 - 2.0 * p)
            };
            let _ = sustained;
            let raw = (body * pulse + impulse) * depth * k;
            // The motors do not move below ~60; lift anything real above it.
            // Proportional, not "base + something": with a fixed 55 floor and a
            // 70 ceiling every strength above 0.4 clamped to the ceiling, so the
            // sliders did nothing. The motor does not turn below ~42, so the
            // range starts there and the strength walks it up to the cap.
            let cap = (s.trig_max as f32).clamp(60.0, 255.0);
            let v = (raw / 210.0).clamp(0.0, 1.0);
            let target = if raw < 6.0 || depth == 0.0 || v < 0.04 { 0.0 } else { 42.0 + (cap - 42.0) * v };
            // Ease in and out: on/off swings are what rattle the trigger.
            // Rise over ~35 ms, fall over ~120 ms.
            let tau = if target > self.smooth[i] { 0.035 } else { 0.120 };
            self.smooth[i] += (target - self.smooth[i]) * (1.0 - (-dt / tau).exp());
            if self.smooth[i] < 45.0 && target == 0.0 {
                self.smooth[i] = 0.0;
            }
            // A tap too short to spin the motor up is still held long enough to
            // be felt: "short click gives nothing" was this.
            if target > 0.0 {
                self.hold_until[i] = now + Duration::from_millis(s.trig_min_ms as u64);
            }
            // Duty cycle: the motor cannot go below ~40, so a quieter setting
            // means switching it on for a shorter part of each 110 ms window.
            let duty = (s.trig_duty.clamp(10, 100) as f32) / 100.0;
            let gate = if duty >= 1.0 {
                1.0
            } else {
                let ph = (self.duty_phase + i as f32 * 0.5).fract();
                if ph < duty { 1.0 } else { 0.0 }
            };
            let alive = target > 0.0 || now < self.hold_until[i];
            out[i] = if alive { self.smooth[i] * gate } else { 0.0 };
        }
        Frame { grip_l: gl, grip_r: gr, trig_l: out[0] as u8, trig_r: out[1] as u8 }
    }

    pub fn compose(&mut self, shared: &Shared, now: Instant) -> Frame {
        let settings = shared.settings.lock().unwrap().clone();
        let (mut gl, mut gr, mut at) = {
            let l = shared.levels.lock().unwrap();
            (l.grip_l, l.grip_r, l.at)
        };
        let mut pos = *shared.pos.lock().unwrap();
        // The grips are sent at exactly the game's level: xpad sends that same
        // level too, and two different values alternating is a buzz.
        let (raw_gl, raw_gr) = (gl, gr);
        // No lift of the game's own rumble. The pad already receives xpad's
        // packet at the game's level, and our amplified copy fought it; worse,
        // an amplified level stuck at 255 is a pad that never stops buzzing.
        // The triggers work from onsets instead, which needs no lift.
        if settings.audio {
            let (a_s, a_w, a_at) = *shared.audio.lock().unwrap();
            if now.duration_since(a_at) < Duration::from_millis(150) && (a_s > 0 || a_w > 0) {
                gl = gl.max(a_s);
                gr = gr.max(a_w);
                at = Some(now);
            }
        }
        // A test goes through the same composition as a game, so what you feel
        // is what the settings do — not a raw motor poke that ignores them.
        let test = *shared.test.lock().unwrap();
        if let Some((until, level, pull)) = test {
            if now < until {
                gl = level;
                gr = level;
                at = Some(now);
                if pull {
                    // Ramp the pretend pull from rest to full so the detent and
                    // the depth shaping both happen, instead of a jump to 255
                    // the rising-edge detector never sees.
                    let (start, _) = shared
                        .test_start
                        .lock()
                        .map(|t| (*t, ()))
                        .unwrap_or((now, ()));
                    let k = now.duration_since(start).as_secs_f32() / 0.45;
                    pos = [(6.0 + 249.0 * k.min(1.0)) as u8, (6.0 + 249.0 * k.min(1.0)) as u8];
                }
            } else {
                *shared.test.lock().unwrap() = None;
            }
        }
        let game_active = gl.max(gr) > 0 && at.map(|t| now.duration_since(t) <= SILENCE).unwrap_or(false);

        // A click is a frame of its own. It beats whatever the game is doing:
        // a detent you cannot feel is not a detent. Held for click_hold_ms so a
        // following frame with a lower level cannot cancel it.
        for side in 0..2 {
            if settings.auto && settings.only_pressed && pos[side] < settings.rest.max(1) {
                self.click_until[side] = None;
            }
            let click_at = if settings.auto && !settings.adaptive { 0 } else { settings.click_at };
            if self.detent.update(side, pos[side], click_at, game_active || settings.click_always) {
                self.click_until[side] =
                    Some(now + Duration::from_millis(settings.click_hold_ms.max(settings.click_ms) as u64));
            }
        }
        let clicking = [
            self.click_until[0].map(|t| now < t).unwrap_or(false),
            self.click_until[1].map(|t| now < t).unwrap_or(false),
        ];
        if shared.enabled.load(Ordering::Relaxed) && settings.enabled && (clicking[0] || clicking[1]) {
            let lvl = |c: bool| if c { settings.click_level } else { 0 };
            return Frame {
                grip_l: gl,
                grip_r: gr,
                trig_l: lvl(clicking[0]),
                trig_r: lvl(clicking[1]),
            };
        }

        let auto_on = settings.auto && settings.enabled && shared.enabled.load(Ordering::Relaxed);
        if !game_active {
            // Let the triggers ease out instead of cutting to zero: a hard stop
            // is the rattle. The ease is short and bounded, so a stuck level
            // can never leave the motors running.
            if auto_on && (self.smooth[0] > 0.0 || self.smooth[1] > 0.0) {
                let f = self.auto_frame(&settings, 0, 0, pos, now);
                return Frame { grip_l: 0, grip_r: 0, ..f };
            }
            self.smooth = [0.0; 2];
            self.last_tick = now;
            return Frame::default();
        }
        if auto_on {
            let f = self.auto_frame(&settings, gl, gr, pos, now);
            return Frame { grip_l: raw_gl, grip_r: raw_gr, ..f };
        }

        let level = gl.max(gr);
        if level.saturating_sub(self.last_level) >= settings.accent_jump
            && now.duration_since(self.last_level_at) < Duration::from_millis(70)
        {
            self.accent_until = Some(now + Duration::from_millis(settings.accent_ms as u64));
        }
        if level >= self.last_level || now.duration_since(self.last_level_at) > Duration::from_millis(70) {
            self.last_level = level;
            self.last_level_at = now;
        }

        let accent = self.accent_until.map(|t| now < t).unwrap_or(false);
        if shared.enabled.load(Ordering::Relaxed) {
            // Clicks were already handled above and returned; by here the
            // triggers are shaped only by the pull.
            settings.frame(gl, gr, pos, accent, [false, false])
        } else {
            Frame { grip_l: gl, grip_r: gr, trig_l: 0, trig_r: 0 }
        }
    }
}

impl Default for Composer {
    fn default() -> Self {
        Self::new()
    }
}

/// Writes frames through `send` until `stop` is set. Platform-free on purpose,
/// so this loop is what the tests exercise and what both daemons use.
pub fn writer_loop<F>(shared: Arc<Shared>, stop: Arc<AtomicBool>, mut send: F)
where
    F: FnMut(&[u8]) -> Result<(), String>,
{
    let mut composer = Composer::new();
    let mut last: Option<Frame> = None;
    let mut previous_mode=None;
    let mut zero_attempts=0u8;
    let mut last_sent = Instant::now() - REFRESH;
    let mut last_seq = shared.event_seq.load(Ordering::Relaxed);
    // Whatever the last run left behind, stop it now: the pad keeps its last
    // level forever, so a crash means a pad that never stops buzzing.
    let _ = send(&rumble_frame(0, 0, 0, 0));
    while !stop.load(Ordering::Relaxed) {
        // A game event just went out through xpad as well, and that packet
        // reset the trigger motors. Land our frame right after it — waiting for
        // the 250 ms refresh was the on/off rattle.
        let seq = shared.event_seq.load(Ordering::Relaxed);
        let overwritten = seq != last_seq;
        last_seq = seq;
        if overwritten {
            std::thread::sleep(Duration::from_millis(2));
        }
        let now = Instant::now();
        // Factory mode: FlyHub leaves the pad alone so its own firmware drives
        // the triggers. One zero frame stops anything we started, then silence.
        let mode = {
            let s=shared.settings.lock().unwrap();
            (s.enabled,s.auto,s.only_pressed,s.adaptive)
        };
        if previous_mode!=Some(mode) {
            // Do not leak smoothing, click or accent state across modes.
            composer=Composer::new();
            previous_mode=Some(mode);
        }
        let stock=!mode.0;
        // A stuck level cannot buzz forever: the game's rumble goes silent in
        // `SILENCE` and the frame goes to zero here. (A process check was tried
        // and removed: it also silenced the app's own test button.)
        if stock {
            if zero_attempts > 0 {
                zero_attempts-=1;
                match send(&rumble_frame(0,0,0,0)) {
                    Ok(()) => {
                        zero_attempts=0;
                        last=Some(Frame::default());
                        last_sent=Instant::now();
                        let mut st=shared.stats.lock().unwrap();
                        st.last_frame=[0;4]; st.frames+=1;
                        if st.last_error.as_deref().is_some_and(|e|e.starts_with("factory zero failed:")) {
                            st.last_error=None;
                        }
                    }
                    Err(e)=>{
                        shared.stats.lock().unwrap().last_error=Some(format!("factory zero failed: {e}"));
                        std::thread::sleep(Duration::from_millis(400));
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        let frame = composer.compose(&shared, now);
        let changed = last.map(|l| l != frame).unwrap_or(true);
        let refresh_due =
            (frame.trig_l != 0 || frame.trig_r != 0) && now.duration_since(last_sent) > REFRESH;
        let gap = if frame.trig_l >= 200 || frame.trig_r >= 200 { CLICK_GAP } else { MIN_GAP };
        // A resend after the game's own packet is useful, but it must obey the
        // same rate limit: on a wireless pad it is the rate that matters.
        let must = overwritten && (frame.trig_l != 0 || frame.trig_r != 0) && now.duration_since(last_sent) >= gap;
        if must || ((changed || refresh_due) && now.duration_since(last_sent) >= gap) {
            match send(&rumble_frame(frame.grip_l, frame.grip_r, frame.trig_l, frame.trig_r)) {
                Ok(()) => {
                    zero_attempts=if frame.trig_l!=0 || frame.trig_r!=0 {3}else{0};
                    last = Some(frame);
                    last_sent = now;
                    let mut st = shared.stats.lock().unwrap();
                    st.frames += 1;
                    st.last_frame = [frame.grip_l, frame.grip_r, frame.trig_l, frame.trig_r];
                }
                Err(e) => {
                    shared.stats.lock().unwrap().last_error = Some(e);
                    last = None;
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    // Shutting down: leave the pad quiet, not stuck at the last frame.
    let _ = send(&rumble_frame(0, 0, 0, 0));
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_motor_tail_after_release_or_disconnect() {
        let mut c = super::Composer::new();
        let s = crate::proto::triggers::TriggerSettings {
            auto:true, only_pressed:true, trig_duty:100, trig_min_ms:250, ..Default::default()
        };
        let t = std::time::Instant::now()+std::time::Duration::from_millis(50);
        assert!(c.auto_frame(&s,255,255,[255,255],t).trig_l>0);
        let f = c.auto_frame(&s,255,255,[0,255],t+std::time::Duration::from_millis(4));
        assert_eq!(f.trig_l,0);
        assert!(f.trig_r>0);
    }
    #[test]
    fn auto_kicks_on_hits_and_calms_on_drone() {
        let s = crate::proto::triggers::TriggerSettings::default();
        let mut c = super::Composer::new();
        let t0 = std::time::Instant::now();
        let mut t = t0;
        // one second of steady drone at 180, trigger fully pulled
        let mut last = super::Frame::default();
        for _ in 0..250 {
            t += std::time::Duration::from_millis(4);
            last = c.auto_frame(&s, 180, 180, [255, 255], t);
        }
        let drone = last.trig_r;
        // a hit: jump to 255
        let mut hit = 0;
        for _ in 0..10 {
            t += std::time::Duration::from_millis(4);
            hit = hit.max(c.auto_frame(&s, 255, 255, [255, 255], t).trig_r);
        }
        assert!(hit as u32 > drone as u32 + 10, "hit {hit} vs drone {drone}");
        // pseudo-adaptive off: a released trigger still follows the game
        assert!(c.auto_frame(&s, 255, 255, [0, 0], t).trig_r > 0);
        // pseudo-adaptive on: released is silent
        let mut a = s.clone();
        a.adaptive = true;
        let mut last = 255;
        for _ in 0..60 {
            t += std::time::Duration::from_millis(4);
            last = c.auto_frame(&a, 255, 255, [0, 0], t).trig_r;
        }
        assert_eq!(last, 0, "fades out once released");
    }

    use super::*;

    fn shared_with(gl: u8, gr: u8, pos: [u8; 2]) -> Arc<Shared> {
        let s = Shared::new(TriggerSettings::default());
        s.levels.lock().unwrap().set(gl, gr);
        *s.pos.lock().unwrap() = pos;
        s
    }

    #[test]
    fn released_triggers_get_nothing() {
        let s = shared_with(200, 180, [0, 0]);
        s.settings.lock().unwrap().adaptive = true;
        let mut c = Composer::new();
        let now = Instant::now();
        {
            s.levels.lock().unwrap().at = Some(now);
        }
        let f = c.compose(&s, now);
        assert_eq!(f.grip_l, 200);
        assert_eq!(f.trig_l, 0);
        assert_eq!(f.trig_r, 0);
    }

    #[test]
    fn pulled_triggers_get_the_level() {
        let s = shared_with(220, 220, [200, 200]);
        let mut c = Composer::new();
        let now = Instant::now();
        {
            s.levels.lock().unwrap().at = Some(now);
        }
        // The output eases in, so look after 60 ms of frames.
        let mut f = c.compose(&s, now);
        for i in 1..=15 {
            let t = now + Duration::from_millis(4 * i);
            s.levels.lock().unwrap().at = Some(t);
            f = c.compose(&s, t);
        }
        assert!(f.trig_l > 100, "left trigger {}", f.trig_l);
        assert!(f.trig_r > 100, "right trigger {}", f.trig_r);
    }

    #[test]
    fn a_long_rumble_is_held_and_a_stop_ends_it() {
        // A game repeats its rumble while it lasts; the frame is held, not
        // faded at 0.4 s, and the game's stop ends it.
        let s = Shared::new(TriggerSettings::default());
        s.levels.lock().unwrap().set(255, 255);
        s.levels.lock().unwrap().at = Some(Instant::now() - Duration::from_secs(2));
        let mut c = Composer::new();
        assert_eq!(c.compose(&s, Instant::now()).grip_l, 255);
        // The kernel's stop event sets zero, and that ends it.
        s.levels.lock().unwrap().set(0, 0);
        assert_eq!(c.compose(&s, Instant::now()).grip_l, 0);
    }

    #[test]
    fn frame_bytes_are_the_documented_packet() {
        let f = rumble_frame(0xC0, 0x80, 0x20, 0x10);
        // report id, magic, command, length, four levels, checksum
        // The vendor node takes a leading zero, not the Apex 5's 0x03; with 0x03 the
        // pad accepts the write and does nothing, which is the bug this pins.
        assert_eq!(&f[..5], &[0x00, 0x5A, 0xA5, 0x12, 0x06]);
        assert_eq!(&f[5..9], &[0xC0, 0x80, 0x20, 0x10]);
        let sum: u8 = f[3..9].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(f[9], sum);
        assert_eq!(f.len(), 33, "the pad takes a 33-byte report on hidraw");
        assert!(f[10..].iter().all(|b| *b == 0), "padding must stay zero");
    }
}

#[cfg(test)]
mod mode_regressions {
    use super::*;
    #[test]
    fn four_modes_at_rest_and_one_sided_pull() {
        for (enabled, auto, only_pressed, active) in [
            (true,true,false,[true,true]),
            (true,true,true,[false,true]),
            (true,false,false,[false,true]),
            (false,false,false,[false,false]),
        ] {
            let cfg=TriggerSettings{enabled,auto,only_pressed,adaptive:false,click_at:0,..Default::default()};
            let shared=Shared::new(cfg);
            *shared.pos.lock().unwrap()=[0,200];
            shared.levels.lock().unwrap().set(200,200);
            let mut c=Composer::new();
            let f=c.compose(&shared,Instant::now()+Duration::from_millis(50));
            assert_eq!([f.trig_l>0,f.trig_r>0],active);
        }
    }
    #[test]
    fn stock_transition_retries_failed_zero_updates_live_and_stops() {
        let shared=Shared::new(TriggerSettings{auto:false, click_at:0,..Default::default()});
        *shared.pos.lock().unwrap()=[200,200];
        shared.levels.lock().unwrap().set(220,220);
        let stop=Arc::new(AtomicBool::new(false));
        let z=rumble_frame(0,0,0,0);
        let mut calls=0;
        let s=shared.clone();let end=stop.clone();
        std::thread::spawn(move|| {
            let start=Instant::now();
            while start.elapsed()<Duration::from_secs(3) {
                if s.stats.lock().unwrap().frames==2{break}
                std::thread::sleep(Duration::from_millis(10));
            }
            end.store(true,Ordering::Relaxed);
        });
        writer_loop(shared.clone(),stop,|frame|{
            calls+=1;
            match calls {
                1=>assert_eq!(frame,&z[..]),
                2=>{assert_ne!(frame,&z[..]);shared.settings.lock().unwrap().enabled=false;},
                3=>{assert_eq!(frame,&z[..]);return Err("offline".into());},
                _=>assert_eq!(frame,&z[..]),
            }
            Ok(())
        });
        let st=shared.stats.lock().unwrap();
        assert_eq!(calls,5); // startup, nonzero, failed clear, successful clear, shutdown
        assert_eq!(st.frames,2);
        assert_eq!(st.last_frame,[0;4]);
    }
}
