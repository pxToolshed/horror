//! Turns input into commands for the Tnua controller. Crouching also makes the capsule shorter;
//! the player only stands up again where there is room.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;
use bevy_tnua::prelude::*;

use super::input::{Crouch, Jump, Move};
use super::settings::MovementSettings;
use super::view::{IsoCameraSettings, ViewMode};
use super::{
    CAPSULE_HALF_LENGTH, CAPSULE_RADIUS, CROUCHED_CAPSULE_HALF_LENGTH, ControlScheme, Crouching,
    LookAngles, Player, SpeedFactor,
};
use crate::props::GameLayer;

/// The check for room to stand up uses a capsule this much thinner, so a wall the player touches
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

/// Whether nothing is in the space the capsule gains at the top when the player stands up.
fn has_room_to_stand(spatial_query: &SpatialQuery, player: Entity, crouched_centre: Vec3) -> bool {
    // The crouched capsule, moved up until its top is where the standing capsule's top will be.
    let shape = Collider::capsule(
        CAPSULE_RADIUS - STAND_UP_MARGIN,
        CROUCHED_CAPSULE_HALF_LENGTH * 2.0,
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
    *collider = Collider::capsule(CAPSULE_RADIUS, half_length * 2.0);
}

fn feed_controller(
    movement: Single<&Action<Move>>,
    jump: Single<&Action<Jump>>,
    settings: Res<MovementSettings>,
    player: Single<
        (
            &mut TnuaController<ControlScheme>,
            &LookAngles,
            &SpeedFactor,
            &Crouching,
        ),
        With<Player>,
    >,
    view: Res<ViewMode>,
    iso: Res<IsoCameraSettings>,
) {
    let (mut controller, look, factor, crouching) = player.into_inner();
    controller.initiate_action_feeding();

    let crouching = crouching.0;
    let input = movement.clamp_length_max(1.0);
    // Input relative to the view direction: y is forward (-Z in Bevy).
    // The shoulder camera looks the same way. In the iso view relative to the camera instead
    // (W = up on screen), aiming is separate.
    let local = Vec3::new(input.x, 0.0, -input.y);
    let yaw = match *view {
        ViewMode::FirstPerson | ViewMode::Shoulder => look.yaw,
        ViewMode::Isometric => iso.yaw,
    };
    let speed_factor = if crouching {
        settings.crouch_factor()
    } else {
        1.0
    } * factor.0;

    controller.basis = TnuaBuiltinWalk {
        desired_motion: Quat::from_rotation_y(yaw) * local * speed_factor,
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
