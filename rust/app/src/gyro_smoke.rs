//! Headless egui layout, no renderer, no Wayland, no hardware.
use super::*;
#[test]
fn gyro_layout_and_close() {
    // A disposable child gives the fixture its own config and environment.
    if std::env::var("FLYHUB_MOCK_GUI").as_deref() != Ok("isolated") {
        let d = std::env::temp_dir().join(format!(
            "fh-ui-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&d).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "gyro_smoke::gyro_layout_and_close",
                "--nocapture",
            ])
            .env("FLYHUB_MOCK_GUI", "isolated")
            .env_remove("FLYHUB_NATIVE")
            .env("FLYHUB_SETTINGS", d.join("system.json"))
            .env("APPDATA", &d)
            .env("XDG_CONFIG_HOME", &d)
            .env("FLYHUB_RUNTIME", &d)
            .spawn()
            .unwrap();
        let started = Instant::now();
        loop {
            if let Some(s) = child.try_wait().unwrap() {
                assert!(s.success());
                break;
            }
            if started.elapsed() > Duration::from_secs(12) {
                let _ = child.kill();
                panic!("GUI test timeout")
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_dir_all(&d).unwrap();
        return;
    }
    let ctx = egui::Context::default();
    let (done, rx) = std::sync::mpsc::channel();
    let mut app = App::new(done);
    app.page = Page::Gyro;
    app.pad_online = true;
    app.profiles_loaded = true;
    app.active_slot = Some(0);
    app.profiles =
        vec![Profile::from_blob(0, vec![0; flyhub_core::proto::profile::BLOB_LEN]).unwrap()];
    for frame in 0..100 {
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1260.0, 900.0),
        ));
        for i in 0..16 {
            raw.events.push(egui::Event::PointerMoved(egui::pos2(
                (frame * 10 + i) as f32,
                460.0,
            )));
        }
        let output = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| views::gyro(ui, &mut app));
        });
        assert!(!output.shapes.is_empty());
    }
    assert!(app.busy.is_empty());
    assert!(app.native_gyro_mgr.start_with(flyhub_core::native::NativeGyroConfig{mouse:false,dsu:false,..Default::default()}).is_err());
    eframe::App::on_exit(&mut app, None);
    for _ in 0..2 {
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }
}
