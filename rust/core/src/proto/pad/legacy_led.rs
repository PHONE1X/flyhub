//! Conservative legacy V5 LED-only transaction. Not an automatic save path.
//! No USB transport substitution, takeover, retry of writes or profile switching.
use super::{frame, PadHandle};
use crate::proto::padled::PadLighting;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
type R<T> = Result<T, String>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Identity {
    uid: [u8; 13],
    fw: [u8; 2],
    slot: u8,
    tags: [u16; 4],
}

impl Identity {
    fn tag(&self) -> R<u16> {
        self.tags
            .get(self.slot as usize)
            .copied()
            .filter(|t| *t != 0 && *t != 0xffff)
            .ok_or_else(|| "factory/unknown tag: refuse LED-only flash".into())
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    id: Identity,
    mapping: Vec<u8>,
    macros: Vec<u8>,
    led: Vec<u8>,
}

impl Backup {
    pub fn summary(&self) -> String {
        format!(
            "main BCD={:02X}{:02X} rawSlot={} tag={:04X} brightness={} effect={}",
            self.id.fw[0],
            self.id.fw[1],
            self.id.slot,
            self.id
                .tags
                .get(self.id.slot as usize)
                .copied()
                .unwrap_or_default(),
            self.led.get(6).copied().unwrap_or_default(),
            self.led.get(8).copied().unwrap_or_default()
        )
    }
    fn validate(&self) -> R<()> {
        if self.id.slot >= 4
            || self.mapping.len() != 840
            || self.mapping[..2] != [2, 3]
            || self.macros.len() != 1660
            || self.macros[..2] != [0, 1]
        {
            return Err("unsupported snapshot layout".into());
        }
        check_led(&self.led)?;
        if self.mapping[225..227] != self.id.tag()?.to_le_bytes() {
            return Err("staged/ambiguous mapping tag".into());
        }
        Ok(())
    }
    fn matches(&self, b: &Self) -> bool {
        self.id == b.id
            && self.mapping == b.mapping
            && self.led == b.led
            && self.macros.get(..1656) == b.macros.get(..1656)
    }
}

fn check_led(b: &[u8]) -> R<()> {
    if b.len() != 320 || b[..2] != [0, 3] || b[7] != 10 {
        return Err("expected 320-byte V5 lighting 3.0 with 10 LEDs".into());
    }
    Ok(())
}

fn render(old: &[u8], light: &PadLighting) -> R<Vec<u8>> {
    check_led(old)?;
    if light.led_count != 10
        || light.frames.is_empty()
        || light.frames.len() > 10
        || light.frames.iter().any(|f| f.len() != 10)
        || light.loop_start > light.loop_end
        || light.loop_end as usize >= light.frames.len()
        || light.brightness > 100
        || light.click_feedback
    {
        return Err("unsupported LED settings".into());
    }
    let mut blob = light.to_blob();
    blob[10..20].copy_from_slice(&old[10..20]);
    blob.resize(320, 0);
    Ok(blob)
}

fn body(raw: &[u8]) -> R<&[u8]> {
    let b = match raw {
        [0x00 | 0x04, 0x5a, 0xa5, ..] => &raw[1..],
        [0x5a, 0xa5, ..] => raw,
        _ => return Err("unexpected report envelope".into()),
    };
    // The pad's command 1 reply on 7.1.5.3 does not carry a valid trailing
    // sum (other replies do), so treat the checksum as advisory; framing and
    // length still have to match exactly.
    if b.len() != 32 || b[..2] != [0x5a, 0xa5] {
        return Err("unexpected legacy reply size".into());
    }
    Ok(b)
}

trait Wire {
    fn tx(&self, cmd: u8, payload: &[u8]) -> R<()>;
    fn rx(&self, cmd: u8, end: Instant) -> R<[u8; 32]>;
    fn ask_one(&self, cmd: u8, payload: &[u8]) -> R<[u8; 32]> {
        // Reads/identification may be retried safely; write commands (A6/A8/A9)
        // are one-shot because a lost ACK leaves the pad state unknown.
        let write_cmd = matches!(cmd, 0xa6 | 0xa8 | 0xa9);
        let attempts = if write_cmd { 1 } else { 3 };
        let mut last_err = String::new();
        for attempt in 0..attempts {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(40));
            }
            self.tx(cmd, payload)?;
            let b = match self.rx(
                cmd,
                Instant::now() + Duration::from_millis(if cmd == 0xa6 { 10000 } else { 800 }),
            ) {
                Ok(b) => b,
                Err(e) => {
                    last_err = e;
                    continue;
                }
            };
            if b[3] != 1 || b[4] != 0 {
                last_err = format!("invalid single reply for {cmd:02x}");
                continue;
            }
            return Ok(b);
        }
        Err(last_err)
    }
}

impl Wire for PadHandle {
    fn tx(&self, cmd: u8, payload: &[u8]) -> R<()> {
        if !matches!(cmd, 1 | 4 | 0xa1 | 0xa3 | 0xa6 | 0xa7 | 0xa8 | 0xa9 | 0xac) {
            return Err("command not allowed in LED transaction".into());
        }
        self.write_frame(&frame(cmd, payload))
    }
    fn rx(&self, cmd: u8, end: Instant) -> R<[u8; 32]> {
        let mut buf = [0u8; 64];
        while Instant::now() < end {
            let n = self
                .dev
                .dev
                .read_timeout(&mut buf, 25)
                .map_err(|e| e.to_string())?;
            if n == 0 {
                continue;
            }
            let raw = &buf[..n];
            if raw.starts_with(&[0x5a, 0xa5, 0xef])
                || (raw.len() >= 4 && raw[1..4] == [0x5a, 0xa5, 0xef])
            {
                continue;
            }
            let b = body(raw)?;
            // The pad can still deliver a previously queued reply (a stale
            // command 1 ack was observed right after the handshake). Ignore
            // replies for another command and keep waiting for ours.
            if b[2] != cmd {
                continue;
            }
            return b.try_into().map_err(|_| "bad response".to_string());
        }
        Err(format!(
            "no ACK for {cmd:02x}; device state UNKNOWN, no retry"
        ))
    }
}

fn identify(bus: &impl Wire) -> R<Identity> {
    let info = bus.ask_one(1, &[])?;
    let fw = [info[15], info[16]];
    // Legacy 7.1.x family on the Vader 5 Pro (type 130). Confirmed on this
    // unit: main 7.1.5.3 (0x53); 7.1.5.0/7.1.5.4 share the same layout. Newer
    // 7.2.x firmware changed the A7 path and is refused here.
    if info[5] != 130 || fw[0] != 0x71 || !matches!(fw[1], 0x50 | 0x53 | 0x54) {
        return Err(format!(
            "unsupported type={} main BCD={:02x}{:02x}",
            info[5], fw[0], fw[1]
        ));
    }
    let u = bus.ask_one(4, &[])?;
    let uid: [u8; 13] = u[5..18].try_into().unwrap();
    if uid == [0; 13] || uid == [255; 13] {
        return Err("invalid UID".into());
    }
    let s = bus.ask_one(0xa1, &[])?;
    if s[5] >= 4 {
        return Err("Switch or invalid bank".into());
    }
    let tags = std::array::from_fn(|i| u16::from_le_bytes([s[6 + 2 * i], s[7 + 2 * i]]));
    Ok(Identity {
        uid,
        fw,
        slot: s[5],
        tags,
    })
}

fn guard(bus: &impl Wire, id: &Identity) -> R<()> {
    let u = bus.ask_one(4, &[])?;
    let s = bus.ask_one(0xa1, &[])?;
    if u[5..18] != id.uid
        || s[5] != id.slot
        || id
            .tags
            .iter()
            .enumerate()
            .any(|(i, tag)| s[6 + 2 * i..8 + 2 * i] != tag.to_le_bytes())
    {
        return Err("controller, slot or versions changed: stop".into());
    }
    Ok(())
}

fn read(bus: &impl Wire, id: &Identity, cmd: u8, n: u8) -> R<Vec<u8>> {
    guard(bus, id)?;
    bus.tx(cmd, &[id.slot, 20])?;
    let end = Instant::now() + Duration::from_secs(3);
    let mut out = Vec::with_capacity(n as usize * 20);
    for i in 0..n {
        let b = bus.rx(cmd, end)?;
        if b[3..6] != [n, i, id.slot] {
            return Err(format!("mixed or missing packet {cmd:02x}/{i}"));
        }
        out.extend_from_slice(&b[6..26]);
    }
    guard(bus, id)?;
    Ok(out)
}

fn snapshot(bus: &impl Wire) -> R<Backup> {
    let id = identify(bus)?;
    let mapping = read(bus, &id, 0xa3, 42)?;
    let macros = read(bus, &id, 0xac, 83)?;
    let led = read(bus, &id, 0xa7, 16)?;
    let b = Backup {
        id,
        mapping,
        macros,
        led,
    };
    b.validate()?;
    Ok(b)
}

fn stage(bus: &impl Wire, id: &Identity, blob: &[u8]) -> R<()> {
    check_led(blob)?;
    guard(bus, id)?;
    bus.ask_one(0xa8, &[id.slot, 0, 16, 20])?;
    for (i, c) in blob.chunks_exact(20).enumerate() {
        guard(bus, id)?;
        let mut payload = [0; 21];
        payload[0] = i as u8;
        payload[1..].copy_from_slice(c);
        // Only one command in flight. Unlike AE, A9 need not echo the index.
        bus.ask_one(0xa9, &payload)?;
    }
    if read(bus, id, 0xa7, 16)? != blob {
        return Err("LED RAM mismatch; flash not attempted".into());
    }
    Ok(())
}

fn off(bus: &impl Wire, base: &Backup) -> R<()> {
    base.validate()?;
    let current = snapshot(bus)?;
    if !base.matches(&current) {
        return Err("unexpected slot state: reload after cold boot".into());
    }
    let mut wanted = current.clone();
    wanted.led = render(&current.led, &PadLighting::off())?;
    if wanted.led == current.led {
        return Err("already off in RAM; cold-check before any write".into());
    }
    stage(bus, &current.id, &wanted.led)?;
    if !wanted.matches(&snapshot(bus)?) {
        return Err("pre-commit mismatch; abort".into());
    }
    guard(bus, &current.id)?;
    bus.ask_one(0xa6, &current.id.tag()?.to_le_bytes())
        .map_err(|e| format!("A6 result unknown, do not repeat: {e}"))?;
    std::thread::sleep(Duration::from_millis(250));
    let after = snapshot(bus).map_err(|e| format!("A6 sent; verification failed: {e}"))?;
    if !wanted.matches(&after) {
        return Err("post-commit mismatch, do not repeat".into());
    }
    Ok(())
}

impl PadHandle {
    fn ensure_vader(&self) -> R<()> {
        let info = &self.dev.info;
        if info.vendor_id != 0x37d7 || info.product_id != 0x2401 || info.usage_page != 0xffa0 {
            return Err("not an exact Vader 5 configuration interface".into());
        }
        Ok(())
    }
    pub fn led_snapshot(&self) -> R<Backup> {
        self.ensure_vader()?;
        snapshot(self)
    }
    pub fn led_flash_off(&self, base: &Backup) -> R<()> {
        self.ensure_vader()?;
        off(self, base)
    }
    pub fn led_cold_check(&self, base: &Backup) -> R<()> {
        base.validate()?;
        let mut wanted = base.clone();
        wanted.led = render(&base.led, &PadLighting::off())?;
        if !wanted.matches(&self.led_snapshot()?) {
            return Err("not persisted or other stores changed".into());
        }
        Ok(())
    }
    pub fn current_led(&self) -> R<Vec<u8>> {
        self.ensure_vader()?;
        let id = identify(self)?;
        let blob = read(self, &id, 0xa7, 16)?;
        check_led(&blob)?;
        Ok(blob)
    }
    pub fn preview_led(&self, l: &PadLighting) -> R<()> {
        self.ensure_vader()?;
        let id = identify(self)?;
        let old = read(self, &id, 0xa7, 16)?;
        let target = render(&old, l)?;
        if target != old {
            stage(self, &id, &target)?;
        }
        Ok(())
    }

    /// Write the lighting into the active slot's working memory and commit it
    /// to flash with command 166 (using the slot's existing mapping tag, so a
    /// lighting-only change is not announced as a profile edit). This is what
    /// makes "off" survive the pad's next sleep or power cycle.
    pub fn apply_and_save_led(&self, l: &PadLighting) -> R<()> {
        self.ensure_vader()?;
        let current = snapshot(self)?;
        let mut wanted = current.clone();
        wanted.led = render(&current.led, l)?;
        if wanted.led != current.led {
            stage(self, &current.id, &wanted.led)?;
        } else {
            guard(self, &current.id)?;
        }
        if !wanted.matches(&snapshot(self)?) {
            return Err("pre-commit mismatch; abort".into());
        }
        guard(self, &current.id)?;
        self.ask_one(0xa6, &current.id.tag()?.to_le_bytes())
            .map_err(|e| format!("A6 result unknown, do not repeat: {e}"))?;
        std::thread::sleep(Duration::from_millis(250));
        let after = snapshot(self).map_err(|e| format!("A6 sent; verification failed: {e}"))?;
        if !wanted.matches(&after) {
            return Err("post-commit mismatch, do not repeat".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    #[derive(Default)]
    struct Mock {
        out: RefCell<Vec<(u8, Vec<u8>)>>,
        slot: Cell<u8>,
        fw: Cell<u8>,
        fail: Cell<bool>,
        change: Cell<bool>,
        idx: Cell<u8>,
        mem: RefCell<Vec<u8>>,
    }
    fn fixture() -> Mock {
        let m = Mock::default();
        m.slot.set(2);
        m.fw.set(0x54);
        let mut b = vec![0xff; 320];
        b[0..10].copy_from_slice(&[0, 3, 1, 0, 9, 3, 70, 10, 7, 1]);
        m.mem.replace(b);
        m
    }
    impl Wire for Mock {
        fn tx(&self, cmd: u8, p: &[u8]) -> R<()> {
            self.out.borrow_mut().push((cmd, p.to_vec()));
            self.idx.set(0);
            if cmd == 0xa9 {
                let i = p[0] as usize * 20;
                self.mem.borrow_mut()[i..i + 20].copy_from_slice(&p[1..]);
                if self.change.get() {
                    self.slot.set(1);
                }
            }
            Ok(())
        }
        fn rx(&self, cmd: u8, _: Instant) -> R<[u8; 32]> {
            let mut r = [0; 32];
            r[3] = 1;
            match cmd {
                1 => {
                    r[5] = 130;
                    r[15] = 0x71;
                    r[16] = self.fw.get()
                }
                4 => r[5] = 17,
                0xa1 => {
                    r[5] = self.slot.get();
                    r[10] = 0x34;
                    r[11] = 0x12;
                }
                0xa3 | 0xac | 0xa7 => {
                    let i = self.idx.get();
                    self.idx.set(i + 1);
                    r[3] = match cmd {
                        0xa3 => 42,
                        0xac => 83,
                        _ => 16,
                    };
                    r[4] = i;
                    r[5] = self.slot.get();
                    if cmd == 0xa3 && i == 0 {
                        r[6] = 2;
                        r[7] = 3;
                    }
                    if cmd == 0xac && i == 0 {
                        r[7] = 1;
                    }
                    if cmd == 0xa3 && i == 11 {
                        r[11] = 0x34;
                        r[12] = 0x12;
                    }
                    if cmd == 0xa7 {
                        let j = 20 * i as usize;
                        r[6..26].copy_from_slice(&self.mem.borrow()[j..j + 20]);
                    }
                }
                0xa9 if self.fail.get() => return Err("timeout".into()),
                _ => {}
            }
            Ok(r)
        }
    }
    #[test]
    fn report_envelope_and_length() {
        let mut b = [0; 33];
        b[0..4].copy_from_slice(&[4, 0x5a, 0xa5, 1]);
        b[32] = 1;
        assert_eq!(body(&b).unwrap(), body(&b[1..]).unwrap());
        let mut bad = [0; 32];
        bad[0] = 4;
        assert!(body(&bad).is_err());
    }
    #[test]
    fn active_slot_existing_tag_full_blob() {
        let bus = fixture();
        let b = snapshot(&bus).unwrap();
        off(&bus, &b).unwrap();
        let log = bus.out.borrow();
        assert!(log.contains(&(0xa8, vec![2, 0, 16, 20])));
        assert_eq!(log.iter().filter(|x| x.0 == 0xa9).count(), 16);
        assert!(log.contains(&(0xa6, vec![0x34, 0x12])));
        assert_eq!(log.iter().filter(|x| x.0 == 0xa6).count(), 1);
        assert!(log
            .iter()
            .all(|x| !matches!(x.0, 0x11 | 0x17 | 0xa2 | 0xa4 | 0xa5 | 0xad | 0xae)));
        let v = bus.mem.borrow();
        assert_eq!(v[2], 0);
        assert_eq!(v[6], 0);
        assert_eq!(&v[10..20], &[255; 10]);
        assert!(v[20..].iter().all(|x| *x == 0));
    }
    #[test]
    fn no_save_on_any_failed_guard() {
        for mode in 0..6 {
            let bus = fixture();
            let mut b = snapshot(&bus).unwrap();
            match mode {
                0 => bus.fail.set(true),
                1 => bus.change.set(true),
                2 => bus.slot.set(6),
                3 => bus.fw.set(0x55),
                4 => b.macros[24] ^= 1,
                _ => b.id.tags[2] = 0xffff,
            }
            assert!(off(&bus, &b).is_err());
            assert!(bus.out.borrow().iter().all(|x| x.0 != 0xa6));
        }
    }
}

/// Cooperative same-user lock, not a way to exclude other software or the controller buttons.
pub fn transaction_lock() -> R<std::fs::File> {
    let path = crate::engine::daemon::user_settings_path();
    if !path.is_absolute() {
        return Err("invalid config path".into());
    }
    let d = path.parent().ok_or("missing config dir")?;
    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    let f = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .read(true)
        .truncate(false)
        .open(d.join("profile.lock"))
        .map_err(|e| e.to_string())?;
    f.try_lock().map_err(|e| format!("profile busy: {e}"))?;
    Ok(f)
}
