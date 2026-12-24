//! Dock page, and the "keeper" that puts the picture back after the pad sleeps.

use crate::{dockcharge::{self, Seat, SeatTracker}, theme, App};
use eframe::egui;
use flyhub_core::proto::{dock, effects};
use std::time::Duration;

/// Exactly what was last sent to the dock, so the keeper can send it again.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
pub struct DockKeep {
    /// Put the picture back when the firmware turns the dock dark.
    pub enabled: bool,
    pub mode: u8,
    pub brightness: u8,
    pub period: u8,
    pub direction: u8,
    pub colours: Vec<(u8, u8, u8)>,
    pub frames: Vec<Vec<(u8, u8, u8)>>,
    pub encode: bool,
    /// Grey floor for animations (second half of the sparks fix).
    pub background: u8,
    /// CD2 report 239 starts a short, seamless charging loop.
    pub charge_feedback: bool,
}

impl Default for DockKeep {
    fn default() -> Self {
        Self {
            enabled: false, mode: 0, brightness: 0, period: 0, direction: 0,
            colours: vec![], frames: vec![], encode: false, background: 0,
            charge_feedback: true,
        }
    }
}

pub fn send(k: &DockKeep) -> Result<(), String> {
    let d = dock::DockHandle::open()?;
    write_frames(&d, k.mode, k.brightness, k.period, k.direction, &k.colours, &k.frames, k.encode)
}

fn write_frames(
    d: &dock::DockHandle, mode: u8, brightness: u8, period: u8, direction: u8,
    colours: &[(u8, u8, u8)], frames: &[Vec<(u8, u8, u8)>], encode: bool,
) -> Result<(), String> {
    // One frame of the new picture first, so the upload does not show a mix of
    // old and new frames while the packets go in.
    if frames.len() > 1 {
        d.write_led_config(mode, brightness, period, direction, colours, &frames[..1], encode)?;
    }
    d.write_led_config(mode, brightness, period, direction, colours, frames, encode).map(|_| ())
}

fn upload(app: &mut App, k: DockKeep, ok: &'static str) {
    // Up to 1 900 packets: never on the UI thread.
    let cached=k.clone();
    app.bg_write(ok, move || send(&k),move|app|{
        let mut cached=cached;
        cached.enabled=app.dock_keep.as_ref().is_some_and(|old|old.enabled);
        cached.charge_feedback=app.dock_keep.as_ref().is_none_or(|old|old.charge_feedback);
        app.dock_keep=Some(cached.clone());
        app.persist("dock-keep.json",cached);
        reread_dock(app);
    });
}

fn reread_dock(app: &mut App) {
    app.dock_info = None;
    app.dock_led = None;
    app.dock_retry = std::time::Instant::now() - Duration::from_secs(60);
}

/// Measure what the dock really takes: a solid config, one full 162-LED frame,
/// and then put the remembered picture back. Used to decide what a music mode
/// can afford.
pub fn bench() {
    let d = match dock::DockHandle::open() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("dock: {e}");
            return;
        }
    };
    for i in 0..3 {
        let t = std::time::Instant::now();
        let r = d.write_led_config(dock::MODE_SOLID, 60, 1, 0, &[(10, 120, 40)], &[], false);
        eprintln!("solid #{i}: {:?} {:?}", t.elapsed(), r.err());
    }
    let frame: Vec<(u8, u8, u8)> = (0..162).map(|i| (((i * 3) % 200) as u8, 40, 90)).collect();
    for i in 0..3 {
        let t = std::time::Instant::now();
        let r = d.write_led_config(dock::MODE_CUSTOM, 60, 2, 0, &[], &[frame.clone()], false);
        eprintln!("1 frame #{i}: {:?} {:?}", t.elapsed(), r.err());
    }
    let two = vec![frame.clone(), frame.clone()];
    let t = std::time::Instant::now();
    let r = d.write_led_config(dock::MODE_CUSTOM, 60, 2, 0, &[], &two, false);
    eprintln!("2 frames: {:?} {:?}", t.elapsed(), r.err());

    // A burst, as a music mode would write: is 8 fps sustainable?
    let base: Vec<(u8, u8, u8)> = (0..162).map(|i| ((i * 3) as u8, 40, 90)).collect();
    let t_burst = std::time::Instant::now();
    let mut worst = std::time::Duration::ZERO;
    let mut fails = 0;
    for i in 0..20 {
        let level = ((i % 10) * 20) as u8;
        let f: Vec<(u8, u8, u8)> = base.iter().map(|c| (c.0.saturating_add(level), c.1, c.2)).collect();
        let t = std::time::Instant::now();
        if d.write_led_config(dock::MODE_CUSTOM, 60, 2, 0, &[], &[f], false).is_err() {
            fails += 1;
        }
        worst = worst.max(t.elapsed());
    }
    eprintln!("burst 20 frames: {:?} total, worst {:?}, fails {fails}", t_burst.elapsed(), worst);

    let k: DockKeep = crate::load_json("dock-keep.json");
    if !k.frames.is_empty() {
        let t = std::time::Instant::now();
        let r = send(&k);
        eprintln!("restore ({} frames): {:?} {:?}", k.frames.len(), t.elapsed(), r.err());
    }
}

fn show_charging(d: &dock::DockHandle) -> Result<(), String> {
    let frames = dockcharge::charge_frames();
    write_frames(d, dock::MODE_CUSTOM, dockcharge::CHARGE_BRIGHTNESS,
        dockcharge::CHARGE_PERIOD, 0, &[], &frames, false)
}

fn show_kept(d: &dock::DockHandle, keep: &DockKeep, one_frame: bool) -> Result<(), String> {
    if !keep.enabled || keep.frames.is_empty() {
        return d.write_led_config(dock::MODE_SOLID, 15, 1, 0, &[(32, 32, 32)], &[], false).map(|_| ());
    }
    if one_frame {
        d.write_led_config(keep.mode, keep.brightness, keep.period, keep.direction,
            &keep.colours, &keep.frames[..1], keep.encode).map(|_| ())
    } else {
        write_frames(d, keep.mode, keep.brightness, keep.period, keep.direction,
            &keep.colours, &keep.frames, keep.encode)
    }
}

fn pad_online() -> bool {
    // The 2.4 GHz receiver stays enumerated in the dock's USB hub even when
    // the controller is off. Check the gamepad interface, not the dongle.
    flyhub_core::input::EvdevPad::open().is_ok()
}

fn same_display(shown: Option<Seat>, desired: Seat) -> bool {
    shown == Some(desired)
        || matches!((shown, desired), (Some(Seat::Charging(_)), Seat::Charging(_)))
}

fn wait_for_stable_empty(
    shown: Option<Seat>, desired: Seat, feedback: bool,
    since: &mut Option<std::time::Instant>, now: std::time::Instant,
) -> bool {
    if feedback && desired == Seat::Empty
        && matches!(shown, Some(Seat::Charging(_) | Seat::Full))
    {
        now.saturating_duration_since(*since.get_or_insert(now)) < Duration::from_secs(8)
    } else {
        *since = None;
        false
    }
}

/// One reader owns the dock's unsolicited 239 reports. A confirmed contact
/// gets one short, continuously looping animation. Level changes never
/// re-upload it. No long saved-picture upload while the pad is online.
pub fn keeper_loop() {
    let mut handle: Option<dock::DockHandle> = None;
    let mut tracker = SeatTracker::default();
    let mut shown: Option<Seat> = None;
    let mut restore_later = false;
    let mut empty_since: Option<std::time::Instant> = None;
    let mut last_retry: Option<std::time::Instant> = None;
    let mut last_check = std::time::Instant::now();
    let mut last_publish = std::time::Instant::now() - Duration::from_secs(10);
    let mut published_active = false;
    let mut keep_mtime = None;
    let mut keep = DockKeep::default();
    loop {
        let mtime = std::fs::metadata(crate::config_dir().join("dock-keep.json"))
            .and_then(|m| m.modified()).ok();
        if mtime != keep_mtime {
            keep = crate::load_json("dock-keep.json");
            keep_mtime = mtime;
        }
        if handle.is_none() {
            handle = dock::DockHandle::open().ok();
            tracker = SeatTracker::default();
            last_check = std::time::Instant::now() - Duration::from_secs(30);
        }
        let Some(d) = handle.as_ref() else {
            std::thread::sleep(Duration::from_secs(3));
            continue;
        };
        let status = match d.wait_status(1600) {
            Ok(status) => status,
            Err(e) => {
                eprintln!("[flyhub-dock] report: {e}; reconnecting");
                handle = None;
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        let change = status.and_then(|s| tracker.observe(s));
        if let Some(c) = change {
            eprintln!("[flyhub-dock] confirmed {:?}, new contact={}", c.seat, c.confirm);
            if c.seat != Seat::Empty {
                restore_later = false;
                last_check = std::time::Instant::now() - Duration::from_secs(30);
            }
        }
        let Some(seat) = tracker.current() else { continue };
        let charge_active = keep.charge_feedback && matches!(seat, Seat::Charging(_));
        if charge_active && (!published_active || last_publish.elapsed() >= Duration::from_secs(8)) {
            dockcharge::publish(true);
            published_active = true;
            last_publish = std::time::Instant::now();
        }
        if last_retry.is_some_and(|at| at.elapsed() < Duration::from_secs(20)) {
            continue;
        }
        // A powered-on pad can receive input via the dongle in the dock's
        // hub. Defer the full saved animation until the gamepad is offline.
        if matches!(seat, Seat::Empty | Seat::Full) && restore_later && !pad_online() {
            match show_kept(d, &keep, false) {
                Ok(()) => {
                    restore_later = false;
                    last_retry = None;
                    shown = Some(seat);
                }
                Err(e) => {
                    eprintln!("[flyhub-dock] deferred restore: {e}");
                    last_retry = Some(std::time::Instant::now());
                }
            }
        }
        if last_check.elapsed() >= Duration::from_secs(30) {
            last_check = std::time::Instant::now();
            // Firmware can replace our loop after a dock reset. The saved
            // picture is also custom, so mode alone cannot distinguish them.
            if matches!(seat, Seat::Charging(_)) && matches!(shown, Some(Seat::Charging(_)))
                && d.read_led().is_ok_and(|led| led.mode != dock::MODE_CUSTOM
                    || led.brightness != dockcharge::CHARGE_BRIGHTNESS
                    || led.period != dockcharge::CHARGE_PERIOD)
            {
                shown = None;
            }
            if seat == Seat::Empty && shown == Some(Seat::Empty) && !restore_later
                && !pad_online() && keep.enabled
                && d.read_led().is_ok_and(|led| led.mode != keep.mode)
            {
                shown = None;
            }
        }
        let desired = if keep.charge_feedback { seat } else { Seat::Empty };
        // A transient A=0 or USB reconnect must not flash the saved picture
        // between two genuine charging reports.
        if wait_for_stable_empty(shown, desired, keep.charge_feedback,
            &mut empty_since, std::time::Instant::now())
        {
            continue;
        }
        if same_display(shown, desired) {
            if !charge_active && (published_active || last_publish.elapsed() >= Duration::from_secs(8)) {
                dockcharge::publish(false);
                published_active = false;
                last_publish = std::time::Instant::now();
            }
            continue;
        }
        let started = std::time::Instant::now();
        let result = match desired {
            Seat::Charging(_) => show_charging(d),
            Seat::Full => {
                let short = pad_online();
                let r = show_kept(d, &keep, short);
                if r.is_ok() { restore_later = short && keep.enabled && keep.frames.len() > 1; }
                r
            }
            Seat::Empty => {
                if shown.is_none() && keep.enabled {
                    // On boot, do not overwrite an already custom picture.
                    if d.read_led().is_ok_and(|led| led.mode == keep.mode
                        && led.brightness == keep.brightness && led.period == keep.period
                        && led.direction == keep.direction)
                    {
                        shown = Some(Seat::Empty);
                        dockcharge::publish(false);
                        published_active = false;
                        last_publish = std::time::Instant::now();
                        continue;
                    }
                }
                let short = pad_online();
                let r = show_kept(d, &keep, short);
                if r.is_ok() { restore_later = short && keep.enabled && keep.frames.len() > 1; }
                r
            }
        };
        match result {
            Ok(()) => {
                eprintln!("[flyhub-dock] displayed {:?} in {:?}", desired, started.elapsed());
                shown = Some(desired);
                last_retry = None;
            }
            Err(e) => {
                eprintln!("[flyhub-dock] {:?}: {e}; retry in 20s", desired);
                last_retry = Some(std::time::Instant::now());
            }
        }
        if !charge_active {
            dockcharge::publish(false);
            published_active = false;
            last_publish = std::time::Instant::now();
        }
    }
}
pub fn dock(ui: &mut egui::Ui, app: &mut App) {
    let ru = app.ru;
    let t = move |a: &'static str, b: &'static str| if ru { a } else { b };
    theme::head(ui, t("Док-станция", "Dock"), t("Flydigi CD2 — 162 светодиода, режимы зарядки", "Flydigi CD2 — 162 LEDs, charging modes"));
    if !app.dock_online {
        theme::gate(ui, t("Док не подключён по USB.", "Dock not connected."));
        return;
    }
    if app.dock_info.is_none() && !app.is_busy("dock") && !app.is_busy("write") && app.dock_retry.elapsed() > Duration::from_secs(5) {
        app.dock_retry = std::time::Instant::now();
        app.bg("dock", || {
            let (info, led) = match dock::DockHandle::open() {
                Ok(d) => (d.full_info().ok(), d.read_led().ok()),
                Err(_) => (None, None),
            };
            Box::new(move |app: &mut App| {
                app.dock_info = info;
                app.dock_led = led;
            })
        });
    }
    ui.horizontal_wrapped(|ui| {
        let fw = app.dock_info.as_ref().and_then(|i| i.firmware.clone()).unwrap_or_else(|| "—".into());
        theme::stat(ui, t("Прошивка", "Firmware"), &fw, theme::TXT1);
        let mode = app.dock_led.as_ref().map(|l| l.mode_name.clone()).unwrap_or_else(|| "—".into());
        theme::stat(ui, t("Свет сейчас", "Light now"), &mode, theme::TXT1);
    });
    ui.add_space(10.0);

    // `dock()` runs every frame; parsing a 50-frame picture 60 times a second is
    // what froze the window. Cached, and re-read when the file changes.
    let mut keep: DockKeep = app.dock_keep.clone().unwrap_or_default();
    if keep.background == 0 && keep.frames.is_empty() {
        keep.background = 10;
    }

    theme::card(ui, t("Пад на доке", "Pad on the dock"), |ui| {
        let info = app.dock_info.clone().unwrap_or_default();
        let mut sleep = info.sleep_when_charging;
        theme::row(ui, t("Пад засыпает на доке", "Pad sleeps on the dock"), Some(t(
            "Поставил — пад уснул и заряжается. Снял — сам включился примерно за секунду. Производитель называет это «Intelligent start».",
            "Docked: the pad sleeps and charges. Lifted: it wakes on its own.",
        )), |ui| {
            if theme::toggle(ui, &mut sleep) {
                app.bg_write(t("Сон на доке: записано", "Saved"), move || dock::DockHandle::open().and_then(|d| d.set_sleep_when_charging(sleep)), reread_dock);
            }
        });
        theme::row(ui, t("Картинка остаётся", "Keep the picture"), Some(t(
            "Прошивка гасит свет дока, когда пад засыпает. FlyHub сразу возвращает последнюю картинку или анимацию, которую ты поставил. Работает, пока запущен FlyHub или его фоновая служба.",
            "The firmware darkens the dock as the pad sleeps; FlyHub puts your last picture back.",
        )), |ui| {
            if theme::toggle(ui, &mut keep.enabled) {
                app.persist("dock-keep.json",keep.clone());
                app.dock_keep=Some(keep.clone());
            }
        });
        theme::row(ui, t("Подтверждать зарядку", "Confirm charging"), Some(t(
            "После двух отчётов о реальной зарядке док показывает одну мягкую тёплую волну без вспышек и повторных загрузок при смене уровня. Без зарядного тока сигнала нет: уже полный пад док не всегда позволяет отличить от снятого. После зарядки возвращается твоя картинка.",
            "Two real charging reports start one gentle warm loop, without flashes or repeated uploads on battery-level changes. An already full pad cannot always be distinguished from one away from the dock.",
        )), |ui| {
            if theme::toggle(ui, &mut keep.charge_feedback) {
                app.persist("dock-keep.json", keep.clone());
                app.dock_keep = Some(keep.clone());
            }
        });
        let mut show = info.show_animation_when_charging;
        theme::row(ui, t("Заводская анимация заряда", "Stock charge animation"), Some(t(
            "Оставь выключенной для плавной волны FlyHub: эта настройка включает искрящую анимацию прошивки. Также несовместима с «Пад засыпает на доке».",
            "Leave off for FlyHub's smooth loop: this switch enables the firmware's sparkly animation. Also incompatible with pad-sleeps-on-dock.",
        )), |ui| {
            if theme::toggle(ui, &mut show) {
                app.bg_write(t("Анимация заряда: записано", "Saved"), move || dock::DockHandle::open().and_then(|d| d.send(dock::CMD_SHOW_ANIMATION, &[show as u8], 500, 32).map(|_| ())), reread_dock);
            }
        });
        let mut sync = info.led_sync;
        theme::row(ui, t("Синхронизация света с падом", "Light sync with the pad"), None, |ui| {
            if theme::toggle(ui, &mut sync) {
                app.bg_write(t("Синхронизация: записано", "Saved"), move || dock::DockHandle::open().and_then(|d| d.set_led_sync(sync)), reread_dock);
            }
        });
        let mut close = info.close_with_system;
        theme::row(ui, t("Гаснуть вместе с компьютером", "Turn off with the PC"), None, |ui| {
            if theme::toggle(ui, &mut close) {
                app.bg_write(t("Гаснуть с ПК: записано", "Saved"), move || dock::DockHandle::open().and_then(|d| d.set_close_with_system(close)), reread_dock);
            }
        });
    });

    theme::card(ui, t("Без зелёных искр", "No green sparks"), |ui| {
        theme::hint(ui, t(
            "Два правила вместе. 1) Каждый цвет либо 0, либо от 32: на тусклых значениях первым загорается зелёный кристалл. 2) В анимациях фон не чисто чёрный, а очень тусклый серый: искры бывают только при смене кадров, а с тусклым фоном их в 15 раз меньше. Неподвижные картинки остаются с настоящим чёрным.",
            "1) every channel is 0 or ≥32; 2) animations use a very dim grey instead of black. Static pictures keep true black.",
        ));
        ui.add_space(4.0);
        theme::row(ui, t("Фикс включён", "Fix on"), None, |ui| { theme::toggle(ui, &mut app.dock_spark_fix); });
        if theme::slider_row(ui, t("Яркость фона анимаций", "Animation background"), Some(t("0 — чёрный (могут быть искры), 8–14 — почти не заметно.", "0 = black.")), &mut keep.background, 0..=30) {
            app.persist("dock-keep.json",keep.clone());
            app.dock_keep=Some(keep.clone());
        }
    });

    // Music mode: flashes over the picture, in time with what is playing.
    let before=app.music.clone();
    let mut music = before.clone();
    let mut probe: Option<[u8; 3]> = None;
    let mut restore = false;
    theme::card(ui, t("Светомузыка", "Light to the music"), |ui| {
        theme::hint(ui, t(
            "Вспышки поверх картинки в такт музыке: бас бьёт — картинка вспыхивает твоим цветом и гаснет. Слушает звук компьютера (музыка, игра, видео), а не картинку. Док обновляет кадр примерно за 0,12 с, поэтому это именно «в такт», а не плавный анализатор спектра.",
            "Flashes over the picture on the beat. Listens to the computer's sound; the dock updates a frame in about 0.12 s, so it is a beat machine, not a spectrum.",
        ));
        ui.add_space(6.0);
        theme::row(ui, t("Включить", "Enable"), Some(t(
            "Работает фоновой службой, даже когда FlyHub закрыт. Выключишь — картинка вернётся.",
            "Runs as a background service, even with FlyHub closed.",
        )), |ui| { theme::toggle(ui, &mut music.enabled); });
        theme::row(ui, t("Цвет вспышки", "Flash colour"), None, |ui| {
            let mut c = music.colour;
            ui.color_edit_button_srgb(&mut c);
            music.colour = c;
        });
        theme::slider_row(ui, t("Чувствительность", "Sensitivity"), Some(t("Левее — вспышки чаще, правее — только сильные удары.", "Lower flashes more often.")), &mut music.sensitivity, 0.3..=2.5);
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(t("Стиль", "Style")).color(theme::TXT2));
            for (id, name) in [("level", t("Уровень", "Level")), ("wave", t("Волна", "Wave")), ("flash", t("Вспышка", "Flash"))] {
                if ui.selectable_label(music.style == id, format!("  {name}  ")).clicked() {
                    music.style = id.to_string();
                }
            }
        });
        theme::slider_row(ui, t("Яркость вспышки", "Flash brightness"), None, &mut music.brightness, 20..=100);
        // A live preview of the wedge: the same maths the dock gets, drawn with
        // the app's own palette so the look can be judged without the hardware.
        ui.add_space(4.0);
        // Live: the service publishes its level, so this is what the dock is
        // showing right now, not a mock-up.
        let live = if music.enabled { app.live } else { None };
        let preview_level = live.map(|l| l.level).unwrap_or(0.45);
        let frame = crate::dockmusic::preview_frame(&music.style, preview_level, music.colour);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(220.0, 150.0), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 6.0, theme::INK0);
        let rows = flyhub_core::proto::pad::ROW_LENGTHS;
        let pitch = (rect.width() - 20.0) / 16.0;
        let mut index = 0usize;
        for (r, len) in rows.iter().enumerate() {
            let w = *len as f32 * pitch;
            let left = rect.center().x - w / 2.0;
            let y = rect.top() + 8.0 + r as f32 * ((rect.height() - 16.0) / 16.0);
            for c in 0..*len {
                let (cr, cg, cb) = frame[index];
                index += 1;
                let centre = egui::pos2(left + c as f32 * pitch + pitch / 2.0, y + pitch * 0.35);
                painter.circle_filled(centre, pitch * 0.30, egui::Color32::from_rgb(cr, cg, cb));
            }
        }
        theme::hint(ui, if live.is_some() {
            t("Живой вид дока сейчас. Меняется на лету: цвет, стиль и чувствительность применяются сразу.", "Live view of the dock. Colour, style and sensitivity apply immediately.")
        } else {
            t("Так выглядит клин. Включи светомузыку — здесь будет живой уровень с дока.", "The wedge. Turn music mode on for a live view.")
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(t("Проверить:", "Try:")).color(theme::TXT3));
            if theme::button(ui, app.dock_online, t("Вспышка сейчас", "Flash now")) {
                probe = Some(music.colour);
            }
            if theme::button(ui, app.dock_online, t("Вернуть картинку", "Back to the picture")) {
                restore = true;
            }
        });
    });
    // Every field, style included: a field left out of this check silently
    // reverts on the next repaint.
    if music != before {
        app.music=music.clone(); app.persist(crate::dockmusic::FILE,music.clone());
    }
    if music.enabled {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
    }
    if let Some(c) = probe {
        let brightness = music.brightness.max(20);
        app.bg_write(t("Вспышка отправлена", "Flash sent"), move || {
            let f = crate::dockmusic::flash_probe(c);
            flyhub_core::proto::dock::DockHandle::open()
                .and_then(|d| d.write_led_config(flyhub_core::proto::dock::MODE_CUSTOM, brightness, 2, 0, &[], &[f], false).map(|_| ()))
        }, reread_dock);
    }
    if restore {
        app.bg_write(t("Картинка возвращена", "Picture restored"), || { crate::dockmusic::restore(); Ok(()) }, |_| {});
    }

    theme::card(ui, t("Эффекты", "Effects"), |ui| {
        let modes: [(&str, &str, &str); 7] = [
            ("pulse", "Пульс", "Pulse"), ("breath", "Дыхание", "Breath"), ("gradient", "Градиент", "Gradient"),
            ("wave-gradient", "Волна", "Wave"), ("rainbow", "Радуга", "Rainbow"), ("diagonal-flow", "Диагональ", "Diagonal"),
            ("solid", "Ровный цвет", "Solid"),
        ];
        ui.horizontal_wrapped(|ui| {
            for (id, r, e) in modes {
                let sel = app.dock_mode == id;
                if ui.selectable_label(sel, if ru { r } else { e }).clicked() { app.dock_mode = id.into(); }
            }
        });
        ui.add_space(4.0);
        theme::slider_row(ui, t("Яркость", "Brightness"), None, &mut app.dock_brightness, 1..=100);
        theme::slider_row(ui, t("Скорость (больше — медленнее)", "Frame interval"), None, &mut app.dock_period, 1..=10);
        let (mut c1, mut c2) = (app.dock_colour1, app.dock_colour2);
        theme::row(ui, t("Цвета", "Colours"), Some(t("Второй — для волны и диагонали.", "Second for wave/diagonal.")), |ui| {
            ui.color_edit_button_srgb(&mut c2);
            ui.color_edit_button_srgb(&mut c1);
        });
        app.dock_colour1 = c1;
        app.dock_colour2 = c2;
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if theme::primary(ui, true, t("Применить эффект", "Apply effect")) {
                match build_effect(app, keep.background) {
                    Ok(k) => upload(app, k, t("Эффект на доке", "Effect applied")),
                    Err(e) => app.notify(e, true),
                }
            }
            if theme::button(ui, true, t("Котик", "Cat")) {
                let mut raw = effects::cat_frames(effects::CAT_LOOP * 4);
                if app.dock_spark_fix { effects::lift_black(&mut raw, keep.background); }
                let mut frames = effects::encode_frames(&raw);
                if app.dock_spark_fix { effects::apply_spark_floor(&mut frames, 32); }
                let k = DockKeep { mode: dock::MODE_CUSTOM, brightness: 90, period: 3, frames, encode: false, background: keep.background, ..Default::default() };
                upload(app, k, t("Котик на доке", "Cat on the dock"));
            }
            if theme::button(ui, true, t("Выключить свет", "Light off")) {
                let k = DockKeep { mode: dock::MODE_CLOSE, brightness: 1, period: 3, frames: effects::close_frames(&[]), encode: false, background: keep.background, ..Default::default() };
                upload(app, k, t("Свет дока выключен", "Dock light off"));
            }
        });
    });

    theme::card(ui, t("Своя картинка или GIF", "Own picture or GIF"), |ui| {
        theme::hint(ui, t(
            "Любой PNG, JPG или GIF. Картинка вписывается в треугольник дока: один пиксель на светодиод. У GIF берётся до 200 кадров. Загрузка анимации занимает 10–40 секунд: это сотни пакетов, и каждый док подтверждает.",
            "Any PNG/JPG/GIF, fitted to the wedge. Up to 200 GIF frames; an animation takes 10–40 s to upload.",
        ));
        ui.add_space(6.0);
        if theme::primary(ui, true, t("Выбрать файл…", "Choose a file…")) {
            let (brightness,fix,bg)=(app.dock_brightness,app.dock_spark_fix,keep.background);
            app.bg("pick-image",move||{
                let result=picture(brightness,fix,bg);
                Box::new(move|app|match result {
                    Ok(k)=>upload(app,k,t("Картинка на доке","Picture on the dock")),
                    Err(e)=>app.notify(e,true)
                })
            });
        }
    });
}

fn build_effect(app: &App, bg: u8) -> Result<DockKeep, String> {
    let mode = dock::mode_from_name(&app.dock_mode).ok_or("unknown mode")?;
    let colours = vec![
        (app.dock_colour1[0], app.dock_colour1[1], app.dock_colour1[2]),
        (app.dock_colour2[0], app.dock_colour2[1], app.dock_colour2[2]),
    ];
    let (_, defaults, dir) = dock::mode_defaults(mode);
    let colours = if defaults.is_empty() { Vec::new() } else { colours };
    let mut raw = effects::generate(mode, &colours, dir)?;
    if app.dock_spark_fix && raw.len() > 1 {
        effects::lift_black(&mut raw, bg);
    }
    let mut frames = effects::encode_frames(&raw);
    if app.dock_spark_fix {
        effects::apply_spark_floor(&mut frames, 32);
    }
    let (lo, hi) = dock::mode_period_range(mode);
    Ok(DockKeep {
        mode,
        brightness: app.dock_brightness.clamp(1, 100),
        period: app.dock_period.clamp(lo, hi),
        direction: dir,
        colours,
        frames,
        encode: false,
        background: bg,
        enabled: false,
        charge_feedback: true,
    })
}

fn picture(brightness: u8, fix: bool, bg: u8) -> Result<DockKeep, String> {
    use image::AnimationDecoder;
    let path = rfd::FileDialog::new()
        .add_filter("image", &["png", "jpg", "jpeg", "gif", "bmp", "webp"])
        .pick_file()
        .ok_or("файл не выбран")?;
    use std::io::Read;
    use image::ImageDecoder;
    let mut bytes = vec![];
    const MAX: u64 = 32 * 1024 * 1024;
    std::fs::File::open(&path).map_err(|e| e.to_string())?.take(MAX + 1)
        .read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX { return Err("image exceeds 32 MiB".into()); }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    let (w, h) = (flyhub_core::proto::pad::CROP_WIDTH as u32, flyhub_core::proto::pad::CROP_HEIGHT as u32);
    let fit = |img: image::DynamicImage| -> Result<Vec<(u8, u8, u8)>, String> {
        // Letterbox into the sampling canvas instead of stretching.
        let scaled = img.resize(w, h, image::imageops::FilterType::Triangle).to_rgb8();
        let mut canvas = image::RgbImage::new(w, h);
        let (ox, oy) = ((w - scaled.width()) / 2, (h - scaled.height()) / 2);
        image::imageops::overlay(&mut canvas, &scaled, ox as i64, oy as i64);
        flyhub_core::proto::pad::sample_frame(canvas.as_raw())
    };
    let is_gif = path.extension().map(|e| e.eq_ignore_ascii_case("gif")).unwrap_or(false);
    let mut raw: Vec<Vec<(u8, u8, u8)>> = Vec::new();
    let mut period = 1u8;
    if is_gif {
        let mut dec = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&bytes)).map_err(|e| e.to_string())?;
        dec.set_limits(limits).map_err(|e| e.to_string())?;
        for next in dec.into_frames().take(200) {
            let f = next.map_err(|e| e.to_string())?;
            if raw.is_empty() {
                let (n,d) = f.delay().numer_denom_ms();
                period = (n.checked_div(d).unwrap_or(100) / 20).clamp(1,10) as u8;
            }
            raw.push(fit(image::DynamicImage::ImageRgba8(f.into_buffer()))?);
        }
        if raw.is_empty() { return Err("empty GIF".into()); }
    } else {
        let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format().map_err(|e| e.to_string())?;
        reader.limits(limits);
        let img = reader.decode().map_err(|e| e.to_string())?;
        raw.push(fit(img)?);
    }
    if fix && raw.len() > 1 {
        effects::lift_black(&mut raw, bg);
    }
    let mut frames = effects::encode_frames(&raw);
    if fix {
        effects::apply_spark_floor(&mut frames, 32);
    }
    Ok(DockKeep { mode: dock::MODE_CUSTOM, brightness: brightness.clamp(1, 100), period, frames, encode: false, background: bg, ..Default::default() })
}

/// Remember the cat as the dock's picture and turn the keeper on — the same
/// thing the old flydigi-keepcat service did, for a first start.
pub fn seed_cat() {
    let mut raw = effects::cat_frames(effects::CAT_LOOP);
    effects::lift_black(&mut raw, 10);
    let mut frames = effects::encode_frames(&raw);
    effects::apply_spark_floor(&mut frames, 32);
    let k = DockKeep { enabled: true, mode: dock::MODE_CUSTOM, brightness: 90, period: 3, frames, encode: false, background: 10, ..Default::default() };
    let _ = crate::save_json("dock-keep.json", &k);
}

#[cfg(test)]
mod tests {
    use super::{same_display, wait_for_stable_empty, DockKeep, Seat};

    #[test]
    fn existing_saved_picture_keeps_charge_confirmation_enabled() {
        let old = r#"{"enabled":true,"mode":3,"brightness":90,"frames":[],"background":2}"#;
        let saved: DockKeep = serde_json::from_str(old).unwrap();
        assert!(saved.enabled);
        assert!(saved.charge_feedback);
        assert_eq!(saved.background, 2);
        let disabled: DockKeep = serde_json::from_str(
            r#"{"enabled":true,"charge_feedback":false}"#).unwrap();
        assert!(!disabled.charge_feedback);
    }

    #[test]
    fn charging_level_change_does_not_restart_the_loop() {
        assert!(same_display(Some(Seat::Charging(2)), Seat::Charging(4)));
        assert!(!same_display(Some(Seat::Charging(4)), Seat::Empty));
        assert!(!same_display(Some(Seat::Charging(4)), Seat::Full));
    }

    #[test]
    fn short_charge_gap_does_not_switch_back_to_the_picture() {
        let start = std::time::Instant::now();
        let mut since = None;
        assert!(wait_for_stable_empty(Some(Seat::Charging(4)), Seat::Empty, true,
            &mut since, start));
        assert!(wait_for_stable_empty(Some(Seat::Charging(4)), Seat::Empty, true,
            &mut since, start + std::time::Duration::from_secs(7)));
        assert!(!wait_for_stable_empty(Some(Seat::Charging(4)), Seat::Charging(2), true,
            &mut since, start + std::time::Duration::from_secs(7)));
        assert_eq!(since, None);
        assert!(wait_for_stable_empty(Some(Seat::Charging(2)), Seat::Empty, true,
            &mut since, start + std::time::Duration::from_secs(8)));
        assert!(!wait_for_stable_empty(Some(Seat::Charging(2)), Seat::Empty, true,
            &mut since, start + std::time::Duration::from_secs(16)));
        assert!(!wait_for_stable_empty(Some(Seat::Charging(2)), Seat::Empty, false,
            &mut since, start + std::time::Duration::from_secs(17)));
    }
}
