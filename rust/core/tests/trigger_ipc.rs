//! No controller, privileges, system daemon or live user config required.
#![cfg(unix)]
use flyhub_core::engine::daemon::{self, Request};
use flyhub_core::proto::triggers::TriggerSettings;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;

fn run(with_listener: bool) {
    // Each integration-test executable has its own process environment.
    let d = std::env::temp_dir().join(format!(
        "fh-ipc-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&d).unwrap();
    std::env::set_var("XDG_CONFIG_HOME", &d);
    std::env::set_var("FLYHUB_RUNTIME", &d);
    std::env::set_var("FLYHUB_SETTINGS", d.join("system.json"));
    if !with_listener {
        for v in [true, false, true] {
            let t = TriggerSettings {
                enabled: true,
                auto: true,
                only_pressed: v,
                ..Default::default()
            };
            assert!(daemon::apply_settings(t, true).is_err());
            let local = daemon::try_load_user().unwrap();
            assert!(local.enabled && local.auto && local.only_pressed == v);
        }
        std::fs::remove_file(daemon::user_settings_path()).unwrap();
        std::fs::remove_dir(d.join("flyhub")).unwrap();
        std::fs::remove_dir(d).unwrap();
        return;
    }
    let socket = UnixListener::bind(daemon::socket_path()).unwrap();
    let server = std::thread::spawn(move || {
        let (mut peer, _) = socket.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&peer).read_line(&mut line).unwrap();
        match serde_json::from_str::<Request>(&line).unwrap() {
            Request::Settings { settings, enabled } => {
                assert!(enabled && settings.auto && settings.only_pressed)
            }
            _ => panic!("expected a settings request"),
        }
        let local = daemon::try_load_user().unwrap();
        assert!(local.auto && local.only_pressed && local.enabled);
        peer.write_all(b"{\"type\":\"ok\",\"message\":\"ack\"}\n")
            .unwrap();
    });
    let mut t = TriggerSettings {
        enabled: true,
        auto: true,
        only_pressed: true,
        ..Default::default()
    };
    daemon::apply_settings(t.clone(), true).unwrap();
    server.join().unwrap();
    t.only_pressed = false;
    assert!(daemon::apply_settings(t, true).is_err());
    assert!(!daemon::try_load_user().unwrap().only_pressed);
    std::fs::remove_file(daemon::user_settings_path()).unwrap();
    std::fs::remove_file(daemon::socket_path()).unwrap();
    std::fs::remove_dir(d.join("flyhub")).unwrap();
    std::fs::remove_dir(d).unwrap();
}

static ISOLATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[test]
fn offline_does_not_drop_preferences() {
    let _guard = ISOLATE.lock().unwrap();
    run(false);
}

#[test]
#[ignore = "requires permission to bind a private AF_UNIX listener"]
fn gui_round_trip_and_offline_save() {
    let _guard = ISOLATE.lock().unwrap();
    run(true);
}
