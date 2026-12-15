//! The pad service: button edges in, remapped actions out.
//!
//! Buttons come from the same place a game reads them — evdev on Linux, XInput on
//! Windows. That is a deliberate correction to an earlier attempt that read the
//! vendor channel instead: reaching that channel means switching the pad into its
//! raw-data mode, and on Vader 5 firmware that **stops it being a controller**.
//! Measured on this unit: with raw data on, evdev delivers no key events at all
//! and Steam loses the pad until it is unplugged. The notes that suggest
//! otherwise were measured on an Apex 5, where both coexist.
//!
//! Nothing here changes the pad's mode. It only listens.

use crate::input::Edges;
use crate::output::Sink;
use crate::proto::remap::{Action, Button, RemapSettings};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub running: bool,
    pub source: String,
    pub source_ok: bool,
    pub events: u64,
    pub actions: u64,
    pub last_error: Option<String>,
    pub last_action: Option<String>,
    /// Kept for the page: the pad's raw-data mode is never entered, and saying so
    /// is more useful than offering a switch that would break the controller.
    pub raw_data_mode: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Live {
    pub held: Vec<String>,
    pub last_action: Option<String>,
}

pub struct PadService {
    pub remap: Mutex<RemapSettings>,
    pub trigger_threshold: Mutex<i32>,
    status: Arc<Mutex<Status>>,
    live: Arc<Mutex<Live>>,
    stop: Arc<AtomicBool>,
}

impl PadService {
    pub fn start(remap: RemapSettings, sink: Box<dyn Sink + Send>) -> Arc<Self> {
        let service = Arc::new(Self {
            remap: Mutex::new(remap),
            trigger_threshold: Mutex::new(128),
            status: Arc::new(Mutex::new(Status {
                running: true,
                source: "evdev / XInput".into(),
                ..Status::default()
            })),
            live: Arc::new(Mutex::new(Live::default())),
            stop: Arc::new(AtomicBool::new(false)),
        });
        service.clone().spawn(sink);
        service
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut s)=self.status.try_lock(){s.running=false;}
    }

    pub fn try_remap(&self,settings: RemapSettings) -> bool {
        let mut slot=match self.remap.try_lock(){
            Ok(slot)=>slot,
            Err(std::sync::TryLockError::Poisoned(e))=>e.into_inner(),
            Err(_)=>return false,
        };
        *slot=settings;
        true
    }

    pub fn try_status(&self) -> Option<Status> {
        self.status.try_lock().ok().map(|s|s.clone())
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap_or_else(|e|e.into_inner()).clone()
    }

    pub fn live(&self) -> Live {
        self.live.lock().unwrap_or_else(|e|e.into_inner()).clone()
    }

    pub fn set_remap(&self, settings: RemapSettings) {
        *self.remap.lock().unwrap_or_else(|e|e.into_inner()) = settings;
    }

    pub fn set_trigger_threshold(&self, value: i32) {
        *self.trigger_threshold.lock().unwrap_or_else(|e|e.into_inner()) = value;
    }

    fn spawn(self: Arc<Self>, mut sink: Box<dyn Sink + Send>) {
        std::thread::spawn(move || {
            let mut pad = match crate::input::EvdevPad::open() {
                Ok(p) => p,
                Err(e) => {
                    self.set_error(e);
                    return;
                }
            };
            pad.set_trigger_threshold(*self.trigger_threshold.lock().unwrap_or_else(|e|e.into_inner()));
            {
                let mut st = self.status.lock().unwrap_or_else(|e|e.into_inner());
                st.source_ok = true;
                st.last_error = None;
            }
            let mut calm = Instant::now();
            while !self.stop.load(Ordering::Relaxed) {
                let edges: Edges = pad.poll();
                if !edges.pressed.is_empty() || !edges.released.is_empty() {
                    calm = Instant::now();
                    self.status.lock().unwrap_or_else(|e|e.into_inner()).events += 1;
                    self.handle(&edges, &mut sink);
                } else if calm.elapsed() > Duration::from_secs(2) {
                    // Nothing happening: a slow poll costs nothing and keeps the
                    // process idle-friendly.
                    std::thread::sleep(Duration::from_millis(4));
                }
            }
            sink.release_all();
        });
    }

    fn handle(&self, edges: &Edges, sink: &mut Box<dyn Sink + Send>) {
        let settings = self.remap.lock().unwrap_or_else(|e|e.into_inner()).clone();
        for button in &edges.pressed {
            // The layer check uses the state as it was *before* this press, so a
            // button cannot be its own layer key.
            let held_before: Vec<Button> = edges
                .held
                .iter()
                .copied()
                .filter(|b| *b != *button)
                .collect();
            if let Some(action) = settings.action_for(*button, &held_before) {
                if matches!(action, Action::Disabled) {
                    continue;
                }
                match sink.fire(action) {
                    Ok(()) => {
                        let text = format!("{} → {}", button.label(), describe(action));
                        self.live.lock().unwrap_or_else(|e|e.into_inner()).last_action = Some(text.clone());
                        let mut st = self.status.lock().unwrap_or_else(|e|e.into_inner());
                        st.last_action = Some(text);
                        st.actions += 1;
                    }
                    Err(e) => self.set_error(e),
                }
            }
        }
        self.live.lock().unwrap_or_else(|e|e.into_inner()).held =
            edges.held.iter().map(|b| b.label().to_string()).collect();
    }

    fn set_error(&self, msg: impl Into<String>) {
        let mut st = self.status.lock().unwrap_or_else(|e|e.into_inner());
        st.last_error = Some(msg.into());
        st.source_ok = false;
    }
}

fn describe(action: &Action) -> String {
    match action {
        Action::Disabled => "nothing".into(),
        Action::Key { key } => key.clone(),
        Action::Combo { keys } => keys.join("+"),
        Action::Media { key } => format!("{key:?}"),
        Action::Mouse { button } => format!("{button:?}"),
    }
}

/// An explicitly silent sink, used when the keyboard backend is unavailable: the
/// reader still runs, so the page can show what is pressed, but nothing is typed.
pub struct NullSink;

impl Sink for NullSink {
    fn fire(&mut self, _action: &Action) -> Result<(), String> {
        Ok(())
    }
    fn release_all(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::remap::Bind;

    struct Recorder {
        fired: Arc<Mutex<Vec<Action>>>,
    }

    impl Sink for Recorder {
        fn fire(&mut self, action: &Action) -> Result<(), String> {
            self.fired.lock().unwrap().push(action.clone());
            Ok(())
        }
        fn release_all(&mut self) {}
    }

    fn service(binds: Vec<Bind>) -> (Arc<PadService>, Arc<Mutex<Vec<Action>>>) {
        let fired = Arc::new(Mutex::new(Vec::new()));
        let service = Arc::new(PadService {
            remap: Mutex::new(RemapSettings { enabled: true, binds }),
            trigger_threshold: Mutex::new(128),
            status: Arc::new(Mutex::new(Status::default())),
            live: Arc::new(Mutex::new(Live::default())),
            stop: Arc::new(AtomicBool::new(false)),
        });
        (service, fired)
    }

    fn bind(button: Button, key: &str) -> Bind {
        Bind {
            button,
            action: Action::Key { key: key.into() },
            when_held: None,
            tap_ms: 0,
        }
    }

    #[test]
    fn a_press_fires_its_binding_once() {
        let (service, fired) = service(vec![bind(Button::A, "space")]);
        let mut sink: Box<dyn Sink + Send> = Box::new(Recorder { fired: fired.clone() });
        let edges = Edges { pressed: vec![Button::A], released: vec![], held: vec![Button::A] };
        service.handle(&edges, &mut sink);
        assert_eq!(fired.lock().unwrap().len(), 1);
        assert_eq!(service.status().actions, 1);
    }

    #[test]
    fn a_layer_button_gates_the_bind() {
        let mut layer = bind(Button::M1, "f1");
        layer.when_held = None;
        let gated = Bind {
            button: Button::A,
            action: Action::Key { key: "f2".into() },
            when_held: Some(Button::M1),
            tap_ms: 0,
        };
        let (service, fired) = service(vec![layer, gated]);
        let mut sink: Box<dyn Sink + Send> = Box::new(Recorder { fired: fired.clone() });

        // A alone: the gated bind must not fire.
        service.handle(
            &Edges { pressed: vec![Button::A], released: vec![], held: vec![Button::A] },
            &mut sink,
        );
        assert!(fired.lock().unwrap().is_empty());

        // M1 held, then A: now it does.
        service.handle(
            &Edges { pressed: vec![Button::M1], released: vec![], held: vec![Button::M1] },
            &mut sink,
        );
        service.handle(
            &Edges {
                pressed: vec![Button::A],
                released: vec![],
                held: vec![Button::M1, Button::A],
            },
            &mut sink,
        );
        let fired = fired.lock().unwrap();
        assert_eq!(fired.len(), 2, "M1's own binding plus the gated A");
        assert_eq!(fired[1], Action::Key { key: "f2".into() });
    }

    #[test]
    fn disabled_bindings_do_nothing() {
        let (service, fired) = service(vec![Bind {
            button: Button::A,
            action: Action::Disabled,
            when_held: None,
            tap_ms: 0,
        }]);
        let mut sink: Box<dyn Sink + Send> = Box::new(Recorder { fired: fired.clone() });
        service.handle(
            &Edges { pressed: vec![Button::A], released: vec![], held: vec![Button::A] },
            &mut sink,
        );
        assert!(fired.lock().unwrap().is_empty());
    }

    #[test]
    fn remapping_off_means_no_actions() {
        let (service, fired) = service(vec![bind(Button::A, "space")]);
        service.remap.lock().unwrap().enabled = false;
        let mut sink: Box<dyn Sink + Send> = Box::new(Recorder { fired: fired.clone() });
        service.handle(
            &Edges { pressed: vec![Button::A], released: vec![], held: vec![Button::A] },
            &mut sink,
        );
        assert!(fired.lock().unwrap().is_empty());
    }
}

// ---------------------------------------------------------------------------
// The pad's own lighting
// ---------------------------------------------------------------------------
//
// The 167/168/169 blob commands read and write the lighting profile without
// touching the pad's input mode, which is what makes them safe to expose while
// the pad is in use. "Off" is one black frame at zero brightness.

pub fn read_pad_led() -> Result<crate::proto::padled::PadLighting, String> {
    let pad = crate::proto::pad::PadHandle::open()?;
    let blob = pad.current_led()?;
    crate::proto::padled::PadLighting::from_blob(&blob)
        .ok_or_else(|| "the pad returned a lighting blob this app cannot read".into())
}

pub fn write_pad_led(lighting: &crate::proto::padled::PadLighting) -> Result<(), String> {
    // The GUI background job already holds the cooperative profile lock
    // (main.rs bg() for key "write"); taking the same lock twice here would
    // fail against ourselves.
    let pad = crate::proto::pad::PadHandle::open()?;
    pad.apply_and_save_led(lighting)
}
