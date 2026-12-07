//! Where a remapped press goes, per platform.

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(windows)]
pub mod windows;

#[cfg(target_os = "linux")]
pub use linux::Output;

#[cfg(windows)]
pub use windows::Output;

use crate::proto::remap::Action;

/// A backend that can type. The tests use a recording one so the decision logic
/// (which bind fires, with which layer) is testable without a desktop.
pub trait Sink {
    fn fire(&mut self, action: &Action) -> Result<(), String>;
    fn release_all(&mut self);
}
