//! Small CPU particle system: pixel squares (and debris cubes) with normal materials, so they
//! are lit by the level's lights, covered by distance fog and picked up by bloom.
//!
//! Three sources:
//! - Dust around the camera everywhere: density from the `particles` settings, zones override
//!   it with `particles_dust` (0..1).
//! - Emitter nodes from upstruct: a volume node with `"particles": "embers"` (any
//!   [`EffectKind`]) and optional `particles_rate` (per second) emits inside its box while the
//!   camera is within `emitter_range`.
//! - Gameplay code: `commands.trigger(SpawnEffect { .. })` for one-off bursts (impacts, sparks).
//!
//! Everything stays below `max_particles`; when the budget is used up, new particles are
//! skipped (dust first, because it is refilled continuously).
//!
//! Dust is the one effect finer than a level texel: each mote is a real-sized speck
//! (`dust_mote_size`) drawn as at least one screen pixel, and dimmed by how much of that pixel
//! it would really cover, so far motes vanish. Its material adds light instead of covering
//! what is behind and ignores ambient and baked light, so dust only shows where a lamp (or the
//! sun) actually hits it, shadows included.
//!
//! Like real dust, motes are brighter against the light (forward scattering). No own shader:
//! a mote's quad turns its back to the camera, so its shading normal points away from the
//! viewer and the main (Lambert) lobe catches lights behind the mote. Diffuse transmission
//! adds the weaker share of light from the camera's side (`dust_forward_scatter`).
//!
//! Particles fade in and out through a few shared materials per preset ([`FADE_LEVELS`]
//! brightness steps), so they still batch. Only debris cubes are opaque and shrink away.

use avian3d::collider_tree::ColliderTrees;
use avian3d::prelude::{LinearVelocity, SpatialQuery, SpatialQueryFilter};
use bevy::asset::RenderAssetUsages;
use bevy::camera::Projection;
use bevy::gltf::GltfExtras;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use serde::Deserialize;

use super::RenderSettings;
use super::settings::ParticleSettings;
use super::textures::TexelDensity;
use super::zones::{VolumeExtras, ZoneProbe, ZoneVolume, probe_point, zone_at};

/// Dust particles at density 1.0 inside the dust box around the camera.
const DUST_AT_FULL_DENSITY: f32 = 1000.0;
/// Dust particles added per frame while the box fills up.
const DUST_REFILL_PER_FRAME: usize = 8;
/// Particles per burst when `SpawnEffect::count` is not given.
const DEFAULT_BURST: u32 = 12;
/// How far below a debris particle the floor is searched (meters).
const FLOOR_SEARCH: f32 = 5.0;
/// Number of colour shades per preset.
const SHADES: usize = 3;
/// Brightness steps for fading; one shared material per preset, shade and step.
pub const FADE_LEVELS: usize = 16;
/// Twinkle speed range of dust (radians per second of the brightness wave).
const DUST_TWINKLE_SPEED: (f32, f32) = (1.5, 5.0);
/// Bodies slower than this (m/s) don't stir up dust.
const STIR_MIN_SPEED: f32 = 0.2;
/// How quickly stirred dust takes on the air's motion (per second).
const STIR_RESPONSE: f32 = 4.0;
/// Bodies reach this far up and down from their centre when stirring dust (meters).
const STIR_HALF_HEIGHT: f32 = 0.9;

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
                refresh_materials.run_if(resource_changed::<RenderSettings>),
                (
                    refill_dust,
                    run_emitters,
                    stir_dust,
                    simulate,
                    update_looks,
                )
                    .chain(),
            ),
        );
}

/// The particle presets.
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
    /// Fine floating motes; only visible where a light hits them.
    Dust,
    /// Glowing flakes that rise and drift.
    Embers,
    /// Glowing, fast, fall with gravity, short-lived.
    Sparks,
    /// Pixel chunks that fall and bounce on the floor.
    Debris,
    /// Lit, semi-transparent puffs that rise, grow and thin out.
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
                fade_in: 0.2,
                fade_out: 0.25,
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
                fade_in: 0.1,
                fade_out: 0.4,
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
                fade_in: 0.0,
                fade_out: 0.5,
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
                fade_in: 0.0,
                fade_out: 0.0,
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
                fade_in: 0.15,
                fade_out: 0.7,
                bounce: false,
                cube: false,
            },
        }
    }

    /// Material for a shade at a fade step (`alpha` 0..1). Glowing presets are unlit with HDR
    /// colours so they always bloom.
    fn material(
        self,
        shade: usize,
        alpha: f32,
        settings: &ParticleSettings,
        no_ambient: &Handle<Image>,
    ) -> StandardMaterial {
        let t = shade as f32 / (SHADES - 1) as f32;
        let lit = |r: f32, g: f32, b: f32| StandardMaterial {
            base_color: Color::linear_rgb(r, g, b),
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            ..default()
        };
        // Unlit materials output their base colour as is (no lighting, no exposure), so HDR
        // values above 1 reach bloom on any exposure. Added on top, so they fade by alpha.
        let glow = |r: f32, g: f32, b: f32| StandardMaterial {
            base_color: Color::linear_rgba(r, g, b, alpha),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            ..default()
        };
        match self {
            Self::Dust => {
                let v = settings.dust_brightness.max(0.0);
                StandardMaterial {
                    base_color: Color::linear_rgba(
                        (0.6 + 0.2 * t) * v,
                        (0.58 + 0.2 * t) * v,
                        (0.55 + 0.2 * t) * v,
                        alpha,
                    ),
                    perceptual_roughness: 1.0,
                    reflectance: 0.0,
                    // Light adds up, so unlit motes are invisible instead of dark specks.
                    alpha_mode: AlphaMode::Add,
                    // The quad shows its back to the camera (see `update_looks`): not culled,
                    // and not double-sided, so the normal keeps pointing away from the viewer.
                    // The front lobe then catches light from behind the mote, the transmitted
                    // lobe light from the camera's side.
                    cull_mode: None,
                    double_sided: false,
                    diffuse_transmission: 1.0 - settings.dust_forward_scatter.clamp(0.0, 1.0),
                    // Black occlusion: no ambient, light probe or environment light.
                    occlusion_texture: Some(no_ambient.clone()),
                    ..default()
                }
            }
            Self::Embers => glow(4.0 + 2.0 * t, 1.2 + 1.0 * t, 0.2),
            Self::Sparks => glow(8.0, 5.0 + 2.0 * t, 1.5 + 1.5 * t),
            Self::Debris => lit(0.12 + 0.1 * t, 0.11 + 0.09 * t, 0.1 + 0.08 * t),
            Self::Smoke => StandardMaterial {
                base_color: Color::linear_rgba(
                    0.2 + 0.1 * t,
                    0.2 + 0.1 * t,
                    0.2 + 0.1 * t,
                    0.35 * alpha,
                ),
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
    /// Size in level texels (not used by dust, which is sized in screen pixels).
    size_texels: (f32, f32),
    /// Size factor at the end of the lifetime (1 = constant).
    grow: f32,
    /// Random acceleration (m/s²) for drifting.
    wander: f32,
    /// Share of the lifetime spent fading in.
    fade_in: f32,
    /// Share of the lifetime spent fading out; 0 = shrink away in the last fifth instead
    /// (opaque presets).
    fade_out: f32,
    bounce: bool,
    cube: bool,
}

impl Preset {
    /// Opacity 0..1 from the fades at `t` (0..1 of the lifetime).
    fn fade(&self, t: f32) -> f32 {
        let fade_in = if self.fade_in > 0.0 {
            t / self.fade_in
        } else {
            1.0
        };
        let fade_out = if self.fade_out > 0.0 {
            (1.0 - t) / self.fade_out
        } else {
            1.0
        };
        // Smoothstep, so fades start and end softly.
        let x = fade_in.min(fade_out).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }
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
    /// Size in meters (dust: unused, see `ParticleSettings::dust_mote_size`).
    pub size: f32,
    /// Floor height for bouncing presets (found by a raycast, if physics is present).
    pub floor: Option<f32>,
    pub spin: Vec3,
    /// Colour shade (index into the preset's shades).
    pub shade: usize,
    /// Current fade step (0 = invisible, `FADE_LEVELS - 1` = full).
    pub level: usize,
    /// Random 0..1 per particle: dust size between the limits and its twinkle.
    pub mix: f32,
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

/// Shared meshes and materials (per preset: one material per shade and fade step).
#[derive(Resource)]
struct ParticleAssets {
    quad: Handle<Mesh>,
    cube: Handle<Mesh>,
    /// 1×1 black occlusion map that keeps ambient light off dust.
    no_ambient: Handle<Image>,
    materials: Vec<(EffectKind, Vec<Handle<StandardMaterial>>)>,
}

impl ParticleAssets {
    fn material(&self, kind: EffectKind, shade: usize, level: usize) -> Handle<StandardMaterial> {
        self.materials
            .iter()
            .find(|(k, _)| *k == kind)
            .and_then(|(_, handles)| {
                handles
                    .get((shade % SHADES) * FADE_LEVELS + level.min(FADE_LEVELS - 1))
                    .cloned()
            })
            .unwrap_or_default()
    }
}

/// Opacity of a fade step.
fn level_alpha(level: usize) -> f32 {
    level as f32 / (FADE_LEVELS - 1) as f32
}

/// The fade step closest to an opacity.
fn alpha_level(alpha: f32) -> usize {
    (alpha.clamp(0.0, 1.0) * (FADE_LEVELS - 1) as f32).round() as usize
}

fn create_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    settings: Res<RenderSettings>,
) {
    let no_ambient = images.add(Image::new(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0, 0, 0, 255],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    ));
    let materials = EffectKind::ALL
        .iter()
        .map(|&kind| {
            let handles = (0..SHADES * FADE_LEVELS)
                .map(|i| {
                    materials.add(kind.material(
                        i / FADE_LEVELS,
                        level_alpha(i % FADE_LEVELS),
                        &settings.particles,
                        &no_ambient,
                    ))
                })
                .collect();
            (kind, handles)
        })
        .collect();
    commands.insert_resource(ParticleAssets {
        quad: meshes.add(Rectangle::new(1.0, 1.0)),
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        no_ambient,
        materials,
    });
}

/// Rewrites the shared materials when the settings change (dust brightness is live).
fn refresh_materials(
    assets: Option<Res<ParticleAssets>>,
    settings: Res<RenderSettings>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(assets) = assets else {
        return;
    };
    for (kind, handles) in &assets.materials {
        for (i, handle) in handles.iter().enumerate() {
            let wanted = kind.material(
                i / FADE_LEVELS,
                level_alpha(i % FADE_LEVELS),
                &settings.particles,
                &assets.no_ambient,
            );
            // Only touch materials that really changed, so the GPU copies stay.
            if materials
                .get(handle)
                .is_some_and(|current| {
                    current.base_color != wanted.base_color
                        || current.diffuse_transmission != wanted.diffuse_transmission
                })
                && let Some(mut material) = materials.get_mut(handle)
            {
                *material = wanted;
            }
        }
    }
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
    // Particles that fade in start invisible.
    let level = if preset.fade_in > 0.0 {
        0
    } else {
        FADE_LEVELS - 1
    };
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
            shade,
            level,
            mix: rng.next(),
        },
        Mesh3d(mesh),
        MeshMaterial3d(assets.material(kind, shade, level)),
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
    for _ in current..wanted.min(current + DUST_REFILL_PER_FRAME) {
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

/// Moving bodies (player, NPCs, props) push the dust around them along.
fn stir_dust(
    time: Res<Time>,
    settings: Res<RenderSettings>,
    bodies: Query<(&GlobalTransform, &LinearVelocity)>,
    mut particles: Query<(&Transform, &mut Particle)>,
) {
    let s = &settings.particles;
    let radius = s.dust_stir_radius;
    if s.dust_stir <= 0.0 || radius <= 0.0 {
        return;
    }
    let movers: Vec<(Vec3, Vec3)> = bodies
        .iter()
        .filter(|(_, velocity)| velocity.0.length_squared() > STIR_MIN_SPEED * STIR_MIN_SPEED)
        .map(|(transform, velocity)| (transform.translation(), velocity.0))
        .collect();
    if movers.is_empty() {
        return;
    }
    let response = (STIR_RESPONSE * time.delta_secs()).min(1.0);
    for (transform, mut particle) in &mut particles {
        if particle.kind != EffectKind::Dust {
            continue;
        }
        let position = transform.translation;
        for &(center, velocity) in &movers {
            // Distance to the body's vertical centre line, so it stirs from head to toe.
            let mut offset = position - center;
            offset.y -= offset.y.clamp(-STIR_HALF_HEIGHT, STIR_HALF_HEIGHT);
            let distance = offset.length();
            if distance >= radius {
                continue;
            }
            let falloff = 1.0 - distance / radius;
            // Dragged along, and pushed aside a little.
            let away = offset.normalize_or_zero() * velocity.length() * 0.5;
            let air = (velocity + away) * s.dust_stir;
            particle.velocity = particle
                .velocity
                .lerp(air, response * falloff * falloff);
        }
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
        if preset.cube {
            let spin = particle.spin * delta;
            transform.rotate(Quat::from_euler(EulerRot::XYZ, spin.x, spin.y, spin.z));
        }
    }
}

/// Size of one screen pixel (meters) at a depth in front of the camera.
fn pixel_size(camera: &Camera, projection: &Projection, depth: f32) -> Option<f32> {
    let height = camera.physical_viewport_size()?.y.max(1) as f32;
    match projection {
        Projection::Perspective(p) => Some(2.0 * depth.max(0.0) * (p.fov * 0.5).tan() / height),
        Projection::Orthographic(o) => Some(o.area.height() / height),
        _ => None,
    }
}

/// Orientation, size and fade of every particle: quads face the camera, dust is sized in
/// screen pixels, and the fade picks one of the shared materials.
fn update_looks(
    cameras: Query<(&GlobalTransform, &Camera, &Projection), With<Camera3d>>,
    settings: Res<RenderSettings>,
    assets: Option<Res<ParticleAssets>>,
    mut particles: Query<(
        &mut Transform,
        &mut Particle,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let Some(assets) = assets else {
        return;
    };
    let camera = cameras.iter().next();
    let s = &settings.particles;
    for (mut transform, mut particle, mut material) in &mut particles {
        let preset = particle.kind.preset();
        let t = (particle.age / particle.lifetime).clamp(0.0, 1.0);
        let mut alpha = preset.fade(t);

        if particle.kind == EffectKind::Dust {
            let depth = camera.map(|(eye, ..)| {
                (transform.translation - eye.translation()).dot(*eye.forward())
            });
            let pixel = camera
                .zip(depth)
                .and_then(|((_, camera, projection), depth)| {
                    pixel_size(camera, projection, depth)
                })
                .filter(|pixel| *pixel > 0.0);
            match pixel {
                Some(pixel) => {
                    // Drawn between 1 and `dust_max_pixels` pixels; smaller motes cover only
                    // part of their pixel, so they are dimmed by the area they would cover.
                    let mote = s.dust_mote_size * (0.5 + particle.mix);
                    let real = mote / pixel;
                    let drawn = real.clamp(1.0, s.dust_max_pixels.max(1.0));
                    alpha *= (real / drawn).powi(2).min(1.0);
                    transform.scale = Vec3::splat(drawn * pixel);
                }
                None => {
                    // Behind the camera or no camera: hide it.
                    alpha = 0.0;
                }
            }
            // Twinkle: motes turn and catch the light now and then.
            let speed = DUST_TWINKLE_SPEED.0
                + (DUST_TWINKLE_SPEED.1 - DUST_TWINKLE_SPEED.0) * particle.mix;
            let phase = particle.mix * 97.0;
            let wave = 0.5 + 0.5 * (particle.age * speed + phase).sin();
            alpha *= 1.0 - s.dust_twinkle.clamp(0.0, 1.0) * wave;
        } else {
            // Size: grow (smoke); opaque presets shrink away in the last fifth.
            let grow = 1.0 + (preset.grow - 1.0) * t;
            let shrink = if preset.fade_out > 0.0 {
                1.0
            } else {
                ((1.0 - t) / 0.2).min(1.0)
            };
            transform.scale = Vec3::splat(particle.size * grow * shrink);
        }

        if !preset.cube
            && let Some((eye, ..)) = camera
        {
            transform.rotation = if particle.kind == EffectKind::Dust {
                // Back to the camera, for forward scattering (see the module docs).
                eye.rotation() * Quat::from_rotation_y(std::f32::consts::PI)
            } else {
                eye.rotation()
            };
        }

        let level = if preset.fade_in > 0.0 || preset.fade_out > 0.0 {
            alpha_level(alpha)
        } else {
            FADE_LEVELS - 1
        };
        if level != particle.level {
            particle.level = level;
            material.0 = assets.material(particle.kind, particle.shade, level);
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
            .init_asset::<Image>()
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
        // Refilled gradually.
        assert_eq!(
            particles(&mut app, EffectKind::Dust),
            3 * DUST_REFILL_PER_FRAME
        );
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

    #[test]
    fn fades_are_soft_and_reach_both_ends() {
        let smoke = EffectKind::Smoke.preset();
        assert_eq!(smoke.fade(0.0), 0.0);
        assert_eq!(smoke.fade(0.2), 1.0);
        assert!(smoke.fade(0.6) < 1.0, "smoke thins out over most of its life");
        assert_eq!(smoke.fade(1.0), 0.0);
        // Debris doesn't fade; it shrinks.
        assert_eq!(EffectKind::Debris.preset().fade(0.99), 1.0);
        assert_eq!(alpha_level(0.0), 0);
        assert_eq!(alpha_level(1.0), FADE_LEVELS - 1);
    }

    #[test]
    fn moving_bodies_stir_dust() {
        let mut app = app();
        app.world_mut().spawn((
            Transform::from_xyz(0.0, 1.0, 0.0),
            LinearVelocity(Vec3::new(2.0, 0.0, 0.0)),
        ));
        let mote = app
            .world_mut()
            .spawn((
                Particle {
                    kind: EffectKind::Dust,
                    velocity: Vec3::ZERO,
                    age: 0.0,
                    lifetime: 100.0,
                    size: 0.0,
                    floor: None,
                    spin: Vec3::ZERO,
                    shade: 0,
                    level: 0,
                    mix: 0.5,
                },
                Transform::from_xyz(0.2, 0.3, 0.0),
                MeshMaterial3d::<StandardMaterial>::default(),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        let velocity = app.world().get::<Particle>(mote).unwrap().velocity;
        assert!(velocity.x > 0.0, "dust follows the body, got {velocity}");
    }
}
