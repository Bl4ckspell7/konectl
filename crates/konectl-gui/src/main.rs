//! konectl-gui: a desktop app to configure the ROCCAT Kone Pro Air on Linux
//! (unofficial).
//!
//! The window runs on the main thread; all mouse access runs on a worker
//! thread (`worker`). `KONECTL_GUI_DEMO=1` starts it on a simulated mouse.

mod access;
mod backend;
mod command_line;
mod edit;
mod functions;
#[cfg(feature = "screenshots")]
mod screenshots;
mod ui;
mod undo;
mod view;
mod worker;

/// The components generated from `ui/*.slint`.
#[allow(unsafe_code)]
mod generated {
    slint::include_modules!();
}

use std::cell::Cell;
use std::os::unix::process::CommandExt as _;
use std::process::{Command, ExitCode};
use std::rc::Rc;

use backend::Restart;
use generated::AppWindow;
use slint::ComponentHandle as _;

/// The application ID: Wayland app ID, desktop file, icon and Flatpak.
const APP_ID: &str = "io.github.bl4ckspell7.konectl";

/// The environment variable that selects Slint's backend and renderer, and the
/// value for the renderer that needs no GPU.
const BACKEND_VAR: &str = "SLINT_BACKEND";
const SOFTWARE_RENDERER: &str = "winit-software";

fn main() -> ExitCode {
    // info by default (start, connection, each change and its command,
    // failures); RUST_LOG=konectl=debug adds the requests, and
    // RUST_LOG=konectl=trace every report sent to and read from the mouse.
    // Fatal errors go to stderr directly, whatever RUST_LOG filters.
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,konectl=info"),
    )
    .init();
    log::info!(
        "konectl-gui {} ({}{})",
        env!("CARGO_PKG_VERSION"),
        std::env::var(BACKEND_VAR).map_or_else(
            |_| "default backend".to_owned(),
            |backend| format!("{BACKEND_VAR}={backend}")
        ),
        if access::in_flatpak() {
            ", in a Flatpak"
        } else {
            ""
        }
    );
    #[cfg(feature = "screenshots")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--screenshots")
    {
        let Some(directory) = std::env::args_os().nth(2) else {
            eprintln!("usage: konectl-gui --screenshots DIR");
            return ExitCode::from(2);
        };
        return match screenshots::run(std::path::Path::new(&directory)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("konectl-gui: {error}");
                ExitCode::FAILURE
            }
        };
    }
    match run() {
        Ok(None) => ExitCode::SUCCESS,
        // The user asked for the demo mouse (no mouse was found), or left it.
        Ok(Some(Restart::Demo)) => restart_with(worker::demo::DEMO_VAR, Some(worker::demo::TRIED)),
        Ok(Some(Restart::RealMouse)) => restart_with(worker::demo::DEMO_VAR, None),
        // Without a usable OpenGL driver (a VM without 3D, a remote session)
        // the window fails on its first frame, and the renderer cannot be
        // changed afterwards: start again with the software renderer.
        Err(error) if no_gpu(&error) && std::env::var_os(BACKEND_VAR).is_none() => {
            log::warn!("{error}; starting again with the software renderer");
            restart_with(BACKEND_VAR, Some(SOFTWARE_RENDERER))
        }
        Err(error) => {
            eprintln!("konectl-gui: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Runs the window; how to start again, if the user switched to or from
/// the demo mouse.
fn run() -> Result<Option<Restart>, slint::PlatformError> {
    let window = AppWindow::new()?;
    // Matches the desktop file (data/), so the desktop shows its name and icon.
    slint::set_xdg_app_id(APP_ID)?;
    let restart: Rc<Cell<Option<Restart>>> = Rc::default();
    let worker = backend::start(&window, restart.clone())
        .map_err(|error| slint::PlatformError::Other(format!("could not start: {error}")))?;
    let result = window.run();
    // Waits for the current request: closing in the middle of reading a
    // profile would leave that profile selected on the mouse.
    worker.stop();
    result?;
    Ok(restart.get())
}

/// Whether a platform error is about drawing rather than about the app.
fn no_gpu(error: &slint::PlatformError) -> bool {
    let message: String = error.to_string().to_ascii_lowercase();
    ["opengl", "egl", "glx", "renderer", "surface"]
        .iter()
        .any(|hint| message.contains(hint))
}

/// Replaces this process with a new run with `var` set to `value`, or
/// without it for `None` (the software renderer, the demo mouse, or the real
/// mouse again).
fn restart_with(var: &str, value: Option<&str>) -> ExitCode {
    let program = match std::env::current_exe() {
        Ok(program) => program,
        Err(error) => {
            eprintln!("konectl-gui: cannot start again: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut command = Command::new(program);
    command.args(std::env::args_os().skip(1));
    match value {
        Some(value) => command.env(var, value),
        None => command.env_remove(var),
    };
    // Returns only if starting failed.
    let error = command.exec();
    eprintln!("konectl-gui: cannot start again: {error}");
    ExitCode::FAILURE
}
