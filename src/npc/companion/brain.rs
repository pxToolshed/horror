//! MOP's decisions (utility AI with `bevy-yoetz`) and what it then asks for.
//!
//! Its place ([`CompanionSlot`]) is `slot_behind` behind and `slot_side` to the right of the
//! player, measured along the player's walking direction (the last one while the player
//! stands, so turning the camera does not send it round in circles), moved onto the navmesh.
//! Where that is blocked (inside or behind a wall, or out of reach) it takes a free place near
//! the player instead: closer to them first, then further round (`SEARCH_ANGLES`).
//!
//! | Behaviour | Score | Steering |
//! |-----------|-------|----------|
//! | `Idle`    | 0, always possible (no player) | stand |
//! | `Follow`  | 10 + `follow_weight` × metres it is off (beyond `slot_tolerance` from its place or beyond `max_distance` from the player, whichever is more) | navmesh path to its place, faster when it fell behind |
//! | `Wait`    | 10 | stand, facing the player |
//! | `Dodge`   | 100, once a threat has been seen for `reaction_time` and not dodged yet | a quick step to the side |
//!
//! Where the eye looks ([`aim_eye`]): at the player while standing within `look_distance`;
//! while driving ahead along the way, with a glance at the player every `glance_interval`.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_yoetz::prelude::*;

use super::super::brain::{LastScores, past_limit, record_decision};
use super::super::detail::Detail;
use super::super::look::LookTarget;
use super::super::motion::{DodgeRequest, Facing, MoveGoal, Steering};
use super::super::navigation::NavProjection;
use super::super::perception::{ThreatMemory, dodge_direction};
use super::settings::CompanionSettings;
use super::{BODY, Companion};
use crate::player::{EYE_OFFSET_STANDING, LookAngles, Player};

/// Score of following and waiting when it is exactly at the edge of its place.
const BASE_SCORE: f32 = 10.0;
/// Score of dodging: beats everything else.
const DODGE_SCORE: f32 = 100.0;
/// The player counts as walking (and sets the direction of the place) above this speed (m/s).
const PLAYER_WALKING_SPEED: f32 = 0.5;
/// It counts as driving above this speed (m/s); slower, it looks at the player.
const DRIVING_SPEED: f32 = 0.3;
/// Where it looks for a free place when its own is blocked: turned round the player by these
/// angles (degrees), the side behind the player first and the one in front last.
const SEARCH_ANGLES: [f32; 10] = [
    0.0, -30.0, 30.0, -60.0, 60.0, -90.0, 90.0, -135.0, 135.0, 180.0,
];
/// At each angle it tries these shares of its usual distance to the player.
const SEARCH_DISTANCES: [f32; 2] = [1.0, 0.6];
/// Walls between the player and its place are looked for this high above its floor (m), above
/// furniture.
const WALL_CHECK_HEIGHT: f32 = 1.0;
/// Height of MOP's eye above the floor (m), measured in upstruct.
const EYE_HEIGHT: f32 = 0.38;
/// While driving, the eye looks at a point this far ahead (m).
const LOOK_AHEAD: f32 = 3.0;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<CompanionSlot>()
        .add_systems(FixedUpdate, suggest.in_set(YoetzSystems::Suggest))
        .add_systems(
            FixedUpdate,
            (record_decision::<CompanionBehavior>, act).in_set(YoetzSystems::Act),
        )
        .add_systems(Update, aim_eye);
}

/// What MOP can do.
#[derive(YoetzSuggestion, Debug, Clone, PartialEq)]
#[yoetz(key_enum(derive(Debug, Copy)), strategy_structs(derive(Debug)))]
pub enum CompanionBehavior {
    /// Nothing to do (no player).
    Idle,
    /// Drive to its place near the player.
    Follow {
        #[yoetz(key)]
        target: Entity,
    },
    /// Stand at its place and watch the player.
    Wait {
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

/// Where MOP belongs right now.
#[derive(Component, Reflect, Debug, Clone, Copy, Default)]
#[reflect(Component)]
pub struct CompanionSlot {
    /// The player's walking direction (horizontal unit vector), the last one while they stand.
    pub heading: Option<Vec3>,
    /// Its place, on the navmesh where possible.
    pub point: Option<Vec3>,
    /// Horizontal distance to the player (m).
    pub player_distance: f32,
}

/// When the eye last glanced at the player while driving.
#[derive(Component, Debug, Clone, Copy, Default)]
pub(super) struct Glance {
    /// Game time of the next glance (s).
    next: f32,
    /// Game time the current glance ends (s).
    until: f32,
}

/// Horizontal forward direction for a yaw of [`LookAngles`] (0 = -Z).
fn yaw_forward(yaw: f32) -> Vec3 {
    Vec3::new(-yaw.sin(), 0.0, -yaw.cos())
}

/// The place behind and to the right of `player`, who walks along `heading`.
pub(super) fn slot_point(player: Vec3, heading: Vec3, behind: f32, side: f32) -> Vec3 {
    let right = heading.cross(Vec3::Y);
    player - heading * behind + right * side
}

/// The places it may take, best first: its own (`wanted`), then closer to and further round the
/// player.
pub(super) fn slot_candidates(player: Vec3, wanted: Vec3) -> impl Iterator<Item = Vec3> {
    let offset = wanted - player;
    SEARCH_ANGLES.into_iter().flat_map(move |angle| {
        let turned = Quat::from_rotation_y(angle.to_radians()) * offset;
        SEARCH_DISTANCES.map(|share| player + turned * share)
    })
}

/// Metres it is off: how far beyond the tolerance from its place, or beyond `max_distance`
/// from the player, whichever is more.
pub(super) fn off_by(
    settings: &CompanionSettings,
    slot_distance: f32,
    player_distance: f32,
) -> f32 {
    (slot_distance - settings.slot_tolerance).max(player_distance - settings.max_distance)
}

fn flat_distance(a: Vec3, b: Vec3) -> f32 {
    Vec2::new(a.x - b.x, a.z - b.z).length()
}

fn suggest(
    time: Res<Time>,
    settings: Res<CompanionSettings>,
    nav: NavProjection,
    spatial: SpatialQuery,
    colliders: Query<&ColliderOf>,
    bodies: Query<&RigidBody>,
    player: Query<(Entity, &GlobalTransform, &LinearVelocity, &LookAngles), With<Player>>,
    mut companions: Query<
        (
            &GlobalTransform,
            &mut YoetzAdvisor<CompanionBehavior>,
            &mut CompanionSlot,
            Option<&ThreatMemory>,
            &mut LastScores,
            &Detail,
        ),
        With<Companion>,
    >,
) {
    let now = time.elapsed_secs();
    let player = player.single().ok();
    let is_wall = |collider: Entity| {
        let body = colliders.get(collider).map_or(collider, |of| of.body);
        bodies.get(body).is_ok_and(RigidBody::is_static)
    };
    let wall_between = |from: Vec3, to: Vec3| {
        Dir3::new(to - from).is_ok_and(|direction| {
            let filter = SpatialQueryFilter::default();
            spatial
                .cast_ray_predicate(from, direction, from.distance(to), true, &filter, &is_wall)
                .is_some()
        })
    };
    for (transform, mut advisor, mut slot, memory, mut last, detail) in &mut companions {
        // Between decisions the last one keeps running (see `npc::detail`).
        if !detail.thinks() {
            continue;
        }
        let centre = transform.translation();
        advisor.suggest(0.0, CompanionBehavior::Idle);
        let mut scores = vec![("Idle".to_owned(), Some(0.0))];
        let mut band = [None; 2];
        let mut distance = None;

        if let Some((target, player_transform, velocity, look)) = player {
            let position = player_transform.translation();
            let walking = Vec3::new(velocity.x, 0.0, velocity.z);
            if walking.length() > PLAYER_WALKING_SPEED {
                slot.heading = walking.try_normalize();
            }
            let heading = *slot.heading.get_or_insert_with(|| yaw_forward(look.yaw));
            let wanted = slot_point(position, heading, settings.slot_behind, settings.slot_side);
            let mut free = slot_candidates(position, wanted)
                .filter_map(|candidate| nav.project(candidate))
                .filter(|point| !wall_between(position, *point + Vec3::Y * WALL_CHECK_HEIGHT))
                .peekable();
            // Without a way there from here, the best place still serves `regroup`.
            let best = free.peek().copied();
            let point = free
                .find(|point| nav.reachable(centre, *point))
                .or(best)
                // Nothing free around the player: to the player themselves.
                .or_else(|| nav.project(position))
                .unwrap_or(wanted);
            let player_distance = flat_distance(centre, position);
            slot.point = Some(point);
            slot.player_distance = player_distance;

            let off = off_by(&settings, flat_distance(centre, point), player_distance);
            let follow = past_limit(BASE_SCORE, settings.follow_weight, off, 0.0);
            advisor.suggest(follow, CompanionBehavior::Follow { target });
            advisor.suggest(BASE_SCORE, CompanionBehavior::Wait { target });
            band = [Some(follow), Some(BASE_SCORE)];
            distance = Some(player_distance);
        } else {
            slot.point = None;
        }
        for (name, score) in ["Follow", "Wait"].into_iter().zip(band) {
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
                CompanionBehavior::Dodge {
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
    settings: Res<CompanionSettings>,
    mut companions: Query<
        (
            Entity,
            &CompanionSlot,
            &mut Steering,
            Option<&CompanionBehaviorFollow>,
            Option<&CompanionBehaviorWait>,
            Option<Ref<CompanionBehaviorDodge>>,
        ),
        With<Companion>,
    >,
) {
    for (entity, slot, mut steering, follow, wait, dodge) in &mut companions {
        let wanted = match (follow, slot.point) {
            (Some(_), Some(point)) => Steering {
                goal: MoveGoal::Point(point),
                throttle: settings.throttle(settings.speed_at(slot.player_distance)),
                facing: Facing::Movement,
            },
            (Some(follow), None) => Steering {
                goal: MoveGoal::Entity(follow.target),
                throttle: settings.throttle(settings.follow_speed),
                facing: Facing::Movement,
            },
            (None, _) => Steering {
                goal: MoveGoal::Stop,
                throttle: 0.0,
                facing: wait.map_or(Facing::Movement, |wait| Facing::Entity(wait.target)),
            },
        };
        steering.set_if_neq(wanted);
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

/// Where the eye looks: see the module docs.
fn aim_eye(
    time: Res<Time>,
    settings: Res<CompanionSettings>,
    player: Query<&GlobalTransform, With<Player>>,
    mut companions: Query<
        (
            &GlobalTransform,
            &LinearVelocity,
            &mut LookTarget,
            &mut Glance,
        ),
        With<Companion>,
    >,
) {
    let now = time.elapsed_secs();
    let head = player
        .single()
        .ok()
        .map(|player| player.translation() + Vec3::Y * EYE_OFFSET_STANDING);
    for (transform, velocity, mut target, mut glance) in &mut companions {
        let centre = transform.translation();
        let near_head = head.filter(|head| flat_distance(centre, *head) <= settings.look_distance);
        let driving = Vec3::new(velocity.x, 0.0, velocity.z);
        let wanted = if head.is_none() {
            None
        } else if driving.length() < DRIVING_SPEED {
            near_head
        } else {
            if now >= glance.next {
                glance.until = now + settings.glance_duration;
                glance.next = now + settings.glance_interval;
            }
            let eye = centre + Vec3::Y * (EYE_HEIGHT - BODY.float_height);
            let ahead = eye + driving.normalize() * LOOK_AHEAD;
            if now < glance.until {
                near_head.or(Some(ahead))
            } else {
                Some(ahead)
            }
        };
        target.set_if_neq(LookTarget(wanted));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_is_behind_and_to_the_right() {
        // Walking along -Z: behind is +Z, right is +X.
        let slot = slot_point(Vec3::ZERO, Vec3::NEG_Z, 1.6, 0.7);
        assert!((slot - Vec3::new(0.7, 0.0, 1.6)).length() < 1e-6);
        // Walking along +X: behind is -X, right is +Z.
        let slot = slot_point(Vec3::ZERO, Vec3::X, 2.0, 1.0);
        assert!((slot - Vec3::new(-2.0, 0.0, 1.0)).length() < 1e-6);
    }

    #[test]
    fn its_own_place_comes_first_and_the_others_stay_near_the_player() {
        let player = Vec3::new(3.0, 1.0, -2.0);
        let wanted = slot_point(player, Vec3::NEG_Z, 1.6, 0.7);
        let candidates: Vec<Vec3> = slot_candidates(player, wanted).collect();
        assert!(candidates[0].distance(wanted) < 1e-5);
        let reach = player.distance(wanted) + 1e-4;
        for candidate in &candidates {
            assert!(candidate.distance(player) <= reach);
            assert!((candidate.y - player.y).abs() < 1e-5);
        }
        // The first place on another bearing is behind the player (+Z), to the left (-X).
        let turned = candidates[SEARCH_DISTANCES.len()];
        assert!(turned.z > player.z && turned.x < player.x);
    }

    #[test]
    fn yaw_zero_looks_along_minus_z() {
        assert!((yaw_forward(0.0) - Vec3::NEG_Z).length() < 1e-6);
        assert!((yaw_forward(std::f32::consts::FRAC_PI_2) - Vec3::NEG_X).length() < 1e-6);
    }

    #[test]
    fn follows_when_off_its_place_or_far_from_the_player() {
        let settings = CompanionSettings::default();
        let follows = |slot: f32, player: f32| {
            past_limit(
                BASE_SCORE,
                settings.follow_weight,
                off_by(&settings, slot, player),
                0.0,
            ) > BASE_SCORE + settings.consistency_bonus
        };
        assert!(!follows(0.2, 1.8), "at its place: waits");
        assert!(follows(2.0, 2.0), "away from its place: follows");
        assert!(follows(0.2, 5.0), "far from the player: follows");
    }
}
