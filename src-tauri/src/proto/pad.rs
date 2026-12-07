//! Vader 5 Pro command channel.
//!
//! Framing, measured on the hardware:
//! ```text
//! [0] report id 0x03
//! [1] 0x5A  [2] 0xA5
//! [3] command id
//! [4] payload length
//! [5..] payload          -- 32 bytes total, zero padded
//! [3 + length] checksum, the 8-bit sum over [3, 3 + length)
//! ```
//! Replies arrive on report 0x04 and carry no report-id byte, so they start at
//! the magic; the reply's checksum sits one slot earlier than a request's.

use super::{checksum, round_js, MAGIC1, MAGIC2};
use crate::hid::HidDevice;
use serde::Serialize;

pub const REPORT_ID_OUT: u8 = 0x03;
pub const PACKET_LEN: usize = 32;

pub const CMD_INFO: u8 = 0x01;
pub const CMD_RUMBLE: u8 = 0x12;
pub const CMD_XINPUT_MODE: u8 = 0x11;

/// The magic the vendor stream in uses for live input.
pub const LIVE_REPORT: u8 = 0xEF;

/// Commands that are one-way trips (bootloader, profile reset, identity write).
/// Refused by name, not by accident.
pub const FORBIDDEN: [u8; 4] = [0x1F, 0xAF, 0xFD, 0xFE];

/// Keeps the pad in XInput mode. Without it the pad hands its buttons to
/// whichever host first claimed it (Steam Input, reWASD) and the system sees
/// nothing. The three short frames are the SDK's init sequence.
pub const XINPUT_INIT: [[u8; 5]; 3] = [
    [0x00, 0x5A, 0xA5, 0x01, 0x02],
    [0x00, 0x5A, 0xA5, 0xA1, 0x02],
    [0x00, 0x5A, 0xA5, 0x02, 0x02],
];
pub const XINPUT_LEAVE: [u8; 5] = [0x00, 0x5A, 0xA5, 0x04, 0x02];
/// `00 5A A5 11 07 FF 00 FF FF FF 14 00` — the real "stay in XInput" frame.
pub const XINPUT_MODE: [u8; 11] = [0x00, 0x5A, 0xA5, 0x11, 0x07, 0xFF, 0x00, 0xFF, 0xFF, 0xFF, 0x14];

/// One report: `00 5A A5 cmd len payload… sum`, padded to 33 bytes.
///
/// Byte 0 is the report id and is part of what goes on the wire — hidraw and
/// hidapi both want it there. The body after it is 32 bytes; the checksum sits
/// at `3 + len` and `len` counts the command byte and itself.
pub fn frame(cmd: u8, payload: &[u8]) -> Vec<u8> {
    build(cmd, payload, PAD_REPORT_LEN)
}

pub const PAD_REPORT_LEN: usize = 33;

pub fn build(cmd: u8, payload: &[u8], size: usize) -> Vec<u8> {
    let len = 2 + payload.len();
    assert!(3 + len <= size, "payload does not fit the report");
    let mut out = vec![0u8; size];
    out[0] = REPORT_ID_OUT;
    out[1] = MAGIC1;
    out[2] = MAGIC2;
    out[3] = cmd;
    out[4] = len as u8;
    out[5..5 + payload.len()].copy_from_slice(payload);
    out[3 + len] = checksum(&out[3..3 + len]);
    out
}

/// Rumble on all four motors: `5A A5 12 06 gripL gripR trigL trigR sum`.
/// Games only ever ask xpad for the two grips; the trigger bytes are ours.
pub fn rumble_frame(grip_l: u8, grip_r: u8, trig_l: u8, trig_r: u8) -> Vec<u8> {
    frame(CMD_RUMBLE, &[grip_l, grip_r, trig_l, trig_r])
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct PadStatus {
    pub firmware: String,
    /// Nibble 0..6 — 6 means charging.
    pub battery: u8,
    pub charging: bool,
}

/// Battery nibble live on the 0xEF stream: offset 7 is the level, offset 8 the
/// "is charging" flag on the reports that carry them (verified against the dock's
/// 239 report, which mirrors the same fields).
pub fn parse_live(report: &[u8]) -> Option<(u8, bool)> {
    if report.len() > 9 && report[0] == MAGIC1 && report[2] == LIVE_REPORT {
        return Some((report[7], report[8] == 1));
    }
    None
}

pub struct PadHandle {
    dev: HidDevice,
}

impl PadHandle {
    pub fn open() -> Result<Self, String> {
        Ok(Self { dev: crate::hid::find_pad()? })
    }

    pub fn path(&self) -> String {
        self.dev.info.path.clone()
    }

    /// Send a 32-byte body with the report id in front. Linux hidraw wants the
    /// id as the first byte of the buffer; Windows hidapi takes it the same way,
    /// which is why one path covers both.
    pub fn write_frame(&self, f: &[u8]) -> Result<(), String> {
        self.dev
            .dev
            .write(f)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Keep the pad in XInput mode. Called on every (re)connect.
    pub fn assert_xinput(&self) -> Result<bool, String> {
        for f in XINPUT_INIT {
            self.write_frame(&f)?;
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        self.write_frame(&XINPUT_LEAVE)?;
        self.write_frame(&XINPUT_MODE)?;
        Ok(true)
    }

    pub fn rumble(&self, grip_l: u8, grip_r: u8, trig_l: u8, trig_r: u8) -> Result<(), String> {
        self.write_frame(&rumble_frame(grip_l, grip_r, trig_l, trig_r))
    }

    /// Command with a read-back. Sends, then collects replies for `wait_ms`.
    pub fn ask(&self, cmd: u8, wait_ms: u64) -> Result<Vec<Vec<u8>>, String> {
        self.write_frame(&frame(cmd, &[]))?;
        let mut out = Vec::new();
        let mut buf = [0u8; 64];
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(wait_ms);
        while std::time::Instant::now() < deadline {
            match self.dev.dev.read_timeout(&mut buf, 50) {
                Ok(n) if n >= 3 => {
                    let d = &buf[..n];
                    if d[0] == MAGIC1 && d[1] == MAGIC2 {
                        if d[2] == LIVE_REPORT {
                            continue;
                        }
                        if d[2] == cmd {
                            out.push(d.to_vec());
                        }
                    }
                }
                Ok(_) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(out)
    }

    pub fn status(&self) -> Result<PadStatus, String> {
        let replies = self.ask(CMD_INFO, 400)?;
        let mut st = PadStatus::default();
        if let Some(r) = replies.first() {
            if r.len() > 9 {
                st.battery = r[7].min(6);
                st.charging = st.battery == 6 || r.get(8).copied() == Some(1);
            }
            if r.len() > 17 {
                let version = format!(
                    "{}.{}.{}.{}",
                    r[16] >> 4,
                    r[16] & 0xF,
                    r[17] >> 4,
                    r[17] & 0xF
                );
                if version != "0.0.0.0" {
                    st.firmware = version;
                }
            }
        }
        Ok(st)
    }
}

/// Polling rate codes as the pad reports them. The wire wants a code, the UI a
/// number; the mapping below was measured with `vader5.py 03` across the rates
/// the Space Station offers and is offered as a suggestion, not a fact.
pub struct RateOption {
    pub hz: u16,
    pub code: u8,
}

pub const RATE_OPTIONS: [RateOption; 5] = [
    RateOption { hz: 125, code: 0 },
    RateOption { hz: 250, code: 1 },
    RateOption { hz: 500, code: 2 },
    RateOption { hz: 1000, code: 3 },
    RateOption { hz: 2000, code: 4 },
];

/// Command 0x14 "new XInput" sets the report rate: payload `[03, rate]`.
pub fn rate_frame(code: u8) -> Vec<u8> {
    frame(0x14, &[0x03, code])
}

/// The dock's sixteen LED rows, top to bottom. 162 LEDs in a wedge.
pub const ROW_LENGTHS: [usize; 16] =
    [14, 15, 16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3];

pub const LED_COUNT: usize = 162;

/// The dock's sampler reads one pixel per LED out of a 334x304 canvas. The
/// table is transcribed from Space Station's bundle and must stay a table: the
/// grid looks regular and is not (a 20px step every fifth column, rows on 167
/// or 168, fifteen rows asymmetric about their own ends).
pub const LED_PIXELS: [(usize, usize); LED_COUNT] = [
    (48, 32), (66, 32), (84, 32), (104, 32), (122, 32), (140, 32), (158, 32),
    (176, 32), (196, 32), (214, 32), (232, 32), (250, 32), (268, 32), (288, 32),
    (38, 46), (58, 46), (76, 46), (94, 46), (112, 46), (130, 46), (150, 46),
    (168, 46), (186, 46), (204, 46), (222, 46), (242, 46), (260, 46), (278, 46),
    (296, 46),
    (30, 62), (48, 62), (66, 62), (84, 62), (104, 62), (122, 62), (140, 62),
    (158, 62), (176, 62), (196, 62), (214, 62), (232, 62), (250, 62), (268, 62),
    (288, 62), (306, 62),
    (38, 78), (58, 78), (76, 78), (94, 78), (112, 78), (130, 78), (150, 78),
    (168, 78), (186, 78), (204, 78), (222, 78), (242, 78), (260, 78), (278, 78),
    (296, 78),
    (48, 94), (66, 94), (84, 94), (104, 94), (122, 94), (140, 94), (158, 94),
    (176, 94), (196, 94), (214, 94), (232, 94), (250, 94), (268, 94), (288, 94),
    (58, 110), (76, 110), (94, 110), (112, 110), (130, 110), (150, 110),
    (168, 110), (186, 110), (204, 110), (222, 110), (242, 110), (260, 110),
    (278, 110),
    (66, 126), (84, 126), (104, 126), (122, 126), (140, 126), (158, 126),
    (176, 126), (196, 126), (214, 126), (232, 126), (250, 126), (268, 126),
    (76, 142), (94, 142), (112, 142), (130, 142), (150, 142), (168, 142),
    (186, 142), (204, 142), (222, 142), (242, 142), (260, 142),
    (84, 158), (104, 158), (122, 158), (140, 158), (158, 158), (176, 158),
    (196, 158), (214, 158), (232, 158), (250, 158),
    (94, 174), (112, 174), (130, 174), (150, 174), (168, 174), (186, 174),
    (204, 174), (222, 174), (242, 174),
    (104, 190), (122, 190), (140, 190), (158, 190), (176, 190), (196, 190),
    (214, 190), (232, 190),
    (112, 206), (130, 206), (150, 206), (168, 206), (186, 206), (204, 206),
    (222, 206),
    (122, 222), (140, 222), (158, 222), (176, 222), (196, 222), (214, 222),
    (130, 238), (150, 238), (168, 238), (186, 238), (204, 238),
    (140, 254), (158, 254), (176, 254), (196, 254),
    (150, 270), (168, 270), (186, 270),
];

pub const CROP_WIDTH: usize = 334;
pub const CROP_HEIGHT: usize = 304;

/// One 334x304 RGB888 buffer (no row padding) -> one frame of 162 colours.
pub fn sample_frame(rgb: &[u8]) -> Result<Vec<(u8, u8, u8)>, String> {
    if rgb.len() != CROP_WIDTH * CROP_HEIGHT * 3 {
        return Err(format!(
            "expected {} bytes of RGB888 and got {}",
            CROP_WIDTH * CROP_HEIGHT * 3,
            rgb.len()
        ));
    }
    Ok(LED_PIXELS
        .iter()
        .map(|(x, y)| {
            let i = (y * CROP_WIDTH + x) * 3;
            (rgb[i], rgb[i + 1], rgb[i + 2])
        })
        .collect())
}

pub fn wedge_centres() -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(LED_COUNT);
    for (row, length) in ROW_LENGTHS.iter().enumerate() {
        let y = 60.0 + 19.0 * row as f64;
        for column in 0..*length {
            out.push((225.0 + 22.0 * (column as f64 - (*length as f64 - 1.0) / 2.0), y));
        }
    }
    out
}

pub fn _unused_round() -> i32 {
    round_js(0.5)
}
