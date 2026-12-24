//! Dock contact confirmation and a short, seamless charging loop.
//! The dock plays uploaded frames rather than generating effects. Keep this
//! animation small enough not to stall the controller's receiver on its hub.

use flyhub_core::proto::{dock::DockStatus, pad::ROW_LENGTHS};

const LIVE_FILE: &str = "dock-charge-live.json";
pub const CHARGE_FRAMES: usize = 8;
pub const CHARGE_PERIOD: u8 = 6;
pub const CHARGE_BRIGHTNESS: u8 = 80;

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

/// One gentle upward amber tide, looping seamlessly at 120 ms per frame.
/// A steady warm background prevents black flashes; all channels stay above
/// the dock's 1..31 "green sparks" range throughout the loop.
pub fn charge_frames() -> Vec<Vec<(u8, u8, u8)>> {
    (0..CHARGE_FRAMES).map(|step| {
        let mut frame = Vec::with_capacity(162);
        for (row, &width) in ROW_LENGTHS.iter().enumerate() {
            let phase = step as f32 * std::f32::consts::TAU / CHARGE_FRAMES as f32
                - (ROW_LENGTHS.len() - 1 - row) as f32 * 0.34;
            let wave = (phase.sin() + 1.0) * 0.5;
            let wave = wave * wave * (3.0 - 2.0 * wave);
            let colour = (
                (60.0 + 86.0 * wave).round() as u8,
                (50.0 + 64.0 * wave).round() as u8,
                (40.0 + 28.0 * wave).round() as u8,
            );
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
    fn charging_loop_is_small_safe_and_seamless() {
        let f = charge_frames();
        assert_eq!(f.len(), CHARGE_FRAMES);
        assert!(f.iter().all(|frame| frame.len() == 162
            && frame.iter().all(|&(r,g,b)| [r,g,b].iter().all(|&c| c >= 32))));
        assert_ne!(f[0], f[1]);
        for i in 0..f.len() {
            for (a, b) in f[i].iter().zip(&f[(i + 1) % f.len()]) {
                for (x, y) in [(a.0, b.0), (a.1, b.1), (a.2, b.2)] {
                    assert!(x.abs_diff(y) <= 55, "abrupt change at frame {i}");
                }
            }
        }
        let blob = flyhub_core::proto::dock::serialise(
            flyhub_core::proto::dock::MODE_CUSTOM, CHARGE_BRIGHTNESS,
            CHARGE_PERIOD, 0, &[], &f,
        ).unwrap();
        assert!(blob.len().div_ceil(flyhub_core::proto::dock::PACK_BYTES) <= 80);
    }
}
