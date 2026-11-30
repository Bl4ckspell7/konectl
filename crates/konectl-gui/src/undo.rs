//! Undo: the states before the last changes, and what going back to one of
//! them needs. Only what the undone changes touched is written back, onto
//! what the mouse has now, so changes made meanwhile (the mouse's DPI button,
//! another program) stay. When the profiles themselves differ (after adding or
//! removing one), the whole state is restored.

use konectl::buttons::BUTTON_COUNT;
use konectl::settings::profile_color;
use konectl::{Backup, Buttons, Effect, Layer, Lighting, ProfileSettings, Rgb, Sensor};

/// How many changes can be undone.
const DEPTH: usize = 20;
/// Lighting bytes before the colours (effect, intensities, brightness, speed).
const LIGHTING_COLOURS: usize = 5;

/// The states before the last changes, newest last.
#[derive(Debug, Default)]
pub struct UndoStack {
    states: Vec<Backup>,
}

impl UndoStack {
    pub fn push(&mut self, state: Backup) {
        if self.states.len() == DEPTH {
            self.states.remove(0);
        }
        self.states.push(state);
    }

    pub fn pop(&mut self) -> Option<Backup> {
        self.states.pop()
    }

    pub fn clear(&mut self) {
        self.states.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }
}

/// One write that brings a profile back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The settings that differ between `now` and `before` go back to
    /// `before` (see [`merge`]).
    Settings {
        now: ProfileSettings,
        before: ProfileSettings,
    },
    Colour {
        profile: u8,
        colour: Option<Rgb>,
    },
    /// The functions that differ between `now` and `before` go back to
    /// `before` (see [`merge_buttons`]); a macro's keys do not, they cannot be
    /// read.
    Buttons {
        now: Buttons,
        before: Buttons,
    },
    Activate(u8),
}

/// What going back from `current` to `previous` needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// Profiles were added or removed: write it all back.
    Restore,
    /// Writes in this order (activating last, when everything is in place).
    Steps(Vec<Step>),
}

/// With AIMO the mouse reports the colours it shows, not the saved ones, and
/// for the battery indication it sets colours, brightness and speed to the
/// battery level itself: those are no difference.
fn lighting_differs(one: &Lighting, other: &Lighting) -> bool {
    if one.effect() == Effect::Aimo && other.effect() == Effect::Aimo {
        one.bytes()[..LIGHTING_COLOURS] != other.bytes()[..LIGHTING_COLOURS]
    } else if one.effect() == Effect::Battery && other.effect() == Effect::Battery {
        !one.matches_stored(other)
    } else {
        one != other
    }
}

/// Where brightness, speed and the colours start in the lighting bytes (see
/// `Lighting`): what the battery indication sets itself.
const BRIGHTNESS: usize = 3;

pub fn plan(current: &Backup, previous: &Backup) -> Plan {
    let numbers = |backup: &Backup| -> Vec<u8> {
        backup
            .profiles
            .iter()
            .map(|profile| profile.settings.profile())
            .collect()
    };
    if numbers(current) != numbers(previous) {
        return Plan::Restore;
    }
    let mut steps: Vec<Step> = Vec::new();
    for (now, before) in current.profiles.iter().zip(&previous.profiles) {
        match (now.buttons, before.buttons) {
            (Some(now), Some(before)) if now != before => steps.push(Step::Buttons { now, before }),
            (Some(_), Some(_)) | (None, None) => {}
            _ => return Plan::Restore,
        }
        if now.settings.sensor != before.settings.sensor
            || lighting_differs(&now.settings.lighting, &before.settings.lighting)
        {
            steps.push(Step::Settings {
                now: now.settings,
                before: before.settings,
            });
        }
        let colour: Option<Rgb> = profile_color(&before.entry);
        if profile_color(&now.entry) != colour {
            steps.push(Step::Colour {
                profile: before.settings.profile(),
                colour,
            });
        }
    }
    if current.active_profile != previous.active_profile {
        steps.push(Step::Activate(previous.active_profile));
    }
    Plan::Steps(steps)
}

/// `fresh` with the bytes that differ between `now` and `before` set back
/// to `before`; the first `limit` bytes only.
fn merge_bytes<const N: usize>(
    fresh: [u8; N],
    now: [u8; N],
    before: [u8; N],
    limit: usize,
) -> [u8; N] {
    let mut merged: [u8; N] = fresh;
    for (index, byte) in merged.iter_mut().enumerate().take(limit) {
        if now[index] != before[index] {
            *byte = before[index];
        }
    }
    merged
}

/// What the mouse has (`fresh`) with an undone change (`now` back to
/// `before`) applied.
pub fn merge(
    fresh: &ProfileSettings,
    now: &ProfileSettings,
    before: &ProfileSettings,
) -> ProfileSettings {
    let sensor = Sensor::from_bytes(merge_bytes(
        fresh.sensor.bytes(),
        now.sensor.bytes(),
        before.sensor.bytes(),
        usize::MAX,
    ));
    let lighting: Lighting = if lighting_differs(&now.lighting, &before.lighting) {
        let aimo: bool =
            now.lighting.effect() == Effect::Aimo && before.lighting.effect() == Effect::Aimo;
        let mut bytes = merge_bytes(
            fresh.lighting.bytes(),
            now.lighting.bytes(),
            before.lighting.bytes(),
            if aimo { LIGHTING_COLOURS } else { usize::MAX },
        );
        // The battery indication set brightness, speed and the colours
        // itself: what the mouse has now is not what was chosen, so they go
        // back too.
        if now.lighting.effect() == Effect::Battery {
            bytes[BRIGHTNESS..].copy_from_slice(&before.lighting.bytes()[BRIGHTNESS..]);
        }
        Lighting::from_bytes(bytes)
    } else {
        fresh.lighting
    };
    ProfileSettings { sensor, lighting }
}

/// What the mouse has (`fresh`) with the functions that differ between `now`
/// and `before` set back to `before`; `None` when one cannot be set that way
/// (then `before` is written as it is).
pub fn merge_buttons(fresh: &Buttons, now: &Buttons, before: &Buttons) -> Option<Buttons> {
    let mut merged: Buttons = *fresh;
    for layer in [Layer::Standard, Layer::EasyShift] {
        for button in 1..=BUTTON_COUNT {
            let old = before.action(button, layer).ok()?;
            if now.action(button, layer).ok()? != old {
                merged.set_action(button, layer, old).ok()?;
            }
        }
    }
    Some(merged)
}

#[cfg(test)]
mod tests {
    use konectl::settings::set_profile_color;

    use super::*;
    use crate::edit::Edit;
    use crate::worker::demo::DemoState;

    #[test]
    fn keeps_the_last_twenty_states() {
        let state: Backup = DemoState::new().backup;
        let mut stack = UndoStack::default();
        for active in 0..25u8 {
            let mut state: Backup = state.clone();
            state.active_profile = active;
            stack.push(state);
        }
        let mut popped: Vec<u8> = Vec::new();
        while let Some(state) = stack.pop() {
            popped.push(state.active_profile);
        }
        assert_eq!(popped.len(), DEPTH);
        assert_eq!(popped[0], 24);
        assert_eq!(popped[DEPTH - 1], 5);
        assert!(stack.is_empty());
    }

    #[test]
    fn plans_only_the_differences() {
        let previous: Backup = DemoState::new().backup;
        let mut current: Backup = previous.clone();
        Edit::Brightness(10)
            .apply(&mut current.profiles[1].settings)
            .expect("brightness");
        set_profile_color(&mut current.profiles[2].entry, None);
        current.active_profile = 3;
        assert_eq!(
            plan(&current, &previous),
            Plan::Steps(vec![
                Step::Settings {
                    now: current.profiles[1].settings,
                    before: previous.profiles[1].settings,
                },
                Step::Colour {
                    profile: 3,
                    colour: profile_color(&previous.profiles[2].entry),
                },
                Step::Activate(1),
            ])
        );
        assert_eq!(plan(&previous, &previous), Plan::Steps(Vec::new()));
    }

    #[test]
    fn other_profiles_need_a_restore() {
        let previous: Backup = DemoState::new().backup;
        let mut current: Backup = previous.clone();
        current.profiles.pop();
        assert_eq!(plan(&current, &previous), Plan::Restore);
    }

    #[test]
    fn undo_keeps_what_changed_meanwhile() {
        let before: ProfileSettings = DemoState::new().backup.profiles[0].settings;
        let mut now: ProfileSettings = before;
        Edit::Dpi {
            stage: 1,
            dpi: Some(400),
        }
        .apply(&mut now)
        .expect("dpi");
        Edit::Brightness(20).apply(&mut now).expect("brightness");
        // Meanwhile the DPI button switched stages and the speed changed.
        let mut fresh: ProfileSettings = now;
        Edit::ActiveStage(3).apply(&mut fresh).expect("stage");
        Edit::Speed(9).apply(&mut fresh).expect("speed");

        let merged: ProfileSettings = merge(&fresh, &now, &before);
        assert_eq!(
            merged.sensor.dpi(1).expect("stage"),
            before.sensor.dpi(1).expect("stage")
        );
        assert_eq!(merged.sensor.active_stage(), 3);
        assert_eq!(merged.lighting.brightness(), before.lighting.brightness());
        assert_eq!(merged.lighting.speed(), 9);
    }

    #[test]
    fn button_undo_keeps_other_buttons_changed_meanwhile() {
        let before: Buttons = DemoState::new().backup.profiles[0]
            .buttons
            .expect("buttons");
        let named = |name: &str| -> konectl::ButtonAction { name.parse().expect("named") };
        let mut now: Buttons = before;
        now.set_action(7, Layer::Standard, named("volume-up"))
            .expect("allowed");
        let mut fresh: Buttons = now;
        fresh
            .set_action(6, Layer::Standard, named("back"))
            .expect("allowed");

        let merged: Buttons = merge_buttons(&fresh, &now, &before).expect("merged");
        assert_eq!(
            merged.action(7, Layer::Standard).ok(),
            before.action(7, Layer::Standard).ok()
        );
        assert_eq!(merged.action(6, Layer::Standard).ok(), Some(named("back")));
    }

    #[test]
    fn aimo_colours_are_no_change() {
        let mut before: ProfileSettings = DemoState::new().backup.profiles[0].settings;
        Edit::Effect(Effect::Aimo)
            .apply(&mut before)
            .expect("effect");
        let mut now: ProfileSettings = before;
        Edit::PollingRate(konectl::PollingRate::Hz500)
            .apply(&mut now)
            .expect("rate");
        // The mouse showed other colours when it was read again.
        Edit::Left(Rgb::new(1, 2, 3))
            .apply(&mut now)
            .expect("colour");
        let mut previous: Backup = DemoState::new().backup;
        previous.profiles[0].settings = before;
        let mut current: Backup = previous.clone();
        current.profiles[0].settings = now;

        let Plan::Steps(steps) = plan(&current, &previous) else {
            panic!("no restore");
        };
        assert_eq!(steps.len(), 1);
        let mut fresh: ProfileSettings = now;
        Edit::Left(Rgb::new(9, 9, 9))
            .apply(&mut fresh)
            .expect("colour");
        let merged: ProfileSettings = merge(&fresh, &now, &before);
        assert_eq!(merged.lighting, fresh.lighting);
        assert_eq!(merged.sensor, before.sensor);
    }

    #[test]
    fn undoing_the_battery_indication_brings_back_what_it_changed() {
        let mut before: ProfileSettings = DemoState::new().backup.profiles[0].settings;
        Edit::Effect(Effect::Static)
            .apply(&mut before)
            .expect("effect");
        Edit::Brightness(100)
            .apply(&mut before)
            .expect("brightness");
        Edit::Speed(3).apply(&mut before).expect("speed");
        let mut now: ProfileSettings = before;
        Edit::Effect(Effect::Battery)
            .apply(&mut now)
            .expect("effect");
        // The mouse then showed the battery level (60 %) itself.
        let mut fresh: ProfileSettings = now;
        Edit::Brightness(60).apply(&mut fresh).expect("brightness");
        Edit::Speed(7).apply(&mut fresh).expect("speed");
        Edit::Left(Rgb::new(0xf9, 0xb9, 0x50))
            .apply(&mut fresh)
            .expect("colour");
        assert!(!lighting_differs(&now.lighting, &fresh.lighting));
        let merged: ProfileSettings = merge(&fresh, &now, &before);
        assert_eq!(merged.lighting, before.lighting);
    }
}
