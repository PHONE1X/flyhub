//! Dedicated single-key mailbox: mode writes never wait for another egui frame.
//! Exactly one in flight + newest waiting snapshot. DiskWrite keeps Latest<T>.
use async_channel::{bounded, Receiver, Sender};
use flyhub_core::engine::daemon::{self, TriggerStats};
use flyhub_core::proto::triggers::TriggerSettings as Settings;
use std::time::{Duration, Instant};

pub fn mode(s: &Settings) -> usize {
    if !s.enabled {
        3
    } else if !s.auto {
        2
    } else if s.only_pressed {
        1
    } else {
        0
    }
}

pub fn select(s: &mut Settings, key: usize) {
    (s.enabled, s.auto, s.only_pressed) = match key {
        0 => (true, true, false),
        1 => (true, true, true),
        2 => (true, false, false),
        3 => (false, false, false),
        _ => return,
    };
}

type Revision = u64;
struct Job {
    id: Revision,
    cfg: Settings,
    at: Instant,
}
struct Receipt {
    id: Revision,
    result: Result<(), String>,
    at: Instant,
}

pub struct Writer {
    tx: Sender<Job>,
    receipts: Receiver<Receipt>,
    pub id: Revision,
    pub waiting: Option<Instant>,
    pub ack: Option<Instant>,
    pub error: Option<String>,
}

impl Writer {
    pub fn spawn(done: std::sync::mpsc::Sender<()>, initial: Option<String>) -> Self {
        Self::with(done, initial, |s| {
            daemon::apply_settings(s.clone(), s.enabled)
        })
    }
    fn with(
        done: std::sync::mpsc::Sender<()>,
        initial: Option<String>,
        mut apply: impl FnMut(&Settings) -> Result<(), String> + Send + 'static,
    ) -> Self {
        let (tx, rx) = bounded::<Job>(1);
        let (result, receipts) = bounded(1);
        let launch = std::thread::Builder::new().name("trigger-writer".into()).spawn(move || {
            let mut last = 0;
            while let Ok(job) = rx.recv_blocking() {
                let s = &job.cfg;
                let id = job.id;
                let at = Instant::now();
                trace(&format!("trig begin rev={id} skipped={} queued_ms={} enabled={} auto={} only_pressed={} adaptive={}",
                    id.saturating_sub(last+1), job.at.elapsed().as_millis(), s.enabled, s.auto, s.only_pressed, s.adaptive));
                let r = apply(s);
                let finish = Instant::now();
                let _ = result.force_send(Receipt { id, at: finish, result:r.clone() });
                trace(&format!("trig end rev={id} ms={} result={r:?}", at.elapsed().as_millis()));
                last=id;
            }
            let _ = done.send(());
        });
        Self {
            tx,
            receipts,
            id: 0,
            waiting: None,
            ack: None,
            error: launch
                .err()
                .map(|e| format!("trigger-writer: {e}"))
                .or(initial),
        }
    }
    pub fn submit(&mut self, cfg: Settings) -> bool {
        self.id += 1;
        let at = Instant::now();
        self.ack = None;
        self.waiting = Some(at);
        self.error = None;
        if self
            .tx
            .force_send(Job {
                id: self.id,
                at,
                cfg,
            })
            .is_err()
        {
            self.failed();
            return false;
        }
        true
    }
    fn failed(&mut self) {
        self.error = Some("trigger-writer stopped".into());
        self.waiting = None;
    }
    fn accept(&mut self, r: Receipt) {
        if self.id != r.id {
            return;
        }
        self.waiting = None;
        match r.result {
            Ok(()) => self.ack = Some(r.at),
            Err(e) => self.error = Some(e),
        }
    }
    pub fn poll(&mut self) {
        if let Ok(r) = self.receipts.try_recv() {
            self.accept(r);
        }
        if self.waiting.is_some() && self.receipts.is_closed() && self.receipts.is_empty() {
            self.failed();
        }
    }
    pub fn close(&self) {
        self.tx.close();
    }

    // Only a poll STARTED after ACK can verify the engine. A polling error
    // produces no confirmation, even when daemon::stats returns local defaults.
    pub fn status(
        &self,
        desired: &Settings,
        dirty: bool,
        observed: Option<&TriggerStats>,
        polled: Instant,
    ) -> Status {
        if dirty {
            return Status::Editing;
        }
        if self.error.is_some() {
            return Status::Error;
        }
        if let Some(sent) = self.waiting {
            return Status::Pending(sent.elapsed() >= Duration::from_secs(3));
        }
        if let Some(ack) = self.ack.filter(|at| polled <= *at) {
            return if ack.elapsed() > Duration::from_secs(4) {
                Status::Offline
            } else {
                Status::Checking
            };
        }
        let Some(st) = observed.filter(|s| s.running && polled.elapsed() < Duration::from_secs(4))
        else {
            return Status::Offline;
        };
        if st.enabled != desired.enabled || st.settings != *desired {
            return Status::Mismatch;
        }
        if self.ack.is_none() {
            Status::Matches
        } else {
            Status::Verified
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Editing,
    Error,
    Pending(bool),
    Checking,
    Offline,
    Mismatch,
    Matches,
    Verified,
}
impl Status {
    pub fn caption(self, ru: bool) -> &'static str {
        let (r, e) = match self {
            Self::Editing => ("Изменения не отправлены", "Editing"),
            Self::Error => ("Ошибка записи", "Write error"),
            Self::Pending(false) => ("Применяю…", "Saving…"),
            Self::Pending(true) => (
                "Долго нет ответа. Запись ещё в работе",
                "Still waiting for the writer",
            ),
            Self::Checking => ("Сверяю с движком…", "Checking engine…"),
            Self::Offline => ("Нет свежего ответа движка", "No fresh engine response"),
            Self::Mismatch => ("Настройки расходятся", "Settings differ"),
            Self::Matches => ("Настройки совпадают с движком", "Matches engine"),
            Self::Verified => (
                "Записано и сверено с движком",
                "Saved and verified with engine",
            ),
        };
        if ru {
            r
        } else {
            e
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    #[test]
    fn held_writer_gets_last_without_ui_or_close() {
        let (done, drained) = channel();
        let (tx, seen) = channel();
        let (go, gate) = channel();
        let mut writer = Writer::with(done, None, move |cfg| {
            tx.send(mode(cfg)).unwrap();
            if mode(cfg) == 0 {
                gate.recv_timeout(Duration::from_secs(3)).unwrap();
                return Err("old".into());
            }
            Ok(())
        });
        let mut s = Settings::default();
        assert!(writer.submit(s.clone()));
        let t = Duration::from_secs(2);
        assert_eq!(seen.recv_timeout(t).unwrap(), 0);
        for k in [3, 2, 1] {
            select(&mut s, k);
            assert!(writer.submit(s.clone()));
        }
        writer.accept(Receipt {
            id: 1,
            at: Instant::now(),
            result: Err("obsolete".into()),
        });
        assert!(writer.waiting.is_some() && writer.error.is_none());
        go.send(()).unwrap();
        assert_eq!(seen.recv_timeout(t).unwrap(), 1);
        writer.close();
        drained.recv_timeout(t).unwrap();
        writer.poll();
        assert!(writer.ack.is_some() && writer.error.is_none());
        let mut st = TriggerStats {
            running: true,
            stats: Default::default(),
            settings: s.clone(),
            enabled: true,
            platform: "test".into(),
        };
        let stale = writer.ack.unwrap() - Duration::from_millis(5);
        assert_eq!(writer.status(&s, false, Some(&st), stale), Status::Checking);
        st.settings.only_pressed = false;
        assert_eq!(
            writer.status(&s, false, Some(&st), Instant::now()),
            Status::Mismatch
        );
        st.settings = s.clone();
        assert_eq!(
            writer.status(&s, false, Some(&st), Instant::now()),
            Status::Verified
        );
        st.running = false;
        assert_eq!(
            writer.status(&s, false, Some(&st), Instant::now()),
            Status::Offline
        );
    }
}

fn trace(line: &str) {
    if !cfg!(test) {
        super::life(line);
    }
}
