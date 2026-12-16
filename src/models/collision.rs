//! Collision for models: builds Avian colliders from the meshes of a loaded glTF scene.
//!
//! When upstruct exports with "Extras (Bevy)", the glTF holds the collision kind per node
//! (`mesh`, `hull`, `box`, see `hints`). Otherwise [`MeshCollision`] applies to the whole model
//! (older exports, setting from the placement file).
//!
//! Our own implementation instead of Avian's `ColliderConstructorHierarchy`, because older
//! upstruct exports contain meshes without an index buffer (every triangle has its own
//! vertices); Avian rejects such meshes.

use avian3d::prelude::*;
use bevy::gltf::GltfExtras;
use bevy::math::Affine3A;
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use super::Collision;
use super::hints::{self, CollisionHint};

pub(super) fn plugin(app: &mut App) {
    app.register_type::<MeshCollision>()
        .add_observer(add_colliders);
}

/// On the root of a model: which collision the meshes below it get.
#[derive(Component, Reflect, Clone, Copy, Default)]
#[reflect(Component, Default)]
#[require(RigidBody::Static)]
pub(super) struct MeshCollision(pub Collision);

/// Runs once a model's scene has spawned (also after a hot reload of the file).
///
/// If the model has collision hints from upstruct (`extras`), only those apply. Otherwise
/// every mesh gets the collision from [`MeshCollision`] (older exports).
fn add_colliders(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    roots: Query<&MeshCollision>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    transforms: Query<&Transform>,
    extras: Query<&GltfExtras>,
    meshes_on_entities: Query<&Mesh3d>,
    meshes: Res<Assets<Mesh>>,
) {
    let root = ready.entity;
    let Ok(MeshCollision(collision)) = roots.get(root) else {
        return;
    };
    if *collision == Collision::None {
        return;
    }
    let mesh_of = |entity: Entity| {
        meshes_on_entities
            .get(entity)
            .ok()
            .and_then(|handle| meshes.get(&handle.0))
    };

    let hinted: Vec<(Entity, CollisionHint)> = children
        .iter_descendants(root)
        .filter_map(|entity| Some((entity, hints::parse(&extras.get(entity).ok()?.value)?)))
        .collect();

    let mut added = 0;
    let mut failed = 0;
    let mut count = |collider: Option<Collider>| match collider {
        Some(collider) => {
            added += 1;
            Some(collider)
        }
        None => {
            failed += 1;
            None
        }
    };

    if hinted.is_empty() {
        for entity in children.iter_descendants(root) {
            if let Some(mesh) = mesh_of(entity)
                && let Some(collider) = count(collider_for_mesh(mesh, *collision))
            {
                commands.entity(entity).insert(collider);
            }
        }
    }

    for (node, hint) in hinted {
        match hint {
            // The triangles sit on the node itself or on its direct children
            // (one primitive per material, e.g. `Fundament.opaque`).
            CollisionHint::Mesh => {
                let own =
                    std::iter::once(node).chain(children.get(node).into_iter().flatten().copied());
                for entity in own {
                    if let Some(mesh) = mesh_of(entity)
                        && let Some(collider) = count(collider_for_mesh(mesh, Collision::Mesh))
                    {
                        commands.entity(entity).insert(collider);
                    }
                }
            }
            CollisionHint::Hull => {
                let mut points = Vec::new();
                for entity in std::iter::once(node).chain(children.iter_descendants(node)) {
                    let Some(mesh) = mesh_of(entity) else {
                        continue;
                    };
                    let to_node = relative_transform(entity, node, &parents, &transforms);
                    points.extend(
                        positions(mesh)
                            .into_iter()
                            .map(|p| to_node.transform_point(p)),
                    );
                }
                if let Some(collider) = count(Collider::convex_hull(&points)) {
                    commands.entity(node).insert(collider);
                }
            }
            CollisionHint::Box { center, size } => {
                let Some(collider) = count(Some(Collider::cuboid(size.x, size.y, size.z))) else {
                    continue;
                };
                commands.spawn((
                    Name::new("Collision box"),
                    collider,
                    Transform::from_translation(center),
                    ChildOf(node),
                ));
            }
        }
    }

    debug!("{added} colliders created");
    if failed > 0 {
        warn!("{failed} meshes without a collider (no valid triangles)");
    }
}

/// Transform from `entity` into the coordinates of its ancestor `ancestor`, built from the local
/// transforms (the global ones are not computed yet right after spawning).
fn relative_transform(
    entity: Entity,
    ancestor: Entity,
    parents: &Query<&ChildOf>,
    transforms: &Query<&Transform>,
) -> Affine3A {
    let mut result = Affine3A::IDENTITY;
    let mut at = entity;
    while at != ancestor {
        let local = transforms.get(at).copied().unwrap_or_default();
        result = local.compute_affine() * result;
        let Ok(parent) = parents.get(at) else { break };
        at = parent.parent();
    }
    result
}

fn positions(mesh: &Mesh) -> Vec<Vec3> {
    match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(positions)) => {
            positions.iter().copied().map(Vec3::from).collect()
        }
        _ => Vec::new(),
    }
}

fn collider_for_mesh(mesh: &Mesh, collision: Collision) -> Option<Collider> {
    let vertices = positions(mesh);
    if vertices.is_empty() {
        return None;
    }

    match collision {
        Collision::None => None,
        Collision::Hull => Collider::convex_hull(&vertices),
        Collision::Mesh => {
            let indices = triangle_indices(mesh.indices(), vertices.len());
            if indices.is_empty() {
                return None;
            }
            // Merge duplicate vertices: turns loose triangles into a connected
            // mesh whose edges the player does not snag on.
            Collider::try_trimesh_with_config(
                vertices,
                indices,
                TrimeshFlags::MERGE_DUPLICATE_VERTICES
                    | TrimeshFlags::DELETE_DEGENERATE_TRIANGLES
                    | TrimeshFlags::DELETE_DUPLICATE_TRIANGLES,
            )
            .ok()
        }
    }
}

/// Triangle indices; without an index buffer every three consecutive vertices form a triangle.
fn triangle_indices(indices: Option<&Indices>, vertex_count: usize) -> Vec<[u32; 3]> {
    let flat: Vec<u32> = match indices {
        Some(Indices::U16(i)) => i.iter().map(|&i| i as u32).collect(),
        Some(Indices::U32(i)) => i.clone(),
        None => (0..vertex_count as u32).collect(),
    };
    flat.as_chunks::<3>().0.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_indexed_meshes_use_sequential_triangles() {
        assert_eq!(triangle_indices(None, 6), vec![[0, 1, 2], [3, 4, 5]]);
    }

    #[test]
    fn indexed_meshes_keep_their_indices() {
        let indices = Indices::U16(vec![0, 2, 1]);
        assert_eq!(triangle_indices(Some(&indices), 3), vec![[0, 2, 1]]);
    }
}
