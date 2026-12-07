//! The pad's own lighting, which is the only place the low-charge blink can be
//! silenced.
//!
//! Lighting is stored on the pad exactly like a mapping profile, as a 167/168/169
//! blob: `read 167 [cfgId, pkgSize]`, `write start 168 [cfgId, start, nPkts,
//! pkgSize]`, `write pack 169 [pktNum, data…]`.
//!
//! ```text
//! 0..2   version, little endian (0x0300 seen)
//! 2      click feedback
//! 3      loop start frame
//! 4      loop end frame
//! 5      cycle time       (bigger is slower)
//! 6      brightness
//! 7      LED count        (12 on an Apex 5; the Vader's ring differs)
//! 8      mode
//! 9      grip sync        (the lights react to rumble — this is the rumble switch)
//! 10..20 reserved
//! 20..   frames of `LED count` LEDs, 3 bytes each
//! ```
//!
//! **The frames are the effect.** The pad has no animation generator: it plays
//! the stored frames, cycling `loop_start..loop_end` every `cycle_time`. So
//! "light off" is one black frame at brightness 0 — not a mode byte.
//!
//! **The low-charge blink is not in this blob.** The red blink at 20% is drawn
//! by the pad's own LED controller, and nothing in the SDK, the Space Station
//! UI or the A0 register space turns it off. What does work is keeping the
//! lighting off, which is what this module offers as a switch: with the LED
//! controller given a black frame the blink has nothing to blink on. That is an
//! empirical answer and the page says so.

use serde::{Deserialize, Serialize};

pub const CMD_READ: u8 = 167;
pub const CMD_WRITE_START: u8 = 168;
pub const CMD_WRITE_PACK: u8 = 169;

pub const OFF_VERSION: usize = 0;
pub const OFF_CLICK_FEEDBACK: usize = 2;
pub const OFF_LOOP_START: usize = 3;
pub const OFF_LOOP_END: usize = 4;
pub const OFF_LOOP_TIME: usize = 5;
pub const OFF_BRIGHTNESS: usize = 6;
pub const OFF_LED_COUNT: usize = 7;
pub const OFF_MODE: usize = 8;
pub const OFF_GRIP_SYNC: usize = 9;
pub const OFF_FRAMES: usize = 20;

pub const EFFECT_OFF: u8 = 0;
pub const EFFECT_BREATHING: u8 = 3;
pub const EFFECT_STATIC_SINGLE: u8 = 4;
pub const EFFECT_RAINBOW: u8 = 6;
pub const EFFECT_WAVE: u8 = 7;
pub const EFFECT_CUSTOM: u8 = 99;

/// The Apex 5 ships this as its frame geometry; the Vader's ring is reported by
/// the blob itself and never assumed.
pub const DEFAULT_LEDS_PER_FRAME: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PadLighting {
    pub brightness: u8,
    pub led_count: u8,
    pub mode: u8,
    /// The lights react to rumble.
    pub grip_sync: bool,
    pub click_feedback: bool,
    pub cycle_time: u8,
    pub loop_start: u8,
    pub loop_end: u8,
    /// Frames, each one colour per LED.
    pub frames: Vec<Vec<(u8, u8, u8)>>,
}

impl Default for PadLighting {
    fn default() -> Self {
        Self {
            brightness: 50,
            led_count: DEFAULT_LEDS_PER_FRAME as u8,
            mode: EFFECT_WAVE,
            grip_sync: true,
            click_feedback: false,
            cycle_time: 3,
            loop_start: 0,
            loop_end: 9,
            frames: Vec::new(),
        }
    }
}

impl PadLighting {
    /// A single all-black frame at zero brightness: the switch that silences the
    /// pad completely, blink included.
    pub fn off() -> Self {
        Self {
            brightness: 0,
            led_count: DEFAULT_LEDS_PER_FRAME as u8,
            mode: EFFECT_OFF,
            grip_sync: false,
            click_feedback: false,
            cycle_time: 1,
            loop_start: 0,
            loop_end: 0,
            frames: vec![vec![(0, 0, 0); DEFAULT_LEDS_PER_FRAME]],
        }
    }

    /// Whether this config is "off".
    ///
    /// Brightness zero is the whole of it: the pad sends no light at any mode,
    /// and the frames it keeps are whatever was there before, so requiring them
    /// to be black would call a genuinely dark pad lit.
    pub fn is_off(&self) -> bool {
        self.brightness == 0 || self.mode == EFFECT_OFF
    }

    pub fn led_count(&self) -> usize {
        let stored = self.led_count as usize;
        if stored > 0 {
            return stored;
        }
        self.frames.first().map(|f| f.len()).unwrap_or(DEFAULT_LEDS_PER_FRAME)
    }

    /// Serialise into the blob the pad stores, byte for byte.
    pub fn to_blob(&self) -> Vec<u8> {
        let leds = self.led_count();
        let mut out = Vec::with_capacity(OFF_FRAMES + leds * 3 * self.frames.len());
        out.extend_from_slice(&(0x0300u16 & 0xFF).to_le_bytes()[..1]);
        out.push(((0x0300u16 >> 8) & 0xFF) as u8);
        out.push(self.click_feedback as u8);
        out.push(self.loop_start);
        out.push(self.loop_end);
        out.push(self.cycle_time);
        out.push(self.brightness);
        out.push(leds as u8);
        out.push(self.mode);
        out.push(self.grip_sync as u8);
        out.resize(OFF_FRAMES, 0);
        for frame in &self.frames {
            for i in 0..leds {
                let (r, g, b) = frame.get(i).copied().unwrap_or((0, 0, 0));
                out.extend_from_slice(&[r, g, b]);
            }
        }
        out
    }

    /// Read a blob back. LED count and frame count come from the data, never
    /// from the layout of the Apex 5.
    pub fn from_blob(blob: &[u8]) -> Option<Self> {
        if blob.len() < OFF_FRAMES + 3 {
            return None;
        }
        let led_count = blob[OFF_LED_COUNT].max(1) as usize;
        let stride = led_count * 3;
        let payload = &blob[OFF_FRAMES..];
        let frames: Vec<Vec<(u8, u8, u8)>> = payload
            .chunks_exact(stride)
            .map(|chunk| {
                chunk
                    .chunks_exact(3)
                    .map(|c| (c[0], c[1], c[2]))
                    .collect()
            })
            .collect();
        Some(Self {
            brightness: blob[OFF_BRIGHTNESS],
            led_count: led_count as u8,
            mode: blob[OFF_MODE],
            grip_sync: blob[OFF_GRIP_SYNC] != 0,
            click_feedback: blob[OFF_CLICK_FEEDBACK] != 0,
            cycle_time: blob[OFF_LOOP_TIME],
            loop_start: blob[OFF_LOOP_START],
            loop_end: blob[OFF_LOOP_END],
            frames,
        })
    }

    /// A static colour over the whole ring.
    pub fn solid(colour: (u8, u8, u8), brightness: u8, leds: usize) -> Self {
        Self {
            brightness,
            led_count: leds as u8,
            mode: EFFECT_STATIC_SINGLE,
            grip_sync: false,
            click_feedback: false,
            cycle_time: 1,
            loop_start: 0,
            loop_end: 0,
            frames: vec![vec![colour; leds]],
        }
    }

    /// Frames from a hue sweep, cycling.
    pub fn rainbow(brightness: u8, leds: usize, frames: usize) -> Self {
        let count = frames.max(1);
        let frames: Vec<Vec<(u8, u8, u8)>> = (0..count)
            .map(|f| {
                (0..leds)
                    .map(|i| {
                        let hue = (f as f32 / count as f32 + i as f32 / leds as f32) % 1.0;
                        hsv_to_rgb(hue, 1.0, 1.0)
                    })
                    .collect()
            })
            .collect();
        Self {
            brightness,
            led_count: leds as u8,
            mode: EFFECT_RAINBOW,
            grip_sync: true,
            click_feedback: false,
            cycle_time: 2,
            loop_start: 0,
            loop_end: count.saturating_sub(1) as u8,
            frames,
        }
    }
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let i = (h * 6.0).floor() as i32;
    let f = h * 6.0 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    (
        (r * 255.0) as u8,
        (g * 255.0) as u8,
        (b * 255.0) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_round_trips() {
        let lit = PadLighting::solid((10, 20, 30), 40, 12);
        let blob = lit.to_blob();
        let back = PadLighting::from_blob(&blob).expect("parse");
        assert_eq!(back.brightness, 40);
        assert_eq!(back.led_count, 12);
        assert_eq!(back.frames, lit.frames);
        assert_eq!(back.mode, EFFECT_STATIC_SINGLE);
    }

    #[test]
    fn off_is_recognised_as_off() {
        let off = PadLighting::off();
        assert!(off.is_off());
        let blob = off.to_blob();
        assert!(PadLighting::from_blob(&blob).unwrap().is_off());
        assert!(!PadLighting::rainbow(60, 12, 4).is_off());
    }

    #[test]
    fn from_blob_derives_frame_count_instead_of_assuming() {
        // Three frames of 5 LEDs is a valid blob even though the Apex 5 has 12.
        let lit = PadLighting {
            frames: vec![vec![(1, 2, 3); 5]; 3],
            led_count: 5,
            ..PadLighting::default()
        };
        let back = PadLighting::from_blob(&lit.to_blob()).unwrap();
        assert_eq!(back.frames.len(), 3);
        assert_eq!(back.frames[0].len(), 5);
    }
}
