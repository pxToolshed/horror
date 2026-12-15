//! Kollision für Modelle: erzeugt aus den Meshes einer geladenen glTF-Szene Avian-Collider.
//!
//! Eigene Umsetzung statt Avians `ColliderConstructorHierarchy`, weil upstruct Meshes ohne
//! Index-Puffer exportiert (jedes Dreieck hat eigene Eckpunkte); Avian lehnt solche Meshes ab.

use avian3d::prelude::*;
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use super::Collision;

pub(super) fn plugin(app: &mut App) {
    app.add_observer(add_colliders);
}

/// Auf der Wurzel eines Modells: welche Kollision die Meshes darunter bekommen sollen.
#[derive(Component, Clone, Copy)]
#[require(RigidBody::Static)]
pub(super) struct MeshCollision(pub Collision);

/// Läuft, sobald die Szene eines Modells gespawnt ist (auch nach Hot Reload der Datei).
fn add_colliders(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    roots: Query<&MeshCollision>,
    children: Query<&Children>,
    meshes_on_entities: Query<&Mesh3d>,
    meshes: Res<Assets<Mesh>>,
) {
    let Ok(MeshCollision(collision)) = roots.get(ready.entity) else {
        return;
    };
    let mut added = 0;
    let mut failed = 0;
    for entity in children.iter_descendants(ready.entity) {
        let Ok(mesh_handle) = meshes_on_entities.get(entity) else {
            continue;
        };
        let Some(mesh) = meshes.get(&mesh_handle.0) else {
            continue;
        };
        match collider_for_mesh(mesh, *collision) {
            Some(collider) => {
                commands.entity(entity).insert(collider);
                added += 1;
            }
            None => failed += 1,
        }
    }
    debug!("{added} Collider erzeugt");
    if failed > 0 {
        warn!("{failed} Meshes ohne Collider (keine gültigen Dreiecke)");
    }
}

fn collider_for_mesh(mesh: &Mesh, collision: Collision) -> Option<Collider> {
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        return None;
    };
    let vertices: Vec<Vec3> = positions.iter().copied().map(Vec3::from).collect();

    match collision {
        Collision::None => None,
        Collision::Hull => Collider::convex_hull(&vertices),
        Collision::Mesh => {
            let indices = triangle_indices(mesh.indices(), vertices.len());
            if indices.is_empty() {
                return None;
            }
            // Doppelte Eckpunkte zusammenführen: macht aus losen Dreiecken ein
            // zusammenhängendes Mesh, an dessen Kanten man nicht hängen bleibt.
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

/// Dreiecks-Indizes; ohne Index-Puffer bilden je drei aufeinanderfolgende Eckpunkte ein Dreieck.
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
