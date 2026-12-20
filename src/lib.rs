//! Game logic. `main.rs` only adds `DefaultPlugins` and [`GamePlugin`], so tests can build
//! the game (or single feature plugins) with `MinimalPlugins`.
//!
//! Layout: one plugin per feature module (`fn plugin(app: &mut App)`), third-party crates
//! bundled in `third_party`, development tools only with the `dev` feature.

use bevy::prelude::*;

mod atmosphere;

pub use atmosphere::pixel_art_sampler;
/// Particle effects and decals for gameplay code: `commands.trigger(SpawnEffect { .. })`,
/// `commands.trigger(SpawnDecal { .. })`.
pub use atmosphere::{
    CameraShock, DecalKind, EffectKind, Quality, SpawnDecal, SpawnEffect, UserSettings, ZoneProbe,
};
#[cfg(feature = "dev")]
mod dev_tools;
mod drawers;
mod interaction;
mod level;
mod models;
mod npc;
mod outfits;
mod player;
mod props;
mod signals;
mod springs;
mod third_party;
mod wind;

/// Clothes for gameplay code: `commands.trigger(Wear { .. })` or
/// `commands.trigger(WearPreset { .. })` on a character with [`Wearing`].
pub use outfits::{Wardrobe, Wear, WearPreset, Wearing};
/// Camera motion for gameplay code: `commands.trigger(CameraHit { from, strength })`,
/// `commands.trigger(CameraTrauma(amount))` and the `FearLevel` resource.
pub use player::{CameraHit, CameraTrauma, FearLevel};
/// The player's footsteps for gameplay code (sounds, noise): observe `Footstep`.
pub use player::{Foot, Footstep};
pub use props::{Prop, Thrown};
/// Signals for gameplay code: send with `commands.trigger(Signal::state("keller_licht", false))`
/// or `commands.trigger(Activate { entity })` on a button or lever; react by observing `Signal`.
pub use signals::{Activate, Channels, Listen, Signal, SignalKind, SignalSource, SourceKind};
/// Wind for gameplay code: `commands.trigger(WindGust { velocity, duration })`.
pub use wind::WindGust;

/// Bundles all plugins of the game.
pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            third_party::plugin,
            atmosphere::plugin,
            level::plugin,
            models::plugin,
            player::plugin,
            props::plugin,
            drawers::plugin,
            signals::plugin,
            interaction::plugin,
            npc::plugin,
            outfits::plugin,
            wind::plugin,
            springs::plugin,
        ));

        #[cfg(feature = "dev")]
        app.add_plugins(dev_tools::plugin);
    }
}
