//! One change the pages make to the settings of a profile. Applied to a copy
//! of the settings, so the library's checks decide what is allowed.

use std::time::Duration;

use konectl::{Effect, LedTimeout, LiftOff, PollingRate, ProfileSettings, Rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// Sets the DPI of a stage (1–5), or disables it with `None`.
    Dpi {
        stage: u8,
        dpi: Option<u16>,
    },
    DpiAuto {
        stage: u8,
        auto: bool,
    },
    ActiveStage(u8),
    PollingRate(PollingRate),
    LiftOff(LiftOff),
    AngleSnapping(bool),
    LedTimeout(LedTimeout),
    /// The minutes of the LED time-out; the effect after it stays (off if
    /// there was no time-out).
    LedTimeoutMinutes(u8),
    Effect(Effect),
    Brightness(u8),
    Speed(u8),
    Left(Rgb),
    Right(Rgb),
    LeftIntensity(u8),
    RightIntensity(u8),
}

/// How long the worker waits for more edits after a click before it writes.
const CLICK_SETTLE: Duration = Duration::from_millis(120);
/// The same for a number being typed: every key press that gives a valid
/// number is an edit, and the digits before the last are not meant.
const TYPING_SETTLE: Duration = Duration::from_millis(1500);

impl Edit {
    pub fn apply(self, settings: &mut ProfileSettings) -> konectl::Result<()> {
        let sensor = &mut settings.sensor;
        let lighting = &mut settings.lighting;
        match self {
            Self::Dpi { stage, dpi } => sensor.set_dpi(stage, dpi),
            Self::DpiAuto { stage, auto } => sensor.set_dpi_auto(stage, auto),
            Self::ActiveStage(stage) => sensor.set_active_stage(stage),
            Self::PollingRate(rate) => {
                sensor.set_polling_rate(rate);
                Ok(())
            }
            Self::LiftOff(distance) => sensor.set_lift_off(distance),
            Self::AngleSnapping(enabled) => {
                sensor.set_angle_snapping(enabled);
                Ok(())
            }
            Self::LedTimeout(timeout) => sensor.set_led_timeout(timeout),
            Self::LedTimeoutMinutes(minutes) => {
                let effect: Effect = match sensor.led_timeout() {
                    LedTimeout::Never => Effect::Off,
                    LedTimeout::After { effect, .. } => effect,
                };
                sensor.set_led_timeout(LedTimeout::After { minutes, effect })
            }
            Self::Effect(effect) => lighting.set_effect(effect),
            Self::Brightness(percent) => lighting.set_brightness(percent),
            Self::Speed(speed) => lighting.set_speed(speed),
            Self::Left(colour) => {
                lighting.set_left(colour);
                Ok(())
            }
            Self::Right(colour) => {
                lighting.set_right(colour);
                Ok(())
            }
            Self::LeftIntensity(percent) => lighting.set_left_intensity(percent),
            Self::RightIntensity(percent) => lighting.set_right_intensity(percent),
        }
    }

    /// How long to wait for further edits before writing this one.
    pub fn settle(self) -> Duration {
        match self {
            Self::Dpi { dpi: Some(_), .. } | Self::LedTimeoutMinutes(_) => TYPING_SETTLE,
            _ => CLICK_SETTLE,
        }
    }

    /// The setting this edit changes: a later edit of the same one replaces
    /// it (a DPI typed digit by digit).
    fn slot(self) -> (std::mem::Discriminant<Self>, u8) {
        let stage: u8 = match self {
            Self::Dpi { stage, .. } | Self::DpiAuto { stage, .. } => stage,
            _ => 0,
        };
        (std::mem::discriminant(&self), stage)
    }

    /// What the edit set, for people: "Stage 2: 900 DPI".
    pub fn describe(self) -> String {
        let on_off = |on: bool| if on { "on" } else { "off" };
        match self {
            Self::Dpi {
                stage,
                dpi: Some(dpi),
            } => format!("Stage {stage}: {dpi} DPI"),
            Self::Dpi { stage, dpi: None } => format!("Stage {stage}: not in the cycle"),
            Self::DpiAuto { stage, auto } => format!("Stage {stage}: auto-adjust {}", on_off(auto)),
            Self::ActiveStage(stage) => format!("Stage {stage} is the current stage"),
            Self::PollingRate(rate) => format!("Polling rate: {rate}"),
            Self::LiftOff(distance) => format!("Lift-off distance: {distance}"),
            Self::AngleSnapping(on) => format!("Angle snapping {}", on_off(on)),
            Self::LedTimeout(LedTimeout::Never) => "No other lighting when idle".to_owned(),
            Self::LedTimeout(LedTimeout::After { minutes, effect }) => {
                format!("When idle: {} after {minutes} min", effect_name(effect))
            }
            Self::LedTimeoutMinutes(minutes) => format!("When idle: after {minutes} min"),
            Self::Effect(effect) => format!("Effect: {}", effect_name(effect)),
            Self::Brightness(percent) => format!("Brightness: {percent} %"),
            Self::Speed(speed) => format!("Speed: {speed}"),
            Self::Left(colour) => format!("Left colour: {colour}"),
            Self::Right(colour) => format!("Right colour: {colour}"),
            Self::LeftIntensity(percent) => format!("Left intensity: {percent} %"),
            Self::RightIntensity(percent) => format!("Right intensity: {percent} %"),
        }
    }
}

/// An effect as the Lighting page names it.
fn effect_name(effect: Effect) -> String {
    match effect {
        Effect::Aimo => "AIMO".to_owned(),
        other => {
            let name: String = other.to_string();
            let mut chars = name.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        }
    }
}

/// What a batch of edits set, for people: one or two settings by name,
/// more by their number; the profile when they all are of one. `None` for
/// no edits.
pub fn summary(edits: &[(u8, Edit)]) -> Option<String> {
    // The last edit of each setting is the one that counts.
    let mut last: Vec<(u8, Edit)> = Vec::new();
    for &(profile, edit) in edits.iter().rev() {
        if !last
            .iter()
            .any(|(seen, other)| *seen == profile && other.slot() == edit.slot())
        {
            last.push((profile, edit));
        }
    }
    last.reverse();
    let (first_profile, _) = *last.first()?;
    let one_profile: bool = last.iter().all(|(profile, _)| *profile == first_profile);
    let what: String = match last.as_slice() {
        [(_, edit)] => edit.describe(),
        [(_, first), (_, second)] => format!("{}; {}", first.describe(), second.describe()),
        more => format!("{} settings changed", more.len()),
    };
    Some(if one_profile {
        format!("{what} (profile {first_profile})")
    } else {
        what
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::demo::DemoState;

    fn settings() -> ProfileSettings {
        DemoState::new().backup.profiles[0].settings
    }

    #[test]
    fn edits_go_through_the_library_checks() {
        let mut settings: ProfileSettings = settings();
        Edit::Dpi {
            stage: 5,
            dpi: Some(6400),
        }
        .apply(&mut settings)
        .expect("valid DPI");
        assert_eq!(settings.sensor.dpi(5).expect("stage"), Some(6400));
        assert!(
            Edit::Dpi {
                stage: 5,
                dpi: Some(6420)
            }
            .apply(&mut settings)
            .is_err()
        );
        // The active stage cannot be disabled.
        let active: u8 = settings.sensor.active_stage();
        assert!(
            Edit::Dpi {
                stage: active,
                dpi: None
            }
            .apply(&mut settings)
            .is_err()
        );
        Edit::Left(Rgb::new(1, 2, 3))
            .apply(&mut settings)
            .expect("colour");
        assert_eq!(settings.lighting.left(), Rgb::new(1, 2, 3));
    }

    #[test]
    fn typed_numbers_wait_longer_than_clicks() {
        assert!(
            Edit::Dpi {
                stage: 1,
                dpi: Some(800)
            }
            .settle()
                > Edit::AngleSnapping(true).settle()
        );
        assert_eq!(
            Edit::Dpi {
                stage: 1,
                dpi: None
            }
            .settle(),
            CLICK_SETTLE
        );
    }

    #[test]
    fn a_batch_of_edits_is_summed_up() {
        let typed = |dpi: u16| Edit::Dpi {
            stage: 2,
            dpi: Some(dpi),
        };
        assert_eq!(summary(&[]), None);
        // Typed digit by digit: only the last counts.
        assert_eq!(
            summary(&[(1, typed(50)), (1, typed(900))]).as_deref(),
            Some("Stage 2: 900 DPI (profile 1)")
        );
        assert_eq!(
            summary(&[(2, Edit::Effect(Effect::Aimo)), (2, Edit::Brightness(70))]).as_deref(),
            Some("Effect: AIMO; Brightness: 70 % (profile 2)")
        );
        assert_eq!(
            summary(&[
                (1, Edit::AngleSnapping(true)),
                (1, Edit::Speed(3)),
                (1, Edit::Left(Rgb::new(255, 0, 0))),
            ])
            .as_deref(),
            Some("3 settings changed (profile 1)")
        );
        assert_eq!(
            summary(&[(1, Edit::Speed(3)), (2, Edit::Speed(4))]).as_deref(),
            Some("Speed: 3; Speed: 4")
        );
        assert_eq!(
            Edit::Left(Rgb::new(255, 0, 0)).describe(),
            "Left colour: #ff0000"
        );
        assert_eq!(Edit::Effect(Effect::Wave).describe(), "Effect: Wave");
    }

    #[test]
    fn minutes_keep_the_effect_after_the_time_out() {
        let mut settings: ProfileSettings = settings();
        Edit::LedTimeout(LedTimeout::After {
            minutes: 5,
            effect: Effect::Breathing,
        })
        .apply(&mut settings)
        .expect("time-out");
        Edit::LedTimeoutMinutes(20)
            .apply(&mut settings)
            .expect("minutes");
        assert_eq!(
            settings.sensor.led_timeout(),
            LedTimeout::After {
                minutes: 20,
                effect: Effect::Breathing
            }
        );
    }
}
