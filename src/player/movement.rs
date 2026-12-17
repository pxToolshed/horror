//! Turns input into commands for the Tnua controller.

use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;
use bevy_tnua::prelude::*;

use super::input::{Crouch, Jump, Move};
use super::settings::MovementSettings;
use super::view::{IsoCameraSettings, ViewMode};
use super::{ControlScheme, LookAngles, Player, SpeedFactor};

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, feed_controller.in_set(TnuaUserControlsSystems));
}

fn feed_controller(
    movement: Single<&Action<Move>>,
    crouch: Single<&Action<Crouch>>,
    jump: Single<&Action<Jump>>,
    settings: Res<MovementSettings>,
    player: Single<
        (
            &mut TnuaController<ControlScheme>,
            &LookAngles,
            &SpeedFactor,
        ),
        With<Player>,
    >,
    view: Res<ViewMode>,
    iso: Res<IsoCameraSettings>,
) {
    let (mut controller, look, factor) = player.into_inner();
    controller.initiate_action_feeding();

    let crouching = ***crouch;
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
