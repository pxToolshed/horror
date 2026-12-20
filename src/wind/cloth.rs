//! Cloth and flags that move in the wind, on the GPU (`assets/shaders/wind_cloth.wesl`).
//!
//! upstruct marks a node (or a group: every mesh below it) with the `wind` key:
//!
//! ```json
//! { "wind": "flag", "wind_pin": "-x", "wind_strength": 1.2 }
//! ```
//!
//! - `wind`: `cloth` (curtain, tarp, washing: billows and sways) or `flag` (flutters in waves).
//! - `wind_pin`: the edge that stays still, in the node's own axes: `top` (+Y, default),
//!   `bottom` (-Y), `+x`, `-x`, `+z`, `-z`. Movement grows with the distance from it, measured
//!   over the mesh's bounds.
//! - `wind_strength`: multiplier on how far it moves (default 1).
//!
//! Each such mesh gets its own copy of its material with the wind shader on top, updated every
//! frame with the wind at its place ([`WindField`](super::WindField)). That suits dozens of
//! flags and curtains, not a meadow: plants (`wind: plant`) share materials in `plants.rs`.
//! Normals stay as modelled, and nothing collides: it is a look, not physics.

use bevy::camera::primitives::MeshAabb;
use bevy::gltf::GltfExtras;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use serde::Deserialize;

use super::{WindField, WindSettings};

const SHADER: &str = "shaders/wind_cloth.wesl";
/// Bounds thinner than this (metres) count as flat along that axis.
const FLAT: f32 = 1e-4;

/// The StandardMaterial with the wind shader on top.
pub type WindClothMaterial = ExtendedMaterial<StandardMaterial, WindClothExtension>;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<WindClothMaterial>::default())
        .add_systems(
            Update,
            (tag_cloth, convert_meshes, update_materials).chain(),
        );
}

/// How a mesh moves in the wind (upstruct's `wind` key).
#[derive(Reflect, Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClothKind {
    /// Billows and sways softly: curtains, tarps, washing.
    #[default]
    Cloth,
    /// Flutters in waves running away from the pinned edge.
    Flag,
}

/// The edge of a wind mesh that stays still (upstruct's `wind_pin` key), in the node's axes.
#[derive(Reflect, Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub enum WindPin {
    #[default]
    #[serde(rename = "top")]
    Top,
    #[serde(rename = "bottom")]
    Bottom,
    #[serde(rename = "+x")]
    PosX,
    #[serde(rename = "-x")]
    NegX,
    #[serde(rename = "+z")]
    PosZ,
    #[serde(rename = "-z")]
    NegZ,
}

impl WindPin {
    /// Unit axis pointing at the pinned edge.
    pub fn axis(self) -> Vec3 {
        match self {
            Self::Top => Vec3::Y,
            Self::Bottom => Vec3::NEG_Y,
            Self::PosX => Vec3::X,
            Self::NegX => Vec3::NEG_X,
            Self::PosZ => Vec3::Z,
            Self::NegZ => Vec3::NEG_Z,
        }
    }
}

/// A node whose meshes move in the wind.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
pub struct WindCloth {
    pub kind: ClothKind,
    pub pin: WindPin,
    /// Multiplier on how far it moves.
    pub strength: f32,
}

/// The node's meshes have their wind material.
#[derive(Component)]
struct ClothConverted;

/// A mesh with the wind material: its fixed shape values.
#[derive(Component, Debug, Clone, Copy)]
struct ClothMesh {
    cloth: WindCloth,
    shape: MeshShape,
    seed: f32,
}

/// Where the pinned edge is and how far the mesh reaches from it, in mesh space.
#[derive(Debug, Clone, Copy, PartialEq)]
struct MeshShape {
    /// Unit axis pointing at the pinned edge.
    pin_axis: Vec3,
    /// The pinned edge's coordinate along `pin_axis`.
    pin_edge: f32,
    /// Distance from the pinned edge to the far edge (metres).
    extent: f32,
    /// Unit axis across the surface (the thinnest axis of the bounds).
    across: Vec3,
}

/// The wind values of one mesh, as the shader reads them (see `wind_cloth.wesl`).
#[derive(ShaderType, Reflect, Debug, Clone, Copy, Default, PartialEq)]
pub struct WindClothUniform {
    wind: Vec4,
    pin: Vec4,
    across: Vec4,
    shape: Vec4,
    motion: Vec4,
    extra: Vec4,
}

/// The wind part of [`WindClothMaterial`].
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct WindClothExtension {
    #[uniform(100)]
    pub params: WindClothUniform,
}

impl MaterialExtension for WindClothExtension {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
}

#[derive(Deserialize)]
struct ClothExtras {
    wind: Option<ClothKind>,
    #[serde(default)]
    wind_pin: WindPin,
    wind_strength: Option<f32>,
}

/// The wind keys of a node's extras, if it has `wind`.
fn parse(json: &str) -> Option<WindCloth> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    // Plants have their own, shared path (`plants.rs`).
    if value.get("wind")?.as_str() == Some("plant") {
        return None;
    }
    match serde_json::from_value::<ClothExtras>(value) {
        Ok(extras) => Some(WindCloth {
            kind: extras.wind?,
            pin: extras.wind_pin,
            strength: extras.wind_strength.unwrap_or(1.0),
        }),
        Err(error) => {
            warn!("unknown wind keys ({error}): {json}");
            None
        }
    }
}

fn tag_cloth(mut commands: Commands, nodes: Query<(Entity, &GltfExtras), Changed<GltfExtras>>) {
    for (entity, extras) in &nodes {
        if let Some(cloth) = parse(&extras.value) {
            commands
                .entity(entity)
                .insert(cloth)
                .remove::<ClothConverted>();
        }
    }
}

/// The shape of a mesh with bounds `min`..`max` (mesh space) pinned at `pin_axis` (mesh space).
fn mesh_shape(min: Vec3, max: Vec3, pin_axis: Vec3) -> MeshShape {
    let pin_axis = pin_axis.normalize_or(Vec3::Y);
    let corners = (0..8).map(|i| {
        Vec3::new(
            if i & 1 == 0 { min.x } else { max.x },
            if i & 2 == 0 { min.y } else { max.y },
            if i & 4 == 0 { min.z } else { max.z },
        )
    });
    let (low, high) = corners.fold((f32::MAX, f32::MIN), |(low, high), corner| {
        let d = corner.dot(pin_axis);
        (low.min(d), high.max(d))
    });
    // The thinnest axis that is not the pin axis is the surface normal.
    let size = max - min;
    let mut axes = [(size.x, Vec3::X), (size.y, Vec3::Y), (size.z, Vec3::Z)];
    axes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let across = axes
        .iter()
        .find(|(_, axis)| axis.dot(pin_axis).abs() < 0.9)
        .map_or(Vec3::Z, |(_, axis)| *axis);
    MeshShape {
        pin_axis,
        pin_edge: high,
        extent: (high - low).max(FLAT),
        across,
    }
}

/// Gives the meshes of new wind nodes their wind material once their meshes have loaded.
fn convert_meshes(
    mut commands: Commands,
    nodes: Query<(Entity, &WindCloth), Without<ClothConverted>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    transforms: Query<&Transform>,
    standard: Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    meshes: Res<Assets<Mesh>>,
    standard_materials: Res<Assets<StandardMaterial>>,
    mut cloth_materials: ResMut<Assets<WindClothMaterial>>,
) {
    for (node, cloth) in &nodes {
        let targets: Vec<Entity> = std::iter::once(node)
            .chain(children.iter_descendants(node))
            .filter(|&entity| standard.contains(entity))
            .collect();
        // Wait until the meshes and materials are there.
        let ready = targets.iter().all(|&entity| {
            let (mesh, material) = standard.get(entity).expect("filtered");
            meshes.contains(&mesh.0) && standard_materials.contains(&material.0)
        });
        if targets.is_empty() || !ready {
            continue;
        }
        for entity in targets {
            let (mesh, material) = standard.get(entity).expect("filtered");
            let Some(bounds) = meshes.get(&mesh.0).and_then(MeshAabb::get_aabb) else {
                continue;
            };
            let Some(base) = standard_materials.get(&material.0).cloned() else {
                continue;
            };
            // The node's pin axis seen from the mesh: rotations from the node down to it.
            let mut rotation = Quat::IDENTITY;
            let mut at = entity;
            while at != node {
                rotation = transforms.get(at).map_or(Quat::IDENTITY, |t| t.rotation) * rotation;
                let Ok(parent) = parents.get(at) else {
                    break;
                };
                at = parent.parent();
            }
            let pin_axis = rotation.inverse() * cloth.pin.axis();
            let shape = mesh_shape(bounds.min().into(), bounds.max().into(), pin_axis);
            let handle = cloth_materials.add(WindClothMaterial {
                base,
                extension: WindClothExtension::default(),
            });
            commands
                .entity(entity)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert((
                    MeshMaterial3d(handle),
                    ClothMesh {
                        cloth: *cloth,
                        shape,
                        seed: (entity.index_u32() % 97) as f32 * 0.37,
                    },
                ));
        }
        commands.entity(node).insert(ClothConverted);
    }
}

/// The shader values of one mesh.
fn uniform(
    mesh: &ClothMesh,
    wind: Vec3,
    time: f32,
    delta: f32,
    settings: &WindSettings,
) -> WindClothUniform {
    let cloth = &settings.cloth;
    let (amplitude, kind) = match mesh.cloth.kind {
        ClothKind::Cloth => (cloth.cloth_amplitude, 0.0),
        ClothKind::Flag => (cloth.flag_amplitude, 1.0),
    };
    let shape = &mesh.shape;
    WindClothUniform {
        wind: wind.extend(time),
        pin: shape.pin_axis.extend(shape.pin_edge),
        across: shape.across.extend(0.0),
        shape: Vec4::new(
            shape.extent,
            kind,
            amplitude * mesh.cloth.strength,
            mesh.seed,
        ),
        motion: Vec4::new(
            cloth.flag_wave_length,
            cloth.flag_wave_speed * wind.length(),
            cloth.cloth_sway,
            cloth.cloth_flutter,
        ),
        extra: Vec4::new(delta, 0.0, 0.0, 0.0),
    }
}

fn update_materials(
    time: Res<Time>,
    settings: Res<WindSettings>,
    field: WindField,
    meshes: Query<(
        &ClothMesh,
        &MeshMaterial3d<WindClothMaterial>,
        &GlobalTransform,
    )>,
    mut materials: ResMut<Assets<WindClothMaterial>>,
) {
    for (mesh, material, transform) in &meshes {
        let wind = field.at(transform.translation());
        let params = uniform(mesh, wind, field.time(), time.delta_secs(), &settings);
        let Some(current) = materials.get(&material.0) else {
            continue;
        };
        if current.extension.params != params
            && let Some(mut material) = materials.get_mut(&material.0)
        {
            material.extension.params = params;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_wind_keys() {
        assert_eq!(
            parse(r#"{ "wind": "flag", "wind_pin": "-x", "wind_strength": 2 }"#),
            Some(WindCloth {
                kind: ClothKind::Flag,
                pin: WindPin::NegX,
                strength: 2.0,
            })
        );
        assert_eq!(
            parse(r#"{ "wind": "cloth" }"#),
            Some(WindCloth {
                kind: ClothKind::Cloth,
                pin: WindPin::Top,
                strength: 1.0,
            })
        );
        assert_eq!(parse(r#"{ "zone_wind": [1, 0, 0] }"#), None);
        assert_eq!(parse(r#"{ "wind": "leaves" }"#), None);
        assert_eq!(parse(r#"{ "wind": "plant" }"#), None);
    }

    #[test]
    fn a_curtain_is_pinned_at_the_top() {
        // 2 m wide, 2.5 m high, 2 cm thick, centred on the origin.
        let shape = mesh_shape(
            Vec3::new(-1.0, -1.25, -0.01),
            Vec3::new(1.0, 1.25, 0.01),
            WindPin::Top.axis(),
        );
        assert_eq!(shape.pin_edge, 1.25);
        assert!((shape.extent - 2.5).abs() < 1e-6);
        assert_eq!(shape.across, Vec3::Z);
    }

    #[test]
    fn a_flat_flag_on_a_pole_moves_across_its_plane() {
        // A flat flag in the XY plane, pole at -X.
        let shape = mesh_shape(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.5, 1.0, 0.0),
            Vec3::NEG_X,
        );
        assert_eq!(shape.pin_edge, 0.0);
        assert!((shape.extent - 1.5).abs() < 1e-6);
        assert_eq!(shape.across, Vec3::Z);
    }
}
