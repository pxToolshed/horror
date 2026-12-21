//! Procedural pixel sky, optionally with a painted sky map from upstruct laid over it.
//!
//! The sky is a sphere drawn around the camera at the far plane with its own shader
//! (`assets/shaders/sky.wesl`): a gradient from horizon to zenith, drifting noise clouds, a
//! sun or moon disc with glow, and stars. The view direction is snapped to a grid of
//! `pixels_per_turn`, so the sky has texels like the level textures.
//!
//! - Values come from the `sky` section of the render settings; zones override colours, cloud
//!   coverage and stars ([`SkyZone`]) and the sky blends like exposure and fog.
//! - The horizon follows the distance fog colour unless `horizon_color` is set, so distant
//!   geometry fades into the sky without a seam.
//! - The disc points towards the first directional light (sun or moon), else `sun_direction`.
//! - A glTF node with `"sky_texture": "<cubemap>.ktx2"` (path relative to the glTF file) lays a
//!   sky map over the procedural sky ([`SkyMap`]): painted pixels cover it, transparent pixels
//!   let it show through. Optional keys: `sky_texture_filter` (`"smooth"` = linear, default, or
//!   `"pixel"` = nearest) and `sky_texture_brightness` (multiplier, 1 = as painted). The map
//!   belongs to the node: it goes away with the level.
//! - [`SkyMapOverride`] replaces the level's sky map with another file or none (dev tools: the
//!   sky section of the level panel); it outlives level switches until set back to `Level`.
//! - The distance file upstruct writes next to it (`<name>.depth.ktx2`, metres per pixel, 0
//!   where nothing opaque was hit) lets the current distance fog cover far ridges more than
//!   near ones. Its distances are scaled by `sky.map_fog_distance_scale`, so a 60 m fog does not
//!   swallow a tree line at 300 m. Without the file the map is shown without fog.
//! - Cube faces follow the KTX2 / Vulkan convention in world coordinates (Y up, −Z forward),
//!   as upstruct exports them; the shader samples with the world direction as it is.
//!
//! Sky colours are on-screen linear values like the fog colour: they ignore the exposure.

use bevy::asset::AssetPath;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::gltf::GltfExtras;
use bevy::image::{ImageLoaderSettings, ImageSampler};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{FogFalloff, MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use bevy::transform::TransformSystems;
use serde::Deserialize;

use super::RenderSettings;
use super::distance_fog::DistanceFogAdaptation;
use super::settings::FogCurve;
use super::zones::{ZoneProbe, ZoneVolume, approach, probe_point, zone_at};

const SHADER_PATH: &str = "shaders/sky.wesl";

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<SkyMaterial>::default())
        .init_resource::<SkyBlend>()
        .init_resource::<SkyMapOverride>()
        .init_resource::<OverrideMap>()
        .add_systems(Startup, spawn_sky)
        .add_systems(Update, (sky_map_from_extras, load_override))
        .add_systems(
            PostUpdate,
            (pick_target_sky, blend_sky, update_sky_material)
                .chain()
                .after(TransformSystems::Propagate),
        );
}

/// Zone with its own sky mood; missing values fall back to the render settings.
#[derive(Component, Reflect, Debug, Clone, Default, PartialEq)]
#[reflect(Component)]
#[require(ZoneVolume)]
pub struct SkyZone {
    pub zenith_color: Option<Vec3>,
    pub horizon_color: Option<Vec3>,
    pub cloud_color: Option<Vec3>,
    pub cloud_coverage: Option<f32>,
    pub stars: Option<f32>,
}

/// The values the sky currently shows and blends towards (global, follows the first camera).
#[derive(Resource, Debug, Clone, Default)]
pub struct SkyBlend {
    current: SkyMood,
    target: SkyMood,
    initialized: bool,
}

/// The zone-dependent part of the sky. `horizon: None` = follow the fog colour.
#[derive(Debug, Clone, Default, PartialEq)]
struct SkyMood {
    zenith: Vec3,
    horizon: Option<Vec3>,
    cloud_color: Vec3,
    cloud_coverage: f32,
    stars: f32,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone, Default)]
pub struct SkyMaterial {
    #[uniform(0)]
    sky: SkyUniform,
    /// Painted sky map (sRGB, straight alpha); set only once loaded.
    #[texture(1, dimension = "cube")]
    #[sampler(2)]
    map: Option<Handle<Image>>,
    /// Distance per sky map pixel in metres; set only once loaded.
    #[texture(3, dimension = "cube")]
    #[sampler(4)]
    map_depth: Option<Handle<Image>>,
}

#[derive(ShaderType, Debug, Clone, Default, PartialEq)]
struct SkyUniform {
    zenith: Vec4,
    horizon: Vec4,
    ground: Vec4,
    sun_direction: Vec4,
    sun_color: Vec4,
    cloud_color: Vec4,
    cloud: Vec4,
    stars: Vec4,
    /// x: map loaded (0/1), y: brightness, z: fog density for map distances, w: depth loaded.
    map: Vec4,
    /// rgb: fog colour the map fades into, w: 1 for the squared fog curve, 0 for exponential.
    map_fog: Vec4,
}

impl Material for SkyMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    // The sky must not end up in the depth prepass (SSAO, contact shadows) or shadow maps.
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Seen from inside.
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Marks the procedural sky entity.
#[derive(Component)]
struct ProceduralSky;

fn spawn_sky(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    commands.spawn((
        Name::new("Sky"),
        ProceduralSky,
        Mesh3d(meshes.add(Sphere::new(1.0).mesh().uv(32, 16))),
        MeshMaterial3d(materials.add(SkyMaterial::default())),
        NoFrustumCulling,
        NotShadowCaster,
        NotShadowReceiver,
    ));
}

fn mood_from_settings(settings: &RenderSettings) -> SkyMood {
    let sky = &settings.sky;
    SkyMood {
        zenith: Vec3::from(sky.zenith_color),
        horizon: sky.horizon_color.map(Vec3::from),
        cloud_color: Vec3::from(sky.cloud_color),
        cloud_coverage: sky.cloud_coverage,
        stars: sky.star_density,
    }
}

fn pick_target_sky(
    settings: Res<RenderSettings>,
    zones: Query<(&ZoneVolume, &GlobalTransform, &SkyZone)>,
    cameras: Query<(&GlobalTransform, Option<&ZoneProbe>), With<Camera3d>>,
    mut blend: ResMut<SkyBlend>,
) {
    let mut mood = mood_from_settings(&settings);
    if let Some(zone) = cameras
        .iter()
        .next()
        .and_then(|(camera, probe)| zone_at(zones.iter(), probe_point(camera, probe)))
    {
        mood.zenith = zone.zenith_color.unwrap_or(mood.zenith);
        mood.horizon = zone.horizon_color.or(mood.horizon);
        mood.cloud_color = zone.cloud_color.unwrap_or(mood.cloud_color);
        mood.cloud_coverage = zone.cloud_coverage.unwrap_or(mood.cloud_coverage);
        mood.stars = zone.stars.unwrap_or(mood.stars);
    }
    if blend.target != mood {
        blend.target = mood;
    }
}

fn blend_sky(time: Res<Time>, settings: Res<RenderSettings>, mut blend: ResMut<SkyBlend>) {
    let blend = &mut *blend;
    if !blend.initialized {
        blend.current = blend.target.clone();
        blend.initialized = true;
        return;
    }
    let secs = settings.sky.blend_secs;
    let delta = time.delta_secs();
    let vec = |current: Vec3, target: Vec3| {
        Vec3::new(
            approach(current.x, target.x, secs, delta),
            approach(current.y, target.y, secs, delta),
            approach(current.z, target.z, secs, delta),
        )
    };
    let (current, target) = (&mut blend.current, &blend.target);
    current.zenith = vec(current.zenith, target.zenith);
    // A horizon that follows the fog already blends with the fog.
    current.horizon = match (current.horizon, target.horizon) {
        (Some(c), Some(t)) => Some(vec(c, t)),
        (_, t) => t,
    };
    current.cloud_color = vec(current.cloud_color, target.cloud_color);
    current.cloud_coverage = approach(current.cloud_coverage, target.cloud_coverage, secs, delta);
    current.stars = approach(current.stars, target.stars, secs, delta);
}

#[allow(clippy::too_many_arguments)]
fn update_sky_material(
    time: Res<Time>,
    settings: Res<RenderSettings>,
    blend: Res<SkyBlend>,
    fog: Query<&DistanceFogAdaptation, With<Camera3d>>,
    suns: Query<&GlobalTransform, With<DirectionalLight>>,
    mut sky: Query<(&MeshMaterial3d<SkyMaterial>, &mut Visibility), With<ProceduralSky>>,
    maps: Query<&SkyMap>,
    sky_override: Res<SkyMapOverride>,
    override_map: Res<OverrideMap>,
    images: Res<Assets<Image>>,
    mut image_events: MessageReader<AssetEvent<Image>>,
    mut materials: ResMut<Assets<SkyMaterial>>,
    mut wind_offset: Local<Vec2>,
) {
    let map = match sky_override.0 {
        SkyMapChoice::Level => maps.iter().next(),
        SkyMapChoice::None => None,
        SkyMapChoice::File { .. } => override_map.0.as_ref(),
    };
    let loaded = |handle: &Handle<Image>| images.contains(handle.id()).then(|| handle.clone());
    let map_color = map.and_then(|map| loaded(&map.color));
    let map_depth = map.and_then(|map| loaded(&map.depth));
    // A hot-reloaded image needs a new bind group, which only a changed material gets.
    let reloaded = image_events.read().fold(false, |reloaded, event| {
        let AssetEvent::Modified { id } = event else {
            return reloaded;
        };
        reloaded
            || map_color.as_ref().is_some_and(|h| h.id() == *id)
            || map_depth.as_ref().is_some_and(|h| h.id() == *id)
    });

    let Ok((material, mut visibility)) = sky.single_mut() else {
        return;
    };
    let visible = settings.sky.enabled;
    let wanted = if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    visibility.set_if_neq(wanted);
    if !visible {
        return;
    }

    let s = &settings.sky;
    *wind_offset += Vec2::from(s.cloud_wind) * time.delta_secs();
    let fog = fog.iter().next();
    let fog_color = fog
        .map(|fog| fog.current_color)
        .unwrap_or(Vec3::from(settings.distance_fog.color));
    let fog_visibility = fog
        .map(|fog| fog.current_visibility)
        .unwrap_or(settings.distance_fog.visibility);
    let fog_curve = fog
        .map(DistanceFogAdaptation::current_curve)
        .unwrap_or(settings.distance_fog.falloff);
    let map_fog_density = if settings.distance_fog.enabled {
        let visibility = fog_visibility.max(0.1);
        let density = FogFalloff::koschmieder(
            visibility,
            FogFalloff::REVISED_KOSCHMIEDER_CONTRAST_THRESHOLD,
        );
        // Same curve as the scene's fog: squared reaches the same density at `visibility`.
        let density = match fog_curve {
            FogCurve::Exponential => density,
            FogCurve::ExponentialSquared => (density * visibility).sqrt() / visibility,
        };
        density * s.map_fog_distance_scale.max(0.0)
    } else {
        0.0
    };
    let sun_direction = suns
        .iter()
        .next()
        .map(|sun| sun.back().as_vec3())
        .unwrap_or_else(|| Vec3::from(s.sun_direction).normalize_or(Vec3::Y));
    let mood = &blend.current;
    let uniform = SkyUniform {
        zenith: mood.zenith.extend(1.0),
        horizon: mood.horizon.unwrap_or(fog_color).extend(1.0),
        ground: Vec3::from(s.ground_color).extend(1.0),
        sun_direction: sun_direction.extend(s.sun_size_deg.max(0.0).to_radians().cos()),
        sun_color: Vec3::from(s.sun_color).extend(s.sun_glow),
        cloud_color: mood.cloud_color.extend(mood.cloud_coverage.clamp(0.0, 1.0)),
        cloud: Vec4::new(s.cloud_scale, wind_offset.x, wind_offset.y, 0.0),
        stars: Vec4::new(
            mood.stars.clamp(0.0, 1.0),
            s.star_brightness,
            time.elapsed_secs_wrapped(),
            s.pixels_per_turn as f32,
        ),
        map: Vec4::new(
            if map_color.is_some() { 1.0 } else { 0.0 },
            map.map_or(1.0, |map| map.brightness),
            map_fog_density,
            if map_depth.is_some() { 1.0 } else { 0.0 },
        ),
        map_fog: fog_color.extend(match fog_curve {
            FogCurve::Exponential => 0.0,
            FogCurve::ExponentialSquared => 1.0,
        }),
    };
    let changed = materials
        .get(&material.0)
        .is_some_and(|m| m.sky != uniform || m.map != map_color || m.map_depth != map_depth);
    if (changed || reloaded)
        && let Some(mut material) = materials.get_mut(&material.0)
    {
        material.sky = uniform;
        material.map = map_color;
        material.map_depth = map_depth;
    }
}

/// How a sky map is sampled; should match the export's `sky_sampling`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SkyFilter {
    /// Linear filtering, for soft painted skies.
    #[default]
    Smooth,
    /// Nearest filtering, for hard pixel skies.
    Pixel,
}

impl SkyFilter {
    #[cfg_attr(not(feature = "dev"), allow(dead_code))] // Used by the dev tools.
    pub const ALL: [Self; 2] = [Self::Smooth, Self::Pixel];

    #[cfg_attr(not(feature = "dev"), allow(dead_code))] // Used by the dev tools.
    pub fn name(self) -> &'static str {
        match self {
            Self::Smooth => "smooth",
            Self::Pixel => "pixel",
        }
    }

    fn sampler(self) -> ImageSampler {
        match self {
            Self::Smooth => ImageSampler::linear(),
            Self::Pixel => ImageSampler::nearest(),
        }
    }
}

/// Which sky map the sky shows.
#[cfg_attr(not(feature = "dev"), allow(dead_code))] // Used by the dev tools.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SkyMapChoice {
    /// The level's own (`sky_texture` on a level node), if it has one.
    #[default]
    Level,
    /// None: only the procedural sky.
    None,
    /// This file instead of the level's (path relative to `assets/`, e.g.
    /// `levels/skies/forest.ktx2`), with the distance file next to it.
    File { path: String, filter: SkyFilter },
}

/// Replaces the level's sky map (set by the dev tools); stays across level switches.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct SkyMapOverride(pub SkyMapChoice);

/// The loaded map of a [`SkyMapChoice::File`] override.
#[derive(Resource, Debug, Default)]
struct OverrideMap(Option<SkyMap>);

/// A painted sky map from a level node's `sky_texture`; lives on that node, so it goes away
/// with the level. The sky shows the first one it finds.
#[derive(Component, Debug, Clone)]
pub struct SkyMap {
    /// The map's asset path (relative to `assets/`).
    path: String,
    filter: SkyFilter,
    color: Handle<Image>,
    /// `<name>.depth.ktx2` next to the map; may be missing.
    depth: Handle<Image>,
    brightness: f32,
}

impl SkyMap {
    fn load(
        asset_server: &AssetServer,
        color_path: AssetPath<'static>,
        depth_path: AssetPath<'static>,
        filter: SkyFilter,
        brightness: f32,
    ) -> Self {
        let load = |path: AssetPath<'static>| -> Handle<Image> {
            asset_server
                .load_builder()
                .with_settings::<ImageLoaderSettings>(move |s| s.sampler = filter.sampler())
                .load(path)
        };
        Self {
            path: color_path.to_string(),
            filter,
            color: load(color_path),
            depth: load(depth_path),
            brightness,
        }
    }

    /// The map's asset path (relative to `assets/`).
    #[cfg_attr(not(feature = "dev"), allow(dead_code))] // Used by the dev tools.
    pub fn path(&self) -> &str {
        &self.path
    }

    #[cfg_attr(not(feature = "dev"), allow(dead_code))] // Used by the dev tools.
    pub fn filter(&self) -> SkyFilter {
        self.filter
    }
}

#[derive(Deserialize)]
struct SkyMapExtras {
    sky_texture: Option<String>,
    sky_texture_brightness: Option<f32>,
    sky_texture_filter: Option<String>,
}

/// The distance file upstruct writes next to `file`: `<name>.depth.ktx2`.
fn depth_file(file: &str) -> String {
    match file.strip_suffix(".ktx2") {
        Some(stem) => format!("{stem}.depth.ktx2"),
        None => format!("{file}.depth.ktx2"),
    }
}

fn filter_from_key(filter: Option<&str>, file: &str) -> SkyFilter {
    match filter {
        None | Some("smooth") => SkyFilter::Smooth,
        Some("pixel") => SkyFilter::Pixel,
        Some(other) => {
            warn!("Sky texture `{file}`: unknown sky_texture_filter `{other}`, using smooth");
            SkyFilter::Smooth
        }
    }
}

fn sky_map_from_extras(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>,
    parents: Query<&ChildOf>,
    asset_roots: Query<&WorldAssetRoot>,
    asset_server: Res<AssetServer>,
) {
    for (entity, extras) in &nodes {
        let Ok(SkyMapExtras {
            sky_texture: Some(file),
            sky_texture_brightness,
            sky_texture_filter,
        }) = serde_json::from_str::<SkyMapExtras>(&extras.value)
        else {
            continue;
        };
        let Some(gltf) = parents
            .iter_ancestors(entity)
            .find_map(|ancestor| asset_roots.get(ancestor).ok())
            .and_then(|root| root.0.path())
        else {
            warn!("Sky texture `{file}` could not be resolved");
            continue;
        };
        let (Ok(color_path), Ok(depth_path)) = (
            gltf.resolve_embed_str(&file),
            gltf.resolve_embed_str(&depth_file(&file)),
        ) else {
            warn!("Sky texture `{file}` could not be resolved");
            continue;
        };
        commands.entity(entity).insert(SkyMap::load(
            &asset_server,
            color_path,
            depth_path,
            filter_from_key(sky_texture_filter.as_deref(), &file),
            sky_texture_brightness.unwrap_or(1.0),
        ));
    }
}

/// Loads the file of a [`SkyMapChoice::File`] override when the choice changes.
fn load_override(
    sky_override: Res<SkyMapOverride>,
    mut override_map: ResMut<OverrideMap>,
    asset_server: Res<AssetServer>,
) {
    if !sky_override.is_changed() {
        return;
    }
    override_map.0 = match &sky_override.0 {
        SkyMapChoice::File { path, filter } => Some(SkyMap::load(
            &asset_server,
            AssetPath::from(path.clone()),
            AssetPath::from(depth_file(path)),
            *filter,
            1.0,
        )),
        SkyMapChoice::Level | SkyMapChoice::None => None,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_overrides_only_given_values() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .init_resource::<RenderSettings>()
            .init_resource::<SkyBlend>()
            .add_systems(Update, (pick_target_sky, blend_sky).chain());
        app.world_mut().spawn(Camera3d::default());
        app.world_mut().spawn((
            SkyZone {
                cloud_coverage: Some(1.0),
                ..default()
            },
            ZoneVolume {
                half_extents: Vec3::splat(5.0),
                ..default()
            },
        ));
        app.update();
        app.update();
        let blend = app.world().resource::<SkyBlend>();
        let defaults = mood_from_settings(&RenderSettings::default());
        assert_eq!(blend.target.cloud_coverage, 1.0);
        assert_eq!(blend.target.zenith, defaults.zenith);
        assert_eq!(blend.target.horizon, defaults.horizon);
        // The first frame jumps, later frames blend.
        assert_eq!(blend.current, blend.target);
    }

    #[test]
    fn depth_file_sits_next_to_the_map() {
        assert_eq!(depth_file("skies/forest.ktx2"), "skies/forest.depth.ktx2");
        assert_eq!(depth_file("forest"), "forest.depth.ktx2");
    }
}
