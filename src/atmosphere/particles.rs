//! Small CPU particle system: pixel squares (and debris cubes) with normal materials, so they
//! are lit by the level's lights, covered by distance fog and picked up by bloom.
//!
//! Three sources:
//! - Dust around the camera everywhere: density from the `particles` settings, zones override
//!   it with `particles_dust` (0..1). Dust only shows where light hits it.
//! - Emitter nodes from upstruct: a volume node with `"particles": "embers"` (any
//!   [`EffectKind`]) and optional `particles_rate` (per second) emits inside its box while the
//!   camera is within `emitter_range`.
//! - Gameplay code: `commands.trigger(SpawnEffect { .. })` for one-off bursts (impacts, sparks).
//!
//! Everything stays below `max_particles`; when the budget is used up, new particles are
//! skipped (dust first, because it is refilled continuously).

use avian3d::collider_tree::ColliderTrees;
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::gltf::GltfExtras;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use serde::Deserialize;

use super::RenderSettings;
use super::textures::TexelDensity;
use super::zones::{VolumeExtras, ZoneProbe, ZoneVolume, probe_point, zone_at};

/// Dust particles at density 1.0 inside the dust box around the camera.
const DUST_AT_FULL_DENSITY: f32 = 400.0;
/// Particles per burst when `SpawnEffect::count` is not given.
const DEFAULT_BURST: u32 = 12;
/// How far below a debris particle the floor is searched (meters).
const FLOOR_SEARCH: f32 = 5.0;
/// Number of colour shades per preset (one shared material each).
const SHADES: usize = 3;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<ParticleRng>()
        .init_resource::<ParticleCount>()
        .add_systems(Startup, create_assets)
        .add_observer(on_spawn_effect)
        .add_systems(
            Update,
            (
                emitters_from_extras,
                find_debris_floor.run_if(resource_exists::<ColliderTrees>),
                (refill_dust, run_emitters, simulate, face_camera).chain(),
            ),
        );
}

/// The particle presets.
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
    /// Floating motes, lit; only visible in light.
    Dust,
    /// Glowing flakes that rise and drift.
    Embers,
    /// Glowing, fast, fall with gravity, short-lived.
    Sparks,
    /// Pixel chunks that fall and bounce on the floor.
    Debris,
    /// Lit, semi-transparent puffs that rise and grow.
    Smoke,
}

impl EffectKind {
    const ALL: [Self; 5] = [
        Self::Dust,
        Self::Embers,
        Self::Sparks,
        Self::Debris,
        Self::Smoke,
    ];

    fn preset(self) -> Preset {
        match self {
            Self::Dust => Preset {
                speed: (0.0, 0.05),
                spread: 1.0,
                gravity: 0.0,
                drag: 0.2,
                lifetime: (6.0, 12.0),
                size_texels: (1.0, 1.0),
                grow: 1.0,
                wander: 0.04,
                bounce: false,
                cube: false,
            },
            Self::Embers => Preset {
                speed: (0.2, 0.6),
                spread: 0.4,
                gravity: -0.3,
                drag: 0.5,
                lifetime: (1.5, 3.5),
                size_texels: (1.0, 1.0),
                grow: 1.0,
                wander: 0.6,
                bounce: false,
                cube: false,
            },
            Self::Sparks => Preset {
                speed: (2.0, 5.0),
                spread: 0.7,
                gravity: 9.81,
                drag: 0.3,
                lifetime: (0.2, 0.6),
                size_texels: (1.0, 1.0),
                grow: 1.0,
                wander: 0.0,
                bounce: true,
                cube: false,
            },
            Self::Debris => Preset {
                speed: (1.0, 3.0),
                spread: 0.8,
                gravity: 9.81,
                drag: 0.1,
                lifetime: (2.0, 4.0),
                size_texels: (2.0, 4.0),
                grow: 1.0,
                wander: 0.0,
                bounce: true,
                cube: true,
            },
            Self::Smoke => Preset {
                speed: (0.2, 0.5),
                spread: 0.3,
                gravity: -0.4,
                drag: 1.0,
                lifetime: (2.0, 4.0),
                size_texels: (6.0, 10.0),
                grow: 3.0,
                wander: 0.3,
                bounce: false,
                cube: false,
            },
        }
    }

    /// Material per shade. Glowing presets are unlit with HDR colours so they always bloom.
    fn material(self, shade: usize) -> StandardMaterial {
        let t = shade as f32 / (SHADES - 1) as f32;
        let lit = |r: f32, g: f32, b: f32| StandardMaterial {
            base_color: Color::linear_rgb(r, g, b),
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            ..default()
        };
        // Unlit materials output their base colour as is (no lighting, no exposure), so HDR
        // values above 1 reach bloom on any exposure.
        let glow = |r: f32, g: f32, b: f32| StandardMaterial {
            base_color: Color::linear_rgb(r, g, b),
            unlit: true,
            ..default()
        };
        match self {
            Self::Dust => lit(0.6 + 0.2 * t, 0.58 + 0.2 * t, 0.55 + 0.2 * t),
            Self::Embers => glow(4.0 + 2.0 * t, 1.2 + 1.0 * t, 0.2),
            Self::Sparks => glow(8.0, 5.0 + 2.0 * t, 1.5 + 1.5 * t),
            Self::Debris => lit(0.12 + 0.1 * t, 0.11 + 0.09 * t, 0.1 + 0.08 * t),
            Self::Smoke => StandardMaterial {
                base_color: Color::linear_rgba(0.2 + 0.1 * t, 0.2 + 0.1 * t, 0.2 + 0.1 * t, 0.35),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 1.0,
                reflectance: 0.0,
                ..default()
            },
        }
    }
}

/// How a preset moves and looks.
#[derive(Debug, Clone, Copy)]
struct Preset {
    /// Start speed range (m/s).
    speed: (f32, f32),
    /// 0 = exactly along the direction, 1 = any direction in the hemisphere.
    spread: f32,
    /// Downward acceleration (m/s²); negative rises.
    gravity: f32,
    /// Velocity damping per second.
    drag: f32,
    lifetime: (f32, f32),
    size_texels: (f32, f32),
    /// Size factor at the end of the lifetime (1 = constant).
    grow: f32,
    /// Random acceleration (m/s²) for drifting.
    wander: f32,
    bounce: bool,
    cube: bool,
}

/// One-off burst of particles, e.g. from an impact: `commands.trigger(SpawnEffect { .. })`.
#[derive(Event, Debug, Clone)]
pub struct SpawnEffect {
    pub kind: EffectKind,
    pub position: Vec3,
    /// Main direction (e.g. the surface normal); particles spread around it.
    pub direction: Vec3,
    /// Number of particles; `None` = preset default.
    pub count: Option<u32>,
}

/// A live particle.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[require(Transform, Visibility, NotShadowCaster)]
pub struct Particle {
    pub kind: EffectKind,
    pub velocity: Vec3,
    pub age: f32,
    pub lifetime: f32,
    pub size: f32,
    /// Floor height for bouncing presets (found by a raycast, if physics is present).
    pub floor: Option<f32>,
    pub spin: Vec3,
}

/// Debris and sparks that still need their floor height.
#[derive(Component)]
struct NeedsFloor;

/// Emits particles inside its [`ZoneVolume`] box while the camera is near.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[require(ZoneVolume)]
pub struct ParticleEmitter {
    pub kind: EffectKind,
    pub rate: f32,
    accumulated: f32,
}

/// Dust density override for a zone.
#[derive(Component, Reflect, Debug, Clone, PartialEq)]
#[reflect(Component)]
#[require(ZoneVolume)]
pub struct DustZone {
    pub density: f32,
}

#[derive(Resource, Default)]
struct ParticleCount(usize);

/// Small xorshift generator; particles don't need a real RNG.
#[derive(Resource)]
struct ParticleRng(u32);

impl Default for ParticleRng {
    fn default() -> Self {
        Self(0x9e37_79b9)
    }
}

impl ParticleRng {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    fn range(&mut self, (min, max): (f32, f32)) -> f32 {
        min + (max - min) * self.next()
    }

    fn unit_vector(&mut self) -> Vec3 {
        let z = self.next() * 2.0 - 1.0;
        let angle = self.next() * std::f32::consts::TAU;
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(r * angle.cos(), z, r * angle.sin())
    }

    fn in_box(&mut self, half_extents: Vec3) -> Vec3 {
        Vec3::new(
            self.next() * 2.0 - 1.0,
            self.next() * 2.0 - 1.0,
            self.next() * 2.0 - 1.0,
        ) * half_extents
    }
}

/// Shared meshes and materials (one material per preset and shade).
#[derive(Resource)]
struct ParticleAssets {
    quad: Handle<Mesh>,
    cube: Handle<Mesh>,
    materials: Vec<(EffectKind, [Handle<StandardMaterial>; SHADES])>,
}

impl ParticleAssets {
    fn material(&self, kind: EffectKind, shade: usize) -> Handle<StandardMaterial> {
        self.materials
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, shades)| shades[shade % SHADES].clone())
            .unwrap_or_default()
    }
}

fn create_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(ParticleAssets {
        quad: meshes.add(Rectangle::new(1.0, 1.0)),
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        materials: EffectKind::ALL
            .iter()
            .map(|&kind| {
                (
                    kind,
                    std::array::from_fn(|shade| materials.add(kind.material(shade))),
                )
            })
            .collect(),
    });
}

/// Spawns one particle if the budget allows. Returns whether it was spawned.
#[allow(clippy::too_many_arguments)]
fn spawn_particle(
    commands: &mut Commands,
    assets: &ParticleAssets,
    rng: &mut ParticleRng,
    count: &mut ParticleCount,
    max: usize,
    texel: f32,
    kind: EffectKind,
    position: Vec3,
    direction: Vec3,
) -> bool {
    if count.0 >= max {
        return false;
    }
    count.0 += 1;
    let preset = kind.preset();
    let direction = direction.normalize_or(Vec3::Y);
    let random = rng.unit_vector();
    // Blend between the main direction and a random one in its hemisphere.
    let random = if random.dot(direction) < 0.0 {
        -random
    } else {
        random
    };
    let velocity = direction
        .lerp(random, preset.spread)
        .normalize_or(direction)
        * rng.range(preset.speed);
    // Sizes in level texels, so particles match the textures.
    let size = rng.range(preset.size_texels).round().max(1.0) * texel;
    let shade = (rng.next() * SHADES as f32) as usize;
    let mesh = if preset.cube {
        assets.cube.clone()
    } else {
        assets.quad.clone()
    };
    let mut entity = commands.spawn((
        Particle {
            kind,
            velocity,
            age: 0.0,
            lifetime: rng.range(preset.lifetime),
            size,
            floor: None,
            spin: if preset.cube {
                rng.unit_vector() * 8.0
            } else {
                Vec3::ZERO
            },
        },
        Mesh3d(mesh),
        MeshMaterial3d(assets.material(kind, shade)),
        Transform::from_translation(position).with_scale(Vec3::splat(size)),
    ));
    if preset.bounce {
        entity.insert(NeedsFloor);
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn on_spawn_effect(
    effect: On<SpawnEffect>,
    mut commands: Commands,
    assets: Option<Res<ParticleAssets>>,
    settings: Res<RenderSettings>,
    mut rng: ResMut<ParticleRng>,
    mut count: ResMut<ParticleCount>,
    density: Res<TexelDensity>,
) {
    let Some(assets) = assets else {
        return;
    };
    if !settings.particles.enabled {
        return;
    }
    for _ in 0..effect.count.unwrap_or(DEFAULT_BURST) {
        spawn_particle(
            &mut commands,
            &assets,
            &mut rng,
            &mut count,
            settings.particles.max_particles,
            density.texel(),
            effect.kind,
            effect.position,
            effect.direction,
        );
    }
}

#[derive(Deserialize)]
struct EmitterExtras {
    volume: Option<VolumeExtras>,
    particles: Option<EffectKind>,
    particles_rate: Option<f32>,
}

/// Default emission rate per second for upstruct emitters.
fn default_rate(kind: EffectKind) -> f32 {
    match kind {
        EffectKind::Dust => 20.0,
        EffectKind::Embers => 8.0,
        EffectKind::Sparks => 15.0,
        EffectKind::Debris => 2.0,
        EffectKind::Smoke => 4.0,
    }
}

fn parse_emitter(json: &str) -> Option<(ZoneVolume, ParticleEmitter)> {
    let extras: EmitterExtras = serde_json::from_str(json).ok()?;
    let kind = extras.particles?;
    let volume = extras.volume?;
    if volume.shape != "box" {
        warn!(
            "Particle emitter with unsupported shape `{}` ignored",
            volume.shape
        );
        return None;
    }
    Some((
        ZoneVolume {
            center: Vec3::from(volume.center),
            half_extents: Vec3::from(volume.size) / 2.0,
            priority: 0,
        },
        ParticleEmitter {
            kind,
            rate: extras.particles_rate.unwrap_or(default_rate(kind)).max(0.0),
            accumulated: 0.0,
        },
    ))
}

fn emitters_from_extras(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>,
) {
    for (entity, extras) in &nodes {
        if let Some((volume, emitter)) = parse_emitter(&extras.value) {
            // A node that is also a zone keeps the zone's volume (same box, with priority).
            commands
                .entity(entity)
                .insert_if_new(volume)
                .insert(emitter);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_emitters(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<RenderSettings>,
    assets: Option<Res<ParticleAssets>>,
    cameras: Query<(&GlobalTransform, Option<&ZoneProbe>), With<Camera3d>>,
    mut emitters: Query<(&ZoneVolume, &GlobalTransform, &mut ParticleEmitter)>,
    mut rng: ResMut<ParticleRng>,
    mut count: ResMut<ParticleCount>,
    density: Res<TexelDensity>,
) {
    let (Some(assets), Some((camera, probe))) = (assets, cameras.iter().next()) else {
        return;
    };
    let s = &settings.particles;
    if !s.enabled {
        return;
    }
    let eye = probe_point(camera, probe);
    for (volume, transform, mut emitter) in &mut emitters {
        let center = transform.transform_point(volume.center);
        // Pause far emitters (distance to the box, roughly).
        if center.distance(eye) - volume.half_extents.length() > s.emitter_range {
            emitter.accumulated = 0.0;
            continue;
        }
        emitter.accumulated += emitter.rate * time.delta_secs();
        while emitter.accumulated >= 1.0 {
            emitter.accumulated -= 1.0;
            let local = volume.center + rng.in_box(volume.half_extents);
            let position = transform.transform_point(local);
            spawn_particle(
                &mut commands,
                &assets,
                &mut rng,
                &mut count,
                s.max_particles,
                density.texel(),
                emitter.kind,
                position,
                Vec3::Y,
            );
        }
    }
}

/// Keeps the dust around the camera (or its [`ZoneProbe`]) at the zone's density.
#[allow(clippy::too_many_arguments)]
fn refill_dust(
    mut commands: Commands,
    settings: Res<RenderSettings>,
    assets: Option<Res<ParticleAssets>>,
    cameras: Query<(&GlobalTransform, Option<&ZoneProbe>), With<Camera3d>>,
    zones: Query<(&ZoneVolume, &GlobalTransform, &DustZone)>,
    dust: Query<(Entity, &Transform, &Particle)>,
    mut rng: ResMut<ParticleRng>,
    mut count: ResMut<ParticleCount>,
    texel_density: Res<TexelDensity>,
) {
    let (Some(assets), Some((camera, probe))) = (assets, cameras.iter().next()) else {
        return;
    };
    let s = &settings.particles;
    let eye = probe_point(camera, probe);
    let density = zone_at(zones.iter(), eye)
        .map(|zone| zone.density)
        .unwrap_or(s.dust_density)
        .clamp(0.0, 1.0);
    let wanted = if s.enabled {
        (density * DUST_AT_FULL_DENSITY) as usize
    } else {
        0
    };

    // Dust that the camera left behind is recycled near the camera.
    let half = Vec3::splat(s.dust_radius.max(1.0));
    let mut current = 0;
    for (entity, transform, particle) in &dust {
        if particle.kind != EffectKind::Dust {
            continue;
        }
        let outside = (transform.translation - eye).abs().cmpgt(half).any();
        if outside || current >= wanted {
            commands.entity(entity).despawn();
            count.0 = count.0.saturating_sub(1);
        } else {
            current += 1;
        }
    }
    // Refill a few per frame so dust fades in instead of popping.
    let budget = s.max_particles.saturating_sub(s.max_particles / 4);
    for _ in current..wanted.min(current + 8) {
        let position = eye + rng.in_box(half);
        spawn_particle(
            &mut commands,
            &assets,
            &mut rng,
            &mut count,
            budget,
            texel_density.texel(),
            EffectKind::Dust,
            position,
            Vec3::Y,
        );
    }
}

fn find_debris_floor(
    mut commands: Commands,
    mut particles: Query<(Entity, &Transform, &mut Particle), With<NeedsFloor>>,
    spatial: SpatialQuery,
) {
    for (entity, transform, mut particle) in &mut particles {
        let start = transform.translation + Vec3::Y * 0.05;
        particle.floor = spatial
            .cast_ray(
                start,
                Dir3::NEG_Y,
                FLOOR_SEARCH,
                true,
                &SpatialQueryFilter::default(),
            )
            .map(|hit| start.y - hit.distance);
        commands.entity(entity).remove::<NeedsFloor>();
    }
}

fn simulate(
    mut commands: Commands,
    time: Res<Time>,
    mut particles: Query<(Entity, &mut Transform, &mut Particle)>,
    mut rng: ResMut<ParticleRng>,
    mut count: ResMut<ParticleCount>,
) {
    let delta = time.delta_secs();
    for (entity, mut transform, mut particle) in &mut particles {
        particle.age += delta;
        if particle.age >= particle.lifetime {
            commands.entity(entity).despawn();
            count.0 = count.0.saturating_sub(1);
            continue;
        }
        let preset = particle.kind.preset();
        let wander = rng.unit_vector() * preset.wander;
        let acceleration = Vec3::NEG_Y * preset.gravity + wander;
        particle.velocity += acceleration * delta;
        particle.velocity *= (1.0 - preset.drag * delta).max(0.0);
        let mut position = transform.translation + particle.velocity * delta;

        let half_size = particle.size * 0.5;
        if let Some(floor) = particle.floor
            && position.y - half_size < floor
        {
            position.y = floor + half_size;
            if particle.velocity.y < 0.0 {
                particle.velocity.y *= -0.35;
                particle.velocity.x *= 0.6;
                particle.velocity.z *= 0.6;
                particle.spin *= 0.5;
            }
        }
        transform.translation = position;

        // Size: grow (smoke) and shrink away in the last fifth instead of fading.
        let t = particle.age / particle.lifetime;
        let grow = 1.0 + (preset.grow - 1.0) * t;
        let shrink = ((1.0 - t) / 0.2).min(1.0);
        transform.scale = Vec3::splat(particle.size * grow * shrink);
        if preset.cube {
            let spin = particle.spin * delta;
            transform.rotate(Quat::from_euler(EulerRot::XYZ, spin.x, spin.y, spin.z));
        }
    }
}

/// Quads always face the camera.
fn face_camera(
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut particles: Query<(&mut Transform, &Particle)>,
) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    let rotation = camera.rotation();
    for (mut transform, particle) in &mut particles {
        if !particle.kind.preset().cube {
            transform.rotation = rotation;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<RenderSettings>()
            .init_resource::<TexelDensity>()
            .add_plugins(plugin);
        app.update();
        app
    }

    fn particles(app: &mut App, kind: EffectKind) -> usize {
        app.world_mut()
            .query::<&Particle>()
            .iter(app.world())
            .filter(|p| p.kind == kind)
            .count()
    }

    #[test]
    fn bursts_respect_the_budget_and_expire() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<RenderSettings>()
            .particles
            .max_particles = 10;
        app.world_mut().commands().trigger(SpawnEffect {
            kind: EffectKind::Sparks,
            position: Vec3::ZERO,
            direction: Vec3::Y,
            count: Some(50),
        });
        app.update();
        assert_eq!(particles(&mut app, EffectKind::Sparks), 10);

        // Sparks live at most 0.6 s.
        for mut particle in app
            .world_mut()
            .query::<&mut Particle>()
            .iter_mut(app.world_mut())
        {
            particle.age = particle.lifetime;
        }
        app.update();
        assert_eq!(particles(&mut app, EffectKind::Sparks), 0);
        assert_eq!(app.world().resource::<ParticleCount>().0, 0);
    }

    #[test]
    fn dust_follows_zone_density() {
        let mut app = app();
        app.world_mut().spawn(Camera3d::default());
        app.world_mut().spawn((
            DustZone { density: 0.0 },
            ZoneVolume {
                half_extents: Vec3::splat(5.0),
                ..default()
            },
        ));
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(particles(&mut app, EffectKind::Dust), 0);

        let mut zone = app.world_mut().query::<&mut DustZone>();
        zone.single_mut(app.world_mut()).unwrap().density = 1.0;
        for _ in 0..3 {
            app.update();
        }
        // Refilled gradually, 8 per frame.
        assert_eq!(particles(&mut app, EffectKind::Dust), 24);
    }

    #[test]
    fn parses_emitter_extras() {
        let (volume, emitter) = parse_emitter(
            r#"{ "volume": { "shape": "box", "size": [2, 1, 2] }, "particles": "embers" }"#,
        )
        .unwrap();
        assert_eq!(volume.half_extents, Vec3::new(1.0, 0.5, 1.0));
        assert_eq!(emitter.kind, EffectKind::Embers);
        assert_eq!(emitter.rate, default_rate(EffectKind::Embers));
        assert!(parse_emitter(r#"{ "particles": "embers" }"#).is_none());
        assert!(parse_emitter(r#"{ "volume": { "shape": "box", "size": [1, 1, 1] } }"#).is_none());
    }
}
