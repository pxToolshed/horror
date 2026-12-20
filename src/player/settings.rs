//! Movement tuning values (speeds, acceleration, jump, mouse sensitivity), loaded from
//! `assets/settings/movement.ron`.
//!
//! Speeding up and slowing down follow `acceleration` and `deceleration` (`movement` ramps the
//! target velocity it gives Tnua); Tnua itself gets a high acceleration, so it follows that ramp
//! closely.
//!
//! Flow like the render settings: the file is loaded as an asset and copied into the
//! [`MovementSettings`] resource whenever it is loaded or modified (hot reload in dev builds).
//! Systems only read the resource, so the movement and view panel (F11) can override values at
//! runtime; its Save button writes them back to the file. Whenever the resource changes, the
//! values are written into the player's Tnua config asset.

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use bevy_tnua::builtins::{TnuaBuiltinCrouchConfig, TnuaBuiltinJumpConfig, TnuaBuiltinWalkConfig};
use bevy_tnua::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{CROUCH_OFFSET, ControlScheme, ControlSchemeConfig, FLOAT_HEIGHT, Player};

const SETTINGS_FILE: &str = "settings/movement.ron";
/// Acceleration Tnua may use on the ground (m/s²). Much higher than `acceleration` and
/// `deceleration`, so Tnua follows the ramp `movement` feeds it.
const TRACKING_ACCELERATION: f32 = 60.0;

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<MovementSettings>()
        .init_asset_loader::<MovementSettingsLoader>()
        .init_resource::<MovementSettings>()
        .add_systems(Startup, load_settings)
        .add_systems(
            Update,
            (copy_settings_from_file, apply_to_controller).chain(),
        );
}

/// How the player moves. Units: metres, seconds, radians.
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct MovementSettings {
    /// Walking speed forwards (m/s). Diagonals lie on an ellipse through the forward, sideways
    /// and backward speeds, so two keys are never faster than one.
    pub walk_speed: f32,
    /// Walking speed backwards (m/s).
    pub backward_speed: f32,
    /// Walking speed sideways (m/s).
    pub strafe_speed: f32,
    /// Speed while crouching (m/s), forwards; the other directions shrink by the same share.
    pub crouch_speed: f32,
    /// How fast the speed builds up on the ground (m/s²).
    pub acceleration: f32,
    /// How fast the speed drops on the ground when slowing down, stopping or turning back
    /// (m/s²).
    pub deceleration: f32,
    /// How fast the speed changes in the air (m/s²), i.e. steering while jumping or falling.
    pub air_acceleration: f32,
    /// Space jumps. Never while crouching.
    pub jump_enabled: bool,
    /// Jump height (m) when the key is held; releasing it early gives a lower jump.
    pub jump_height: f32,
    /// Mouse look (radians per pixel).
    pub mouse_sensitivity: f32,
}

impl Default for MovementSettings {
    fn default() -> Self {
        let walk = TnuaBuiltinWalkConfig::default();
        Self {
            walk_speed: 1.6,
            backward_speed: 1.2,
            strafe_speed: 1.28,
            crouch_speed: 1.2,
            acceleration: 8.0,
            deceleration: 11.0,
            air_acceleration: walk.air_acceleration,
            jump_enabled: false,
            jump_height: 0.5,
            mouse_sensitivity: 0.002,
        }
    }
}

impl MovementSettings {
    /// Share of the walking speed while crouching.
    pub(super) fn crouch_factor(&self) -> f32 {
        if self.walk_speed > 0.0 {
            self.crouch_speed / self.walk_speed
        } else {
            0.0
        }
    }

    /// Walking speed (m/s) for a direction relative to the view: x right, y forward. On the
    /// ellipse through the forward or backward speed and the sideways speed; zero for no
    /// direction.
    pub(super) fn speed_towards(&self, direction: Vec2) -> f32 {
        let Some(direction) = direction.try_normalize() else {
            return 0.0;
        };
        let along = if direction.y >= 0.0 {
            self.walk_speed
        } else {
            self.backward_speed
        };
        let (sideways, along) = (self.strafe_speed.max(0.0), along.max(0.0));
        if sideways == 0.0 || along == 0.0 {
            return 0.0;
        }
        let x = direction.x / sideways;
        let y = direction.y / along;
        1.0 / (x * x + y * y).sqrt()
    }

    /// The Tnua config for these values.
    fn controller_config(&self) -> ControlSchemeConfig {
        ControlSchemeConfig {
            basis: TnuaBuiltinWalkConfig {
                speed: self.walk_speed,
                float_height: FLOAT_HEIGHT,
                acceleration: TRACKING_ACCELERATION,
                air_acceleration: self.air_acceleration,
                ..Default::default()
            },
            crouch: TnuaBuiltinCrouchConfig {
                float_offset: CROUCH_OFFSET,
                ..Default::default()
            },
            jump: TnuaBuiltinJumpConfig {
                height: self.jump_height,
                ..Default::default()
            },
        }
    }

    /// The settings file text for these values (dev tools save it).
    #[cfg(any(feature = "dev", test))]
    pub fn to_file_text(&self) -> Result<String, ron::Error> {
        let body = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?;
        Ok(format!(
            "// Player movement (src/player/settings.rs; units: metres, seconds, radians).\n\
             // Saved from the movement and view panel (F11).\n{body}\n"
        ))
    }
}

/// Initial Tnua config of the player; [`apply_to_controller`] keeps it in sync.
pub(super) fn initial_controller_config() -> ControlSchemeConfig {
    MovementSettings::default().controller_config()
}

#[derive(Resource)]
struct SettingsFile(Handle<MovementSettings>);

fn load_settings(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile(asset_server.load(SETTINGS_FILE)));
}

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<MovementSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<MovementSettings>>,
    mut settings: ResMut<MovementSettings>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        settings.set_if_neq(loaded.clone());
        info!("{SETTINGS_FILE}: movement settings loaded");
    }
}

/// Writes the settings into the player's Tnua config whenever either of them is new.
fn apply_to_controller(
    settings: Res<MovementSettings>,
    player: Single<Ref<TnuaConfig<ControlScheme>>, With<Player>>,
    mut configs: ResMut<Assets<ControlSchemeConfig>>,
) {
    if !settings.is_changed() && !player.is_added() {
        return;
    }
    if let Some(mut config) = configs.get_mut(&player.0) {
        *config = settings.controller_config();
    }
}

#[derive(Default, TypePath)]
struct MovementSettingsLoader;

#[derive(Debug, Error)]
enum MovementSettingsLoaderError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid movement settings file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for MovementSettingsLoader {
    type Asset = MovementSettings;
    type Settings = ();
    type Error = MovementSettingsLoaderError;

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
        &["movement.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        let settings: MovementSettings = ron::from_str("()").unwrap();
        assert_eq!(settings, MovementSettings::default());
    }

    #[test]
    fn saved_text_loads_back() {
        let settings = MovementSettings {
            walk_speed: 3.0,
            jump_enabled: true,
            ..Default::default()
        };
        let text = settings.to_file_text().unwrap();
        let loaded: MovementSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn shipped_file_is_valid() {
        let text = include_str!("../../assets/settings/movement.ron");
        let loaded: MovementSettings = ron::from_str(text).unwrap();
        assert_eq!(loaded, MovementSettings::default());
    }

    #[test]
    fn speeds_lie_on_an_ellipse() {
        let settings = MovementSettings::default();
        let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert!(close(settings.speed_towards(Vec2::Y), settings.walk_speed));
        assert!(close(
            settings.speed_towards(-Vec2::Y),
            settings.backward_speed
        ));
        assert!(close(
            settings.speed_towards(Vec2::X),
            settings.strafe_speed
        ));
        assert!(close(
            settings.speed_towards(-Vec2::X),
            settings.strafe_speed
        ));
        // A diagonal lies between its two neighbours.
        let diagonal = settings.speed_towards(Vec2::ONE);
        assert!(diagonal < settings.walk_speed && diagonal > settings.strafe_speed);
        assert_eq!(settings.speed_towards(Vec2::ZERO), 0.0);
    }

    #[test]
    fn crouch_factor_without_walk_speed_is_zero() {
        let settings = MovementSettings {
            walk_speed: 0.0,
            ..Default::default()
        };
        assert_eq!(settings.crouch_factor(), 0.0);
    }
}
