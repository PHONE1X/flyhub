//! Compressor, envelope and link-aware duty for low rumble levels.
//! Byte values are requests, never feedback from a physical motor.
use super::{Duration, Frame, Instant, TriggerSettings, MIN_GAP};

#[derive(Default)]
pub(super) struct Envelope {
    previous: [f32; 2],
    kick: [f32; 2],
    at: Option<Instant>,
    held: [u8; 2],
    until: [Option<Instant>; 2],
}

impl Envelope {
    pub fn render(
        &mut self,
        s: &TriggerSettings,
        gl: u8,
        gr: u8,
        pos: [u8; 2],
        now: Instant,
    ) -> Frame {
        let dt = self
            .at
            .replace(now)
            .map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32());
        let decay = (-dt / 0.090).exp();
        let k = s.auto_strength.clamp(0.4, 1.6);
        // 0.4 -> 0.5, 1.0 -> 0.83, 1.6 -> 1.0: the slider visibly walks the
        // trigger output up without making the default feel thin.
        let gain = 1.5 * k / (k + 0.8);
        let cap = f32::from(s.trig_max.clamp(60, 255));
        let g = [f32::from(gl), f32::from(gr)];
        let mut out = [0; 2];
        for i in 0..2 {
            if (s.only_pressed || s.adaptive) && pos[i] < s.rest.max(1) {
                self.previous[i] = 0.0;
                self.kick[i] = 0.0;
                self.held[i] = 0;
                self.until[i] = None;
                continue;
            }
            let level = g[i].max(0.6 * g[1 - i]);
            let old = std::mem::replace(&mut self.previous[i], level);
            if level == 0.0 {
                self.kick[i] = 0.0;
                if self.until[i].is_some_and(|t| now < t) {
                    out[i] = self.held[i];
                } else {
                    self.held[i] = 0;
                    self.until[i] = None;
                }
                continue;
            }
            if old == 0.0 {
                self.until[i] =
                    Some(now + Duration::from_millis(u64::from(s.trig_min_ms.min(250))));
            }
            self.kick[i] = (level - old).max(self.kick[i] * decay);
            // Compress 1..255 into a responsive 0..1 curve: g=8 maps to 0.82
            // and g=51 to 0.96, so weak Proton rumble actually turns the
            // trigger motor (cap 200 -> ~132 steady, ~171 on the onset kick).
            let shape = |x: f32| (x / (x + 4.0)).sqrt();
            let level_norm = 0.70 * shape(level) + 0.30 * shape(self.kick[i]);
            let depth = if s.adaptive {
                let rest = s.rest.clamp(1, 254);
                0.2 + 0.8 * f32::from(pos[i].saturating_sub(rest)) / f32::from(255 - rest)
            } else {
                1.0
            };
            let amp = 42.0 + (cap - 42.0) * gain * depth * level_norm;
            out[i] = amp.round().clamp(42.0, cap) as u8;
            self.held[i] = out[i];
        }
        Frame {
            grip_l: gl,
            grip_r: gr,
            trig_l: out[0],
            trig_r: out[1],
        }
    }
}

// One gate decision per *link* slot. First active slot is on; thereafter
// Bresenham pulse density, not a phase sampled from an unrelated 110 ms PWM.
#[derive(Default)]
pub(super) struct Duty {
    active: [bool; 2],
    credit: [u16; 2],
    pass: [bool; 2],
    next: [Option<Instant>; 2],
}
impl Duty {
    pub fn apply(&mut self, frame: &mut Frame, pct: u8, now: Instant) {
        let pct = u16::from(pct.clamp(10, 100));
        for (i, v) in [&mut frame.trig_l, &mut frame.trig_r]
            .into_iter()
            .enumerate()
        {
            if *v == 0 {
                self.active[i] = false;
                self.next[i] = None;
                continue;
            }
            if !self.active[i] {
                self.active[i] = true;
                self.credit[i] = 100 - pct;
            }
            if self.next[i].is_none_or(|t| now >= t) {
                self.next[i] = Some(now + MIN_GAP);
                self.credit[i] += pct;
                self.pass[i] = self.credit[i] >= 100;
                if self.pass[i] {
                    self.credit[i] -= 100;
                }
            }
            if !self.pass[i] {
                *v = 0;
            }
        }
    }
}
