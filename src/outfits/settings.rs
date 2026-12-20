//! Named sets of garments, loaded from `assets/settings/outfits.ron`.
//!
//! Flow like the other settings: the file is loaded as an asset and copied into the
//! [`OutfitSettings`] resource whenever it is loaded or modified (hot reload in dev builds).
//! The movement and view panel (F11 → Outfit) edits the presets at runtime; its Save button
//! writes them back to the file.

use std::collections::BTreeMap;

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const SETTINGS_FILE: &str = "settings/outfits.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<OutfitSettings>()
        .init_asset_loader::<OutfitSettingsLoader>()
        .init_resource::<OutfitSettings>()
        .add_systems(Startup, load_settings)
        .add_systems(Update, copy_settings_from_file);
}

/// Sets of garments a character can put on in one go (`WearPreset`).
#[derive(Asset, Resource, Reflect, Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct OutfitSettings {
    /// Preset name -> (slot -> variant). The names are those of upstruct's `slot` and
    /// `variant` keys; `""` takes the slot's garment off. Slots a preset does not name stay as
    /// they are.
    pub presets: BTreeMap<String, BTreeMap<String, String>>,
}

impl OutfitSettings {
    /// The settings file text for these values (dev tools save it).
    #[cfg(any(feature = "dev", test))]
    pub fn to_file_text(&self) -> Result<String, ron::Error> {
        let body = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?;
        Ok(format!(
            "// Sets of garments (src/outfits/settings.rs): preset -> slot -> variant, \"\" = none.\n\
             // Saved from the movement and view panel (F11 → Outfit).\n{body}\n"
        ))
    }
}

#[derive(Resource)]
struct SettingsFile(Handle<OutfitSettings>);

fn load_settings(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile(asset_server.load(SETTINGS_FILE)));
}

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<OutfitSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<OutfitSettings>>,
    mut settings: ResMut<OutfitSettings>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        settings.set_if_neq(loaded.clone());
        info!("{SETTINGS_FILE}: outfit presets loaded");
    }
}

#[derive(Default, TypePath)]
struct OutfitSettingsLoader;

#[derive(Debug, Error)]
enum OutfitSettingsLoaderError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid outfit settings file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for OutfitSettingsLoader {
    type Asset = OutfitSettings;
    type Settings = ();
    type Error = OutfitSettingsLoaderError;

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
        &["outfits.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_text_loads_back() {
        let settings = OutfitSettings {
            presets: BTreeMap::from([(
                "sleep".to_owned(),
                BTreeMap::from([("top".to_owned(), "pajama_shirt".to_owned())]),
            )]),
        };
        let text = settings.to_file_text().unwrap();
        let loaded: OutfitSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn shipped_file_is_valid() {
        let text = include_str!("../../assets/settings/outfits.ron");
        let loaded: OutfitSettings = ron::from_str(text).unwrap();
        assert!(loaded.presets.contains_key("sleep"));
        assert!(loaded.presets.contains_key("station"));
    }
}
