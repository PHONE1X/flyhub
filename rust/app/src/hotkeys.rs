//! Profile switching from the pad itself: hold a modifier, press a button.
//!
//! FN, Turbo, M1–M4, C and Z never reach the computer while the pad is in
//! XInput mode — only the pad's firmware sees them (FN + A/B/X/Y is its own
//! four-slot switch). So the chords here are built from what the PC does see:
//! a modifier (Xbox, View, LS click…) held, plus any button. One press either
//! makes a pad slot live (instant) or writes a profile from the library into a
//! slot and makes it live (about a second). The pad buzzes once per slot
//! number so you know it took, even in a full-screen game.

use flyhub_core::proto::pad::{pad_present, PadHandle};
use flyhub_core::proto::remap::Button;
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Slot { slot: u8 },
    Library { name: String, slot: u8 },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Bind {
    pub button: Button,
    pub target: Target,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    pub enabled: bool,
    /// Held while the bound button is pressed. None: the button alone.
    pub modifier: Option<Button>,
    pub binds: Vec<Bind>,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self { enabled: false, modifier: Some(Button::Guide), binds: Vec::new() }
    }
}

pub const FILE: &str = "hotkeys.json";

/// Buttons the computer can see, in the order the UI lists them.
pub const VISIBLE: [Button; 17] = [
    Button::A, Button::B, Button::X, Button::Y,
    Button::Lb, Button::Rb, Button::Lt, Button::Rt,
    Button::Ls, Button::Rs,
    Button::DpadUp, Button::DpadDown, Button::DpadLeft, Button::DpadRight,
    Button::Start, Button::Select, Button::Guide,
];

pub fn label(b: Button, ru: bool) -> &'static str {
    match b {
        Button::Guide => if ru { "Xbox" } else { "Xbox" },
        Button::Select => if ru { "View (Select)" } else { "View (Select)" },
        Button::Start => if ru { "Menu (Start)" } else { "Menu (Start)" },
        Button::Ls => if ru { "Нажатие левого стика" } else { "Left stick click" },
        Button::Rs => if ru { "Нажатие правого стика" } else { "Right stick click" },
        Button::DpadUp => if ru { "Крестовина ↑" } else { "D-pad up" },
        Button::DpadDown => if ru { "Крестовина ↓" } else { "D-pad down" },
        Button::DpadLeft => if ru { "Крестовина ←" } else { "D-pad left" },
        Button::DpadRight => if ru { "Крестовина →" } else { "D-pad right" },
        other => other.label(),
    }
}

fn config_mtime() -> Option<SystemTime> {
    std::fs::metadata(crate::config_dir().join(FILE)).and_then(|m| m.modified()).ok()
}

fn act(target: &Target) -> Result<u8, String> {
    let _lock = flyhub_core::proto::pad::legacy_led::transaction_lock()?;
    let pad = PadHandle::open_wait(Duration::from_secs(1))?;
    match target {
        Target::Slot { slot } => {
            pad.apply_profile(*slot)?;
            Ok(*slot)
        }
        Target::Library { name, slot } => {
            let (blob, macros) = crate::views::library_load(name)?;
            pad.write_profile(*slot, &blob)?;
            if let Some(m) = macros {
                pad.write_blob_packets(173, &[*slot], 174, &m)?;
            }
            pad.apply_profile(*slot)?;
            std::thread::sleep(Duration::from_millis(120));
            pad.save_profile(*slot)?;
            Ok(*slot)
        }
    }
}

/// Buzz the grips `n` times: the confirmation you can feel mid-game.
fn buzz(n: u8) {
    let Ok(_lock)=flyhub_core::proto::pad::legacy_led::transaction_lock() else{return};
    if let Ok(pad) = PadHandle::open() {
        for _ in 0..n.max(1) {
            let _ = pad.rumble(140, 140, 0, 0);
            std::thread::sleep(Duration::from_millis(90));
            let _ = pad.rumble(0, 0, 0, 0);
            std::thread::sleep(Duration::from_millis(110));
        }
    }
}

fn describe(target: &Target) -> String {
    match target {
        Target::Slot { slot } => format!("Профиль {}", slot + 1),
        Target::Library { name, slot } => format!("«{name}» → слот {}", slot + 1),
    }
}

pub fn watch_loop() {
    let mut cfg: Hotkeys = crate::load_json(FILE);
    let mut seen = config_mtime();
    loop {
        if config_mtime() != seen {
            seen = config_mtime();
            cfg = crate::load_json(FILE);
        }
        if !cfg.enabled || cfg.binds.is_empty() || !pad_present() {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }
        let mut pad = match flyhub_core::input::EvdevPad::open() {
            Ok(p) => p,
            Err(_) => {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        let mut checked = Instant::now();
        loop {
            let edges = pad.poll();
            for button in &edges.pressed {
                let held_before: Vec<Button> = edges.held.iter().copied().filter(|b| b != button).collect();
                let armed = match cfg.modifier {
                    None => true,
                    Some(m) => m != *button && held_before.contains(&m),
                };
                if !armed {
                    continue;
                }
                if let Some(bind) = cfg.binds.iter().find(|b| b.button == *button) {
                    match act(&bind.target) {
                        Ok(slot) => {
                            eprintln!("[flyhub-hotkeys] {}", describe(&bind.target));
                            buzz(slot + 1);
                        }
                        Err(e) => eprintln!("[flyhub-hotkeys] {}: {e}", describe(&bind.target)),
                    }
                }
            }
            if checked.elapsed() > Duration::from_secs(2) {
                checked = Instant::now();
                if config_mtime() != seen {
                    seen = config_mtime();
                    cfg = crate::load_json(FILE);
                }
                if !cfg.enabled || !pad_present() {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}
