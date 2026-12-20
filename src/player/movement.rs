//! Turns input into commands for the Tnua controller. Crouching also makes the body shorter;
//! the player only stands up again where there is room.
//!
//! The walking speed depends on the direction (forward, sideways, backward; see
//! `MovementSettings::speed_towards`). On the ground the velocity handed to Tnua starts from the
//! body's real velocity and moves towards the input by at most `acceleration` (speeding up) or
//! `deceleration` (slowing down, turning back) per second, so walls and props are respected.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;
use bevy_tnua::prelude::*;

use super::input::{Crouch, Jump, Move};
use super::settings::MovementSettings;
use super::view::{IsoCameraSettings, ViewMode};
use super::{
    CAPSULE_HALF_LENGTH, CAPSULE_RADIUS, CROUCHED_CAPSULE_HALF_LENGTH, ControlScheme, Crouching,
    LookAngles, Player, SpeedFactor, body_collider,
};
use crate::props::GameLayer;

/// The check for room to stand up uses a body this much thinner, so a wall the player touches
/// does not count as being in the way (m).
const STAND_UP_MARGIN: f32 = 0.02;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            update_crouching,
            resize_capsule,
            feed_controller.in_set(TnuaUserControlsSystems),
        )
            .chain(),
    );
}

fn update_crouching(
    crouch: Single<&Action<Crouch>>,
    spatial_query: SpatialQuery,
    player: Single<(Entity, &Transform, &mut Crouching), With<Player>>,
) {
    let (entity, transform, mut crouching) = player.into_inner();
    let crouched = ***crouch
        || (crouching.0 && !has_room_to_stand(&spatial_query, entity, transform.translation));
    crouching.set_if_neq(Crouching(crouched));
}

/// Whether nothing is in the space the body gains at the top when the player stands up.
fn has_room_to_stand(spatial_query: &SpatialQuery, player: Entity, crouched_centre: Vec3) -> bool {
    // The crouched body, moved up until its top is where the standing body's top will be.
    let shape = Collider::cylinder(
        CAPSULE_RADIUS - STAND_UP_MARGIN,
        (CROUCHED_CAPSULE_HALF_LENGTH + CAPSULE_RADIUS) * 2.0,
    );
    let rise = (CAPSULE_HALF_LENGTH - CROUCHED_CAPSULE_HALF_LENGTH) * 2.0;
    // Held props and allies do not collide with the player.
    let filter = SpatialQueryFilter::from_mask(GameLayer::Default).with_excluded_entities([player]);
    spatial_query
        .shape_intersections(
            &shape,
            crouched_centre + Vec3::Y * rise,
            Quat::IDENTITY,
            &filter,
        )
        .is_empty()
}

fn resize_capsule(player: Single<(&mut Collider, &Crouching), (With<Player>, Changed<Crouching>)>) {
    let (mut collider, crouching) = player.into_inner();
    let half_length = if crouching.0 {
        CROUCHED_CAPSULE_HALF_LENGTH
    } else {
        CAPSULE_HALF_LENGTH
    };
    *collider = body_collider(half_length);
}

fn feed_controller(
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    movement: Single<&Action<Move>>,
    jump: Single<&Action<Jump>>,
    settings: Res<MovementSettings>,
    player: Single<
        (
            &mut TnuaController<ControlScheme>,
            &LinearVelocity,
            &LookAngles,
            &SpeedFactor,
            &Crouching,
        ),
        With<Player>,
    >,
    view: Res<ViewMode>,
    iso: Res<IsoCameraSettings>,
) {
    let (mut controller, velocity, look, factor, crouching) = player.into_inner();
    let airborne = controller.is_airborne().unwrap_or(false);
    controller.initiate_action_feeding();

    let crouching = crouching.0;
    let input = movement.clamp_length_max(1.0);
    // Input relative to the view direction: y is forward (-Z in Bevy).
    // The shoulder camera looks the same way. In the iso view relative to the camera instead
    // (W = up on screen), aiming is separate.
    let yaw = match *view {
        ViewMode::FirstPerson | ViewMode::Shoulder => look.yaw,
        ViewMode::Isometric => iso.yaw,
    };
    let speed_factor = if crouching {
        settings.crouch_factor()
    } else {
        1.0
    } * factor.0;

    let speed = settings.speed_towards(input) * speed_factor;
    let target = Quat::from_rotation_y(yaw) * Vec3::new(input.x, 0.0, -input.y) * speed;
    // In the air Tnua's air acceleration limits steering on its own.
    let desired = if airborne {
        target
    } else {
        // The velocity only changes in physics steps: ramp by at least one of them, or the
        // ramp would be slower than set when frames are shorter than physics steps.
        let dt = time.delta_secs().max(fixed.timestep().as_secs_f32());
        ramp_velocity(
            velocity.with_y(0.0),
            target,
            settings.acceleration,
            settings.deceleration,
            dt,
        )
    };
    // Tnua multiplies the motion with its configured speed, the walking speed.
    let desired_motion = if settings.walk_speed > 0.0 {
        desired / settings.walk_speed
    } else {
        Vec3::ZERO
    };
    controller.basis = TnuaBuiltinWalk {
        desired_motion,
        ..Default::default()
    };

    // Tnua runs one action at a time; crouching wins, so there is no jumping while crouched.
    if crouching {
        controller.action(ControlScheme::Crouch(Default::default()));
    } else if settings.jump_enabled && ***jump {
        // Fed as long as the key is held; releasing early shortens the jump.
        controller.action(ControlScheme::Jump(Default::default()));
    }
}

/// Moves the horizontal velocity `current` towards `target` (m/s) by at most `acceleration`
/// per second while speeding up and `deceleration` while slowing down or turning back.
fn ramp_velocity(
    current: Vec3,
    target: Vec3,
    acceleration: f32,
    deceleration: f32,
    dt: f32,
) -> Vec3 {
    let speeding_up =
        target.length_squared() >= current.length_squared() && target.dot(current) >= 0.0;
    let rate = if speeding_up {
        acceleration
    } else {
        deceleration
    };
    current + (target - current).clamp_length_max(rate.max(0.0) * dt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_up_with_acceleration_and_slows_down_with_deceleration() {
        let dt = 0.1;
        let start = ramp_velocity(Vec3::ZERO, Vec3::NEG_Z * 1.6, 8.0, 11.0, dt);
        assert!((start.length() - 0.8).abs() < 1e-5);
        let stop = ramp_velocity(Vec3::NEG_Z * 1.6, Vec3::ZERO, 8.0, 11.0, dt);
        assert!((stop.length() - 0.5).abs() < 1e-5);
        // Turning back counts as slowing down.
        let back = ramp_velocity(Vec3::NEG_Z * 1.6, Vec3::Z * 1.2, 8.0, 11.0, dt);
        assert!((back.z - (-1.6 + 1.1)).abs() < 1e-5);
    }

    #[test]
    fn reaches_the_target_without_overshooting() {
        let target = Vec3::X * 1.28;
        let end = ramp_velocity(Vec3::X * 1.2, target, 8.0, 11.0, 0.1);
        assert_eq!(end, target);
    }
}
