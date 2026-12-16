//! Projected decals (Bevy's clustered decals): stains, puddles, blood, bullet holes.
//!
//! - Gameplay code: `commands.trigger(SpawnDecal { .. })`. At most `decals.max_runtime`
//!   runtime decals exist; the oldest disappears first.
//! - upstruct: a box marker with `"decal": "<kind>"` (or `"decal_texture": "<file>.png"`,
//!   relative to the glTF) projects along its local -Z. Width, height and depth come from the
//!   marker's `volume.size` (x, y, z); `decal_size: [w, h]` and `decal_depth` (meters) override
//!   it. Without either, the kind's default size and [`LEVEL_DEPTH`] apply. The node's scale
//!   scales the box. Level decals don't count towards the budget.
//!
//! Pixel alignment: positions are snapped to the texel grid ([`TexelDensity`]); level decals
//! additionally snap their roll to 90° steps, so their pixels line up with the textures.
//!
//! Clustered decals need bindless textures (Vulkan, DX12; not macOS or the web). Where they
//! are unavailable, decals are skipped with one warning and the game runs on.

use bevy::gltf::GltfExtras;
use bevy::image::ImageLoaderSettings;
use bevy::light::ClusteredDecal;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use serde::Deserialize;

use super::RenderSettings;
use super::textures::TexelDensity;
use super::zones::VolumeExtras;

/// Thickness of the projection box for runtime decals (meters), centred on the surface.
const RUNTIME_DEPTH: f32 = 0.2;
/// Default projection depth for level decals.
const LEVEL_DEPTH: f32 = 0.25;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<RuntimeDecalCounter>()
        .add_systems(Startup, (check_support, load_textures))
        .add_observer(on_spawn_decal)
        .add_systems(Update, (decals_from_extras, limit_runtime_decals))
        .add_systems(
            PostUpdate,
            place_level_decals.after(TransformSystems::Propagate),
        );
}

/// The built-in decal images (`assets/decals/<name>.png`, replaceable).
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecalKind {
    BulletHole,
    Blood,
    Scorch,
    Puddle,
    Dirt,
}

impl DecalKind {
    const ALL: [Self; 5] = [
        Self::BulletHole,
        Self::Blood,
        Self::Scorch,
        Self::Puddle,
        Self::Dirt,
    ];

    fn file(self) -> &'static str {
        match self {
            Self::BulletHole => "decals/bullet_hole.png",
            Self::Blood => "decals/blood.png",
            Self::Scorch => "decals/scorch.png",
            Self::Puddle => "decals/puddle.png",
            Self::Dirt => "decals/dirt.png",
        }
    }

    /// Metallic-roughness map (linear), for decals that change the surface finish.
    fn metallic_roughness_file(self) -> Option<&'static str> {
        match self {
            Self::Puddle => Some("decals/puddle_mr.png"),
            _ => None,
        }
    }

    /// Edge length in meters when not given.
    fn default_size(self) -> f32 {
        match self {
            Self::BulletHole => 0.25,
            Self::Blood | Self::Scorch | Self::Dirt => 1.0,
            Self::Puddle => 1.5,
        }
    }
}

/// Places a decal on a surface: `commands.trigger(SpawnDecal { .. })`.
#[derive(Event, Debug, Clone)]
pub struct SpawnDecal {
    pub kind: DecalKind,
    /// Point on the surface.
    pub position: Vec3,
    /// Surface normal (pointing away from the surface).
    pub normal: Vec3,
    /// Edge length in meters; `None` = the kind's default.
    pub size: Option<f32>,
    /// Rotation around the normal (radians).
    pub angle: f32,
}

/// Whether this platform can render clustered decals.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecalSupport(pub bool);

/// Loaded decal images.
#[derive(Resource)]
struct DecalTextures(Vec<(DecalKind, Handle<Image>, Option<Handle<Image>>)>);

impl DecalTextures {
    fn decal(&self, kind: DecalKind) -> ClusteredDecal {
        let (_, base, mr) = self
            .0
            .iter()
            .find(|(k, _, _)| *k == kind)
            .expect("all kinds are loaded");
        ClusteredDecal {
            base_color_texture: Some(base.clone()),
            metallic_roughness_texture: mr.clone(),
            ..default()
        }
    }
}

/// A decal spawned at runtime; `order` grows, the smallest is the oldest.
#[derive(Component, Debug)]
struct RuntimeDecal {
    order: u64,
}

#[derive(Resource, Default)]
struct RuntimeDecalCounter(u64);

fn check_support(
    mut commands: Commands,
    device: Option<Res<bevy::render::renderer::RenderDevice>>,
    adapter: Option<Res<bevy::render::renderer::RenderAdapter>>,
    existing: Option<Res<DecalSupport>>,
) {
    if existing.is_some() {
        return;
    }
    let usable = match (device, adapter) {
        (Some(device), Some(adapter)) => {
            bevy::pbr::decal::clustered::clustered_decals_are_usable(&device, &adapter)
        }
        _ => false,
    };
    if !usable {
        warn!("Clustered decals are not supported here; decals are skipped");
    }
    commands.insert_resource(DecalSupport(usable));
}

fn load_textures(mut commands: Commands, asset_server: Res<AssetServer>) {
    let textures = DecalKind::ALL
        .iter()
        .map(|&kind| {
            let base = asset_server.load(kind.file());
            let mr = kind.metallic_roughness_file().map(|file| {
                asset_server
                    .load_builder()
                    .with_settings::<ImageLoaderSettings>(|s| s.is_srgb = false)
                    .load(file)
            });
            (kind, base, mr)
        })
        .collect();
    commands.insert_resource(DecalTextures(textures));
}

/// Rotation whose -Z points into the surface along `-normal`. The roll is measured against
/// world up (or world -Z on floors and ceilings), optionally snapped to 90° steps.
fn decal_rotation(normal: Vec3, roll: f32, snap_roll: bool) -> Quat {
    let normal = normal.normalize_or(Vec3::Y);
    let reference_up = if normal.y.abs() > 0.9 {
        Vec3::NEG_Z
    } else {
        Vec3::Y
    };
    let roll = if snap_roll {
        (roll / std::f32::consts::FRAC_PI_2).round() * std::f32::consts::FRAC_PI_2
    } else {
        roll
    };
    Transform::IDENTITY
        .looking_to(-normal, reference_up)
        .rotation
        * Quat::from_rotation_z(roll)
}

#[allow(clippy::too_many_arguments)]
fn on_spawn_decal(
    decal: On<SpawnDecal>,
    mut commands: Commands,
    support: Option<Res<DecalSupport>>,
    textures: Option<Res<DecalTextures>>,
    density: Res<TexelDensity>,
    mut counter: ResMut<RuntimeDecalCounter>,
) {
    let (Some(support), Some(textures)) = (support, textures) else {
        return;
    };
    if !support.0 {
        return;
    }
    let size = decal.size.unwrap_or(decal.kind.default_size());
    counter.0 += 1;
    commands.spawn((
        Name::new("Decal"),
        textures.decal(decal.kind),
        Transform::from_translation(density.snap(decal.position))
            .with_rotation(decal_rotation(decal.normal, decal.angle, false))
            .with_scale(Vec3::new(size, size, RUNTIME_DEPTH)),
        RuntimeDecal { order: counter.0 },
    ));
}

fn limit_runtime_decals(
    mut commands: Commands,
    settings: Res<RenderSettings>,
    decals: Query<(Entity, &RuntimeDecal)>,
) {
    let max = settings.decals.max_runtime;
    let count = decals.iter().len();
    if count <= max {
        return;
    }
    let mut all: Vec<_> = decals.iter().collect();
    all.sort_by_key(|(_, decal)| decal.order);
    for (entity, _) in all.into_iter().take(count - max) {
        commands.entity(entity).despawn();
    }
}

#[derive(Deserialize)]
struct DecalExtras {
    decal: Option<DecalKind>,
    decal_texture: Option<String>,
    decal_size: Option<[f32; 2]>,
    decal_depth: Option<f32>,
    volume: Option<VolumeExtras>,
}

impl DecalExtras {
    /// Projection box in the node's local space: `decal_size` / `decal_depth`, else the
    /// marker's box, else the defaults.
    fn local_box(&self, default_size: f32) -> (Vec3, Vec3) {
        let volume = self.volume.as_ref().filter(|volume| volume.shape == "box");
        let center = volume.map_or(Vec3::ZERO, |volume| Vec3::from(volume.center));
        let size = self
            .decal_size
            .map(Vec2::from)
            .or(volume.map(|volume| Vec2::new(volume.size[0], volume.size[1])))
            .unwrap_or(Vec2::splat(default_size));
        let depth = self
            .decal_depth
            .or(volume.map(|volume| volume.size[2]))
            .unwrap_or(LEVEL_DEPTH);
        (center, size.extend(depth))
    }
}

/// A level decal waiting for its node's world transform.
#[derive(Component, Debug, Clone)]
struct PendingDecal {
    decal: ClusteredDecal,
    /// Box centre in the node's local space.
    center: Vec3,
    /// Width, height, depth in the node's local space (meters before the node's scale).
    size: Vec3,
}

fn decals_from_extras(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>,
    parents: Query<&ChildOf>,
    asset_roots: Query<&WorldAssetRoot>,
    textures: Option<Res<DecalTextures>>,
    asset_server: Res<AssetServer>,
) {
    let Some(textures) = textures else {
        return;
    };
    for (entity, extras) in &nodes {
        let Ok(extras) = serde_json::from_str::<DecalExtras>(&extras.value) else {
            continue;
        };
        let (decal, default_size) = if let Some(file) = &extras.decal_texture {
            let Some(path) = parents
                .iter_ancestors(entity)
                .find_map(|ancestor| asset_roots.get(ancestor).ok())
                .and_then(|root| root.0.path())
                .and_then(|gltf| gltf.resolve_embed_str(file).ok())
            else {
                warn!("Decal texture `{file}` could not be resolved");
                continue;
            };
            let decal = ClusteredDecal {
                base_color_texture: Some(asset_server.load(path)),
                ..default()
            };
            (decal, 1.0)
        } else if let Some(kind) = extras.decal {
            (textures.decal(kind), kind.default_size())
        } else {
            continue;
        };
        let (center, size) = extras.local_box(default_size);
        commands.entity(entity).insert(PendingDecal {
            decal,
            center,
            size,
        });
    }
}

/// Level decals become standalone entities with a snapped world transform (levels are
/// static, so they don't need to follow their node).
fn place_level_decals(
    mut commands: Commands,
    support: Option<Res<DecalSupport>>,
    density: Res<TexelDensity>,
    pending: Query<(Entity, &GlobalTransform, &PendingDecal)>,
) {
    let usable = support.is_some_and(|support| support.0);
    for (entity, transform, pending) in &pending {
        commands.entity(entity).remove::<PendingDecal>();
        if !usable {
            continue;
        }
        let (scale, rotation, _) = transform.to_scale_rotation_translation();
        let translation = transform.transform_point(pending.center);
        let normal = rotation * Vec3::Z;
        let up = rotation * Vec3::Y;
        // Roll of the node's up against the reference used by `decal_rotation`.
        let base = decal_rotation(normal, 0.0, false);
        let base_up = base * Vec3::Y;
        let roll = base_up.cross(up).dot(normal).atan2(base_up.dot(up));
        commands.spawn((
            Name::new("Level decal"),
            pending.decal.clone(),
            Transform::from_translation(density.snap(translation))
                .with_rotation(decal_rotation(normal, roll, true))
                .with_scale(pending.size * scale.abs()),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin))
            .init_asset::<Image>()
            .init_resource::<RenderSettings>()
            .init_resource::<TexelDensity>()
            .insert_resource(DecalSupport(true))
            .add_plugins(plugin);
        app.update();
        app
    }

    fn spawn(app: &mut App, position: Vec3) {
        app.world_mut().commands().trigger(SpawnDecal {
            kind: DecalKind::Blood,
            position,
            normal: Vec3::Y,
            size: None,
            angle: 0.3,
        });
    }

    #[test]
    fn runtime_decals_are_capped_and_snapped() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<RenderSettings>()
            .decals
            .max_runtime = 2;
        for i in 0..3 {
            spawn(&mut app, Vec3::new(i as f32 + 0.004, 0.0, 0.0));
            app.update();
        }
        app.update();
        let mut decals = app
            .world_mut()
            .query_filtered::<&Transform, With<ClusteredDecal>>();
        let mut xs: Vec<f32> = decals.iter(app.world()).map(|t| t.translation.x).collect();
        xs.sort_by(f32::total_cmp);
        // The oldest (x = 0) is gone; positions sit on the 1/32 m grid.
        assert_eq!(xs, vec![1.0, 2.0]);
    }

    #[test]
    fn decal_projects_into_the_surface() {
        for normal in [Vec3::Y, Vec3::X, Vec3::new(0.0, 0.0, -1.0)] {
            let rotation = decal_rotation(normal, 0.7, true);
            // -Z of the decal points into the surface.
            assert!((rotation * Vec3::NEG_Z).distance(-normal) < 1e-5);
        }
        // Snapped roll: the decal's up is the reference up turned by a multiple of 90°.
        let up = decal_rotation(Vec3::X, 0.7, true) * Vec3::Y;
        assert!(up.distance(Vec3::Y) < 1e-5);
    }

    #[test]
    fn unsupported_platform_spawns_nothing() {
        let mut app = app();
        app.insert_resource(DecalSupport(false));
        spawn(&mut app, Vec3::ZERO);
        app.update();
        let count = app
            .world_mut()
            .query::<&ClusteredDecal>()
            .iter(app.world())
            .count();
        assert_eq!(count, 0);
    }

    #[test]
    fn level_decal_box_comes_from_the_marker_volume() {
        let parse = |json: &str| serde_json::from_str::<DecalExtras>(json).unwrap();
        let marker = parse(
            r#"{ "decal": "blood", "volume": { "shape": "box", "center": [0, 0, 0], "size": [2, 1.5, 0.3] } }"#,
        );
        assert_eq!(
            marker.local_box(1.0),
            (Vec3::ZERO, Vec3::new(2.0, 1.5, 0.3))
        );
        let overridden = parse(
            r#"{ "decal": "blood", "decal_size": [0.5, 0.5], "decal_depth": 0.1,
                 "volume": { "shape": "box", "size": [2, 1.5, 0.3] } }"#,
        );
        assert_eq!(overridden.local_box(1.0).1, Vec3::new(0.5, 0.5, 0.1));
        let bare = parse(r#"{ "decal": "puddle" }"#);
        assert_eq!(bare.local_box(1.5).1, Vec3::new(1.5, 1.5, LEVEL_DEPTH));
    }

    #[test]
    fn level_decal_follows_node_scale_and_box_center() {
        let mut app = app();
        // Floor decal: rotated -90° about X, scaled x2 in width.
        app.world_mut().spawn((
            Transform::from_xyz(4.0, 0.0, 0.0)
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::new(2.0, 1.0, 1.0)),
            GltfExtras {
                value: r#"{ "decal": "blood", "volume": { "shape": "box", "center": [0, 0, -0.125], "size": [1, 1, 0.25] } }"#.into(),
            },
        ));
        for _ in 0..3 {
            app.update();
        }
        let mut decals = app
            .world_mut()
            .query_filtered::<&Transform, With<ClusteredDecal>>();
        let decal = decals.single(app.world()).unwrap();
        assert!((decal.scale - Vec3::new(2.0, 1.0, 0.25)).length() < 1e-5);
        // Centre 0.125 m along local -Z, which points down on the floor (on the 1/32 m grid).
        assert!((decal.translation - Vec3::new(4.0, -0.125, 0.0)).length() < 1e-5);
        assert!((decal.rotation * Vec3::NEG_Z).distance(Vec3::NEG_Y) < 1e-5);
    }
}
