//! The adaptive-trigger engine.
//!
//! Games only ask for the two grip motors. The pad has four: two more sit in the
//! triggers. This turns the two grip levels into two trigger levels, so the
//! triggers carry a copy of what the grips do — shaped by how far the trigger is
//! pulled:
//!
//! * released  -> silent (a free trigger rattling is the "grainy plastic" feel)
//! * touched   -> a share of the level, so it wakes as the finger lands
//! * full pull -> the whole level, and a detent "click" a little after halfway
//!
//! It is an illusion: these are rumble motors, not DualSense-style force
//! triggers, and nothing here pushes back on the finger.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TriggerSettings {
    pub enabled: bool,
    /// Overall multiplier for both trigger motors.
    pub gain: f32,
    /// Opt in after floor/depth/gain; no synthetic level for a zero output.
    pub manual_lift: bool,
    /// How much of the opposite grip leaks into a trigger.
    pub cross: f32,
    /// Grip levels below this are ignored entirely.
    pub floor: u8,
    /// Trigger position below which the trigger is treated as released (0..255).
    pub rest: u8,
    /// Trigger position at which the trigger reaches full strength (0..255).
    pub full: u8,
    /// Share of the level a released trigger gets. 0 removes the rattle.
    pub idle: f32,
    /// Share of the level a barely-touched trigger gets.
    pub touch: f32,
    /// A detent "click" fires when the trigger passes this depth. 0 disables it.
    ///
    /// Measured on this pad: a *separate* short frame is needed for the click —
    /// a single frame that carries both a trigger level and the click gets its
    /// trigger byte overwritten by the pull-scaled level at the next frame, and
    /// nothing is felt. `click_hold_ms` keeps it on its own.
    pub click_at: u8,
    /// Strength of the detent click (0..255).
    pub click_level: u8,
    /// How long the detent lasts, milliseconds.
    pub click_ms: u32,
    /// How long the click frame is repeated after the detent, in ms.
    pub click_hold_ms: u32,
    /// A rise of this much within ~50 ms counts as an impact and punches both
    /// triggers to full for `accent_ms`.
    pub accent_jump: u8,
    pub accent_ms: u32,
    /// Fire the detent on every pull, not only while a game is vibrating.
    /// Off keeps menus silent; on makes the trigger feel mechanical everywhere.
    pub click_always: bool,
    /// Automatic mode: the triggers are driven by what the game's rumble
    /// *does* (hits, shots, impacts) rather than its level, and the sliders
    /// above (gain, cross, floor, depth, accent) are ignored.
    pub auto: bool,
    /// Auto mode intensity, 0.4..1.6. 1.0 is the tuned default.
    pub auto_strength: f32,
    /// Drive the motors from the game's sound too (impacts, shots, blasts),
    /// fed by the user-side audio service.
    pub audio: bool,
    /// Audio-driven intensity, 0.3..2.0.
    pub audio_strength: f32,
    /// "Pseudo-adaptive" triggers: strength follows the pull depth, a released
    /// trigger is silent, and the detent click fires. Off: the triggers follow
    /// the game whether they are pressed or not.
    pub adaptive: bool,
    /// Highest level the triggers get in auto mode. Steady levels do not rattle;
    /// on/off swings above ~130 do.
    pub trig_max: u8,
    /// Share of link slots allowed on during a continuous request (10..100%).
    pub trig_duty: u8,
    /// A hit shorter than this is still held this long, so a tap is felt.
    pub trig_min_ms: u32,
    /// Auto, but the triggers only rumble while pressed.
    pub only_pressed: bool,
}

impl Default for TriggerSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            gain: 1.0,
            manual_lift: false,
            cross: 0.6,
            floor: 4,
            rest: 6,
            full: 150,
            idle: 0.0,
            touch: 0.45,
            click_at: 150,
            click_level: 220,
            click_ms: 22,
            click_hold_ms: 90,
            accent_jump: 70,
            accent_ms: 60,
            click_always: true,
            auto: true,
            auto_strength: 1.0,
            audio: false,
            audio_strength: 1.0,
            adaptive: false,
            trig_max: 130,
            trig_duty: 100,
            trig_min_ms: 90,
            only_pressed: false,
        }
    }
}

/// Lifts quiet levels so the middle of the range feels livelier; the maximum is
/// unchanged.
fn lift(v: f32) -> u8 {
    let v = v.clamp(0.0, 255.0);
    (v + (v * (255.0 - v)) / 510.0).round().clamp(0.0, 255.0) as u8
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Frame {
    pub grip_l: u8,
    pub grip_r: u8,
    pub trig_l: u8,
    pub trig_r: u8,
}

impl TriggerSettings {
    fn depth(&self, pos: u8) -> f32 {
        if pos <= self.rest {
            return self.idle;
        }
        let span = (self.full.saturating_sub(self.rest)).max(1) as f32;
        let x = ((pos - self.rest) as f32 / span).min(1.0);
        self.touch + (1.0 - self.touch) * x
    }

    /// One frame from the game's two levels, the trigger depths and any active
    /// accent / detent timers.
    pub fn frame(
        &self,
        grip_l: u8,
        grip_r: u8,
        pos: [u8; 2],
        accent_active: bool,
        click_active: [bool; 2],
    ) -> Frame {
        if !self.enabled {
            return Frame { grip_l, grip_r, trig_l: 0, trig_r: 0 };
        }
        let (mut l, mut r) = if grip_l.max(grip_r) < self.floor {
            (0.0f32, 0.0f32)
        } else {
            (
                lift(grip_l as f32 * self.gain).max(lift(grip_r as f32 * self.cross * self.gain)) as f32,
                lift(grip_r as f32 * self.gain).max(lift(grip_l as f32 * self.cross * self.gain)) as f32,
            )
        };
        if accent_active {
            l = 255.0;
            r = 255.0;
        }
        let mut out = [l, r];
        for i in 0..2 {
            out[i] *= self.depth(pos[i]);
            if self.manual_lift && out[i] > 0.0 {
                out[i] = 42.0 + 213.0 * (out[i].min(255.0) / 255.0).sqrt();
            }
            if click_active[i] {
                out[i] = out[i].max(self.click_level as f32);
            }
        }
        Frame {
            grip_l,
            grip_r,
            trig_l: out[0].clamp(0.0, 255.0) as u8,
            trig_r: out[1].clamp(0.0, 255.0) as u8,
        }
    }
}

/// Rising-edge detector for the detent. Keeps per-trigger state between frames.
#[derive(Debug)]
pub struct Detent {
    armed: [bool; 2],
}

impl Default for Detent { fn default() -> Self { Self::new() } }

impl Detent {
    pub fn new() -> Self {
        Self { armed: [true, true] }
    }

    /// `Some(side)` when this move should click.
    pub fn update(&mut self, side: usize, pos: u8, click_at: u8, game_active: bool) -> bool {
        if click_at == 0 {
            return false;
        }
        if pos <= click_at.saturating_sub(30) {
            self.armed[side] = true;
        } else if pos >= click_at && self.armed[side] && game_active {
            self.armed[side] = false;
            return true;
        }
        false
    }

    pub fn disarm(&mut self) {
        self.armed = [true, true];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn released_trigger_is_silent() {
        let s = TriggerSettings::default();
        let f = s.frame(200, 180, [0, 0], false, [false, false]);
        assert_eq!(f.grip_l, 200);
        assert_eq!(f.trig_l, 0);
        assert_eq!(f.trig_r, 0);
    }

    #[test]
    fn full_pull_reaches_the_level() {
        let s = TriggerSettings::default();
        let f = s.frame(200, 200, [255, 255], false, [false, false]);
        assert!(f.trig_l > 200, "got {}", f.trig_l);
    }

    #[test]
    fn detent_fires_once_per_pull() {
        let mut d = Detent::new();
        assert!(!d.update(0, 140, 150, true));
        assert!(d.update(0, 152, 150, true));
        assert!(!d.update(0, 160, 150, true));
        assert!(!d.update(0, 40, 150, true));
        assert!(d.update(0, 151, 150, true));
        // no click in the menu, where the game is not vibrating
        let mut d = Detent::new();
        assert!(!d.update(1, 160, 150, false));
    }
}
