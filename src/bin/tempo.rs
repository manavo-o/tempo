#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Tempo’s GPUI desktop frontend currently targets macOS.");
}

#[cfg(target_os = "macos")]
#[path = "tempo/ui.rs"]
mod ui;
#[cfg(target_os = "macos")]
#[path = "tempo/web.rs"]
mod web;
#[cfg(target_os = "macos")]
#[path = "tempo/worker.rs"]
mod worker;
#[cfg(target_os = "macos")]
#[path = "tempo/mcp_server.rs"]
mod mcp_server;

#[cfg(target_os = "macos")]
#[path = "tempo/input.rs"]
mod input;
#[cfg(target_os = "macos")]
#[path = "tempo/motion.rs"]
pub mod motion;
#[cfg(target_os = "macos")]
#[path = "tempo/theme.rs"]
mod theme;
#[cfg(all(target_os = "macos", feature = "desktop"))]
#[path = "tempo/macos_bridge.rs"]
mod macos_bridge;

#[cfg(target_os = "macos")]
fn main() -> anyhow::Result<()> {
    ui::run()
}
