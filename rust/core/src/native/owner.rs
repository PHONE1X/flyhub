//! Same binary, different process. No PID polling; the parent owns the only
//! write end of the pipe. A dead GUI cannot keep a cooperative helper alive.
use super::{lease, NativeGyroConfig as Cfg, NativeStatus as Status};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, AtomicU8, Ordering::*},
    mpsc::{sync_channel, RecvTimeoutError},
    Arc, Mutex, TryLockError,
};
use std::thread::{self, Builder};
use std::time::{Duration, Instant};

type R<T> = Result<T, String>;
const IDLE: u8 = 0;
const LIVE: u8 = 1;
const STOP: u8 = 2;
const BEAT: Duration = Duration::from_millis(250);
const LEASE: Duration = Duration::from_secs(4);
const SILENCE: Duration = Duration::from_secs(15);
const GRACE: Duration = Duration::from_secs(13);
const MAX_LINE: u64 = 8192;

#[derive(Clone, Default)]
pub struct NativeGyroManager {
    state: Arc<AtomicU8>,
    config: Arc<Mutex<Cfg>>,
    status: Arc<Mutex<Status>>,
}

// UI does not wait on any worker. A transient missed status snapshot never
// hides Stop. Caller retries a missed configuration on the next frame.
fn try_snapshot<T>(m: &Mutex<T>) -> Option<std::sync::MutexGuard<'_, T>> {
    match m.try_lock() {
        Ok(g) => Some(g),
        Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}
impl NativeGyroManager {
    pub fn running(&self) -> bool {
        self.state.load(Acquire) != IDLE
    }
    pub fn stopping(&self) -> bool {
        self.state.load(Acquire) == STOP
    }
    pub fn status(&self) -> Status {
        let mut st = try_snapshot(&self.status)
            .map(|s| s.clone())
            .unwrap_or_default();
        st.running = self.running();
        if self.stopping() {
            st.text = "Остановка и восстановление…".into();
        }
        st
    }
    pub fn update_config(&self, cfg: Cfg) -> bool {
        if let Some(mut slot) = try_snapshot(&self.config) {
            *slot = cfg;
            true
        } else {
            false
        }
    }
    pub fn start_with(&self, cfg: Cfg) -> R<()> {
        if !cfg.mouse && !cfg.dsu {
            return Err("Выбери DSU или мышь".into());
        }
        self.launch(Some(cfg))
    }
    pub fn start(&self) -> R<()> {
        self.launch(None)
    }
    fn launch(&self, cfg: Option<Cfg>) -> R<()> {
        if std::env::var("FLYHUB_NATIVE").as_deref() == Ok("0") {
            return Err("Нативный гироскоп отключён (FLYHUB_NATIVE=0)".into());
        }
        let mut st = try_snapshot(&self.status).ok_or("status busy")?;
        let mut config = try_snapshot(&self.config).ok_or("config busy")?;
        self.state
            .compare_exchange(IDLE, LIVE, AcqRel, Acquire)
            .map_err(|_| "already running or stopping")?;
        if let Some(cfg) = cfg {
            *config = cfg
        }
        drop(config);
        *st = Status {
            running: true,
            text: "Запуск…".into(),
            ..Default::default()
        };
        drop(st);
        let me = self.clone();
        let launch = Builder::new()
            .name("gyro-supervisor".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| me.supervise())
                    .unwrap_or_else(|_| Err("gyro supervisor panic".into()));
                let mut s = me.status.lock().unwrap_or_else(|e| e.into_inner());
                *s = Status {
                    text: if result.is_ok() {
                        "Остановлен"
                    } else {
                        "Ошибка"
                    }
                    .into(),
                    error: result.err(),
                    ..Default::default()
                };
                drop(s);
                me.state.store(IDLE, Release);
            });
        if let Err(e) = launch {
            self.state.store(IDLE, Release);
            return Err(format!("gyro supervisor: {e}"));
        }
        Ok(())
    }
    pub fn stop(&self) {
        let _ = self.state.compare_exchange(LIVE, STOP, AcqRel, Acquire);
    }
    fn supervise(&self) -> R<()> {
        if self.stopping() {
            return Ok(());
        }
        let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .arg("--gyro-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("gyro child: {e}"))?;
        let mut pipe = child.stdin.take().ok_or("no gyro stdin")?;
        let out = child.stdout.take().ok_or("no gyro stdout")?;
        let (tx, rx) = sync_channel::<Status>(4);
        let end = Arc::new(AtomicBool::new(false));
        struct Close(Arc<AtomicBool>);
        impl Drop for Close {
            fn drop(&mut self) {
                self.0.store(true, Release);
            }
        }
        let _close = Close(end.clone());
        let manager = self.clone();
        let read = Builder::new().name("gyro-rx".into()).spawn(move || {
            let mut output = BufReader::new(out);
            while let Some(st) = read_line::<Status>(&mut output) {
                if tx.send(st).is_err() {
                    break;
                }
            }
        });
        if read.is_err() {
            drop(pipe);
            let _ = child.wait();
            return Err("cannot read gyro child".into());
        }
        let write = Builder::new().name("gyro-tx".into()).spawn(move || {
            while !end.load(Acquire) && manager.state.load(Acquire) == LIVE {
                let cfg = manager
                    .config
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if !send(&mut pipe, &cfg) {
                    break;
                }
                // Limit Stop -> EOF delay to one short slice.
                for _ in 0..10 {
                    if end.load(Acquire) || manager.state.load(Acquire) != LIVE {
                        return;
                    }
                    thread::sleep(BEAT / 10);
                }
            }
        });
        if write.is_err() {
            let _ = child.wait();
            return Err("cannot write gyro child".into());
        }
        let mut last = Instant::now();
        let mut stop_at = None;
        let mut failure = None;
        let mut forced = false;
        loop {
            while let Ok(s) = rx.try_recv() {
                last = Instant::now();
                if !s.running {
                    failure = s.error.clone()
                }
                *self.status.lock().unwrap_or_else(|e| e.into_inner()) = s;
            }
            if let Some(exit) = child.try_wait().map_err(|e| e.to_string())? {
                // Pick up final diagnostic even when exit won the race.
                while let Ok(s) = rx.recv_timeout(Duration::from_millis(100)) {
                    if !s.running {
                        failure = s.error;
                    }
                }
                if !exit.success() || forced {
                    let why = failure.unwrap_or_else(|| format!("gyro child: {exit}"));
                    if lease::pending()? {
                        return match timed_recovery() {
                            Ok(()) => Err(format!("{why}; recovery retried")),
                            Err(e) => Err(format!("{why}; recovery pending: {e}")),
                        };
                    }
                    return Err(why);
                }
                return failure.map_or(Ok(()), Err);
            }
            if last.elapsed() > SILENCE && !self.stopping() {
                failure = Some("gyro child stopped reporting".into());
                self.stop();
            }
            if self.stopping() && stop_at.get_or_insert_with(Instant::now).elapsed() >= GRACE {
                if forced {
                    if stop_at.unwrap().elapsed() > GRACE + Duration::from_secs(3) {
                        return Err(
                            "gyro child still blocked after kill; check marker and owner".into(),
                        );
                    }
                } else {
                    forced = true;
                    let _ = child.kill();
                }
            }
            thread::sleep(Duration::from_millis(40))
        }
    }
}

fn timed_recovery() -> R<()> {
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .arg("--gyro-recover")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            return if s.success() {
                Ok(())
            } else {
                Err(format!("recovery: {s}"))
            };
        }
        if start.elapsed() > GRACE {
            let _ = child.kill();
            let _ = Builder::new().spawn(move || child.wait());
            return Err("timeout recovery".into());
        }
        thread::sleep(Duration::from_millis(50))
    }
}
fn read_line<T: serde::de::DeserializeOwned>(r: &mut impl BufRead) -> Option<T> {
    let mut b = String::new();
    r.take(MAX_LINE).read_line(&mut b).ok()?;
    if !b.ends_with('\n') {
        return None;
    }
    serde_json::from_str(&b).ok()
}
fn send(w: &mut impl Write, s: &impl serde::Serialize) -> bool {
    serde_json::to_writer(&mut *w, s).is_ok() && w.write_all(b"\n").and_then(|_| w.flush()).is_ok()
}

/// The child receives only bounded JSON lines. No stdin for systemctl or
/// recovery subprocesses. No callback from an async signal handler.
pub fn worker() -> R<()> {
    if std::env::var("FLYHUB_NATIVE").as_deref() == Ok("0") {
        return Err("native disabled (FLYHUB_NATIVE=0)".into());
    }
    run_child(lease::own)
}
type Worker = fn(Arc<Mutex<Cfg>>, Arc<Mutex<Status>>, Arc<AtomicBool>) -> R<()>;
fn run_child(own: Worker) -> R<()> {
    let (tx, rx) = sync_channel::<Cfg>(2);
    Builder::new()
        .name("gyro-lease".into())
        .spawn(move || {
            let mut r = std::io::stdin().lock();
            while let Some(c) = read_line::<Cfg>(&mut r) {
                if tx.send(c).is_err() {
                    break;
                }
            }
        })
        .map_err(|e| e.to_string())?;
    let cfg = rx
        .recv_timeout(LEASE)
        .map_err(|_| "missing initial config")?;
    if !cfg.mouse && !cfg.dsu {
        return Err("no outputs".into());
    }
    let cfg = Arc::new(Mutex::new(cfg));
    let st = Arc::new(Mutex::new(Status {
        running: true,
        text: "Запуск…".into(),
        ..Default::default()
    }));
    let cancel = Arc::new(AtomicBool::new(false));
    let (done, result) = sync_channel(1);
    let args = (cfg.clone(), st.clone(), cancel.clone());
    Builder::new()
        .name("native-gyro".into())
        .spawn(move || {
            let r = std::panic::catch_unwind(|| own(args.0, args.1, args.2))
                .unwrap_or_else(|_| Err("native worker panic".into()));
            let _ = done.send(r);
        })
        .map_err(|e| e.to_string())?;
    let mut last = Instant::now();
    let mut last_progress = Instant::now();
    let mut last_pulse = 0;
    let mut expiry = None;
    let mut output = std::io::stdout();
    let mut report = Instant::now();
    loop {
        match result.try_recv() {
            Ok(r) => {
                let _ = send(
                    &mut output,
                    &Status {
                        error: r.as_ref().err().cloned(),
                        ..Default::default()
                    },
                );
                return r;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => return Err("worker lost".into()),
            _ => (),
        }
        if cancel.load(Acquire) {
            if expiry.get_or_insert_with(Instant::now).elapsed() >= GRACE {
                // Kernel/driver may be stuck. Only this process is expendable.
                // Durable intent survives. Parent/ExecStopPost can retry.
                std::process::exit(75)
            }
            thread::sleep(Duration::from_millis(30));
            continue;
        }
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(c) => {
                last = Instant::now();
                if !c.mouse && !c.dsu {
                    cancel.store(true, Release)
                }
                *cfg.lock().unwrap_or_else(|e| e.into_inner()) = c;
            }
            Err(RecvTimeoutError::Timeout) if last.elapsed() < LEASE => (),
            _ => cancel.store(true, Release),
        }
        if report.elapsed() >= Duration::from_millis(150) {
            let snapshot = st.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if snapshot.pulse != last_pulse {
                last_progress = Instant::now();
                last_pulse = snapshot.pulse;
            } else if last_progress.elapsed() >= SILENCE {
                cancel.store(true, Release)
            }
            if !send(&mut output, &snapshot) {
                cancel.store(true, Release)
            }
            report = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pipe_eof_and_lease_timeout_stop_a_real_child() {
        // This subprocess re-enters only this test and never opens hardware.
        if std::env::var("FH_MOCK_LEASE").as_deref() == Ok("child") {
            run_child(|_, _, cancel| {
                let now = Instant::now();
                while !cancel.load(Acquire) {
                    assert!(now.elapsed() < Duration::from_secs(7));
                    thread::sleep(Duration::from_millis(10));
                }
                Ok(())
            })
            .unwrap();
            return;
        }
        for stale in [false, true] {
            let mut c = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "native::owner::tests::pipe_eof_and_lease_timeout_stop_a_real_child",
                    "--nocapture",
                ])
                .env("FH_MOCK_LEASE", "child")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            let start = Instant::now();
            let mut pipe = c.stdin.take().unwrap();
            assert!(send(&mut pipe, &Cfg::default()));
            if !stale {
                drop(pipe)
            }
            loop {
                if let Some(code) = c.try_wait().unwrap() {
                    assert!(code.success());
                    break;
                }
                if start.elapsed() > Duration::from_secs(7) {
                    let _ = c.kill();
                    panic!("lost lease")
                }
                thread::sleep(Duration::from_millis(25));
            }
            if stale {
                assert!(start.elapsed() >= LEASE)
            } else {
                assert!(start.elapsed() < Duration::from_secs(3))
            }
        }
    }
    #[test]
    fn stop_no_worker_locks() {
        let m = NativeGyroManager::default();
        m.state.store(LIVE, Release);
        let _s = m.status.lock().unwrap();
        let _c = m.config.lock().unwrap();
        assert!(m.status().running);
        assert!(!m.update_config(Cfg::default()));
        m.stop();
        m.stop();
        assert!(m.stopping() && m.status().running);
        assert!(m.start_with(Cfg::default()).is_err());
    }
    #[test]
    fn malformed_or_oversized_is_eof() {
        let mut bad = &b"{\n"[..];
        assert!(read_line::<Cfg>(&mut bad).is_none());
        let mut msg = vec![];
        assert!(send(&mut msg, &Cfg::default()));
        assert!(read_line::<Cfg>(&mut msg.as_slice()).is_some());
        let text = format!("{}{{}}\n", " ".repeat(MAX_LINE as usize));
        assert!(read_line::<Cfg>(&mut text.as_bytes()).is_none());
    }
}
