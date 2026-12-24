//! CD2 charging dock: command channel, switches, lighting.
//!
//! Same `5A A5` envelope as the pad with report id `0x00` (the dock declares no
//! report ids at all):
//! ```text
//! [0] report id 0x00
//! [1] 0x5A  [2] 0xA5
//! [3] command id
//! [4] length, counting bytes [3] and [4] themselves
//! [5..] payload
//! [3 + length] checksum
//! ```
//! Replies carry no report-id byte and their checksum sits one slot earlier.
//! Nothing replies with a checksum Flydigi check, so a write is confirmed by
//! reading it back.

use super::{checksum, MAGIC1, MAGIC2, round_js};
use crate::hid::HidDevice;
use serde::Serialize;

pub const REPORT_ID_OUT: u8 = 0x00;
pub const PACKET_LEN: usize = 32;
pub const PACK_PACKET_LEN: usize = 64;
pub const PACK_BYTES: usize = 50;
pub const MAX_FRAMES: usize = 255;
pub const SAFE_FRAMES: usize = 200;

pub const CMD_HEARTBEAT: u8 = 1;
pub const CMD_READ_NICKNAME: u8 = 2;
pub const CMD_READ_UID: u8 = 4;
pub const CMD_SLEEP_WHEN_CHARGING: u8 = 17;
pub const CMD_LED_SYNC: u8 = 18;
pub const CMD_CLOSE_WITH_SYSTEM: u8 = 19;
pub const CMD_READ_LED: u8 = 20;
pub const CMD_SHOW_ANIMATION: u8 = 25;
pub const CMD_WRITE_LED_START: u8 = 97;
pub const CMD_WRITE_LED_PACK: u8 = 98;
pub const REPORT_STATUS: u8 = 239;

pub const MODE_CLOSE: u8 = 0;
pub const MODE_SOLID: u8 = 1;
pub const MODE_DEFAULT: u8 = 2;
pub const MODE_CUSTOM: u8 = 3;
pub const MODE_DIAGONAL_FLOW: u8 = 4;
pub const MODE_BREATH: u8 = 5;
pub const MODE_GRADIENT: u8 = 6;
pub const MODE_WAVE_GRADIENT: u8 = 7;
pub const MODE_RAINBOW: u8 = 8;
pub const MODE_PULSE: u8 = 9;

pub fn mode_name(mode: u8) -> &'static str {
    match mode {
        MODE_CLOSE => "close",
        MODE_SOLID => "solid",
        MODE_DEFAULT => "default",
        MODE_CUSTOM => "custom",
        MODE_DIAGONAL_FLOW => "diagonal-flow",
        MODE_BREATH => "breath",
        MODE_GRADIENT => "gradient",
        MODE_WAVE_GRADIENT => "wave-gradient",
        MODE_RAINBOW => "rainbow",
        MODE_PULSE => "pulse",
        _ => "unknown",
    }
}

pub fn mode_from_name(name: &str) -> Option<u8> {
    Some(match name {
        "close" => MODE_CLOSE,
        "solid" => MODE_SOLID,
        "default" => MODE_DEFAULT,
        "custom" => MODE_CUSTOM,
        "diagonal-flow" => MODE_DIAGONAL_FLOW,
        "breath" => MODE_BREATH,
        "gradient" => MODE_GRADIENT,
        "wave-gradient" => MODE_WAVE_GRADIENT,
        "rainbow" => MODE_RAINBOW,
        "pulse" => MODE_PULSE,
        _ => return None,
    })
}

pub const DIR_NONE: u8 = 0;
pub const DIR_RIGHT: u8 = 1;
pub const DIR_LEFT: u8 = 2;
pub const DIR_DOWN: u8 = 3;
pub const DIR_UP: u8 = 4;

pub const BLUE: (u8, u8, u8) = (0, 116, 255);
pub const VIOLET: (u8, u8, u8) = (195, 32, 230);
pub const CYAN: (u8, u8, u8) = (22, 230, 249);
pub const FALLBACK_COLOUR: (u8, u8, u8) = (0x21, 0x22, 0x25);

/// Space Station's own defaults per mode: (period, colours, direction).
pub fn mode_defaults(mode: u8) -> (u8, Vec<(u8, u8, u8)>, u8) {
    match mode {
        MODE_CLOSE => (3, vec![], DIR_NONE),
        MODE_DEFAULT => (3, vec![], DIR_NONE),
        MODE_CUSTOM => (1, vec![], DIR_NONE),
        MODE_SOLID => (1, vec![], DIR_NONE),
        MODE_DIAGONAL_FLOW => (2, vec![VIOLET, CYAN], DIR_NONE),
        MODE_BREATH => (3, vec![BLUE], DIR_NONE),
        MODE_GRADIENT => (5, vec![], DIR_NONE),
        MODE_WAVE_GRADIENT => (2, vec![VIOLET, CYAN], DIR_RIGHT),
        MODE_RAINBOW => (2, vec![], DIR_RIGHT),
        MODE_PULSE => (2, vec![BLUE], DIR_NONE),
        _ => (1, vec![], DIR_NONE),
    }
}

pub fn mode_period_range(mode: u8) -> (u8, u8) {
    match mode {
        MODE_DIAGONAL_FLOW | MODE_BREATH | MODE_WAVE_GRADIENT | MODE_RAINBOW | MODE_PULSE => (1, 5),
        MODE_GRADIENT => (1, 10),
        _ => (1, 1),
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct DockInfo {
    pub device_type: u8,
    pub product: String,
    pub firmware: Option<String>,
    pub uid: String,
    pub nickname: Option<String>,
    pub sleep_when_charging: bool,
    pub led_sync: bool,
    pub close_with_system: bool,
    pub show_animation_when_charging: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LedConfig {
    pub mode: u8,
    pub mode_name: String,
    pub brightness: u8,
    pub period: u8,
    pub direction: u8,
    pub colours: Vec<(u8, u8, u8)>,
    pub frame_count: usize,
}

pub struct DockHandle {
    dev: HidDevice,
}

/// One report: `00 5A A5 cmd len payload… sum`, 32 bytes total.
///
/// The dock declares no report ids, but hidraw wants a leading zero anyway and
/// the dock answers in the same 32-byte shape — which is why its checksum sits
/// one slot earlier than the pad's.
pub fn build(cmd_id: u8, payload: &[u8]) -> Vec<u8> {
    build_sized(cmd_id, payload, PACKET_LEN)
}

pub fn build_sized(cmd_id: u8, payload: &[u8], size: usize) -> Vec<u8> {
    let len = 2 + payload.len();
    assert!(3 + len <= size, "payload does not fit the report");
    let mut buf = vec![0u8; size];
    buf[0] = REPORT_ID_OUT;
    buf[1] = MAGIC1;
    buf[2] = MAGIC2;
    buf[3] = cmd_id;
    buf[4] = len as u8;
    buf[5..5 + payload.len()].copy_from_slice(payload);
    buf[3 + len] = checksum(&buf[3..3 + len]);
    buf
}

/// The dock's replies carry no report-id byte, so they start at the magic. Some
/// transports still deliver a leading zero; both shapes are accepted, because
/// the command byte is what identifies the answer either way.
pub fn reply_body(data: &[u8]) -> &[u8] {
    if data.len() > 3 && data[0] == 0 && data[1] == MAGIC1 && data[2] == MAGIC2 {
        &data[1..]
    } else {
        data
    }
}

pub fn reply_for(data: &[u8], cmd_id: u8) -> bool {
    let d = reply_body(data);
    d.len() > 3 && d[0] == MAGIC1 && d[1] == MAGIC2 && d[2] == cmd_id
}

impl DockHandle {
    pub fn open() -> Result<Self, String> {
        Ok(Self { dev: crate::hid::find_dock()? })
    }

    pub fn path(&self) -> String {
        self.dev.info.path.clone()
    }

    fn write_raw(&self, report: &[u8]) -> Result<(), String> {
        self.dev
            .dev
            .write(report)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Send a command and collect replies until one matches or `wait_ms` runs out.
    pub fn send(&self, cmd_id: u8, payload: &[u8], wait_ms: u64, size: usize) -> Result<Vec<Vec<u8>>, String> {
        self.write_raw(&build_sized(cmd_id, payload, size))?;
        let mut out = Vec::new();
        let mut buf = [0u8; 64];
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(wait_ms);
        while std::time::Instant::now() < deadline {
            match self.dev.dev.read_timeout(&mut buf, 40) {
                Ok(n) if n >= 4 => {
                    // Normalised: replies are stored starting at the magic, so
                    // every offset in this module is the one Flydigi documents.
                    let d = reply_body(&buf[..n]).to_vec();
                    if d.len() > 3 && d[0] == MAGIC1 && d[1] == MAGIC2 && d[2] == cmd_id {
                        out.push(d);
                        break;
                    }
                    if d.get(2) == Some(&REPORT_STATUS) {
                        out.push(d);
                    }
                }
                Ok(_) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(out)
    }

    pub fn read_info(&self) -> Result<DockInfo, String> {
        let replies = self.send(CMD_HEARTBEAT, &[], 500, PACKET_LEN)?;
        let data = replies
            .iter()
            .find(|r| reply_for(r, CMD_HEARTBEAT))
            .ok_or("the dock did not answer the heartbeat")?;
        if data.len() < 22 {
            return Err("short heartbeat reply".into());
        }
        let version = format!(
            "{}.{}.{}.{}",
            data[16] >> 4,
            data[16] & 0xF,
            data[17] >> 4,
            data[17] & 0xF
        );
        let firmware = if version.chars().all(|c| c == '0' || c == '.') {
            None
        } else {
            Some(version)
        };
        Ok(DockInfo {
            device_type: data[6],
            product: self.dev.info.product.clone(),
            firmware,
            uid: String::new(),
            nickname: None,
            sleep_when_charging: data[18] == 1,
            led_sync: data[19] == 1,
            close_with_system: data[20] == 1,
            show_animation_when_charging: data[21] == 1,
        })
    }

    /// Command 4: the 13-byte serial, as 26 hex digits. The heartbeat does not
    /// carry it, and its bytes 6..19 are something else entirely.
    pub fn read_uid(&self) -> Result<String, String> {
        let replies = self.send(CMD_READ_UID, &[], 400, PACKET_LEN)?;
        let data = replies
            .iter()
            .find(|r| reply_for(r, CMD_READ_UID))
            .ok_or("no uid reply")?;
        if data.len() < 19 {
            return Err("short uid reply".into());
        }
        Ok(data[6..19].iter().map(|b| format!("{b:02x}")).collect())
    }

    pub fn read_nickname(&self) -> Result<Option<String>, String> {
        let replies = self.send(CMD_READ_NICKNAME, &[], 400, PACKET_LEN)?;
        let data = replies
            .iter()
            .find(|r| reply_for(r, CMD_READ_NICKNAME))
            .ok_or("no nickname reply")?;
        if data.len() < 7 || data[3] <= 4 {
            return Ok(None);
        }
        let end = 6 + data[3] as usize - 4;
        if end > data.len() {
            return Ok(None);
        }
        let raw = &data[6..end];
        if raw.is_empty() || raw[0] == 0x00 || raw[0] == 0xFF {
            return Ok(None);
        }
        Ok(Some(String::from_utf8_lossy(raw).trim().to_string()))
    }

    pub fn full_info(&self) -> Result<DockInfo, String> {
        let mut info = self.read_info()?;
        info.uid = self.read_uid().unwrap_or_default();
        info.nickname = self.read_nickname().ok().flatten();
        Ok(info)
    }

    fn set_flag(&self, cmd: u8, enable: bool) -> Result<(), String> {
        let replies = self.send(cmd, &[if enable { 1 } else { 0 }], 500, PACKET_LEN)?;
        if replies.iter().any(|r| reply_for(r, cmd)) {
            Ok(())
        } else {
            Err(format!("the dock did not acknowledge command {cmd}"))
        }
    }

    pub fn set_sleep_when_charging(&self, on: bool) -> Result<(), String> {
        self.set_flag(CMD_SLEEP_WHEN_CHARGING, on)
    }
    pub fn set_led_sync(&self, on: bool) -> Result<(), String> {
        self.set_flag(CMD_LED_SYNC, on)
    }
    pub fn set_close_with_system(&self, on: bool) -> Result<(), String> {
        self.set_flag(CMD_CLOSE_WITH_SYSTEM, on)
    }
    pub fn set_power_display(&self, on: bool) -> Result<(), String> {
        self.set_flag(CMD_SHOW_ANIMATION, on)
    }

    /// Read the lighting header. The field order differs from the write's:
    /// a read answers mode, brightness, period, direction, count.
    pub fn read_led(&self) -> Result<LedConfig, String> {
        let replies = self.send(CMD_READ_LED, &[], 500, PACKET_LEN)?;
        let data = replies
            .iter()
            .find(|r| reply_for(r, CMD_READ_LED))
            .ok_or("the dock did not answer the lighting read")?;
        if data.len() < 9 {
            return Err("short lighting reply".into());
        }
        let count = data[8] as usize;
        let mut colours = Vec::new();
        if count > 0 && count < 10 {
            for i in 0..count {
                let base = 9 + i * 3;
                if base + 2 < data.len() {
                    colours.push((data[base], data[base + 1], data[base + 2]));
                }
            }
        }
        Ok(LedConfig {
            mode: data[4],
            mode_name: mode_name(data[4]).to_string(),
            brightness: data[5],
            period: data[6],
            direction: data[7],
            colours,
            frame_count: 0,
        })
    }

    /// One status report (239). A is "charging", not "docked": at full
    /// charge A drops to zero while S=6 and F=1 can indicate a seated pad,
    /// but are not enough on their own to confirm fresh contact.
    pub fn read_status(&self) -> Result<Option<DockStatus>, String> {
        self.write_raw(&build(CMD_HEARTBEAT, &[]))?;
        self.wait_status(1600)
    }

    /// Listen to unsolicited status reports without sending traffic to the
    /// dock once a second. Drain queued reports after a long frame upload so
    /// that an old charging state cannot trigger another upload.
    pub fn wait_status(&self, wait_ms: u64) -> Result<Option<DockStatus>, String> {
        let mut buf = [0u8; 64];
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(wait_ms);
        let mut latest = None;
        let mut drained = 0usize;
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() && latest.is_none() {
                return Ok(None);
            }
            let timeout = if latest.is_some() {
                0
            } else {
                remaining.as_millis().min(200) as i32
            };
            let count = match self.dev.dev.read_timeout(&mut buf, timeout) {
                Ok(n) if n >= 10 => {
                    if let Some(status) = parse_status(&buf[..n]) {
                        latest = Some(status);
                    }
                    n
                }
                Ok(n) => n,
                Err(e) => return Err(e.to_string()),
            };
            drained += usize::from(count > 0);
            if latest.is_some() && timeout == 0 && (count == 0 || drained >= 64) {
                return Ok(latest);
            }
        }
    }

    /// Upload a whole lighting config. `frames` are already in the wire's order
    /// and colour space; `encode` applies the gamma + floor the LEDs need.
    pub fn write_led_config(
        &self,
        mode: u8,
        brightness: u8,
        period: u8,
        direction: u8,
        colours: &[(u8, u8, u8)],
        frames: &[Vec<(u8, u8, u8)>],
        encode: bool,
    ) -> Result<usize, String> {
        let frames: Vec<Vec<(u8, u8, u8)>> = if encode {
            super::effects::encode_frames(frames)
        } else {
            frames.to_vec()
        };
        let blob = serialise(mode, brightness, period, direction, colours, &frames)?;
        let packs: Vec<&[u8]> = if blob.is_empty() {
            vec![&[]]
        } else {
            blob.chunks(PACK_BYTES).collect()
        };
        let total = packs.len();
        let start = [
            10u8,
            0,
            0,
            ((total >> 8) & 0xFF) as u8,
            (total & 0xFF) as u8,
        ];
        if self
            .send(CMD_WRITE_LED_START, &start, 1000, PACKET_LEN)?
            .iter()
            .all(|r| !reply_for(r, CMD_WRITE_LED_START))
        {
            return Err("the dock did not acknowledge the lighting write".into());
        }
        for (index, pack) in packs.iter().enumerate() {
            let mut head = vec![
                ((total >> 8) & 0xFF) as u8,
                (total & 0xFF) as u8,
                ((index >> 8) & 0xFF) as u8,
                (index & 0xFF) as u8,
                pack.len() as u8,
            ];
            head.extend_from_slice(pack);
            let replies = self.send(CMD_WRITE_LED_PACK, &head, 1000, PACK_PACKET_LEN)?;
            if replies.iter().all(|r| !reply_for(r, CMD_WRITE_LED_PACK)) {
                return Err(format!(
                    "the dock stopped acknowledging at pack {index} of {total} \
                     -- its frame memory now holds a partial animation, write a whole config"
                ));
            }
        }
        Ok(total)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DockStatus {
    pub charging: bool,
    pub level: u8,
    pub reported_present: bool,
    /// 00/06/01 is a full-charge hint only, not independent proof of contact:
    /// F=1 can persist while the pad is away on its 2.4 GHz link.
    pub full_hint: bool,
}

fn parse_status(data: &[u8]) -> Option<DockStatus> {
    let d = reply_body(data);
    if d.len() < 10 || !reply_for(d, REPORT_STATUS) {
        return None;
    }
    let charging = d[7] == 1;
    Some(DockStatus {
        charging,
        level: d[8],
        reported_present: d[9] == 1,
        full_hint: !charging && d[8] == 6 && d[9] == 1,
    })
}

#[cfg(test)]
mod status_tests {
    use super::*;

    #[test]
    fn charge_full_and_empty_are_distinct() {
        let packet = |a, s, f| [MAGIC1, MAGIC2, REPORT_STATUS, 8, 1, 0, 0x39, a, s, f];
        assert_eq!(parse_status(&packet(1, 3, 1)), Some(DockStatus { charging: true, level: 3, reported_present: true, full_hint: false }));
        assert_eq!(parse_status(&packet(0, 6, 1)), Some(DockStatus { charging: false, level: 6, reported_present: true, full_hint: true }));
        assert_eq!(parse_status(&packet(0, 0, 0)), Some(DockStatus { charging: false, level: 0, reported_present: false, full_hint: false }));
        assert!(parse_status(&packet(1, 2, 1)[..9]).is_none());
    }
}

/// The header order is `frame count, period, brightness, mode, direction, count`
/// — transposed from the read's, which is Flydigi's doing.
pub fn serialise(
    mode: u8,
    brightness: u8,
    period: u8,
    direction: u8,
    colours: &[(u8, u8, u8)],
    frames: &[Vec<(u8, u8, u8)>],
) -> Result<Vec<u8>, String> {
    if frames.len() > MAX_FRAMES {
        return Err(format!(
            "{} frames, and the frame count is one byte — at most {MAX_FRAMES}",
            frames.len()
        ));
    }
    for (i, f) in frames.iter().enumerate() {
        if f.len() != super::pad::LED_COUNT {
            return Err(format!(
                "frame {i} has {} colours and the dock has {} LEDs",
                f.len(),
                super::pad::LED_COUNT
            ));
        }
    }
    let mut out = vec![
        (frames.len() & 0xFF) as u8,
        period,
        brightness,
        mode,
        direction,
        colours.len() as u8,
    ];
    for c in colours {
        out.extend_from_slice(&[c.0, c.1, c.2]);
    }
    for frame in frames {
        for c in frame {
            out.extend_from_slice(&[c.0, c.1, c.2]);
        }
    }
    Ok(out)
}

pub fn js_round_pub(v: f64) -> i32 {
    round_js(v)
}
