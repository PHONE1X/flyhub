//! Dock contact confirmation and the modified CD2 stock charge wave.
//!
//! The 1,934-byte asset contains only the palette, three 31-step masks and row
//! offsets extracted from CD2 firmware 0.0.3.9 (addresses A330, A518, A6EC,
//! A8DC, AAC0; application base 5000). No firmware executable is bundled.
//! See flydigi-dock/stock_charge.py for the original table analysis.

use flyhub_core::proto::{dock::DockStatus, pad::ROW_LENGTHS};

const LIVE_FILE: &str = "dock-charge-live.json";
const TABLES: &[u8; 1934] = include_bytes!("../assets/stock-charge-tables.bin");
const PALETTE: usize = 0;
const MASK3: usize = 486;
const MASK2: usize = MASK3 + 468;
const MASK1: usize = MASK2 + 496;
const SHIFT: usize = MASK1 + 468;
const FLOOR: (u8, u8, u8) = (18, 18, 18);
const CREST: (u8, u8, u8) = (3, 52, 112);

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ChargeLive {
    active: bool,
    at: u64,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|t| t.as_secs()).unwrap_or(0)
}

pub fn publish(active: bool) {
    let _ = crate::save_json(LIVE_FILE, &ChargeLive { active, at: now() });
}

/// The separate music process must yield while the charge animation owns the
/// dock. Stale state from a dead keeper expires rather than blocking music.
pub fn active() -> bool {
    let text = std::fs::read_to_string(crate::config_dir().join(LIVE_FILE)).ok();
    text.and_then(|s| serde_json::from_str::<ChargeLive>(&s).ok())
        .is_some_and(|s| s.active && now().saturating_sub(s.at) <= 25)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seat {
    Empty,
    Charging(u8), // CD2 report S=1..6, not a percent
    Full,
}

fn classify(status: DockStatus) -> Option<Seat> {
    if status.charging && (1..=6).contains(&status.level) {
        Some(Seat::Charging(status.level))
    } else if status.full_hint {
        Some(Seat::Full)
    } else if !status.charging {
        // F=1 can persist over the wireless receiver after the controller
        // leaves the dock (observed 00/05/01 on removal). It is NOT proof of
        // charge/contact. Treat A=0 below full as "not charging" so a later
        // real A=1 can be acknowledged even if the pad stayed powered on.
        Some(Seat::Empty)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub seat: Seat,
    /// Only a stable, known empty -> seated transition confirms a fresh dock.
    /// Booting while already docked must not produce a misleading signal.
    pub confirm: bool,
}

#[derive(Default)]
pub struct SeatTracker {
    current: Option<Seat>,
    candidate: Option<Seat>,
    repeats: u8,
}

impl SeatTracker {
    pub fn current(&self) -> Option<Seat> {
        self.current
    }

    pub fn observe(&mut self, status: DockStatus) -> Option<Change> {
        let Some(mut next) = classify(status) else {
            self.candidate = None;
            self.repeats = 0;
            return None;
        };
        // 00/06/01 without a previously confirmed charge is ambiguous: an
        // already-full controller held near the dongle reports the same bytes.
        // Never announce or upload a 50-frame picture from that alone.
        if next == Seat::Full && !matches!(self.current, Some(Seat::Charging(_) | Seat::Full)) {
            next = Seat::Empty;
        }
        if self.candidate == Some(next) {
            self.repeats = self.repeats.saturating_add(1);
        } else {
            self.candidate = Some(next);
            self.repeats = 1;
        }
        if self.repeats < 2 || self.current == Some(next) {
            return None;
        }
        // Battery reports at the top step may flicker. Never downgrade a
        // charged pad or redraw the entire animation for a one-step dip.
        if matches!(self.current, Some(Seat::Full)) && matches!(next, Seat::Charging(_)) {
            return None;
        }
        if let (Some(Seat::Charging(old)), Seat::Charging(new)) = (self.current, next) {
            if new < old {
                return None;
            }
        }
        let confirm = self.current == Some(Seat::Empty) && matches!(next, Seat::Charging(_));
        self.current = Some(next);
        Some(Change { seat: next, confirm })
    }
}

pub fn stock_frames(level: u8) -> Vec<Vec<(u8, u8, u8)>> {
    let battery = level.clamp(1, 6) as i32 - 1;
    let dark = match battery * 2 - 3 {
        i @ 0..=7 => [14, 12, 10, 8, 6, 4, 2, 0][i as usize],
        _ => 16,
    };
    // At 100% the firmware leaves the picture frozen. The modified edition
    // keeps the wave alive in the top two rows.
    let dark = if dark == 0 { 2 } else { dark };
    (0..31).map(|step| {
        let mut frame: Vec<(u8, u8, u8)> = TABLES[PALETTE..MASK3]
            .chunks_exact(3).map(|c| (c[0], c[1], c[2])).collect();
        let mut led = 0;
        for (row, &width) in ROW_LENGTHS.iter().enumerate() {
            for col in 0..width {
                if row < dark {
                    let index = TABLES[SHIFT + row] as usize + step * 15 + col;
                    let value = match dark - row {
                        3 => TABLES[MASK3 + index],
                        2 => TABLES[MASK2 + index + step],
                        1 => TABLES[MASK1 + index],
                        _ => 0,
                    };
                    frame[led + col] = match value {
                        0 => FLOOR,
                        2 => CREST,
                        _ => frame[led + col],
                    };
                }
            }
            led += width;
        }
        frame
    }).collect()
}

/// A short rising "seated" sweep, not the factory sparkle. All channels are
/// either off or >=32; the grey bed avoids the dock's green low-level flashes.
pub fn confirm_frames() -> Vec<Vec<(u8, u8, u8)>> {
    (0..12).map(|step| {
        let mut frame = Vec::with_capacity(162);
        for (row, &width) in ROW_LENGTHS.iter().enumerate() {
            let filled = row + (step * 2) >= 15;
            let colour = if step >= 8 {
                (110, 245, 225)
            } else if filled {
                (65, 195, 175)
            } else {
                (32, 32, 32)
            };
            frame.extend(std::iter::repeat_n(colour, width));
        }
        frame
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(a: bool, level: u8, present: bool) -> DockStatus {
        DockStatus { charging: a, level, reported_present: present, full_hint: !a && level == 6 && present }
    }

    #[test]
    fn confirms_only_after_two_real_seated_reports() {
        let mut t = SeatTracker::default();
        assert_eq!(t.observe(status(false, 0, false)), None);
        assert_eq!(t.observe(status(false, 0, false)), Some(Change { seat: Seat::Empty, confirm: false }));
        assert_eq!(t.observe(status(true, 1, true)), None);
        assert_eq!(t.observe(status(false, 0, false)), None);
        assert_eq!(t.observe(status(true, 2, true)), None);
        assert_eq!(t.observe(status(true, 2, true)), Some(Change { seat: Seat::Charging(2), confirm: true }));
        assert_eq!(t.observe(status(true, 2, true)), None);
    }

    #[test]
    fn full_hint_alone_is_not_proof_of_contact_or_a_reason_to_write() {
        let mut t = SeatTracker::default();
        t.observe(status(false, 6, true));
        assert_eq!(t.observe(status(false, 6, true)), Some(Change { seat: Seat::Empty, confirm: false }));
        assert_eq!(t.observe(status(true, 5, true)), None);
        t.observe(status(true, 5, true));
        assert_eq!(t.current(), Some(Seat::Charging(5)));
        t.observe(status(false, 6, true));
        assert_eq!(t.observe(status(false, 6, true)), Some(Change { seat: Seat::Full, confirm: false }));
        t.observe(status(true, 5, true));
        assert_eq!(t.observe(status(true, 5, true)), None);
        t.observe(status(false, 0, false));
        assert_eq!(t.observe(status(false, 0, false)), Some(Change { seat: Seat::Empty, confirm: false }));
        t.observe(status(false, 6, true));
        assert_eq!(t.observe(status(false, 6, true)), None);
    }

    #[test]
    fn radio_link_without_charge_is_not_a_successful_dock() {
        let mut t = SeatTracker::default();
        t.observe(status(false, 3, true));
        assert_eq!(t.observe(status(false, 3, true)), Some(Change { seat: Seat::Empty, confirm: false }));
        assert_eq!(t.current(), Some(Seat::Empty));
        t.observe(status(true, 3, true));
        assert_eq!(t.observe(status(true, 3, true)), Some(Change { seat: Seat::Charging(3), confirm: true }));
    }

    #[test]
    fn modified_stock_and_confirmation_have_valid_frame_lengths() {
        for level in 1..=6 {
            let f = stock_frames(level);
            assert_eq!(f.len(), 31);
            assert!(f.iter().all(|frame| frame.len() == 162));
            assert_eq!(f[0][0], FLOOR);
        }
        // Independent reference: stock_charge.py's output from firmware 0.0.3.9.
        assert_eq!(stock_frames(3)[0][150], (198, 37, 239));
        assert_eq!(stock_frames(6)[0][10], (65, 150, 231));
        assert_eq!(stock_frames(6)[0][14], CREST);
        assert_eq!(stock_frames(6)[12][0], (68, 148, 233));
        let f = confirm_frames();
        assert_eq!(f.len(), 12);
        assert!(f.iter().all(|frame| frame.len() == 162
            && frame.iter().all(|&(r,g,b)| [r,g,b].iter().all(|&c| c == 0 || c >= 32))));
    }
}
