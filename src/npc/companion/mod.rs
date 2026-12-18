//! MOP: a friendly little robot that follows the player.
//!
//! It drives to its place a little behind and to the right of the player (along the navmesh),
//! speeds up when it falls behind and is moved back behind the player when it is far away and
//! out of sight. It does not collide with the player. It looks at the player while standing
//! and glances at them while driving; its eye carries a dimmed spotlight.
//!
//! - `brain`: its decisions (follow, wait, dodge) and what it then asks for
//! - `rig`: the model's moving parts: eye turret, wheels, eye light
//! - `regroup`: moving it back when it got lost
//! - `settings`: tuning values from `assets/settings/companion.ron`
//!
//! The model is `assets/characters/mop.glb` (upstruct project
//! `horror/characters/mop/mop.upstruct`, exported on every save with one mesh per bone, so
//! that many NPCs stay cheap): idle clip `Lauschen`,
//! driving clip `Folgen`.

use bevy::prelude::*;
use bevy_yoetz::prelude::*;

use super::body::{BodyForm, BodySpec, NpcBody, NpcSchemeConfig, spawn_body};
use super::lights::KeepsLight;
use super::model::NpcModel;
use super::navigation::NavWorld;
use super::settings::{NpcSettings, settings_plugin};
use super::spawn::{NpcKind, SpawnNpc};
use crate::props::GameLayer;

mod brain;
mod regroup;
mod rig;
mod settings;

pub use brain::CompanionSlot;
pub use settings::CompanionSettings;

/// MOP's body: a flat cylinder as wide as its wheels, from the top of its head (0.46 m) down
/// to 0.24 m; the gap below it lets it drive up low steps.
pub(super) const BODY: NpcBody = NpcBody {
    form: BodyForm::RoundCylinder { border: 0.04 },
    radius: 0.32,
    half_length: 0.11,
    float_height: 0.35,
};
const MODEL_PATH: &str = "characters/mop.glb";
const IDLE_CLIP: &str = "Lauschen";
const MOVING_CLIP: &str = "Folgen";

pub(super) fn plugin(app: &mut App) {
    app.register_type::<Companion>()
        .add_plugins((
            YoetzPlugin::<brain::CompanionBehavior>::new(FixedUpdate),
            settings_plugin::<CompanionSettings>,
            brain::plugin,
            rig::plugin,
            regroup::plugin,
        ))
        .add_observer(spawn_companion);
}

/// MOP, the friendly robot that follows the player.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
#[require(CompanionSlot, brain::Glance, regroup::Unseen, KeepsLight)]
pub struct Companion;

fn spawn_companion(
    spawn: On<SpawnNpc>,
    mut commands: Commands,
    settings: Res<CompanionSettings>,
    nav: Option<Res<NavWorld>>,
    mut configs: ResMut<Assets<NpcSchemeConfig>>,
) {
    if spawn.kind != NpcKind::Companion {
        return;
    }
    let npc = spawn_body(
        &mut commands,
        &spawn,
        BodySpec {
            body: BODY,
            config: configs.add(settings.controller_config()),
            agent_speed: settings.follow_speed,
            layers: GameLayer::ally(),
        },
        nav.as_deref(),
    );
    commands.entity(npc).insert((
        Name::new("MOP"),
        Companion,
        YoetzAdvisor::<brain::CompanionBehavior>::new(settings.consistency_bonus),
        NpcModel {
            path: MODEL_PATH,
            idle_clip: IDLE_CLIP,
            moving_clip: MOVING_CLIP,
        },
    ));
}
