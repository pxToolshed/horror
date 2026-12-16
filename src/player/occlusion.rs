//! Iso view: meshes between the camera and the player turn see-through, so walls don't hide
//! the player (prototype, see `view`).
//!
//! Test: segments from the camera to a few points on the player against each mesh's world
//! bounding box. Hits get a translucent copy of their material (one copy per source material,
//! cached); once they are out of the way, or when switching back to first person, they get their
//! original material back. Works for the test room and for upstruct models alike, independent of
//! colliders. Large meshes (a whole room in one mesh) fade completely; fine for a prototype.

use bevy::camera::primitives::Aabb;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::camera::PlayerCamera;
use super::view::{IsoCameraSettings, PlayerBody, in_isometric};
use super::{CAPSULE_HALF_LENGTH, Player};

/// Points on the player the camera should see (relative to the capsule center).
const SIGHT_POINTS: [Vec3; 3] = [
    Vec3::new(0.0, CAPSULE_HALF_LENGTH, 0.0),
    Vec3::ZERO,
    Vec3::new(0.0, -CAPSULE_HALF_LENGTH, 0.0),
];
/// The last stretch of each sight line is ignored, so the floor or a wall right behind the
/// player doesn't count as being in the way.
const PLAYER_CLEARANCE: f32 = 0.5;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<FadeMaterials>().add_systems(
        PostUpdate,
        (
            fade_occluders
                .run_if(in_isometric)
                .after(TransformSystems::Propagate),
            restore_all.run_if(not(in_isometric)),
        ),
    );
}

/// Marks a mesh that currently shows its translucent copy.
#[derive(Component)]
struct Faded {
    original: Handle<StandardMaterial>,
}

/// Translucent copy per source material.
#[derive(Resource, Default)]
struct FadeMaterials(HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>);

fn fade_occluders(
    mut commands: Commands,
    settings: Res<IsoCameraSettings>,
    camera: Single<&GlobalTransform, With<PlayerCamera>>,
    player: Single<&GlobalTransform, With<Player>>,
    // Particles and other effects don't cast shadows and don't block the view meaningfully.
    mut meshes: Query<
        (
            Entity,
            &Aabb,
            &GlobalTransform,
            &mut MeshMaterial3d<StandardMaterial>,
            Option<&Faded>,
        ),
        (With<Mesh3d>, Without<NotShadowCaster>),
    >,
    body: Query<(), With<PlayerBody>>,
    parents: Query<&ChildOf>,
    mut fade_materials: ResMut<FadeMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let from = camera.translation();
    let center = player.translation();
    let segments: Vec<(Vec3, Vec3)> = SIGHT_POINTS
        .iter()
        .map(|offset| {
            let to = center + *offset;
            let length = from.distance(to);
            let end = from + (to - from) * ((length - PLAYER_CLEARANCE).max(0.0) / length);
            (from, end)
        })
        .collect();

    for (entity, aabb, transform, mut material, faded) in &mut meshes {
        if parents
            .iter_ancestors(entity)
            .any(|ancestor| body.contains(ancestor))
        {
            continue;
        }
        let (min, max) = world_bounds(aabb, transform);
        let blocks = segments
            .iter()
            .any(|(start, end)| segment_hits_box(*start, *end, min, max));

        match (blocks, faded) {
            (true, None) => {
                let original = material.0.clone();
                let Some(copy) = fade_copy(
                    &original,
                    settings.occluder_alpha,
                    &mut fade_materials,
                    &mut materials,
                ) else {
                    continue;
                };
                material.0 = copy;
                commands.entity(entity).insert(Faded { original });
            }
            (false, Some(faded)) => {
                material.0 = faded.original.clone();
                commands.entity(entity).remove::<Faded>();
            }
            _ => {}
        }
    }
}

fn restore_all(
    mut commands: Commands,
    mut faded: Query<(Entity, &Faded, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    for (entity, faded, mut material) in &mut faded {
        material.0 = faded.original.clone();
        commands.entity(entity).remove::<Faded>();
    }
}

fn fade_copy(
    original: &Handle<StandardMaterial>,
    alpha: f32,
    cache: &mut FadeMaterials,
    materials: &mut Assets<StandardMaterial>,
) -> Option<Handle<StandardMaterial>> {
    if let Some(copy) = cache.0.get(&original.id()) {
        return Some(copy.clone());
    }
    let mut copy = materials.get(original)?.clone();
    let base_alpha = copy.base_color.alpha();
    copy.base_color.set_alpha(base_alpha * alpha);
    copy.alpha_mode = AlphaMode::Blend;
    let handle = materials.add(copy);
    cache.0.insert(original.id(), handle.clone());
    Some(handle)
}

/// Axis-aligned world bounds of a (possibly rotated or scaled) local bounding box.
fn world_bounds(aabb: &Aabb, transform: &GlobalTransform) -> (Vec3, Vec3) {
    let affine = transform.affine();
    let center = affine.transform_point3a(aabb.center);
    let m = affine.matrix3;
    let half = m.x_axis.abs() * aabb.half_extents.x
        + m.y_axis.abs() * aabb.half_extents.y
        + m.z_axis.abs() * aabb.half_extents.z;
    ((center - half).into(), (center + half).into())
}

/// Slab test: does the segment `start..end` pass through the box `min..max`?
fn segment_hits_box(start: Vec3, end: Vec3, min: Vec3, max: Vec3) -> bool {
    let delta = end - start;
    let mut t_min = 0.0_f32;
    let mut t_max = 1.0_f32;
    for axis in 0..3 {
        let (s, d) = (start[axis], delta[axis]);
        if d.abs() < f32::EPSILON {
            if s < min[axis] || s > max[axis] {
                return false;
            }
            continue;
        }
        let t1 = (min[axis] - s) / d;
        let t2 = (max[axis] - s) / d;
        t_min = t_min.max(t1.min(t2));
        t_max = t_max.min(t1.max(t2));
        if t_min > t_max {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    #[test]
    fn segment_through_wall_hits() {
        let (min, max) = (Vec3::new(-5.0, 0.0, -0.1), Vec3::new(5.0, 4.0, 0.1));
        assert!(segment_hits_box(
            Vec3::new(0.0, 10.0, 10.0),
            Vec3::new(0.0, 1.0, -2.0),
            min,
            max
        ));
    }

    #[test]
    fn segment_above_wall_misses() {
        let (min, max) = (Vec3::new(-5.0, 0.0, -0.1), Vec3::new(5.0, 4.0, 0.1));
        assert!(!segment_hits_box(
            Vec3::new(0.0, 10.0, 10.0),
            Vec3::new(0.0, 8.0, -2.0),
            min,
            max
        ));
    }

    #[test]
    fn segment_ending_before_box_misses() {
        let (min, max) = (Vec3::splat(-1.0), Vec3::splat(1.0));
        assert!(!segment_hits_box(
            Vec3::new(0.0, 0.0, 10.0),
            Vec3::new(0.0, 0.0, 2.0),
            min,
            max
        ));
    }

    #[test]
    fn rotated_box_grows_world_bounds() {
        let aabb = Aabb::from_min_max(Vec3::new(-1.0, -0.1, -0.1), Vec3::new(1.0, 0.1, 0.1));
        let transform =
            GlobalTransform::from(Transform::from_rotation(Quat::from_rotation_y(FRAC_PI_2)));
        let (min, max) = world_bounds(&aabb, &transform);
        assert!((max.z - 1.0).abs() < 1e-4 && (min.z + 1.0).abs() < 1e-4);
        assert!((max.x - 0.1).abs() < 1e-4);
    }
}
