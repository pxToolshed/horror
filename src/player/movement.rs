//! Übersetzt die Eingaben in Befehle für den Tnua-Controller.

use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;
use bevy_tnua::prelude::*;

use super::input::{Crouch, Move};
use super::{CROUCH_SPEED, ControlScheme, LookAngles, Player, WALK_SPEED};

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, feed_controller.in_set(TnuaUserControlsSystems));
}

fn feed_controller(
    movement: Single<&Action<Move>>,
    crouch: Single<&Action<Crouch>>,
    player: Single<(&mut TnuaController<ControlScheme>, &LookAngles), With<Player>>,
) {
    let (mut controller, look) = player.into_inner();
    controller.initiate_action_feeding();

    let crouching = ***crouch;
    let input = movement.clamp_length_max(1.0);
    // Eingabe relativ zur Blickrichtung: y ist vorwärts (-Z in Bevy).
    let local = Vec3::new(input.x, 0.0, -input.y);
    let speed_factor = if crouching {
        CROUCH_SPEED / WALK_SPEED
    } else {
        1.0
    };

    controller.basis = TnuaBuiltinWalk {
        desired_motion: Quat::from_rotation_y(look.yaw) * local * speed_factor,
        ..Default::default()
    };

    if crouching {
        controller.action(ControlScheme::Crouch(Default::default()));
    }
}
