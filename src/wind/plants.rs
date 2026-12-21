//! Plants that bend in the wind, on the GPU (`assets/shaders/wind_plant.wesl`).
//!
//! upstruct marks a node (or a group: every mesh below it) with `wind: plant`:
//!
//! ```json
//! { "wind": "plant", "wind_strength": 1.5 }
//! ```
//!
//! Set on a component (grass tuft, reeds, a bush), it reaches every copy a scatter node places:
//! upstruct writes the component's keys onto each placement.
//!
//! - The foot stays put and the lean grows with the height above it. The foot is the lowest
//!   point of the mesh along the node's +Y (a component's origin sits on the ground).
//! - `wind_strength`: multiplier on how far it leans (default 1); `wind_pin` is not read.
//!
//! Unlike cloth ([`super::cloth`]), all copies of a plant mesh share one material: thousands
//! of tufts stay batched. The materials never change after they are made: the wind of the
//! moment lives in one small storage buffer that all of them bind ([`PlantWind`]), because a
//! changed material makes Bevy re-check every mesh that uses it (with 4,000 tufts that cost
//! several milliseconds of CPU per frame). Each copy reads the wind at its own origin in the shader: the level's wind with gusts and turbulence, and waves
//! that run across the field with it. Wind zones don't reach plants (each copy would have to
//! test every zone); indoor plants bend with the level's wind too. Settings: `plants` in
//! `assets/settings/wind.ron`.

use std::collections::HashMap;

use bevy::camera::primitives::MeshAabb;
use bevy::gltf::GltfExtras;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::asset::RenderAssetUsages;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use serde::Deserialize;

use super::{Wind, WindSettings};

const SHADER: &str = "shaders/wind_plant.wesl";
/// Plants lower than this (metres, mesh space) count as flat.
const FLAT: f32 = 1e-4;

/// The StandardMaterial with the plant shader on top.
pub type WindPlantMaterial = ExtendedMaterial<StandardMaterial, WindPlantExtension>;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<WindPlantMaterial>::default())
        .init_resource::<PlantMaterials>()
        .init_resource::<PlantWind>()
        .add_systems(Update, (tag_plants, convert_meshes, update_wind).chain());
}

/// A node whose meshes bend in the wind like plants.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
pub struct WindPlant {
    /// Multiplier on how far it leans.
    pub strength: f32,
}

/// The node's meshes have their plant material.
#[derive(Component)]
struct PlantConverted;

/// A mesh with a shared plant material.
#[derive(Component)]
struct PlantMesh;

/// Where the foot is and how tall the plant is, in mesh space.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PlantShape {
    /// Unit axis from the foot to the tip.
    up: Vec3,
    /// The foot's coordinate along `up`.
    foot: f32,
    /// Distance from the foot to the tip (metres).
    height: f32,
}

/// One shared material per plant mesh, its look and its strength.
#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct PlantKey {
    mesh: AssetId<Mesh>,
    material: AssetId<StandardMaterial>,
    strength: u32,
}

/// The shared plant materials.
#[derive(Resource, Default)]
struct PlantMaterials(HashMap<PlantKey, Handle<WindPlantMaterial>>);

/// The wind of the moment for every plant material: one storage buffer that only changes its
/// contents, so the materials themselves stay untouched.
#[derive(Resource)]
struct PlantWind(Handle<ShaderBuffer>);

impl FromWorld for PlantWind {
    fn from_world(world: &mut World) -> Self {
        let buffer = ShaderBuffer::new(
            wind_values(&Wind::default(), 0.0, &WindSettings::default()).to_vec(),
            RenderAssetUsages::default(),
        );
        Self(world.resource_mut::<Assets<ShaderBuffer>>().add(buffer))
    }
}

/// The fixed values of one plant mesh, as the shader reads them (see `wind_plant.wesl`).
#[derive(ShaderType, Reflect, Debug, Clone, Copy, Default, PartialEq)]
pub struct WindPlantUniform {
    /// xyz: unit axis in mesh space from the foot to the tip, w: the foot along it.
    up: Vec4,
    /// x: height from foot to tip (m, mesh space), y: `wind_strength`.
    shape: Vec4,
}

/// The wind part of [`WindPlantMaterial`].
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct WindPlantExtension {
    #[uniform(100)]
    pub params: WindPlantUniform,
    /// [`PlantWind`]'s buffer.
    #[storage(101, read_only)]
    pub wind: Handle<ShaderBuffer>,
}

impl MaterialExtension for WindPlantExtension {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
}

#[derive(Deserialize)]
struct PlantExtras {
    wind: Option<String>,
    wind_strength: Option<f32>,
}

/// The plant keys of a node's extras, if it has `wind: plant`.
fn parse(json: &str) -> Option<WindPlant> {
    let extras: PlantExtras = serde_json::from_str(json).ok()?;
    (extras.wind.as_deref() == Some("plant")).then(|| WindPlant {
        strength: extras.wind_strength.unwrap_or(1.0),
    })
}

fn tag_plants(mut commands: Commands, nodes: Query<(Entity, &GltfExtras), Changed<GltfExtras>>) {
    for (entity, extras) in &nodes {
        if let Some(plant) = parse(&extras.value) {
            commands
                .entity(entity)
                .insert(plant)
                .remove::<PlantConverted>();
        }
    }
}

/// The shape of a plant with bounds `min`..`max` (mesh space) growing along `up` (mesh space).
fn plant_shape(min: Vec3, max: Vec3, up: Vec3) -> PlantShape {
    let up = up.normalize_or(Vec3::Y);
    let (low, high) = (0..8)
        .map(|i| {
            Vec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 2 == 0 { min.y } else { max.y },
                if i & 4 == 0 { min.z } else { max.z },
            )
            .dot(up)
        })
        .fold((f32::MAX, f32::MIN), |(low, high), d| (low.min(d), high.max(d)));
    PlantShape {
        up,
        foot: low,
        height: (high - low).max(FLAT),
    }
}

#[allow(clippy::too_many_arguments)]
fn convert_meshes(
    mut commands: Commands,
    nodes: Query<(Entity, &WindPlant), Without<PlantConverted>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    transforms: Query<&Transform>,
    standard: Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    meshes: Res<Assets<Mesh>>,
    standard_materials: Res<Assets<StandardMaterial>>,
    mut plant_materials: ResMut<Assets<WindPlantMaterial>>,
    mut shared: ResMut<PlantMaterials>,
    plant_wind: Res<PlantWind>,
) {
    for (node, plant) in &nodes {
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
            let key = PlantKey {
                mesh: mesh.0.id(),
                material: material.0.id(),
                strength: plant.strength.to_bits(),
            };
            let handle = if let Some(handle) = shared.0.get(&key) {
                handle.clone()
            } else {
                let Some(bounds) = meshes.get(&mesh.0).and_then(MeshAabb::get_aabb) else {
                    continue;
                };
                let Some(base) = standard_materials.get(&material.0).cloned() else {
                    continue;
                };
                // The node's up axis seen from the mesh: rotations from the node down to it.
                // Scatter copies differ only above the node, so one shape fits all of them.
                let mut rotation = Quat::IDENTITY;
                let mut at = entity;
                while at != node {
                    rotation =
                        transforms.get(at).map_or(Quat::IDENTITY, |t| t.rotation) * rotation;
                    let Ok(parent) = parents.get(at) else {
                        break;
                    };
                    at = parent.parent();
                }
                let shape = plant_shape(
                    bounds.min().into(),
                    bounds.max().into(),
                    rotation.inverse() * Vec3::Y,
                );
                let handle = plant_materials.add(WindPlantMaterial {
                    base,
                    extension: WindPlantExtension {
                        params: WindPlantUniform {
                            up: shape.up.extend(shape.foot),
                            shape: Vec4::new(shape.height, plant.strength, 0.0, 0.0),
                        },
                        wind: plant_wind.0.clone(),
                    },
                });
                shared.0.insert(key, handle.clone());
                handle
            };
            commands
                .entity(entity)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert((MeshMaterial3d(handle), PlantMesh));
        }
        commands.entity(node).insert(PlantConverted);
    }
}

/// The contents of [`PlantWind`]'s buffer (`PlantWind` in `wind_plant.wesl`).
fn wind_values(wind: &Wind, delta: f32, settings: &WindSettings) -> [Vec4; 4] {
    let plants = &settings.plants;
    [
        (wind.level * wind.gust_factor).extend(wind.time),
        wind.gust_velocity.extend(wind.turbulence),
        Vec4::new(plants.bend, plants.max_bend, delta, 0.0),
        Vec4::new(
            plants.wave_length,
            plants.wave_speed,
            plants.wave_strength,
            plants.flutter,
        ),
    ]
}

fn update_wind(
    time: Res<Time>,
    settings: Res<WindSettings>,
    wind: Res<Wind>,
    plants: Query<(), With<PlantMesh>>,
    plant_wind: Res<PlantWind>,
    mut shared: ResMut<PlantMaterials>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    // The level with the plants is gone: let its materials go too.
    if plants.is_empty() {
        if !shared.0.is_empty() {
            shared.0.clear();
        }
        return;
    }
    let values = wind_values(&wind, time.delta_secs(), &settings);
    let Some(buffer) = buffers.get(&plant_wind.0) else {
        return;
    };
    if buffer.cast_slice::<Vec4>() != Some(&values[..])
        && let Some(mut buffer) = buffers.get_mut(&plant_wind.0)
        && let Some(slice) = buffer.cast_slice_mut::<Vec4>()
    {
        slice.copy_from_slice(&values);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_plant_keys() {
        assert_eq!(
            parse(r#"{ "wind": "plant", "wind_strength": 1.5 }"#),
            Some(WindPlant { strength: 1.5 })
        );
        assert_eq!(
            parse(r#"{ "wind": "plant" }"#),
            Some(WindPlant { strength: 1.0 })
        );
        assert_eq!(parse(r#"{ "wind": "cloth" }"#), None);
        assert_eq!(parse(r#"{ "zone_wind": [1, 0, 0] }"#), None);
    }

    #[test]
    fn a_tuft_grows_from_its_origin() {
        // 0.6 m high, foot at the origin.
        let shape = plant_shape(Vec3::new(-0.2, 0.0, -0.2), Vec3::new(0.2, 0.6, 0.2), Vec3::Y);
        assert_eq!(shape.foot, 0.0);
        assert!((shape.height - 0.6).abs() < 1e-6);
    }

    #[test]
    fn a_mesh_turned_on_its_side_still_grows_up() {
        // Mesh lying along its own +Z, turned upright by its node: up is +Z in mesh space.
        let up = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2).inverse() * Vec3::Y;
        let shape = plant_shape(Vec3::new(-0.1, -0.1, 0.0), Vec3::new(0.1, 0.1, 1.2), up);
        assert!(shape.foot.abs() < 1e-5);
        assert!((shape.height - 1.2).abs() < 1e-5);
    }

    #[test]
    fn the_buffer_carries_the_gust_on_the_level_wind() {
        let wind = Wind {
            level: Vec3::new(2.0, 0.0, 1.0),
            gust_factor: 1.5,
            gust_velocity: Vec3::X,
            turbulence: 0.4,
            time: 3.0,
            ..default()
        };
        let settings = WindSettings::default();
        let values = wind_values(&wind, 0.016, &settings);
        assert_eq!(values[0], Vec4::new(3.0, 0.0, 1.5, 3.0));
        assert_eq!(values[1], Vec4::new(1.0, 0.0, 0.0, 0.4));
        assert_eq!(values[2].x, settings.plants.bend);
    }
}
