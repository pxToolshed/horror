//! The stalker's decisions (utility AI with `bevy-yoetz`) and what it then asks for.
//!
//! Every physics step each behaviour that is possible right now is suggested with a score; the
//! highest wins and its component (`StalkerBehaviorApproach`, ...) sits on the stalker until
//! another one wins. The behaviour that is already running gets `consistency_bonus` on top,
//! so it does not flicker at a boundary.
//!
//! | Behaviour | Score | Steering |
//! |-----------|-------|----------|
//! | `Idle`    | 0, always possible (no player) | stand |
//! | `Approach`| 10 + `distance_weight` × metres beyond `max_distance` | navmesh path to the player |
//! | `Hold`    | 10 | stand |
//! | `Retreat` | 10 + `distance_weight` × metres inside `min_distance` | straight away from the player |
//! | `Dodge`   | 100, once a threat has been seen for `reaction_time` and not dodged yet | a quick step to the side |
//!
//! The stalker always turns to face the player.

use bevy::prelude::*;
use bevy_yoetz::prelude::*;

use super::super::brain::{LastScores, past_limit, record_decision};
use super::super::detail::Detail;
use super::super::motion::{DodgeRequest, Facing, MoveGoal, Steering};
use super::super::perception::{ThreatMemory, dodge_direction};
use super::Stalker;
use super::settings::StalkerSettings;
use crate::player::Player;

/// Score of the distance behaviours when the player is exactly at the edge of the band.
const BASE_SCORE: f32 = 10.0;
/// Score of dodging: beats everything else.
const DODGE_SCORE: f32 = 100.0;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(FixedUpdate, suggest.in_set(YoetzSystems::Suggest))
        .add_systems(
            FixedUpdate,
            (record_decision::<StalkerBehavior>, act).in_set(YoetzSystems::Act),
        );
}

/// What the stalker can do.
#[derive(YoetzSuggestion, Debug, Clone, PartialEq)]
#[yoetz(key_enum(derive(Debug, Copy)), strategy_structs(derive(Debug)))]
pub enum StalkerBehavior {
    /// Nothing to do (no player).
    Idle,
    /// Walk towards the player (along the navmesh).
    Approach {
        #[yoetz(key)]
        target: Entity,
    },
    /// Stand and watch the player.
    Hold {
        #[yoetz(key)]
        target: Entity,
    },
    /// Back away from the player, still facing them.
    Retreat {
        #[yoetz(key)]
        target: Entity,
    },
    /// Step aside from a flying prop.
    Dodge {
        #[yoetz(key)]
        threat: Entity,
        /// Horizontal unit direction of the step.
        #[yoetz(input)]
        away: Vec3,
    },
}

/// Scores of the distance behaviours (approach, hold, retreat) for a horizontal distance to
/// the player.
pub(super) fn distance_scores(settings: &StalkerSettings, distance: f32) -> [f32; 3] {
    let approach = past_limit(
        BASE_SCORE,
        settings.distance_weight,
        distance,
        settings.max_distance,
    );
    let retreat = past_limit(
        BASE_SCORE,
        settings.distance_weight,
        -distance,
        -settings.min_distance,
    );
    [approach, BASE_SCORE, retreat]
}

fn suggest(
    time: Res<Time>,
    settings: Res<StalkerSettings>,
    player: Query<(Entity, &GlobalTransform), With<Player>>,
    mut stalkers: Query<
        (
            &GlobalTransform,
            &mut YoetzAdvisor<StalkerBehavior>,
            Option<&ThreatMemory>,
            &mut LastScores,
            &Detail,
        ),
        With<Stalker>,
    >,
) {
    let now = time.elapsed_secs();
    let player = player.single().ok();
    for (transform, mut advisor, memory, mut last, detail) in &mut stalkers {
        // Between decisions the last one keeps running (see `npc::detail`).
        if !detail.thinks() {
            continue;
        }
        let centre = transform.translation();
        let mut scores = vec![("Idle".to_owned(), Some(0.0))];
        advisor.suggest(0.0, StalkerBehavior::Idle);

        let mut distance = None;
        let mut band = [None; 3];
        if let Some((target, player_transform)) = player {
            let offset = player_transform.translation() - centre;
            let d = Vec2::new(offset.x, offset.z).length();
            let [approach, hold, retreat] = distance_scores(&settings, d);
            advisor.suggest(approach, StalkerBehavior::Approach { target });
            advisor.suggest(hold, StalkerBehavior::Hold { target });
            advisor.suggest(retreat, StalkerBehavior::Retreat { target });
            distance = Some(d);
            band = [Some(approach), Some(hold), Some(retreat)];
        }
        for (name, score) in ["Approach", "Hold", "Retreat"].into_iter().zip(band) {
            scores.push((name.to_owned(), score));
        }

        let ready = memory
            .into_iter()
            .flat_map(|m| &m.threats)
            .find(|threat| !threat.dodged && now - threat.noticed_at >= settings.reaction_time);
        let mut dodge = None;
        if let Some(threat) = ready {
            advisor.suggest(
                DODGE_SCORE,
                StalkerBehavior::Dodge {
                    threat: threat.prop,
                    away: dodge_direction(threat.velocity, centre, threat.closest_point),
                },
            );
            dodge = Some(DODGE_SCORE);
        }
        scores.push(("Dodge".to_owned(), dodge));
        last.set_scores(scores, distance);
    }
}

/// Turns the winning behaviour into steering.
fn act(
    mut commands: Commands,
    settings: Res<StalkerSettings>,
    player: Query<Entity, With<Player>>,
    mut stalkers: Query<
        (
            Entity,
            &mut Steering,
            Option<&StalkerBehaviorApproach>,
            Option<&StalkerBehaviorRetreat>,
            Option<Ref<StalkerBehaviorDodge>>,
        ),
        With<Stalker>,
    >,
) {
    let player = player.single().ok();
    for (entity, mut steering, approach, retreat, dodge) in &mut stalkers {
        let (goal, throttle) = if let Some(approach) = approach {
            (MoveGoal::Entity(approach.target), 1.0)
        } else if let Some(retreat) = retreat {
            (MoveGoal::Away(retreat.target), settings.retreat_factor())
        } else {
            // Hold, Idle and the moment of a dodge (the dash moves the body itself).
            (MoveGoal::Stop, 0.0)
        };
        let facing = player.map_or(Facing::Movement, Facing::Entity);
        steering.set_if_neq(Steering {
            goal,
            throttle,
            facing,
        });
        if let Some(dodge) = dodge
            && dodge.is_added()
        {
            commands.entity(entity).insert(DodgeRequest {
                threat: dodge.threat,
                away: dodge.away,
                distance: settings.dodge_distance,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_band_picks_the_behaviour() {
        let settings = StalkerSettings::default();
        let best = |distance| {
            let scores = distance_scores(&settings, distance);
            (0..3)
                .max_by(|&a, &b| scores[a].total_cmp(&scores[b]))
                .unwrap()
        };
        assert_eq!(best(settings.max_distance + 2.0), 0, "far away: approach");
        assert_eq!(
            best((settings.min_distance + settings.max_distance) / 2.0),
            1,
            "in the band: hold"
        );
        assert_eq!(best(settings.min_distance - 2.0), 2, "too close: retreat");
    }
}
