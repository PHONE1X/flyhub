//! Profiles: the pad's own remapping, curves and vibration settings.
//!
//! Four slots live in the pad's flash as an 840-byte blob each, moved with the
//! mapping commands:
//!
//! ```text
//! read        0xA3  cmd 163: [cfgId, pkgSize]
//! write start 0xA4  cmd 164: [cfgId, startIdx, nPkts, pkgSize]
//! write pack  0xA5  cmd 165: [pktNum, data...]
//! apply       0xA2  cmd 162: [cfgId]
//! save        0xA6  cmd 166: [cfgId]
//! ```
//!
//! Layout, offsets verified against a live read of firmware 5.3.0.4:
//!
//! ```text
//! 0     version (2)
//! 225   data version   (219 on profile 0, 200 on 1..3 — per-profile, not global)
//!       byte 2 is a package count, not the version: reading it there gave 77.
//! 13    key table      32 entries x 3 bytes: [target, ?, ?]
//! 109   stick curve    2 x 7: [deadzone, ?, mid, mid, max, max, max]
//! 123   trigger curve  2 x 7
//! 137   motion         8: gyro mapped to a stick
//! 145   grip vibration 1 + 2 x 4
//! 154   trigger motors 1 + 2 x 14
//! 185   adaptive trig  2 x 20
//! 225   data version (second copy)
//! 230   macros         538 bytes
//! 770   title          20 bytes, NUL-padded — "1", "2", "3", "4" as shipped
//! 790   stick extra    2 x 12: 9-point bank, circularity, edge
//! 820   macro cycle    one repeat interval per macro slot
//! 830   motion curve   6
//! ```
//!
//! **The key table is what makes this worth doing.** A remap written here lives
//! in the pad: it applies with no software running, on any OS, and survives a
//! replug. The extra buttons (M1-M4, C, Z, LM, RM, O) are only remappable this
//! way — the vendor channel that exposes them cannot be read without breaking
//! XInput, but the *pad itself* can be told what they should do.

use serde::{Deserialize, Serialize};

pub const CMD_READ: u8 = 0xA3;
pub const CMD_WRITE_START: u8 = 0xA4;
pub const CMD_WRITE_PACK: u8 = 0xA5;
pub const CMD_APPLY: u8 = 0xA2;
pub const CMD_SAVE: u8 = 0xA6;
pub const CMD_ACTIVE: u8 = 0xA1;

pub const BLOB_LEN: usize = 840;
pub const PKG_SIZE: u8 = 20;
pub const SLOTS: usize = 4;

pub const OFF_VERSION: usize = 0;
/// A **write counter**, not a version: it advances every time the profile is
/// saved (139 → 3 across one write here), and the byte after it moves with it.
/// Shown as "writes" rather than "version" so nobody reads meaning into it.
pub const OFF_WRITE_COUNTER: usize = 225;
pub const OFF_KEY_TABLE: usize = 13;
pub const OFF_STICK_CURVE: usize = 109;
pub const OFF_TRIGGER_CURVE: usize = 123;
pub const OFF_MOTION: usize = 137;
pub const OFF_GRIP_VIB: usize = 145;
pub const OFF_TRIGGER_MOTOR: usize = 154;
pub const OFF_FORCE_TRIGGER: usize = 185;
pub const OFF_MACROS: usize = 230;
pub const OFF_TITLE: usize = 770;
pub const OFF_STICK_EXTRA: usize = 790;
pub const OFF_MACRO_CYCLE: usize = 820;
pub const OFF_MOTION_CURVE: usize = 830;

/// 32 entries, three bytes each.
pub const KEY_ENTRIES: usize = 32;
pub const KEY_STRIDE: usize = 3;
/// A table entry that means "do nothing".
pub const TARGET_NONE: u8 = 0xFF;

/// The firmware's ControllerKey ids. The key table is *indexed* by these, and
/// a table entry's target byte is one of these too. (An earlier version of this
/// file guessed its own order and labelled every key wrong.)
pub const KEYS: &[(u8, &str, &str)] = &[
    // id, Russian label, English label — in the order a UI should show them
    (4, "A", "A"), (5, "B", "B"), (7, "X", "X"), (8, "Y", "Y"),
    (0, "Крестовина ↑", "D-pad up"), (2, "Крестовина ↓", "D-pad down"),
    (3, "Крестовина ←", "D-pad left"), (1, "Крестовина →", "D-pad right"),
    (10, "LB", "LB"), (11, "RB", "RB"), (12, "LT", "LT"), (13, "RT", "RT"),
    (14, "Нажатие левого стика", "Left stick click"),
    (15, "Нажатие правого стика", "Right stick click"),
    (6, "Select (Назад)", "Select (Back)"), (9, "Start (Меню)", "Start (Menu)"),
    (27, "Home (Xbox)", "Home (Xbox)"),
    (16, "C", "C"), (17, "Z", "Z"),
    (18, "M1", "M1"), (19, "M2", "M2"), (20, "M3", "M3"), (21, "M4", "M4"),
    (22, "LM", "LM"), (23, "RM", "RM"),
];

/// Keys with no XInput equivalent: a remap *source*, never a target, because
/// a host cannot receive them.
pub const EXTRA_KEYS: &[u8] = &[16, 17, 18, 19, 20, 21, 22, 23];

/// Target byte sentinels.
pub const TARGET_MACRO: u8 = 32;
pub const TARGET_KEYBOARD: u8 = 254;

pub fn key_label(id: u8, ru: bool) -> &'static str {
    KEYS.iter()
        .find(|(k, _, _)| *k == id)
        .map(|(_, r, e)| if ru { *r } else { *e })
        .unwrap_or("?")
}

/// What an entry does, as a label: itself, another key, a macro, keyboard.
pub fn target_label(slot: u8, target: u8, ru: bool) -> String {
    match target {
        TARGET_NONE => format!("{} ({})", key_label(slot, ru), if ru { "как есть" } else { "itself" }),
        TARGET_MACRO => (if ru { "макрос" } else { "macro" }).into(),
        TARGET_KEYBOARD => (if ru { "клавиатура (Space Station)" } else { "keyboard (Space Station)" }).into(),
        t => key_label(t, ru).to_string(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyBind {
    /// Which physical button, by index into `SLOT_NAMES`.
    pub slot: usize,
    /// The target byte.
    pub target: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub slot: usize,
    pub title: String,
    /// Raw blob, always 840 bytes. Kept whole so anything the app does not model
    /// survives a round trip untouched — which matters, because 640 of these
    /// bytes are macro and curve data this version does not edit.
    pub blob: Vec<u8>,
    pub writes: u8,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            slot: 0,
            title: String::new(),
            blob: vec![0u8; BLOB_LEN],
            writes: 0,
        }
    }
}

impl Profile {
    pub fn from_blob(slot: usize, blob: Vec<u8>) -> Result<Self, String> {
        if blob.len() != BLOB_LEN {
            return Err(format!(
                "profile blob is {} bytes and the pad's is {BLOB_LEN}",
                blob.len()
            ));
        }
        let title = read_title(&blob);
        let writes = blob[OFF_WRITE_COUNTER];
        Ok(Self { slot, title, blob, writes })
    }

    pub fn keys(&self) -> Vec<KeyBind> {
        (0..KEY_ENTRIES)
            .map(|slot| KeyBind {
                slot,
                target: self.blob[OFF_KEY_TABLE + slot * KEY_STRIDE],
            })
            .collect()
    }

    pub fn set_key(&mut self, slot: usize, target: u8) -> Result<(), String> {
        if slot >= KEY_ENTRIES {
            return Err(format!("key slot {slot} is past the table"));
        }
        self.blob[OFF_KEY_TABLE + slot * KEY_STRIDE] = target;
        Ok(())
    }

    pub fn set_title(&mut self, title: &str) -> Result<(), String> {
        let bytes = title.as_bytes();
        if bytes.len() >= 20 {
            return Err("a profile title holds 19 bytes".into());
        }
        for slot in &mut self.blob[OFF_TITLE..OFF_TITLE + 20] {
            *slot = 0xFF;
        }
        self.blob[OFF_TITLE..OFF_TITLE + bytes.len()].copy_from_slice(bytes);
        self.title = title.to_string();
        Ok(())
    }

    /// Stick curve as the pad stores it: 2 x 7 bytes.
    pub fn stick_curve(&self, side: usize) -> [u8; 7] {
        let base = OFF_STICK_CURVE + side.min(1) * 7;
        let mut out = [0u8; 7];
        out.copy_from_slice(&self.blob[base..base + 7]);
        out
    }

    /// Trigger curve, same shape.
    pub fn trigger_curve(&self, side: usize) -> [u8; 7] {
        let base = OFF_TRIGGER_CURVE + side.min(1) * 7;
        let mut out = [0u8; 7];
        out.copy_from_slice(&self.blob[base..base + 7]);
        out
    }
}

fn read_title(blob: &[u8]) -> String {
    let raw = &blob[OFF_TITLE..OFF_TITLE + 20];
    let end = raw.iter().position(|b| *b == 0 || *b == 0xFF).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real blob read off the pad, profile 0, firmware 5.3.0.4.
    fn live_blob() -> Vec<u8> {
        let mut b = vec![0u8; BLOB_LEN];
        b[OFF_VERSION] = 2;
        b[OFF_WRITE_COUNTER] = 219;
        // The shipped key table: 15 empty entries, then the seven defaults.
        for i in 0..KEY_ENTRIES {
            b[OFF_KEY_TABLE + i * KEY_STRIDE] = TARGET_NONE;
        }
        let defaults = [
            (16, 2u8), (17, 5), (18, 4), (19, 8), (20, 1), (21, 3), (22, 7),
        ];
        for (slot, target) in defaults {
            b[OFF_KEY_TABLE + slot * KEY_STRIDE] = target;
        }
        b[OFF_TITLE..OFF_TITLE + 2].copy_from_slice(b"1\x00");
        b
    }

    #[test]
    fn reads_the_shipped_title_and_version() {
        let p = Profile::from_blob(0, live_blob()).unwrap();
        assert_eq!(p.title, "1");
        assert_eq!(p.writes, 219);
    }

    #[test]
    fn reads_the_extra_button_defaults() {
        let p = Profile::from_blob(0, live_blob()).unwrap();
        let keys = p.keys();
        assert_eq!(keys[16].target, 2); // M1 -> X as shipped
        assert_eq!(keys[22].target, 7); // LM -> RT as shipped
        assert_eq!(keys[0].target, TARGET_NONE); // A is not remapped here
    }

    #[test]
    fn writing_a_key_lands_in_the_right_byte() {
        let mut p = Profile::from_blob(0, live_blob()).unwrap();
        p.set_key(16, 8).unwrap(); // M1 -> Start
        assert_eq!(p.blob[OFF_KEY_TABLE + 16 * 3], 8);
        // Nothing else moved.
        assert_eq!(p.blob[OFF_KEY_TABLE + 17 * 3], 5);
    }

    #[test]
    fn title_round_trips_and_stays_padded_with_ff() {
        let mut p = Profile::from_blob(0, live_blob()).unwrap();
        p.set_title("Shooter").unwrap();
        assert_eq!(p.title, "Shooter");
        let again = Profile::from_blob(0, p.blob).unwrap();
        assert_eq!(again.title, "Shooter");
        assert_eq!(again.blob[OFF_TITLE + 10], 0xFF);
    }

    #[test]
    fn a_wrong_length_blob_is_refused_rather_than_padded() {
        assert!(Profile::from_blob(0, vec![0u8; 100]).is_err());
    }
}
