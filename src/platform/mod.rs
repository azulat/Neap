//! Platform-specific integrations and optimizations.

pub mod media_controls;

#[cfg(target_os = "windows")]
pub mod windows;

pub use media_controls::{OsMediaCommand, OsMediaController};

#[cfg(target_os = "windows")]
pub use windows::install_window_subclass;

#[cfg(not(target_os = "windows"))]
pub fn install_window_subclass(_hwnd: isize) {}
