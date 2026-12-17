//! View settings (start view, shoulder and iso camera), loaded from `assets/settings/view.ron`.
//!
//! Flow like the movement settings: the file is loaded as an asset and copied into the
//! resources whenever it is loaded or modified (hot reload in dev builds). The start view only
//! applies when the file is first loaded; later changes don't switch the running view. The
//! movement and view panel (F11) edits the resources and saves them back.

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::view::{DEFAULT_VIEW_MODE, IsoCameraSettings, ShoulderCameraSettings, ViewMode};

const SETTINGS_FILE: &str = "settings/view.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<ViewSettings>()
        .init_asset_loader::<ViewSettingsLoader>()
        .init_resource::<StartView>()
        .add_systems(Startup, load_settings)
        .add_systems(Update, copy_settings_from_file);
}

/// The view the game starts in.
#[derive(Resource, Reflect, Debug, Clone, Copy, PartialEq, Eq)]
#[reflect(Resource)]
pub struct StartView(pub ViewMode);

impl Default for StartView {
    fn default() -> Self {
        Self(DEFAULT_VIEW_MODE)
    }
}

/// Contents of `view.ron`.
#[derive(Asset, TypePath, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ViewSettings {
    pub start_view: ViewMode,
    pub shoulder: ShoulderCameraSettings,
    pub iso: IsoCameraSettings,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            start_view: DEFAULT_VIEW_MODE,
            shoulder: ShoulderCameraSettings::default(),
            iso: IsoCameraSettings::default(),
        }
    }
}

impl ViewSettings {
    /// The settings file text for these values (dev tools save it).
    #[cfg(any(feature = "dev", test))]
    pub fn to_file_text(&self) -> Result<String, ron::Error> {
        let body = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?;
        Ok(format!(
            "// View settings (src/player/view.rs, src/player/view_settings.rs; radians, metres).\n\
             // Saved from the movement and view panel (F11).\n{body}\n"
        ))
    }
}

#[derive(Resource)]
struct SettingsFile(Handle<ViewSettings>);

fn load_settings(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile(asset_server.load(SETTINGS_FILE)));
}

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<ViewSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<ViewSettings>>,
    mut start_view: ResMut<StartView>,
    mut mode: ResMut<ViewMode>,
    mut shoulder: ResMut<ShoulderCameraSettings>,
    mut iso: ResMut<IsoCameraSettings>,
    mut applied_once: Local<bool>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    let Some(loaded) = files.get(&file.0) else {
        return;
    };
    start_view.set_if_neq(StartView(loaded.start_view));
    shoulder.set_if_neq(loaded.shoulder.clone());
    iso.set_if_neq(loaded.iso.clone());
    if !*applied_once {
        *applied_once = true;
        mode.set_if_neq(loaded.start_view);
    }
    info!("{SETTINGS_FILE}: view settings loaded");
}

#[derive(Default, TypePath)]
struct ViewSettingsLoader;

#[derive(Debug, Error)]
enum ViewSettingsLoaderError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid view settings file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for ViewSettingsLoader {
    type Asset = ViewSettings;
    type Settings = ();
    type Error = ViewSettingsLoaderError;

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
        &["view.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        let settings: ViewSettings = ron::from_str("()").unwrap();
        assert_eq!(settings, ViewSettings::default());
    }

    #[test]
    fn saved_text_loads_back() {
        let mut settings = ViewSettings {
            start_view: ViewMode::Isometric,
            ..Default::default()
        };
        settings.iso.distance = 9.0;
        let text = settings.to_file_text().unwrap();
        let loaded: ViewSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn shipped_file_is_valid() {
        let text = include_str!("../../assets/settings/view.ron");
        let loaded: ViewSettings = ron::from_str(text).unwrap();
        assert_eq!(loaded, ViewSettings::default());
    }
}
