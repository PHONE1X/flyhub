//! FlyHub core: the device protocols and the services that drive them.
//!
//! This is the same code the Tauri build used — there is no HTTP, no IPC and no
//! serialisation across a boundary here, because the interface is a Rust binary
//! too. It calls these modules directly.

pub mod engine;
pub mod hid;
pub mod input;
pub mod native;
pub mod output;
pub mod proto;
pub mod service;
