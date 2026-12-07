//! Where button state comes from, per platform.
//!
//! Linux: evdev (the kernel's own view of the pad, the same one games read).
//! Windows: XInput, which is what a game reads there — deliberately *not* the
//! vendor channel, for the reason spelled out in `input::linux`: switching the
//! pad into its raw-data mode stops it being a controller.

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(windows)]
pub mod windows;

#[cfg(target_os = "linux")]
pub use linux::EvdevPad;

#[cfg(windows)]
pub use windows::EvdevPad;

/// The edge set the service consumes, whichever platform produced it.
#[cfg(target_os = "linux")]
pub use linux::Edges;

#[cfg(windows)]
pub use windows::Edges;
