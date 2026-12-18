//! Non-player characters: a generic NPC framework and the kinds built on it.
//!
//! Kinds (each in its own folder):
//!
//! - `stalker`: an enemy that follows the player at a distance and dodges thrown props
//! - `companion`: Motte, a friendly little robot that follows the player
//!
//! Every NPC runs through the same steps; a kind only brings its decisions and its look:
//!
//! - `perception`: what an NPC notices (for now: props flying at it, in its field of view)
//! - the kind's `brain`: decides what to do. Every behaviour gets a score each physics step,
//!   the highest wins (utility AI with `bevy-yoetz`); the winner shows up as a component on
//!   the NPC. The kind then writes what it wants into [`Steering`] and [`LookTarget`].
//! - `motion`: carries [`Steering`] out through the NPC's Tnua controller, the same physics
//!   controller the player uses; paths come from `navigation`.
//! - `model`: the NPC's glTF model; its idle and moving clips are chosen by speed
//! - `look`: turns the model's head (or turret) towards [`LookTarget`], on top of the animation
//!
//! Further modules:
//!
//! - `body`: the physics body every NPC gets, sized per kind
//! - `navigation`: navmesh built from the level's static colliders (`bevy_rerecast` with the
//!   Avian backend), paths and steering from `bevy_landmass`
//! - `spawn`: level markers (`"spawn": "enemy"`, `"spawn": "companion"`) and [`SpawnNpc`]
//! - `brain`: what every kind's brain shares (the scores the AI panel shows)
//! - `settings`: each kind's tuning values from its own `assets/settings/<kind>.ron`
//! - `detail`: how much of an NPC runs by its distance from the player (thinking less often
//!   farther away, asleep far away), and models fading out in the distance
//! - `lights`: a budget for the lights NPCs carry, so only a few light up the scene at once
//!
//! A new kind needs: a folder with a marker component, a `YoetzSuggestion` enum, a settings
//! struct implementing [`NpcSettings`], a variant of [`NpcKind`] (with its marker value), a spawn
//! observer that calls `body::spawn_body`, and an act system that fills [`Steering`].

use bevy::prelude::*;

mod body;
mod brain;
mod companion;
mod detail;
mod lights;
mod look;
mod model;
mod motion;
mod navigation;
mod perception;
mod settings;
mod spawn;
mod stalker;

#[cfg(feature = "dev")]
pub use body::BodyShape;
#[cfg(feature = "dev")]
pub use brain::LastScores;
#[cfg(feature = "dev")]
pub use companion::{CompanionSettings, CompanionSlot};
#[cfg(feature = "dev")]
pub use detail::{Detail, DetailLevel};
#[cfg(feature = "dev")]
pub use lights::LightBudget;
#[cfg(feature = "dev")]
pub use look::LookTarget;
#[cfg(feature = "dev")]
pub use navigation::RebuildNavmesh;
#[cfg(feature = "dev")]
pub use perception::{Perception, ThreatMemory};
#[cfg(feature = "dev")]
pub use settings::{NpcSettings, settings_file_path, settings_file_text};
#[cfg(feature = "dev")]
pub use spawn::{NpcKind, SpawnNpc};
#[cfg(feature = "dev")]
pub use stalker::{Stalker, StalkerSettings};

pub(super) fn plugin(app: &mut App) {
    app.register_type::<Npc>().add_plugins((
        body::plugin,
        brain::plugin,
        navigation::plugin,
        perception::plugin,
        motion::plugin,
        model::plugin,
        look::plugin,
        detail::plugin,
        lights::plugin,
        spawn::plugin,
        stalker::plugin,
        companion::plugin,
    ));
}

/// Any non-player character.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
#[require(
    motion::Steering,
    look::LookTarget,
    perception::Perception,
    brain::LastScores,
    detail::Detail,
    detail::DetailRanges,
    lights::LightBudget
)]
pub struct Npc;
