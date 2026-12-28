pub mod app;
pub mod config;
pub mod dial;
pub mod relay;
mod sites;

#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
pub use windows as platform;
#[cfg(unix)]
#[path = "unix.rs"]
pub mod platform;
