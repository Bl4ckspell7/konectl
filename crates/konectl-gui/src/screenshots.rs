//! `konectl-gui --screenshots DIR` (feature `screenshots`): draws the screens
//! of the demo mouse into PPM files with the software renderer, without a
//! window. For the README, and for checking layouts.

use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle as _, PhysicalSize, Rgb8Pixel};

use crate::edit::Edit;
use crate::generated::{AppState, AppWindow};
use crate::ui::{self, Model};
use crate::worker::demo::{self, DemoConnector, DemoState};
use crate::worker::{Event, Request, Worker};

/// The window's preferred size.
const WIDTH: u32 = 1024;
const HEIGHT: u32 = 660;
const SCALE: f32 = 1.5;

struct Offscreen {
    window: Rc<MinimalSoftwareWindow>,
}

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
}

/// Draws every page and state into `directory`.
pub fn run(directory: &Path) -> Result<(), String> {
    fs::create_dir_all(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen {
        window: Rc::clone(&window),
    }))
    .map_err(|error| error.to_string())?;
    let ui = AppWindow::new().map_err(|error| error.to_string())?;
    window.dispatch_event(WindowEvent::ScaleFactorChanged {
        scale_factor: SCALE,
    });
    // Physical pixels: the logical window size times the scale.
    window.set_size(PhysicalSize::new(
        (WIDTH as f32 * SCALE) as u32,
        (HEIGHT as f32 * SCALE) as u32,
    ));
    ui.show().map_err(|error| error.to_string())?;
    let state = ui.global::<AppState>();
    state.set_demo(true);
    state.set_manual_commands(crate::access::manual_commands().into());
    ui::profiles::install_colours(&ui);

    let shot = |name: &str| save(&window, &directory.join(format!("{name}.ppm")));
    let mut model = Model::default();

    for (name, start) in [
        ("no-access", no_access()),
        ("searching", unplugged()),
        ("asleep", asleep()),
    ] {
        let (_, events) = demo_worker(start);
        apply_all(&ui, &mut model, events.take());
        shot(name)?;
    }
    let (mut worker, events) = demo_worker(DemoState::new());
    apply_all(&ui, &mut model, events.take());
    for (page, name) in ["performance", "lighting", "buttons", "device"]
        .into_iter()
        .enumerate()
    {
        state.set_page(i32::try_from(page).unwrap_or_default());
        shot(name)?;
    }
    ui.set_color_scheme(slint::language::ColorScheme::Dark);
    for (page, name) in ["lighting", "buttons"].into_iter().enumerate() {
        state.set_page(i32::try_from(page + 1).unwrap_or_default());
        shot(&format!("dark-{name}"))?;
    }
    ui.set_color_scheme(slint::language::ColorScheme::Light);

    // The layer while Easy-Shift is held.
    state.set_page(2);
    ui.global::<crate::generated::ButtonPage>()
        .set_easy_shift(true);
    ui::buttons::show(&ui, &mut model);
    shot("buttons-easy-shift")?;
    ui.global::<crate::generated::ButtonPage>()
        .set_easy_shift(false);
    ui::buttons::show(&ui, &mut model);

    state.set_page(0);
    worker.handle(
        Request::Edit {
            profile: 1,
            edit: Edit::Dpi {
                stage: 2,
                dpi: Some(900),
            },
        },
        Instant::now(),
    );
    apply_all(&ui, &mut model, events.take());
    shot("changed")?;

    apply_all(
        &ui,
        &mut model,
        vec![Event::Asleep, Event::ChangedElsewhere],
    );
    state.set_error(
        "Couldn't change the sensor settings: the mouse refused it. The page shows what the mouse has now."
            .into(),
    );
    shot("banners")?;

    // The smallest window, with all five profiles: nothing may be cut off.
    state.set_error("".into());
    apply_all(
        &ui,
        &mut model,
        vec![Event::Connected(Box::new(snapshot_with_five_profiles(
            &mut worker,
            &events,
        )))],
    );
    // Narrower than the sidebar's limit: an icon rail, cards stacked.
    resize(&window, NARROW_WIDTH, NARROW_HEIGHT);
    for (page, name) in ["performance", "lighting", "buttons", "device"]
        .into_iter()
        .enumerate()
    {
        state.set_page(i32::try_from(page).unwrap_or_default());
        shot(&format!("narrow-{name}"))?;
    }
    // Twice: the first size may switch the layout to its narrow form, which
    // lowers the minimum.
    for _ in 0..2 {
        resize(
            &window,
            ui.get_layout_min_width().ceil() as u32,
            ui.get_layout_min_height().ceil() as u32,
        );
    }
    log::info!(
        "smallest window: {} x {}",
        ui.get_layout_min_width(),
        ui.get_layout_min_height()
    );
    for (page, name) in ["performance", "lighting", "buttons", "device"]
        .into_iter()
        .enumerate()
    {
        state.set_page(i32::try_from(page).unwrap_or_default());
        shot(&format!("smallest-{name}"))?;
    }
    Ok(())
}

/// A narrow window, below the sidebar's limit.
const NARROW_WIDTH: u32 = 780;
const NARROW_HEIGHT: u32 = 620;

/// Sets the window's logical size, and lets it lay itself out for it.
fn resize(window: &MinimalSoftwareWindow, width: u32, height: u32) {
    window.set_size(PhysicalSize::new(
        (width as f32 * SCALE) as u32,
        (height as f32 * SCALE) as u32,
    ));
    // Runs the `changed width` handlers that pick the narrow layout.
    slint::platform::update_timers_and_animations();
    window.draw_if_needed(|_| {});
}

/// The demo mouse with two profiles added.
fn snapshot_with_five_profiles(worker: &mut Worker, events: &Events) -> crate::worker::Snapshot {
    for _ in 0..2 {
        worker.handle(Request::AddProfile { copy_from: 1 }, Instant::now());
    }
    events
        .take()
        .into_iter()
        .rev()
        .find_map(|event| match event {
            Event::Changed(change) => Some(change.snapshot),
            _ => None,
        })
        .expect("profiles added")
}

/// Collects a worker's events.
#[derive(Clone, Default)]
struct Events(Arc<Mutex<Vec<Event>>>);

impl Events {
    fn take(&self) -> Vec<Event> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn no_access() -> DemoState {
    let mut state = DemoState::new();
    state.accessible = false;
    state
}

fn unplugged() -> DemoState {
    let mut state = DemoState::new();
    state.plugged_in = false;
    state
}

/// The dongle is there, the mouse never answered.
fn asleep() -> DemoState {
    let mut state = DemoState::new();
    state.awake = false;
    state
}

/// A started worker on this demo mouse (without safety backups), and its
/// events.
fn demo_worker(start: DemoState) -> (Worker, Events) {
    let events = Events::default();
    let sink = events.clone();
    let mut worker = Worker::new(
        Box::new(DemoConnector::new(demo::shared(start))),
        None,
        Box::new(move |event| {
            sink.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event);
        }),
        Instant::now(),
    );
    worker.start(Instant::now());
    (worker, events)
}

fn apply_all(ui: &AppWindow, model: &mut Model, events: Vec<Event>) {
    for event in events {
        ui::app::apply(ui, model, event);
    }
}

/// Renders the window into a binary PPM file.
fn save(window: &MinimalSoftwareWindow, path: &Path) -> Result<(), String> {
    slint::platform::update_timers_and_animations();
    let size: PhysicalSize = window.window().size();
    let (width, height) = (size.width as usize, size.height as usize);
    let pixels: RefCell<Vec<Rgb8Pixel>> = RefCell::new(vec![Rgb8Pixel::default(); width * height]);
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels.borrow_mut(), width);
    });
    let mut file: Vec<u8> = format!("P6\n{width} {height}\n255\n").into_bytes();
    for pixel in pixels.borrow().iter() {
        file.extend_from_slice(&[pixel.r, pixel.g, pixel.b]);
    }
    fs::write(path, file).map_err(|error| format!("{}: {error}", path.display()))
}
