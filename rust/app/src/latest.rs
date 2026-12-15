//! Single consumer; a bounded batch in flight and one latest value per
//! static key in the UI. No dropped final value when the channel fills.
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{
    mpsc::{sync_channel, Sender, SyncSender, TrySendError},
    Arc, OnceLock,
};

type Batch<T> = BTreeMap<&'static str, T>;
pub struct Latest<T: Send + Sync + 'static> {
    tx: Option<SyncSender<Batch<T>>>,
    pending: RefCell<Batch<T>>,
    tail: Arc<OnceLock<Batch<T>>>,
}
impl<T: Send + Sync + 'static> Latest<T> {
    pub fn spawn(
        name: &str,
        done: Sender<()>,
        mut apply: impl FnMut(&'static str, &T) + Send + 'static,
    ) -> Self {
        let (tx, rx) = sync_channel::<Batch<T>>(1);
        let tail = Arc::new(OnceLock::<Batch<T>>::new());
        let final_batch = tail.clone();
        let launch = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                for batch in rx {
                    for (key, t) in batch {
                        apply(key, &t)
                    }
                }
                if let Some(batch) = final_batch.get() {
                    for (key, t) in batch {
                        apply(key, t)
                    }
                }
                let _ = done.send(());
            });
        if let Err(e) = launch {
            super::life(&format!("cannot start {name}: {e}"))
        }
        Self {
            tx: Some(tx),
            pending: RefCell::new(BTreeMap::new()),
            tail,
        }
    }
    pub fn put(&self, key: &'static str, t: T) -> bool {
        self.pending.borrow_mut().insert(key, t);
        self.flush()
    }
    pub fn flush(&self) -> bool {
        let Some(tx) = &self.tx else { return false };
        let batch = self.pending.take();
        if batch.is_empty() {
            return true;
        }
        match tx.try_send(batch) {
            Ok(()) => true,
            Err(TrySendError::Full(b)) => {
                self.pending.replace(b);
                true
            }
            Err(TrySendError::Disconnected(_)) => false,
        }
    }
    pub fn close(&mut self) {
        if self.tx.is_some() {
            let _ = self.tail.set(self.pending.take());
            self.tx.take();
        }
    }
}
impl<T: Send + Sync + 'static> Drop for Latest<T> {
    fn drop(&mut self) {
        self.close()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_value_survives_full_queue_on_close() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (go, gate) = sync_channel(1);
        let seen = Arc::new(std::sync::Mutex::new(vec![]));
        let values = seen.clone();
        let mut writer = Latest::spawn("test", tx, move |_, n: &usize| {
            if *n == 0 {
                gate.recv().unwrap()
            }
            values.lock().unwrap().push(*n)
        });
        for i in 0..100 {
            assert!(writer.put("config", i))
        }
        writer.close();
        go.send(()).unwrap();
        rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert_eq!(seen.lock().unwrap().last(), Some(&99));
    }
}
