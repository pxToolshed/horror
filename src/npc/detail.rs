//! How much of an NPC runs, by its distance from the player (level of detail for the AI).
//!
//! - [`DetailLevel::Near`]: everything runs.
//! - [`DetailLevel::Mid`]: the brain decides only `mid_think_rate` times per second (the last
//!   decision keeps running in between), perception, animation and the look rig pause. The
//!   NPC still moves.
//! - [`DetailLevel::Asleep`]: the NPC is frozen where it is: its body and sensors get Bevy's
//!   `Disabled`, so physics, Tnua, landmass and every system skip it. Its model stays visible
//!   as it was. It wakes up, and carries on, once the player comes back into range.
//!
//! Each kind sets the distances in its settings file ([`DetailRanges`]). Models also fade out
//! beyond `fade_out_distance` from the camera (Bevy's `VisibilityRange`, dithered).
//!
//! Systems that only make sense up close ask [`Detail::is_near`]; brains ask
//! [`Detail::thinks`] before they suggest.

use bevy::camera::visibility::VisibilityRange;
use bevy::ecs::entity_disabling::Disabled;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::Npc;
use super::model::{NpcModelReady, NpcModelScene};
use super::perception::PerceptionSystems;
use crate::player::Player;

/// A level only changes once the distance is this far past its boundary (m), so an NPC at a
/// boundary does not switch back and forth.
const HYSTERESIS: f32 = 2.0;
/// Over this distance before `fade_out_distance` the model dithers out (m).
const FADE_MARGIN: f32 = 5.0;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<Detail>()
        .register_type::<DetailRanges>()
        .add_observer(mark_model_for_fade_out)
        .add_systems(
            FixedUpdate,
            update_detail
                .before(PerceptionSystems)
                .in_set(DetailSystems),
        )
        .add_systems(Update, set_fade_out);
}

/// Decides each NPC's [`Detail`]; runs before perception and the brains.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct DetailSystems;

/// The distances of a kind's detail levels (m, from the player). Part of each kind's settings.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[reflect(Component)]
#[serde(default, deny_unknown_fields)]
pub struct DetailRanges {
    /// Up to here everything runs.
    pub near_distance: f32,
    /// From here on the NPC sleeps; `None`: it never sleeps (e.g. the companion).
    pub sleep_distance: Option<f32>,
    /// How often the brain decides between `near_distance` and `sleep_distance` (per second).
    pub mid_think_rate: f32,
    /// Distance from the camera at which the model has faded out completely.
    pub fade_out_distance: f32,
}

impl Default for DetailRanges {
    fn default() -> Self {
        Self {
            near_distance: 25.0,
            sleep_distance: Some(50.0),
            mid_think_rate: 4.0,
            fade_out_distance: 60.0,
        }
    }
}

impl DetailRanges {
    /// The level at `distance` for an NPC that is at `current` now (with hysteresis).
    pub fn level_at(&self, distance: f32, current: DetailLevel) -> DetailLevel {
        let margin = |level: DetailLevel| {
            if level == current { HYSTERESIS } else { 0.0 }
        };
        if let Some(sleep) = self.sleep_distance
            && distance > sleep - margin(DetailLevel::Asleep)
        {
            return DetailLevel::Asleep;
        }
        let near_limit = self.near_distance
            + if current == DetailLevel::Near {
                HYSTERESIS
            } else {
                0.0
            };
        if distance <= near_limit {
            DetailLevel::Near
        } else {
            DetailLevel::Mid
        }
    }
}

/// How much of an NPC runs right now.
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DetailLevel {
    #[default]
    Near,
    Mid,
    Asleep,
}

/// On every NPC: its current detail level and whether its brain decides in this step.
#[derive(Component, Reflect, Debug, Clone, Default)]
#[reflect(Component)]
pub struct Detail {
    pub level: DetailLevel,
    /// Seconds until the next decision at [`DetailLevel::Mid`].
    until_thought: f32,
    thinks: bool,
}

impl Detail {
    /// Everything runs.
    pub fn is_near(&self) -> bool {
        self.level == DetailLevel::Near
    }

    /// The brain decides in this physics step.
    pub fn thinks(&self) -> bool {
        self.thinks
    }
}

/// On an NPC whose model's meshes still need their fade-out distance.
#[derive(Component)]
struct FadeOutPending;

fn update_detail(
    mut commands: Commands,
    time: Res<Time>,
    player: Query<&GlobalTransform, With<Player>>,
    mut npcs: Query<
        (
            Entity,
            &GlobalTransform,
            &DetailRanges,
            &mut Detail,
            Option<&Children>,
        ),
        (With<Npc>, Allow<Disabled>),
    >,
    model_scenes: Query<(), With<NpcModelScene>>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let dt = time.delta_secs();
    for (entity, transform, ranges, mut detail, children) in &mut npcs {
        let distance = transform.translation().distance(player.translation());
        let level = ranges.level_at(distance, detail.level);
        if level != detail.level {
            // The body and its sensors sleep; the model stays as it is (and visible).
            let parts = std::iter::once(entity).chain(
                children
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|child| !model_scenes.contains(*child)),
            );
            for part in parts {
                if level == DetailLevel::Asleep {
                    commands.entity(part).insert(Disabled);
                } else if detail.level == DetailLevel::Asleep {
                    commands.entity(part).remove::<Disabled>();
                }
            }
            detail.level = level;
            detail.until_thought = 0.0;
        }
        detail.thinks = match detail.level {
            DetailLevel::Near => true,
            DetailLevel::Asleep => false,
            DetailLevel::Mid => {
                detail.until_thought -= dt;
                let due = detail.until_thought <= 0.0;
                if due {
                    detail.until_thought = 1.0 / ranges.mid_think_rate.max(0.1);
                }
                due
            }
        };
    }
}

fn mark_model_for_fade_out(ready: On<NpcModelReady>, mut commands: Commands) {
    commands.entity(ready.entity).insert(FadeOutPending);
}

/// Gives every mesh of an NPC's model its fade-out distance, once the model is there and
/// whenever the distance changes.
fn set_fade_out(
    mut commands: Commands,
    npcs: Query<(Entity, Ref<DetailRanges>, Has<FadeOutPending>), (With<Npc>, Allow<Disabled>)>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
) {
    for (npc, ranges, pending) in &npcs {
        if !pending && !ranges.is_changed() {
            continue;
        }
        let end = ranges.fade_out_distance.max(FADE_MARGIN);
        let range = VisibilityRange {
            start_margin: 0.0..0.0,
            end_margin: (end - FADE_MARGIN)..end,
            use_aabb: false,
        };
        for mesh in children
            .iter_descendants(npc)
            .filter(|entity| meshes.contains(*entity))
        {
            commands.entity(mesh).insert(range.clone());
        }
        if pending {
            commands.entity(npc).remove::<FadeOutPending>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_the_distance_with_hysteresis() {
        let ranges = DetailRanges::default();
        assert_eq!(ranges.level_at(10.0, DetailLevel::Near), DetailLevel::Near);
        // Just past the near boundary: still near while near, mid while mid.
        assert_eq!(ranges.level_at(26.0, DetailLevel::Near), DetailLevel::Near);
        assert_eq!(ranges.level_at(26.0, DetailLevel::Mid), DetailLevel::Mid);
        assert_eq!(ranges.level_at(28.0, DetailLevel::Near), DetailLevel::Mid);
        // Sleep starts at 50 m and only ends 2 m closer.
        assert_eq!(ranges.level_at(51.0, DetailLevel::Mid), DetailLevel::Asleep);
        assert_eq!(
            ranges.level_at(49.0, DetailLevel::Asleep),
            DetailLevel::Asleep
        );
        assert_eq!(ranges.level_at(47.0, DetailLevel::Asleep), DetailLevel::Mid);
    }

    #[test]
    fn never_sleeps_without_a_sleep_distance() {
        let ranges = DetailRanges {
            sleep_distance: None,
            ..default()
        };
        assert_eq!(ranges.level_at(500.0, DetailLevel::Mid), DetailLevel::Mid);
    }
}
