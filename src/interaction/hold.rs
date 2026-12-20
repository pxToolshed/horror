//! Grabbing, holding and throwing props.
//!
//! E grabs the prop in view ([`AimTarget`]) and lets go of it again. Props up to
//! `carry_mass_limit` are carried: they float without gravity towards a point in front of the
//! eyes and follow the view. Heavier ones are dragged: a limited, damped spring pulls the point
//! where they were grabbed towards the view, gravity stays on, so they tip and slide over the
//! floor but can't be lifted. Either way the prop collides with the world but not with the
//! player (see [`GameLayer::Held`]), and it is let go when it gets stuck too far behind. After
//! letting go (or throwing) it keeps passing through the player until it is clear of them.
//!
//! Buttons and levers ([`SignalSource`]) are not grabbed: E activates them.
//!
//! Drawers slide along their rail instead: the hand pulls the grabbed point along it, up to the
//! end stops (see `drawers`).
//!
//! Left click throws a carried prop along the view; it carries [`Thrown`] while it flies.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;

use super::aim::{AimTarget, eye_position};
use super::settings::InteractionSettings;
use crate::drawers::{Drawer, Rail, SlideDrawers};
use crate::player::{Grab, Player, PlayerCamera, Throw, ViewMode};
use crate::props::{GameLayer, Thrown};
use crate::signals::{Activate, SignalSource};

pub(super) fn plugin(app: &mut App) {
    app.add_observer(grab_or_let_go)
        .add_observer(throw)
        .add_systems(
            Update,
            let_go_in_isometric_view.run_if(resource_changed::<ViewMode>),
        )
        .add_systems(
            FixedUpdate,
            (
                slide_held_drawer.before(SlideDrawers),
                hold_props,
                settle_thrown_props,
                collide_once_clear,
            ),
        );
}

/// Extra room around the player before a let-go prop collides with them again (m).
const CLEARANCE: f32 = 0.05;
/// How long a held prop may stay too far from where it should be before it is let go (s).
const STUCK_SECS: f32 = 0.3;

/// On a prop the player is holding.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct Held {
    pub mode: HoldMode,
    /// The grab point, relative to the body's position and rotation.
    anchor: Vec3,
    /// How far in front of the eyes the prop is held (m).
    distance: f32,
    /// How long the prop has been too far from where it should be (s).
    stuck_secs: f32,
}

impl Held {
    /// Whether the prop has been further than `drop_distance` from where it should be for
    /// [`STUCK_SECS`]: it got caught behind something. A quick turn of the view alone does
    /// not count, the prop catches up in time.
    fn stuck(&mut self, offset: Vec3, drop_distance: f32, delta_secs: f32) -> bool {
        if offset.length() > drop_distance {
            self.stuck_secs += delta_secs;
        } else {
            self.stuck_secs = 0.0;
        }
        self.stuck_secs > STUCK_SECS
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HoldMode {
    /// Floats in front of the camera, can be thrown.
    Carry,
    /// Too heavy to lift: pulled over the floor at the grab point.
    Drag,
    /// A drawer: pulled along its rail.
    Slide,
}

impl HoldMode {
    fn for_mass(mass: f32, settings: &InteractionSettings) -> Self {
        if mass <= settings.carry_mass_limit {
            HoldMode::Carry
        } else {
            HoldMode::Drag
        }
    }
}

fn grab_or_let_go(
    _: On<Start<Grab>>,
    mut commands: Commands,
    settings: Res<InteractionSettings>,
    target: Res<AimTarget>,
    held: Query<Entity, With<Held>>,
    bodies: Query<(&Position, &Rotation, &ComputedMass, Has<Drawer>)>,
    body_colliders: Query<&RigidBodyColliders>,
    sources: Query<(), With<SignalSource>>,
    player: Single<&GlobalTransform, With<Player>>,
) {
    if let Some(entity) = held.iter().next() {
        let_go(&mut commands, entity);
        return;
    }
    let Some(aimed) = target.0 else {
        return;
    };
    if sources.contains(aimed.body) {
        commands.trigger(Activate { entity: aimed.body });
        return;
    }
    let Ok((position, rotation, mass, is_drawer)) = bodies.get(aimed.body) else {
        return;
    };
    let mode = if is_drawer {
        HoldMode::Slide
    } else {
        HoldMode::for_mass(mass.value(), &settings)
    };
    let distance = match mode {
        HoldMode::Carry => settings.hold_distance,
        HoldMode::Drag | HoldMode::Slide => aimed.point.distance(eye_position(&player)),
    };
    let mut entity = commands.entity(aimed.body);
    entity
        .insert(Held {
            mode,
            anchor: rotation.0.inverse() * (aimed.point - position.0),
            distance,
            stuck_secs: 0.0,
        })
        .remove::<(Thrown, LetGo)>();
    if mode == HoldMode::Carry {
        entity.insert((
            GravityScale(0.0),
            AngularDamping(settings.carry_angular_damping),
        ));
    }
    for collider in body_colliders.get(aimed.body).into_iter().flatten() {
        commands.entity(collider).insert(GameLayer::held());
    }
}

/// Lets go of a prop. It keeps passing through the player until it is clear of them (see
/// [`collide_once_clear`]).
fn let_go(commands: &mut Commands, entity: Entity) {
    commands
        .entity(entity)
        .remove::<(Held, GravityScale, AngularDamping)>()
        .insert(LetGo);
}

/// On a prop that was let go but still passes through the player. Colliding again while
/// overlapping would shove the player away hard (props dominate the player), so the prop only
/// collides with them again once it no longer overlaps them.
#[derive(Component, Debug, Clone, Copy)]
struct LetGo;

fn collide_once_clear(
    mut commands: Commands,
    props: Query<(Entity, &RigidBodyColliders), With<LetGo>>,
    bounds: Query<&ColliderAabb>,
    player: Single<&ColliderAabb, With<Player>>,
) {
    let player = player.grow(Vec3::splat(CLEARANCE));
    for (entity, colliders) in &props {
        let overlaps = colliders
            .iter()
            .filter_map(|collider| bounds.get(collider).ok())
            .any(|aabb| aabb.intersects(&player));
        if overlaps {
            continue;
        }
        commands.entity(entity).remove::<LetGo>();
        for collider in colliders.iter() {
            commands.entity(collider).insert(CollisionLayers::default());
        }
    }
}

fn throw(
    _: On<Start<Throw>>,
    mut commands: Commands,
    settings: Res<InteractionSettings>,
    held: Query<(Entity, &Held, &ComputedMass)>,
    mut velocities: Query<&mut LinearVelocity>,
    camera: Single<&GlobalTransform, With<PlayerCamera>>,
    player: Single<Entity, With<Player>>,
) {
    let Some((entity, held, mass)) = held.iter().next() else {
        return;
    };
    if held.mode != HoldMode::Carry {
        return;
    }
    let_go(&mut commands, entity);
    let speed = throw_speed(mass.value(), &settings);
    if let Ok(mut velocity) = velocities.get_mut(entity) {
        velocity.0 = camera.forward() * speed;
    }
    commands.entity(entity).insert(Thrown { by: *player });
}

/// Speed of a thrown prop: the throw impulse over its mass, capped.
fn throw_speed(mass: f32, settings: &InteractionSettings) -> f32 {
    (settings.throw_impulse / mass.max(f32::EPSILON)).min(settings.throw_max_speed)
}

fn let_go_in_isometric_view(
    mut commands: Commands,
    view: Res<ViewMode>,
    held: Query<Entity, With<Held>>,
) {
    if *view != ViewMode::Isometric {
        return;
    }
    for entity in &held {
        let_go(&mut commands, entity);
    }
}

fn hold_props(
    mut commands: Commands,
    settings: Res<InteractionSettings>,
    gravity: Res<Gravity>,
    player: Single<&GlobalTransform, With<Player>>,
    camera: Single<&GlobalTransform, With<PlayerCamera>>,
    time: Res<Time>,
    mut held: Query<
        (
            Entity,
            &mut Held,
            &ComputedMass,
            &ComputedCenterOfMass,
            Forces,
        ),
        Without<Drawer>,
    >,
) {
    let eye = eye_position(&player);
    let forward = camera.forward();
    for (entity, mut held, mass, center_of_mass, mut forces) in &mut held {
        let target = eye + forward * held.distance;
        let position = forces.position();
        let rotation = forces.rotation();
        match held.mode {
            HoldMode::Carry => {
                let center = position + rotation * center_of_mass.0;
                let offset = target - center;
                if held.stuck(offset, settings.carry_drop_distance, time.delta_secs()) {
                    let_go(&mut commands, entity);
                    continue;
                }
                *forces.linear_velocity_mut() =
                    (offset * settings.carry_stiffness).clamp_length_max(settings.carry_max_speed);
            }
            HoldMode::Drag => {
                let anchor = position + rotation * held.anchor;
                let offset = target - anchor;
                if held.stuck(offset, settings.drag_drop_distance, time.delta_secs()) {
                    let_go(&mut commands, entity);
                    continue;
                }
                let weight = mass.value() * gravity.0.length();
                let force = drag_force(offset, forces.velocity_at_point(anchor), weight, &settings);
                forces.apply_force_at_point(force, anchor);
            }
            // Only drawers, see `slide_held_drawer`.
            HoldMode::Slide => {}
        }
    }
}

/// Pulls the held drawer along its rail, so the grabbed point follows the view.
fn slide_held_drawer(
    mut commands: Commands,
    settings: Res<InteractionSettings>,
    player: Single<&GlobalTransform, With<Player>>,
    camera: Single<&GlobalTransform, With<PlayerCamera>>,
    time: Res<Time>,
    mut held: Query<(Entity, &mut Held, &mut Drawer, &Rail, &Position, &Rotation)>,
) {
    for (entity, mut held, mut drawer, rail, position, rotation) in &mut held {
        let target = eye_position(&player) + camera.forward() * held.distance;
        let offset = target - (position.0 + rotation.0 * held.anchor);
        if held.stuck(offset, settings.drag_drop_distance, time.delta_secs()) {
            let_go(&mut commands, entity);
            continue;
        }
        drawer.speed = drawer_speed(offset.dot(rail.axis), &settings);
        drawer.glide_damping = settings.drawer_glide_damping;
    }
}

/// Speed of a held drawer whose grabbed point is `distance` behind the hand along the rail.
fn drawer_speed(distance: f32, settings: &InteractionSettings) -> f32 {
    (distance * settings.drawer_stiffness)
        .clamp(-settings.drawer_max_speed, settings.drawer_max_speed)
}

/// Pull on a dragged prop's grab point: a damped spring, capped, and never strong enough
/// upwards to lift the prop.
fn drag_force(offset: Vec3, velocity: Vec3, weight: f32, settings: &InteractionSettings) -> Vec3 {
    let mut force = (offset * settings.drag_stiffness - velocity * settings.drag_damping)
        .clamp_length_max(settings.drag_max_force);
    force.y = force.y.min(weight * settings.drag_lift);
    force
}

fn settle_thrown_props(
    mut commands: Commands,
    settings: Res<InteractionSettings>,
    thrown: Query<(Entity, &LinearVelocity), With<Thrown>>,
) {
    for (entity, velocity) in &thrown {
        if velocity.length() < settings.thrown_min_speed {
            commands.entity(entity).remove::<Thrown>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_props_are_carried_heavy_ones_dragged() {
        let settings = InteractionSettings::default();
        assert_eq!(
            HoldMode::for_mass(settings.carry_mass_limit, &settings),
            HoldMode::Carry
        );
        assert_eq!(
            HoldMode::for_mass(settings.carry_mass_limit + 1.0, &settings),
            HoldMode::Drag
        );
    }

    #[test]
    fn light_props_fly_faster_but_capped() {
        let settings = InteractionSettings::default();
        assert!(throw_speed(8.0, &settings) < throw_speed(4.0, &settings));
        assert_eq!(throw_speed(0.1, &settings), settings.throw_max_speed);
    }

    #[test]
    fn drawers_follow_the_hand_at_a_limited_speed() {
        let settings = InteractionSettings::default();
        assert_eq!(drawer_speed(0.0, &settings), 0.0);
        assert!(drawer_speed(0.02, &settings) > 0.0);
        assert_eq!(drawer_speed(-5.0, &settings), -settings.drawer_max_speed);
    }

    #[test]
    fn dragging_never_lifts() {
        let settings = InteractionSettings::default();
        let weight = 40.0 * 9.81;
        let force = drag_force(Vec3::Y * 10.0, Vec3::ZERO, weight, &settings);
        assert!(force.y <= weight * settings.drag_lift + 1e-3);
        assert!(force.y < weight);
        let force = drag_force(Vec3::X * 10.0, Vec3::ZERO, weight, &settings);
        assert!((force.length() - settings.drag_max_force).abs() < 1e-3);
    }
}
