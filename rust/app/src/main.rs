//! FlyHub — native interface for the Flydigi Vader 5 Pro and the CD2 dock.
//!
//! egui, not a webview: every widget is drawn here, in Rust, and calls the
//! device code in `flyhub-core` directly.
//!
//! `flyhub --engine` runs the trigger engine service instead of the window
//! (Linux: a root systemd unit; it needs tracefs for the kprobe).

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod audio;
mod battery;
mod dockview;
mod dockmusic;
mod hotkeys;
mod theme;
mod views;

use eframe::egui;
use flyhub_core::proto::profile::Profile;
use flyhub_core::proto::remap::RemapSettings;
use flyhub_core::proto::triggers::TriggerSettings;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Controller,
    Buttons,
    Profiles,
    Triggers,
    Gyro,
    Light,
    Dock,
    Motors,
    About,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct App {
    pub ru: bool,
    pub page: Page,
    pub toast: Option<Toast>,

    pub pad_online: bool,
    pub dock_online: bool,
    pub pad_status: Option<flyhub_core::proto::pad::PadStatus>,
    pub active_slot: Option<u8>,
    pub last_poll: Instant,

    // Profiles: read once, on request — reading a slot makes it live on this
    // firmware, so the app never reads behind the player's back.
    pub profiles: Vec<Profile>,
    pub profiles_loaded: bool,
    pub library_name: String,
    /// Pending key-table edits for the active slot: key id -> target.
    pub key_edits: std::collections::BTreeMap<u8, u8>,
    pub motion_edit: Option<[u8; 8]>,

    pub pad_light: Option<flyhub_core::proto::padled::PadLighting>,
    pub light_colour: [u8; 3],
    pub light_brightness: u8,

    pub dock_info: Option<flyhub_core::proto::dock::DockInfo>,
    pub dock_led: Option<flyhub_core::proto::dock::LedConfig>,
    pub dock_mode: String,
    pub dock_brightness: u8,
    pub dock_period: u8,
    pub dock_colour1: [u8; 3],
    pub dock_colour2: [u8; 3],
    pub dock_spark_fix: bool,

    pub trig: TriggerSettings,
    pub trig_stats: Option<flyhub_core::engine::daemon::TriggerStats>,
    pub trig_dirty_at: Option<Instant>,
    pub trig_poll: Instant,
    /// Latest stats from a background poller. Asking the engine from `update`
    /// meant a 3 s socket timeout on the UI thread whenever the engine was busy
    /// writing to a congested pad — the window then showed "not responding".
    pub trig_live: std::sync::Arc<std::sync::Mutex<Option<flyhub_core::engine::daemon::TriggerStats>>>,
    /// Device list, refreshed by the poller: enumerating HID on the UI thread
    /// took milliseconds per frame.
    pub device_list: Vec<flyhub_core::hid::HidNode>,
    /// Newest trigger settings waiting to be sent; the worker coalesces them.
    pub trig_tx: Option<std::sync::mpsc::Sender<TriggerSettings>>,
    trig_join: Option<std::thread::JoinHandle<()>>,
    trig_err: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    heartbeat: Instant,

    pub remap: RemapSettings,
    pub remap_service: Option<std::sync::Arc<flyhub_core::service::PadService>>,
    pub new_bind: views::NewBind,

    pub motors: [u8; 4],
    pub gyro_sample: Option<flyhub_core::proto::motion::Sample>,
    pub native_gyro: flyhub_core::native::NativeGyroConfig,
    pub native_gyro_mgr: flyhub_core::native::NativeGyroManager,
    pub battery: Option<battery::Record>,

    // Hardware work runs on threads; results come back as closures applied
    // here, so `update` never blocks on a HID round-trip.
    pub bg_tx: std::sync::mpsc::Sender<Apply>,
    pub bg_rx: std::sync::mpsc::Receiver<Apply>,
    pub busy: std::collections::HashSet<&'static str>,
    pub ctx: Option<egui::Context>,
    pub profiles_retry: Instant,
    pub light_retry: Instant,
    pub dock_retry: Instant,
    pub hotkeys: hotkeys::Hotkeys,
    /// Cached dock picture: the file is large and the page redraws constantly.
    dock_keep: Option<dockview::DockKeep>,
    dock_keep_mtime: Option<std::time::SystemTime>,
    /// Windows: the close button minimises (the background work lives in
    /// this process); only "Quit" really exits.
    pub quitting: bool,
}

pub type Apply = Box<dyn FnOnce(&mut App) + Send>;

/// One hidraw conversation at a time: two threads talking to the pad at once
/// would read each other's replies.
pub static HW: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn config_dir() -> std::path::PathBuf {
    if cfg!(windows) {
        let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        return std::path::PathBuf::from(base).join("FlyHub");
    }
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".config"));
    base.join("flyhub")
}

pub fn load_json<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    std::fs::read_to_string(config_dir().join(name))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_json<T: serde::Serialize>(name: &str, value: &T) -> Result<(), String> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    // Write beside the target and rename: a crash or a kill in the middle of a
    // write used to leave a truncated file, and the next start read it as
    // "no settings" and fell back to defaults. That is why settings "reset".
    let tmp = dir.join(format!(".{name}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(name)).map_err(|e| e.to_string())
}

pub fn library_dir() -> std::path::PathBuf {
    config_dir().join("profiles")
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Prefs {
    lang_en: bool,
    light_colour: [u8; 3],
    light_brightness: u8,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { lang_en: false, light_colour: [0x3a, 0xae, 0xf0], light_brightness: 50 }
    }
}

impl App {
    fn new() -> Self {
        let prefs: Prefs = load_json("prefs.json");
        let remap: RemapSettings = load_json("remap.json");
        let (bg_tx, bg_rx) = std::sync::mpsc::channel();
        let trig_live: std::sync::Arc<std::sync::Mutex<Option<flyhub_core::engine::daemon::TriggerStats>>> =
            Default::default();
        let (trig_tx, trig_rx) = std::sync::mpsc::channel::<TriggerSettings>();
        let (trig, initial_error) = match flyhub_core::engine::daemon::try_load_user() {
            Ok(s) => (s, None),
            Err(e) => (TriggerSettings::default(), Some(e)),
        };
        let trig_err = std::sync::Arc::new(std::sync::Mutex::new(initial_error));
        let errors = trig_err.clone();
        let trig_join = std::thread::spawn(move || {
            while let Ok(mut next) = trig_rx.recv() {
                while let Ok(newest) = trig_rx.try_recv() { next = newest; }
                let enabled = next.enabled;
                let result = flyhub_core::engine::daemon::apply_settings(next, enabled);
                if let Err(e) = &result { life(&format!("triggers: {e}")); }
                *errors.lock().unwrap() = result.err();
            }
        });
        {
            let slot = trig_live.clone();
            std::thread::spawn(move || loop {
                let st = flyhub_core::engine::daemon::stats().ok();
                *slot.lock().unwrap() = st;
                std::thread::sleep(Duration::from_millis(250));
            });
        }
        let mut app = Self {
            ru: !prefs.lang_en,
            page: Page::Controller,
            toast: None,
            pad_online: false,
            dock_online: false,
            pad_status: None,
            active_slot: None,
            last_poll: Instant::now() - Duration::from_secs(10),
            profiles: Vec::new(),
            profiles_loaded: false,
            library_name: String::new(),
            key_edits: Default::default(),
            motion_edit: None,
            pad_light: None,
            light_colour: prefs.light_colour,
            light_brightness: prefs.light_brightness,
            dock_info: None,
            dock_led: None,
            dock_mode: "pulse".into(),
            dock_brightness: 70,
            dock_period: 2,
            dock_colour1: [0xC8, 0xF0, 0x4A],
            dock_colour2: [0x3a, 0xae, 0xf0],
            dock_spark_fix: true,
            trig,
            trig_stats: None,
            trig_live,
            device_list: Vec::new(),
            trig_tx: Some(trig_tx),
            trig_join: Some(trig_join),
            trig_err,
            heartbeat: Instant::now(),
            trig_dirty_at: None,
            trig_poll: Instant::now() - Duration::from_secs(10),
            remap,
            remap_service: None,
            new_bind: views::NewBind::default(),
            motors: [180, 180, 200, 200],
            gyro_sample: None,
            native_gyro: load_json("native-gyro.json"),
            native_gyro_mgr: Default::default(),
            battery: battery::load(),
            bg_tx,
            bg_rx,
            busy: Default::default(),
            ctx: None,
            profiles_retry: Instant::now() - Duration::from_secs(60),
            light_retry: Instant::now() - Duration::from_secs(60),
            dock_retry: Instant::now() - Duration::from_secs(60),
            hotkeys: load_json(hotkeys::FILE),
            dock_keep: None,
            dock_keep_mtime: None,
            quitting: false,
        };
        if app.remap.enabled {
            views::start_remap_service(&mut app);
        }
        app
    }

    /// Russian or English, picked at the call site.
    pub fn tr(&self, ru: &'static str, en: &'static str) -> &'static str {
        if self.ru { ru } else { en }
    }

    pub fn is_busy(&self, key: &'static str) -> bool {
        self.busy.contains(key)
    }

    /// Run `work` off the UI thread, holding the hardware lock; the closure it
    /// returns is applied to the app on the next frame. A second call with the
    /// same key while the first runs is ignored.
    pub fn bg<F>(&mut self, key: &'static str, work: F)
    where
        F: FnOnce() -> Apply + Send + 'static,
    {
        if !self.busy.insert(key) {
            return;
        }
        let tx = self.bg_tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            // Never wait on the hardware lock forever: one stuck pad operation
            // used to freeze every later job, so settings silently stopped
            // applying. Jobs give up after a few seconds and say so.
            let _profile_lock = if matches!(key, "profiles" | "light" | "write") {
                match flyhub_core::proto::pad::legacy_led::transaction_lock() {
                    Ok(lock) => Some(lock),
                    Err(e) => {
                        let _ = tx.send(Box::new(move |app: &mut App| {
                            app.busy.remove(key); app.notify(e,true);
                        }));
                        return;
                    }
                }
            } else { None };
            let mut guard = None;
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline {
                match HW.try_lock() {
                    Ok(g) => {
                        guard = Some(g);
                        break;
                    }
                    Err(std::sync::TryLockError::Poisoned(e)) => {
                        guard = Some(e.into_inner());
                        break;
                    }
                    Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
                }
            }
            let Some(_g) = guard else {
                let _ = tx.send(Box::new(|app: &mut App| {
                    app.busy.remove(key);
                    app.notify(if app.ru { "Пад занят — повтори" } else { "Pad busy, try again" }, true);
                }));
                if let Some(c) = ctx {
                    c.request_repaint();
                }
                return;
            };
            let apply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or_else(|_| Box::new(|app: &mut App| app.notify("internal error", true)));
            let _ = tx.send(Box::new(move |app: &mut App| {
                app.busy.remove(key);
                apply(app);
            }));
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
        if key == "write" || key == "gyro" {
            self.notify(if self.ru { "Работаю…" } else { "Working…" }, false);
        }
    }

    /// `bg` for a write: shows ok/error, then runs `then` on success.
    pub fn bg_write<F, T>(&mut self, ok: &'static str, work: F, then: T)
    where
        F: FnOnce() -> Result<(), String> + Send + 'static,
        T: FnOnce(&mut App) + Send + 'static,
    {
        self.bg("write", move || {
            let r = work();
            Box::new(move |app: &mut App| {
                let good = r.is_ok();
                app.result(r, ok);
                if good {
                    then(app);
                }
            })
        });
    }

    pub fn notify(&mut self, text: impl Into<String>, error: bool) {
        self.toast = Some(Toast { text: text.into(), error, at: Instant::now() });
    }

    pub fn result(&mut self, r: Result<(), String>, ok: &str) {
        match r {
            Ok(()) => self.notify(ok.to_string(), false),
            Err(e) => self.notify(e, true),
        }
    }

    fn poll_devices(&mut self) {
        self.last_poll = Instant::now();
        self.bg("poll", || {
            let nodes = flyhub_core::hid::list_flydigi().unwrap_or_default();
            let pad_online = nodes.iter().any(|n| n.product_id == 0x2401);
            let dock_online = nodes.iter().any(|n| n.product_id == 0x6001);
            let mut status = None;
            let mut active = None;
            if pad_online {
                if let Ok(pad) = flyhub_core::proto::pad::PadHandle::open() {
                    status = pad.status().ok();
                    active = pad.profile_status().ok().map(|(a, _)| a);
                }
            }
            Box::new(move |app: &mut App| {
                let was = app.pad_online;
                app.pad_online = pad_online;
                app.dock_online = dock_online;
                app.device_list = nodes.clone();
                if !pad_online {
                    app.pad_status = None;
                    app.active_slot = None;
                    app.profiles_loaded = false;
                    app.pad_light = None;
                    return;
                }
                if !was {
                    app.profiles_loaded = false;
                    app.pad_light = None;
                }
                if app.active_slot != active {
                    app.pad_light = None;
                    app.key_edits.clear();
                    app.motion_edit = None;
                }
                app.active_slot = active;
                if let Some(s) = status {
                    app.battery = Some(battery::Record {
                        level: s.battery.min(6),
                        percent: s.percent,
                        charging: s.charging,
                        at: std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0),
                        firmware: s.firmware.clone(),
                    });
                    app.pad_status = Some(s);
                }
            })
        });
    }

    /// The dock picture, parsed once and kept until the file changes.
    pub fn dock_keep_cache(&mut self) -> dockview::DockKeep {
        let path = config_dir().join("dock-keep.json");
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if mtime != self.dock_keep_mtime || self.dock_keep.is_none() {
            self.dock_keep = Some(load_json("dock-keep.json"));
            self.dock_keep_mtime = mtime;
        }
        self.dock_keep.clone().unwrap_or_default()
    }

    /// Drop the cache after we write the file ourselves.
    pub fn forget_dock_keep(&mut self) {
        self.dock_keep = None;
        self.dock_keep_mtime = None;
    }

    pub fn save_prefs(&self) {
        let _ = save_json("prefs.json", &Prefs {
            lang_en: !self.ru,
            light_colour: self.light_colour,
            light_brightness: self.light_brightness,
        });
    }

    fn nav_item(&mut self, ui: &mut egui::Ui, page: Page, label: &str) {
        let selected = self.page == page;
        let text = egui::RichText::new(label)
            .size(14.0)
            .color(if selected { theme::TXT1 } else { theme::TXT2 });
        let resp = ui.add_sized(
            [ui.available_width(), 30.0],
            egui::Button::new(text)
                .fill(if selected { theme::INK4 } else { egui::Color32::TRANSPARENT })
                .stroke(egui::Stroke::NONE),
        );
        if selected {
            let r = resp.rect;
            ui.painter().vline(r.left() + 1.0, r.y_range(), egui::Stroke::new(3.0, theme::LIME));
        }
        if resp.clicked() {
            self.page = page;
        }
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.native_gyro_mgr.stop();
        if self.trig_dirty_at.is_some() { views::push_trigger_settings(self); }
        drop(self.trig_tx.take());
        if let Some(worker) = self.trig_join.take() {
            if worker.join().is_err() { life("trigger writer panicked"); }
        }
        life("on_exit");
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.ctx.is_none() {
            self.ctx = Some(ctx.clone());
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            life("close requested by the window manager");
        }
        if self.heartbeat.elapsed() >= Duration::from_secs(60) {
            self.heartbeat = Instant::now();
            life("GUI tick");
        }
        if self.trig_dirty_at.is_some_and(|at| at.elapsed() >= Duration::from_millis(250)) {
            views::push_trigger_settings(self);
        }
        #[cfg(windows)]
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            self.notify(self.tr("FlyHub свёрнут и работает дальше. Выйти — кнопка «Выход» сверху.", "FlyHub keeps running minimised. Use Quit to exit."), false);
        }
        while let Ok(apply) = self.bg_rx.try_recv() {
            apply(self);
        }
        if self.last_poll.elapsed() > Duration::from_secs(3) {
            self.poll_devices();
        }

        egui::SidePanel::left("nav")
            .exact_width(210.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::INK0).inner_margin(egui::Margin::symmetric(12, 14)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("FLYHUB").monospace().size(17.0).strong().color(theme::LIME));
                });
                ui.label(egui::RichText::new("Vader 5 Pro · CD2").size(11.5).color(theme::TXT3));
                ui.add_space(18.0);

                theme::label_caps(ui, self.tr("Контроллер", "Controller"));
                self.nav_item(ui, Page::Controller, self.tr("Состояние", "Status"));
                self.nav_item(ui, Page::Buttons, self.tr("Кнопки", "Buttons"));
                self.nav_item(ui, Page::Profiles, self.tr("Профили", "Profiles"));
                self.nav_item(ui, Page::Triggers, self.tr("Курки", "Triggers"));
                self.nav_item(ui, Page::Gyro, self.tr("Гироскоп", "Gyroscope"));
                self.nav_item(ui, Page::Light, self.tr("Подсветка", "Ring light"));
                ui.add_space(14.0);
                theme::label_caps(ui, self.tr("Док-станция", "Dock"));
                self.nav_item(ui, Page::Dock, self.tr("Свет и режимы", "Light & modes"));
                ui.add_space(14.0);
                theme::label_caps(ui, self.tr("Сервис", "Service"));
                self.nav_item(ui, Page::Motors, self.tr("Проверка моторов", "Motor test"));
                self.nav_item(ui, Page::About, self.tr("О программе", "About"));

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(self.ru, "RU").clicked() {
                            self.ru = true;
                            self.save_prefs();
                        }
                        if ui.selectable_label(!self.ru, "EN").clicked() {
                            self.ru = false;
                            self.save_prefs();
                        }
                    });
                });
            });

        // Device strip: always visible, always honest.
        egui::TopBottomPanel::top("strip")
            .exact_height(46.0)
            .frame(egui::Frame::new().fill(theme::INK1).inner_margin(egui::Margin::symmetric(18, 8)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let dot = |ui: &mut egui::Ui, on: bool, text: &str| {
                        ui.label(
                            egui::RichText::new(format!("{} {}", if on { "●" } else { "○" }, text))
                                .size(13.0)
                                .color(if on { theme::LIME } else { theme::CLAY }),
                        );
                    };
                    dot(ui, self.pad_online, self.tr("Пад", "Pad"));
                    if let Some(s) = self.pad_status.clone() {
                        ui.add_space(4.0);
                        theme::battery(ui, s.battery, s.charging);
                        ui.label(
                            egui::RichText::new(if s.charging {
                                self.tr("заряжается", "charging").to_string()
                            } else {
                                format!("{}%", s.percent)
                            })
                            .monospace()
                            .size(12.5),
                        );
                    }
                    if let Some(slot) = self.active_slot {
                        ui.separator();
                        ui.label(
                            egui::RichText::new(format!("{} {}", self.tr("профиль", "profile"), slot + 1))
                                .monospace()
                                .size(12.5)
                                .color(theme::TXT2),
                        );
                    }
                    ui.separator();
                    dot(ui, self.dock_online, self.tr("Док", "Dock"));
                    if let Some(st) = &self.trig_stats {
                        ui.separator();
                        let (t, c) = if st.running {
                            (self.tr("курки: движок работает", "triggers: engine on"), theme::LIME)
                        } else {
                            (self.tr("курки: движок выключен", "triggers: engine off"), theme::AMBER)
                        };
                        ui.label(egui::RichText::new(t).size(12.5).color(c));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        #[cfg(windows)]
                        if ui.small_button(self.tr("Выход", "Quit")).clicked() {
                            self.quitting = true;
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if ui.small_button(self.tr("Обновить", "Refresh")).clicked() {
                            self.last_poll = Instant::now() - Duration::from_secs(10);
                            self.profiles_loaded = false;
                            self.pad_light = None;
                            self.dock_info = None;
                        }
                    });
                });
            });

        let toast = self.toast.as_ref().map(|t| (t.text.clone(), t.error, t.at));
        if let Some((text, error, at)) = toast {
            if at.elapsed() < Duration::from_secs(if error { 12 } else { 5 }) {
                egui::TopBottomPanel::bottom("toast")
                    .frame(egui::Frame::new().fill(theme::INK0).inner_margin(egui::Margin::symmetric(18, 8)))
                    .show(ctx, |ui| {
                        ui.label(egui::RichText::new(text).size(13.5).color(if error { theme::CLAY } else { theme::LIME }));
                    });
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::INK1).inner_margin(egui::Margin::symmetric(26, 18)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_max_width(980.0);
                    match self.page {
                        Page::Controller => views::controller(ui, self),
                        Page::Buttons => views::buttons(ui, self),
                        Page::Profiles => views::profiles(ui, self),
                        Page::Triggers => views::triggers(ui, self),
                        Page::Gyro => views::gyro(ui, self),
                        Page::Light => views::light(ui, self),
                        Page::Dock => views::dock(ui, self),
                        Page::Motors => views::motors(ui, self),
                        Page::About => views::about(ui, self),
                    }
                    ui.add_space(30.0);
                });
            });

        ctx.request_repaint_after(Duration::from_millis(if self.page == Page::Triggers { 100 } else { 500 }));
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args_os().skip(1).map(|s| s.to_string_lossy().into_owned()).collect();
    // A crash leaves a note instead of a window that silently vanished.
    std::panic::set_hook(Box::new(|info| {
        let dir = config_dir();
        let _ = std::fs::create_dir_all(&dir);
        let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let text = format!("[{when}] pid={} thread={:?}: {info}\n{}\n", std::process::id(), std::thread::current().id(), std::backtrace::Backtrace::force_capture());
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) {
            use std::io::Write;
            let _ = f.write_all(text.as_bytes());
        }
        eprintln!("{text}");
    }));
    // Read local preferences only. No engine, USB, tracefs or background services.
    if args.first().map(String::as_str) == Some("--trigger-status") {
        match flyhub_core::engine::daemon::try_load_user() {
            Ok(s) => println!("enabled={} auto={} only_pressed={}", s.enabled, s.auto, s.only_pressed),
            Err(e) => { eprintln!("{e}"); std::process::exit(2); }
        }
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    if args.first().map(String::as_str) == Some("--audio-haptics") {
        audio::watch_loop();
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--hotkeys") {
        hotkeys::watch_loop();
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--battery-watch") {
        battery::watch_loop();
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--dock-restore") {
        dockmusic::restore();
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--dock-music") {
        dockmusic::music_loop();
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--dock-bench") {
        dockview::bench();
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--dock-seed-cat") {
        dockview::seed_cat();
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--dock-keeper") {
        dockview::keeper_loop();
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("--engine") {
        if let Err(e) = flyhub_core::engine::daemon::run_service() {
            eprintln!("flyhub engine: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }

    life("start");
    #[cfg(unix)]
    install_fatal_signal_log();
    // If a previous run died while native gyro was active, clear the raw bit
    // so the pad is back to ordinary XInput before anything else touches it.
    if flyhub_core::proto::pad::pad_present() {
        if let Ok(p) = flyhub_core::proto::pad::PadHandle::open() {
            let _ = p.set_raw_data(false);
        }
    }
    #[cfg(windows)]
    {
        // No services on Windows: the trigger engine, profile hotkeys, the
        // battery watch and the dock keeper all run inside the app.
        let _ = flyhub_core::engine::daemon::local();
        std::thread::spawn(hotkeys::watch_loop);
        std::thread::spawn(battery::watch_loop);
        std::thread::spawn(dockview::keeper_loop);
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).ok();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1260.0, 900.0])
        .with_min_inner_size([980.0, 640.0])
        .with_title("FlyHub")
        .with_app_id("flyhub");
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    // A start/exit trace: without it a vanished window cannot be told from a
    // crash or a kill.
    let r = eframe::run_native(
        "FlyHub",
        options,
        Box::new(|cc| {
            theme::install_fonts(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    );
    if let Err(e) = &r {
        // Not a panic, but the window is gone all the same: leave a note.
        let _ = std::fs::create_dir_all(config_dir());
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config_dir().join("crash.log")) {
            use std::io::Write;
            let _ = writeln!(f, "window ended with an error: {e}");
        }
    }
    life(&format!("exit: {r:?}").chars().take(300).collect::<String>());
    r
}

#[cfg(unix)]
fn install_fatal_signal_log() {
    use std::sync::atomic::{AtomicI32, Ordering};
    static FD: AtomicI32 = AtomicI32::new(-1);
    extern "C" fn on_fatal(sig: i32) {
        let fd = FD.load(Ordering::Relaxed);
        if fd >= 0 {
            let msg = b"fatal signal received\n";
            let _ = unsafe { libc::write(fd, msg.as_ptr() as *const libc::c_void, msg.len()) };
        }
        unsafe {
            libc::signal(sig, libc::SIG_DFL);
            libc::raise(sig);
        }
    }
    let dir = config_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(cpath) = std::ffi::CString::new(dir.join("crash.log").to_string_lossy().as_bytes()) {
        let fd = unsafe { libc::open(cpath.as_ptr(), libc::O_WRONLY | libc::O_APPEND | libc::O_CREAT, 0o644) };
        if fd >= 0 {
            FD.store(fd, Ordering::Relaxed);
            for sig in [libc::SIGSEGV, libc::SIGABRT, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGHUP, libc::SIGTERM] {
                unsafe { libc::signal(sig, on_fatal as *const () as libc::sighandler_t); }
            }
        }
    }
}

fn life(line: &str) {
        let _ = std::fs::create_dir_all(config_dir());
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config_dir().join("life.log")) {
            use std::io::Write;
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = writeln!(f, "{now} pid={} {line}", std::process::id());
        }
}
