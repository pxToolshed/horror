//! NPC tuning values (distances, speeds, how thrown props are noticed and dodged), loaded from
//! `assets/settings/ai.ron`.
//!
//! Flow like the movement settings: the file is loaded as an asset and copied into the
//! [`AiSettings`] resource whenever it is loaded or modified (hot reload in dev builds).
//! Systems only read the resource, so the AI panel (F5) can override values at runtime; its
//! Save button writes them back to the file. Whenever the resource changes, the speeds are
//! written into the NPCs' Tnua config.

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use bevy_tnua::builtins::{TnuaBuiltinDashConfig, TnuaBuiltinWalkConfig};
use bevy_tnua::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{FLOAT_HEIGHT, Npc, NpcScheme, NpcSchemeConfig};

const SETTINGS_FILE: &str = "settings/ai.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<AiSettings>()
        .init_asset_loader::<AiSettingsLoader>()
        .init_resource::<AiSettings>()
        .add_systems(Startup, load_settings)
        .add_systems(
            Update,
            (copy_settings_from_file, apply_to_controllers).chain(),
        );
}

/// How the NPCs behave. Units: metres, seconds, radians.
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct AiSettings {
    /// The stalker comes closer while the player is farther away than this (m).
    pub max_distance: f32,
    /// The stalker backs away while the player is closer than this (m). Between the two
    /// distances it stands and watches.
    pub min_distance: f32,
    /// How strongly being outside the distance band pushes towards approaching or backing
    /// away: score per metre. With [`consistency_bonus`](Self::consistency_bonus) this sets how
    /// far past a distance the stalker has to be before it changes its mind.
    pub distance_weight: f32,
    /// Bonus score for the behaviour that is already running, so the stalker does not flicker
    /// between two behaviours at a boundary.
    pub consistency_bonus: f32,
    /// Walking speed when approaching (m/s).
    pub walk_speed: f32,
    /// Speed when backing away (m/s).
    pub retreat_speed: f32,
    /// How fast the speed changes (m/s²).
    pub acceleration: f32,
    /// How fast the stalker turns to face the player (rad/s).
    pub turn_speed: f32,
    /// A prop counts as a threat only when it flies at least this fast (m/s).
    pub threat_min_speed: f32,
    /// A prop counts as a threat only when its flight path would pass the stalker's body
    /// centre closer than this (m).
    pub threat_miss_distance: f32,
    /// A prop counts as a threat only when it would arrive within this time (s).
    pub threat_horizon: f32,
    /// Half the opening angle of the cone in which the stalker notices flying props (rad);
    /// throws from outside it (e.g. from behind) are not noticed.
    pub vision_half_angle: f32,
    /// Time between noticing a threat and starting to dodge (s).
    pub reaction_time: f32,
    /// Length of a dodge step to the side (m).
    pub dodge_distance: f32,
    /// Speed of a dodge step (m/s).
    pub dodge_speed: f32,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            max_distance: 7.0,
            min_distance: 5.0,
            distance_weight: 4.0,
            consistency_bonus: 1.0,
            walk_speed: 2.0,
            retreat_speed: 1.6,
            acceleration: 20.0,
            turn_speed: 6.0,
            threat_min_speed: 4.0,
            threat_miss_distance: 1.0,
            threat_horizon: 1.5,
            vision_half_angle: 1.05,
            reaction_time: 0.2,
            dodge_distance: 1.5,
            dodge_speed: 7.0,
        }
    }
}

impl AiSettings {
    /// The Tnua config for these values.
    pub(super) fn controller_config(&self) -> NpcSchemeConfig {
        NpcSchemeConfig {
            basis: TnuaBuiltinWalkConfig {
                speed: self.walk_speed,
                float_height: FLOAT_HEIGHT,
                acceleration: self.acceleration,
                turning_angvel: self.turn_speed,
                ..Default::default()
            },
            dodge: TnuaBuiltinDashConfig {
                speed: self.dodge_speed,
                // After the step the stalker slows down to walking again.
                brake_to_speed: self.walk_speed,
                ..Default::default()
            },
        }
    }

    /// Share of the walking speed when backing away.
    pub(super) fn retreat_factor(&self) -> f32 {
        if self.walk_speed > 0.0 {
            self.retreat_speed / self.walk_speed
        } else {
            0.0
        }
    }

    /// The settings file text for these values (dev tools save it).
    #[cfg(any(feature = "dev", test))]
    pub fn to_file_text(&self) -> Result<String, ron::Error> {
        let body = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?;
        Ok(format!(
            "// NPC behaviour (src/npc/settings.rs; units: metres, seconds, radians).\n\
             // Saved from the AI panel (F5).\n{body}\n"
        ))
    }
}

#[derive(Resource)]
struct SettingsFile(Handle<AiSettings>);

fn load_settings(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile(asset_server.load(SETTINGS_FILE)));
}

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<AiSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<AiSettings>>,
    mut settings: ResMut<AiSettings>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        settings.set_if_neq(loaded.clone());
        info!("{SETTINGS_FILE}: AI settings loaded");
    }
}

/// Writes the settings into the NPCs' Tnua config whenever the settings change or an NPC
/// appears. All NPCs share one config asset.
fn apply_to_controllers(
    settings: Res<AiSettings>,
    npcs: Query<Ref<TnuaConfig<NpcScheme>>, With<Npc>>,
    mut configs: ResMut<Assets<NpcSchemeConfig>>,
) {
    let added = npcs.iter().any(|config| config.is_added());
    if !settings.is_changed() && !added {
        return;
    }
    for config in &npcs {
        if let Some(mut asset) = configs.get_mut(&config.0) {
            *asset = settings.controller_config();
        }
    }
}

#[derive(Default, TypePath)]
struct AiSettingsLoader;

#[derive(Debug, Error)]
enum AiSettingsLoaderError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid AI settings file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for AiSettingsLoader {
    type Asset = AiSettings;
    type Settings = ();
    type Error = AiSettingsLoaderError;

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
        &["ai.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_text_loads_back() {
        let settings = AiSettings {
            max_distance: 9.0,
            ..Default::default()
        };
        let text = settings.to_file_text().unwrap();
        let loaded: AiSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn shipped_file_is_valid() {
        let text = include_str!("../../assets/settings/ai.ron");
        let loaded: AiSettings = ron::from_str(text).unwrap();
        assert_eq!(loaded, AiSettings::default());
    }
}
