//! Moving MOTTE-07 back when it got lost.
//!
//! When it is more than `teleport_distance` from the player and the player has not seen it for
//! `teleport_unseen_time`, it is put down at its place behind the player. "Seen" means: inside
//! the camera's field of view with nothing static in between. The player never sees it vanish,
//! and it can never be lost for good (stuck behind a step it cannot climb, left behind on
//! another floor).

use avian3d::prelude::*;
use bevy::prelude::*;

use super::super::body::BodyShape;
use super::Companion;
use super::brain::CompanionSlot;
use super::settings::CompanionSettings;
use crate::player::{Player, PlayerCamera};

/// Height above its place at which it is put down (m), so it never lands inside the floor.
const DROP_MARGIN: f32 = 0.1;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, regroup);
}

/// How long the player has not seen MOTTE-07 while it is far away (s).
#[derive(Component, Debug, Clone, Copy, Default)]
pub(super) struct Unseen(f32);

/// Whether `point` lies inside a perspective view from `eye` looking along `forward`, with a
/// vertical field of view `fov` (rad) and an aspect ratio (width / height). A cone around the
/// view's diagonal: a little generous in the corners, which only makes the teleport more
/// cautious.
pub(super) fn in_field_of_view(
    eye: Vec3,
    forward: Vec3,
    fov: f32,
    aspect: f32,
    point: Vec3,
) -> bool {
    let Some(direction) = (point - eye).try_normalize() else {
        return true;
    };
    let half_diagonal = ((fov / 2.0).tan() * (1.0 + aspect * aspect).sqrt()).atan();
    direction.dot(forward) >= half_diagonal.cos()
}

fn regroup(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<CompanionSettings>,
    // Reads every body's `Position`; the companion's is therefore set through `commands`.
    spatial: SpatialQuery,
    player: Query<(Entity, &GlobalTransform), With<Player>>,
    camera: Query<(&GlobalTransform, &Projection), With<PlayerCamera>>,
    mut companions: Query<
        (
            Entity,
            &mut Transform,
            &mut LinearVelocity,
            &BodyShape,
            &CompanionSlot,
            &mut Unseen,
        ),
        With<Companion>,
    >,
) {
    let (Ok((player, player_transform)), Ok((camera, projection))) =
        (player.single(), camera.single())
    else {
        return;
    };
    let (fov, aspect) = match projection {
        Projection::Perspective(perspective) => (perspective.fov, perspective.aspect_ratio),
        // Any other projection: everything in front of the camera counts as in view (only
        // walls in between hide it).
        _ => (std::f32::consts::PI, 1.0),
    };
    let eye = camera.translation();
    let forward = camera.forward().as_vec3();
    for (entity, mut transform, mut velocity, shape, slot, mut unseen) in &mut companions {
        let centre = transform.translation;
        let offset = centre - player_transform.translation();
        let far = Vec2::new(offset.x, offset.z).length() > settings.teleport_distance;
        if !far {
            unseen.0 = 0.0;
            continue;
        }
        let in_view = in_field_of_view(eye, forward, fov, aspect, centre);
        let blocked = || {
            let Ok(direction) = Dir3::new(centre - eye) else {
                return false;
            };
            let filter = SpatialQueryFilter::from_excluded_entities([entity, player]);
            spatial
                .cast_ray(eye, direction, eye.distance(centre), true, &filter)
                .is_some()
        };
        if in_view && !blocked() {
            unseen.0 = 0.0;
            continue;
        }
        unseen.0 += time.delta_secs();
        if unseen.0 < settings.teleport_unseen_time {
            continue;
        }
        let Some(point) = slot.point else {
            continue;
        };
        let target = point + Vec3::Y * (shape.0.float_height + DROP_MARGIN);
        transform.translation = target;
        commands.entity(entity).insert(Position(target));
        velocity.0 = Vec3::ZERO;
        unseen.0 = 0.0;
        info!("MOTTE-07 was lost; put back behind the player at {point}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_of_view_is_a_cone_around_the_view() {
        let fov = 60f32.to_radians();
        let ahead = Vec3::new(0.0, 0.0, -10.0);
        assert!(in_field_of_view(
            Vec3::ZERO,
            Vec3::NEG_Z,
            fov,
            16.0 / 9.0,
            ahead
        ));
        assert!(!in_field_of_view(
            Vec3::ZERO,
            Vec3::NEG_Z,
            fov,
            16.0 / 9.0,
            -ahead
        ));
        // Far to the side, outside even the generous corners.
        assert!(!in_field_of_view(
            Vec3::ZERO,
            Vec3::NEG_Z,
            fov,
            16.0 / 9.0,
            Vec3::new(10.0, 0.0, -1.0)
        ));
    }
}
