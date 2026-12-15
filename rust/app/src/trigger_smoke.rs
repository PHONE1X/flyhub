//! Real egui press/release, real worker & persistence, disposable Unix peer.
//! Worker and fixture use only the child process's isolated directory.
use super::*;
use flyhub_core::engine::daemon::{self, Reply, Request};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::sync::mpsc::channel;

thread_local! {
    static RECTS: std::cell::RefCell<[egui::Rect;4]> = std::cell::RefCell::new([egui::Rect::NOTHING;4]);
}
pub fn remember(k: usize, r: egui::Rect) {
    RECTS.with(|rs| rs.borrow_mut()[k] = r)
}
fn frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(740.0, 640.0),
        )),
        events,
        ..Default::default()
    };
    let _ = ctx.run(raw, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| views::triggers(ui, app));
        });
    });
}

#[test]
fn egui_four_modes_offline() {
    exercise(false);
}

#[test]
#[ignore = "requires permission to bind a private AF_UNIX listener"]
fn egui_four_modes_ipc() {
    exercise(true);
}

fn exercise(ipc: bool) {
    if std::env::var("FLYHUB_TRIGGER_FIXTURE").as_deref() != Ok("isolated") {
        let d = std::env::temp_dir().join(format!(
            "fh-tr-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&d).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--include-ignored",
                "--exact",
                if ipc {
                    "trigger_smoke::egui_four_modes_ipc"
                } else {
                    "trigger_smoke::egui_four_modes_offline"
                },
                "--nocapture",
            ])
            .env("FLYHUB_TRIGGER_FIXTURE", "isolated")
            .env("XDG_CONFIG_HOME", &d)
            .env("FLYHUB_RUNTIME", &d)
            .env("FLYHUB_SETTINGS", d.join("system.json"))
            .env_remove("FLYHUB_NATIVE")
            .spawn()
            .unwrap();
        let start = Instant::now();
        let ok = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s.success();
            }
            if start.elapsed() > Duration::from_secs(15) {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        std::fs::remove_dir_all(&d).unwrap();
        assert!(ok);
        return;
    }
    let dir = daemon::socket_path().parent().unwrap().to_path_buf();
    assert!(dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("fh-tr-"));
    assert!(daemon::user_settings_path().starts_with(&dir));
    assert!(daemon::settings_path().starts_with(&dir));
    let sequence = [1, 2, 3, 0, 1, 1];
    let responder = ipc.then(|| {
        let listener = UnixListener::bind(daemon::socket_path()).unwrap();
        let peer = std::thread::spawn(move || {
            for expected in sequence {
                let (mut client, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&client).read_line(&mut line).unwrap();
                let Request::Settings { settings, enabled } = serde_json::from_str(&line).unwrap()
                else {
                    panic!("Settings expected")
                };
                assert_eq!(enabled, settings.enabled);
                let flags = [
                    (true, true, false),
                    (true, true, true),
                    (true, false, false),
                    (false, false, false),
                ];
                assert_eq!(
                    (enabled, settings.auto, settings.only_pressed),
                    flags[expected]
                );
                assert_eq!(daemon::try_load_user().unwrap(), settings);
                std::fs::write(
                    daemon::settings_path(),
                    serde_json::to_vec(&settings).unwrap(),
                )
                .unwrap();
                writeln!(
                    client,
                    "{}",
                    serde_json::to_string(&Reply::Ok {
                        message: "ok".into()
                    })
                    .unwrap()
                )
                .unwrap();
                let (mut check, _) = listener.accept().unwrap();
                line.clear();
                BufReader::new(&check).read_line(&mut line).unwrap();
                assert!(matches!(serde_json::from_str(&line), Ok(Request::Stats)));
                let settings =
                    serde_json::from_slice(&std::fs::read(daemon::settings_path()).unwrap())
                        .unwrap();
                writeln!(
                    check,
                    "{}",
                    serde_json::to_string(&Reply::Stats {
                        settings,
                        enabled,
                        stats: Default::default()
                    })
                    .unwrap()
                )
                .unwrap();
            }
        });
        peer
    });
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    theme::apply(&ctx);
    let (done, drained) = channel();
    let mut app = App::new(done);
    app.page = Page::Triggers;
    for (n, k) in sequence.into_iter().enumerate() {
        frame(&ctx, &mut app, vec![]);
        let pos = RECTS.with(|rs| rs.borrow()[k].center());
        assert!(pos.y < 230.0);
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut app,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
            );
        }
        assert_eq!(app.trig_tx.id, n as u64 + 1);
        assert_eq!(trigger_writer::mode(&app.trig), k);
        let start = Instant::now();
        while app.trig_tx.waiting.is_some() {
            assert!(start.elapsed() < Duration::from_secs(2));
            app.trig_tx.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        let persisted = daemon::try_load_user().unwrap();
        let flags = [
            (true, true, false),
            (true, true, true),
            (true, false, false),
            (false, false, false),
        ];
        assert_eq!(
            (persisted.enabled, persisted.auto, persisted.only_pressed),
            flags[k]
        );
        assert_eq!(persisted, app.trig);
        if !ipc {
            assert!(app
                .trig_tx
                .error
                .as_ref()
                .is_some_and(|s| s.starts_with("local only:")));
            assert_eq!(
                app.trig_tx.status(&app.trig, false, None, Instant::now()),
                trigger_writer::Status::Error
            );
            let request = Request::Settings {
                enabled: persisted.enabled,
                settings: persisted,
            };
            let wire = serde_json::to_string(&request).unwrap();
            let Request::Settings { settings, enabled } = serde_json::from_str(&wire).unwrap()
            else {
                panic!()
            };
            assert_eq!(settings, app.trig);
            assert_eq!(enabled, app.trig.enabled);
            println!(
                "egui -> writer -> JSON -> no engine: rev={} mode={} local only; serde roundtrip",
                n + 1,
                k
            );
            continue;
        }
        assert!(app.trig_tx.error.is_none(), "{:?}", app.trig_tx.error);
        app.trig_poll = Instant::now();
        app.trig_stats = Some(daemon::stats().unwrap());
        assert_eq!(
            app.trig_tx
                .status(&app.trig, false, app.trig_stats.as_ref(), app.trig_poll),
            trigger_writer::Status::Verified
        );
        println!(
            "egui -> writer -> JSON -> socket -> Stats: rev={} mode={} verified",
            n + 1,
            k
        );
    }
    if let Some(peer) = responder {
        peer.join().unwrap();
    }
    eframe::App::on_exit(&mut app, None);
    for _ in 0..2 {
        drained.recv_timeout(Duration::from_secs(2)).unwrap();
    }
}
