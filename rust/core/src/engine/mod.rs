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
//! Shaping is shared. The input path and any competing hardware writers differ.

pub mod daemon;
mod motor;
#[cfg(test)]
mod rumble_tests;

#[cfg(target_os = "linux")]
pub mod linux;

/// Is anything that could ask for rumble running? A game under Proton is a
/// reaper/SteamLaunch pair. No game, no rumble — that is what stops a stuck
/// level from buzzing forever after a crash.
#[cfg(target_os = "linux")]
pub fn game_process_running() -> bool {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return true;
    };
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

/// Measured on this machine: the pad is not on a cable — it talks over the
/// 2.4 GHz dongle that sits inside the dock's USB hub. Every rumble frame shares
/// that link with the input reports, so a high write rate shows up as a pad that
/// blinks amber ("searching") and loses input. 60 ms (about 16 a second) keeps
/// the rumble smooth and the link clear.
pub const MIN_GAP: Duration = Duration::from_millis(60);
/// A click is not an exception to the wireless budget.
pub const CLICK_GAP: Duration = MIN_GAP;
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
    pub kernel_u16: Option<[u16; 2]>,
    pub at: Option<Instant>,
    pub nonzero: Option<([u8; 2], Instant)>,
}

impl Levels {
    /// `strong` is the heavy motor (left grip), `weak` the light one (right),
    /// exactly as `ff_effect` and XInput name them.
    pub fn set(&mut self, strong: u8, weak: u8) {
        self.kernel_u16 = None;
        self.grip_l = strong;
        self.grip_r = weak;
        let at = Instant::now();
        self.at = Some(at);
        if strong.max(weak) > 0 {
            self.nonzero = Some(([strong, weak], at));
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Stats {
    pub rumble_api: u8,
    pub game: [u8; 2],
    pub kernel_u16: Option<[u16; 2]>,
    pub game_age_ms: Option<u64>,
    pub game_nonzero: [u8; 2],
    pub game_nonzero_age_ms: Option<u64>,
    pub requested: [u8; 4],
    pub writer_age_ms: Option<u64>,
    pub write_age_ms: Option<u64>,
    pub last_effect: [u8; 2],
    pub effect_age_ms: Option<u64>,
    pub write_errors: u64,
    pub write_error: Option<String>,
    pub synthetic: bool,
    #[serde(skip)]
    pub writer_at: Option<Instant>,
    #[serde(skip)]
    pub written_at: Option<Instant>,
    #[serde(skip)]
    pub effect_at: Option<Instant>,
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
    /// Counter of source events, not of physical writes. A competing packet
    /// might replace our levels; retain one resend until a link slot is free.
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

impl Shared {
    pub fn snapshot(&self) -> Stats {
        let mut st = self.stats.lock().unwrap().clone();
        let levels = self.levels.lock().unwrap().clone();
        let now = Instant::now();
        let age =
            |at: Option<Instant>| at.map(|t| now.saturating_duration_since(t).as_millis() as u64);
        st.rumble_api = 2;
        st.pos = *self.pos.lock().unwrap();
        st.triggers_ok = self.triggers_ok.load(Ordering::Relaxed);
        st.game = [levels.grip_l, levels.grip_r];
        st.kernel_u16 = levels.kernel_u16;
        st.game_age_ms = age(levels.at);
        if let Some((g, t)) = levels.nonzero {
            st.game_nonzero = g;
            st.game_nonzero_age_ms = age(Some(t));
        }
        st.synthetic = self.test.lock().unwrap().is_some_and(|x| now < x.0);
        st.writer_age_ms = age(st.writer_at);
        st.write_age_ms = age(st.written_at);
        st.effect_age_ms = age(st.effect_at);
        st
    }
}

/// Builds the requested frame. Transport pacing is a separate stage.
#[derive(Default)]
pub struct Composer {
    detent: Detent,
    accent_until: Option<Instant>,
    click_until: [Option<Instant>; 2],
    last_level: u8,
    last_level_at: Option<Instant>,
    envelope: motor::Envelope,
}

impl Composer {
    pub fn new() -> Self {
        Self {
            detent: Detent::new(),
            ..Default::default()
        }
    }

    fn auto_frame(
        &mut self,
        s: &TriggerSettings,
        gl: u8,
        gr: u8,
        pos: [u8; 2],
        now: Instant,
    ) -> Frame {
        self.envelope.render(s, gl, gr, pos, now)
    }

    pub fn compose(&mut self, shared: &Shared, now: Instant) -> Frame {
        let s = shared.settings.lock().unwrap().clone();
        self.render(shared, &s, now)
    }

    fn render(&mut self, shared: &Shared, s: &TriggerSettings, now: Instant) -> Frame {
        if !s.enabled || !shared.enabled.load(Ordering::Relaxed) {
            *self = Self::new();
            return Frame::default();
        }
        let l = shared.levels.lock().unwrap().clone();
        let fresh =
            l.at.is_some_and(|t| now.saturating_duration_since(t) <= SILENCE);
        let mut gl = if fresh { l.grip_l } else { 0 };
        let mut gr = if fresh { l.grip_r } else { 0 };
        let (raw_l, raw_r) = (gl, gr);
        let mut pos = *shared.pos.lock().unwrap();
        let mut extra = false;
        if s.audio && s.auto {
            let (a, b, t) = *shared.audio.lock().unwrap();
            if now.saturating_duration_since(t) < Duration::from_millis(150) && a.max(b) > 0 {
                gl = gl.max(a);
                gr = gr.max(b);
                extra = true;
            }
        }
        let test = *shared.test.lock().unwrap();
        if let Some((until, level, pull)) = test {
            if now < until {
                gl = level;
                gr = level;
                extra = true;
                if pull {
                    let start = *shared.test_start.lock().unwrap();
                    let k = now.saturating_duration_since(start).as_secs_f32() / 0.45;
                    pos = [(6.0 + 249.0 * k.min(1.0)) as u8; 2];
                }
            } else {
                let mut slot = shared.test.lock().unwrap();
                if slot.is_some_and(|x| x.0 <= now) {
                    *slot = None;
                }
            }
        }
        // Never revive expired game grips through the audio, click or test path.
        // A non-zero event with no stop must not leave a tail past SILENCE.
        if !fresh && !extra && l.grip_l.max(l.grip_r) > 0 {
            self.envelope = Default::default();
            if !s.click_always {
                self.click_until = [None, None];
            }
        }
        let active = gl.max(gr) > 0;
        let mut frame = if s.auto {
            let f = self.auto_frame(s, gl, gr, pos, now);
            Frame {
                grip_l: raw_l,
                grip_r: raw_r,
                ..f
            }
        } else if active {
            if s.accent_jump > 0
                && gl.max(gr).saturating_sub(self.last_level) >= s.accent_jump
                && self
                    .last_level_at
                    .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(70))
            {
                self.accent_until = Some(now + Duration::from_millis(u64::from(s.accent_ms)));
            }
            self.last_level = gl.max(gr);
            self.last_level_at = Some(now);
            s.frame(
                gl,
                gr,
                pos,
                self.accent_until.is_some_and(|t| now < t),
                [false; 2],
            )
        } else {
            self.accent_until = None;
            self.last_level = 0;
            self.last_level_at = Some(now);
            Frame::default()
        };
        // Merge a detent on its own side only. No zeroing of the other side.
        // Explicit click_always is an independent, user-selected input.
        let click_at = if s.auto && !s.adaptive { 0 } else { s.click_at };
        for (i, v) in [&mut frame.trig_l, &mut frame.trig_r]
            .into_iter()
            .enumerate()
        {
            let released = s.auto && (s.only_pressed || s.adaptive) && pos[i] < s.rest.max(1);
            if self
                .detent
                .update(i, pos[i], click_at, !released && (active || s.click_always))
            {
                let ms = s.click_hold_ms.max(s.click_ms).clamp(70, 250);
                self.click_until[i] = Some(now + Duration::from_millis(u64::from(ms)));
            }
            if released || click_at == 0 {
                self.click_until[i] = None;
            }
            if self.click_until[i].is_some_and(|t| now < t) {
                let lvl = if s.auto {
                    s.click_level.min(s.trig_max.clamp(60, 255))
                } else {
                    s.click_level
                };
                *v = (*v).max(lvl);
            }
        }
        frame
    }
}

/// Single-writer transport. All attempts (including retries, 200+ and clear)
/// are spaced from completion of the previous write, not from its start.
struct Transport<F> {
    send: F,
    last: Option<Frame>,
    attempted: Option<Instant>,
    clear_attempts: u8,
    resend: bool,
    sequence: u64,
    duty: motor::Duty,
}
impl<F: FnMut(&[u8]) -> Result<(), String>> Transport<F> {
    fn new(send: F) -> Self {
        Self {
            send,
            last: None,
            attempted: None,
            clear_attempts: 0,
            resend: false,
            sequence: 0,
            duty: Default::default(),
        }
    }
    fn ready(&self, now: Instant) -> bool {
        self.attempted
            .is_none_or(|t| now.saturating_duration_since(t) >= MIN_GAP)
    }
    fn write(&mut self, shared: &Shared, f: Frame, factory: bool) -> bool {
        let bytes = [f.grip_l, f.grip_r, f.trig_l, f.trig_r];
        let result = (self.send)(&rumble_frame(bytes[0], bytes[1], bytes[2], bytes[3]));
        let now = Instant::now();
        self.attempted = Some(now);
        let mut st = shared.stats.lock().unwrap();
        if f != Frame::default() {
            self.clear_attempts = 3;
        }
        if let Err(e) = result {
            self.last = None;
            st.write_errors += 1;
            st.write_error = Some(if factory {
                format!("factory zero failed: {e}")
            } else {
                e
            });
            return false;
        }
        self.last = Some(f);
        if f == Frame::default() {
            self.clear_attempts = 0;
        }
        self.resend = false;
        st.frames += 1;
        st.last_frame = bytes;
        st.written_at = Some(now);
        if f.trig_l.max(f.trig_r) > 0 {
            st.last_effect = [f.trig_l, f.trig_r];
            st.effect_at = Some(now);
        }
        st.write_error = None;
        true
    }
    fn observe(&mut self, sequence: u64) -> bool {
        let event = self.sequence != sequence;
        self.sequence = sequence;
        self.resend |= event;
        event
    }
    fn due(&mut self, mut f: Frame, cfg: &TriggerSettings, now: Instant) -> Option<Frame> {
        // Do not advance duty before there is a slot on the physical link.
        if !self.ready(now) {
            return None;
        }
        if cfg.auto {
            self.duty.apply(&mut f, cfg.trig_duty, now);
        }
        let live = f.trig_l.max(f.trig_r) > 0;
        let refresh = live
            && self
                .attempted
                .is_some_and(|t| now.saturating_duration_since(t) >= REFRESH);
        if !live {
            self.resend = false;
        }
        (self.last != Some(f) || refresh || self.resend).then_some(f)
    }
}

pub fn writer_loop<F>(shared: Arc<Shared>, stop: Arc<AtomicBool>, send: F)
where
    F: FnMut(&[u8]) -> Result<(), String>,
{
    let mut composer = Composer::new();
    let mut link = Transport::new(send);
    let mut previous = None;
    // Do not poke the device at all if FlyHub starts in factory mode.
    let enabled = shared.settings.lock().unwrap().enabled;
    if enabled {
        link.write(&shared, Frame::default(), false);
    }
    while !stop.load(Ordering::Relaxed) {
        if link.observe(shared.event_seq.load(Ordering::Relaxed)) {
            // Heuristic only: an input trace is not a USB completion.
            #[cfg(target_os = "linux")]
            std::thread::sleep(Duration::from_millis(2));
        }
        let cfg = shared.settings.lock().unwrap().clone();
        if previous.as_ref() != Some(&cfg) {
            previous = Some(cfg.clone());
            composer = Composer::new();
            link.duty = Default::default();
        }
        let now = Instant::now();
        let f = if cfg.enabled {
            composer.render(&shared, &cfg, now)
        } else {
            Frame::default()
        };
        {
            let mut st = shared.stats.lock().unwrap();
            st.writer_at = Some(now);
            st.requested = [f.grip_l, f.grip_r, f.trig_l, f.trig_r];
        }
        if !cfg.enabled {
            *shared.test.lock().unwrap() = None;
            if link.clear_attempts > 0 && link.ready(now) {
                link.clear_attempts -= 1;
                if !link.write(&shared, Frame::default(), true) {
                    std::thread::sleep(Duration::from_millis(400));
                }
            }
            std::thread::sleep(Duration::from_millis(12));
            continue;
        }
        if let Some(frame) = link.due(f, &cfg, now) {
            // A profile may have changed while calculating this candidate.
            let same = *shared.settings.lock().unwrap() == cfg;
            if same && !link.write(&shared, frame, false) {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    if link.clear_attempts > 0 {
        if let Some(t) = link.attempted {
            std::thread::sleep(MIN_GAP.saturating_sub(t.elapsed()));
        }
        link.write(&shared, Frame::default(), true);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_motor_tail_after_release_or_disconnect() {
        let mut c = super::Composer::new();
        let s = crate::proto::triggers::TriggerSettings {
            auto: true,
            only_pressed: true,
            trig_duty: 100,
            trig_min_ms: 250,
            ..Default::default()
        };
        let t = std::time::Instant::now() + std::time::Duration::from_millis(50);
        assert!(c.auto_frame(&s, 255, 255, [255, 255], t).trig_l > 0);
        let f = c.auto_frame(
            &s,
            255,
            255,
            [0, 255],
            t + std::time::Duration::from_millis(4),
        );
        assert_eq!(f.trig_l, 0);
        assert!(f.trig_r > 0);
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
            (true, true, false, [true, true]),
            (true, true, true, [false, true]),
            (true, false, false, [false, true]),
            (false, false, false, [false, false]),
        ] {
            let cfg = TriggerSettings {
                enabled,
                auto,
                only_pressed,
                adaptive: false,
                click_at: 0,
                ..Default::default()
            };
            let shared = Shared::new(cfg);
            *shared.pos.lock().unwrap() = [0, 200];
            shared.levels.lock().unwrap().set(200, 200);
            let mut c = Composer::new();
            let f = c.compose(&shared, Instant::now() + Duration::from_millis(50));
            assert_eq!([f.trig_l > 0, f.trig_r > 0], active);
        }
    }
    #[test]
    fn stock_transition_retries_failed_zero_updates_live_and_stops() {
        let shared = Shared::new(TriggerSettings {
            auto: false,
            click_at: 0,
            ..Default::default()
        });
        *shared.pos.lock().unwrap() = [200, 200];
        shared.levels.lock().unwrap().set(220, 220);
        let stop = Arc::new(AtomicBool::new(false));
        let z = rumble_frame(0, 0, 0, 0);
        let mut calls = 0;
        let s = shared.clone();
        let end = stop.clone();
        std::thread::spawn(move || {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(3) {
                if s.stats.lock().unwrap().frames == 3 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            end.store(true, Ordering::Relaxed);
        });
        writer_loop(shared.clone(), stop, |frame| {
            calls += 1;
            match calls {
                1 => assert_eq!(frame, &z[..]),
                2 => {
                    assert_ne!(frame, &z[..]);
                    shared.settings.lock().unwrap().enabled = false;
                }
                3 => {
                    assert_eq!(frame, &z[..]);
                    return Err("offline".into());
                }
                _ => assert_eq!(frame, &z[..]),
            }
            Ok(())
        });
        let st = shared.stats.lock().unwrap();
        assert_eq!(calls, 4); // startup, nonzero, failed clear, successful clear; no duplicate on exit
        assert_eq!(st.frames, 3);
        assert_eq!(st.last_frame, [0; 4]);
    }
}
