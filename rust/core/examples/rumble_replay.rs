//! Identical harness for 119c4f8 and this revision. No HID, daemon or real-time waits.
use flyhub_core::engine::{Composer, Shared};
use flyhub_core::proto::triggers::TriggerSettings;
use std::time::{Duration, Instant};
fn main() {
    println!("pattern,g,position,strength,cap,adaptive,L4,R4,L60,R60,L120,R120,L240,R240,L300,R300,L2400,R2400,peakL,peakR,steadyMinL,steadyMaxL");
    for &(k, cap) in &[
        (0.4f32, 70u8),
        (0.4, 200),
        (1.6, 70),
        (1.0, 130),
        (1.6, 200),
    ] {
        for &(pos, adaptive) in &[
            (255, false),
            (0, false),
            (0, true),
            (6, true),
            (85, true),
            (128, true),
            (170, true),
            (255, true),
        ] {
            for g in [0u8, 1, 2, 3, 4, 5, 6, 7, 8, 10, 16, 51, 180, 255] {
                for pattern in ["both", "left", "20ms"] {
                    let config = TriggerSettings {
                        enabled: true,
                        auto: true,
                        only_pressed: true,
                        adaptive,
                        click_at: 0,
                        trig_min_ms: 250,
                        trig_duty: 100,
                        auto_strength: k,
                        trig_max: cap,
                        ..Default::default()
                    };
                    let shared = Shared::new(config);
                    let mut c = Composer::new();
                    *shared.pos.lock().unwrap() = [pos; 2];
                    let t = Instant::now();
                    let _ = c.compose(&shared, t);
                    let mut pl = 0;
                    let mut pr = 0;
                    let mut low = 255;
                    let mut high = 0;
                    print!("{pattern},{g},{pos},{k},{cap},{adaptive}");
                    for ms in (4..=2400).step_by(4) {
                        let now = t + Duration::from_millis(ms);
                        let a = if pattern == "20ms" && ms > 20 { 0 } else { g };
                        let b = if pattern == "left" { 0 } else { a };
                        {
                            let mut l = shared.levels.lock().unwrap();
                            l.set(a, b);
                            l.at = Some(now);
                        }
                        let f = c.compose(&shared, now);
                        if [4, 60, 120, 240, 300, 2400].contains(&ms) {
                            print!(",{},{}", f.trig_l, f.trig_r);
                        }
                        if ms <= 600 {
                            pl = pl.max(f.trig_l);
                            pr = pr.max(f.trig_r);
                        }
                        if ms > 2100 {
                            low = low.min(f.trig_l);
                            high = high.max(f.trig_l);
                        }
                    }
                    println!(",{pl},{pr},{low},{high}");
                }
            }
        }
    }
}
