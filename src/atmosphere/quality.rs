//! Quality presets, the player's own settings file, and frame pacing.
//!
//! Order in which values apply (see `resolve_settings` in `settings.rs`):
//! 1. `assets/settings/render.ron` (developer defaults),
//! 2. the quality preset (Low / Medium / High / Ultra) overwrites the values in [`PRESETS`];
//!    `Custom` leaves the file as it is,
//! 3. the player's choices from the user settings file ([`UserSettings`]).
//!
//! The user settings file lives in the player's config folder (`settings.ron`, e.g.
//! `%APPDATA%\Horror\config\` on Windows, `~/.config/horror/` on Linux). On the very first start
//! the quality is picked from the graphics adapter and written there.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::window::{PresentMode, PrimaryWindow};
use bevy_framepace::{FramepaceSettings, Limiter};
use serde::{Deserialize, Serialize};
use wgpu_types::DeviceType;

use super::RenderSettings;
use super::settings::SsaoQuality;

const USER_SETTINGS_FILE: &str = "settings.ron";

/// What each preset sets. Index: Low, Medium, High, Ultra. High matches the defaults of
/// `RenderSettings`. High is tuned for a good look at a moderate GPU load; Ultra keeps the
/// more expensive look the game had before.
pub const PRESETS: [Preset; 4] = [
    // Low: fewer glow samples, glows without shadows, no SSAO, one shadowed point light,
    // 75 % render resolution.
    Preset {
        volumetric_steps: 0,
        glow_samples: 8,
        glow_shadows: false,
        point_map_size: 512,
        directional_map_size: 1024,
        max_point_shadows: 1,
        max_spot_shadows: 4,
        contact_shadows: false,
        ssao: None,
        bloom_mip_dimension: 256,
        max_particles: 500,
        max_decals: 16,
        max_lit_npcs: 2,
        render_scale: 0.75,
    },
    // Medium: weak PCs and integrated GPUs.
    Preset {
        volumetric_steps: 0,
        glow_samples: 12,
        glow_shadows: true,
        point_map_size: 512,
        directional_map_size: 2048,
        max_point_shadows: 1,
        max_spot_shadows: 4,
        contact_shadows: false,
        ssao: Some(SsaoQuality::Low),
        bloom_mip_dimension: 512,
        max_particles: 1000,
        max_decals: 32,
        max_lit_npcs: 4,
        render_scale: 1.0,
    },
    Preset {
        volumetric_steps: 0,
        glow_samples: 16,
        glow_shadows: true,
        point_map_size: 1024,
        directional_map_size: 2048,
        max_point_shadows: 2,
        max_spot_shadows: 4,
        contact_shadows: true,
        ssao: Some(SsaoQuality::Medium),
        bloom_mip_dimension: 512,
        max_particles: 2000,
        max_decals: 64,
        max_lit_npcs: 6,
        render_scale: 1.0,
    },
    Preset {
        volumetric_steps: 0,
        glow_samples: 24,
        glow_shadows: true,
        point_map_size: 2048,
        directional_map_size: 4096,
        max_point_shadows: 6,
        max_spot_shadows: 8,
        contact_shadows: true,
        ssao: Some(SsaoQuality::Ultra),
        bloom_mip_dimension: 1024,
        max_particles: 4000,
        max_decals: 128,
        max_lit_npcs: 8,
        render_scale: 1.0,
    },
];

pub(super) fn plugin(app: &mut App) {
    app.insert_resource(UserSettingsPath(user_settings_path()))
        .add_systems(PreStartup, load_user_settings)
        .add_systems(Startup, pick_first_quality)
        .add_systems(
            Update,
            (
                save_user_settings.run_if(resource_changed::<UserSettings>),
                apply_display.run_if(resource_changed::<RenderSettings>),
            ),
        );
}

#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum Quality {
    Low,
    Medium,
    #[default]
    High,
    Ultra,
    /// Use `render.ron` exactly as written.
    Custom,
}

impl Quality {
    #[cfg(feature = "dev")]
    pub fn next(self) -> Self {
        match self {
            Self::Low => Self::Medium,
            Self::Medium => Self::High,
            Self::High => Self::Ultra,
            Self::Ultra => Self::Custom,
            Self::Custom => Self::Low,
        }
    }

    fn preset(self) -> Option<&'static Preset> {
        match self {
            Self::Low => Some(&PRESETS[0]),
            Self::Medium => Some(&PRESETS[1]),
            Self::High => Some(&PRESETS[2]),
            Self::Ultra => Some(&PRESETS[3]),
            Self::Custom => None,
        }
    }

    /// Rough guess from the graphics adapter, used once on the very first start.
    fn guess(device_type: DeviceType) -> Self {
        match device_type {
            DeviceType::DiscreteGpu => Self::High,
            DeviceType::Cpu => Self::Low,
            DeviceType::IntegratedGpu | DeviceType::VirtualGpu | DeviceType::Other => Self::Medium,
        }
    }
}

/// The values a quality preset sets.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    /// 0 = Bevy's volumetric fog off. Off in every preset: light cones come from the
    /// glows, which are cheaper and have no steps.
    pub volumetric_steps: u32,
    /// Samples per pixel of the light glows.
    pub glow_samples: u32,
    /// Walls block the glows of lights with shadows.
    pub glow_shadows: bool,
    pub point_map_size: usize,
    pub directional_map_size: usize,
    pub max_point_shadows: usize,
    pub max_spot_shadows: usize,
    pub contact_shadows: bool,
    /// None = SSAO off.
    pub ssao: Option<SsaoQuality>,
    pub bloom_mip_dimension: u32,
    pub max_particles: usize,
    pub max_decals: usize,
    pub max_lit_npcs: usize,
    pub render_scale: f32,
}

impl Preset {
    fn apply(&self, s: &mut RenderSettings) {
        s.volumetric.enabled = self.volumetric_steps > 0;
        if self.volumetric_steps > 0 {
            s.volumetric.step_count = self.volumetric_steps;
        }
        s.light_glow.samples = self.glow_samples;
        s.light_glow.shadows = self.glow_shadows;
        s.shadows.point_map_size = self.point_map_size;
        s.shadows.directional_map_size = self.directional_map_size;
        s.shadows.max_point_shadows = self.max_point_shadows;
        s.shadows.max_spot_shadows = self.max_spot_shadows;
        s.shadows.contact_shadows = self.contact_shadows;
        s.ssao.enabled = self.ssao.is_some();
        if let Some(quality) = self.ssao {
            s.ssao.quality = quality;
        }
        s.bloom.max_mip_dimension = self.bloom_mip_dimension;
        s.particles.max_particles = self.max_particles;
        s.decals.max_runtime = self.max_decals;
        s.npc_lights.max_lit = self.max_lit_npcs;
        s.render_scale = self.render_scale;
    }
}

/// What the player chose (options menu later). Unset values keep the developer defaults.
#[derive(Resource, Reflect, Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct UserSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<Quality>,
    /// 0.5..1, overrides the preset's render scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub render_scale: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vsync: Option<bool>,
    /// 0 = no cap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps_limit: Option<u32>,
    /// Accessibility switches for the M10 effects; `false` turns the effect off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chromatic_aberration: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub film_grain: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lens_distortion: Option<bool>,
}

impl UserSettings {
    /// The settings file combined with the quality preset and these choices.
    pub fn resolve(&self, file: &RenderSettings) -> RenderSettings {
        let mut s = file.clone();
        if let Some(quality) = self.quality {
            s.quality = quality;
        }
        if let Some(preset) = s.quality.preset() {
            preset.apply(&mut s);
        }
        if let Some(scale) = self.render_scale {
            s.render_scale = scale;
        }
        s.render_scale = s.render_scale.clamp(0.5, 1.0);
        if let Some(vsync) = self.vsync {
            s.vsync = vsync;
        }
        if let Some(limit) = self.fps_limit {
            s.fps_limit = limit;
        }
        if self.chromatic_aberration == Some(false) {
            s.post.chromatic_aberration = 0.0;
            s.post.shock.chromatic_aberration = 0.0;
        }
        if self.film_grain == Some(false) {
            s.post.film_grain.enabled = false;
        }
        if self.lens_distortion == Some(false) {
            s.post.shock.lens_distortion = 0.0;
        }
        s
    }
}

/// Where the user settings file lives; `None` when the platform has no config folder.
#[derive(Resource)]
struct UserSettingsPath(Option<PathBuf>);

fn user_settings_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "Horror")
        .map(|dirs| dirs.config_dir().join(USER_SETTINGS_FILE))
}

fn load_user_settings(mut commands: Commands, path: Res<UserSettingsPath>) {
    let Some(path) = &path.0 else {
        return;
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    match ron::from_str::<UserSettings>(&text) {
        Ok(user) => {
            info!("User settings loaded from {}", path.display());
            commands.insert_resource(user);
        }
        Err(error) => warn!("{}: {error}; using defaults", path.display()),
    }
}

fn pick_first_quality(mut user: ResMut<UserSettings>, adapter: Option<Res<RenderAdapterInfo>>) {
    if user.quality.is_some() {
        return;
    }
    let Some(adapter) = adapter else {
        return;
    };
    let quality = Quality::guess(adapter.device_type);
    info!(
        "First start on {} ({:?}): quality {quality:?}",
        adapter.name, adapter.device_type
    );
    user.quality = Some(quality);
}

fn save_user_settings(user: Res<UserSettings>, path: Res<UserSettingsPath>) {
    // Nothing to write before the player (or the first start) chose anything.
    if user.is_added() && *user == UserSettings::default() {
        return;
    }
    let Some(path) = &path.0 else {
        return;
    };
    let text = match ron::ser::to_string_pretty(&*user, ron::ser::PrettyConfig::default()) {
        Ok(text) => text,
        Err(error) => {
            warn!("Could not write user settings: {error}");
            return;
        }
    };
    let result = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(path, text));
    if let Err(error) = result {
        warn!("Could not write {}: {error}", path.display());
    }
}

/// VSync and the frame rate cap.
fn apply_display(
    settings: Res<RenderSettings>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    framepace: Option<ResMut<FramepaceSettings>>,
) {
    let present_mode = if settings.vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    };
    for mut window in &mut windows {
        if window.present_mode != present_mode {
            window.present_mode = present_mode;
        }
    }
    let limiter = match (settings.fps_limit, settings.vsync) {
        (0, true) => Limiter::Auto,
        (0, false) => Limiter::Off,
        (fps, _) => Limiter::from_framerate(f64::from(fps)),
    };
    if let Some(mut framepace) = framepace {
        framepace.limiter = limiter;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_preset_matches_the_defaults() {
        let defaults = RenderSettings::default();
        let mut high = defaults.clone();
        PRESETS[2].apply(&mut high);
        assert_eq!(high, defaults);
    }

    #[test]
    fn player_choice_wins_over_file_and_preset() {
        let file = RenderSettings::default();
        let user = UserSettings {
            quality: Some(Quality::Low),
            render_scale: Some(1.0),
            film_grain: Some(false),
            ..default()
        };
        let resolved = user.resolve(&file);
        assert_eq!(resolved.quality, Quality::Low);
        assert!(
            !resolved.volumetric.enabled,
            "no preset turns volumetric fog on"
        );
        assert_eq!(resolved.light_glow.samples, 8);
        assert!(!resolved.light_glow.shadows);
        assert_eq!(resolved.shadows.max_point_shadows, 1);
        assert_eq!(
            resolved.render_scale, 1.0,
            "player overrides the preset scale"
        );
        assert!(!resolved.post.film_grain.enabled);
    }

    #[test]
    fn custom_keeps_the_file() {
        let mut file = RenderSettings {
            quality: Quality::Custom,
            ..default()
        };
        file.shadows.max_point_shadows = 9;
        let resolved = UserSettings::default().resolve(&file);
        assert_eq!(resolved.shadows.max_point_shadows, 9);
    }

    #[test]
    fn guess_from_adapter() {
        assert_eq!(Quality::guess(DeviceType::DiscreteGpu), Quality::High);
        assert_eq!(Quality::guess(DeviceType::IntegratedGpu), Quality::Medium);
        assert_eq!(Quality::guess(DeviceType::Cpu), Quality::Low);
    }

    #[test]
    fn user_settings_round_trip() {
        let user = UserSettings {
            quality: Some(Quality::Ultra),
            fps_limit: Some(60),
            ..default()
        };
        let text = ron::ser::to_string_pretty(&user, ron::ser::PrettyConfig::default()).unwrap();
        assert_eq!(ron::from_str::<UserSettings>(&text).unwrap(), user);
    }
}
