//! Motion: the pad's gyroscope and accelerometer, and the way games get them.
//!
//! The kernel's `xpad` driver decodes sticks and buttons and nothing else, so
//! the IMU is only visible on the vendor interface — and only once the pad is in
//! **test mode**, which is the "stay in XInput" frame with one more byte
//! changed: payload `[01, 01, FF, FF, FF]` instead of `[00, FF, FF, FF, 14]`.
//!
//! The report that follows is 32 bytes and 375 Hz:
//!
//! ```text
//! 0   5A
//! 1   A5
//! 2   EF              live input marker
//! 3   left X    s16   sticks are 16-bit, -32768..32767
//! 5   left Y    s16   (inverted: positive is up in the raw data)
//! 7   right X   s16
//! 9   right Y   s16
//! 11  buttons   u8    A=0x10 B=0x20 Select=0x40 X=0x80, low nibble = d-pad
//! 12  buttons2  u8    Y=0x01 Start=0x02 LB=0x04 RB=0x08 L3=0x40 R3=0x80
//! 13  extra     u8    C=0x01 Z=0x02 M1=0x04 M2=0x08 M3=0x10 M4=0x20 LM=0x40 RM=0x80
//! 14  extra2    u8    O=0x01
//! 15  left trig u8
//! 16  right trig u8
//! 17  gyro X    s16
//! 19  gyro Y    s16
//! 21  gyro Z    s16
//! 23  accel X   s16
//! 25  accel Y   s16
//! 27  accel Z   s16
//! ```
//!
//! The layout is the one the community driver (vader5d) parses, checked against
//! a live capture: gyro reads roughly -1024..1535 at rest, accel Z sits at 4096
//! with the pad flat, which is one g for this sensor.
//!
//! What games understand is a separate question, and DSU (UDP 26760, "Cemuhook")
//! is the answer that needs no driver, no virtual device and no Switch mode:
//! emulators, Cemu, Ryujinx and Steam's gyro all read it.

use serde::{Deserialize, Serialize};

/// The vendor report that carries input, motion and the extended buttons.
pub const LIVE_MARKER: u8 = 0xEF;

pub const OFF_LX: usize = 3;
pub const OFF_BTNS: usize = 11;
pub const OFF_BTNS2: usize = 12;
pub const OFF_EXTRA: usize = 13;
pub const OFF_EXTRA2: usize = 14;
pub const OFF_LT: usize = 15;
pub const OFF_RT: usize = 16;
pub const OFF_GYRO: usize = 17;
pub const OFF_ACCEL: usize = 23;
/// Below this a report has sticks and buttons but no motion.
pub const MIN_REPORT_LEN: usize = 17;
/// With motion.
pub const FULL_REPORT_LEN: usize = 29;

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Sample {
    /// Raw gyro, three axes, in the pad's own units. No datasheet exists, so
    /// `MotionSettings::gyro_scale` is what turns this into degrees per second.
    pub gyro: [i16; 3],
    /// Raw accelerometer, about 4096 per g.
    pub accel: [i16; 3],
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Sticks {
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Input {
    pub sticks: Sticks,
    pub sample: Sample,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub buttons: u8,
    pub buttons2: u8,
    pub extra: u8,
    pub extra2: u8,
    pub dpad: u8,
    /// Whether this report was long enough to carry motion.
    pub has_motion: bool,
}

/// The pad's four d-pad directions, from the low nibble of the button byte.
/// Values are the vendor's own, not a bitmask: 1 = up, 2 = right, 3 = up-right
/// and so on, which is why this is a table.
pub const DPAD_NONE: u8 = 0;
pub const DPAD_UP: u8 = 1;
pub const DPAD_RIGHT: u8 = 2;
pub const DPAD_DOWN: u8 = 4;
pub const DPAD_LEFT: u8 = 8;

pub fn dpad_bits(nibble: u8) -> u8 {
    const MAP: [u8; 16] = [
        DPAD_NONE, DPAD_UP, DPAD_RIGHT, DPAD_UP | DPAD_RIGHT, DPAD_DOWN, DPAD_NONE,
        DPAD_DOWN | DPAD_RIGHT, DPAD_NONE, DPAD_LEFT, DPAD_UP | DPAD_LEFT, DPAD_NONE,
        DPAD_NONE, DPAD_DOWN | DPAD_LEFT, DPAD_NONE, DPAD_NONE, DPAD_NONE,
    ];
    MAP[(nibble & 0x0F) as usize]
}

pub fn parse(report: &[u8]) -> Option<Input> {
    // Windows delivers the report-id byte, Linux hidraw does not; both shapes
    // start at the magic.
    let base = if report.len() > 3 && report[0] == 0x5A && report[1] == 0xA5 && report[2] == LIVE_MARKER {
        0
    } else if report.len() > 4 && report[1] == 0x5A && report[2] == 0xA5 && report[3] == LIVE_MARKER {
        1
    } else {
        return None;
    };
    let r = &report[base..];
    if r.len() < MIN_REPORT_LEN {
        return None;
    }
    let s16 = |i: usize| -> i16 { i16::from_le_bytes([r[i], r[i + 1]]) };
    let has_motion = r.len() >= FULL_REPORT_LEN;
    let (gyro, accel) = if has_motion {
        (
            [s16(OFF_GYRO), s16(OFF_GYRO + 2), s16(OFF_GYRO + 4)],
            [s16(OFF_ACCEL), s16(OFF_ACCEL + 2), s16(OFF_ACCEL + 4)],
        )
    } else {
        ([0i16; 3], [0i16; 3])
    };
    Some(Input {
        sticks: Sticks {
            lx: s16(OFF_LX),
            // The raw Y axis runs the other way from what a game expects.
            ly: s16(OFF_LX + 2).saturating_neg(),
            rx: s16(OFF_LX + 4),
            ry: s16(OFF_LX + 6).saturating_neg(),
        },
        sample: Sample { gyro, accel },
        left_trigger: r[OFF_LT],
        right_trigger: r[OFF_RT],
        buttons: r[OFF_BTNS],
        buttons2: r[OFF_BTNS2],
        extra: r[OFF_EXTRA],
        extra2: r[OFF_EXTRA2],
        dpad: dpad_bits(r[OFF_BTNS]),
        has_motion,
    })
}

// ---------------------------------------------------------------------------
// DSU (Cemuhook) server
// ---------------------------------------------------------------------------

/// The port every DSU client expects.
pub const DSU_PORT: u16 = 26760;

const DSU_VERSION: u16 = 1001;
const MSG_VERSION: u32 = 0x100000;
const MSG_PORTS: u32 = 0x100001;
const MSG_DATA: u32 = 0x100002;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MotionSettings {
    pub enabled: bool,
    /// Degrees per second per raw unit. A live capture shows ±1024 raw while the
    /// pad is held still and a few thousand during a brisk turn, which puts
    /// 0.05 °/s per unit in the right ballpark — so this defaults to that.
    pub gyro_scale: f32,
    /// Raw units per g. Accel Z reads 4096 with the pad flat.
    pub accel_per_g: f32,
    pub auto_calibrate: bool,
    pub max_dps: f32,
    /// Invert any axis, for players whose grip makes the picture spin the wrong
    /// way. Order is X, Y, Z.
    pub invert: [bool; 3],
}

impl Default for MotionSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            gyro_scale: 0.05,
            accel_per_g: 4096.0,
            auto_calibrate: true,
            max_dps: 2000.0,
            invert: [true, false, false],
        }
    }
}

/// Convert a raw sample to the units DSU wants: gyro in degrees per second,
/// accel in g.
pub fn to_dsu(sample: Sample, settings: &MotionSettings, bias: &Sample) -> ([f32; 3], [f32; 3]) {
    let mut gyro = [0.0f32; 3];
    let mut accel = [0.0f32; 3];
    for i in 0..3 {
        let mut g = (sample.gyro[i] - bias.gyro[i]) as f32 * settings.gyro_scale;
        if settings.invert[i] {
            g = -g;
        }
        gyro[i] = g.clamp(-settings.max_dps, settings.max_dps);
        accel[i] = (sample.accel[i] - bias.accel[i]) as f32 / settings.accel_per_g.max(1.0);
    }
    (gyro, accel)
}

/// A DSU data packet: 16-byte header, motion, two touch points.
pub fn dsu_data_packet(gyro: [f32; 3], accel: [f32; 3], connected: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(100);
    push_header(&mut out, MSG_DATA);
    out.push(0); // pad id
    out.push(connected as u8);
    out.extend_from_slice(&0u32.to_le_bytes()); // buttons
    out.extend_from_slice(&[0x80, 0x80, 0x80, 0x80]); // sticks centred
    out.push(0x08); // neutral d-pad
    out.push(0); // left trigger
    out.push(0); // right trigger
    out.extend_from_slice(&0u16.to_le_bytes()); // touch 1 active + id
    out.extend_from_slice(&[0; 4]); // touch 1 timestamps
    for v in gyro {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in accel {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.resize(100, 0);
    out
}

fn push_header(out: &mut Vec<u8>, msg: u32) {
    out.extend_from_slice(b"DSUS");
    out.extend_from_slice(&DSU_VERSION.to_le_bytes());
    out.extend_from_slice(&(msg as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // packet number
    out.extend_from_slice(&0u32.to_le_bytes()); // CRC32, not checked by clients
    out.extend_from_slice(&msg.to_le_bytes()); // client id slot
}

pub fn dsu_ports_packet() -> Vec<u8> {
    let mut out = Vec::new();
    push_header(&mut out, MSG_PORTS);
    out.extend_from_slice(&0u32.to_le_bytes()); // slot
    out.push(2); // pad id: 2 = a full pad
    out.push(2); // model
    out.push(1); // connection: USB
    out.extend_from_slice(&[0; 6]); // MAC
    out.push(0); // battery
    out.push(0); // no more pads
    out
}

pub fn dsu_version_packet() -> Vec<u8> {
    let mut out = Vec::new();
    push_header(&mut out, MSG_VERSION);
    out.extend_from_slice(&DSU_VERSION.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real report captured from the pad: 32 bytes, motion present.
    const CAPTURED: [u8; 32] = [
        0x5a, 0xa5, 0xef, 0x30, 0xd5, 0xff, 0x7f, 0x00, 0x80, 0x3c, 0x12, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0xf8, 0xff, 0x12, 0x00, 0x08, 0x00, 0x9a, 0x01, 0x97,
        0x06, 0x33, 0x0d, 0x93, 0x00, 0x00,
    ];

    #[test]
    fn parses_a_captured_report() {
        let input = parse(&CAPTURED).expect("live report");
        assert!(input.has_motion);
        assert_eq!(input.sample.gyro, [-8, 18, 8]);
        assert_eq!(input.sample.accel, [410, 1687, 3379]);
        assert_eq!(input.left_trigger, 0);
        assert_eq!(input.buttons, 0);
    }

    #[test]
    fn accepts_a_report_with_a_leading_id_byte() {
        let mut with_id = vec![0x04];
        with_id.extend_from_slice(&CAPTURED);
        let input = parse(&with_id).expect("report with id");
        assert_eq!(input.sample.accel, [410, 1687, 3379]);
    }

    #[test]
    fn extended_buttons_use_the_vendor_bit_order() {
        let mut body = CAPTURED;
        body[OFF_EXTRA] = 0b0000_0100; // M1
        body[OFF_EXTRA2] = 0b0000_0001; // O
        let input = parse(&body).unwrap();
        assert_eq!(input.extra & 0x04, 0x04);
        assert_eq!(input.extra2 & 0x01, 0x01);
    }

    #[test]
    fn dpad_nibble_becomes_directions() {
        assert_eq!(dpad_bits(3), DPAD_UP | DPAD_RIGHT);
        assert_eq!(dpad_bits(0), DPAD_NONE);
        assert_eq!(dpad_bits(12), DPAD_DOWN | DPAD_LEFT);
    }

    #[test]
    fn dsu_packets_have_the_expected_shape() {
        let data = thunk();
        assert_eq!(&data[..4], b"DSUS");
        assert_eq!(data.len(), 100);
        let version = dsu_version_packet();
        assert_eq!(u16::from_le_bytes([version[4], version[5]]), DSU_VERSION);
    }

    fn thunk() -> Vec<u8> {
        dsu_data_packet([1.0, 2.0, 3.0], [0.0, 1.0, 0.0], true)
    }

    #[test]
    fn accel_scale_turns_raw_into_g() {
        let s = MotionSettings::default();
        let sample = Sample { gyro: [0; 3], accel: [0, 0, 4096] };
        let (_, accel) = to_dsu(sample, &s, &Sample::default());
        assert!((accel[2] - 1.0).abs() < 0.01, "got {}", accel[2]);
    }
}
