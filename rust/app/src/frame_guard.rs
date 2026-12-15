//! Reporting only. Never call egui, HID, systemctl, or a stack unwinder here.
use flyhub_core::native::NativeGyroManager;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::*},
    Arc,
};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    tick: AtomicU64,
    phase: AtomicU8,
    focus: AtomicBool,
    quit: AtomicBool,
}
pub struct Watch(Arc<State>, async_channel::Sender<String>);
fn stale(phase: u8, focused: bool, age: Duration) -> bool {
    // Hyprland ANR fires after 5 missed 1.5 s pings; log/stop before it.
    (phase != 0 && age >= Duration::from_secs(4))
        || (phase == 0 && focused && age >= Duration::from_secs(7))
}
impl Watch {
    pub fn new(gyro: NativeGyroManager) -> Self {
        let state = Arc::new(State::default());
        let w = state.clone();
        let (notes,rx)=async_channel::bounded::<String>(64);
        let trace=std::env::var("FLYHUB_WATCH_TRACE").as_deref()==Ok("1");
        let launch=thread::Builder::new().name("frame-watch".into()).spawn(move||{
            let mut last=0;
            let mut progress=Instant::now();
            let mut report=progress;
            let mut warned=false;
            let mut quiet=false;
            let mut gap=Duration::ZERO;
            let mut sample=progress;
            let mut last_focus=false;
            loop {
                thread::sleep(Duration::from_millis(250));
                let delay=sample.elapsed(); sample=Instant::now();
                let at=w.tick.load(Acquire);
                if at!=last{
                    if quiet {super::life(&format!("frame activity resumed tick={at} gap_ms={}",progress.elapsed().as_millis()));}
                    quiet=false;
                    progress=Instant::now();
                    last=at;
                    if warned{super::life("UI resumed"); warned=false}
                }
                let phase=w.phase.load(Acquire);
                let focused=w.focus.load(Acquire);
                let age=progress.elapsed();
                gap=gap.max(age);
                if !warned && stale(phase,focused,age){
                    warned=true;
                    let active=gyro.running();
                    gyro.stop(); // just a CAS; cancellation precedes all logging
                    let threads: Vec<String> = std::fs::read_dir("/proc/self/task").ok().into_iter().flatten().flatten().filter_map(|e| {
                        let p = e.path();
                        let tid = e.file_name().to_string_lossy().into_owned();
                        let comm = std::fs::read_to_string(p.join("comm")).unwrap_or_default();
                        let wchan = std::fs::read_to_string(p.join("wchan")).unwrap_or_default();
                        Some(format!("{tid}:{}:{}", comm.trim(), wchan.trim()))
                    }).collect();
                    super::life(&format!("UI stale age_ms={} tick={at} phase={phase} focused={focused} gyro={active} threads=[{}]",age.as_millis(), threads.join(" ")));
                }
                // Outside update() a quiet renderer is not proof of a stalled
                // Wayland dispatch loop. Observe only, including hidden windows.
                if !quiet && age>=Duration::from_secs(2) && trace {
                    quiet=true;
                    let wait=std::fs::read_to_string(format!("/proc/self/task/{}/wchan",std::process::id())).unwrap_or_default();
                    super::life(&format!("frame gap (not ANR) age_ms={} tick={at} phase={phase} focused={focused} main_wait={}",age.as_millis(),wait.trim()));
                }
                if trace && (delay>=Duration::from_secs(1) || focused!=last_focus) {
                    super::life(&format!("watch sample_ms={} tick={at} phase={phase} focused={focused}",delay.as_millis()));
                }
                last_focus=focused;
                for _ in 0..64 {
                    let Ok(line)=rx.try_recv() else{break};
                    super::life(&line);
                }
                if w.quit.load(Acquire){break}
                if report.elapsed()>=Duration::from_secs(if trace{1}else{60}){
                    super::life(&format!("watch tick={at} age_ms={} phase={phase} focused={focused} gyro={} max_quiet_ms={}",age.as_millis(),gyro.running(),gap.as_millis()));
                    gap=Duration::ZERO;
                    report=Instant::now();
                }
            }
        });
        if let Err(e) = launch {
            super::life(&format!("cannot start watchdog: {e}"))
        }
        Self(state,notes)
    }
    pub fn note(&self, line:String) {
        let when=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
        let _=self.1.try_send(format!("event_ms={when} {line}"));
    }
    pub fn stage(&self, n: u8) {
        self.0.phase.store(n, Release);
        self.0.tick.fetch_add(1, Release);
    }
    pub fn focus(&self, v: bool) {
        self.0.focus.store(v, Release);
    }
    pub fn stop(&self) {
        self.0.quit.store(true, Release);
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.stop();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_is_not_stuck() {
        assert!(!stale(0, false, Duration::from_secs(600)));
        assert!(!stale(0, true, Duration::from_secs(5)));
        assert!(stale(0, true, Duration::from_secs(10)));
        assert!(stale(3, false, Duration::from_secs(5)));
    }
}
