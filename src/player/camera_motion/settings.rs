//! Camera motion tuning values, loaded from `assets/settings/camera_motion.ron`.
//!
//! Flow like the movement settings: the file is loaded as an asset and copied into the
//! [`CameraMotionSettings`] resource whenever it is loaded or modified (hot reload in dev
//! builds). The movement and view panel (F11) edits the resource and saves it back.

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const SETTINGS_FILE: &str = "settings/camera_motion.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<CameraMotionSettings>()
        .init_asset_loader::<CameraMotionSettingsLoader>()
        .init_resource::<CameraMotionSettings>()
        .add_systems(Startup, load_settings)
        .add_systems(Update, copy_settings_from_file);
}

/// Procedural camera motion on top of mouse look. Units: metres, seconds, radians.
///
/// Walking bob, breathing, turn sway and the landing dip only move the first-person camera;
/// hits, shake and fear also move the shoulder camera.
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct CameraMotionSettings {
    /// Master switch: off keeps the camera completely still (motion sickness).
    pub enabled: bool,
    /// Master strength of all camera motion (0 = none, 1 = as tuned below).
    pub intensity: f32,
    pub bob: BobSettings,
    pub breathing: BreathingSettings,
    pub turn_sway: TurnSwaySettings,
    pub landing: LandingSettings,
    pub shake: ShakeSettings,
    pub hit: HitSettings,
    pub fear: FearSettings,
}

impl Default for CameraMotionSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            intensity: 1.0,
            bob: BobSettings::default(),
            breathing: BreathingSettings::default(),
            turn_sway: TurnSwaySettings::default(),
            landing: LandingSettings::default(),
            shake: ShakeSettings::default(),
            hit: HitSettings::default(),
            fear: FearSettings::default(),
        }
    }
}

/// Head bob while walking: up and down once per step, side to side once per two steps.
/// Follows the speed, so crouching bobs slower and less; fades in and out instead of stopping.
#[derive(Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BobSettings {
    pub enabled: bool,
    /// Steps per second at walking speed.
    pub step_rate: f32,
    /// Up and down per step (m).
    pub vertical: f32,
    /// Side to side (m).
    pub side: f32,
    /// Nodding per step (radians).
    pub pitch: f32,
    /// Sideways tilt with each step (radians). Rolling is the strongest trigger for motion
    /// sickness: keep it small.
    pub roll: f32,
    /// How quickly the bob fades in when starting and out when stopping (higher = faster).
    pub fade: f32,
}

impl Default for BobSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            step_rate: 1.8,
            vertical: 0.025,
            side: 0.015,
            pitch: 0.004,
            roll: 0.0,
            fade: 6.0,
        }
    }
}

/// Slow breathing while standing; fades out while walking. Fear makes it faster.
#[derive(Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BreathingSettings {
    pub enabled: bool,
    /// Breaths per minute when calm.
    pub rate: f32,
    /// Breaths per minute at full fear.
    pub fear_rate: f32,
    /// Rise and fall (m).
    pub vertical: f32,
    /// Nodding (radians).
    pub pitch: f32,
}

impl Default for BreathingSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            rate: 14.0,
            fear_rate: 32.0,
            vertical: 0.004,
            pitch: 0.003,
        }
    }
}

/// Fast turns tilt the camera slightly into the turn; it springs back when the turn stops.
/// The view direction itself always follows the mouse directly.
#[derive(Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TurnSwaySettings {
    pub enabled: bool,
    /// Tilt per turn speed (radians of roll per radian per second of turning).
    pub roll_per_turn_speed: f32,
    /// Largest tilt (radians).
    pub max_roll: f32,
    /// Spring stiffness (higher = follows faster).
    pub stiffness: f32,
    /// Spring damping (lower = springs back with more overshoot).
    pub damping: f32,
}

impl Default for TurnSwaySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            roll_per_turn_speed: 0.008,
            max_roll: 0.03,
            stiffness: 80.0,
            damping: 12.0,
        }
    }
}

/// The camera dips after a jump or fall and springs back; deeper the harder the landing.
#[derive(Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LandingSettings {
    pub enabled: bool,
    /// Falling speeds below this (m/s) cause no dip.
    pub min_speed: f32,
    /// Dip per falling speed above the minimum (m per m/s, roughly).
    pub dip_per_speed: f32,
    /// Deepest dip (m).
    pub max_dip: f32,
    /// Nodding down per metre of dip (radians per m).
    pub pitch_per_dip: f32,
    /// Spring stiffness (higher = faster dip and recovery).
    pub stiffness: f32,
    /// Spring damping (lower = bouncier).
    pub damping: f32,
}

impl Default for LandingSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            min_speed: 1.0,
            dip_per_speed: 0.03,
            max_dip: 0.15,
            pitch_per_dip: 0.4,
            stiffness: 120.0,
            damping: 14.0,
        }
    }
}

/// General shake driven by a trauma value (0..1) that events raise and that decays on its own.
/// The shake grows with trauma squared, so small amounts stay subtle.
#[derive(Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShakeSettings {
    pub enabled: bool,
    /// Trauma lost per second.
    pub decay: f32,
    /// Shake speed (higher = faster, more nervous).
    pub frequency: f32,
    /// Largest nod and turn at full trauma (radians).
    pub max_angle: f32,
    /// Largest tilt at full trauma (radians).
    pub max_roll: f32,
    /// Largest shift at full trauma (m).
    pub max_offset: f32,
}

impl Default for ShakeSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            decay: 1.2,
            frequency: 12.0,
            max_angle: 0.04,
            max_roll: 0.05,
            max_offset: 0.03,
        }
    }
}

/// A hit jolts the head away from where it came from, springs back and adds trauma.
#[derive(Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HitSettings {
    pub enabled: bool,
    /// Jolt speed of a hit of strength 1 (radians per second).
    pub kick: f32,
    /// Hits from the side tilt the head (roll) by this share of the jolt; 0 = no tilt.
    pub roll_share: f32,
    /// Trauma a hit of strength 1 adds (see shake).
    pub trauma: f32,
    /// Spring stiffness (higher = shorter jolt).
    pub stiffness: f32,
    /// Spring damping (lower = more wobble).
    pub damping: f32,
}

impl Default for HitSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            kick: 1.5,
            roll_share: 0.6,
            trauma: 0.4,
            stiffness: 150.0,
            damping: 14.0,
        }
    }
}

/// Fine, fast trembling that follows the fear level (0..1). Never tilts (no roll).
#[derive(Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FearSettings {
    pub enabled: bool,
    /// Trembling speed (higher = faster).
    pub frequency: f32,
    /// Largest nod and turn at full fear (radians).
    pub max_angle: f32,
    /// Largest shift at full fear (m).
    pub max_offset: f32,
    /// Fear levels below this don't tremble; above it the tremor grows to full at fear 1.
    pub threshold: f32,
}

impl Default for FearSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            frequency: 18.0,
            max_angle: 0.006,
            max_offset: 0.002,
            threshold: 0.2,
        }
    }
}

impl CameraMotionSettings {
    /// The settings file text for these values (dev tools save it).
    #[cfg(any(feature = "dev", test))]
    pub fn to_file_text(&self) -> Result<String, ron::Error> {
        let body = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?;
        Ok(format!(
            "// Camera motion (src/player/camera_motion/settings.rs; units: metres, seconds, radians).\n\
             // Saved from the movement and view panel (F11).\n{body}\n"
        ))
    }
}

#[derive(Resource)]
struct SettingsFile(Handle<CameraMotionSettings>);

fn load_settings(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile(asset_server.load(SETTINGS_FILE)));
}

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<CameraMotionSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<CameraMotionSettings>>,
    mut settings: ResMut<CameraMotionSettings>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        settings.set_if_neq(loaded.clone());
        info!("{SETTINGS_FILE}: camera motion settings loaded");
    }
}

#[derive(Default, TypePath)]
struct CameraMotionSettingsLoader;

#[derive(Debug, Error)]
enum CameraMotionSettingsLoaderError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid camera motion settings file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for CameraMotionSettingsLoader {
    type Asset = CameraMotionSettings;
    type Settings = ();
    type Error = CameraMotionSettingsLoaderError;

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
        &["camera_motion.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        let settings: CameraMotionSettings = ron::from_str("()").unwrap();
        assert_eq!(settings, CameraMotionSettings::default());
    }

    #[test]
    fn saved_text_loads_back() {
        let mut settings = CameraMotionSettings {
            intensity: 0.5,
            ..Default::default()
        };
        settings.bob.vertical = 0.05;
        settings.fear.enabled = false;
        let text = settings.to_file_text().unwrap();
        let loaded: CameraMotionSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn shipped_file_is_valid() {
        let text = include_str!("../../../assets/settings/camera_motion.ron");
        let loaded: CameraMotionSettings = ron::from_str(text).unwrap();
        assert_eq!(loaded, CameraMotionSettings::default());
    }
}
