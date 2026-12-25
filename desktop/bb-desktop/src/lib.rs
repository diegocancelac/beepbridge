//! BeepBridge desktop core: everything the desktop app does except drawing the window.
//! The Tauri shell wraps it; tests drive it with a fake phone and a recording injector.

pub mod conn;
pub mod csv;
pub mod hub;
pub mod ledger;
pub mod localtime;
pub mod mdns;
pub mod net;
pub mod profiles;
pub mod qr;
pub mod render;
pub mod scanlog;
pub mod store;
pub mod typist;
pub mod watch;

pub use hub::{Command, Config, Event, Handle, Snapshot, start};
