//! Walking into props pushes them.
//!
//! Against the player every prop acts as if it had infinite mass (the player's `Dominance`),
//! so the body alone never moves one. Instead, while the player walks towards a prop it
//! touches, a limited force pushes it along the walking direction towards `push_speed`.
//! Whether that beats the prop's friction on the floor depends on its mass: a chair slides, a
//! heavy cabinet stays put. The force acts low on the prop, like a foot or knee shoving it,
//! so it slides rather than tips. The player slows down while pushing, and while carrying or
//! dragging.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;

use super::hold::{Held, HoldMode};
use super::settings::InteractionSettings;
use crate::player::{LookAngles, Move, Player, SpeedFactor, ViewMode};
use crate::props::Prop;

/// How directly the player must walk towards a prop to push it: cosine of the largest angle
/// between the walking direction and the direction to the prop (0.5 = 60°).
const PUSH_ALIGNMENT: f32 = 0.5;
/// Stick or key input below this counts as standing still.
const MIN_INPUT: f32 = 0.1;
/// How quickly a pushed prop is brought to `push_speed` (1/s); the force stays below
/// `push_force`.
const PUSH_RESPONSE: f32 = 10.0;
/// Height of the push above the prop's lowest point (m), but never above its centre of mass.
const PUSH_HEIGHT: f32 = 0.1;

pub(super) fn plugin(app: &mut App) {
    app.register_required_components::<Player, CollidingEntities>()
        .add_systems(FixedUpdate, push_props);
}

fn push_props(
    settings: Res<InteractionSettings>,
    view: Res<ViewMode>,
    movement: Single<&Action<Move>>,
    player: Single<(&Position, &LookAngles, &CollidingEntities, &mut SpeedFactor), With<Player>>,
    colliders: Query<&ColliderOf>,
    bounds: Query<&ColliderAabb>,
    mut props: Query<
        (
            Forces,
            &ComputedMass,
            &ComputedCenterOfMass,
            &RigidBodyColliders,
        ),
        (With<Prop>, Without<Held>, Without<Player>),
    >,
    held: Query<&Held>,
) {
    let (player_position, look, touching, mut speed_factor) = player.into_inner();

    let mut factor: f32 = match held.iter().next().map(|held| held.mode) {
        Some(HoldMode::Carry) => settings.carry_speed_factor,
        Some(HoldMode::Drag | HoldMode::Slide) => settings.drag_speed_factor,
        None => 1.0,
    };

    // The iso view steers relative to its camera; pushing is left out there.
    let input = movement.clamp_length_max(1.0);
    if *view != ViewMode::Isometric && input.length() > MIN_INPUT {
        let walk =
            (Quat::from_rotation_y(look.yaw) * Vec3::new(input.x, 0.0, -input.y)).normalize();
        let mut pushed: Vec<Entity> = Vec::new();
        for &collider in touching.iter() {
            let Ok(ColliderOf { body }) = colliders.get(collider) else {
                continue;
            };
            if pushed.contains(body) {
                continue;
            }
            let Ok((mut forces, mass, center_of_mass, prop_colliders)) = props.get_mut(*body)
            else {
                continue;
            };
            let center = forces.position() + forces.rotation() * center_of_mass.0;
            let towards = (center - player_position.0).with_y(0.0).normalize_or_zero();
            if walk.dot(towards) < PUSH_ALIGNMENT {
                continue;
            }
            pushed.push(*body);

            let speed = forces.linear_velocity().dot(walk);
            let force = push_force(mass.value(), speed, &settings);
            if force <= 0.0 {
                continue;
            }
            let bottom = prop_colliders
                .iter()
                .filter_map(|collider| bounds.get(collider).ok())
                .map(|aabb| aabb.min.y)
                .fold(f32::INFINITY, f32::min);
            let height = (bottom + PUSH_HEIGHT).min(center.y);
            forces.apply_force_at_point(walk * force, center.with_y(height));
        }
        if !pushed.is_empty() {
            factor = factor.min(settings.push_speed_factor);
        }
    }

    speed_factor.set_if_neq(SpeedFactor(factor));
}

/// Force along the walking direction on a prop that moves at `speed` along it: enough to
/// bring it to `push_speed` quickly, but at most `push_force`.
fn push_force(mass: f32, speed: f32, settings: &InteractionSettings) -> f32 {
    (mass * (settings.push_speed - speed) * PUSH_RESPONSE).clamp(0.0, settings.push_force)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_force_is_capped_and_stops_at_push_speed() {
        let settings = InteractionSettings::default();
        assert_eq!(push_force(500.0, 0.0, &settings), settings.push_force);
        assert_eq!(push_force(6.0, settings.push_speed, &settings), 0.0);
        assert_eq!(push_force(6.0, settings.push_speed + 1.0, &settings), 0.0);
        assert!(push_force(6.0, 0.0, &settings) < settings.push_force);
    }
}
