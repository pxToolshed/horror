//! Isometric view (prototype): the camera hovers diagonally above the player and follows it,
//! the mouse cursor aims on the floor. Only active in the iso view (see `view`).
//!
//! The camera stays a child of the player (same entity as in first person, so all render
//! settings stay attached). The player body never rotates, so a fixed local offset is enough
//! to follow it, smoothed by the player's `TransformInterpolation`.
//!
//! Atmosphere zones (exposure, fog, grading, ...) are sampled at the player's eyes instead of at
//! the camera hovering high above ([`ZoneProbe`]), so the iso view shows the mood of the room
//! the player is in.

use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_enhanced_input::prelude::*;

use super::camera::{EYE_OFFSET_STANDING, PlayerCamera};
use super::input::Move;
use super::view::{IsoCameraSettings, in_first_person, in_isometric};
use super::{FLOAT_HEIGHT, LookAngles, Player};
use crate::ZoneProbe;

/// Aim is ignored while the cursor is closer than this to the player (meters on the floor);
/// the direction would jitter.
const MIN_AIM_DISTANCE: f32 = 0.3;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (place_camera, aim_at_cursor, release_cursor).run_if(in_isometric),
    )
    .add_systems(Update, drop_zone_probe.run_if(in_first_person));
}

/// Rotation of the iso camera: yaw around Y, then tilted down by `pitch`.
fn iso_rotation(settings: &IsoCameraSettings) -> Quat {
    Quat::from_euler(EulerRot::YXZ, settings.yaw, -settings.pitch, 0.0)
}

fn place_camera(
    mut commands: Commands,
    settings: Res<IsoCameraSettings>,
    player: Single<&GlobalTransform, With<Player>>,
    mut camera: Single<(Entity, &mut Transform, &mut Projection), With<PlayerCamera>>,
) {
    let (entity, transform, projection) = &mut *camera;
    // Zones count where the player's eyes are, not where the camera hovers.
    let eyes = player.translation() + Vec3::Y * EYE_OFFSET_STANDING;
    commands.entity(*entity).insert(ZoneProbe(eyes));
    let rotation = iso_rotation(&settings);
    let focus = Vec3::Y * settings.focus_height;
    transform.rotation = rotation;
    transform.translation = focus + rotation * Vec3::Z * settings.distance;

    // Keep the FOV in sync with live tweaks from the inspector.
    if let Projection::Perspective(perspective) = projection.as_mut()
        && perspective.fov != settings.fov
    {
        perspective.fov = settings.fov;
    }
}

/// First person: the camera is at the eyes itself.
fn drop_zone_probe(
    mut commands: Commands,
    camera: Single<Entity, (With<PlayerCamera>, With<ZoneProbe>)>,
) {
    commands.entity(*camera).remove::<ZoneProbe>();
}

/// Turns the player towards the point under the mouse cursor on the floor. Without a cursor
/// (outside the window), the player faces the walking direction instead.
fn aim_at_cursor(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<PlayerCamera>>,
    player: Single<(&GlobalTransform, &mut LookAngles), With<Player>>,
    movement: Single<&Action<Move>>,
    settings: Res<IsoCameraSettings>,
) {
    let (camera, camera_transform) = *camera;
    let (player_transform, mut angles) = player.into_inner();
    let player_pos = player_transform.translation();

    let target = window
        .cursor_position()
        .and_then(|cursor| {
            // With a render scale below 100 % the camera draws into a smaller image that is
            // stretched over the window, so map window coordinates to the camera's viewport.
            let viewport = camera.logical_viewport_size()?;
            let position = cursor / window.size() * viewport;
            camera.viewport_to_world(camera_transform, position).ok()
        })
        .and_then(|ray| {
            // Floor below the player (approximate: ignores crouching).
            let floor = player_pos.y - FLOAT_HEIGHT;
            let distance =
                ray.intersect_plane(Vec3::new(0.0, floor, 0.0), InfinitePlane3d::new(Vec3::Y))?;
            Some(ray.get_point(distance))
        });

    let direction = match target {
        Some(target) => (target - player_pos).with_y(0.0),
        None => {
            let input = movement.clamp_length_max(1.0);
            Quat::from_rotation_y(settings.yaw) * Vec3::new(input.x, 0.0, -input.y)
        }
    };
    if direction.length() < MIN_AIM_DISTANCE {
        return;
    }
    // Yaw 0 looks along -Z.
    angles.yaw = f32::atan2(-direction.x, -direction.z);
}

/// Escape frees the cursor from the window, a click confines it again.
fn release_cursor(
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    if mouse.just_pressed(MouseButton::Left) {
        cursor.grab_mode = CursorGrabMode::Confined;
    }
    if keys.just_pressed(KeyCode::Escape) {
        cursor.grab_mode = CursorGrabMode::None;
    }
}
