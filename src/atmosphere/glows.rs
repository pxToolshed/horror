//! Soft light cones and halos in the fog, faked without volumetric fog.
//!
//! Every point or spot light with `volumetric: true` (see `lights`) gets a glow: spot lights a
//! soft cone, point lights a round halo. The glow is drawn on the back faces of a sphere around
//! the light, and its shader integrates the light's in-scattering along each view ray inside
//! that sphere, with the light's colour, intensity, cone and range. The samples are placed
//! equiangularly around the light, so the bright part near the lamp stays smooth with few
//! samples: no steps, no edges, and it looks the same from every angle. Cameras get a depth
//! prepass while glows are on (`settings.rs`), so the ray ends at walls and floors and the glow
//! fades softly where it meets them; without it the sphere is only depth tested.
//!
//! How bright a glow is follows the fog: the scattering comes from the camera's distance fog
//! visibility (denser fog, brighter glow), and the distance fog swallows far glows like the rest
//! of the scene. `light_glow.strength` in the render settings scales every glow,
//! `volumetric_strength` on a light (or an ancestor node) scales its own.
//!
//! Lamps that flicker or are switched off dim their glow with their light.
//!
//! Walls block the glow of a light that casts shadows: each sample looks the point up in the
//! light's shadow map (one hardware comparison, the per-pixel noise softens the edges), so the
//! cone stops at a house and light falls through holes as shafts. Lights without shadows glow
//! through everything. `light_glow.shadows` turns this off (the Low preset does).

use bevy::light::{NotShadowCaster, NotShadowReceiver, VolumetricLight};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{FogFalloff, MaterialPipeline, MaterialPipelineKey, MeshPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, Face, RenderPipelineDescriptor, ShaderType,
    SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use bevy::transform::TransformSystems;

use super::RenderSettings;
use super::distance_fog::DistanceFogAdaptation;
use super::settings::FogCurve;

const SHADER_PATH: &str = "shaders/light_glow.wesl";

/// Spot lights wider than this (half angle, degrees) get a sphere around the light instead of
/// one around the cone.
const WIDE_SPOT_DEG: f32 = 60.0;

/// The proxy sphere is drawn this much larger than the glow, so a light that moved this frame
/// still fits inside it (the shader clips the glow to the exact sphere).
const PROXY_MARGIN: f32 = 1.1;

/// Below this colour intensity (after every factor) a glow is hidden.
const MIN_VISIBLE: f32 = 1e-6;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<GlowMaterial>::default())
        .add_systems(Update, (spawn_glows, despawn_orphan_glows))
        .add_systems(PostUpdate, update_glows.after(TransformSystems::Propagate));
}

/// Scales the glow of one light (`volumetric_strength` in the light's extras). 1 = as the
/// light's colour and intensity say.
#[derive(Component, Reflect, Debug, Clone, Copy)]
#[reflect(Component)]
pub struct GlowStrength(pub f32);

/// The glow drawn for a light.
#[derive(Component, Reflect, Debug, Clone, Copy)]
#[reflect(Component)]
pub struct LightGlow {
    pub light: Entity,
}

/// The light already has a glow.
#[derive(Component, Debug, Clone, Copy)]
struct HasGlow;

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone, Default)]
pub struct GlowMaterial {
    #[uniform(0)]
    glow: GlowUniform,
}

#[derive(ShaderType, Debug, Clone, Copy, Default, PartialEq)]
struct GlowUniform {
    /// rgb: light colour × intensity (cd) × scattering / 4π × strengths, w: core size (m).
    color: Vec4,
    /// xyz: light position, w: range (m).
    light: Vec4,
    /// xyz: spot direction, w: 1 for spot lights, 0 for point lights.
    direction: Vec4,
    /// x: spot scale, y: spot offset, z: noise strength, w: samples per pixel.
    params: Vec4,
    /// xyz: centre of the sphere the glow is drawn in, w: its radius.
    bounds: Vec4,
    /// x: distance fog density, y: 1 for the squared fog curve, 0 for exponential,
    /// z: 1 when walls block the glow through the light's shadow map.
    fog: Vec4,
}

impl Material for GlowMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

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
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Back faces: the glow also shows with the camera inside the sphere.
        descriptor.primitive.cull_mode = Some(Face::Front);
        // With the depth prepass the shader ends each ray at the scene itself, so the far side
        // of the sphere may lie behind a wall.
        if key.mesh_key.contains(MeshPipelineKey::DEPTH_PREPASS)
            && let Some(depth) = descriptor.depth_stencil.as_mut()
        {
            depth.depth_compare = Some(CompareFunction::Always);
        }
        Ok(())
    }
}

type GlowLight = (
    Or<(With<PointLight>, With<SpotLight>)>,
    With<VolumetricLight>,
);

fn spawn_glows(
    mut commands: Commands,
    lights: Query<Entity, (GlowLight, Without<HasGlow>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<GlowMaterial>>,
    mut sphere: Local<Option<Handle<Mesh>>>,
) {
    for light in &lights {
        let mesh = sphere
            .get_or_insert_with(|| meshes.add(Sphere::new(1.0).mesh().ico(2).unwrap()))
            .clone();
        commands.spawn((
            Name::new("Light glow"),
            LightGlow { light },
            Mesh3d(mesh),
            MeshMaterial3d(materials.add(GlowMaterial::default())),
            Visibility::Hidden,
            NotShadowCaster,
            NotShadowReceiver,
        ));
        commands.entity(light).insert(HasGlow);
    }
}

fn despawn_orphan_glows(
    mut commands: Commands,
    glows: Query<(Entity, &LightGlow)>,
    lights: Query<(), GlowLight>,
) {
    for (entity, glow) in &glows {
        if !lights.contains(glow.light) {
            commands.entity(entity).despawn();
            if let Ok(mut light) = commands.get_entity(glow.light) {
                light.remove::<HasGlow>();
            }
        }
    }
}

/// What a glow needs from its light.
struct LightState {
    position: Vec3,
    direction: Vec3,
    color: LinearRgba,
    /// Luminous intensity in candela.
    candela: f32,
    range: f32,
    /// Half angles in radians; `None` for point lights.
    spot: Option<(f32, f32)>,
}

#[allow(clippy::type_complexity)]
fn update_glows(
    settings: Res<RenderSettings>,
    cameras: Query<
        (&GlobalTransform, Option<&DistanceFogAdaptation>),
        (With<Camera3d>, Without<LightGlow>),
    >,
    lights: Query<
        (
            &GlobalTransform,
            &InheritedVisibility,
            Option<&PointLight>,
            Option<&SpotLight>,
            Option<&GlowStrength>,
        ),
        Without<LightGlow>,
    >,
    mut glows: Query<(
        &LightGlow,
        &MeshMaterial3d<GlowMaterial>,
        &mut Transform,
        &mut GlobalTransform,
        &mut Visibility,
    )>,
    mut materials: ResMut<Assets<GlowMaterial>>,
) {
    let s = &settings.light_glow;
    let camera = cameras.iter().next();
    let camera_position = camera.map(|(transform, _)| transform.translation());
    let fog = camera.and_then(|(_, fog)| fog);
    let visibility = fog
        .map(|fog| fog.current_visibility)
        .unwrap_or(settings.distance_fog.visibility)
        .max(0.1);
    let curve = fog
        .map(DistanceFogAdaptation::current_curve)
        .unwrap_or(settings.distance_fog.falloff);
    // Scattering coefficient of the haze (1/m): objects are barely visible at `visibility`.
    let scattering = FogFalloff::koschmieder(
        visibility,
        FogFalloff::REVISED_KOSCHMIEDER_CONTRAST_THRESHOLD,
    );
    let fog_uniform = if settings.distance_fog.enabled {
        match curve {
            FogCurve::Exponential => Vec4::new(scattering, 0.0, 0.0, 0.0),
            FogCurve::ExponentialSquared => {
                Vec4::new((scattering * visibility).sqrt() / visibility, 1.0, 0.0, 0.0)
            }
        }
    } else {
        Vec4::ZERO
    };

    for (glow, material, mut transform, mut global, mut glow_visibility) in &mut glows {
        let state = lights
            .get(glow.light)
            .ok()
            .filter(|(_, visible, ..)| visible.get())
            .and_then(|(light_transform, _, point, spot, strength)| {
                let state = light_state(light_transform, point, spot)?;
                Some((state, strength.map_or(1.0, |s| s.0)))
            });
        let Some((light, light_strength)) = state.filter(|_| s.enabled) else {
            glow_visibility.set_if_neq(Visibility::Hidden);
            continue;
        };

        let range = light.range.min(s.max_range).max(0.01);
        let (center, radius) = bounds(&light, range);
        let intensity =
            light.candela * scattering / (4.0 * std::f32::consts::PI) * s.strength * light_strength;
        // Far glows are lost in the fog anyway.
        let too_far = camera_position
            .is_some_and(|camera| camera.distance(center) - radius > visibility * 2.0);
        if intensity <= MIN_VISIBLE || too_far {
            glow_visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        glow_visibility.set_if_neq(Visibility::Inherited);

        let proxy =
            Transform::from_translation(center).with_scale(Vec3::splat(radius * PROXY_MARGIN));
        if *transform != proxy {
            *transform = proxy;
            *global = GlobalTransform::from(proxy);
        }

        let (spot_scale, spot_offset, is_spot) = match light.spot {
            Some((inner, outer)) => {
                let (cos_inner, cos_outer) = (inner.cos(), outer.cos());
                let scale = 1.0 / (cos_inner - cos_outer).max(1e-4);
                (scale, -cos_outer * scale, 1.0)
            }
            None => (0.0, 0.0, 0.0),
        };
        let color = light.color.to_vec3() * intensity;
        let uniform = GlowUniform {
            color: color.extend(s.core_size.max(0.01)),
            light: light.position.extend(range),
            direction: light.direction.extend(is_spot),
            params: Vec4::new(
                spot_scale,
                spot_offset,
                s.noise.clamp(0.0, 1.0),
                s.samples.clamp(1, 64) as f32,
            ),
            bounds: center.extend(radius),
            fog: fog_uniform.with_z(if s.shadows { 1.0 } else { 0.0 }),
        };
        if materials
            .get(&material.0)
            .is_some_and(|m| m.glow != uniform)
            && let Some(mut m) = materials.get_mut(&material.0)
        {
            m.glow = uniform;
        }
    }
}

fn light_state(
    transform: &GlobalTransform,
    point: Option<&PointLight>,
    spot: Option<&SpotLight>,
) -> Option<LightState> {
    let (color, lumens, range, angles) = if let Some(spot) = spot {
        (
            spot.color,
            spot.intensity,
            spot.range,
            Some((spot.inner_angle, spot.outer_angle)),
        )
    } else {
        let point = point?;
        (point.color, point.intensity, point.range, None)
    };
    Some(LightState {
        position: transform.translation(),
        direction: transform.forward().as_vec3(),
        color: color.to_linear(),
        // Bevy's point and spot light intensity is in lumens over the full sphere.
        candela: lumens / (4.0 * std::f32::consts::PI),
        range,
        spot: angles,
    })
}

/// The sphere the glow lies in: around the cone for narrow spots, else around the light.
fn bounds(light: &LightState, range: f32) -> (Vec3, f32) {
    if let Some((_, outer)) = light.spot
        && outer < WIDE_SPOT_DEG.to_radians()
    {
        let half = range / 2.0;
        let base = range * outer.tan();
        let radius = (half * half + base * base).sqrt();
        if radius < range {
            return (light.position + light.direction * half, radius);
        }
    }
    (light.position, range)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(outer_deg: f32) -> LightState {
        LightState {
            position: Vec3::ZERO,
            direction: Vec3::NEG_Z,
            color: LinearRgba::WHITE,
            candela: 100.0,
            range: 20.0,
            spot: Some((0.0, outer_deg.to_radians())),
        }
    }

    #[test]
    fn narrow_spot_bounds_hold_the_whole_cone() {
        let light = spot(25.0);
        let (center, radius) = bounds(&light, 20.0);
        assert!(radius < 20.0);
        // Apex, cone tip on the axis and the base rim are inside.
        let rim = Vec3::new(20.0 * 25f32.to_radians().tan(), 0.0, -20.0);
        for point in [Vec3::ZERO, Vec3::new(0.0, 0.0, -20.0), rim] {
            assert!(point.distance(center) <= radius + 1e-3, "{point} outside");
        }
    }

    #[test]
    fn wide_spots_and_point_lights_use_a_sphere_around_the_light() {
        let (center, radius) = bounds(&spot(75.0), 20.0);
        assert_eq!((center, radius), (Vec3::ZERO, 20.0));
        let point = LightState {
            spot: None,
            ..spot(25.0)
        };
        assert_eq!(bounds(&point, 8.0), (Vec3::ZERO, 8.0));
    }

    #[test]
    fn volumetric_lights_get_a_glow_that_goes_with_them() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<GlowMaterial>()
            .add_systems(Update, (spawn_glows, despawn_orphan_glows));
        let light = app
            .world_mut()
            .spawn((PointLight::default(), VolumetricLight))
            .id();
        app.world_mut().spawn(PointLight::default());
        app.update();
        let mut glows = app.world_mut().query::<&LightGlow>();
        let all: Vec<_> = glows.iter(app.world()).map(|g| g.light).collect();
        assert_eq!(all, vec![light]);

        app.world_mut()
            .entity_mut(light)
            .remove::<VolumetricLight>();
        app.update();
        app.update();
        assert_eq!(glows.iter(app.world()).count(), 0);
    }
}
