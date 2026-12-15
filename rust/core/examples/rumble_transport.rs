//! Actual writer loop, synthetic input, capture send() without opening a device.
//! Run unchanged against the old and new engine. Timing is scheduler-dependent.
use flyhub_core::engine::{writer_loop, Shared};
use flyhub_core::proto::triggers::TriggerSettings;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
fn main() {
    println!("pattern,g,time_us,gap_us,gripL,gripR,LT,RT,hex_prefix_with_sum");
    for &(pattern, g, hold) in &[
        ("tap", 8, 20u64),
        ("steady", 2, 550),
        ("steady", 8, 1250),
        ("steady", 51, 550),
        ("cap", 255, 450),
    ] {
        let shared = Shared::new(TriggerSettings {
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
        });
        *shared.pos.lock().unwrap() = [255; 2];
        let stop = Arc::new(AtomicBool::new(false));
        let copy = shared.clone();
        let end = stop.clone();
        let ctl = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            let started = Instant::now();
            while started.elapsed() < Duration::from_millis(hold) {
                copy.levels.lock().unwrap().set(g, g);
                copy.event_seq.fetch_add(1, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(10));
            }
            copy.levels.lock().unwrap().set(0, 0);
            copy.event_seq.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(350));
            end.store(true, Ordering::Relaxed);
        });
        let mut last = None;
        let t = Instant::now();
        writer_loop(shared, stop, |bytes| {
            let now = Instant::now();
            assert_eq!(bytes.len(), 33);
            assert_eq!(&bytes[..5], &[0, 0x5a, 0xa5, 0x12, 6]);
            assert_eq!(
                bytes[9],
                bytes[3..9].iter().fold(0u8, |a, b| a.wrapping_add(*b))
            );
            let gap = last
                .replace(now)
                .map_or(0, |t| now.saturating_duration_since(t).as_micros());
            let hex = bytes[..10]
                .iter()
                .map(|x| format!("{x:02X}"))
                .collect::<Vec<_>>()
                .join(" ");
            println!(
                "{pattern},{g},{},{gap},{},{},{},{},{hex}",
                now.duration_since(t).as_micros(),
                bytes[5],
                bytes[6],
                bytes[7],
                bytes[8]
            );
            Ok(())
        });
        ctl.join().unwrap();
    }
}
