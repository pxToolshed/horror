//! Spiellogik. `main.rs` fügt nur `DefaultPlugins` und [`GamePlugin`] hinzu, damit Tests
//! das Spiel (oder einzelne Feature-Plugins) mit `MinimalPlugins` aufbauen können.
//!
//! Aufbau: ein Plugin pro Feature-Modul (`fn plugin(app: &mut App)`), Drittanbieter-Crates
//! gebündelt in `third_party`, Entwicklungs-Werkzeuge nur mit dem Feature `dev`.

use bevy::prelude::*;

mod atmosphere;

pub use atmosphere::pixel_art_sampler;
/// Particle effects and decals for gameplay code: `commands.trigger(SpawnEffect { .. })`,
/// `commands.trigger(SpawnDecal { .. })`.
pub use atmosphere::{
    CameraShock, DecalKind, EffectKind, Quality, SpawnDecal, SpawnEffect, UserSettings,
};
#[cfg(feature = "dev")]
mod dev_tools;
mod level;
mod models;
mod player;
mod third_party;

/// Bündelt alle Plugins des Spiels.
pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            third_party::plugin,
            atmosphere::plugin,
            level::plugin,
            models::plugin,
            player::plugin,
        ));

        #[cfg(feature = "dev")]
        app.add_plugins(dev_tools::plugin);
    }
}
