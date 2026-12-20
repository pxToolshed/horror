//! Tuning values for pushing, carrying, dragging and throwing props, loaded from
//! `assets/settings/interaction.ron`.
//!
//! Flow like the movement settings: the file is loaded as an asset and copied into the
//! [`InteractionSettings`] resource whenever it is loaded or modified (hot reload in dev
//! builds). Systems only read the resource, so the movement and view panel (F11) can override
//! values at runtime; its Save button writes them back to the file.

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const SETTINGS_FILE: &str = "settings/interaction.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<InteractionSettings>()
        .init_asset_loader::<InteractionSettingsLoader>()
        .init_resource::<InteractionSettings>()
        .add_systems(Startup, load_settings)
        .add_systems(Update, copy_settings_from_file);
}

/// How the player handles props. Units: metres, seconds, kilograms, newtons.
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct InteractionSettings {
    /// How far from the eyes a prop can be grabbed (m).
    pub reach: f32,
    /// Props up to this mass are carried in front of the camera; heavier ones are dragged at
    /// the point where they were grabbed (kg).
    pub carry_mass_limit: f32,
    /// Distance of a carried prop from the eyes (m).
    pub hold_distance: f32,
    /// How quickly a carried prop follows the hold point: speed per metre of distance (1/s).
    pub carry_stiffness: f32,
    /// Top speed of a carried prop on its way to the hold point (m/s).
    pub carry_max_speed: f32,
    /// Angular damping of a carried prop, so it does not keep spinning in the hand.
    pub carry_angular_damping: f32,
    /// Walking speed while carrying, as a share of the normal speed.
    pub carry_speed_factor: f32,
    /// Spring that pulls a dragged prop's grab point to the hold point (N per metre).
    pub drag_stiffness: f32,
    /// Damping of that spring (N per m/s of the grab point's speed).
    pub drag_damping: f32,
    /// Strongest pull on a dragged prop (N).
    pub drag_max_force: f32,
    /// Strongest upward pull on a dragged prop, as a share of its weight. Below 1 a heavy
    /// prop can be tipped and dragged, but never lifted.
    pub drag_lift: f32,
    /// Walking speed while dragging, as a share of the normal speed.
    pub drag_speed_factor: f32,
    /// A carried prop is let go once it stays this far from the hold point for a moment, e.g.
    /// when it got stuck behind something (m). It is also let go when a wall comes between
    /// the eyes and the prop.
    pub carry_drop_distance: f32,
    /// The same for a dragged prop's grab point (m).
    pub drag_drop_distance: f32,
    /// How quickly a held drawer follows the hand: speed per metre of distance (1/s).
    pub drawer_stiffness: f32,
    /// Top speed of a held drawer (m/s).
    pub drawer_max_speed: f32,
    /// How quickly a drawer comes to rest after letting go (1/s).
    pub drawer_glide_damping: f32,
    /// Impulse of a throw (N·s); light props fly faster than heavy ones.
    pub throw_impulse: f32,
    /// Top speed of a thrown prop (m/s).
    pub throw_max_speed: f32,
    /// A thrown prop counts as flying until it is slower than this (m/s).
    pub thrown_min_speed: f32,
    /// Force of walking into a prop (N). A prop moves only if this beats its friction on the
    /// floor, so heavy furniture stays put.
    pub push_force: f32,
    /// Speed up to which walking into a prop pushes it (m/s).
    pub push_speed: f32,
    /// Walking speed while pushing, as a share of the normal speed.
    pub push_speed_factor: f32,
}

impl Default for InteractionSettings {
    fn default() -> Self {
        Self {
            reach: 2.0,
            carry_mass_limit: 12.0,
            hold_distance: 1.1,
            carry_stiffness: 15.0,
            carry_max_speed: 6.0,
            carry_angular_damping: 6.0,
            carry_speed_factor: 0.85,
            drag_stiffness: 400.0,
            drag_damping: 60.0,
            drag_max_force: 600.0,
            drag_lift: 0.6,
            drag_speed_factor: 0.5,
            carry_drop_distance: 0.8,
            drag_drop_distance: 1.5,
            drawer_stiffness: 8.0,
            drawer_max_speed: 1.0,
            drawer_glide_damping: 5.0,
            throw_impulse: 50.0,
            throw_max_speed: 12.0,
            thrown_min_speed: 1.0,
            push_force: 250.0,
            push_speed: 1.5,
            push_speed_factor: 0.5,
        }
    }
}

impl InteractionSettings {
    /// The settings file text for these values (dev tools save it).
    #[cfg(any(feature = "dev", test))]
    pub fn to_file_text(&self) -> Result<String, ron::Error> {
        let body = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?;
        Ok(format!(
            "// Pushing, carrying, dragging and throwing props (src/interaction/settings.rs;\n\
             // units: metres, seconds, kilograms, newtons). Saved from the movement and view\n\
             // panel (F11).\n{body}\n"
        ))
    }
}

#[derive(Resource)]
struct SettingsFile(Handle<InteractionSettings>);

fn load_settings(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile(asset_server.load(SETTINGS_FILE)));
}

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<InteractionSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<InteractionSettings>>,
    mut settings: ResMut<InteractionSettings>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        settings.set_if_neq(loaded.clone());
        info!("{SETTINGS_FILE}: interaction settings loaded");
    }
}

#[derive(Default, TypePath)]
struct InteractionSettingsLoader;

#[derive(Debug, Error)]
enum InteractionSettingsLoaderError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid interaction settings file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for InteractionSettingsLoader {
    type Asset = InteractionSettings;
    type Settings = ();
    type Error = InteractionSettingsLoaderError;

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
        &["interaction.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_text_loads_back() {
        let settings = InteractionSettings {
            reach: 3.0,
            ..Default::default()
        };
        let text = settings.to_file_text().unwrap();
        let loaded: InteractionSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn shipped_file_is_valid() {
        let text = include_str!("../../assets/settings/interaction.ron");
        let loaded: InteractionSettings = ron::from_str(text).unwrap();
        assert_eq!(loaded, InteractionSettings::default());
    }
}
