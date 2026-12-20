//! Spring bone values, loaded from `assets/settings/springs.ron`.
//!
//! Flow like the other settings: the file is loaded as an asset and copied into the
//! [`SpringSettings`] resource whenever it is loaded or modified (hot reload in dev builds). The
//! rendering panel (F12 → Wind and springs) edits them at runtime; its Save button writes them
//! back to the file.

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const SETTINGS_FILE: &str = "settings/springs.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<SpringSettings>()
        .init_asset_loader::<SpringSettingsLoader>()
        .init_resource::<SpringSettings>()
        .add_systems(Startup, load_settings)
        .add_systems(Update, copy_settings_from_file);
}

/// How spring bones (`spring` from upstruct) behave in the game.
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct SpringSettings {
    /// Springs swing at all. Off = every spring bone stays in its animated pose.
    pub enabled: bool,
    /// How hard the wind pushes springs: m/s² per m/s of wind. 0 = the wind leaves them alone.
    pub wind_response: f32,
    /// Springs farther than this from every camera rest in their animated pose (metres).
    pub max_distance: f32,
}

impl Default for SpringSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            wind_response: 1.5,
            max_distance: 25.0,
        }
    }
}

impl SpringSettings {
    /// The settings file text for these values (dev tools save it).
    #[cfg(any(feature = "dev", test))]
    pub fn to_file_text(&self) -> Result<String, ron::Error> {
        let body = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?;
        Ok(format!(
            "// Spring bones (src/springs/settings.rs). Saved from the rendering panel (F12 → Wind and springs).\n{body}\n"
        ))
    }
}

#[derive(Resource)]
struct SettingsFile(Handle<SpringSettings>);

fn load_settings(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile(asset_server.load(SETTINGS_FILE)));
}

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<SpringSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<SpringSettings>>,
    mut settings: ResMut<SpringSettings>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        settings.set_if_neq(loaded.clone());
        info!("{SETTINGS_FILE}: springs loaded");
    }
}

#[derive(Default, TypePath)]
struct SpringSettingsLoader;

#[derive(Debug, Error)]
enum SpringSettingsLoaderError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid spring settings file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for SpringSettingsLoader {
    type Asset = SpringSettings;
    type Settings = ();
    type Error = SpringSettingsLoaderError;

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
        &["springs.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_text_loads_back() {
        let settings = SpringSettings {
            wind_response: 0.5,
            ..default()
        };
        let text = settings.to_file_text().unwrap();
        let loaded: SpringSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn shipped_file_is_valid() {
        let text = include_str!("../../assets/settings/springs.ron");
        let loaded: SpringSettings = ron::from_str(text).unwrap();
        assert_eq!(loaded, SpringSettings::default());
    }
}
