//! The pages. Each is a function over `App` and calls `flyhub-core` directly.

use crate::{theme, App};
use eframe::egui;
use flyhub_core::proto::pad::PadHandle;
use flyhub_core::proto::profile::{self, Profile, KEYS, EXTRA_KEYS, TARGET_KEYBOARD, TARGET_NONE};
use flyhub_core::proto::remap::{Action, Bind, Button, MediaKey, MouseButton};
use std::time::{Duration, Instant};

/// Work that talks to hardware runs off the UI thread.
///
/// A lighting write is 16 acked packets (about a third of a second); a custom
/// animation is 1 900 of them, and a GIF is worse. Doing that inside `update`
/// froze the window for minutes, which is exactly what "the app hangs" was.
#[derive(Clone, Debug)]
pub enum Job {
    WriteLighting(flyhub_core::proto::padled::PadLighting),
    WriteProfile { slot: u8, blob: Vec<u8> },
    TestTriggers { level: u8, ms: u32, pull: bool },
    Rumble([u8; 4]),
}

pub struct JobResult {
    pub job: Job,
    pub result: Result<(), String>,
}

pub fn spawn(job: Job) -> std::sync::mpsc::Receiver<JobResult> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = match &job {
            Job::WriteLighting(l) => flyhub_core::service::write_pad_led(l),
            Job::WriteProfile { slot, blob } => flyhub_core::proto::pad::PadHandle::open().and_then(|p| {
                p.write_profile(*slot, blob)?;
                p.apply_profile(*slot)?;
                std::thread::sleep(Duration::from_millis(120));
                p.save_profile(*slot)
            }),
            Job::TestTriggers { level, ms, pull } => {
                flyhub_core::engine::daemon::test(*level, *ms, *pull)
            }
            Job::Rumble(m) => flyhub_core::proto::pad::PadHandle::open().and_then(|p| {
                p.rumble(m[0], m[1], m[2], m[3])?;
                std::thread::sleep(Duration::from_millis(700));
                p.rumble(0, 0, 0, 0)
            }),
        };
        let _ = tx.send(JobResult { job, result });
    });
    rx
}

/// After a write, show what the pad really holds, not what we asked for.
fn reread_light(app: &mut App) {
    app.pad_light = None;
    app.light_retry = Instant::now() - Duration::from_secs(60);
}

fn pad() -> Result<PadHandle, String> {
    PadHandle::open()
}

// ---------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------

pub fn controller(ui: &mut egui::Ui, app: &mut App) {
    let ru = app.ru;
    let t = move |a: &'static str, b: &'static str| if ru { a } else { b };
    theme::head(ui, t("Состояние", "Status"), t("Что подключено и что сейчас делает пад", "What is connected and what the pad is doing"));

    if !app.pad_online {
        theme::gate(ui, t(
            "Пад не виден по USB. Он спит, выключен или в режиме Switch/Bluetooth. Нажми любую кнопку на паде или переключи его в режим ПК (2.4G).",
            "The pad is not on USB: asleep, off, or in Switch/Bluetooth mode. Press any button or switch it to PC (2.4G).",
        ));
    }

    ui.horizontal_wrapped(|ui| {
        let s = app.pad_status.clone();
        theme::stat(ui, t("Прошивка", "Firmware"), s.as_ref().map(|s| s.firmware.as_str()).filter(|f| !f.is_empty()).unwrap_or("—"), theme::TXT1);
        let bat = match &s {
            Some(s) if s.charging => t("заряжается", "charging").to_string(),
            Some(s) => format!("{}%  ({}/5)", s.percent, s.battery.min(5)),
            None => "—".into(),
        };
        let col = match &s {
            Some(s) if !s.charging && s.battery <= 1 => theme::CLAY,
            _ => theme::TXT1,
        };
        theme::stat(ui, t("Заряд", "Battery"), &bat, col);
        theme::stat(
            ui,
            t("Активный профиль", "Active profile"),
            &app.active_slot.map(|s| (s + 1).to_string()).unwrap_or_else(|| "—".into()),
            theme::LIME,
        );
        theme::stat(ui, t("Док", "Dock"), if app.dock_online { t("подключён", "connected") } else { t("нет", "absent") }, theme::TXT1);
    });
    // Battery: the pad's own steps, when it was last seen, and what low means.
    let (level, charging, seen) = app
        .battery
        .as_ref()
        .map(|b| (b.level, b.charging, crate::battery::age(b)))
        .unwrap_or((0, false, std::time::Duration::from_secs(9999)));
    theme::card(ui, t("Заряд", "Charge"), |ui| {
        ui.horizontal(|ui| {
            theme::battery(ui, level, charging);
            ui.add_space(6.0);
            let text = if charging {
                t("заряжается", "charging").to_string()
            } else {
                format!("{} / 5   ~{}%", level.min(5), level.min(5) * 20)
            };
            let col = if !charging && level <= 1 { theme::CLAY } else if !charging && level == 2 { theme::AMBER } else { theme::TXT1 };
            ui.label(egui::RichText::new(text).monospace().size(16.0).color(col));
        });
        ui.add_space(4.0);
        let since = if seen.as_secs() < 90 {
            t("только что", "just now").to_string()
        } else if seen.as_secs() < 3600 {
            format!("{} {} {}", t("обновлено", "updated"), seen.as_secs() / 60, t("мин назад", "min ago"))
        } else if seen.as_secs() > 86400 {
            t("пад спит — показано последнее известное значение", "pad asleep — showing the last known value").to_string()
        } else {
            format!("{} {} {}", t("обновлено", "updated"), seen.as_secs() / 3600, t("ч назад", "h ago"))
        };
        theme::hint(ui, &since);
        ui.add_space(4.0);
        if !charging && level <= 1 {
            theme::gate(ui, t(
                "≈20%: пад мигает красным. Это отдельный индикатор питания, подсветка его не гасит. Поставь на док.",
                "≈20%: the pad blinks red. That is a separate power LED. Put it on the dock.",
            ));
        }
        // Off by default: a notice about a blink the user can see anyway is noise.
        let mut warn=app.warnings_enabled;
        theme::row(ui, t("Предупреждать о низком заряде", "Warn on low charge"), Some(t(
            "Уведомление на 40% и на 20%, не чаще раза в 6 часов. По умолчанию выключено.",
            "A notice at 40% and 20%, at most once per 6 hours.",
        )), |ui| {
            if theme::toggle(ui, &mut warn) {
                app.warnings_enabled=warn;
                if !app.disk.put("battery-warn",Box::new(move||{crate::battery::set_warnings(warn);Ok(())})){
                    app.notify("Settings writer stopped",true)
                }
            }
        });
        let _ = charging;
        theme::hint(ui, t(
            "Пад отдаёт пять ступеней, каждая ≈ 20%, так что точнее процента не бывает. FlyHub опрашивает заряд раз в 3 секунды, пока окно открыто, и раз в 20 секунд фоновой службой — она предупредит уведомлением на 40% и на 20%.",
            "Five steps of about 20% each; FlyHub polls every 3 s and warns at 40% and 20%.",
        ));
    });
    ui.add_space(12.0);

    let online = app.pad_online;
    theme::card(ui, t("Быстрые действия", "Quick actions"), |ui| {
        ui.horizontal_wrapped(|ui| {
            if theme::button(ui, online, t("Проверить вибрацию (4 мотора)", "Test rumble (4 motors)")) {
                app.bg_write(t("Вибрация отправлена", "Rumble sent"), || pad().and_then(|p| {
                    p.rumble(160, 160, 200, 200)?;
                    std::thread::sleep(Duration::from_millis(500));
                    p.rumble(0, 0, 0, 0)
                }), |_| {});
            }
        });
    });

    theme::card(ui, t("Сон", "Sleep"), |ui| {
        theme::hint(ui, t(
            "Спящий пад полностью пропадает с USB — разбудить его может только кнопка. «Не засыпать» удобно, пока настраиваешь. На доке пад всё равно засыпает, если включён режим «Пад спит на доке» (вкладка «Док»).",
            "A sleeping pad leaves USB entirely; only a button wakes it. \"Stay awake\" is handy while configuring.",
        ));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if theme::button(ui, online, t("Не засыпать", "Stay awake")) {
                app.bg_write(t("Пад не будет засыпать", "The pad will stay awake"), || pad().and_then(|p| p.set_sleep_time(0).map(|_| ())), |_| {});
            }
            if theme::button(ui, online, t("Засыпать через 10 мин", "Sleep after 10 min")) {
                app.bg_write(t("Сон через 10 минут", "Sleep after 10 minutes"), || pad().and_then(|p| p.set_sleep_time(10).map(|_| ())), |_| {});
            }
        });
    });
}

// ---------------------------------------------------------------------------
// Profiles: four slots on the pad, plus a library on this computer
// ---------------------------------------------------------------------------

/// Read all four slots and put the live one back.
fn load_profiles(app: &mut App) {
    app.profiles_retry = Instant::now();
    app.bg("profiles", || {
        let r = (|| -> Result<Vec<Profile>, String> {
            let p = pad()?;
            let (active, _) = p.profile_status()?;
            let mut out = Vec::new();
            for slot in 0..4u8 {
                let blob = p.read_profile(slot);
                // Reading makes a slot live; undo that even on failure.
                let blob = match blob {
                    Ok(b) => b,
                    Err(e) => {
                        p.apply_profile(active)?;
                        return Err(e);
                    }
                };
                match Profile::from_blob(slot as usize, blob) {
                    Ok(profile) => out.push(profile),
                    Err(e) => { p.apply_profile(active)?; return Err(e); }
                }
            }
            p.apply_profile(active)?;
            Ok(out)
        })();
        Box::new(move |app: &mut App| match r {
            Ok(list) => {
                app.profiles = list;
                app.profiles_loaded = true;
            }
            Err(e) => app.notify(e, true),
        })
    });
}

fn ensure_profiles(app: &mut App) {
    // Never retry every frame: a failed read used to loop at 60 Hz and the
    // window froze for good.
    if !app.profiles_loaded
        && !app.native_gyro_mgr.running()
        && app.pad_online
        && !app.is_busy("profiles")
        && !app.is_busy("write")
        && app.profiles_retry.elapsed() > Duration::from_secs(5)
    {
        load_profiles(app);
    }
}

/// A library profile's mapping blob and macro store, by name.
pub fn library_load(name: &str) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    let text = std::fs::read_to_string(crate::library_dir().join(format!("{name}.json"))).map_err(|e| e.to_string())?;
    let e: LibraryEntry = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let blob = unhex(&e.mapping);
    if blob.len() != 840 {
        return Err(format!("profile «{name}» is damaged ({} bytes)", blob.len()));
    }
    let macros=e.macros.map(|m| unhex(&m));
    if macros.as_ref().is_some_and(|m|m.len()!=1660) {
        return Err("unsupported macro store".into());
    }
    Ok((blob, macros))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct LibraryEntry {
    name: String,
    mapping: String,
    macros: Option<String>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    if s.len()%2!=0 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {return vec![]}
    (0..s.len()/2).map(|i| u8::from_str_radix(&s[i*2..i*2+2],16).unwrap()).collect()
}

pub fn library_list() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(crate::library_dir())
        .map(|d| {
            d.flatten()
                .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".json").map(String::from)))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

pub fn profiles(ui: &mut egui::Ui, app: &mut App) {
    let ru = app.ru;
    let t = move |a: &'static str, b: &'static str| if ru { a } else { b };
    theme::head(ui, t("Профили", "Profiles"), t(
        "Четыре слота живут в самом паде. На паде их переключает FN + A / B / X / Y — без программы.",
        "Four slots live in the pad. FN + A / B / X / Y switches them on the pad, with no software.",
    ));
    if !app.pad_online {
        theme::gate(ui, t("Пад не подключён — слоты недоступны.", "Pad not connected — slots unavailable."));
        return;
    }
    ensure_profiles(app);

    theme::card(ui, t("Слоты в паде", "Slots on the pad"), |ui| {
        let combos = ["FN + A", "FN + B", "FN + X", "FN + Y"];
        let titles: Vec<String> = app.profiles.iter().map(|p| p.title.clone()).collect();
        ui.columns(4, |cols| {
            for slot in 0..4u8 {
                let ui = &mut cols[slot as usize];
                let live = app.active_slot == Some(slot);
                egui::Frame::new()
                    .fill(if live { theme::INK4 } else { theme::INK0 })
                    .stroke(egui::Stroke::new(1.0, if live { theme::LIME } else { theme::RULE2 }))
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.set_min_height(104.0);
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(format!("{} {}", t("Профиль", "Profile"), slot + 1)).size(17.0).strong()
                                .color(if live { theme::LIME } else { theme::TXT1 }));
                            ui.label(egui::RichText::new(combos[slot as usize]).monospace().size(12.0).color(theme::TXT3));
                            let name = titles.get(slot as usize).cloned().unwrap_or_default();
                            let generic = name.is_empty() || name == format!("{}", slot + 1);
                            if !generic {
                                ui.label(egui::RichText::new(format!("«{name}»")).size(12.0).color(theme::TXT2));
                            }
                            ui.add_space(6.0);
                            if live {
                                ui.label(egui::RichText::new(t("● активен", "● live")).color(theme::LIME));
                            } else if ui.button(t("Активировать", "Activate")).clicked() {
                                app.bg_write(t("Профиль активирован", "Profile activated"), move || pad().and_then(|p| p.apply_profile(slot)), move |app| {
                                    app.active_slot = Some(slot);
                                });
                            }
                        });
                    });
            }
        });
        ui.add_space(6.0);
        theme::hint(ui, t(
            "Кнопки, кривые, гироскоп и макросы каждого слота настраиваются на вкладках «Кнопки» и «Гироскоп» — они правят активный слот.",
            "Buttons and gyro tabs edit the live slot.",
        ));
    });

    hotkeys_card(ui, app);

    theme::card(ui, t("Мои профили на компьютере", "My profiles on this computer"), |ui| {
        theme::hint(ui, t(
            "Сколько угодно профилей — хоть под каждую игру. Сохрани активный слот целиком (кнопки, кривые, гироскоп, макросы) и потом загрузи в любой слот пада.",
            "As many as you like. Save the live slot whole and load it into any slot later.",
        ));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.library_name).hint_text(t("Название, например «Elden Ring»", "Name, e.g. \"Elden Ring\"")).desired_width(280.0));
            let can = !app.library_name.trim().is_empty() && app.active_slot.is_some();
            if theme::primary(ui, can, t("Сохранить активный слот", "Save live slot")) {
                let name = app.library_name.trim().to_string();
                let slot = app.active_slot.unwrap_or(0);
                app.bg_write(t("Сохранено", "Saved"), move || {
                    let p = pad()?;
                    let mapping = p.read_profile(slot)?;
                    let macros = p.read_blob(172, &[slot, 20], 2500, 20).ok();
                    p.apply_profile(slot)?;
                    let e = LibraryEntry { name: name.clone(), mapping: hex(&mapping), macros: macros.map(|m| hex(&m)) };
                    std::fs::create_dir_all(crate::library_dir()).map_err(|e| e.to_string())?;
                    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
                    std::fs::write(crate::library_dir().join(format!("{safe}.json")), serde_json::to_string_pretty(&e).unwrap())
                        .map_err(|e| e.to_string())
                }, |_| {});
                app.library_name.clear();
            }
        });
        ui.add_space(8.0);
        for name in app.profile_files.clone() {
            theme::row(ui, &name, None, |ui| {
                if ui.button(t("Удалить", "Delete")).clicked() {
                    let file=name.clone();
                    app.bg("delete-profile", move|| {
                        let r=std::fs::remove_file(crate::library_dir().join(format!("{file}.json")));
                        Box::new(move|app| if let Err(e)=r{app.notify(e.to_string(),true)})
                    });
                }
                for slot in (0..4u8).rev() {
                    if ui.button(format!("→ {}", slot + 1)).on_hover_text(t("Загрузить в этот слот пада", "Load into this pad slot")).clicked() {
                        let old_title = app.profiles.get(slot as usize).map(|old| old.blob[profile::OFF_TITLE..profile::OFF_TITLE + 20].to_vec());
                        let name = name.clone();
                        app.bg_write(t("Профиль загружен в пад и активирован", "Loaded into the pad and activated"), move || {
                            let text = std::fs::read_to_string(crate::library_dir().join(format!("{name}.json"))).map_err(|e| e.to_string())?;
                            let e: LibraryEntry = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                            let mut blob = unhex(&e.mapping);
                            if blob.len()!=profile::BLOB_LEN {return Err("invalid profile size".into());}
                            // keep the slot's own title
                            if let Some(old) = &old_title {
                                blob[profile::OFF_TITLE..profile::OFF_TITLE + 20].copy_from_slice(old);
                            }
                            let macros = e.macros.map(|m| unhex(&m));
                            if macros.as_ref().is_some_and(|m|m.len()!=1660) {
                                return Err("unsupported macro store".into());
                            }
                            let p = pad()?;
                            p.write_profile(slot, &blob)?;
                            if let Some(m) = macros {
                                p.write_blob_packets(173, &[slot], 174, &m)?;
                            }
                            p.apply_profile(slot)?;
                            std::thread::sleep(Duration::from_millis(120));
                            p.save_profile(slot)
                        }, move |app| {
                            app.profiles_loaded = false;
                            app.profiles_retry = Instant::now() - Duration::from_secs(60);
                            app.active_slot = Some(slot);
                        });
                    }
                }
            });
        }
    });
}

// ---------------------------------------------------------------------------
// Buttons: on the pad, and through FlyHub
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct NewBind {
    pub button: Button,
    pub kind: usize,
    pub key: String,
    pub media: MediaKey,
    pub mouse: MouseButton,
    pub layer: Option<Button>,
}

impl Default for NewBind {
    fn default() -> Self {
        Self { button: Button::Guide, kind: 0, key: "f12".into(), media: MediaKey::PlayPause, mouse: MouseButton::Left, layer: None }
    }
}

/// Buttons the system actually sees, so FlyHub can act on them.
const HOST_BUTTONS: &[Button] = &[
    Button::A, Button::B, Button::X, Button::Y, Button::Lb, Button::Rb, Button::Lt, Button::Rt,
    Button::Ls, Button::Rs, Button::Select, Button::Start, Button::Guide,
    Button::DpadUp, Button::DpadDown, Button::DpadLeft, Button::DpadRight,
];

fn media_label(m: MediaKey, ru: bool) -> &'static str {
    match (m, ru) {
        (MediaKey::PlayPause, true) => "Пауза / воспроизведение",
        (MediaKey::Next, true) => "Следующий трек",
        (MediaKey::Previous, true) => "Предыдущий трек",
        (MediaKey::Stop, true) => "Стоп",
        (MediaKey::VolumeUp, true) => "Громкость +",
        (MediaKey::VolumeDown, true) => "Громкость −",
        (MediaKey::Mute, true) => "Без звука",
        (MediaKey::PlayPause, false) => "Play / pause",
        (MediaKey::Next, false) => "Next track",
        (MediaKey::Previous, false) => "Previous track",
        (MediaKey::Stop, false) => "Stop",
        (MediaKey::VolumeUp, false) => "Volume up",
        (MediaKey::VolumeDown, false) => "Volume down",
        (MediaKey::Mute, false) => "Mute",
    }
}

fn mouse_label(m: MouseButton, ru: bool) -> &'static str {
    match (m, ru) {
        (MouseButton::Left, true) => "Левая кнопка мыши",
        (MouseButton::Right, true) => "Правая кнопка мыши",
        (MouseButton::Middle, true) => "Средняя кнопка мыши",
        (MouseButton::Back, true) => "Мышь «назад»",
        (MouseButton::Forward, true) => "Мышь «вперёд»",
        (MouseButton::WheelUp, true) => "Колесо вверх",
        (MouseButton::WheelDown, true) => "Колесо вниз",
        (MouseButton::Left, false) => "Left click",
        (MouseButton::Right, false) => "Right click",
        (MouseButton::Middle, false) => "Middle click",
        (MouseButton::Back, false) => "Mouse back",
        (MouseButton::Forward, false) => "Mouse forward",
        (MouseButton::WheelUp, false) => "Wheel up",
        (MouseButton::WheelDown, false) => "Wheel down",
    }
}

fn describe(action: &Action, ru: bool) -> String {
    match action {
        Action::Key { key } => format!("{} {}", if ru { "клавиша" } else { "key" }, key.to_uppercase()),
        Action::Combo { keys } => keys.join(" + ").to_uppercase(),
        Action::Media { key } => media_label(*key, ru).into(),
        Action::Mouse { button } => mouse_label(*button, ru).into(),
        Action::Disabled => (if ru { "ничего" } else { "nothing" }).into(),
    }
}

pub fn start_remap_service(app: &mut App) {
    if let Some(s) = app.remap_service.take() {
        s.stop();
    }
    app.bg("remap-init",||{
        let result=flyhub_core::output::Output::open();
        Box::new(move|app|{
            if !app.remap.enabled {return}
            match result {
                Ok(out)=>app.remap_service=Some(flyhub_core::service::PadService::start(app.remap.clone(), Box::new(out))),
                Err(e)=>app.notify(e,true),
            }
        })
    });
}

pub fn buttons(ui: &mut egui::Ui, app: &mut App) {
    let ru = app.ru;
    let t = move |a: &'static str, b: &'static str| if ru { a } else { b };
    theme::head(ui, t("Кнопки", "Buttons"), t(
        "Любую кнопку — на другую кнопку пада, клавишу, медиа-клавишу или мышь",
        "Any button to another pad button, a key, a media key or the mouse",
    ));

    // --- On the pad ---------------------------------------------------------
    theme::card(ui, t("В паде — работает без программы", "On the pad — works with no software"), |ui| {
        theme::hint(ui, t(
            "Назначение пишется в активный слот пада. Работает в любой игре и на любом компьютере, даже если FlyHub закрыт. Здесь можно назначить кнопку только на другую кнопку пада или отключить её.",
            "Written into the live slot; works anywhere with FlyHub closed. Pad buttons only, or disabled.",
        ));
        ui.add_space(6.0);
        if !app.pad_online {
            theme::gate(ui, t("Пад не подключён.", "Pad not connected."));
            return;
        }
        ensure_profiles(app);
        let Some(slot) = app.active_slot else { return };
        let Some(prof) = app.profiles.get(slot as usize).cloned() else { return };
        ui.label(egui::RichText::new(format!("{} {}", t("Правим профиль", "Editing profile"), slot + 1)).color(theme::LIME));
        ui.add_space(4.0);
        egui::Grid::new("padmap").num_columns(4).spacing([18.0, 6.0]).striped(false).show(ui, |ui| {
            for (i, (id, _, _)) in KEYS.iter().enumerate() {
                let current = app.key_edits.get(id).copied()
                    .unwrap_or(prof.blob[profile::OFF_KEY_TABLE + *id as usize * profile::KEY_STRIDE]);
                let changed = app.key_edits.contains_key(id);
                ui.label(egui::RichText::new(profile::key_label(*id, ru)).size(13.5).color(if changed { theme::LIME } else { theme::TXT1 }));
                let text = if current == TARGET_KEYBOARD {
                    t("отключена", "disabled").to_string()
                } else {
                    profile::target_label(*id, current, ru)
                };
                egui::ComboBox::from_id_salt(("pk", *id)).width(200.0).selected_text(text).show_ui(ui, |ui| {
                    if ui.selectable_label(current == TARGET_NONE, t("как есть (своя функция)", "itself")).clicked() {
                        app.key_edits.insert(*id, TARGET_NONE);
                    }
                    for (tid, _, _) in KEYS.iter().filter(|(k, _, _)| !EXTRA_KEYS.contains(k)) {
                        if *tid == *id { continue; }
                        if ui.selectable_label(current == *tid, profile::key_label(*tid, ru)).clicked() {
                            app.key_edits.insert(*id, *tid);
                        }
                    }
                    if ui.selectable_label(current == TARGET_KEYBOARD, t("отключить", "disable")).clicked() {
                        app.key_edits.insert(*id, TARGET_KEYBOARD);
                    }
                });
                if i % 2 == 1 { ui.end_row(); }
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let dirty = !app.key_edits.is_empty();
            if theme::primary(ui, dirty, t("Записать в пад", "Write to the pad")) {
                let mut blob = prof.blob.clone();
                for (id, target) in &app.key_edits {
                    blob[profile::OFF_KEY_TABLE + *id as usize * profile::KEY_STRIDE] = *target;
                    blob[profile::OFF_KEY_TABLE + *id as usize * profile::KEY_STRIDE + 1] = 0;
                    blob[profile::OFF_KEY_TABLE + *id as usize * profile::KEY_STRIDE + 2] = 0;
                }
                app.bg_write(t("Записано в пад — проверь кнопки", "Written — try the buttons"), move || pad().and_then(|p| {
                    p.write_profile(slot, &blob)?;
                    p.apply_profile(slot)?;
                    std::thread::sleep(Duration::from_millis(120));
                    p.save_profile(slot)
                }), |app| {
                    app.key_edits.clear();
                    app.profiles_loaded = false;
                    app.profiles_retry = Instant::now() - Duration::from_secs(60);
                });
            }
            if theme::button(ui, dirty, t("Отменить правки", "Discard")) {
                app.key_edits.clear();
            }
            if theme::button(ui, true, t("Сбросить все кнопки «как есть»", "Reset all to itself")) {
                for (id, _, _) in KEYS { app.key_edits.insert(*id, TARGET_NONE); }
            }
        });
    });

    // --- Through FlyHub -----------------------------------------------------
    theme::card(ui, t("Через FlyHub — клавиатура, медиа, мышь", "Through FlyHub — keyboard, media, mouse"), |ui| {
        theme::hint(ui, t(
            "Прошивка не умеет хранить клавиши, поэтому их «нажимает» FlyHub. Работает, пока программа запущена (можно свернуть). Кнопка при этом продолжает доходить и до игры — назначай на ту, что игре не нужна, или используй «только пока зажата» как второй слой.",
            "The firmware cannot store keys, so FlyHub types them while running. The button still reaches the game too — use a spare one, or a layer.",
        ));
        ui.add_space(6.0);
        let mut on = app.remap.enabled;
        let running = app.remap_service.is_some();
        theme::row(ui, t("Включено", "Enabled"), Some(if running { t("служба работает", "service running") } else { t("служба остановлена", "service stopped") }), |ui| {
            if theme::toggle(ui, &mut on) {
                app.remap.enabled = on;
                app.persist("remap.json", app.remap.clone());
                if on { start_remap_service(app); } else if let Some(s) = app.remap_service.take() { s.stop(); }
            }
        });
        let nb = &mut app.new_bind;
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("nb_btn").selected_text(nb.button.label()).show_ui(ui, |ui| {
                for b in HOST_BUTTONS { ui.selectable_value(&mut nb.button, *b, b.label()); }
            });
            ui.label("→");
            let kinds = [t("клавиша", "key"), t("сочетание", "combo"), t("медиа", "media"), t("мышь", "mouse")];
            egui::ComboBox::from_id_salt("nb_kind").selected_text(kinds[nb.kind]).show_ui(ui, |ui| {
                for (i, k) in kinds.iter().enumerate() { ui.selectable_value(&mut nb.kind, i, *k); }
            });
            match nb.kind {
                0 => { ui.add(egui::TextEdit::singleline(&mut nb.key).desired_width(110.0).hint_text("f12, space, a")); }
                1 => { ui.add(egui::TextEdit::singleline(&mut nb.key).desired_width(200.0).hint_text("leftctrl, leftshift, s")); }
                2 => {
                    egui::ComboBox::from_id_salt("nb_media").selected_text(media_label(nb.media, ru)).show_ui(ui, |ui| {
                        for m in [MediaKey::PlayPause, MediaKey::Next, MediaKey::Previous, MediaKey::Stop, MediaKey::VolumeUp, MediaKey::VolumeDown, MediaKey::Mute] {
                            ui.selectable_value(&mut nb.media, m, media_label(m, ru));
                        }
                    });
                }
                _ => {
                    egui::ComboBox::from_id_salt("nb_mouse").selected_text(mouse_label(nb.mouse, ru)).show_ui(ui, |ui| {
                        for m in [MouseButton::Left, MouseButton::Right, MouseButton::Middle, MouseButton::Back, MouseButton::Forward, MouseButton::WheelUp, MouseButton::WheelDown] {
                            ui.selectable_value(&mut nb.mouse, m, mouse_label(m, ru));
                        }
                    });
                }
            }
            let layer_text = nb.layer.map(|b| b.label().to_string()).unwrap_or_else(|| t("всегда", "always").into());
            ui.label(t("когда:", "when:"));
            egui::ComboBox::from_id_salt("nb_layer").selected_text(layer_text).show_ui(ui, |ui| {
                ui.selectable_value(&mut nb.layer, None, t("всегда", "always"));
                for b in HOST_BUTTONS { ui.selectable_value(&mut nb.layer, Some(*b), format!("{} {}", t("зажата", "holding"), b.label())); }
            });
        });
        ui.add_space(6.0);
        if theme::primary(ui, true, t("Добавить", "Add")) {
            let nb = app.new_bind.clone();
            let action = match nb.kind {
                0 => Action::Key { key: nb.key.trim().to_lowercase() },
                1 => Action::Combo { keys: nb.key.split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect() },
                2 => Action::Media { key: nb.media },
                _ => Action::Mouse { button: nb.mouse },
            };
            let key_ok = match &action {
                Action::Key { key } => flyhub_core::proto::remap::linux_key_code(key).is_some(),
                Action::Combo { keys } => !keys.is_empty() && keys.iter().all(|k| flyhub_core::proto::remap::linux_key_code(k).is_some()),
                _ => true,
            };
            if !key_ok {
                app.notify(t("Не знаю такую клавишу. Примеры: f1, space, enter, leftctrl, a, 1, printscreen", "Unknown key. Examples: f1, space, enter, leftctrl, a"), true);
            } else {
                app.remap.binds.retain(|b| !(b.button == nb.button && b.when_held == nb.layer));
                app.remap.binds.push(Bind { button: nb.button, action, when_held: nb.layer, tap_ms: 0 });
                app.persist("remap.json", app.remap.clone());
                app.remap_dirty=true;
                app.notify(t("Привязка добавлена", "Binding added"), false);
            }
        }
        ui.add_space(8.0);
        let mut remove = None;
        for (i, b) in app.remap.binds.iter().enumerate() {
            let label = match b.when_held {
                Some(l) => format!("{} + {}", l.label(), b.button.label()),
                None => b.button.label().to_string(),
            };
            theme::row(ui, &label, Some(&describe(&b.action, ru)), |ui| {
                if ui.button(t("Удалить", "Remove")).clicked() { remove = Some(i); }
            });
        }
        if let Some(i) = remove {
            app.remap.binds.remove(i);
            app.persist("remap.json", app.remap.clone());
            app.remap_dirty=true;
        }
        if let Some(s) = &app.remap_service {
            let Some(st)=s.try_status() else{return};
            if let Some(e) = st.last_error {
                ui.label(egui::RichText::new(e).size(12.0).color(theme::CLAY));
            } else if let Some(a) = st.last_action {
                ui.label(egui::RichText::new(format!("{} {a}", t("последнее:", "last:"))).size(12.0).color(theme::TXT3));
            }
        }
    });

    theme::card(ui, t("M1–M4, C, Z, LM, RM на клавиатуру", "Extra buttons to keyboard"), |ui| {
        theme::hint(ui, t(
            "Эти кнопки система не видит вообще — их видит только сам пад. Поэтому на клавиатуру и мышь они назначаются только в нативном режиме (вкладка «Гироскоп» → «Нативный режим»): там FlyHub читает пад целиком, включая FN.",
            "The system never sees these; keyboard binds for them need native mode (Gyroscope tab).",
        ));
    });
}

// ---------------------------------------------------------------------------
// Triggers
// ---------------------------------------------------------------------------

pub fn push_trigger_settings(app: &mut App) {
    app.trig_dirty_at = None;
    let ok=app.trig_tx.submit(app.trig.clone());
    app.watch.note(format!("trig submit rev={} ok={ok} enabled={} auto={} only_pressed={} adaptive={}",
        app.trig_tx.id,app.trig.enabled,app.trig.auto,app.trig.only_pressed,app.trig.adaptive));
    if !ok {
        app.notify("Trigger writer stopped", true);
    }
}

pub fn triggers(ui: &mut egui::Ui, app: &mut App) {
    let ru = app.ru;
    let t = move |a: &'static str, b: &'static str| if ru { a } else { b };
    theme::head(ui, t("Курки", "Triggers"), t(
        "Моторы в курках повторяют вибрацию игры, с силой по глубине нажатия",
        "The trigger motors follow the game's rumble, shaped by how far you pull",
    ));

    use crate::trigger_writer::{self as tw,Status};
    // Keep click targets in the same position while Live / error text changes.
    let names = [
        t("Авто", "Auto"),t("Авто при нажатии", "Auto, when pressed"),
        t("Ручной", "Manual"),t("Заводской", "Factory"),
    ];
    let selected=tw::mode(&app.trig);
    ui.horizontal_wrapped(|ui|{
        for (k,name) in names.iter().enumerate(){
            let response=ui.push_id(("trig-mode",k),|ui|
                ui.selectable_label(k==selected,format!("  {name}  "))).inner;
            #[cfg(all(test,target_os="linux"))]
            crate::trigger_smoke::remember(k,response.rect);
            if response.clicked() {
                tw::select(&mut app.trig,k);
                push_trigger_settings(app); // reapply even the selected button
            }
        }
    });
    let state=app.trig_tx.status(&app.trig,app.trig_dirty_at.is_some(),app.trig_stats.as_ref(),app.trig_poll);
    let observed=app.trig_stats.as_ref().filter(|s|s.running && app.trig_poll.elapsed()<Duration::from_secs(4));
    let live=observed.map(|s|if s.enabled {names[tw::mode(&s.settings)]}else{names[3]}).unwrap_or("?");
    theme::hint(ui,&format!("{}: {} · {}: {} · #{} {}",
        t("Выбор","Selected"),names[tw::mode(&app.trig)],t("Движок","Engine"),live,
        app.trig_tx.id,state.caption(ru)));
    if let Some(e)=&app.trig_tx.error {theme::hint(ui,e);}
    let running=observed.is_some();
    let test_enabled=running && app.trig.enabled && matches!(state,Status::Verified|Status::Matches);
    if let Some(st)=observed {
        let v=&st.stats;
        theme::hint(ui,&format!("{}: {} · LT/RT={} · frames={} · {}",
            t("Источник готов","Source ready"),v.source_ok,v.triggers_ok,v.frames,v.source));
        if let Some(e)=&v.last_error {theme::hint(ui,e);}
    }
    if app.trig.auto && app.trig.enabled && app.trig.adaptive {
        theme::hint(ui,t("Псевдоадаптивный режим тоже гасит отпущенный курок. Для сравнения выключи его.",
            "Adaptive mode also silences released triggers. Disable it for comparison."));
    }
    if matches!(state,Status::Error|Status::Mismatch|Status::Offline)
        && theme::button(ui,true,t("Применить ещё раз","Apply again")) {
        push_trigger_settings(app);
    }
    if !running {
        theme::gate(ui, t(
            "Нет свежих данных движка. В Linux проверь flyhub-engine. Локальная запись ещё не означает применение.",
            "No fresh engine data. Verify flyhub-engine on Linux. Local writes alone do not confirm application.",
        ));
        if cfg!(target_os = "linux") && theme::primary(ui, true, t("Запустить движок (спросит пароль)", "Start engine (asks for password)")) {
            app.bg("start-engine",move||{
            let ok = std::process::Command::new("pkexec").args(["systemctl", "enable", "--now", "flyhub-engine"]).status().map(|s| s.success()).unwrap_or(false);
            Box::new(move|app|if ok {app.notify(t("Движок запущен","Engine started"),false)}else{app.notify(t("Не удалось запустить движок","Could not start the engine"),true)})
            });
        }
    }

    theme::card(ui, t("Что сейчас происходит", "Live"), |ui| {
        let Some(st) = app.trig_stats.as_ref().filter(|_|running) else {
            theme::hint(ui,t("Нет свежей телеметрии.", "No fresh telemetry."));
            return;
        };
        let v = &st.stats;
        let (f, pos, events) = (v.last_frame, v.pos, v.events);
        let age = |ms: Option<u64>| ms.map(|x| format!("{x} ms")).unwrap_or_else(|| "—".into());
        if v.rumble_api < 2 {
            theme::hint(ui,t("Нет новых метрик. Обнови движок вместе с приложением.",
                "Update the engine alongside the app for the new telemetry."));
        } else {
            theme::hint(ui,&format!("{} {:?} · {} · FF16 {:?}",
                t("Последний вход игры", "Last game input"),v.game,age(v.game_age_ms),v.kernel_u16));
            if v.game==[0,0] && v.game_nonzero_age_ms.is_some_and(|x|x<=3000) {
                theme::hint(ui,&format!("{} {:?} · {}",
                    t("Последний ненулевой вход","Last nonzero input"),v.game_nonzero,age(v.game_nonzero_age_ms)));
            }
            if v.synthetic {
                theme::hint(ui,t("Сейчас работает тест. Метры LT/RT показывают физическое нажатие.",
                    "Synthetic test active. Pull meters show physical LT/RT."));
            } else if v.game_age_ms.is_some_and(|x| x<=3000) {
                let peak=v.game[0].max(v.game[1]);
                if (1..=8).contains(&peak) {
                    theme::hint(ui,t("Слабый вход 1–8/255. Сравни тест 8 с игрой.",
                        "Weak input 1–8/255. Compare with test 8."));
                }
                if peak==0 && v.kernel_u16.is_some_and(|x|x!=[0,0]){
                    theme::hint(ui,t("FF меньше шага 8 бит. После сдвига вход 0.",
                        "FF below one 8-bit step. Quantized to zero."));
                }
                if st.enabled && !st.settings.auto && peak>0 && peak<st.settings.floor {
                    theme::hint(ui,t("Вход ниже ручного порога.", "Input below manual floor."));
                }
            } else {
                theme::hint(ui,t("Нет свежего rumble от игры.", "No recent game rumble."));
            }
            if v.writer_age_ms.is_none_or(|x|x>750){
                theme::hint(ui,t("Нет свежего такта отправки.", "Writer heartbeat stale."));
            }
            if st.enabled {
                theme::hint(ui,&format!("{} {:?} · {}",
                    t("Запрос до фильтра времени", "Request before duty"),v.requested,age(v.writer_age_ms)));
            } else {
                theme::hint(ui,t("Заводской: команда движка не измеряет вибрацию прошивки.",
                    "Factory: engine output does not measure firmware rumble."));
            }
            theme::hint(ui,&format!("{} {:?} · {} · {} {}",
                t("Последний LT/RT ≠ 0", "Last nonzero LT/RT"),v.last_effect,age(v.effect_age_ms),
                t("Ошибок записи:", "Write errors:"),v.write_errors));
            if let Some(e)=&v.write_error {theme::hint(ui,e);}
        }
        theme::hint(ui,&format!("{} · {}",
            t("Последний успешный HID 0x12, не датчики", "Last successful HID 0x12, not physical sensors"),
            age(v.write_age_ms)));
        theme::meter(ui, t("Рукоять левая", "Grip left"), f[0]);
        theme::meter(ui, t("Рукоять правая", "Grip right"), f[1]);
        theme::meter(ui, t("Курок левый", "Trigger left"), f[2]);
        theme::meter(ui, t("Курок правый", "Trigger right"), f[3]);
        ui.add_space(4.0);
        if app.trig_stats.as_ref().is_some_and(|s| s.running && !s.stats.triggers_ok) {
            theme::hint(ui,t("Нет данных LT/RT: проверь evdev/XInput.", "No LT/RT source: check evdev/XInput."));
        }
        theme::meter(ui, t("Нажатие LT", "LT pull"), pos[0]);
        theme::meter(ui, t("Нажатие RT", "RT pull"), pos[1]);
        ui.add_space(4.0);
        ui.label(egui::RichText::new(format!("{}: {events}", t("событий вибрации от игр", "game rumble events"))).monospace().size(12.0).color(theme::TXT3));
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            let tests = [
                (t("Тест: сильная, курки зажаты", "Test: strong, pulled"), 230u8, true),
                (t("Слабая: 2", "Weak: 2"), 2, true),
                (t("Слабая: 8", "Weak: 8"), 8, true),
                (t("Пик: 51", "Peak: 51"), 51, true),
                (t("Тест: 90", "Test: 90"), 90, true),
                (t("Тест: как в игре (зажми курки сам)", "Test: as in game (pull yourself)"), 200, false),
            ];
            for (name, level, pull) in tests {
                if theme::button(ui, test_enabled, name) {
                    app.bg("engine", move || {
                        let r = flyhub_core::engine::daemon::test(level, if pull { 1500 } else { 4000 }, pull);
                        Box::new(move |app: &mut App| if let Err(e) = r { app.notify(e, true); })
                    });
                }
            }
        });
        theme::hint(ui, t(
            "Тесты 2/8/51/90/230: по 1,5 с, нажатие до упора за 450 мс. «Как в игре»: 4 с, нажимай сам.",
            "Tests run through your settings as if a game were rumbling.",
        ));
    });

    theme::card(ui, t("Настройки", "Settings"), |ui| {
        let mut changed = false;
        if !app.trig.enabled {
            theme::hint(ui, t(
                "Движок не подмешивает вибрацию. Для отдачи игре нужен прямой доступ к физическому паду. С ViGEm и HidHide он может быть скрыт.",
                "No engine rumble. Games need the physical controller for stock rumble; HidHide may hide it.",
            ));
        } else if app.trig.auto {
            theme::hint(ui, t(
                "Слабый сигнал игры усиливается только для курков. Импульс на старте сильнее фона. Нулевой сигнал новый импульс не создаёт.",
                "Weak signals are expanded for triggers only. A transient adds a short kick.",
            ));
            changed |= theme::slider_row(ui, t("Усиление отклика курков", "Trigger response"), None, &mut app.trig.auto_strength, 0.4..=1.6);
            // Upper output bounds, not guaranteed motor strength.
            const STEPS: [u8; 5] = [70, 100, 130, 160, 200];
            theme::row(ui, t("Предел команды", "Output limit"), Some(t(
                "Верхняя граница, не постоянная амплитуда. Начни с 130.",
                "Upper bound, not a constant output. Start at 130.",
            )), |ui| {
                for v in &STEPS {
                    let on = app.trig.trig_max == *v;
                    if ui.selectable_label(on, format!(" {v} ")).clicked() && !on {
                        app.trig.trig_max = *v;
                        changed = true;
                    }
                }
            });
            changed |= theme::slider_row(ui, t("Доля активных тактов, %", "Active slots, %"), Some(t(
                "100% — без пауз. 50% — через такт. Доля включения при длинном сигнале, не громкость.",
                "Share of active slots on sustained signals. 100% continuous, 50% alternating.",
            )), &mut app.trig.trig_duty, 10..=100);
            changed |= theme::slider_row(ui, t("Минимум импульса игры, мс", "Hold a short tap, ms"), Some(t(
                "Удерживает команду от начала эффекта. Для коротких сигналов выбери 90–250 мс. Отпускание в режиме по нажатию обрывает её.",
                "Minimum from onset. Use 90–250 ms for short effects; release cancels in pressed modes.",
            )), &mut app.trig.trig_min_ms, 0..=250);
            let mut adaptive = app.trig.adaptive;
            theme::row(ui, t("Псевдоадаптивные курки", "Pseudo-adaptive triggers"), Some(t(
                "Вкл — сила зависит от глубины нажатия, отпущенный курок молчит, точку щелчка можно выбрать ниже. Выкл — подмешивание по глубине выключено; «Авто при нажатии» по-прежнему требует нажатия.",
                "On: strength follows the pull, released is silent, detent click. Off: no depth shaping. Pressed-only still requires a pull.",
            )), |ui| {
                if theme::toggle(ui, &mut adaptive) { changed = true; }
            });
            app.trig.adaptive = adaptive;
            ui.add_space(6.0);
            #[cfg(target_os = "linux")]
            {
            let mut audio = app.trig.audio;
            theme::row(ui, t("Вибрация по звуку игры", "Rumble from game sound"), Some(t(
                "Нужна служба аудио. Фильтр PipeWire эвристический: возможны другие потоки. Звук добавляется только к куркам.",
                "Audio service required. Stream matching is heuristic. Triggers only.",
            )), |ui| {
                if theme::toggle(ui, &mut audio) { changed = true; }
            });
            app.trig.audio = audio;
            if app.trig.audio {
                changed |= theme::slider_row(ui, t("Сила от звука", "Sound strength"), None, &mut app.trig.audio_strength, 0.3..=2.0);
            }
            }
        } else {
        theme::row(ui, t("Подъём слабых уровней", "Expand weak signals"), Some(t(
            "После порога и глубины. Для уровня 2 поставь порог 1. Ноль остаётся нулём.",
            "After floor and depth. Set floor to 1 for level 2. Zero stays zero.")), |ui| {
            if theme::toggle(ui, &mut app.trig.manual_lift) { changed=true; }
        });
        changed |= theme::slider_row(ui, t("Общая сила", "Strength"), Some(t("Множитель для обоих курков.", "Multiplier for both.")), &mut app.trig.gain, 0.2..=2.5);
        changed |= theme::slider_row(ui, t("Сила при лёгком касании", "At a light touch"), Some(t("Какая доля вибрации, когда курок только тронут.", "Share when barely pulled.")), &mut app.trig.touch, 0.0..=1.0);
        changed |= theme::slider_row(ui, t("Полная сила с глубины", "Full at depth"), Some(t("0 — 255. Меньше — полная сила раньше.", "Lower reaches full sooner.")), &mut app.trig.full, 20..=255);
        changed |= theme::slider_row(ui, t("Отпущенный курок", "Released trigger"), Some(t("0 — молчит, пока не нажат. Больше — дребезжит и без нажатия.", "0 = silent until pulled.")), &mut app.trig.idle, 0.0..=1.0);
        changed |= theme::slider_row(ui, t("Подмес другой рукояти", "Bleed from other grip"), None, &mut app.trig.cross, 0.0..=1.0);
        changed |= theme::slider_row(ui, t("Игнорировать слабую вибрацию", "Ignore below"), None, &mut app.trig.floor, 0..=60);

        }

        if app.trig.enabled && (!app.trig.auto || app.trig.adaptive) {
        let mut click_on = app.trig.click_at > 0;
        theme::row(ui, t("Щелчок спуска", "Detent click"), Some(t("Короткий толчок, когда курок проходит указанную глубину — как механизм.", "A short buzz past a depth, like a mechanism.")), |ui| {
            if theme::toggle(ui, &mut click_on) { changed = true; }
        });
        if click_on && app.trig.click_at == 0 { app.trig.click_at = 150; }
        if !click_on { app.trig.click_at = 0; }
        if click_on {
            let mut always = app.trig.click_always;
            theme::row(ui, t("Щёлкать всегда", "Click always"), Some(t("Вкл — на каждом нажатии, даже в меню. Выкл — только пока игра вибрирует.", "On: every pull. Off: only while a game vibrates.")), |ui| {
                if theme::toggle(ui, &mut always) { changed = true; }
            });
            app.trig.click_always = always;
            changed |= theme::slider_row(ui, t("Глубина щелчка", "Click depth"), None, &mut app.trig.click_at, 30..=240);
            changed |= theme::slider_row(ui, t("Сила щелчка", "Click strength"), None, &mut app.trig.click_level, 40..=255);
            let mut duration=app.trig.click_hold_ms.max(app.trig.click_ms).clamp(70,250);
            if theme::slider_row(ui,t("Длина щелчка, мс","Click length, ms"),None,&mut duration,70..=250){
                app.trig.click_hold_ms=duration;
                app.trig.click_ms=duration;
                changed=true;
            }
            if app.trig.auto {
                theme::hint(ui,t("Щелчок ограничен пределом команды. Для сравнения силы отключи его.",
                    "Click is clipped by the output limit. Turn it off for a strength comparison."));
            }
        }
        }
        if app.trig.enabled && !app.trig.auto {
        changed |= theme::slider_row(ui, t("Удар на всплеск", "Impact punch"), Some(t("Резкий рост вибрации игры на миг бьёт курками на полную. Меньше — срабатывает чаще. 0 — выкл.", "A sudden rise punches both triggers. Lower fires more often.")), &mut app.trig.accent_jump, 0..=200);
        }
        if changed { app.trig_dirty_at = Some(Instant::now()); }

        if app.trig.enabled && !app.trig.auto {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(t("Пресеты:", "Presets:")).color(theme::TXT3));
            let presets: [(&str, f32, f32, u8, u8, u8); 4] = [
                (t("Обычные", "Default"), 1.0, 0.45, 150, 150, 70),
                (t("Шутер", "Shooter"), 1.3, 0.35, 160, 140, 55),
                (t("Гонки", "Racing"), 1.2, 0.8, 90, 0, 80),
                (t("Тихие", "Quiet"), 0.7, 0.25, 160, 160, 110),
            ];
            for (name, gain, touch, full, click_at, accent) in presets {
                if ui.button(name).clicked() {
                    app.trig.gain = gain;
                    app.trig.touch = touch;
                    app.trig.full = full;
                    app.trig.click_at = click_at;
                    app.trig.accent_jump = accent;
                    push_trigger_settings(app);
                }
            }
        });
        }
    });
}

// ---------------------------------------------------------------------------
// Gyro
// ---------------------------------------------------------------------------

pub fn gyro(ui: &mut egui::Ui, app: &mut App) {
    let ru = app.ru;
    let t = move |a: &'static str, b: &'static str| if ru { a } else { b };
    theme::head(ui, t("Гироскоп", "Gyroscope"), t("Два способа: в паде (везде) и нативный (точнее)", "Two ways: on the pad (anywhere) and native (finer)"));

    theme::card(ui, t("Гироскоп в паде → стик", "On-pad gyro → stick"), |ui| {
        theme::hint(ui, t(
            "Пад сам превращает наклоны в движение стика. Работает в любой игре, без Steam Input и без запущенного FlyHub. Ограничение: у стика есть предел скорости, поэтому это не так точно, как мышь.",
            "The pad turns tilt into stick movement itself; works anywhere. A stick has a speed ceiling.",
        ));
        ui.add_space(6.0);
        if !app.pad_online { theme::gate(ui, t("Пад не подключён.", "Pad not connected.")); return; }
        ensure_profiles(app);
        let Some(slot) = app.active_slot else { return };
        let Some(prof) = app.profiles.get(slot as usize).cloned() else { return };
        let base = profile::OFF_MOTION;
        let mut m = app.motion_edit.unwrap_or_else(|| {
            let mut a = [0u8; 8];
            if let Some(bytes)=prof.blob.get(base..base+8){a.copy_from_slice(bytes)}
            a
        });
        let before = m;
        let targets = [t("выключен", "off"), t("левый стик (гонки)", "left stick (racing)"), t("правый стик (прицел)", "right stick (aim)")];
        theme::row(ui, t("Куда идёт гироскоп", "Gyro drives"), None, |ui| {
            egui::ComboBox::from_id_salt("gt").width(220.0).selected_text(targets[(m[0] as usize).min(2)]).show_ui(ui, |ui| {
                for (i, n) in targets.iter().enumerate() { ui.selectable_value(&mut m[0], i as u8, *n); }
            });
        });
        if m[0] == 1 { m[6] = 1 } else if m[0] == 2 { m[6] = 0 }
        theme::row(ui, t("Кнопка включения", "Enable key"), Some(t("Гироскоп работает, только когда эта кнопка нажата (или включена кликом).", "Gyro only acts with this key.")), |ui| {
            let cur = if m[1] == 255 { t("нет", "none").to_string() } else { profile::key_label(m[1], ru).to_string() };
            egui::ComboBox::from_id_salt("gk").width(220.0).selected_text(cur).show_ui(ui, |ui| {
                for (id, _, _) in KEYS { ui.selectable_value(&mut m[1], *id, profile::key_label(*id, ru)); }
            });
        });
        let modes = [t("клик — вкл/выкл", "click toggles"), t("пока зажата", "while held")];
        theme::row(ui, t("Как включается", "How"), None, |ui| {
            egui::ComboBox::from_id_salt("gm").width(220.0).selected_text(modes[(m[2] as usize).min(1)]).show_ui(ui, |ui| {
                for (i, n) in modes.iter().enumerate() { ui.selectable_value(&mut m[2], i as u8, *n); }
            });
        });
        let mut sens = m[4].max(m[5]);
        if theme::slider_row(ui, t("Чувствительность", "Sensitivity"), None, &mut sens, 1..=100) { m[4] = sens; m[5] = sens; }
        theme::slider_row(ui, t("Мёртвая зона", "Dead zone"), None, &mut m[3], 0..=100);
        if m != before { app.motion_edit = Some(m); }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if theme::primary(ui, !app.native_gyro_mgr.running() && prof.blob.len()>=base+8 && app.motion_edit.is_some(), t("Записать в пад", "Write to the pad")) {
                let mut blob = prof.blob.clone();
                blob[base..base + 8].copy_from_slice(&m);
                app.bg_write(t("Гироскоп записан в пад", "Gyro written"), move || pad().and_then(|p| {
                    p.write_profile(slot, &blob)?;
                    p.apply_profile(slot)?;
                    std::thread::sleep(Duration::from_millis(120));
                    p.save_profile(slot)
                }), |app| {
                    app.motion_edit = None;
                    app.profiles_loaded = false;
                    app.profiles_retry = Instant::now() - Duration::from_secs(60);
                });
            }
            if theme::button(ui, app.motion_edit.is_some(), t("Отменить", "Discard")) { app.motion_edit = None; }
        });
    });

    crate::views::native_gyro_card(ui, app);
}

pub fn native_gyro_card(ui: &mut egui::Ui, app: &mut App) {
    let ru = app.ru;
    let t = move |a: &'static str, b: &'static str| if ru { a } else { b };
    theme::card(ui, t("Нативный гироскоп (реально в пространстве)", "Native gyro (real space)"), |ui| {
        theme::hint(ui, t(
            "Отдельный режим от «гироскоп в паде → стик»: FlyHub читает настоящие датчики пада и превращает поворот в движение мыши и/или отдаёт DSU (127.0.0.1:26760) для эмуляторов. Эксперимент: совместимость с XInput зависит от прошивки.",
            "Separate from the on-pad gyro→stick mode: FlyHub reads the real IMU and drives the mouse and/or a CemuHook DSU server (127.0.0.1:26760). Experimental: check XInput on your firmware.",
        ));
        ui.add_space(6.0);
        let mgr = app.native_gyro_mgr.clone();
        let st = mgr.status();
        let mut cfg = app.native_gyro.clone();
        let before = format!("{:?}", (cfg.mouse, cfg.dsu, cfg.sensitivity, cfg.use_toggle, cfg.player_space, cfg.invert_x, cfg.invert_y));
        ui.horizontal(|ui| {
            if st.running {
                if theme::button(ui, !mgr.stopping(), t("Остановить нативный гироскоп", "Stop native gyro")) {
                    mgr.stop();
                }
            } else if theme::primary(ui, app.pad_online && !app.is_busy("write") && !app.is_busy("profiles") && (cfg.mouse || cfg.dsu), t("Включить нативный гироскоп", "Start native gyro")) {
                if let Err(e)=mgr.start_with(cfg.clone()){app.notify(e,true)}
            }
            if st.running {
                theme::stat(ui, t("Статус", "Status"), &st.text, if st.error.is_some() { theme::CLAY } else { theme::LIME });
            }
        });
        if !st.running && st.error.is_none() && !st.text.is_empty() {
            ui.label(egui::RichText::new(&st.text).size(12.5).color(theme::TXT2));
        }
        if let Some(e) = &st.error {
            ui.label(egui::RichText::new(e).size(12.5).color(theme::CLAY));
        }
        ui.add_space(6.0);
        let mut mouse = cfg.mouse;
        theme::row(ui, t("Гироскоп → мышь", "Gyro → mouse"), Some(t("Поворот пада двигает курсор (прицел в игре).", "Pad rotation moves the pointer.")), |ui| {
            if theme::toggle(ui, &mut mouse) { cfg.mouse = mouse; }
        });
        let mut dsu = cfg.dsu;
        theme::row(ui, t("DSU для эмуляторов/игр", "DSU for emulators/games"), Some(t("CemuHook UDP 127.0.0.1:26760; в клиенте выбери DSU только для движения.", "CemuHook UDP 127.0.0.1:26760; use DSU for motion only.")), |ui| {
            if theme::toggle(ui, &mut dsu) { cfg.dsu = dsu; }
        });
        theme::slider_row(ui, t("Чувствительность (пикс/градус)", "Sensitivity (px/degree)"), Some(t("Сколько пикселей мыши на один градус поворота.", "Mouse counts per degree.")), &mut cfg.sensitivity, 1.0..=60.0);
        let mut toggle = cfg.use_toggle;
        theme::row(ui, t("Включать кнопкой Turbo", "Toggle with Turbo"), Some(t("Выкл — гироскоп работает сразу после запуска режима. Вкл — нажми Turbo, чтобы включить/выключить.", "Off: gyro is active immediately. On: Turbo toggles it.")), |ui| {
            if theme::toggle(ui, &mut toggle) { cfg.use_toggle = toggle; }
        });
        let mut player = cfg.player_space;
        theme::row(ui, t("Пространство игрока", "Player space"), Some(t("Поворот вокруг вертикали комнаты, а не оси пада — удобнее при наклоне.", "Yaw around gravity instead of the pad axis.")), |ui| {
            if theme::toggle(ui, &mut player) { cfg.player_space = player; }
        });
        ui.horizontal(|ui| {
            let mut ix = cfg.invert_x; if ui.checkbox(&mut ix, t("Инверсия X", "Invert X")).changed() { cfg.invert_x = ix; }
            let mut iy = cfg.invert_y; if ui.checkbox(&mut iy, t("Инверсия Y", "Invert Y")).changed() { cfg.invert_y = iy; }
        });
        let now = format!("{:?}", (cfg.mouse, cfg.dsu, cfg.sensitivity, cfg.use_toggle, cfg.player_space, cfg.invert_x, cfg.invert_y));
        if now != before {
            app.native_gyro = cfg.clone();
            app.persist("native-gyro.json",cfg.clone());
            app.native_dirty=!mgr.update_config(cfg);
        }
        ui.add_space(6.0);
        ui.separator();
        ui.label(egui::RichText::new(t("Живые данные IMU (то, что реально читает FlyHub)", "Live IMU data (what FlyHub actually reads)")).size(12.5).color(theme::TXT3));
        ui.add_space(4.0);
        if st.running && !mgr.stopping() && (st.gyro_dps.iter().any(|v| v.abs() > 0.0001) || st.accel_g.iter().any(|v| v.abs() > 0.0001)) {
            egui::Grid::new("imu_live").num_columns(4).spacing([18.0, 4.0]).show(ui, |ui| {
                ui.label(egui::RichText::new("").size(12.0));
                ui.label(egui::RichText::new("X").monospace().size(12.0).color(theme::TXT3));
                ui.label(egui::RichText::new("Y").monospace().size(12.0).color(theme::TXT3));
                ui.label(egui::RichText::new("Z").monospace().size(12.0).color(theme::TXT3));
                ui.end_row();
                ui.label(egui::RichText::new(t("Гироскоп, °/с", "Gyro, °/s")).size(12.0).color(theme::TXT2));
                for v in st.gyro_dps { ui.label(egui::RichText::new(format!("{v:>7.2}")).monospace().size(12.5).color(theme::LIME)); }
                ui.end_row();
                ui.label(egui::RichText::new(t("Акселерометр, g", "Accel, g")).size(12.0).color(theme::TXT2));
                for v in st.accel_g { ui.label(egui::RichText::new(format!("{v:>7.3}")).monospace().size(12.5).color(theme::TXT1)); }
                ui.end_row();
            });
        } else {
            theme::hint(ui, t(
                "Пока нет данных: включи нативный режим и подвинь/поверни пад — здесь побегут °/с и g (это не мышь и не DSU, а сам датчик).",
                "No data yet: start native mode and move/tilt the pad — °/s and g will move here (the sensor itself, not mouse/DSU).",
            ));
        }
        ui.add_space(4.0);
        theme::hint(ui, t(
            "Сначала проверь только DSU. Во время записи EF смена профилей и опрос батареи приостановлены. Перед выходом нажми Стоп. В Windows крестик сворачивает окно. Сайт Gamepad Tester читает гироскоп только у DualSense/Switch в Web Gamepad API; обычный Xbox-пад (XInput) доп. осей не отдаёт — для сайта это ожидаемо, смотри данные выше или DSU-клиент.",
            "Test DSU first. Profile writes and battery polling pause. Stop before quitting; Windows close only minimizes. Gamepad Tester reads gyro only from DualSense/Switch extended Gamepad API axes; a plain Xbox/XInput pad exposes none — expected for that site; watch the live IMU above or use a DSU client.",
        ));
    });
}

// ---------------------------------------------------------------------------
// Ring light
// ---------------------------------------------------------------------------

pub fn light(ui: &mut egui::Ui, app: &mut App) {
    let ru = app.ru;
    let t = move |a: &'static str, b: &'static str| if ru { a } else { b };
    theme::head(ui, t("Подсветка пада", "Ring light"), t("Кольцо на контроллере", "The ring on the controller"));
    if !app.pad_online { theme::gate(ui, t("Пад не подключён.", "Pad not connected.")); return; }
    theme::hint(ui, t("Подсветка записывается в активный слот и сохраняется во флеш пада — переживёт сон и перезапуск.", "Lighting is written into the active slot and committed to the pad's flash — survives sleep and a restart."));
    if app.pad_light.is_none() && !app.is_busy("light") && !app.is_busy("write") && app.light_retry.elapsed() > Duration::from_secs(5) {
        app.light_retry = Instant::now();
        app.bg("light", || {
            let r = flyhub_core::service::read_pad_led();
            Box::new(move |app: &mut App| match r { Ok(l) => app.pad_light = Some(l), Err(e) => app.notify(e,true) })
        });
    }
    if let Some(l) = &app.pad_light {
        ui.horizontal(|ui| {
            let off = l.brightness == 0 || l.mode == 0;
            theme::stat(ui, t("Сейчас", "Now"), if off { t("выключена", "off") } else { t("горит", "lit") }, if off { theme::TXT3 } else { theme::LIME });
            theme::stat(ui, t("Яркость", "Brightness"), &l.brightness.to_string(), theme::TXT1);
        });
        ui.add_space(10.0);
    }
    theme::card(ui, t("Цвет", "Colour"), |ui| {
        let mut c = app.light_colour;
        theme::row(ui, t("Цвет", "Colour"), None, |ui| { ui.color_edit_button_srgb(&mut c); });
        let changed = c != app.light_colour;
        app.light_colour = c;
        let mut b = app.light_brightness;
        theme::slider_row(ui, t("Яркость", "Brightness"), None, &mut b, 1..=100);
        if b != app.light_brightness || changed {
            app.light_brightness = b;
            // A preference, not a transient. Written only when it changes.
            app.save_prefs();
        }
        ui.add_space(6.0);
        let leds = app.pad_light.as_ref().map(|l| l.led_count as usize).unwrap_or(10);
        ui.horizontal(|ui| {
            if theme::primary(ui, true, t("Ровный цвет", "Solid")) {
                let lit = flyhub_core::proto::padled::PadLighting::solid((c[0], c[1], c[2]), app.light_brightness, leds);
                app.bg_write(t("Цвет записан", "Colour written"), move || flyhub_core::service::write_pad_led(&lit), reread_light);
            }
            if theme::button(ui, true, t("Радуга", "Rainbow")) {
                let lit = flyhub_core::proto::padled::PadLighting::rainbow(app.light_brightness, leds, 10);
                app.bg_write(t("Радуга записана", "Rainbow written"), move || flyhub_core::service::write_pad_led(&lit), reread_light);
            }
            if theme::button(ui, true, t("Выключить полностью", "Turn off")) {
                app.bg_write(t("Подсветка выключена", "Light off"), || flyhub_core::service::write_pad_led(&flyhub_core::proto::padled::PadLighting::off()), reread_light);
            }
        });
    });
    theme::card(ui, t("Красное мигание при разряде", "Low-battery blink"), |ui| {
        theme::hint(ui, t(
            "Мигает отдельный индикатор питания, а не цветное кольцо — поэтому выключение подсветки его не гасит. В прошивке нет команды «не мигать»; я обыскал SDK и приложение производителя. Красное мигание начинается на 20% (1 ступень из 5) и означает одно: пора на док.",
            "The blink is a separate power LED, not the RGB ring, so turning the ring off does not silence it. No firmware command disables it. It starts at 20% and means: put it on the dock.",
        ));
    });
}

// ---------------------------------------------------------------------------
// Dock
// ---------------------------------------------------------------------------

pub fn dock(ui: &mut egui::Ui, app: &mut App) {
    crate::dockview::dock(ui, app);
}

// ---------------------------------------------------------------------------
// Motors, About
// ---------------------------------------------------------------------------

pub fn motors(ui: &mut egui::Ui, app: &mut App) {
    let ru = app.ru;
    let t = move |a: &'static str, b: &'static str| if ru { a } else { b };
    theme::head(ui, t("Проверка моторов", "Motor test"), t("Каждый из четырёх моторов отдельно, напрямую, мимо настроек", "Each motor on its own, raw"));
    if !app.pad_online { theme::gate(ui, t("Пад не подключён.", "Pad not connected.")); return; }
    let names = [t("Левая рукоять", "Left grip"), t("Правая рукоять", "Right grip"), t("Левый курок", "Left trigger"), t("Правый курок", "Right trigger")];
    theme::card(ui, t("Моторы", "Motors"), |ui| {
        for i in 0..4 {
            theme::row(ui, names[i], None, |ui| {
                if ui.button(t("Только он", "Only this")).clicked() {
                    let mut m = [0u8; 4];
                    m[i] = app.motors[i];
                    app.bg_write(t("Отправлено", "Sent"), move || pad().and_then(|p| { p.rumble(m[0], m[1], m[2], m[3])?; std::thread::sleep(Duration::from_millis(700)); p.rumble(0, 0, 0, 0) }), |_| {});
                }
                ui.add(egui::Slider::new(&mut app.motors[i], 0..=255));
            });
        }
        ui.add_space(6.0);
        if theme::primary(ui, true, t("Все четыре", "All four")) {
            let m = app.motors;
            app.bg_write(t("Отправлено", "Sent"), move || pad().and_then(|p| { p.rumble(m[0], m[1], m[2], m[3])?; std::thread::sleep(Duration::from_millis(700)); p.rumble(0, 0, 0, 0) }), |_| {});
        }
        theme::hint(ui, t("Прямой тест вне движка. Запускай без игры, в заводском режиме. Тишина не доказывает неисправность мотора.", "Direct test. Run in factory mode outside a game. Silence alone does not prove motor failure."));
    });
}

pub fn about(ui: &mut egui::Ui, app: &mut App) {
    let ru = app.ru;
    let t = move |a: &'static str, b: &'static str| if ru { a } else { b };
    theme::head(ui, "FlyHub 0.2", t("Открытый код, MIT. Не связан с Flydigi.", "Open source, MIT. Not affiliated with Flydigi."));
    theme::card(ui, t("Что умеет", "What it does"), |ui| {
        theme::hint(ui, t(
            "Вибрация в курках по игре, переназначение любых кнопок (в паде и через программу), профили под игры, гироскоп, подсветка пада и док-станции, свои картинки на доке. Всё замерено на живом железе. Работает на Linux и Windows без Steam Input и Space Station.",
            "Trigger rumble, remapping, per-game profiles, gyro, pad and dock lighting. Linux and Windows, no Steam Input or Space Station.",
        ));
    });
    theme::card(ui, t("Устройства", "Devices"), |ui| {
        for n in &app.device_list {
            theme::row(ui, &n.product, Some(&format!("{:04x}:{:04x} · {}", n.vendor_id, n.product_id, n.path)), |_| {});
        }
    });
}


fn hotkeys_card(ui: &mut egui::Ui, app: &mut App) {
    use crate::hotkeys::{self, Bind, Target};
    let ru = app.ru;
    let t = move |a: &'static str, b: &'static str| if ru { a } else { b };
    let before = app.hotkeys.clone();
    theme::card(ui, t("Переключение кнопками пада", "Switch from the pad"), |ui| {
        theme::hint(ui, t(
            "FN + A / B / X / Y переключает 4 слота прямо в прошивке. Для остального: зажми кнопку-модификатор и нажми любую кнопку — включится назначенный профиль (слот пада или любой профиль из библиотеки ниже). Пад жужжит столько раз, какой номер слота включился. FN, Турбо, M1–M4, C и Z компьютер не видит — их знает только прошивка, поэтому модификатор выбирается из обычных кнопок.",
            "FN + A/B/X/Y switches the 4 slots in firmware. Otherwise: hold the modifier and press a button. FN, Turbo, M1–M4, C, Z are invisible to the PC.",
        ));
        ui.add_space(6.0);
        let mut on = app.hotkeys.enabled;
        theme::row(ui, t("Включено", "Enabled"), Some(t("Работает фоновой службой, даже когда FlyHub закрыт.", "Runs as a background service, even with FlyHub closed.")), |ui| {
            theme::toggle(ui, &mut on);
        });
        app.hotkeys.enabled = on;
        theme::row(ui, t("Модификатор", "Modifier"), Some(t("Держишь его и жмёшь кнопку. «Без модификатора» — одной кнопкой (игра её тоже получит).", "Hold it, then press. None = the button alone (the game sees it too).")), |ui| {
            let current = match app.hotkeys.modifier { Some(b) => hotkeys::label(b, ru), None => t("Без модификатора", "None") };
            egui::ComboBox::from_id_salt("hk_mod").selected_text(current).width(220.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut app.hotkeys.modifier, None, t("Без модификатора", "None"));
                for b in hotkeys::VISIBLE {
                    ui.selectable_value(&mut app.hotkeys.modifier, Some(b), hotkeys::label(b, ru));
                }
            });
        });
        ui.add_space(6.0);
        let library = app.profile_files.clone();
        let mut remove = None;
        for (i, bind) in app.hotkeys.binds.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let m = app.hotkeys.modifier.map(|b| format!("{} + ", hotkeys::label(b, ru))).unwrap_or_default();
                ui.label(egui::RichText::new(m).monospace().color(theme::TXT3));
                egui::ComboBox::from_id_salt(("hk_btn", i)).selected_text(hotkeys::label(bind.button, ru)).width(170.0).show_ui(ui, |ui| {
                    for b in hotkeys::VISIBLE {
                        ui.selectable_value(&mut bind.button, b, hotkeys::label(b, ru));
                    }
                });
                ui.label("→");
                let shown = match &bind.target {
                    Target::Slot { slot } => format!("{} {}", t("Слот", "Slot"), slot + 1),
                    Target::Library { name, .. } => format!("«{name}»"),
                };
                egui::ComboBox::from_id_salt(("hk_tgt", i)).selected_text(shown).width(220.0).show_ui(ui, |ui| {
                    for s in 0..4u8 {
                        ui.selectable_value(&mut bind.target, Target::Slot { slot: s }, format!("{} {}", t("Слот", "Slot"), s + 1));
                    }
                    for name in &library {
                        let slot = match &bind.target { Target::Library { slot, .. } => *slot, _ => 3 };
                        ui.selectable_value(&mut bind.target, Target::Library { name: name.clone(), slot }, format!("«{name}»"));
                    }
                });
                if let Target::Library { slot, .. } = &mut bind.target {
                    ui.label(t("в слот", "into slot"));
                    egui::ComboBox::from_id_salt(("hk_slot", i)).selected_text(format!("{}", *slot + 1)).width(50.0).show_ui(ui, |ui| {
                        for s in 0..4u8 {
                            ui.selectable_value(slot, s, format!("{}", s + 1));
                        }
                    });
                }
                if ui.button(t("Убрать", "Remove")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            app.hotkeys.binds.remove(i);
        }
        ui.add_space(4.0);
        if theme::button(ui, true, t("+ Добавить сочетание", "+ Add a chord")) {
            let used: Vec<_> = app.hotkeys.binds.iter().map(|b| b.button).collect();
            let button = hotkeys::VISIBLE.iter().copied().find(|b| !used.contains(b) && Some(*b) != app.hotkeys.modifier).unwrap_or(hotkeys::VISIBLE[0]);
            let slot = (app.hotkeys.binds.len() % 4) as u8;
            app.hotkeys.binds.push(Bind { button, target: Target::Slot { slot } });
        }
    });
    if app.hotkeys != before {
        app.persist(hotkeys::FILE,app.hotkeys.clone());
    }
}

#[cfg(test)]
mod import_tests {
    #[test]
    fn reject_invalid_hex_without_panicking() {
        for s in ["1", "1Ж", "12zz"] { assert!(super::unhex(s).is_empty()); }
        assert_eq!(super::unhex("02Ff"),vec![2,255]);
    }
}
