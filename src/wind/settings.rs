//! Wind values, loaded from `assets/settings/wind.ron`.
//!
//! Flow like the other settings: the file is loaded as an asset and copied into the
//! [`WindSettings`] resource whenever it is loaded or modified (hot reload in dev builds). The
//! rendering panel (F12 → Wind and springs) edits them at runtime; its Save button writes them
//! back to the file.

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const SETTINGS_FILE: &str = "settings/wind.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<WindSettings>()
        .init_asset_loader::<WindSettingsLoader>()
        .init_resource::<WindSettings>()
        .add_systems(Startup, load_settings)
        .add_systems(Update, copy_settings_from_file);
}

/// The wind of the level and how cloth and flags move in it.
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct WindSettings {
    /// The wind where no zone (`zone_wind`) says otherwise and the level has no `level_wind`,
    /// in m/s (x, y, z; y is up).
    /// 1 = barely felt, 3 = a breeze, 8 = strong wind.
    pub velocity: [f32; 3],
    /// How unsteady the wind is: 0 = perfectly steady, 1 = wanders by about ±40 %.
    pub turbulence: f32,
    /// Random gusts that swell the wind now and then.
    pub gusts: GustSettings,
    /// How far cloth and flags move.
    pub cloth: ClothSettings,
    /// How plants (`wind: plant`, e.g. scattered grass and reeds) bend.
    pub plants: PlantSettings,
}

impl Default for WindSettings {
    fn default() -> Self {
        Self {
            velocity: [1.5, 0.0, 0.5],
            turbulence: 0.4,
            gusts: GustSettings::default(),
            cloth: ClothSettings::default(),
            plants: PlantSettings::default(),
        }
    }
}

/// Random gusts. They scale the wind, so still air (a zone with `zone_wind: [0, 0, 0]`) stays
/// still; gameplay gusts (`WindGust`) are separate.
#[derive(Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GustSettings {
    /// Pause between two gusts in seconds: a random value between the two.
    pub every: [f32; 2],
    /// Extra wind at the gust's peak, as a share of the wind (1 = twice the wind). 0 = no gusts.
    pub strength: f32,
    /// How long one gust takes to swell and fade (seconds).
    pub duration: f32,
}

impl Default for GustSettings {
    fn default() -> Self {
        Self {
            every: [6.0, 20.0],
            strength: 1.0,
            duration: 3.0,
        }
    }
}

/// How meshes with the `wind` key move (vertex shader, `src/wind/cloth.rs`).
#[derive(Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClothSettings {
    /// `cloth`: metres the free edge moves per m/s of wind (before `wind_strength`).
    pub cloth_amplitude: f32,
    /// `cloth`: how often the cloth sways back and forth (Hz).
    pub cloth_sway: f32,
    /// `cloth`: small, quick flutter on top of the billow, as a share of it.
    pub cloth_flutter: f32,
    /// `flag`: metres the free edge moves per m/s of wind (before `wind_strength`).
    pub flag_amplitude: f32,
    /// `flag`: distance between two wave crests (metres).
    pub flag_wave_length: f32,
    /// `flag`: how fast the waves run from the pole to the free edge, per m/s of wind (m/s).
    pub flag_wave_speed: f32,
}

impl Default for ClothSettings {
    fn default() -> Self {
        Self {
            cloth_amplitude: 0.04,
            cloth_sway: 0.35,
            cloth_flutter: 0.15,
            flag_amplitude: 0.05,
            flag_wave_length: 0.8,
            flag_wave_speed: 0.6,
        }
    }
}

/// How meshes with `wind: plant` bend (vertex shader, `src/wind/plants.rs`). Zones don't
/// reach plants: they bend in the level's wind with its gusts and turbulence.
#[derive(Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlantSettings {
    /// How far the tip leans per m/s of wind, as a share of the plant's height (before
    /// `wind_strength`). 0.05 = a 1 m reed leans 15 cm in a 3 m/s breeze.
    pub bend: f32,
    /// The most the tip leans, as a share of the plant's height, however strong the wind.
    pub max_bend: f32,
    /// Distance between two waves running across the field with the wind (metres).
    pub wave_length: f32,
    /// How fast the waves run, per m/s of wind (m/s).
    pub wave_speed: f32,
    /// How much the waves add to the lean, as a share of it (0 = a steady lean).
    pub wave_strength: f32,
    /// Small, quick shiver of each plant on top, as a share of the lean.
    pub flutter: f32,
}

impl Default for PlantSettings {
    fn default() -> Self {
        Self {
            bend: 0.05,
            max_bend: 0.5,
            wave_length: 6.0,
            wave_speed: 1.0,
            wave_strength: 0.6,
            flutter: 0.1,
        }
    }
}

impl WindSettings {
    /// The settings file text for these values (dev tools save it).
    #[cfg(any(feature = "dev", test))]
    pub fn to_file_text(&self) -> Result<String, ron::Error> {
        let body = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?;
        Ok(format!(
            "// Wind (src/wind/settings.rs). Saved from the rendering panel (F12 → Wind and springs).\n{body}\n"
        ))
    }
}

#[derive(Resource)]
struct SettingsFile(Handle<WindSettings>);

fn load_settings(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile(asset_server.load(SETTINGS_FILE)));
}

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<WindSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<WindSettings>>,
    mut settings: ResMut<WindSettings>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        settings.set_if_neq(loaded.clone());
        info!("{SETTINGS_FILE}: wind loaded");
    }
}

#[derive(Default, TypePath)]
struct WindSettingsLoader;

#[derive(Debug, Error)]
enum WindSettingsLoaderError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid wind settings file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for WindSettingsLoader {
    type Asset = WindSettings;
    type Settings = ();
    type Error = WindSettingsLoaderError;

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
        &["wind.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_text_loads_back() {
        let settings = WindSettings {
            velocity: [3.0, 0.0, -1.0],
            ..default()
        };
        let text = settings.to_file_text().unwrap();
        let loaded: WindSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn shipped_file_is_valid() {
        let text = include_str!("../../assets/settings/wind.ron");
        let loaded: WindSettings = ron::from_str(text).unwrap();
        assert_eq!(loaded, WindSettings::default());
    }
}
