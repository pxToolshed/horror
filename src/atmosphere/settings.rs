//! Render settings from `assets/settings/render.ron`.
//!
//! Format (RON), all fields optional (defaults = values in `Default` below):
//! ```ron
//! (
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
//!         max_point_shadows: 4,
//!         max_spot_shadows: 8,
//!         contact_shadows: true,
//!     ),
//! )
//! ```
//!
//! Flow: the file is loaded as an asset; whenever it is loaded or modified its content is copied
//! into the [`RenderSettings`] resource. Systems only read the resource, so dev tools
//! (comparison keys, inspector) can override values at runtime until the file is saved again.

use bevy::anti_alias::smaa::{Smaa, SmaaPreset};
use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::light::{DirectionalLightShadowMap, PointLightShadowMap, ShadowFilteringMethod};
use bevy::pbr::ContactShadows;
use bevy::prelude::*;
use serde::Deserialize;
use thiserror::Error;

const SETTINGS_FILE: &str = "settings/render.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<RenderSettings>()
        .init_asset_loader::<RenderSettingsLoader>()
        .init_resource::<RenderSettings>()
        .add_systems(Startup, load_settings)
        .add_systems(
            Update,
            (
                copy_settings_from_file,
                (apply_to_cameras, apply_shadow_map_sizes),
            )
                .chain(),
        );
}

/// How the image pipeline is set up. Applies to all 3D cameras.
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct RenderSettings {
    pub tonemapping: ToneMapper,
    pub anti_aliasing: AntiAliasing,
    /// Fine noise against banding in dark gradients (fog, light cones).
    pub deband: bool,
    pub exposure: ExposureSettings,
    pub ambient: AmbientSettings,
    pub shadows: ShadowSettings,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            tonemapping: ToneMapper::TonyMcMapface,
            anti_aliasing: AntiAliasing::Smaa(SmaaQuality::High),
            deband: true,
            exposure: ExposureSettings::default(),
            ambient: AmbientSettings::default(),
            shadows: ShadowSettings::default(),
        }
    }
}

/// Ambient light outside of zones and how fast it blends when switching zones.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize)]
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
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShadowSettings {
    pub filtering: ShadowFiltering,
    /// Resolution of each point light shadow cube face.
    pub point_map_size: usize,
    /// Resolution of directional light cascades; Bevy uses the same size for spot lights.
    pub directional_map_size: usize,
    /// How many point lights may cast shadows at the same time (nearest to the camera first).
    pub max_point_shadows: usize,
    /// How many spot lights may cast shadows at the same time.
    pub max_spot_shadows: usize,
    /// Screen-space contact shadows for every light that currently casts shadows.
    pub contact_shadows: bool,
}

impl Default for ShadowSettings {
    fn default() -> Self {
        Self {
            filtering: ShadowFiltering::Gaussian,
            point_map_size: 1024,
            directional_map_size: 2048,
            max_point_shadows: 4,
            max_spot_shadows: 8,
            contact_shadows: true,
        }
    }
}

/// Shadow edge filtering. `Temporal` is left out on purpose: it needs TAA.
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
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

/// Exposure outside of zones and how fast it adapts when switching zones.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize)]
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
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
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
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum AntiAliasing {
    Smaa(SmaaQuality),
    /// Smooths geometry edges only; textures stay pixel-exact. Rules out SSAO.
    Msaa4,
    Off,
}

#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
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

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<RenderSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<RenderSettings>>,
    mut settings: ResMut<RenderSettings>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        // `set_if_neq` so cameras are only reconfigured on actual changes.
        if settings.set_if_neq(loaded.clone()) {
            info!("{SETTINGS_FILE}: render settings applied");
        }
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
        if settings.shadows.contact_shadows {
            camera.insert(ContactShadows::default());
        } else {
            camera.remove::<ContactShadows>();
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
        assert_eq!(
            settings.anti_aliasing,
            AntiAliasing::Smaa(SmaaQuality::High)
        );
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
