//! Vader 5 Pro command channel.
//!
//! Framing, measured on the hardware:
//! ```text
//! [0] report id 0x00 (Vader, unnumbered)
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
pub mod legacy_led;

fn report_body(raw: &[u8]) -> &[u8] {
    match raw {
        [0x00 | 0x04, 0x5a, 0xa5, ..] => &raw[1..],
        _ => raw,
    }
}
use serde::Serialize;

/// Report id of the vendor command collection.
///
/// **0x00, not 0x03.** The `0x03` in openflydigi's notes belongs to the Apex 5;
/// on the Vader 5 Pro's vendor node every command — rumble included — is written
/// with a leading zero, exactly like the Python tools this was ported from. With
/// `0x03` the pad accepts the write (hidapi returns Ok) and then does nothing at
/// all, which is the worst possible failure mode: silent, and it looks like the
/// feature is broken rather than the framing.
pub const REPORT_ID_OUT: u8 = 0x00;
pub const PACKET_LEN: usize = 32;

pub const CMD_INFO: u8 = 0x01;
pub const CMD_RUMBLE: u8 = 0x12;
pub const CMD_XINPUT_MODE: u8 = 0x11;
pub const CMD_RAW_DATA: u8 = 0x17;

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
    assert!(3 + len < size, "payload does not fit the report");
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
    /// The same level as the percent the pad's own UI shows: six steps, so each
    /// is about 17%. Not a fuel gauge, and presented as a step count rather than
    /// a percentage for that reason.
    pub percent: u8,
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

/// Is the pad on the USB bus at all? A cheap sysfs check, so callers can avoid
/// re-enumerating HID on every poll while the pad sleeps.
pub fn pad_present() -> bool {
    let Ok(dir) = std::fs::read_dir("/sys/bus/usb/devices") else {
        // Not Linux (Windows has no sysfs): let the real open decide.
        return true;
    };
    for entry in dir.flatten() {
        let base = entry.path();
        let vendor = std::fs::read_to_string(base.join("idVendor")).unwrap_or_default();
        let product = std::fs::read_to_string(base.join("idProduct")).unwrap_or_default();
        if vendor.trim() == "37d7" && product.trim() == "2401" {
            return true;
        }
    }
    false
}

pub struct PadHandle {
    dev: HidDevice,
}

impl PadHandle {
    /// Open with a short retry window, so a caller polling for a pad that is
    /// asleep does not spin the CPU rescaming hidapi thousands of times a second.
    pub fn open_wait(timeout: std::time::Duration) -> Result<Self, String> {
        // A sysfs peek first: `open()` re-enumerates the whole HID bus, and doing
        // that in a loop while the pad sleeps cost a full CPU core.
        let deadline = std::time::Instant::now() + timeout;
        loop {
            if !pad_present() {
                if std::time::Instant::now() >= deadline {
                    return Err("controller not found: plug it in or press a button to wake it".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
                continue;
            }
            match Self::open() {
                Ok(p) => return Ok(p),
                Err(e) => {
                    if std::time::Instant::now() >= deadline {
                        return Err(e);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
        }
    }

    pub fn open() -> Result<Self, String> {
        Ok(Self { dev: crate::hid::find_pad()? })
    }

    /// Never pick another member of the product family for raw mode or recovery.
    pub(crate) fn open_native() -> Result<Self, String> {
        use crate::hid::{PAD_PID, VID, VENDOR_USAGE_PAGE};
        let nodes = crate::hid::list_flydigi()?;
        let mut candidates = nodes.iter().filter(|n|
            n.vendor_id == VID && n.product_id == PAD_PID && n.usage_page == VENDOR_USAGE_PAGE);
        let one = candidates.next().ok_or("no 37d7:2401 / usage 0xffa0")?;
        if candidates.next().is_some() { return Err("ambiguous native gyro device".into()) }
        let pad = Self::open()?;
        let n = &pad.dev.info;
        if n.vendor_id != VID || n.product_id != PAD_PID || n.usage_page != VENDOR_USAGE_PAGE || n.path != one.path {
            return Err("changed or mismatched native HID collection".into());
        }
        Ok(pad)
    }

    pub fn path(&self) -> String {
        self.dev.info.path.clone()
    }

    /// Send a 32-byte body with the report id in front. Linux hidraw wants the
    /// id as the first byte of the buffer; Windows hidapi takes it the same way,
    /// which is why one path covers both.
    pub fn write_frame(&self, f: &[u8]) -> Result<(), String> {
        let sent = self.dev.dev.write(f).map_err(|e| e.to_string())?;
        if sent != f.len() { return Err(format!("short HID write: {sent}/{}", f.len())); }
        Ok(())
    }

    /// Keep the vendor raw stream on for as long as the guard lives.
    pub fn hold_raw_data(&self) -> RawDataGuard<'_> {
        let ok = self.set_raw_data(true).is_ok();
        RawDataGuard { pad: self, on: ok }
    }

    /// Keep the pad in XInput mode (SDK init frames + the "stay in XInput"
    /// frame that clears the raw-data bit while leaving controller data on).
    pub fn assert_xinput(&self) -> Result<bool, String> {
        for f in XINPUT_INIT {
            self.write_frame(&f)?;
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        self.write_frame(&XINPUT_LEAVE)?;
        self.write_frame(&XINPUT_MODE)?;
        std::thread::sleep(std::time::Duration::from_millis(60));
        Ok(true)
    }

    /// Command 17 (`0x11`) is the SDK's EnableRawDataTransportIn: five flags
    /// `[controller_data, raw_data, keyboard, mouse, third_party]`.
    ///
    /// On Vader 5 Pro firmware 7.1.5.x `controller_data=1, raw=1` starts the
    /// 5A A5 EF motion/input stream at ~440 Hz while keeping controller data
    /// (XInput) enabled. Turning raw off leaves the other flags alone.
    pub fn set_raw_data(&self, on: bool) -> Result<(), String> {
        if on {
            for cmd in [0x01u8, 0xA1, 0x02, 0x04] {
                self.write_frame(&frame(cmd, &[0x02]))?;
                std::thread::sleep(std::time::Duration::from_millis(55));
            }
        }
        self.raw_stream_frame(on)?;
        std::thread::sleep(std::time::Duration::from_millis(80));
        Ok(())
    }

    /// Re-send only the mode frame (used as a watchdog when reports stop).
    pub fn raw_stream_frame(&self, on: bool) -> Result<(), String> {
        let payload = [if on { 0x01 } else { 0xFF }, if on { 0x01 } else { 0x00 }, 0xFF, 0xFF, 0xFF];
        self.write_frame(&frame(CMD_XINPUT_MODE, &payload))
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
                    let d = report_body(&buf[..n]);
                    if d.len() >= 3 && d[0] == MAGIC1 && d[1] == MAGIC2 {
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

    /// One live report, if one arrives within `timeout_ms`.
    pub fn read_input(&self, timeout_ms: u64) -> Result<Option<crate::proto::motion::Input>, String> {
        let mut buf = [0u8; 64];
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
        while std::time::Instant::now() < deadline {
            match self.dev.dev.read_timeout(&mut buf, 20) {
                Ok(n) if n > 0 => {
                    if let Some(input) = crate::proto::motion::parse(&buf[..n]) {
                        return Ok(Some(input));
                    }
                }
                Ok(_) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(None)
    }

    /// Command 23: auto-sleep period. 0 (or 255) keeps the pad awake.
    ///
    /// The pad does not report the current value — command 48, which the SDK
    /// reads it with, goes unanswered on this firmware — so this writes and takes
    /// the echoed byte as the confirmation. The reply is `5a a5 17 01 00 <value>`.
    pub fn set_sleep_time(&self, value: u8) -> Result<u8, String> {
        self.write_frame(&frame(23, &[value]))?;
        let mut buf = [0u8; 64];
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(600);
        while std::time::Instant::now() < deadline {
            match self.dev.dev.read_timeout(&mut buf, 50) {
                Ok(n) if n > 5 => {
                    let d = report_body(&buf[..n]);
                    if d.len() > 5 && d[0] == MAGIC1 && d[1] == MAGIC2 && d[2] == 0x17 {
                        return Ok(d[5]);
                    }
                }
                Ok(_) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("the pad did not acknowledge the sleep setting".into())
    }

    /// Read one mapping profile: `0xA3 [cfgId, pkgSize]`, answered in numbered
    /// 20-byte packets.
    pub fn read_profile(&self, slot: u8) -> Result<Vec<u8>, String> {
        self.read_blob(0xA3, &[slot, 20], 2500, 20)
    }

    /// Active slot and per-slot version ids, with **no side effect**: `0xA1`.
    pub fn profile_status(&self) -> Result<(u8, [u16; 4]), String> {
        let replies = self.ask(0xA1, 500)?;
        let r = replies.iter().find(|r| r.len() > 13).ok_or("no answer to 0xA1")?;
        let raw = r[5];
        if raw >= 4 { return Err(format!("Switch bank or unknown raw slot {raw}")); }
        let active = raw;
        let mut v = [0u16; 4];
        for i in 0..4 {
            v[i] = (r[7 + 2 * i] as u16) << 8 | r[6 + 2 * i] as u16;
        }
        Ok((active, v))
    }

    /// Read a slot **without** leaving it active. The firmware makes whatever
    /// it last read the live profile — opening a profile page used to switch
    /// the pad's layout under the player — so the previous slot is re-applied.
    pub fn read_profile_preserving(&self, slot: u8) -> Result<Vec<u8>, String> {
        let (before, _) = self.profile_status()?;
        let blob = self.read_profile(slot);
        if before != slot {
            let _ = self.apply_profile(before);
        }
        blob
    }

    /// Write one mapping profile back: `0xA4` header, then `0xA5` packs.
    pub fn write_profile(&self, slot: u8, blob: &[u8]) -> Result<(), String> {
        if blob.len() != crate::proto::profile::BLOB_LEN {
            return Err(format!(
                "profile blob must be {} bytes, got {}",
                crate::proto::profile::BLOB_LEN,
                blob.len()
            ));
        }
        self.write_blob_packets(0xA4, &[slot], 0xA5, blob)
    }

    /// Ask the pad to apply a profile: `0xA2 [cfgId]`.
    pub fn apply_profile(&self, slot: u8) -> Result<(), String> {
        if slot >= 4 { return Err("unsupported slot".into()); }
        self.write_frame(&frame(0xA2, &[slot]))?;
        std::thread::sleep(std::time::Duration::from_millis(100));
        if self.active_profile()? != slot {return Err("profile did not switch".into())}
        Ok(())
    }

    /// Persist the working profile into a slot: `0xA6 [cfgId]`.
    pub fn save_profile(&self, slot: u8) -> Result<(), String> {
        self.write_frame(&frame(0xA6, &[slot]))?;
        Ok(())
    }

    /// Which slot is live: `0xA1`, answered as a nibble.
    pub fn active_profile(&self) -> Result<u8, String> {
        self.profile_status().map(|(a, _)| a)
    }

    /// Read a blob (lighting, mapping). The pad answers in numbered packets,
    /// each carrying its index, so they are stitched together here.
    ///
    /// `a7`-style reads take the active profile id as a second byte; the lighting
    /// read takes the id and the packet size. 0/20 is what the vendor app sends.
    pub fn read_blob(&self, cmd: u8, payload: &[u8], wait_ms: u64, chunk: usize) -> Result<Vec<u8>, String> {
        self.write_frame(&frame(cmd, payload))?;
        let mut parts: std::collections::BTreeMap<u8, Vec<u8>> = Default::default();
        let mut total: Option<u8> = None;
        let mut buf = [0u8; 64];
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(wait_ms);
        while std::time::Instant::now() < deadline {
            match self.dev.dev.read_timeout(&mut buf, 40) {
                Ok(n) if n > 6 => {
                    let d = report_body(&buf[..n]);
                    if d[0] == MAGIC1 && d[1] == MAGIC2 && d[2] == cmd {
                        if d[3]==0 || d[4]>=d[3] || total.is_some_and(|t|t!=d[3])
                            || payload.first()!=Some(&d[5]) || chunk > d.len()-6 {
                            return Err("mixed or short profile reply".into());
                        }
                        total = Some(d[3]);
                        parts.insert(d[4], d[6..6+chunk].to_vec());
                    }
                }
                Ok(_) => {}
                Err(e) => return Err(e.to_string()),
            }
            if let Some(t) = total {
                if parts.len() as u8 >= t {
                    break;
                }
            }
        }
        let total = total.ok_or("the pad did not answer the blob read")?;
        let mut out = Vec::new();
        for i in 0..total {
            out.extend_from_slice(parts.get(&i).ok_or_else(|| format!("blob packet {i} missing"))?);
        }
        Ok(out)
    }

    /// Write a blob in numbered packets: `<start cmd> [extra..., idx, nPkts,
    /// pkgSize]`, then `<pack cmd> [pktNum, data...]` for each.
    ///
    /// The mapping commands use 0xA4/0xA5 and take the slot as an extra byte; the
    /// lighting commands use 168/169. Both follow the same shape, so one writer
    /// covers them.
    pub fn write_blob_packets(
        &self,
        start_cmd: u8,
        extra: &[u8],
        pack_cmd: u8,
        blob: &[u8],
    ) -> Result<(), String> {
        const CHUNK: usize = 20;
        let packs: Vec<&[u8]> = blob.chunks(CHUNK).collect();
        let total = packs.len() as u8;
        let mut head = extra.to_vec();
        head.extend_from_slice(&[0, total, CHUNK as u8]);
        self.write_frame(&frame(start_cmd, &head))?;
        std::thread::sleep(std::time::Duration::from_millis(30));
        for (index, pack) in packs.iter().enumerate() {
            let mut payload = vec![index as u8];
            payload.extend_from_slice(pack);
            self.write_frame(&frame(pack_cmd, &payload))?;
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Ok(())
    }

    /// Compatibility path: never infer a writable slot from a failed A1.
    pub fn write_blob(&self, cmd_start: u8, blob: &[u8]) -> Result<(), String> {
        if cmd_start != 0xa8 { return Err("unexpected lighting command".into()); }
        let l = crate::proto::padled::PadLighting::from_blob(blob).ok_or("invalid lighting")?;
        self.preview_led(&l)
    }

    pub fn status(&self) -> Result<PadStatus, String> {
        let replies = self.ask(CMD_INFO, 400)?;
        let mut st = PadStatus::default();
        if let Some(r) = replies.first() {
            if r.len() > 12 {
                // Battery lives in the low nibble of byte 11, not byte 7: a live
                // heartbeat on firmware 5.3.0.4 reads `... 00 03 45 01 ...`, and
                // 3 there is the level. Byte 7 is zero on every read.
                let raw = r[11] & 0x0F;
                st.battery = raw.min(6);
                // 6 is Flydigi's "charging" sentinel; anything else is a level.
                // Byte 12 is not a charging flag — it read 0x45 while on battery.
                st.charging = raw == 6;
            }
            if r.len() > 16 {
                let version = format!(
                    "{}.{}.{}.{}",
                    r[15] >> 4,
                    r[15] & 0xF,
                    r[16] >> 4,
                    r[16] & 0xF
                );
                if version != "0.0.0.0" {
                    st.firmware = version;
                }
            }
        }
        st.percent = if st.charging {
            100
        } else {
            (st.battery.min(5) as u16 * 100 / 5) as u8
        };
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


/// Turn the vendor stream off, for the signal path where no guard runs.
pub fn stop_raw_data_now() {
    if let Ok(pad) = PadHandle::open() {
        let _ = pad.set_raw_data(false);
    }
}

/// Keeps the vendor stream on for as long as it lives.
///
/// It borrows the handle on purpose: a second `PadHandle` on the same hidraw node
/// is a second file descriptor, and hidraw hands each queued report to whichever
/// reader asks first — so opening a second silently steals the live stream from
/// the first. That was the bug that made motion work in a standalone probe and
/// read zero inside the app.
pub struct RawDataGuard<'a> {
    pad: &'a PadHandle,
    on: bool,
}

impl Drop for RawDataGuard<'_> {
    fn drop(&mut self) {
        if self.on {
            let _ = self.pad.set_raw_data(false);
        }
    }
}
