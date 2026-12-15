//! Native gyroscope mode: the real IMU in space, not the pad's stick mix.
//!
//! The pad streams 5A A5 EF reports (~440 Hz on firmware 7.1.5.3) while
//! command 0x11 has bits `controller_data=1, raw=1`. The stream carries the
//! gyroscope and accelerometer, so the host can turn rotation into real mouse
//! movement and/or publish it as a Cemuhook DSU motion source (UDP 26760),
//! while XInput stays the controller games already see.
//!
//! The gyro algorithm follows The Tux InVader's measured player/controller-space
//! aiming: drift is calibrated only while the pad rests, gravity keeps the up
//! direction for player space, and sensitivity is in mouse counts per degree.

use crate::proto::motion::{Publisher, Sample};
use crate::proto::pad::PadHandle;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const GYRO_DPS_PER_UNIT: f32 = 2000.0 / 32768.0;
const ACCEL_UNIT_PER_G: f32 = 4096.0;

fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    v.max(lo).min(hi)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NativeGyroConfig {
    /// Move the system pointer (gyro aiming in any game).
    pub mouse: bool,
    /// Serve Cemuhook DSU at 127.0.0.1:26760.
    pub dsu: bool,
    /// Mouse counts per degree of rotation.
    pub sensitivity: f32,
    pub horizontal_scale: f32,
    pub vertical_scale: f32,
    pub invert_x: bool,
    pub invert_y: bool,
    /// Use TURBO to toggle aiming; off = always on while native mode runs.
    pub use_toggle: bool,
    /// Player space: yaw around the room's up direction instead of pad axis.
    pub player_space: bool,
    /// Rotation slower than this deg/s (hand tremor) is scaled down.
    pub tightening: f32,
}

impl Default for NativeGyroConfig {
    fn default() -> Self {
        Self {
            mouse: true,
            dsu: true,
            sensitivity: 15.0,
            horizontal_scale: 1.0,
            vertical_scale: 1.0,
            invert_x: false,
            invert_y: false,
            use_toggle: false,
            player_space: false,
            tightening: 1.0,
        }
    }
}

/// A snapshot of the native gyro worker for the UI.
#[derive(Debug, Clone, Default, Serialize)]
pub struct NativeStatus {
    pub running: bool,
    pub text: String,
    pub hz: f32,
    pub gyro_on: bool,
    pub dsu_clients: usize,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct NativeGyroManager {
    active: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    status: Arc<Mutex<NativeStatus>>,
    config: Arc<Mutex<NativeGyroConfig>>,
    join: Arc<Mutex<Option<std::thread::JoinHandle<()>>>>,
}

impl Default for NativeGyroManager {
    fn default() -> Self {
        Self {
            active: Arc::new(AtomicBool::new(false)),
            cancel: Arc::new(AtomicBool::new(false)),
            status: Arc::new(Mutex::new(NativeStatus::default())),
            config: Arc::new(Mutex::new(NativeGyroConfig::default())),
            join: Arc::new(Mutex::new(None)),
        }
    }
}

impl NativeGyroManager {
    pub fn running(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub fn status(&self) -> NativeStatus {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn update_config(&self, cfg: NativeGyroConfig) {
        if let Ok(mut c) = self.config.lock() {
            *c = cfg;
        }
    }
    pub fn start_with(&self, cfg: NativeGyroConfig) {
        self.update_config(cfg);
        self.start();
    }
    pub fn start(&self) {
        if self.active.swap(true, Ordering::AcqRel) {
            return;
        }
        self.cancel.store(false, Ordering::Release);
        {
            let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
            *st = NativeStatus { running: true, text: "Запуск…".into(), ..Default::default() };
        }
        let cancel = self.cancel.clone();
        let status = self.status.clone();
        let config = self.config.clone();
        let active = self.active.clone();
        let handle = std::thread::Builder::new().name("native-gyro".into()).spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_native(config, status.clone(), cancel)
            }));
            let err = match result {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e),
                Err(_) => Some("native gyro worker panic".to_string()),
            };
            let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
            st.running = false;
            st.gyro_on = false;
            if let Some(e) = err {
                st.error = Some(e.clone());
                st.text = format!("Ошибка: {e}");
            } else if st.error.is_none() {
                st.text = "Остановлен".into();
            }
            active.store(false, Ordering::Release);
        });
        if let Ok(mut j) = self.join.lock() {
            *j = handle.ok();
        }
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Release);
        let handle = self.join.lock().ok().and_then(|mut j| j.take());
        if let Some(h) = handle {
            if h.thread().id() != std::thread::current().id() {
                let _ = h.join();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Gyro aiming (controller/player space, resting-drift calibration)
// ---------------------------------------------------------------------------

const REST_TIME_CONSTANT_S: f32 = 0.5;
const REST_GYRO_SD_DPS: f32 = 0.25;
const REST_ACCEL_SD_G: f32 = 0.006;
const REST_TURN_DPS: f32 = 1.0;
const SETTLE_S: f32 = 1.0;
const BIAS_TIME_CONSTANT_S: f32 = 2.0;
const GRAVITY_CORRECTION_S: f32 = 0.5;
const PLAYER_YAW_RELAX: f32 = 1.41;

struct GyroAim {
    enabled: bool,
    button_down: bool,
    bias: [f32; 3],
    rest_s: f32,
    gyro_mean: [f32; 3],
    gyro_var: [f32; 3],
    accel_mean: Option<[f32; 3]>,
    accel_var: [f32; 3],
    up: Option<[f32; 3]>,
    remainder: [f32; 2],
}

impl GyroAim {
    fn new() -> Self {
        Self {
            enabled: false,
            button_down: false,
            bias: [0.0; 3],
            rest_s: 0.0,
            gyro_mean: [0.0; 3],
            gyro_var: [(2.0 * REST_GYRO_SD_DPS).powi(2); 3],
            accel_mean: None,
            accel_var: [(2.0 * REST_ACCEL_SD_G).powi(2); 3],
            up: None,
            remainder: [0.0; 2],
        }
    }

    /// Process one report; returns (mouse dx, mouse dy, toggled, enabled).
    fn step(&mut self, sample: &Sample, turbo: bool, dt: f32, cfg: &NativeGyroConfig) -> (i32, i32, bool, bool) {
        let mut toggled = false;
        if cfg.use_toggle {
            if turbo && !self.button_down {
                self.enabled = !self.enabled;
                self.remainder = [0.0; 2];
                toggled = true;
            }
        } else {
            self.enabled = true;
        }
        self.button_down = turbo;

        let raw = [
            sample.gyro[0] as f32 * GYRO_DPS_PER_UNIT,
            sample.gyro[1] as f32 * GYRO_DPS_PER_UNIT,
            sample.gyro[2] as f32 * GYRO_DPS_PER_UNIT,
        ];
        let accel = [
            sample.accel[0] as f32 / ACCEL_UNIT_PER_G,
            sample.accel[1] as f32 / ACCEL_UNIT_PER_G,
            sample.accel[2] as f32 / ACCEL_UNIT_PER_G,
        ];
        let rates = self.calibrated_rates(raw, accel, dt);
        self.track_gravity(rates, accel, dt);

        if !self.enabled {
            return (0, 0, toggled, false);
        }
        let turn_x = -self.tighten(self.yaw(rates, cfg.player_space), cfg.tightening) * dt;
        let turn_y = -self.tighten(rates[0], cfg.tightening) * dt;
        self.remainder[0] += turn_x * cfg.sensitivity * cfg.horizontal_scale * if cfg.invert_x { -1.0 } else { 1.0 };
        self.remainder[1] += turn_y * cfg.sensitivity * cfg.vertical_scale * if cfg.invert_y { -1.0 } else { 1.0 };
        let dx = self.remainder[0].trunc() as i32;
        let dy = self.remainder[1].trunc() as i32;
        self.remainder[0] -= dx as f32;
        self.remainder[1] -= dy as f32;
        (dx, dy, toggled, true)
    }

    fn calibrated_rates(&mut self, raw: [f32; 3], accel: [f32; 3], dt: f32) -> [f32; 3] {
        let alpha = clamp(dt / REST_TIME_CONSTANT_S, 0.0, 1.0);
        if self.accel_mean.is_none() {
            self.accel_mean = Some(accel);
        }
        for i in 0..3 {
            let d = raw[i] - self.gyro_mean[i];
            self.gyro_mean[i] += alpha * d;
            self.gyro_var[i] += alpha * (d * d - self.gyro_var[i]);
            let am = self.accel_mean.as_mut().unwrap();
            let da = accel[i] - am[i];
            am[i] += alpha * da;
            self.accel_var[i] += alpha * (da * da - self.accel_var[i]);
        }
        let gravity = (accel[0] * accel[0] + accel[1] * accel[1] + accel[2] * accel[2]).sqrt();
        let resting = self.gyro_var.iter().all(|v| *v < REST_GYRO_SD_DPS * REST_GYRO_SD_DPS)
            && self.accel_var.iter().all(|v| *v < REST_ACCEL_SD_G * REST_ACCEL_SD_G)
            && (0..3).all(|i| (self.gyro_mean[i] - self.bias[i]).abs() < REST_TURN_DPS)
            && (gravity - 1.0).abs() < 0.1;
        if resting {
            self.rest_s += dt;
            if self.rest_s >= SETTLE_S {
                let follow = clamp(dt / BIAS_TIME_CONSTANT_S, 0.0, 1.0);
                for i in 0..3 {
                    self.bias[i] += (raw[i] - self.bias[i]) * follow;
                }
            }
        } else {
            self.rest_s = 0.0;
        }
        [raw[0] - self.bias[0], raw[1] - self.bias[1], raw[2] - self.bias[2]]
    }

    fn track_gravity(&mut self, rates: [f32; 3], accel: [f32; 3], dt: f32) {
        let gravity = (accel[0] * accel[0] + accel[1] * accel[1] + accel[2] * accel[2]).sqrt();
        if gravity < 0.01 {
            return;
        }
        if self.up.is_none() {
            if gravity > 0.5 {
                self.up = Some([accel[0] / gravity, accel[1] / gravity, accel[2] / gravity]);
            }
            return;
        }
        let w = [rates[0].to_radians(), rates[1].to_radians(), rates[2].to_radians()];
        let [ux, uy, uz] = self.up.unwrap();
        let mut nx = ux + (uy * w[2] - uz * w[1]) * dt;
        let mut ny = uy + (uz * w[0] - ux * w[2]) * dt;
        let mut nz = uz + (ux * w[1] - uy * w[0]) * dt;
        if gravity > 0.7 && gravity < 1.3 {
            let pull = clamp(dt / GRAVITY_CORRECTION_S, 0.0, 1.0);
            nx += (accel[0] / gravity - nx) * pull;
            ny += (accel[1] / gravity - ny) * pull;
            nz += (accel[2] / gravity - nz) * pull;
        }
        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(0.0001);
        self.up = Some([nx / len, ny / len, nz / len]);
    }

    fn yaw(&self, rates: [f32; 3], player_space: bool) -> f32 {
        let (_pitch, roll, yaw) = (rates[0], rates[1], rates[2]);
        if !player_space {
            return yaw;
        }
        let Some(up) = self.up else { return yaw };
        let around = roll * up[1] + yaw * up[2];
        let mag = (roll * roll + yaw * yaw).sqrt();
        around.signum() * (around.abs() * PLAYER_YAW_RELAX).min(mag)
    }

    fn tighten(&self, rate: f32, threshold: f32) -> f32 {
        if threshold <= 0.0 || rate.abs() >= threshold {
            rate
        } else {
            rate * rate.abs() / threshold
        }
    }
}

// ---------------------------------------------------------------------------
// Platform pointer output
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
struct Mouse {
    dev: evdev::uinput::VirtualDevice,
}

#[cfg(target_os = "linux")]
impl Mouse {
    fn new() -> Result<Self, String> {
        use evdev::{AttributeSet, RelativeAxisCode};
        use evdev::uinput::VirtualDevice;
        let mut axes = AttributeSet::<RelativeAxisCode>::new();
        axes.insert(RelativeAxisCode::REL_X);
        axes.insert(RelativeAxisCode::REL_Y);
        let dev = VirtualDevice::builder()
            .map_err(|e| format!("/dev/uinput: {e}"))?
            .name("FlyHub Gyro Mouse")
            .with_relative_axes(&axes)
            .map_err(|e| e.to_string())?
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { dev })
    }
    fn move_by(&mut self, dx: i32, dy: i32) -> Result<(), String> {
        use evdev::{EventType, InputEvent, RelativeAxisCode};
        let mut ev = Vec::new();
        if dx != 0 {
            ev.push(InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_X.0, dx));
        }
        if dy != 0 {
            ev.push(InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_Y.0, dy));
        }
        if !ev.is_empty() {
            self.dev.emit(&ev).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

#[cfg(windows)]
struct Mouse;

#[cfg(windows)]
impl Mouse {
    fn new() -> Result<Self, String> {
        Ok(Self)
    }
    fn move_by(&mut self, dx: i32, dy: i32) -> Result<(), String> {
        crate::output::windows::mouse_move(dx, dy)
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
struct Mouse;
#[cfg(not(any(target_os = "linux", windows)))]
impl Mouse {
    fn new() -> Result<Self, String> { Err("native gyro pointer output is not supported here".into()) }
    fn move_by(&mut self, _dx: i32, _dy: i32) -> Result<(), String> { Ok(()) }
}

// ---------------------------------------------------------------------------
// Linux service coordination
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
fn stop_vader5_mode() -> bool {
    // The old vader5-mode user unit re-sends the XInput mode frame every 60 s,
    // which clears the raw-data bit. Pause it only while native gyro is active.
    let active = std::process::Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", "vader5-mode.service"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if active {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "stop", "vader5-mode.service"])
            .status();
    }
    active
}

#[cfg(target_os = "linux")]
fn restore_vader5_mode(was_active: bool) {
    if was_active {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "start", "vader5-mode.service"])
            .status();
    }
}

struct RawOffGuard<'a> {
    pad: &'a PadHandle,
}
impl Drop for RawOffGuard<'_> {
    fn drop(&mut self) {
        let _ = self.pad.set_raw_data(false);
    }
}

fn run_native(
    config: Arc<Mutex<NativeGyroConfig>>,
    status: Arc<Mutex<NativeStatus>>,
    cancel: Arc<AtomicBool>,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let vader_mode_was = stop_vader5_mode();
    let result = run_native_inner(config, status.clone(), cancel);
    #[cfg(target_os = "linux")]
    restore_vader5_mode(vader_mode_was);
    result
}

fn run_native_inner(
    config: Arc<Mutex<NativeGyroConfig>>,
    status: Arc<Mutex<NativeStatus>>,
    cancel: Arc<AtomicBool>,
) -> Result<(), String> {
    let pad = PadHandle::open_wait(std::time::Duration::from_secs(2))?;
    pad.set_raw_data(true)?;
    let _raw_off = RawOffGuard { pad: &pad };

    let mut mouse: Option<Mouse> = None;
    let mut dsu: Option<Publisher> = None;
    let mut dsu_wanted = false;
    let mut dsu_error: Option<String> = None;
    let mut aim = GyroAim::new();

    let mut hz_count = 0u32;
    let mut tick = Instant::now();
    let mut last_report: Option<Instant> = None;
    let mut last_keepalive = Instant::now();
    let mut last_sample_at: Option<Instant> = None;
    let mut gyro_on = false;
    let mut seen = false;

    while !cancel.load(Ordering::Acquire) {
        let now = Instant::now();
        let cfg = config.lock().unwrap_or_else(|e| e.into_inner()).clone();

        if cfg.dsu && !dsu_wanted {
            dsu_wanted = true;
            match Publisher::open() {
                Ok(p) => dsu = Some(p),
                Err(e) => dsu_error = Some(e),
            }
        } else if !cfg.dsu && dsu_wanted {
            dsu_wanted = false;
            dsu = None;
        }
        if cfg.mouse && mouse.is_none() {
            mouse = Some(Mouse::new()?);
        }

        match pad.read_input(20) {
            Ok(Some(input)) => {
                if !input.has_motion {
                    continue;
                }
                seen = true;
                last_report = Some(now);
                hz_count += 1;
                let dt = last_sample_at
                    .map(|t| (now - t).as_secs_f32().clamp(0.0005, 0.05))
                    .unwrap_or(0.002);
                last_sample_at = Some(now);
                let turbo = (input.extra2 & 0x02) != 0;
                let (dx, dy, _toggled, on) = aim.step(&input.sample, turbo, dt, &cfg);
                gyro_on = on;
                if cfg.mouse && (dx != 0 || dy != 0) {
                    if let Some(m) = mouse.as_mut() {
                        m.move_by(dx, dy)?;
                    }
                }
                if let Some(d) = dsu.as_mut() {
                    let live = last_report.map(|t| t.elapsed() < std::time::Duration::from_millis(250)).unwrap_or(false);
                    let _ = d.tick(live);
                    d.publish(input.sample.gyro, input.sample.accel);
                }
            }
            Ok(None) => {
                if let Some(d) = dsu.as_mut() {
                    let _ = d.tick(false);
                }
            }
            Err(e) => return Err(e),
        }

        let timed_out = last_report.map(|t| t.elapsed() > std::time::Duration::from_millis(500)).unwrap_or_else(|| now.duration_since(last_keepalive) > std::time::Duration::from_millis(500));
        if timed_out && now.duration_since(last_keepalive) >= std::time::Duration::from_millis(500) {
            last_keepalive = now;
            if seen {
                let _ = pad.raw_stream_frame(true);
            } else {
                let _ = pad.set_raw_data(true);
            }
        }

        if tick.elapsed() >= std::time::Duration::from_secs(1) {
            let hz = hz_count as f32 / tick.elapsed().as_secs_f32();
            hz_count = 0;
            tick = Instant::now();
            let mut st = status.lock().unwrap_or_else(|e| e.into_inner());
            st.running = true;
            st.hz = hz;
            st.gyro_on = gyro_on;
            st.dsu_clients = dsu.as_ref().map(|d| d.clients()).unwrap_or(0);
            st.error = dsu_error.clone();
            st.text = if !seen {
                "Нет потока EF: пад спит или не в XInput.".into()
            } else {
                let g = if !cfg.mouse { "мышь выкл".into() }
                    else if gyro_on { format!("гироскоп вкл") }
                    else { "гироскоп выкл (Turbo)".into() };
                let d = if dsu.is_some() { format!("DSU: {} кл.", st.dsu_clients) }
                    else if let Some(e) = &dsu_error { format!("DSU ошибка: {e}") }
                    else { "DSU выкл".into() };
                format!("EF {:.0} Гц · {} · {}", hz, g, d)
            };
        }
        if last_sample_at.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn still_pad_calibrates_and_does_not_move_pointer() {
        let cfg = NativeGyroConfig::default();
        let mut aim = GyroAim::new();
        let still = Sample { gyro: [1, -1, 2], accel: [0, 0, 4100] };
        let mut dx = 0;
        let mut dy = 0;
        for _ in 0..1200 {
            let (x, y, _, _) = aim.step(&still, false, 0.002, &cfg);
            dx += x;
            dy += y;
        }
        assert_eq!((dx, dy), (0, 0));
        assert!(aim.bias[2].abs() < 1.0);
    }

    #[test]
    fn yaw_turns_into_horizontal_movement() {
        let mut cfg = NativeGyroConfig::default();
        cfg.sensitivity = 15.0;
        let mut aim = GyroAim::new();
        aim.enabled = true;
        let turning = Sample { gyro: [0, 0, 1000], accel: [0, 0, 4096] };
        let mut total = 0;
        for _ in 0..250 {
            let (x, _, _, _) = aim.step(&turning, false, 0.002, &cfg);
            total += x.abs();
        }
        assert!(total > 50, "gyro should move the pointer, got {total}");
    }
}
