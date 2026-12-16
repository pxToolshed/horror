//! Ich-Perspektive: Mausblick, Augenhöhe (beim Ducken abgesenkt) und Mauszeiger.
//! Only active in first person (see `view`); the iso view is handled in `iso_camera`.

use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_enhanced_input::prelude::*;

use super::input::{Crouch, Look};
use super::view::in_first_person;
use super::{LookAngles, Player};

/// Augenhöhe relativ zur Kapselmitte.
pub(super) const EYE_OFFSET_STANDING: f32 = 0.6;
const EYE_OFFSET_CROUCHED: f32 = 0.35;
/// Wie schnell die Kamera der Augenhöhe folgt (höher = schneller).
const EYE_HEIGHT_SMOOTHING: f32 = 10.0;
const MAX_PITCH: f32 = 1.5;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (update_look_angles, apply_camera_transform)
            .chain()
            .run_if(in_first_person),
    )
    .add_systems(Update, grab_cursor.run_if(in_first_person));
}

/// Kamera der Spielfigur; als Kind der Spielfigur gespawnt. Used by both views.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
#[require(Camera3d, Transform::from_xyz(0.0, EYE_OFFSET_STANDING, 0.0))]
pub struct PlayerCamera;

fn update_look_angles(
    look: Single<&Action<Look>>,
    mut angles: Single<&mut LookAngles, With<Player>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
) {
    // Nur umschauen, wenn der Mauszeiger im Spiel gefangen ist.
    if cursor.grab_mode == CursorGrabMode::None {
        return;
    }
    angles.yaw -= look.x;
    angles.pitch = (angles.pitch - look.y).clamp(-MAX_PITCH, MAX_PITCH);
}

fn apply_camera_transform(
    time: Res<Time>,
    angles: Single<&LookAngles, With<Player>>,
    crouch: Single<&Action<Crouch>>,
    mut camera: Single<&mut Transform, With<PlayerCamera>>,
) {
    camera.rotation = Quat::from_euler(EulerRot::YXZ, angles.yaw, angles.pitch, 0.0);

    let target = if ***crouch {
        EYE_OFFSET_CROUCHED
    } else {
        EYE_OFFSET_STANDING
    };
    camera
        .translation
        .y
        .smooth_nudge(&target, EYE_HEIGHT_SMOOTHING, time.delta_secs());
}

/// Linksklick fängt den Mauszeiger, Escape gibt ihn wieder frei.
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
