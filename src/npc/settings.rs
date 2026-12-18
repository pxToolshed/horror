//! Each NPC kind's tuning values, loaded from its own `assets/settings/<kind>.ron`.
//!
//! Flow like the movement settings: the file is loaded as an asset and copied into the kind's
//! settings resource whenever it is loaded or modified (hot reload in dev builds). Systems only
//! read the resource, so the AI panel (F5) can override values at runtime; its Save button
//! writes them back to the file. Whenever the resource changes or an NPC of the kind appears,
//! the values are written into the NPCs' Tnua config, perception, detail ranges and decision
//! making.
//!
//! [`settings_plugin`] does all of this for any type implementing [`NpcSettings`].

use std::marker::PhantomData;

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::ecs::component::Mutable;
use bevy::ecs::entity_disabling::Disabled;
use bevy::prelude::*;
use bevy_tnua::prelude::*;
use bevy_yoetz::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use thiserror::Error;

use super::body::{NpcScheme, NpcSchemeConfig};
use super::detail::DetailRanges;
use super::perception::Perception;

/// The tuning values of one NPC kind.
pub trait NpcSettings:
    Asset
    + Resource
    + Component<Mutability = Mutable>
    + Reflect
    + Clone
    + PartialEq
    + Default
    + Serialize
    + DeserializeOwned
{
    /// The kind's marker component.
    type Kind: Component;
    /// The kind's behaviours.
    type Behavior: YoetzSuggestion;
    /// The file, relative to `assets/`, e.g. `settings/stalker.ron`.
    const FILE: &'static str;
    /// The file's double extension, unique among all asset loaders, e.g. `stalker.ron`.
    const EXTENSION: &'static str;
    /// First comment line of a saved file.
    const DESCRIPTION: &'static str;

    /// The Tnua config for these values.
    fn controller_config(&self) -> NpcSchemeConfig;
    /// What the NPC notices.
    fn perception(&self) -> Perception;
    /// Bonus score for the behaviour that is already running, so an NPC does not flicker
    /// between two behaviours at a boundary.
    fn consistency_bonus(&self) -> f32;
    /// How much of an NPC runs by its distance from the player.
    fn detail(&self) -> DetailRanges;
}

/// Loads `S` from its file and applies it to the kind's NPCs.
pub(super) fn settings_plugin<S: NpcSettings>(app: &mut App) {
    app.init_asset::<S>()
        .register_asset_loader(SettingsLoader::<S>(PhantomData))
        .init_resource::<S>()
        .add_systems(Startup, load_settings::<S>)
        .add_systems(
            Update,
            (copy_settings_from_file::<S>, apply_to_npcs::<S>).chain(),
        );
}

/// The settings file text for these values (dev tools save it).
#[cfg(any(feature = "dev", test))]
pub fn settings_file_text<S: NpcSettings>(settings: &S) -> Result<String, ron::Error> {
    let body = ron::ser::to_string_pretty(settings, ron::ser::PrettyConfig::default())?;
    Ok(format!(
        "// {} (src/npc/; units: metres, seconds, radians).\n\
         // Saved from the AI panel (F5).\n{body}\n",
        S::DESCRIPTION
    ))
}

/// The source file of `S` in the repository (dev tools save it there, not in `target`).
#[cfg(feature = "dev")]
pub fn settings_file_path<S: NpcSettings>() -> String {
    format!("{}/assets/{}", env!("CARGO_MANIFEST_DIR"), S::FILE)
}

#[derive(Resource)]
struct SettingsFile<S: NpcSettings>(Handle<S>);

fn load_settings<S: NpcSettings>(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile::<S>(asset_server.load(S::FILE)));
}

fn copy_settings_from_file<S: NpcSettings>(
    mut events: MessageReader<AssetEvent<S>>,
    file: Res<SettingsFile<S>>,
    files: Res<Assets<S>>,
    mut settings: ResMut<S>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        settings.set_if_neq(loaded.clone());
        info!("{}: {} loaded", S::FILE, S::DESCRIPTION);
    }
}

/// Writes the settings into the kind's NPCs whenever they change or an NPC appears.
fn apply_to_npcs<S: NpcSettings>(
    settings: Res<S>,
    mut npcs: Query<
        (
            Ref<S::Kind>,
            &TnuaConfig<NpcScheme>,
            &mut Perception,
            &mut DetailRanges,
            Option<&mut YoetzAdvisor<S::Behavior>>,
        ),
        // Sleeping NPCs too: their sleep distance may have changed.
        (With<S::Kind>, Allow<Disabled>),
    >,
    mut configs: ResMut<Assets<NpcSchemeConfig>>,
) {
    let changed = settings.is_changed();
    for (kind, config, mut perception, mut detail, advisor) in &mut npcs {
        if !changed && !kind.is_added() {
            continue;
        }
        if let Some(mut asset) = configs.get_mut(&config.0) {
            *asset = settings.controller_config();
        }
        perception.set_if_neq(settings.perception());
        detail.set_if_neq(settings.detail());
        if let Some(mut advisor) = advisor {
            advisor.consistency_bonus = settings.consistency_bonus();
        }
    }
}

#[derive(TypePath)]
struct SettingsLoader<S: NpcSettings>(PhantomData<S>);

#[derive(Debug, Error)]
enum SettingsLoaderError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid NPC settings file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl<S: NpcSettings> AssetLoader for SettingsLoader<S> {
    type Asset = S;
    type Settings = ();
    type Error = SettingsLoaderError;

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
        std::slice::from_ref(&S::EXTENSION)
    }
}
