//! Protocol layers for the two devices, ported from the working Python tools.
//!
//! * `pad`   — Vader 5 Pro: framing (report id 0x03, `5A A5`), keep-XInput init,
//!             rumble (0x12), polling rate, status.
//! * `dock`  — CD2: framing (report id 0x00), identity, four switches, lighting
//!             modes, custom frame upload, the unsolicited 239 status report.
//! * `effects` — the dock's eight lighting generators (Space Station arithmetic).
//! * `triggers` — the adaptive-trigger engine (depth gating, detent, accent).

pub mod dock;
pub mod motion;
pub mod padled;
pub mod profile;
pub mod remap;
pub mod effects;
pub mod pad;
pub mod triggers;

pub const MAGIC1: u8 = 0x5A;
pub const MAGIC2: u8 = 0xA5;

/// Flydigi's checksum: an 8-bit sum. Same function both devices use.
pub fn checksum(buf: &[u8]) -> u8 {
    buf.iter().fold(0u8, |a, b| a.wrapping_add(*b))
}

pub fn js_round(v: f64) -> i32 {
    (v + 0.5).floor() as i32
}

pub use js_round as round_js;
