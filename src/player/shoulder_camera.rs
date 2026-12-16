//! Over-the-shoulder view (prototype): the camera sits close behind and to the right of the
//! character's head and turns with the mouse like in first person. The character faces the
//! camera's look direction (see `character`). Only active in the shoulder view (see `view`).
//!
//! The camera stays a child of the player (same entity as in the other views, so all render
//! settings stay attached). The player body never rotates, so the local offset is the world
//! offset.
//!
//! Walls: a sphere is swept from the head towards the wanted camera position. If something is
//! in the way, the camera jumps in front of it at once and eases back out once the way is clear
//! again, so it never looks through or into a wall.
//!
//! Atmosphere zones are sampled at the character's eyes ([`ZoneProbe`]), like in the iso view.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;

use super::camera::{
    EYE_HEIGHT_SMOOTHING, EYE_OFFSET_CROUCHED, EYE_OFFSET_STANDING, MouseLook, PlayerCamera,
};
use super::input::Crouch;
use super::view::{ShoulderCameraSettings, in_shoulder};
use super::{LookAngles, Player};
use crate::ZoneProbe;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, place_camera.after(MouseLook).run_if(in_shoulder));
}

/// What the camera eases between frames.
#[derive(Default)]
struct Smoothed {
    /// Eye height above the capsule centre (follows crouching).
    eye_height: Option<f32>,
    /// Current distance from the head to the camera (pulled in by walls).
    distance: Option<f32>,
}

fn place_camera(
    mut commands: Commands,
    mut smoothed: Local<Smoothed>,
    time: Res<Time>,
    settings: Res<ShoulderCameraSettings>,
    spatial_query: SpatialQuery,
    crouch: Single<&Action<Crouch>>,
    player: Single<(Entity, &GlobalTransform, &LookAngles), With<Player>>,
    mut camera: Single<(Entity, &mut Transform, &mut Projection), With<PlayerCamera>>,
) {
    let dt = time.delta_secs();
    let (player_entity, player_transform, angles) = *player;
    let (camera_entity, transform, projection) = &mut *camera;

    let target_height = if ***crouch {
        EYE_OFFSET_CROUCHED
    } else {
        EYE_OFFSET_STANDING
    };
    let eye_height = smoothed.eye_height.get_or_insert(target_height);
    eye_height.smooth_nudge(&target_height, EYE_HEIGHT_SMOOTHING, dt);
    let eyes_local = Vec3::Y * *eye_height;
    let eyes = player_transform.translation() + eyes_local;
    commands.entity(*camera_entity).insert(ZoneProbe(eyes));

    let rotation = Quat::from_euler(EulerRot::YXZ, angles.yaw, angles.pitch, 0.0);
    let offset = rotation * Vec3::new(settings.side, settings.height, settings.distance);
    let wanted = offset.length();

    // How far the camera may go before something is in the way.
    let allowed = Dir3::new(offset)
        .ok()
        .and_then(|direction| {
            spatial_query.cast_shape(
                &Collider::sphere(settings.collision_radius),
                eyes,
                Quat::IDENTITY,
                direction,
                &ShapeCastConfig::from_max_distance(wanted),
                &SpatialQueryFilter::from_excluded_entities([player_entity]),
            )
        })
        .map_or(wanted, |hit| hit.distance);

    let distance = smoothed.distance.get_or_insert(allowed);
    if allowed < *distance {
        *distance = allowed;
    } else {
        distance.smooth_nudge(&allowed, settings.recover_smoothing, dt);
    }

    transform.rotation = rotation;
    transform.translation = eyes_local + offset.normalize_or_zero() * *distance;

    // Keep the FOV in sync with live tweaks from the inspector.
    if let Projection::Perspective(perspective) = projection.as_mut()
        && perspective.fov != settings.fov
    {
        perspective.fov = settings.fov;
    }
}
