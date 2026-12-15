//! Loopback-only, one motion source, no raw-mode commands.
//! Wire reference: https://v1993.github.io/cemuhook-protocol/
use super::*;
use crate::proto::pad::PadHandle;
use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

fn crc(b: &[u8]) -> u32 {
    let mut x = !0u32;
    for (i, &n) in b.iter().enumerate() {
        if !(8..12).contains(&i) {
            x ^= u32::from(n);
        }
        for _ in 0..8 {
            x = (x >> 1) ^ if x & 1 != 0 { 0xedb88320 } else { 0 };
        }
    }
    !x
}
fn finish(mut b: Vec<u8>) -> Vec<u8> {
    let c = crc(&b);
    b[8..12].copy_from_slice(&c.to_le_bytes());
    b
}
fn base(kind: u32, n: usize) -> Vec<u8> {
    let mut b = vec![0; n];
    b[..4].copy_from_slice(b"DSUS");
    b[4..6].copy_from_slice(&DSU_VERSION.to_le_bytes());
    b[6..8].copy_from_slice(&((n - 16) as u16).to_le_bytes());
    b[12..16].copy_from_slice(&std::process::id().to_le_bytes());
    b[16..20].copy_from_slice(&kind.to_le_bytes());
    b
}
pub fn dsu_version_packet() -> Vec<u8> {
    let mut b = base(MSG_VERSION, 22);
    b[20..22].copy_from_slice(&DSU_VERSION.to_le_bytes());
    finish(b)
}
fn ports(slot: u8, live: bool) -> Vec<u8> {
    let mut b = base(MSG_PORTS, 32);
    b[20] = slot;
    if live && slot == 0 {
        b[21..24].copy_from_slice(&[2, 2, 1]);
    }
    finish(b)
}
pub fn dsu_ports_packet() -> Vec<u8> {
    ports(0, true)
}
fn packet(g: [f32; 3], a: [f32; 3], live: bool, seq: u32, us: u64) -> Vec<u8> {
    let mut b = base(MSG_DATA, 100);
    if live {
        b[21..24].copy_from_slice(&[2, 2, 1]);
        b[31] = 1;
    }
    b[32..36].copy_from_slice(&seq.to_le_bytes());
    b[40..44].fill(128);
    b[68..76].copy_from_slice(&us.to_le_bytes());
    for (i, v) in a.into_iter().chain(g).enumerate() {
        b[76 + i * 4..80 + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    finish(b)
}
pub fn dsu_data_packet(g: [f32; 3], a: [f32; 3], live: bool) -> Vec<u8> {
    packet(g, a, live, 0, 0)
}

fn parse_request(b: &[u8]) -> Option<(u32, &[u8])> {
    if b.len() < 20
        || &b[..4] != b"DSUC"
        || b[4..6] != DSU_VERSION.to_le_bytes()
        || usize::from(u16::from_le_bytes([b[6], b[7]])) + 16 != b.len()
        || b[8..12] != crc(b).to_le_bytes()
    {
        return None;
    }
    Some((u32::from_le_bytes(b[16..20].try_into().ok()?), &b[20..]))
}
#[derive(Default)]
struct Clients(HashMap<SocketAddr, Instant>);
impl Clients {
    fn pump(&mut self, s: &UdpSocket, live: bool) -> Result<(), String> {
        self.0.retain(|_, t| t.elapsed() < Duration::from_secs(5));
        let mut buf = [0; 512];
        for _ in 0..16 {
            let (n, peer) = match s.recv_from(&mut buf) {
                Ok(x) => x,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => continue,
                Err(e) => return Err(e.to_string()),
            };
            if !peer.ip().is_loopback() {
                continue;
            }
            match parse_request(&buf[..n]) {
                Some((MSG_VERSION, [])) => {
                    let _ = s.send_to(&dsu_version_packet(), peer);
                }
                Some((MSG_PORTS, p))
                    if (5..=8).contains(&p.len())
                        && p[..4] == ((p.len() - 4) as u32).to_le_bytes() =>
                {
                    for &slot in &p[4..] {
                        if slot < 4 {
                            let _ = s.send_to(&ports(slot, live), peer);
                        }
                    }
                }
                Some((MSG_DATA, p))
                    if live
                        && p.len() == 8
                        && p[0] <= 3
                        && (p[0] & 1 == 0 || p[1] == 0)
                        && (p[0] & 2 == 0 || p[2..] == [0; 6])
                        && (self.0.len() < 8 || self.0.contains_key(&peer)) =>
                {
                    self.0.insert(peer, Instant::now());
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn publish(&self, s: &UdpSocket, b: &[u8]) {
        for peer in self.0.keys() {
            let _ = s.send_to(b, peer);
        }
    }
}

/// Minimal DSU publisher for the active native-gyro stream. Binds the standard
/// Cemuhook port on loopback only and serves version/ports/data requests.
pub struct Publisher {
    socket: UdpSocket,
    clients: Clients,
    seq: u32,
    start: Instant,
}
impl Publisher {
    pub fn open() -> Result<Self, String> {
        let socket = UdpSocket::bind(("127.0.0.1", DSU_PORT)).map_err(|e| format!("DSU port {DSU_PORT}: {e}"))?;
        socket.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Self { socket, clients: Clients::default(), seq: 0, start: Instant::now() })
    }
    pub fn clients(&self) -> usize { self.clients.0.len() }
    pub fn tick(&mut self, live: bool) -> Result<(), String> {
        if !live { self.clients.0.clear(); }
        self.clients.pump(&self.socket, live)
    }
    pub fn publish(&mut self, gyro_raw: [i16; 3], accel_raw: [i16; 3]) {
        self.seq = self.seq.wrapping_add(1);
        let gs = 2000.0f32 / 32768.0;
        let g = [gyro_raw[0] as f32 * gs, gyro_raw[1] as f32 * gs, gyro_raw[2] as f32 * gs];
        let a = [accel_raw[0] as f32 / 4096.0, accel_raw[1] as f32 / 4096.0, accel_raw[2] as f32 / 4096.0];
        let axes = |v: [f32; 3]| [v[0], v[2], -v[1]];
        let us = self.start.elapsed().as_micros() as u64;
        let b = packet(axes(g), axes(a), true, self.seq, us);
        self.clients.publish(&self.socket, &b);
    }
}

#[derive(Default, Clone)]
pub struct Bridge {
    active: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    text: Arc<Mutex<String>>,
}
impl Bridge {
    pub fn running(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub fn status(&self) -> String {
        self.text.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn show(&self, s: &str) {
        *self.text.lock().unwrap_or_else(|e| e.into_inner()) = s.into();
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Release)
    }
    pub fn start(&self) {
        if self.active.swap(true, Ordering::AcqRel) {
            return;
        }
        self.cancel.store(false, Ordering::Release);
        self.show("…");
        let b = self.clone();
        let launch = std::thread::Builder::new()
            .name("passive-dsu".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| b.run());
                match result {
                    Ok(Ok(())) => b.show("OFF"),
                    Ok(Err(e)) => b.show(&e),
                    Err(_) => b.show("IMU worker panic"),
                };
                b.active.store(false, Ordering::Release);
            });
        if let Err(e) = launch {
            self.show(&e.to_string());
            self.active.store(false, Ordering::Release);
        }
    }
    fn run(&self) -> Result<(), String> {
        let s = UdpSocket::bind(("127.0.0.1", DSU_PORT)).map_err(|e| e.to_string())?;
        s.set_nonblocking(true).map_err(|e| e.to_string())?;
        let pad = PadHandle::open()?;
        let cfg = MotionSettings {
            gyro_scale: 2000.0 / 32768.0,
            invert: [false; 3],
            auto_calibrate: false,
            ..Default::default()
        };
        let mut clients = Clients::default();
        let start = Instant::now();
        let mut seq = 0u32;
        let mut last = None::<Instant>;
        let mut tick = Instant::now();
        let mut count = 0;
        self.show("EF: 0 Hz");
        while !self.cancel.load(Ordering::Acquire) {
            let sample = pad
                .read_input(20)?
                .filter(|r| r.has_motion && r.sample.accel != [0; 3]);
            if sample.is_some() {
                last = Some(Instant::now());
            }
            let live = last.is_some_and(|t| t.elapsed() < Duration::from_millis(250));
            if !live {
                clients.0.clear();
            }
            clients.pump(&s, live)?;
            if let Some(input) = sample {
                count += 1;
                seq = seq.wrapping_add(1);
                if !clients.0.is_empty() {
                    let (g, a) = to_dsu(input.sample, &cfg, &Sample::default());
                    // Provisional SDL sensor axes. Confirm orientations with the target emulator.
                    let axes = |v: [f32; 3]| [v[0], v[2], -v[1]];
                    clients.publish(
                        &s,
                        &packet(
                            axes(g),
                            axes(a),
                            true,
                            seq,
                            start.elapsed().as_micros() as u64,
                        ),
                    );
                }
            }
            if tick.elapsed() >= Duration::from_secs(1) {
                self.show(&format!(
                    "EF: {:.0} Hz · DSU: {}",
                    count as f32 / tick.elapsed().as_secs_f32(),
                    clients.0.len()
                ));
                count = 0;
                tick = Instant::now();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn client(kind: u32, p: &[u8]) -> Vec<u8> {
        let mut b = base(kind, 20 + p.len());
        b[..4].copy_from_slice(b"DSUC");
        b[20..].copy_from_slice(p);
        finish(b)
    }
    #[test]
    fn layout_and_invalid_crc() {
        let b = packet([1., 2., 3.], [4., 5., 6.], true, 7, 9);
        assert_eq!(&b[6..8], &84u16.to_le_bytes());
        assert_eq!(&b[16..20], &MSG_DATA.to_le_bytes());
        assert_eq!(&b[32..36], &7u32.to_le_bytes());
        assert_eq!(&b[68..76], &9u64.to_le_bytes());
        assert_eq!(&b[76..80], &4f32.to_le_bytes());
        assert_eq!(&b[88..92], &1f32.to_le_bytes());
        let mut bad = client(MSG_DATA, &[0; 8]);
        bad[21] ^= 3;
        assert!(parse_request(&bad).is_none());
        let val = to_dsu(
            Sample {
                gyro: [32767; 3],
                accel: [32767; 3],
            },
            &MotionSettings::default(),
            &Sample {
                gyro: [-32768; 3],
                accel: [-32768; 3],
            },
        );
        assert!(val.0[1] > 0.0 && val.1[0] > 0.);
    }
    #[test]
    fn real_local_udp_registration_and_motion() {
        let bind = || UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let a = bind();
        let b = bind();
        let dst = a.local_addr().unwrap();
        a.set_nonblocking(true).unwrap();
        b.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let mut subs = Clients::default();
        for msg in [
            client(MSG_VERSION, &[]),
            client(MSG_PORTS, &[1, 0, 0, 0, 0]),
            client(MSG_DATA, &[0; 8]),
        ] {
            b.send_to(&msg, dst).unwrap();
        }
        let end = Instant::now() + Duration::from_secs(1);
        while subs.0.is_empty() && Instant::now() < end {
            subs.pump(&a, true).unwrap();
        }
        assert_eq!(subs.0.len(), 1);
        subs.publish(&a, &packet([3.; 3], [1.; 3], true, 7, 9));
        let mut buf = [0; 256];
        for n in [22, 32, 100] {
            assert_eq!(b.recv_from(&mut buf).unwrap().0, n);
            assert_eq!(&buf[..4], b"DSUS");
            assert_eq!(&buf[8..12], &crc(&buf[..n]).to_le_bytes());
        }
    }
}
