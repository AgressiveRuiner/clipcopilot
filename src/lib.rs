#[cfg(not(windows))]
compile_error!("ClipCopilot собирается только под Windows");

pub mod android;
pub mod app;
pub mod autostart;
pub mod clip;
pub mod clipboard;
pub mod config;
pub mod copilot;
pub mod draw;
pub mod history;
pub mod hook;
pub mod layout;
pub mod phone;
pub mod store;
pub mod tray;
pub mod window;
