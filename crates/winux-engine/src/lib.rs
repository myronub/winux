//! winux-engine: the "Hyprland-like" part of Winux.
//!
//! Everything here that does NOT need Windows (where windows go, what a key bind means,
//! what the config says) is plain Rust that we can test anywhere. The code that actually
//! moves windows lives in `win.rs` and only builds on Windows.

pub mod bind;
pub mod layout;
pub mod settings;

#[cfg(windows)]
pub mod win;
