//! Collision for models: builds Avian colliders from the meshes of a loaded glTF scene.
//!
//! When upstruct exports with "Extras (Bevy)", the glTF holds the collision kind per node
//! (`mesh`, `hull`, `box`, see `hints`). Otherwise [`MeshCollision`] applies to the whole model
//! (older exports, setting from the placement file).
//!
//! Nodes marked `"dynamic": true` become loose physics props ([`Prop`]): a dynamic rigid body
//! of their own with the given `mass`. Triangle meshes can't be dynamic, so `mesh` collision
//! inside a prop becomes a convex hull, and a prop without any collision hint gets one hull
//! around all its meshes.
//!
//! Nodes with a `"drawer"` key become drawers ([`Drawer`]), bodies of their own as well: their
//! collision works like that of a prop.
//!
//! Nodes with a `"trigger"` key become buttons or levers
//! ([`SignalSource`](crate::signals::SignalSource)), kinematic bodies of
//! their own too, so the player can aim at them and they can move.
//!
//! A moving body's hull with more than [`MAX_BODY_HULL_POINTS`] corners gets a warning: a
//! finely modelled, rounded underside (a pillow) gives the physics a new resting face every
//! step, so the prop jitters and never sleeps. A `box` hint fixes that.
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
use crate::drawers::Drawer;
use crate::props::Prop;

/// Corners a moving body's convex hull may have before it gets a warning. Plain props (books,
/// boxes, boots, the alarm clock) stay well below; sculpted pillows have 150 to 230.
const MAX_BODY_HULL_POINTS: usize = 128;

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
    names: Query<&Name>,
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
    // One convex hull around the meshes of `node` and everything below it, in node coordinates.
    let hull_of = |node: Entity| {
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
        Collider::convex_hull(&points)
    };

    let drawers: Vec<Entity> = children
        .iter_descendants(root)
        .filter_map(|entity| {
            let hint = hints::parse_drawer(&extras.get(entity).ok()?.value)?;
            commands
                .entity(entity)
                .insert(Drawer::new(hint.travel, hint.open));
            Some(entity)
        })
        .collect();

    let sources: Vec<Entity> = children
        .iter_descendants(root)
        .filter(|entity| !drawers.contains(entity))
        .filter_map(|entity| {
            let source = hints::parse_trigger(&extras.get(entity).ok()?.value)?;
            commands.entity(entity).insert(source);
            Some(entity)
        })
        .collect();

    // Props first, so their rigid bodies exist before the colliders below them.
    let props: Vec<(Entity, f32)> = children
        .iter_descendants(root)
        .filter(|entity| !drawers.contains(entity) && !sources.contains(entity))
        .filter_map(|entity| {
            Some((
                entity,
                hints::parse_dynamic(&extras.get(entity).ok()?.value)?,
            ))
        })
        .collect();
    for &(node, mass) in &props {
        commands.entity(node).insert((
            Prop,
            RigidBody::Dynamic,
            Mass(mass),
            // Only `Mass` counts; the inertia is scaled to match it.
            NoAutoMass,
            TransformInterpolation,
        ));
    }
    let bodies: Vec<Entity> = props
        .iter()
        .map(|&(prop, _)| prop)
        .chain(drawers.iter().copied())
        .chain(sources.iter().copied())
        .collect();
    // The prop, drawer or signal source `entity` belongs to (itself or its nearest such ancestor below the
    // root).
    let body_of = |entity: Entity| {
        let mut at = entity;
        loop {
            if bodies.contains(&at) {
                return Some(at);
            }
            if at == root {
                return None;
            }
            at = parents.get(at).ok()?.parent();
        }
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

    // A hull for a moving body, with a warning when it is too finely detailed to rest calmly.
    let body_hull = |node: Entity| {
        let collider = hull_of(node)?;
        let points = collider
            .shape()
            .as_convex_polyhedron()
            .map_or(0, |hull| hull.points().len());
        if points > MAX_BODY_HULL_POINTS {
            let name = names.get(node).map_or("?", |name| name.as_str());
            warn!(
                "moving body `{name}`: its convex hull has {points} corners \
                 (more than {MAX_BODY_HULL_POINTS}), so it may jitter instead of coming to rest; \
                 give it a `box` collision hint"
            );
        }
        Some(collider)
    };

    if hinted.is_empty() {
        for entity in children.iter_descendants(root) {
            if body_of(entity).is_some() {
                continue;
            }
            if let Some(mesh) = mesh_of(entity)
                && let Some(collider) = count(collider_for_mesh(mesh, *collision))
            {
                commands.entity(entity).insert(collider);
            }
        }
    }

    for &(node, hint) in &hinted {
        match hint {
            CollisionHint::Mesh if body_of(node).is_some() => {
                warn!("`mesh` collision inside a moving body; using a convex hull instead");
                if let Some(collider) = count(body_hull(node)) {
                    commands.entity(node).insert(collider);
                }
            }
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
                let hull = if body_of(node).is_some() {
                    body_hull(node)
                } else {
                    hull_of(node)
                };
                if let Some(collider) = count(hull) {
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
            CollisionHint::None => {}
        }
    }

    // A prop, drawer or signal source without any collider hint of its own gets a hull around
    // all its meshes.
    // `none` does not count here: a moving body always needs a shape.
    for &body in &bodies {
        let has_hint = hinted
            .iter()
            .any(|&(node, hint)| hint != CollisionHint::None && body_of(node) == Some(body));
        if !has_hint && let Some(collider) = count(body_hull(body)) {
            commands.entity(body).insert(collider);
        }
    }

    debug!(
        "{added} colliders created, {} props, {} drawers, {} signal sources",
        props.len(),
        drawers.len(),
        sources.len()
    );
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
