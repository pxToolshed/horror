//! Render settings from `assets/settings/render.ron`.
//!
//! Format (RON), all fields optional (defaults = values in `Default` below):
//! ```ron
//! (
//!     quality: High,                // Low | Medium | High | Ultra | Custom (see `quality.rs`)
//!     render_scale: 1.0, vsync: true, fps_limit: 60,
//!     texel_density: 32.0,          // texels per meter of the level textures
//!     tonemapping: TonyMcMapface,   // TonyMcMapface | AgX | AcesFitted | KhronosPbrNeutral | BlenderFilmic
//!     anti_aliasing: Smaa(High),    // Smaa(Low | Medium | High | Ultra) | Msaa4 | Off
//!     deband: true,
//!     exposure: (
//!         default_ev100: 9.7,       // higher = darker image
//!         adapt_to_brighter_secs: 1.5,
//!         adapt_to_darker_secs: 4.0,
//!     ),
//!     ambient: (color: (1.0, 1.0, 1.0), brightness: 80.0, blend_secs: 2.0),
//!     shadows: (
//!         filtering: Gaussian,      // Gaussian | Hardware2x2
//!         point_map_size: 1024,
//!         directional_map_size: 2048, // also used by spot lights
//!         max_point_shadows: 2,
//!         max_spot_shadows: 4,
//!         contact_shadows: true,
//!     ),
//!     bloom: (
//!         enabled: true,
//!         intensity: 0.15,
//!         low_frequency_boost: 0.7,
//!         low_frequency_boost_curvature: 0.95,
//!         high_pass_frequency: 1.0,
//!         threshold: 0.0,
//!         threshold_softness: 0.0,
//!         composite: EnergyConserving, // EnergyConserving | Additive
//!         max_mip_dimension: 512,
//!         scale: (1.0, 1.0),
//!     ),
//!     emissive: (exposure_weight: 1.0),
//!     ssao: (enabled: true, quality: Medium, radius: 0.73, object_thickness: 0.25),
//!     distance_fog: (enabled: true, color: (0.012, 0.014, 0.018), visibility: 60.0,
//!         falloff: ExponentialSquared, // ExponentialSquared | Exponential
//!         sun_scattering: 0.3, sun_scattering_exponent: 8.0, blend_secs: 2.0),
//!     volumetric: (enabled: false, step_count: 16, ambient_color: (1.0, 1.0, 1.0), ambient_intensity: 0.0),
//!     light_glow: (enabled: true, strength: 5.0, samples: 16, core_size: 0.4, noise: 0.3, max_range: 40.0,
//!         shadows: true),
//!     sky: (enabled: true, pixels_per_turn: 512, ...), // see `SkySettings`
//!     particles: (enabled: true, max_particles: 2000, emitter_range: 30.0, dust_density: 0.5, dust_radius: 6.0),
//!     decals: (max_runtime: 64),
//!     npc_lights: (max_lit: 6, fade_time: 0.3),
//!     post: (enabled: true, blend_secs: 2.0, grading: (...), vignette: (...),
//!         chromatic_aberration: 0.003, film_grain: (...), shock: (...)), // see `PostSettings`
//! )
//! ```
//!
//! Flow: the file is loaded as an asset; whenever it is loaded or modified, it is combined with
//! the quality preset and the player's own settings ([`UserSettings`]) into the
//! [`RenderSettings`] resource. Systems only read the resource, so dev tools
//! (the rendering panel) can override values at runtime until the file is saved again.

use bevy::anti_alias::smaa::{Smaa, SmaaPreset};
use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::light::{
    DirectionalLightShadowMap, PointLightShadowMap, ShadowFilteringMethod, VolumetricFog,
};
use bevy::pbr::{
    ContactShadows, ScreenSpaceAmbientOcclusion, ScreenSpaceAmbientOcclusionQualityLevel,
};
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::quality::{Quality, UserSettings};

const SETTINGS_FILE: &str = "settings/render.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<RenderSettings>()
        .init_asset_loader::<RenderSettingsLoader>()
        .init_resource::<RenderSettings>()
        .init_resource::<FileSettings>()
        .init_resource::<UserSettings>()
        .add_systems(Startup, load_settings)
        .add_systems(
            Update,
            (
                copy_settings_from_file,
                resolve_settings,
                (apply_to_cameras, apply_shadow_map_sizes),
            )
                .chain(),
        );
}

/// How the image pipeline is set up. Applies to all 3D cameras.
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct RenderSettings {
    /// Quality preset; it sets the values listed in `quality.rs` and overrides them here.
    /// `Custom` uses this file as it is. The player's choice (user settings file) wins.
    pub quality: Quality,
    /// Share of the window resolution the 3D scene renders at (0.5..1). Set by the preset.
    pub render_scale: f32,
    /// Wait for the monitor's refresh (no tearing).
    pub vsync: bool,
    /// Frames per second cap; 0 = no cap (with vsync: the monitor's refresh rate).
    pub fps_limit: u32,
    /// Texels per meter of the level textures (decided by upstruct). A `texel_density` key in
    /// a glTF scene overrides it. Used for particle sizes and decal snapping.
    pub texel_density: f32,
    /// How HDR brightness is mapped to the screen.
    pub tonemapping: ToneMapper,
    /// Edge smoothing. SMAA keeps SSAO working, MSAA rules it out.
    pub anti_aliasing: AntiAliasing,
    /// Fine noise against banding in dark gradients (fog, light cones).
    pub deband: bool,
    /// Exposure outside of exposure zones and how fast the eyes adapt.
    pub exposure: ExposureSettings,
    /// Ambient light outside of ambient zones.
    pub ambient: AmbientSettings,
    /// Shadow quality and how many lights cast shadows.
    pub shadows: ShadowSettings,
    /// Glow around bright pixels.
    pub bloom: BloomSettings,
    /// How glowing materials react to the exposure.
    pub emissive: EmissiveSettings,
    /// Screen-space ambient occlusion (darker corners and contact areas).
    pub ssao: SsaoSettings,
    /// Base haze that swallows the distance; fog zones override it.
    pub distance_fog: DistanceFogSettings,
    /// Bevy's volumetric fog: light cones and shafts inside fog volumes from upstruct.
    pub volumetric: VolumetricSettings,
    /// Soft light cones and halos in the fog around lights with `volumetric: true`.
    pub light_glow: LightGlowSettings,
    /// Procedural pixel sky; zones override colours, clouds and stars.
    pub sky: SkySettings,
    /// Particle budget and the dust around the camera.
    pub particles: ParticleSettings,
    /// Budget for decals spawned at runtime.
    pub decals: DecalSettings,
    /// How many NPCs light up their surroundings at the same time.
    pub npc_lights: NpcLightSettings,
    /// Final image treatment: grading, vignette, colour fringes, grain, shock.
    pub post: PostSettings,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            quality: Quality::High,
            render_scale: 1.0,
            vsync: true,
            fps_limit: 60,
            texel_density: 32.0,
            tonemapping: ToneMapper::TonyMcMapface,
            anti_aliasing: AntiAliasing::Smaa(SmaaQuality::High),
            deband: true,
            exposure: ExposureSettings::default(),
            ambient: AmbientSettings::default(),
            shadows: ShadowSettings::default(),
            bloom: BloomSettings::default(),
            emissive: EmissiveSettings::default(),
            ssao: SsaoSettings::default(),
            distance_fog: DistanceFogSettings::default(),
            volumetric: VolumetricSettings::default(),
            light_glow: LightGlowSettings::default(),
            sky: SkySettings::default(),
            particles: ParticleSettings::default(),
            decals: DecalSettings::default(),
            npc_lights: NpcLightSettings::default(),
            post: PostSettings::default(),
        }
    }
}

impl RenderSettings {
    /// The settings file text for these values (the render panel saves it).
    #[cfg(any(feature = "dev", test))]
    pub fn to_file_text(&self) -> Result<String, ron::Error> {
        let body = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?;
        Ok(format!(
            "// Render settings for all 3D cameras (src/atmosphere/settings.rs, presets in\n\
             // src/atmosphere/quality.rs). Saved from the rendering panel (F12).\n{body}\n"
        ))
    }
}

/// Ambient light outside of zones and how fast it blends when switching zones.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AmbientSettings {
    /// Linear RGB tint of the ambient light outside of any ambient zone.
    pub color: [f32; 3],
    /// Same unit as `AmbientLight::brightness`.
    pub brightness: f32,
    /// Seconds until a zone switch is mostly blended (about 95 %).
    pub blend_secs: f32,
}

impl Default for AmbientSettings {
    fn default() -> Self {
        // Same as Bevy's default ambient light, so scenes without zones look unchanged.
        Self {
            color: [1.0; 3],
            brightness: 80.0,
            blend_secs: 2.0,
        }
    }
}

/// Shadow quality and the shadow budget.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShadowSettings {
    /// Gaussian (soft) or Hardware2x2 (cheaper, harder edge).
    pub filtering: ShadowFiltering,
    /// Resolution of each point light shadow cube face. Set by the quality preset unless `quality` is `Custom`.
    pub point_map_size: usize,
    /// Resolution of directional light cascades; Bevy uses the same size for spot lights. Set by the quality preset unless `quality` is `Custom`.
    pub directional_map_size: usize,
    /// How many point lights with `shadows: true` may cast shadows at the same time (nearest
    /// to the camera first). Set by the quality preset unless `quality` is `Custom`.
    pub max_point_shadows: usize,
    /// How many spot lights may cast shadows at the same time. Set by the quality preset unless `quality` is `Custom`.
    pub max_spot_shadows: usize,
    /// Screen-space contact shadows for every light that currently casts shadows. Set by the quality preset unless `quality` is `Custom`.
    pub contact_shadows: bool,
}

impl Default for ShadowSettings {
    fn default() -> Self {
        Self {
            filtering: ShadowFiltering::Gaussian,
            point_map_size: 1024,
            directional_map_size: 2048,
            max_point_shadows: 2,
            max_spot_shadows: 4,
            contact_shadows: true,
        }
    }
}

/// Shadow edge filtering. `Temporal` is left out on purpose: it needs TAA.
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum ShadowFiltering {
    /// Soft, clean edge; made for pipelines without TAA.
    #[default]
    Gaussian,
    /// Cheapest, hard and slightly jagged edge.
    Hardware2x2,
}

impl ShadowFiltering {
    fn to_bevy(self) -> ShadowFilteringMethod {
        match self {
            Self::Gaussian => ShadowFilteringMethod::Gaussian,
            Self::Hardware2x2 => ShadowFilteringMethod::Hardware2x2,
        }
    }
}

/// Glow around bright pixels (Bevy's `Bloom`). Defaults = Bevy's `Bloom::NATURAL`.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct BloomSettings {
    /// Bloom on or off.
    pub enabled: bool,
    /// Overall strength. To make a single surface glow more, raise its emissive value instead.
    pub intensity: f32,
    /// Extra weight of the widest, softest blur level (0..1).
    pub low_frequency_boost: f32,
    /// How many of the wider blur levels get that boost (0..1).
    pub low_frequency_boost_curvature: f32,
    /// How far light scatters: 1.0 = up to 90 degrees, smaller = tighter halo.
    pub high_pass_frequency: f32,
    /// Only pixels brighter than this bloom; 0.0 = all pixels scatter a little (physical).
    /// A threshold above 0 gives the 2000s look and needs `composite: Additive`.
    pub threshold: f32,
    /// Softness of the threshold edge (0..1).
    pub threshold_softness: f32,
    /// EnergyConserving (physical) or Additive (with a threshold).
    pub composite: BloomComposite,
    /// Resolution of the largest blur level: 256 cheaper and softer, 1024 sharper. Set by the quality preset unless `quality` is `Custom`.
    pub max_mip_dimension: u32,
    /// Stretch per axis, e.g. (4.0, 1.0) for anamorphic streaks (then raise max_mip_dimension).
    pub scale: [f32; 2],
}

impl Default for BloomSettings {
    fn default() -> Self {
        let natural = Bloom::NATURAL;
        Self {
            enabled: true,
            intensity: natural.intensity,
            low_frequency_boost: natural.low_frequency_boost,
            low_frequency_boost_curvature: natural.low_frequency_boost_curvature,
            high_pass_frequency: natural.high_pass_frequency,
            threshold: natural.prefilter.threshold,
            threshold_softness: natural.prefilter.threshold_softness,
            composite: BloomComposite::EnergyConserving,
            max_mip_dimension: natural.max_mip_dimension,
            scale: natural.scale.to_array(),
        }
    }
}

impl BloomSettings {
    fn to_bevy(&self) -> Bloom {
        Bloom {
            intensity: self.intensity,
            low_frequency_boost: self.low_frequency_boost,
            low_frequency_boost_curvature: self.low_frequency_boost_curvature,
            high_pass_frequency: self.high_pass_frequency,
            prefilter: BloomPrefilter {
                threshold: self.threshold,
                threshold_softness: self.threshold_softness,
            },
            composite_mode: self.composite.to_bevy(),
            max_mip_dimension: self.max_mip_dimension,
            scale: Vec2::from_array(self.scale),
        }
    }
}

#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum BloomComposite {
    /// Light is redistributed, not added; the image does not get brighter overall.
    #[default]
    EnergyConserving,
    /// Glow is added on top; use together with a threshold.
    Additive,
}

impl BloomComposite {
    fn to_bevy(self) -> BloomCompositeMode {
        match self {
            Self::EnergyConserving => BloomCompositeMode::EnergyConserving,
            Self::Additive => BloomCompositeMode::Additive,
        }
    }
}

/// How emissive glTF materials are treated (see `emissive.rs`).
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct EmissiveSettings {
    /// How much the camera exposure affects emissive surfaces of glTF materials.
    /// 1.0 = emissive is real luminance in nits and follows the exposure zones;
    /// 0.0 = emissive is a fixed on-screen value (Bevy's default).
    /// Materials without an exported emissive strength always use 0.0 (see `emissive.rs`).
    pub exposure_weight: f32,
}

impl Default for EmissiveSettings {
    fn default() -> Self {
        Self {
            exposure_weight: 1.0,
        }
    }
}

/// How distance fog thickens with distance. Both reach the same density at `visibility`.
/// Zones name them `"exponential"` and `"exponential_squared"`.
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum FogCurve {
    /// Clear near the camera, then closes in quickly towards the visibility distance
    /// (at a visibility of 55 m: 9 % fog at 10 m, 46 % at 25 m).
    #[default]
    #[serde(alias = "exponential_squared")]
    ExponentialSquared,
    /// Starts right in front of the camera and grows evenly, like smoke in a room
    /// (at a visibility of 55 m: 42 % fog at 10 m, 75 % at 25 m).
    #[serde(alias = "exponential")]
    Exponential,
}

/// Distance fog outside of fog zones and how fast it blends when switching zones.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DistanceFogSettings {
    /// Distance fog on or off.
    pub enabled: bool,
    /// Linear RGB on-screen colour (fog is applied after exposure).
    pub color: [f32; 3],
    /// Distance in meters at which objects are barely visible any more.
    pub visibility: f32,
    /// How the fog thickens with distance outside of zones with their own
    /// `distance_fog_falloff`. ExponentialSquared keeps the near area clear and closes in
    /// towards `visibility`; Exponential starts right in front of the camera.
    pub falloff: FogCurve,
    /// How much the haze glows around the direction of the directional light (backlight at
    /// sunset). 0 = off. Tinted by the light's colour.
    pub sun_scattering: f32,
    /// Size of that glow: higher = tighter around the sun.
    pub sun_scattering_exponent: f32,
    /// Seconds until a zone switch is mostly blended (about 95 %).
    pub blend_secs: f32,
}

impl Default for DistanceFogSettings {
    fn default() -> Self {
        // A faint dark haze: rooms stay clear, long corridors fade out.
        Self {
            enabled: true,
            color: [0.012, 0.014, 0.018],
            visibility: 60.0,
            falloff: FogCurve::ExponentialSquared,
            sun_scattering: 0.3,
            sun_scattering_exponent: 8.0,
            blend_secs: 2.0,
        }
    }
}

/// Particle budget and the dust around the camera (see `particles.rs`).
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ParticleSettings {
    /// Particles on or off.
    pub enabled: bool,
    /// Most particles alive at once; new ones are skipped beyond that. Set by the quality preset unless `quality` is `Custom`.
    pub max_particles: usize,
    /// Emitters from upstruct farther away than this (meters) pause.
    pub emitter_range: f32,
    /// 0..1, dust outside of dust zones.
    pub dust_density: f32,
    /// Half size (meters) of the box around the camera that holds the dust.
    pub dust_radius: f32,
    /// Real size of a dust mote (meters, varies ±50 %). Motes smaller than a screen pixel are
    /// drawn as one pixel and dimmed by the share of it they would cover, so far dust fades away.
    pub dust_mote_size: f32,
    /// Largest size a mote is drawn at (screen pixels), however close it is to the camera.
    pub dust_max_pixels: f32,
    /// Brightness of the dust where light hits it (1 = like a light grey surface).
    pub dust_brightness: f32,
    /// 0..1, share of a mote's light that comes from lights behind it, as seen from the camera.
    /// Real dust scatters forward, so it shines against the light (0.5 = same from both sides).
    pub dust_forward_scatter: f32,
    /// 0..1, how much motes twinkle as they turn (0 = steady).
    pub dust_twinkle: f32,
    /// 0..1, share of a moving body's speed (player, NPCs, props) that the dust around it takes on.
    pub dust_stir: f32,
    /// How far around a moving body (meters, from its centre line) dust is stirred up.
    pub dust_stir_radius: f32,
}

impl Default for ParticleSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_particles: 2000,
            emitter_range: 30.0,
            dust_density: 0.5,
            dust_radius: 2.5,
            dust_mote_size: 0.005,
            dust_max_pixels: 3.0,
            dust_brightness: 5.0,
            dust_forward_scatter: 0.8,
            dust_twinkle: 0.3,
            dust_stir: 0.6,
            dust_stir_radius: 0.8,
        }
    }
}

/// Projected decals (see `decals.rs`).
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DecalSettings {
    /// Most decals spawned at runtime (blood, bullet holes); the oldest disappears first.
    /// Decals placed in the level don't count. Set by the quality preset unless `quality` is `Custom`.
    pub max_runtime: usize,
}

impl Default for DecalSettings {
    fn default() -> Self {
        Self { max_runtime: 64 }
    }
}

/// Budget for the lights NPCs carry (an eye, a lamp): see `npc/lights.rs`.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct NpcLightSettings {
    /// Most NPCs whose lights are on at the same time: the companion first, then the nearest
    /// ones in view. The others still glow through their materials but light nothing. Set by
    /// the quality preset unless `quality` is `Custom`.
    pub max_lit: usize,
    /// Time an NPC's lights take to fade in or out (s).
    pub fade_time: f32,
}

impl Default for NpcLightSettings {
    fn default() -> Self {
        Self {
            max_lit: 6,
            fade_time: 0.3,
        }
    }
}

/// Final image treatment (see `post_process.rs`). Zones override grading, vignette and grain.
/// Every effect can be switched off on its own (intensity 0, or `film_grain.enabled`).
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PostSettings {
    /// Master switch for everything below.
    pub enabled: bool,
    /// Seconds until a zone switch is mostly blended (about 95 %).
    pub blend_secs: f32,
    /// Colour mood; neutral values change nothing.
    pub grading: GradingSettings,
    /// Darkened screen edges.
    pub vignette: VignetteSettings,
    /// Size of the colour fringes towards the screen edges, as a fraction of the screen.
    /// The centre stays sharp. 0 = off.
    pub chromatic_aberration: f32,
    /// Animated grain after tonemapping.
    pub film_grain: FilmGrainSettings,
    /// Peak of a camera shock with strength 1 (hits, scares).
    pub shock: ShockSettings,
}

impl Default for PostSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            blend_secs: 2.0,
            grading: GradingSettings::default(),
            vignette: VignetteSettings::default(),
            chromatic_aberration: 0.003,
            film_grain: FilmGrainSettings::default(),
            shock: ShockSettings::default(),
        }
    }
}

/// Colour mood of the whole image (Bevy's `ColorGrading`). Neutral values change nothing.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct GradingSettings {
    /// Positive = warmer (redder), negative = colder (bluer). About -0.3..0.3.
    pub temperature: f32,
    /// Positive = more magenta, negative = greener. About -0.3..0.3.
    pub tint: f32,
    /// Hue rotation in radians.
    pub hue: f32,
    /// 0 = grey, 1 = unchanged, above 1 = more saturated (after tonemapping).
    pub saturation: f32,
    /// 1 = unchanged, below 1 = flatter, above 1 = harder.
    pub contrast: f32,
    /// Lifts (positive) or crushes (negative) the darkest parts. About -0.05..0.05.
    pub shadows_lift: f32,
}

impl Default for GradingSettings {
    fn default() -> Self {
        Self {
            temperature: 0.0,
            tint: 0.0,
            hue: 0.0,
            saturation: 1.0,
            contrast: 1.0,
            shadows_lift: 0.0,
        }
    }
}

/// Darkened screen edges (Bevy's `Vignette`).
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct VignetteSettings {
    /// 0 = off, 1 = black corners.
    pub intensity: f32,
    /// Size of the untouched centre (0..2).
    pub radius: f32,
    /// Softness of the edge; higher = softer.
    pub smoothness: f32,
    /// Linear RGB.
    pub color: [f32; 3],
}

impl Default for VignetteSettings {
    fn default() -> Self {
        Self {
            intensity: 0.3,
            radius: 0.75,
            smoothness: 5.0,
            color: [0.0; 3],
        }
    }
}

/// Animated grain after tonemapping (custom shader `assets/shaders/film_grain.wesl`).
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FilmGrainSettings {
    /// Grain on or off. When on, zones can also set their own strength (`film_grain`).
    pub enabled: bool,
    /// Strength in mid-grey; 0.02 is subtle.
    pub intensity: f32,
    /// Grain block size in screen pixels (matches the chunky pixel look).
    pub block_size: f32,
    /// New grain pattern per second.
    pub fps: f32,
    /// Extra strength in dark areas: 1 = twice as strong in the shadows as in the lights.
    pub shadow_boost: f32,
}

impl Default for FilmGrainSettings {
    fn default() -> Self {
        Self {
            // Off by default; switch on in render.ron.
            enabled: false,
            intensity: 0.02,
            block_size: 2.0,
            fps: 24.0,
            shadow_boost: 0.5,
        }
    }
}

/// What a `CameraShock` of strength 1 adds at its peak. 0 = that part stays off.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShockSettings {
    /// Extra vignette intensity.
    pub vignette: f32,
    /// Extra colour fringes, as a fraction of the screen.
    pub chromatic_aberration: f32,
    /// Barrel distortion (Bevy's `LensDistortion`); never on outside of shocks.
    pub lens_distortion: f32,
}

impl Default for ShockSettings {
    fn default() -> Self {
        Self {
            vignette: 0.5,
            chromatic_aberration: 0.02,
            lens_distortion: 0.3,
        }
    }
}

/// Procedural pixel sky (see `sky.rs`). Colours are linear on-screen values like the fog.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SkySettings {
    /// Sky on or off (with it the sky map from a level's `sky_texture`).
    pub enabled: bool,
    /// Sky texels per full 360° turn; about 512 matches the level textures.
    pub pixels_per_turn: u32,
    /// Colour straight up.
    pub zenith_color: [f32; 3],
    /// `None` = follow the current distance fog colour (no seam at the horizon).
    pub horizon_color: Option<[f32; 3]>,
    /// Below the horizon.
    pub ground_color: [f32; 3],
    /// Disc of the sun or moon, pointing towards the first directional light.
    pub sun_size_deg: f32,
    /// Colour of the disc.
    pub sun_color: [f32; 3],
    /// Glow around the disc.
    pub sun_glow: f32,
    /// Direction towards the sun when the level has no directional light.
    pub sun_direction: [f32; 3],
    /// Colour of the clouds.
    pub cloud_color: [f32; 3],
    /// 0 = clear sky, 1 = overcast.
    pub cloud_coverage: f32,
    /// Higher = smaller clouds.
    pub cloud_scale: f32,
    /// Cloud drift (x, z) in cloud-plane units per second.
    pub cloud_wind: [f32; 2],
    /// 0..1, share of sky texels with a star (hidden by clouds).
    pub star_density: f32,
    /// Brightness of a star texel.
    pub star_brightness: f32,
    /// Seconds until a zone switch is mostly blended (about 95 %).
    pub blend_secs: f32,
    /// Distances of a sky map (from its `.depth.ktx2`) are multiplied by this before the
    /// distance fog covers them: 1 = real distance (a 60 m fog hides everything beyond a few
    /// hundred metres), 0 = no fog on the sky map. About 0.07 keeps a tree line at 150 m
    /// visible and fades ridges at 600 m into the fog.
    pub map_fog_distance_scale: f32,
}

impl Default for SkySettings {
    fn default() -> Self {
        // A cloudy night with a pale moon, as in the references.
        Self {
            enabled: true,
            pixels_per_turn: 512,
            zenith_color: [0.002, 0.003, 0.006],
            horizon_color: None,
            ground_color: [0.004, 0.004, 0.005],
            sun_size_deg: 1.5,
            sun_color: [0.5, 0.55, 0.6],
            sun_glow: 0.15,
            sun_direction: [0.3, 0.35, -0.9],
            cloud_color: [0.008, 0.009, 0.011],
            cloud_coverage: 0.55,
            cloud_scale: 1.5,
            cloud_wind: [0.02, 0.005],
            star_density: 0.4,
            star_brightness: 0.25,
            blend_secs: 4.0,
            map_fog_distance_scale: 0.07,
        }
    }
}

/// Volumetric fog (light cones and shafts inside fog volumes from upstruct).
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct VolumetricSettings {
    /// Volumetric fog on or off. Only lights with `volumetric: true` scatter. Set by the quality preset unless `quality` is `Custom`.
    pub enabled: bool,
    /// Raymarching steps per pixel: more = less banding, slower. Set by the quality preset unless `quality` is `Custom`.
    pub step_count: u32,
    /// Light that lights the fog everywhere, independent of volumetric lights (linear RGB).
    pub ambient_color: [f32; 3],
    /// Strength of that light.
    pub ambient_intensity: f32,
}

impl Default for VolumetricSettings {
    fn default() -> Self {
        // Off: light cones come from `light_glow`, which is cheaper and has no steps.
        Self {
            enabled: false,
            step_count: 16,
            ambient_color: [1.0; 3],
            // Lights every pixel a fog volume covers, which shows the volume's edges.
            ambient_intensity: 0.0,
        }
    }
}

/// Soft light cones (spot lights) and halos (point lights) in the fog around lights with
/// `volumetric: true`, without volumetric fog (see `glows.rs`).
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LightGlowSettings {
    /// Glows on or off.
    pub enabled: bool,
    /// Brightness of every glow. 1 = as the light and the fog's density say; a light's
    /// `volumetric_strength` scales its own glow on top.
    pub strength: f32,
    /// Samples per pixel along the view ray (1 to 64). More = smoother noise near the lamp,
    /// more GPU time where glows cover the screen. Set by the quality preset unless `quality` is `Custom`.
    pub samples: u32,
    /// Radius in metres of the bright core around the lamp: smaller = a sharper hot spot.
    pub core_size: f32,
    /// How patchy the drifting haze in the glow looks (0 = smooth, 1 = very patchy).
    pub noise: f32,
    /// Glows end at the light's range, but at most this far from the lamp (metres).
    pub max_range: f32,
    /// Walls and objects block the glow of lights that cast shadows (one shadow map lookup per
    /// sample). Lights without shadows glow through everything. Set by the quality preset
    /// unless `quality` is `Custom`.
    pub shadows: bool,
}

impl Default for LightGlowSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            strength: 5.0,
            samples: 16,
            core_size: 0.4,
            noise: 0.3,
            max_range: 40.0,
            shadows: true,
        }
    }
}

impl VolumetricSettings {
    fn to_bevy(&self) -> VolumetricFog {
        let [r, g, b] = self.ambient_color;
        VolumetricFog {
            ambient_color: Color::linear_rgb(r, g, b),
            ambient_intensity: self.ambient_intensity,
            // Jitter only helps together with TAA, which we don't use.
            jitter: 0.0,
            step_count: self.step_count.max(1),
        }
    }
}

/// Screen-space ambient occlusion: darker corners, gaps and contact areas.
/// Needs anti-aliasing other than MSAA; with `Msaa4` it is skipped.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SsaoSettings {
    /// SSAO on or off (always off with `Msaa4`). Set by the quality preset unless `quality` is `Custom`.
    pub enabled: bool,
    /// Samples per pixel: Low 4, Medium 8, High 18, Ultra 54. Set by the quality preset unless `quality` is `Custom`.
    pub quality: SsaoQuality,
    /// Maximum sample distance in meters. Larger = broader occlusion, more halos and noise.
    pub radius: f32,
    /// Assumed thickness of objects in meters; light passes behind objects farther away.
    pub object_thickness: f32,
}

impl Default for SsaoSettings {
    fn default() -> Self {
        let bevy = ScreenSpaceAmbientOcclusion::default();
        Self {
            enabled: true,
            quality: SsaoQuality::Medium,
            radius: bevy.radius,
            object_thickness: bevy.constant_object_thickness,
        }
    }
}

impl SsaoSettings {
    fn to_bevy(&self) -> ScreenSpaceAmbientOcclusion {
        ScreenSpaceAmbientOcclusion {
            quality_level: self.quality.to_bevy(),
            radius: self.radius.max(0.01),
            constant_object_thickness: self.object_thickness,
        }
    }
}

/// Samples per pixel: Low 4, Medium 8, High 18, Ultra 54.
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum SsaoQuality {
    Low,
    Medium,
    #[default]
    High,
    Ultra,
}

impl SsaoQuality {
    fn to_bevy(self) -> ScreenSpaceAmbientOcclusionQualityLevel {
        match self {
            Self::Low => ScreenSpaceAmbientOcclusionQualityLevel::Low,
            Self::Medium => ScreenSpaceAmbientOcclusionQualityLevel::Medium,
            Self::High => ScreenSpaceAmbientOcclusionQualityLevel::High,
            Self::Ultra => ScreenSpaceAmbientOcclusionQualityLevel::Ultra,
        }
    }
}

/// Exposure outside of zones and how fast it adapts when switching zones.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExposureSettings {
    /// Exposure (EV100) outside of any [`ExposureZone`](super::ExposureZone).
    /// Higher = darker image. Reference values: 7 indoor, 9.7 Blender default, 12 overcast,
    /// 15 sunlight.
    pub default_ev100: f32,
    /// Time (s) until adapting to a brighter environment (higher EV) is mostly done. Until
    /// then the image looks overexposed, like stepping outside.
    pub adapt_to_brighter_secs: f32,
    /// Time (s) for adapting to a darker environment. Eyes adjust to darkness more slowly;
    /// until then the new room looks darker than it is.
    pub adapt_to_darker_secs: f32,
}

impl Default for ExposureSettings {
    fn default() -> Self {
        Self {
            default_ev100: Exposure::EV100_BLENDER,
            adapt_to_brighter_secs: 1.5,
            adapt_to_darker_secs: 4.0,
        }
    }
}

/// The tonemappers that fit the look (see milestone M1 interview).
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum ToneMapper {
    #[default]
    TonyMcMapface,
    AgX,
    AcesFitted,
    KhronosPbrNeutral,
    BlenderFilmic,
}

impl ToneMapper {
    #[cfg(any(feature = "dev", test))]
    pub const ALL: [Self; 5] = [
        Self::TonyMcMapface,
        Self::AgX,
        Self::AcesFitted,
        Self::KhronosPbrNeutral,
        Self::BlenderFilmic,
    ];

    pub fn to_bevy(self) -> Tonemapping {
        match self {
            Self::TonyMcMapface => Tonemapping::TonyMcMapface,
            Self::AgX => Tonemapping::AgX,
            Self::AcesFitted => Tonemapping::AcesFitted,
            Self::KhronosPbrNeutral => Tonemapping::KhronosPbrNeutral,
            Self::BlenderFilmic => Tonemapping::BlenderFilmic,
        }
    }

    /// The next entry in [`Self::ALL`] (for cycling).
    #[cfg(any(feature = "dev", test))]
    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
}

/// Anti-aliasing. SMAA works with SSAO (coming in M5), MSAA does not.
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum AntiAliasing {
    Smaa(SmaaQuality),
    /// Smooths geometry edges only; textures stay pixel-exact. Rules out SSAO.
    Msaa4,
    Off,
}

/// `Default` is reflected so the inspector can construct `AntiAliasing::Smaa` when it is
/// picked in the render panel (otherwise the variant is greyed out there).
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[reflect(Default)]
pub enum SmaaQuality {
    Low,
    Medium,
    #[default]
    High,
    Ultra,
}

impl SmaaQuality {
    fn to_bevy(self) -> SmaaPreset {
        match self {
            Self::Low => SmaaPreset::Low,
            Self::Medium => SmaaPreset::Medium,
            Self::High => SmaaPreset::High,
            Self::Ultra => SmaaPreset::Ultra,
        }
    }
}

/// Handle to the settings file so it stays loaded and changes are detected.
#[derive(Resource)]
struct SettingsFile(Handle<RenderSettings>);

fn load_settings(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile(asset_server.load(SETTINGS_FILE)));
}

/// The settings file as written, before the preset and the player's settings apply.
#[derive(Resource, Default)]
pub(super) struct FileSettings(pub RenderSettings);

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<RenderSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<RenderSettings>>,
    mut file_settings: ResMut<FileSettings>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        file_settings.0 = loaded.clone();
        info!("{SETTINGS_FILE}: render settings loaded");
    }
}

/// File -> quality preset -> player's settings. Only runs when one of them changed, so the dev
/// panels can override values until the next change.
fn resolve_settings(
    file: Res<FileSettings>,
    user: Res<UserSettings>,
    mut settings: ResMut<RenderSettings>,
) {
    if !file.is_changed() && !user.is_changed() {
        return;
    }
    let resolved = user.resolve(&file.0);
    // `set_if_neq` so cameras are only reconfigured on actual changes.
    if settings.set_if_neq(resolved) {
        info!("Render settings applied (quality {:?})", settings.quality);
    }
}

/// Configures new cameras, and all cameras whenever the settings change.
fn apply_to_cameras(
    mut commands: Commands,
    settings: Res<RenderSettings>,
    cameras: Query<(Entity, Ref<Camera3d>)>,
) {
    for (entity, camera) in &cameras {
        if !settings.is_changed() && !camera.is_added() {
            continue;
        }
        let mut camera = commands.entity(entity);
        camera.insert((
            Hdr,
            settings.tonemapping.to_bevy(),
            if settings.deband {
                DebandDither::Enabled
            } else {
                DebandDither::Disabled
            },
            settings.shadows.filtering.to_bevy(),
        ));
        if settings.bloom.enabled {
            camera.insert(settings.bloom.to_bevy());
        } else {
            camera.remove::<Bloom>();
        }
        // SSAO only works without MSAA (Bevy logs an error and skips it otherwise).
        let msaa = matches!(settings.anti_aliasing, AntiAliasing::Msaa4);
        if settings.ssao.enabled && !msaa {
            camera.insert(settings.ssao.to_bevy());
        } else {
            camera.remove::<ScreenSpaceAmbientOcclusion>();
        }
        if settings.volumetric.enabled {
            camera.insert(settings.volumetric.to_bevy());
        } else {
            camera.remove::<VolumetricFog>();
        }
        if settings.shadows.contact_shadows {
            camera.insert(ContactShadows::default());
        } else {
            camera.remove::<ContactShadows>();
        }
        // Light glows stop at the scene depth; without a depth prepass they show through walls.
        // SSAO and contact shadows need the prepass too, so it stays while any of them is on.
        let ssao_on = settings.ssao.enabled && !msaa;
        if settings.light_glow.enabled {
            camera.insert(DepthPrepass);
        } else if !ssao_on && !settings.shadows.contact_shadows {
            camera.remove::<DepthPrepass>();
        }
        match settings.anti_aliasing {
            AntiAliasing::Smaa(quality) => {
                camera.insert((
                    Msaa::Off,
                    Smaa {
                        preset: quality.to_bevy(),
                    },
                ));
            }
            AntiAliasing::Msaa4 => {
                camera.insert(Msaa::Sample4).remove::<Smaa>();
            }
            AntiAliasing::Off => {
                camera.insert(Msaa::Off).remove::<Smaa>();
            }
        }
    }
}

fn apply_shadow_map_sizes(mut commands: Commands, settings: Res<RenderSettings>) {
    if !settings.is_changed() {
        return;
    }
    commands.insert_resource(PointLightShadowMap {
        size: settings.shadows.point_map_size,
    });
    commands.insert_resource(DirectionalLightShadowMap {
        size: settings.shadows.directional_map_size,
    });
}

#[derive(Default, TypePath)]
struct RenderSettingsLoader;

#[derive(Debug, Error)]
enum RenderSettingsLoaderError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid render settings file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for RenderSettingsLoader {
    type Asset = RenderSettings;
    type Settings = ();
    type Error = RenderSettingsLoaderError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(ron::de::from_bytes(&bytes)?)
    }

    fn extensions(&self) -> &[&str] {
        &["render.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        let settings: RenderSettings = ron::from_str("()").unwrap();
        assert_eq!(settings, RenderSettings::default());
    }

    #[test]
    fn shipped_file_parses() {
        let text = std::fs::read_to_string("assets/settings/render.ron").unwrap();
        let settings: RenderSettings = ron::from_str(&text).unwrap();
        assert!(settings.particles.enabled);
    }

    /// The render panel can only switch to an enum variant whose fields reflect `Default`.
    #[test]
    fn smaa_variant_is_constructible_by_reflection() {
        use bevy::reflect::std_traits::ReflectDefault;
        let mut registry = bevy::reflect::TypeRegistry::default();
        registry.register::<AntiAliasing>();
        assert!(
            registry
                .get_type_data::<ReflectDefault>(std::any::TypeId::of::<SmaaQuality>())
                .is_some()
        );
    }

    #[test]
    fn default_bloom_matches_bevy_natural() {
        let bloom = BloomSettings::default().to_bevy();
        let natural = Bloom::NATURAL;
        assert_eq!(bloom.intensity, natural.intensity);
        assert_eq!(bloom.composite_mode, natural.composite_mode);
        assert_eq!(bloom.max_mip_dimension, natural.max_mip_dimension);
        assert_eq!(bloom.scale, natural.scale);
    }

    #[test]
    fn saved_text_loads_back() {
        let mut settings = RenderSettings {
            tonemapping: ToneMapper::AgX,
            anti_aliasing: AntiAliasing::Msaa4,
            ..Default::default()
        };
        settings.bloom.enabled = false;
        let text = settings.to_file_text().unwrap();
        let loaded: RenderSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn unknown_fields_are_rejected() {
        assert!(ron::from_str::<RenderSettings>("(tonemaping: AgX)").is_err());
    }

    #[test]
    fn tonemapper_cycles_through_all() {
        let mut t = ToneMapper::TonyMcMapface;
        for _ in 0..ToneMapper::ALL.len() {
            t = t.next();
        }
        assert_eq!(t, ToneMapper::TonyMcMapface);
    }
}
