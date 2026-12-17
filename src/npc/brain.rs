//! The stalker's decisions (utility AI with `bevy-yoetz`).
//!
//! Every physics step each behaviour that is possible right now is suggested with a score; the
//! highest wins and its component (`StalkerBehaviorApproach`, ...) sits on the stalker until
//! another one wins. The behaviour that is already running gets `consistency_bonus` on top,
//! so it does not flicker at a boundary.
//!
//! | Behaviour | Score |
//! |-----------|-------|
//! | `Idle`    | 0, always possible (no player) |
//! | `Approach`| 10 + `distance_weight` × metres beyond `max_distance` |
//! | `Hold`    | 10 |
//! | `Retreat` | 10 + `distance_weight` × metres inside `min_distance` |
//! | `Dodge`   | 100, once a threat has been seen for `reaction_time` and not dodged yet |

use bevy::prelude::*;
use bevy_yoetz::prelude::*;

use super::Stalker;
use super::perception::{PerceptionSystems, ThreatMemory};
use super::settings::AiSettings;
use crate::player::Player;

/// Score of the distance behaviours when the player is exactly at the edge of the band.
const BASE_SCORE: f32 = 10.0;
/// Score of dodging: beats everything else.
const DODGE_SCORE: f32 = 100.0;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<LastScores>()
        .configure_sets(FixedUpdate, PerceptionSystems.before(YoetzSystems::Suggest))
        .add_systems(
            FixedUpdate,
            (sync_consistency_bonus, suggest)
                .chain()
                .in_set(YoetzSystems::Suggest),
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
        /// Horizontal unit direction of the step, chosen by `motion` when the dodge starts.
        #[yoetz(input)]
        away: Vec3,
    },
}

/// The scores of the last decision, for the AI panel. `None`: not possible right now.
#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component)]
pub struct LastScores {
    pub idle: f32,
    pub approach: Option<f32>,
    pub hold: Option<f32>,
    pub retreat: Option<f32>,
    pub dodge: Option<f32>,
    /// Horizontal distance to the player (m).
    pub distance: Option<f32>,
}

/// Scores of the distance behaviours for a horizontal distance to the player.
pub(super) fn distance_scores(settings: &AiSettings, distance: f32) -> [f32; 3] {
    let approach = BASE_SCORE + settings.distance_weight * (distance - settings.max_distance);
    let hold = BASE_SCORE;
    let retreat = BASE_SCORE + settings.distance_weight * (settings.min_distance - distance);
    [approach, hold, retreat]
}

/// Direction of a dodge: across the flight path, to the side the prop would miss on anyway,
/// so the step widens the gap. A dead-centre throw goes to the right of the flight.
pub(super) fn dodge_direction(velocity: Vec3, centre: Vec3, closest_point: Vec3) -> Vec3 {
    let flight = Vec3::new(velocity.x, 0.0, velocity.z)
        .try_normalize()
        .unwrap_or(Vec3::NEG_Z);
    let right = flight.cross(Vec3::Y);
    let offset = Vec3::new(centre.x - closest_point.x, 0.0, centre.z - closest_point.z);
    if offset.dot(right) < 0.0 {
        -right
    } else {
        right
    }
}

fn sync_consistency_bonus(
    settings: Res<AiSettings>,
    mut advisors: Query<&mut YoetzAdvisor<StalkerBehavior>>,
) {
    if !settings.is_changed() {
        return;
    }
    for mut advisor in &mut advisors {
        advisor.consistency_bonus = settings.consistency_bonus;
    }
}

fn suggest(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<AiSettings>,
    player: Query<(Entity, &GlobalTransform), With<Player>>,
    mut stalkers: Query<
        (
            Entity,
            &GlobalTransform,
            &mut YoetzAdvisor<StalkerBehavior>,
            Option<&ThreatMemory>,
            Option<&mut LastScores>,
        ),
        With<Stalker>,
    >,
) {
    let now = time.elapsed_secs();
    let player = player.single().ok();
    for (entity, transform, mut advisor, memory, last) in &mut stalkers {
        let centre = transform.translation();
        let mut scores = LastScores::default();
        advisor.suggest(scores.idle, StalkerBehavior::Idle);

        if let Some((target, player_transform)) = player {
            let offset = player_transform.translation() - centre;
            let distance = Vec2::new(offset.x, offset.z).length();
            let [approach, hold, retreat] = distance_scores(&settings, distance);
            advisor.suggest(approach, StalkerBehavior::Approach { target });
            advisor.suggest(hold, StalkerBehavior::Hold { target });
            advisor.suggest(retreat, StalkerBehavior::Retreat { target });
            scores.distance = Some(distance);
            scores.approach = Some(approach);
            scores.hold = Some(hold);
            scores.retreat = Some(retreat);
        }

        let ready = memory
            .into_iter()
            .flat_map(|m| &m.threats)
            .find(|threat| !threat.dodged && now - threat.noticed_at >= settings.reaction_time);
        if let Some(threat) = ready {
            advisor.suggest(
                DODGE_SCORE,
                StalkerBehavior::Dodge {
                    threat: threat.prop,
                    away: dodge_direction(threat.velocity, centre, threat.closest_point),
                },
            );
            scores.dodge = Some(DODGE_SCORE);
        }

        match last {
            Some(mut last) => {
                last.set_if_neq(scores);
            }
            None => {
                commands.entity(entity).insert(scores);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_band_picks_the_behaviour() {
        let settings = AiSettings::default();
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

    #[test]
    fn dodge_goes_to_the_side_the_prop_misses_on() {
        // Prop flies along -Z and passes to the left (-X) of the stalker: step right (+X).
        let away = dodge_direction(Vec3::NEG_Z * 8.0, Vec3::ZERO, Vec3::new(-0.4, 0.0, 0.0));
        assert!(away.distance(Vec3::X) < 1e-5);
        // Passes to the right: step left.
        let away = dodge_direction(Vec3::NEG_Z * 8.0, Vec3::ZERO, Vec3::new(0.4, 0.0, 0.0));
        assert!(away.distance(Vec3::NEG_X) < 1e-5);
        // Always across the flight and horizontal.
        let away = dodge_direction(Vec3::new(3.0, -2.0, 4.0), Vec3::ZERO, Vec3::ZERO);
        assert!(away.dot(Vec3::new(3.0, 0.0, 4.0)).abs() < 1e-5);
        assert!(away.y.abs() < 1e-6);
        assert!((away.length() - 1.0).abs() < 1e-5);
    }
}
