//! Signal sources in the level: buttons and levers that send a [`Signal`] when activated.
//!
//! `models` turns nodes with a `"trigger": "<channel>"` key into sources (bodies of their own,
//! like drawers, so the player can aim at them); `interaction` activates the one in view with E,
//! game code with `commands.trigger(Activate { entity })`.
//!
//! - A button sends a pulse and moves in along its local -Z and back out.
//! - A lever sends its new state (on/off) and swings about its local X axis, around the node's
//!   origin (put the origin at the hinge). It is modelled in its starting position; "on" lies
//!   [`LEVER_ANGLE`] further around +X (right-hand rule) than "off".
//!
//! `once` lets a source work only the first time; `delay` sends its signal that many seconds
//! after it was used (it moves at once).

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::prelude::*;
use serde::Deserialize;

use super::Signal;
use crate::level::LoadLevel;

/// How far a button moves in when pressed (m).
const BUTTON_DEPTH: f32 = 0.008;
/// How long a press takes, in and back out (s).
const BUTTON_SECS: f32 = 0.25;
/// Angle between a lever's off and on positions (radians).
const LEVER_ANGLE: f32 = 70.0 * PI / 180.0;
/// How long a lever takes from one position to the other (s).
const LEVER_SECS: f32 = 0.3;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<SignalSource>()
        .init_resource::<Pending>()
        .add_observer(remember_rest)
        .add_observer(activate)
        .add_observer(forget_pending)
        .add_systems(Update, (send_pending, move_sources));
}

/// A button or lever that sends signals on its channel when activated (see the module docs).
#[derive(Component, Reflect, Debug, Clone, PartialEq)]
#[reflect(Component)]
#[require(RigidBody::Kinematic)]
pub struct SignalSource {
    pub channel: String,
    pub kind: SourceKind,
    /// A lever's position: on or off. Buttons don't use it.
    pub on: bool,
    /// Works only the first time.
    pub once: bool,
    /// Seconds between using it and its signal.
    pub delay: f32,
    /// Whether it was used at least once.
    pub used: bool,
}

impl SignalSource {
    pub fn new(channel: impl Into<String>, kind: SourceKind) -> Self {
        Self {
            channel: channel.into(),
            kind,
            on: false,
            once: false,
            delay: 0.0,
            used: false,
        }
    }
}

#[derive(Reflect, Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Sends a pulse.
    #[default]
    Button,
    /// Sends its new state.
    Lever,
}

/// Uses a source, as if the player pressed it.
#[derive(EntityEvent, Debug, Clone, Copy)]
pub struct Activate {
    pub entity: Entity,
}

/// Where a source rests and how it moves.
#[derive(Component, Debug, Clone, Copy)]
struct Motion {
    /// Its transform as modelled.
    rest: Transform,
    /// The lever's position as modelled.
    started_on: bool,
    /// Seconds since the button was pressed, while it moves.
    pressed: Option<f32>,
    /// The lever's angle away from where it was modelled (radians).
    angle: f32,
}

/// Signals waiting for their source's delay.
#[derive(Resource, Debug, Default)]
struct Pending(Vec<(f32, Signal)>);

fn remember_rest(
    add: On<Add<SignalSource>>,
    mut commands: Commands,
    sources: Query<(&SignalSource, &Transform)>,
) {
    let Ok((source, transform)) = sources.get(add.entity) else {
        return;
    };
    commands.entity(add.entity).insert(Motion {
        rest: *transform,
        started_on: source.on,
        pressed: None,
        angle: 0.0,
    });
}

fn activate(
    activate: On<Activate>,
    mut commands: Commands,
    mut sources: Query<(&mut SignalSource, Option<&mut Motion>)>,
    mut pending: ResMut<Pending>,
) {
    let Ok((mut source, motion)) = sources.get_mut(activate.entity) else {
        return;
    };
    if source.once && source.used {
        return;
    }
    source.used = true;
    let signal = match source.kind {
        SourceKind::Button => {
            if let Some(mut motion) = motion {
                motion.pressed = Some(0.0);
            }
            Signal::pulse(&source.channel)
        }
        SourceKind::Lever => {
            source.on = !source.on;
            Signal::state(&source.channel, source.on)
        }
    };
    if source.delay > 0.0 {
        pending.0.push((source.delay, signal));
    } else {
        commands.trigger(signal);
    }
}

fn send_pending(mut commands: Commands, time: Res<Time>, mut pending: ResMut<Pending>) {
    if pending.0.is_empty() {
        return;
    }
    let delta = time.delta_secs();
    pending.0.retain_mut(|(remaining, signal)| {
        *remaining -= delta;
        if *remaining > 0.0 {
            return true;
        }
        commands.trigger(signal.clone());
        false
    });
}

fn forget_pending(_: On<LoadLevel>, mut pending: ResMut<Pending>) {
    pending.0.clear();
}

fn move_sources(time: Res<Time>, mut sources: Query<(&SignalSource, &mut Motion, &mut Transform)>) {
    let delta = time.delta_secs();
    for (source, mut motion, mut transform) in &mut sources {
        let wanted = match source.kind {
            SourceKind::Button => {
                let Some(secs) = motion.pressed.as_mut() else {
                    continue;
                };
                *secs += delta;
                let depth = button_depth(*secs);
                if *secs >= BUTTON_SECS {
                    motion.pressed = None;
                }
                let rest = motion.rest;
                rest.with_translation(rest.translation + rest.rotation * Vec3::NEG_Z * depth)
            }
            SourceKind::Lever => {
                let target = lever_angle(motion.started_on, source.on);
                if motion.angle == target {
                    continue;
                }
                let step = LEVER_ANGLE / LEVER_SECS * delta;
                motion.angle += (target - motion.angle).clamp(-step, step);
                let rest = motion.rest;
                rest.with_rotation(rest.rotation * Quat::from_rotation_x(motion.angle))
            }
        };
        transform.set_if_neq(wanted);
    }
}

/// How far a button is pushed in `secs` after it was pressed: in and back out.
fn button_depth(secs: f32) -> f32 {
    if secs >= BUTTON_SECS {
        return 0.0;
    }
    BUTTON_DEPTH * (PI * secs / BUTTON_SECS).sin()
}

/// A lever's angle away from its modelled position (radians).
fn lever_angle(started_on: bool, on: bool) -> f32 {
    match (started_on, on) {
        (false, true) => LEVER_ANGLE,
        (true, false) => -LEVER_ANGLE,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;

    use super::*;

    #[derive(Resource, Default)]
    struct Heard(Vec<Signal>);

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .init_resource::<Heard>()
            .add_plugins(super::super::plugin)
            .add_observer(|signal: On<Signal>, mut heard: ResMut<Heard>| {
                heard.0.push(signal.clone());
            });
        app.update();
        app
    }

    /// Uses a source and lets its signal go out (it is sent through commands).
    fn use_source(app: &mut App, entity: Entity) {
        app.world_mut().trigger(Activate { entity });
        app.world_mut().flush();
    }

    fn heard(app: &App) -> Vec<Signal> {
        app.world().resource::<Heard>().0.clone()
    }

    #[test]
    fn buttons_pulse_and_levers_switch() {
        let mut app = app();
        let button = app
            .world_mut()
            .spawn(SignalSource::new("a", SourceKind::Button))
            .id();
        let lever = app
            .world_mut()
            .spawn(SignalSource::new("b", SourceKind::Lever))
            .id();
        use_source(&mut app, button);
        use_source(&mut app, lever);
        use_source(&mut app, lever);
        assert_eq!(
            heard(&app),
            [
                Signal::pulse("a"),
                Signal::state("b", true),
                Signal::state("b", false)
            ]
        );
    }

    #[test]
    fn once_works_only_the_first_time() {
        let mut app = app();
        let lever = app
            .world_mut()
            .spawn(SignalSource {
                once: true,
                ..SignalSource::new("a", SourceKind::Lever)
            })
            .id();
        use_source(&mut app, lever);
        use_source(&mut app, lever);
        assert_eq!(heard(&app), [Signal::state("a", true)]);
    }

    #[test]
    fn delayed_signals_come_later() {
        let mut app = app();
        let button = app
            .world_mut()
            .spawn(SignalSource {
                delay: 0.2,
                ..SignalSource::new("a", SourceKind::Button)
            })
            .id();
        use_source(&mut app, button);
        app.update();
        assert!(heard(&app).is_empty());
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(heard(&app), [Signal::pulse("a")]);
    }

    #[test]
    fn button_goes_in_and_back_out() {
        assert_eq!(button_depth(0.0), 0.0);
        assert!((button_depth(BUTTON_SECS / 2.0) - BUTTON_DEPTH).abs() < 1e-6);
        assert_eq!(button_depth(BUTTON_SECS), 0.0);
    }

    #[test]
    fn lever_swings_to_the_other_position_and_back() {
        let mut app = app();
        let lever = app
            .world_mut()
            .spawn((
                Transform::default(),
                SignalSource::new("a", SourceKind::Lever),
            ))
            .id();
        app.update();
        use_source(&mut app, lever);
        for _ in 0..10 {
            app.update();
        }
        let rotation = app.world().get::<Transform>(lever).unwrap().rotation;
        assert!(rotation.angle_between(Quat::from_rotation_x(LEVER_ANGLE)) < 1e-4);
        assert_eq!(lever_angle(true, false), -LEVER_ANGLE);
        assert_eq!(lever_angle(true, true), 0.0);
    }
}
