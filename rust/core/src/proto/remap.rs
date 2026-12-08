//! Button remapping: any button on the pad to any key, media key, mouse action
//! or macro.
//!
//! The pad has more buttons than XInput can name: besides A/B/X/Y, the bumpers,
//! start/select, sticks and d-pad, it has C, Z, M1–M4, LM, RM and O. Those last
//! ones only exist in the vendor report's extended word, which is why this needs
//! test mode (`proto::motion`) even when the gyro is not in use.
//!
//! Two ways out of the app, and they differ per OS:
//!
//! * **Linux** — `uinput`, a kernel-level virtual keyboard and mouse. No
//!   display server is involved, so it works in games, in a tty, and under
//!   Wayland where `xdotool` does not.
//! * **Windows** — `SendInput`, which every game sees as a real keyboard.
//!
//! Nothing here hooks or impersonates anything: the pad keeps being a pad, and
//! the extra buttons are simply also typed somewhere else.

use serde::{Deserialize, Serialize};

/// Everything the pad can produce that is worth binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    // XInput buttons, visible to every game already
    A,
    B,
    X,
    Y,
    Lb,
    Rb,
    Start,
    Select,
    Guide,
    Ls,
    Rs,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    // Extended buttons, vendor report only
    C,
    Z,
    M1,
    M2,
    M3,
    M4,
    Lm,
    Rm,
    O,
    // Analogue inputs, usable as buttons past a threshold
    Lt,
    Rt,
}

impl Button {
    pub fn label(self) -> &'static str {
        match self {
            Button::A => "A",
            Button::B => "B",
            Button::X => "X",
            Button::Y => "Y",
            Button::Lb => "LB",
            Button::Rb => "RB",
            Button::Start => "Start",
            Button::Select => "Select",
            Button::Guide => "Guide",
            Button::Ls => "Stick L",
            Button::Rs => "Stick R",
            Button::DpadUp => "D-pad up",
            Button::DpadDown => "D-pad down",
            Button::DpadLeft => "D-pad left",
            Button::DpadRight => "D-pad right",
            Button::C => "C",
            Button::Z => "Z",
            Button::M1 => "M1",
            Button::M2 => "M2",
            Button::M3 => "M3",
            Button::M4 => "M4",
            Button::Lm => "LM",
            Button::Rm => "RM",
            Button::O => "O",
            Button::Lt => "LT",
            Button::Rt => "RT",
        }
    }
}

/// What a press should do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    /// A key, by name as the UI shows it: "a", "space", "f1", "leftshift".
    Key { key: String },
    /// Several keys at once, for things like Ctrl+Shift+P.
    Combo { keys: Vec<String> },
    /// A media key, which keyboards expose as a separate usage page.
    Media { key: MediaKey },
    /// Mouse: a click, the wheel, or a side button.
    Mouse { button: MouseButton },
    /// Nothing at all — the point of binding a button to silence.
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKey {
    PlayPause,
    Next,
    Previous,
    Stop,
    VolumeUp,
    VolumeDown,
    Mute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    WheelUp,
    WheelDown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Bind {
    pub button: Button,
    pub action: Action,
    /// Only act while this is held (e.g. a layer key). None means always.
    pub when_held: Option<Button>,
    /// Milliseconds the tap lasts; 0 means "as long as the button is held".
    pub tap_ms: u32,
}

impl Default for Bind {
    fn default() -> Self {
        Self {
            button: Button::M1,
            action: Action::Disabled,
            when_held: None,
            tap_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RemapSettings {
    pub enabled: bool,
    pub binds: Vec<Bind>,
}

fn norm(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, ' ' | '_' | '-'))
        .flat_map(|c| c.to_lowercase())
        .collect()
}

impl RemapSettings {
    /// The action for a pressed button, if any, respecting layer keys.
    pub fn action_for(&self, button: Button, pressed: &[Button]) -> Option<&Action> {
        if !self.enabled {
            return None;
        }
        self.binds
            .iter()
            .find(|b| {
                b.button == button
                    && match b.when_held {
                        None => true,
                        Some(layer) => pressed.contains(&layer),
                    }
            })
            .map(|b| &b.action)
    }
}

/// One key press, as the platform layer needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Emit {
    Down(u16),
    Up(u16),
}

// ---------------------------------------------------------------------------
// Key names
// ---------------------------------------------------------------------------

/// Key names to Linux evdev codes (`linux/input-event-codes.h`).
///
/// Only what a keyboard the app offers actually sends; an unknown name is an
/// error the UI shows rather than a silent nothing.
pub fn linux_key_code(name: &str) -> Option<u16> {
    let n = norm(name);
    Some(match n.as_str() {
        "a" => 30, "b" => 48, "c" => 46, "d" => 32, "e" => 18, "f" => 33,
        "g" => 34, "h" => 35, "i" => 23, "j" => 36, "k" => 37, "l" => 38,
        "m" => 50, "n" => 49, "o" => 24, "p" => 25, "q" => 16, "r" => 19,
        "s" => 31, "t" => 20, "u" => 22, "v" => 47, "w" => 17, "x" => 45,
        "y" => 21, "z" => 44,
        "1" => 2, "2" => 3, "3" => 4, "4" => 5, "5" => 6, "6" => 7, "7" => 8,
        "8" => 9, "9" => 10, "0" => 11,
        "space" => 57, "enter" => 28, "esc" | "escape" => 1, "tab" => 15,
        "backspace" => 14, "delete" | "del" => 111, "insert" | "ins" => 110,
        "home" => 102, "end" => 107, "pageup" | "pgup" => 104,
        "pagedown" | "pgdn" => 109,
        "up" => 103, "down" => 108, "left" => 105, "right" => 106,
        "minus" => 12, "equal" => 13, "leftbrace" => 26, "rightbrace" => 27,
        "backslash" => 43, "semicolon" => 39, "apostrophe" => 40,
        "grave" => 41, "comma" => 51, "dot" | "period" => 52, "slash" => 53,
        "capslock" => 58, "numlock" => 69, "scrolllock" => 70,
        "printscreen" => 99, "pause" => 119,
        "leftshift" => 42, "rightshift" => 54,
        "leftctrl" | "leftcontrol" => 29, "rightctrl" | "rightcontrol" => 97,
        "leftalt" => 56, "rightalt" => 100,
        "leftmeta" | "leftwin" | "super" => 125, "rightmeta" | "rightwin" => 126,
        "f1" => 59, "f2" => 60, "f3" => 61, "f4" => 62, "f5" => 63,
        "f6" => 64, "f7" => 65, "f8" => 66, "f9" => 67, "f10" => 68,
        "f11" => 87, "f12" => 88,
        "playpause" => 164, "nextsong" => 163, "previoussong" => 165,
        "stopcd" => 166, "volumeup" => 115, "volumedown" => 114, "mute" => 113,
        _ => return None,
    })
}

/// The same names to Windows virtual-key codes.
pub fn windows_key_code(name: &str) -> Option<u16> {
    let n = norm(name);
    Some(match n.as_str() {
        "a" => 0x41, "b" => 0x42, "c" => 0x43, "d" => 0x44, "e" => 0x45,
        "f" => 0x46, "g" => 0x47, "h" => 0x48, "i" => 0x49, "j" => 0x4A,
        "k" => 0x4B, "l" => 0x4C, "m" => 0x4D, "n" => 0x4E, "o" => 0x4F,
        "p" => 0x50, "q" => 0x51, "r" => 0x52, "s" => 0x53, "t" => 0x54,
        "u" => 0x55, "v" => 0x56, "w" => 0x57, "x" => 0x58, "y" => 0x59,
        "z" => 0x5A,
        "1" => 0x31, "2" => 0x32, "3" => 0x33, "4" => 0x34, "5" => 0x35,
        "6" => 0x36, "7" => 0x37, "8" => 0x38, "9" => 0x39, "0" => 0x30,
        "space" => 0x20, "enter" => 0x0D, "esc" | "escape" => 0x1B,
        "tab" => 0x09, "backspace" => 0x08, "delete" | "del" => 0x2E,
        "insert" | "ins" => 0x2D, "home" => 0x24, "end" => 0x23,
        "pageup" | "pgup" => 0x21, "pagedown" | "pgdn" => 0x22,
        "up" => 0x26, "down" => 0x28, "left" => 0x25, "right" => 0x27,
        "minus" => 0xBD, "equal" => 0xBB, "leftbrace" => 0xDB,
        "rightbrace" => 0xDD, "backslash" => 0xDC, "semicolon" => 0xBA,
        "apostrophe" => 0xDE, "grave" => 0xC0, "comma" => 0xBC,
        "dot" | "period" => 0xBE, "slash" => 0xBF,
        "capslock" => 0x14, "numlock" => 0x90, "scrolllock" => 0x91,
        "printscreen" => 0x2C, "pause" => 0x13,
        "leftshift" => 0xA0, "rightshift" => 0xA1,
        "leftctrl" | "leftcontrol" => 0xA2, "rightctrl" | "rightcontrol" => 0xA3,
        "leftalt" => 0xA4, "rightalt" => 0xA5,
        "leftmeta" | "leftwin" | "super" => 0x5B, "rightmeta" | "rightwin" => 0x5C,
        "f1" => 0x70, "f2" => 0x71, "f3" => 0x72, "f4" => 0x73, "f5" => 0x74,
        "f6" => 0x75, "f7" => 0x76, "f8" => 0x77, "f9" => 0x78, "f10" => 0x79,
        "f11" => 0x7A, "f12" => 0x7B,
        "playpause" => 0xB3, "nextsong" => 0xB0, "previoussong" => 0xB1,
        "stopcd" => 0xB2, "volumeup" => 0xAF, "volumedown" => 0xAE, "mute" => 0xAD,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_are_forgiving_about_case_and_separators() {
        assert_eq!(linux_key_code("Space"), linux_key_code("space"));
        assert_eq!(linux_key_code("LeftShift"), linux_key_code("left_shift"));
        assert_eq!(windows_key_code("PAGE-DOWN"), windows_key_code("pagedown"));
        assert!(linux_key_code("nonsense").is_none());
    }

    #[test]
    fn layer_keys_gate_the_bind() {
        let mut settings = RemapSettings {
            enabled: true,
            binds: vec![
                Bind { button: Button::M1, action: Action::Key { key: "f1".into() }, when_held: None, tap_ms: 0 },
                Bind {
                    button: Button::M2,
                    action: Action::Key { key: "f2".into() },
                    when_held: Some(Button::M1),
                    tap_ms: 0,
                },
            ],
        };
        assert!(settings.action_for(Button::M2, &[]).is_none());
        assert!(settings.action_for(Button::M2, &[Button::M1]).is_some());
        settings.enabled = false;
        assert!(settings.action_for(Button::M1, &[]).is_none());
    }

    #[test]
    fn linux_and_windows_tables_agree_on_what_exists() {
        for key in ["a", "space", "f12", "volumeup", "leftshift", "pageup"] {
            assert!(linux_key_code(key).is_some(), "linux missing {key}");
            assert!(windows_key_code(key).is_some(), "windows missing {key}");
        }
    }
}
