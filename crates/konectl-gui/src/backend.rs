//! Starts the worker for the window: on the real mouse, or in demo mode.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use konectl::safety::SafetyBackups;
use slint::ComponentHandle as _;

use crate::generated::{AppState, AppWindow};
use crate::ui;
use crate::worker::WorkerHandle;
use crate::worker::demo::{self, DemoConnector, DemoState};
use crate::worker::device::{Connector, HidConnector};

/// How the app starts again after the window's loop ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    /// On the demo mouse ("Try the demo mouse").
    Demo,
    /// On the real mouse, leaving the demo.
    RealMouse,
}

/// How often a demo started from the app looks for a real mouse.
const MOUSE_CHECK: Duration = Duration::from_secs(2);

/// Starts the worker and wires the window to it. `restart` is set when the
/// user switches to or from the demo mouse; the event loop then ends, so the
/// app can start again.
pub fn start(
    window: &AppWindow,
    restart: Rc<Cell<Option<Restart>>>,
) -> std::io::Result<WorkerHandle> {
    let demo: Option<DemoState> = demo::requested();
    let in_demo: bool = demo.is_some();
    let connector = move || -> Box<dyn Connector> {
        match demo {
            Some(state) => Box::new(DemoConnector::new(demo::shared(state))),
            None => Box::new(HidConnector::default()),
        }
    };
    let model: ui::SharedModel = ui::SharedModel::default();
    // The demo never touches the safety backups of the real mouse.
    let backups: Option<SafetyBackups> = if in_demo {
        log::info!(
            "demo mode ({}={}): no mouse is changed",
            demo::DEMO_VAR,
            std::env::var(demo::DEMO_VAR).unwrap_or_default()
        );
        None
    } else {
        match SafetyBackups::from_env() {
            Ok(backups) => {
                log::info!("safety backups in {}", backups.directory().display());
                Some(backups)
            }
            Err(error) => {
                log::warn!("no safety backups: {error}");
                None
            }
        }
    };
    let folder: Option<String> = backups
        .as_ref()
        .map(|backups| backups.directory().display().to_string());
    let worker = WorkerHandle::spawn(
        connector,
        backups,
        ui::app::sink(window.as_weak(), model.clone()),
    )?;
    let restart_as = move |how: Restart| {
        log::info!("starting again: {how:?}");
        restart.set(Some(how));
        // Fails only when the loop has ended already.
        let _ = slint::quit_event_loop();
    };
    let leave = restart_as.clone();
    window
        .global::<AppState>()
        .on_leave_demo(move || leave(Restart::RealMouse));
    ui::app::install(
        window,
        &worker.requests(),
        &model,
        in_demo,
        folder,
        move || restart_as(Restart::Demo),
    );
    // A demo the user started from the app: offer the way back, and say so
    // when a mouse shows up.
    if demo::tried() {
        window.global::<AppState>().set_demo_tried(true);
        watch_for_mouse(window.as_weak());
    }
    Ok(worker)
}

/// Looks for a connected Kone Pro Air every few seconds until one is found,
/// then tells the window.
fn watch_for_mouse(window: slint::Weak<AppWindow>) {
    let spawned = std::thread::Builder::new()
        .name("mouse watch".to_owned())
        .spawn(move || {
            loop {
                let found: bool =
                    konectl::Manager::new().is_ok_and(|manager| !manager.devices().is_empty());
                let shown = window.upgrade_in_event_loop(move |ui| {
                    ui.global::<AppState>().set_mouse_found(found);
                });
                // The window is gone, or the mouse is there.
                if shown.is_err() || found {
                    break;
                }
                std::thread::sleep(MOUSE_CHECK);
            }
        });
    if let Err(error) = spawned {
        log::warn!("cannot look for a mouse in the demo: {error}");
    }
}
