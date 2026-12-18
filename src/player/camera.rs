//! First-person view: mouse look, eye height (lowered while crouching) and cursor.
//! Mouse look and cursor grab also drive the shoulder view, which places the camera itself
//! (`shoulder_camera`); the iso view is handled in `iso_camera`.

use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_enhanced_input::prelude::*;

use super::character::{CROUCH_MODEL_DROP, MODEL_EYE_HEIGHT};
use super::input::Look;
use super::settings::MovementSettings;
use super::view::{in_first_person, in_isometric};
use super::{CROUCH_OFFSET, Crouching, FLOAT_HEIGHT, LookAngles, Player};

/// Eye height relative to the capsule centre: at the character model's eyes (see `character`).
pub(crate) const EYE_OFFSET_STANDING: f32 = MODEL_EYE_HEIGHT - FLOAT_HEIGHT;
/// While crouching the capsule sinks by `CROUCH_OFFSET` and the model a little more.
pub(super) const EYE_OFFSET_CROUCHED: f32 =
    MODEL_EYE_HEIGHT - (FLOAT_HEIGHT + CROUCH_OFFSET + CROUCH_MODEL_DROP);
/// How quickly the camera follows the eye height (higher = faster).
pub(super) const EYE_HEIGHT_SMOOTHING: f32 = 10.0;
const MAX_PITCH: f32 = 1.5;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            update_look_angles.in_set(MouseLook),
            grab_cursor,
            apply_camera_transform
                .after(MouseLook)
                .run_if(in_first_person),
        )
            // Mouse look drives first person and the shoulder view.
            .run_if(not(in_isometric)),
    );
}

/// Mouse look updates [`LookAngles`]; cameras that follow them run after it.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct MouseLook;

/// The player's camera; spawned as a child of the player. Used by all views.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
#[require(Camera3d, Transform::from_xyz(0.0, EYE_OFFSET_STANDING, 0.0))]
pub struct PlayerCamera;

fn update_look_angles(
    look: Single<&Action<Look>>,
    settings: Res<MovementSettings>,
    mut angles: Single<&mut LookAngles, With<Player>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
) {
    // Only look around while the cursor is grabbed by the game.
    if cursor.grab_mode == CursorGrabMode::None {
        return;
    }
    let delta = ***look * settings.mouse_sensitivity;
    angles.yaw -= delta.x;
    angles.pitch = (angles.pitch - delta.y).clamp(-MAX_PITCH, MAX_PITCH);
}

fn apply_camera_transform(
    time: Res<Time>,
    player: Single<(&LookAngles, &Crouching), With<Player>>,
    mut camera: Single<&mut Transform, With<PlayerCamera>>,
) {
    let (angles, crouching) = *player;
    camera.rotation = Quat::from_euler(EulerRot::YXZ, angles.yaw, angles.pitch, 0.0);

    let target = if crouching.0 {
        EYE_OFFSET_CROUCHED
    } else {
        EYE_OFFSET_STANDING
    };
    camera
        .translation
        .y
        .smooth_nudge(&target, EYE_HEIGHT_SMOOTHING, time.delta_secs());
}

/// Left click grabs the cursor, Escape releases it.
fn grab_cursor(
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    if mouse.just_pressed(MouseButton::Left) {
        cursor.grab_mode = CursorGrabMode::Locked;
        cursor.visible = false;
    }
    if keys.just_pressed(KeyCode::Escape) {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
    }
}
