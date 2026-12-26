//! Runs Nookmoor on the machine's native desktop backend.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn main() -> std::process::ExitCode {
    use std::process::Termination as _;

    if std::env::args().skip(1).any(|arg| arg == "--nookmoor-mcp") {
        return match nookmoor_core::run_mcp_stdio() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Nookmoor MCP relay failed: {error}");
                std::process::ExitCode::FAILURE
            }
        };
    }

    env_logger::init();
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<nsh_app_nookmoor::App>()),
        platform::AppOptions {
            title: "Nookmoor".to_owned(),
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            app_id: "dev.nookmoor.desktop".to_owned(),
            size: (1320, 860),
            keep_alive_on_close: true,
            ..Default::default()
        },
    )
    .report()
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("Run this binary on macOS, Windows or Linux; use nsh run for other targets.");
