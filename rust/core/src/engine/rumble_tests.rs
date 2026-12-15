//! Pure core/transport tests. No USB, socket, systemd or game required.
use super::*;
fn config() -> TriggerSettings {
    TriggerSettings {
        enabled: true,
        auto: true,
        only_pressed: true,
        adaptive: false,
        click_at: 0,
        trig_min_ms: 250,
        trig_duty: 100,
        auto_strength: 1.6,
        trig_max: 200,
        ..Default::default()
    }
}
fn state(g: u8, pos: u8, s: TriggerSettings) -> Arc<Shared> {
    let sh = Shared::new(s);
    sh.levels.lock().unwrap().set(g, g);
    *sh.pos.lock().unwrap() = [pos; 2];
    sh
}
fn ms(t: Instant, n: u64) -> Instant {
    t + Duration::from_millis(n)
}
#[test]
fn weak_response_stays_monotone_and_grips_are_not_boosted() {
    let t = Instant::now();
    for g in 1..=255u8 {
        let steady = |gain: f32, cap: u8| {
            let mut cfg = config();
            cfg.auto_strength = gain;
            cfg.trig_max = cap;
            let sh = state(g, 255, cfg);
            let mut c = Composer::new();
            let peak = c.compose(&sh, t);
            let f = c.compose(&sh, ms(t, 2400));
            assert_eq!([f.grip_l, f.grip_r], [g, g]);
            assert!(peak.trig_l <= cap && f.trig_l > 42 && f.trig_l <= peak.trig_l);
            f.trig_l
        };
        assert!(steady(1.6, 200) > steady(0.4, 200));
        assert!(steady(1.6, 200) > steady(1.6, 70));
    }
}
#[test]
fn zero_hold_expiry_and_stale_are_exact() {
    let sh = state(0, 255, config());
    let t = Instant::now();
    let mut c = Composer::new();
    assert_eq!(c.compose(&sh, t), Frame::default());
    sh.levels.lock().unwrap().set(8, 8);
    assert_eq!(c.compose(&sh, ms(t, 4)).trig_l, 171);
    sh.levels.lock().unwrap().set(0, 0);
    assert_eq!(c.compose(&sh, ms(t, 253)).trig_l, 171);
    assert_eq!(c.compose(&sh, ms(t, 254)), Frame::default());
    sh.settings.lock().unwrap().trig_min_ms = 0;
    sh.levels.lock().unwrap().set(2, 2);
    assert!(c.compose(&sh, ms(t, 260)).trig_l > 0);
    sh.levels.lock().unwrap().set(0, 0);
    assert_eq!(c.compose(&sh, ms(t, 264)), Frame::default());
    sh.settings.lock().unwrap().trig_min_ms = 250;
    {
        let mut l = sh.levels.lock().unwrap();
        l.set(8, 8);
        l.at = Some(t);
    }
    assert!(c.compose(&sh, ms(t, 2990)).trig_l > 0);
    assert_eq!(c.compose(&sh, ms(t, 3001)), Frame::default());
}
#[test]
fn adaptive_scales_depth_and_release_cancels_both_hold_and_detent() {
    let sh = state(
        8,
        255,
        TriggerSettings {
            adaptive: true,
            click_at: 240,
            ..config()
        },
    );
    let t = Instant::now();
    let mut c = Composer::new();
    *sh.pos.lock().unwrap() = [85, 128];
    let f = c.compose(&sh, t);
    assert!(f.trig_l < f.trig_r && f.trig_l > 42);
    *sh.pos.lock().unwrap() = [255, 128];
    let f = c.compose(&sh, ms(t, 4));
    assert_eq!(f.trig_l, 200);
    assert!(f.trig_r > 0);
    *sh.pos.lock().unwrap() = [0, 128];
    let f = c.compose(&sh, ms(t, 8));
    assert_eq!(f.trig_l, 0);
    assert!(f.trig_r > 0);
    sh.levels.lock().unwrap().set(0, 0);
    *sh.pos.lock().unwrap() = [85, 0];
    assert_eq!(c.compose(&sh, ms(t, 12)), Frame::default());
}
#[test]
fn detent_handles_full_byte_range_and_rearm_at_30() {
    for threshold in [30u8, 150, 240, 255] {
        let mut d = Detent::new();
        let hits = (0..=255u8)
            .filter(|p| d.update(0, *p, threshold, true))
            .count();
        assert_eq!(hits, 1);
        assert!(!d.update(0, 255, threshold, true));
        assert!(!d.update(0, 0, threshold, true));
        assert!(d.update(0, 255, threshold, true));
    }
}
#[test]
fn manual_lift_and_accent_disable_respect_zero_floor_and_release() {
    let sh = state(
        0,
        255,
        TriggerSettings {
            auto: false,
            manual_lift: true,
            floor: 4,
            accent_jump: 0,
            ..config()
        },
    );
    let mut c = Composer::new();
    let t = Instant::now();
    assert_eq!(c.compose(&sh, t), Frame::default());
    sh.levels.lock().unwrap().set(2, 2);
    assert_eq!(c.compose(&sh, ms(t, 4)).trig_l, 0);
    sh.settings.lock().unwrap().floor = 1;
    *sh.pos.lock().unwrap() = [0, 255];
    let f = c.compose(&sh, ms(t, 8));
    assert_eq!(f.trig_l, 0);
    assert!((43..100).contains(&f.trig_r));
    assert_eq!(f.grip_l, 2);
}
#[test]
fn duty_uses_link_slots_not_cpu_ticks() {
    let t = Instant::now();
    for pct in [10u8, 20, 50, 80, 100] {
        let mut gate = motor::Duty::default();
        let mut hits = 0;
        for i in 0..100 {
            let input = Frame {
                trig_l: 80,
                ..Default::default()
            };
            let mut f = input;
            gate.apply(&mut f, pct, ms(t, 60 * i));
            if f.trig_l > 0 {
                hits += 1;
            }
            let mut again = input;
            gate.apply(&mut again, pct, ms(t, 60 * i + 59));
            assert_eq!(again, f);
        }
        assert_eq!(hits, pct);
    }
}
#[test]
fn resend_obligation_survives_gap_and_200_has_no_bypass() {
    let mut link = Transport::new(|_: &[u8]| Ok(()));
    let sh = state(0, 255, config());
    let f = Frame {
        trig_l: 200,
        ..Default::default()
    };
    assert!(link.write(&sh, f, false));
    let t = link.attempted.unwrap();
    assert!(link.observe(50));
    assert!(!link.observe(50));
    for n in [2, 6, 16, 59] {
        assert!(link.due(f, &config(), ms(t, n)).is_none());
    }
    assert_eq!(link.due(f, &config(), ms(t, 60)), Some(f));
    assert!(link.due(Frame::default(), &config(), ms(t, 59)).is_none());
}
#[test]
fn failed_write_does_not_replace_last_success_and_stock_clears_grips_too() {
    let mut k = 0;
    let mut link = Transport::new(|_: &[u8]| {
        k += 1;
        if k == 2 {
            Err("test".to_string())
        } else {
            Ok(())
        }
    });
    let sh = state(8, 0, config());
    assert!(link.write(
        &sh,
        Frame {
            grip_l: 8,
            ..Default::default()
        },
        false
    ));
    assert_eq!(link.clear_attempts, 3);
    assert!(!link.write(&sh, Frame::default(), true));
    let stats = sh.snapshot();
    assert_eq!(stats.last_frame, [8, 0, 0, 0]);
    assert_eq!(stats.write_errors, 1);
    assert_eq!(stats.frames, 1);
    assert!(stats.write_error.is_some());
    assert!(link.write(&sh, Frame::default(), true));
    assert_eq!(link.clear_attempts, 0);
    assert!(sh.snapshot().write_error.is_none());
}
#[test]
fn factory_boot_and_shutdown_do_not_write() {
    let sh = state(
        8,
        255,
        TriggerSettings {
            enabled: false,
            ..config()
        },
    );
    let stop = Arc::new(AtomicBool::new(false));
    let exit = stop.clone();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        exit.store(true, Ordering::Relaxed);
    });
    writer_loop(sh, stop, |_| panic!("factory must be silent"));
    thread.join().unwrap();
}
#[test]
fn old_json_decodes_and_new_stats_wire_contains_no_instants() {
    let cfg: TriggerSettings = serde_json::from_str(r#"{"enabled":true,"auto":true}"#).unwrap();
    assert!(!cfg.manual_lift);
    let st: Stats = serde_json::from_str(r#"{"frames":8}"#).unwrap();
    assert_eq!(st.rumble_api, 0);
    let sh = state(2, 255, cfg);
    let encoded = serde_json::to_string(&sh.snapshot()).unwrap();
    assert!(!encoded.contains("writer_at"));
    let st: Stats = serde_json::from_str(&encoded).unwrap();
    assert_eq!(st.game, [2, 2]);
    assert_eq!(st.rumble_api, 2);
    assert!(st.write_age_ms.is_none());
}

#[test]
fn short_input_is_visible_but_not_replayed_from_telemetry() {
    let sh = state(8, 255, config());
    sh.levels.lock().unwrap().set(0, 0);
    let st = sh.snapshot();
    assert_eq!(st.game, [0, 0]);
    assert_eq!(st.game_nonzero, [8, 8]);
    assert_eq!(
        Composer::new().compose(&sh, Instant::now()),
        Frame::default()
    );
}
#[test]
fn stale_input_does_not_drive_grips_in_audio_and_test_paths() {
    let sh = state(
        255,
        255,
        TriggerSettings {
            audio: true,
            ..config()
        },
    );
    let now = Instant::now();
    sh.levels.lock().unwrap().at = Some(now - Duration::from_secs(4));
    *sh.audio.lock().unwrap() = (8, 8, now);
    let f = Composer::new().compose(&sh, now);
    assert_eq!([f.grip_l, f.grip_r], [0, 0]);
    assert_eq!(f.trig_l, 171);
    *sh.test.lock().unwrap() = Some((ms(now, 500), 2, false));
    let f = Composer::new().compose(&sh, now);
    assert_eq!([f.grip_l, f.grip_r], [0, 0]);
    assert_eq!(f.trig_l, 133);
}
