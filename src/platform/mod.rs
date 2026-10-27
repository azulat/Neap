//! Platform-specific integrations and optimizations.

#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "windows")]
pub use windows::install_window_subclass;

#[cfg(not(target_os = "windows"))]
pub fn install_window_subclass(_hwnd: isize) {}
