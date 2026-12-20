//! Walk animation values, loaded from `assets/settings/locomotion.ron`: per walk clip the speed
//! it was made for and when its feet land, and how Idle and the directions blend.
//!
//! Flow like the movement settings: the file is loaded as an asset and copied into the
//! [`LocomotionSettings`] resource whenever it is loaded or modified (hot reload in dev builds).
//! The movement and view panel (F11) edits the resource and saves it back.
//!
//! The clip values belong to the clips, not to the movement: they stay when the walking speed
//! is tuned. Until UpStruct exports them with the clips (pxToolshed/upstruct#123) they are kept
//! here by hand.

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const SETTINGS_FILE: &str = "settings/locomotion.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<LocomotionSettings>()
        .init_asset_loader::<LocomotionSettingsLoader>()
        .init_resource::<LocomotionSettings>()
        .add_systems(Startup, load_settings)
        .add_systems(Update, copy_settings_from_file);
}

/// How the walk clips are played. Units: metres, seconds; phases are shares of a walk cycle
/// (0..1, two steps).
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct LocomotionSettings {
    /// Horizontal speed (m/s) from which walking starts to blend in over Idle.
    pub walk_blend_start: f32,
    /// Horizontal speed (m/s) at which walking has replaced Idle completely. Between the two the
    /// legs move slowly while Idle still shows, so slow movement does not look like slow motion.
    pub walk_blend_full: f32,
    /// Time (s) a blend between Idle and walking, or between directions, takes.
    pub blend_time: f32,
    /// How much a diagonal favours the forward or backward clip over the sideways one: 1 blends
    /// evenly (half each at 45°), 1.5 gives about 62 % forward at 45°, 2 about 70 %; higher
    /// favours it more.
    /// Straight sideways always plays the sideways clip.
    pub straight_preference: f32,
    /// Length of a walk cycle (s) while there are no clips (the placeholder body): drives the
    /// camera bob and the footsteps. The walk clips should be this long.
    pub cycle_duration: f32,
    pub walk_forward: WalkClip,
    pub walk_forward_right: WalkClip,
    pub walk_right: WalkClip,
    pub walk_backward_right: WalkClip,
    pub walk_backward: WalkClip,
    pub walk_backward_left: WalkClip,
    pub walk_left: WalkClip,
    pub walk_forward_left: WalkClip,
    /// The first walk clip (`Walk`), which stands in for `WalkForward` while that is missing.
    pub walk: WalkClip,
}

impl Default for LocomotionSettings {
    fn default() -> Self {
        Self {
            walk_blend_start: 0.15,
            walk_blend_full: 0.6,
            blend_time: 0.15,
            straight_preference: 1.5,
            cycle_duration: 1.0,
            walk_forward: WalkClip::at(1.6),
            walk_forward_right: WalkClip::at(1.41),
            walk_right: WalkClip::at(1.28),
            walk_backward_right: WalkClip::at(1.24),
            walk_backward: WalkClip::at(1.2),
            walk_backward_left: WalkClip::at(1.24),
            walk_left: WalkClip::at(1.28),
            walk_forward_left: WalkClip::at(1.41),
            walk: WalkClip::at(2.5),
        }
    }
}

impl LocomotionSettings {
    /// The values of a walk clip by its name in the glTF file.
    pub(super) fn clip(&self, name: &str) -> Option<&WalkClip> {
        Some(match name {
            "WalkForward" => &self.walk_forward,
            "WalkForwardRight" => &self.walk_forward_right,
            "WalkRight" => &self.walk_right,
            "WalkBackwardRight" => &self.walk_backward_right,
            "WalkBackward" => &self.walk_backward,
            "WalkBackwardLeft" => &self.walk_backward_left,
            "WalkLeft" => &self.walk_left,
            "WalkForwardLeft" => &self.walk_forward_left,
            "Walk" => &self.walk,
            _ => return None,
        })
    }

    /// The settings file text for these values (dev tools save it).
    #[cfg(any(feature = "dev", test))]
    pub fn to_file_text(&self) -> Result<String, ron::Error> {
        let body = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?;
        Ok(format!(
            "// Walk animation (src/player/locomotion/settings.rs; units: metres, seconds;\n\
             // phases are shares of a walk cycle). Saved from the movement and view panel (F11).\n\
             {body}\n"
        ))
    }
}

/// One walk clip: made in place, looping, two steps long.
#[derive(Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WalkClip {
    /// The speed the clip was made for (m/s, `speed` of UpStruct's `accept_motion`). Played at
    /// this speed the feet keep to the ground; the game plays it faster or slower with the real
    /// speed.
    pub speed: f32,
    /// When the left foot lands (heel strike), as a share of the clip (0..1).
    pub left_contact: f32,
    /// When the right foot lands, as a share of the clip (0..1).
    pub right_contact: f32,
}

impl WalkClip {
    fn at(speed: f32) -> Self {
        Self {
            speed,
            ..Default::default()
        }
    }
}

impl Default for WalkClip {
    fn default() -> Self {
        Self {
            speed: 1.6,
            left_contact: 0.0,
            right_contact: 0.5,
        }
    }
}

#[derive(Resource)]
struct SettingsFile(Handle<LocomotionSettings>);

fn load_settings(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile(asset_server.load(SETTINGS_FILE)));
}

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<LocomotionSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<LocomotionSettings>>,
    mut settings: ResMut<LocomotionSettings>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        settings.set_if_neq(loaded.clone());
        info!("{SETTINGS_FILE}: locomotion settings loaded");
    }
}

#[derive(Default, TypePath)]
struct LocomotionSettingsLoader;

#[derive(Debug, Error)]
enum LocomotionSettingsLoaderError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid locomotion settings file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for LocomotionSettingsLoader {
    type Asset = LocomotionSettings;
    type Settings = ();
    type Error = LocomotionSettingsLoaderError;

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
        &["locomotion.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::super::DIRECTIONS;
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        let settings: LocomotionSettings = ron::from_str("()").unwrap();
        assert_eq!(settings, LocomotionSettings::default());
    }

    #[test]
    fn saved_text_loads_back() {
        let mut settings = LocomotionSettings {
            blend_time: 0.3,
            ..Default::default()
        };
        settings.walk_left.right_contact = 0.45;
        let text = settings.to_file_text().unwrap();
        let loaded: LocomotionSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn shipped_file_is_valid() {
        let text = include_str!("../../../assets/settings/locomotion.ron");
        let loaded: LocomotionSettings = ron::from_str(text).unwrap();
        assert_eq!(loaded, LocomotionSettings::default());
    }

    #[test]
    fn every_direction_has_clip_values() {
        let settings = LocomotionSettings::default();
        for (name, _) in DIRECTIONS {
            assert!(settings.clip(name).is_some(), "{name}");
        }
    }
}
