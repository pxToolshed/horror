//! Carries the brain's decision out through the NPC's Tnua controller.
//!
//! - `Approach`: follows the navmesh path to the player (`bevy_landmass`); without a path
//!   (no navmesh yet, off the navmesh) it walks straight at the player.
//! - `Hold`: stands still.
//! - `Retreat`: backs straight away from the player; walls stop it like they stop the player.
//! - `Dodge`: a quick step to the side ([`TnuaBuiltinDash`]); if a wall is in the way on that
//!   side, the other side is taken.
//!
//! The stalker always turns to face the player.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_landmass::prelude::*;
use bevy_tnua::builtins::TnuaBuiltinDash;
use bevy_tnua::prelude::*;

use super::brain::{StalkerBehaviorApproach, StalkerBehaviorDodge, StalkerBehaviorRetreat};
use super::perception::ThreatMemory;
use super::settings::AiSettings;
use super::{CAPSULE_RADIUS, NpcScheme, Stalker};
use crate::player::Player;
use crate::props::Prop;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (set_path_target, feed_controller)
            .chain()
            .in_set(TnuaUserControlsSystems),
    )
    .add_systems(
        FixedPreUpdate,
        report_velocity.before(LandmassSystems::SyncValues),
    );
}

/// The landmass agent walks to the player only while approaching.
fn set_path_target(
    mut stalkers: Query<(&mut AgentTarget3d, Option<&StalkerBehaviorApproach>), With<Stalker>>,
) {
    for (mut target, approach) in &mut stalkers {
        let wanted = match approach {
            Some(approach) => AgentTarget3d::Entity(approach.target),
            None => AgentTarget3d::None,
        };
        let same = matches!(
            (&*target, &wanted),
            (AgentTarget3d::None, AgentTarget3d::None)
        ) || matches!(
            (&*target, &wanted),
            (AgentTarget3d::Entity(a), AgentTarget3d::Entity(b)) if a == b
        );
        if !same {
            *target = wanted;
        }
    }
}

/// Landmass steers around other agents with their real velocity.
fn report_velocity(mut agents: Query<(&mut Velocity3d, &LinearVelocity), With<Stalker>>) {
    for (mut reported, velocity) in &mut agents {
        reported.velocity = velocity.0;
    }
}

/// Horizontal unit direction from `from` to `to`, if they are apart.
fn flat_direction(from: Vec3, to: Vec3) -> Option<Vec3> {
    Vec3::new(to.x - from.x, 0.0, to.z - from.z).try_normalize()
}

fn feed_controller(
    settings: Res<AiSettings>,
    spatial: SpatialQuery,
    player: Query<&GlobalTransform, With<Player>>,
    props: Query<(), With<Prop>>,
    colliders: Query<&ColliderOf>,
    mut stalkers: Query<
        (
            Entity,
            &GlobalTransform,
            &mut TnuaController<NpcScheme>,
            Option<&AgentDesiredVelocity3d>,
            Option<&AgentState>,
            Option<&StalkerBehaviorApproach>,
            Option<&StalkerBehaviorRetreat>,
            Option<Ref<StalkerBehaviorDodge>>,
            Option<&mut ThreatMemory>,
        ),
        With<Stalker>,
    >,
) {
    let player = player.single().ok().map(GlobalTransform::translation);
    for (
        entity,
        transform,
        mut controller,
        desired_velocity,
        agent_state,
        approach,
        retreat,
        dodge,
        memory,
    ) in &mut stalkers
    {
        controller.initiate_action_feeding();
        let centre = transform.translation();
        let to_player = player.and_then(|player| flat_direction(centre, player));
        let facing = to_player.and_then(|dir| Dir3::new(dir).ok());

        let motion = if approach.is_some() {
            let path = desired_velocity
                .filter(|_| agent_state == Some(&AgentState::Moving))
                .and_then(|velocity| {
                    Vec3::new(velocity.velocity().x, 0.0, velocity.velocity().z).try_normalize()
                });
            path.or(to_player).unwrap_or(Vec3::ZERO)
        } else if retreat.is_some() {
            -to_player.unwrap_or(Vec3::ZERO) * settings.retreat_factor()
        } else {
            // Hold, Idle and the moment of a dodge (the dash moves the body itself).
            Vec3::ZERO
        };
        controller.basis = TnuaBuiltinWalk {
            desired_motion: motion,
            desired_forward: facing,
        };

        let Some(dodge) = dodge else {
            continue;
        };
        if !dodge.is_added() {
            continue;
        }
        let is_prop = |collider: Entity| {
            let body = colliders.get(collider).map_or(collider, |of| of.body);
            props.contains(body)
        };
        let away = free_side(
            &spatial,
            entity,
            &is_prop,
            centre,
            dodge.away,
            settings.dodge_distance,
        );
        controller.action_trigger(NpcScheme::Dodge(TnuaBuiltinDash {
            displacement: away * settings.dodge_distance,
            desired_forward: facing,
            allow_in_air: false,
        }));
        if let Some(mut memory) = memory
            && let Some(threat) = memory
                .threats
                .iter_mut()
                .find(|threat| threat.prop == dodge.threat)
        {
            threat.dodged = true;
        }
    }
}

/// `preferred`, unless a wall is closer on that side than on the other one within `distance`.
/// Props don't count; the stalker shoves them aside.
fn free_side(
    spatial: &SpatialQuery,
    npc: Entity,
    is_prop: &dyn Fn(Entity) -> bool,
    centre: Vec3,
    preferred: Vec3,
    distance: f32,
) -> Vec3 {
    let reach = distance + CAPSULE_RADIUS;
    let filter = SpatialQueryFilter::from_excluded_entities([npc]);
    let room = |direction: Vec3| {
        let Ok(dir) = Dir3::new(direction) else {
            return 0.0;
        };
        spatial
            .cast_ray_predicate(centre, dir, reach, true, &filter, &|hit| !is_prop(hit))
            .map_or(reach, |hit| hit.distance)
    };
    let ahead = room(preferred);
    if ahead >= reach {
        return preferred;
    }
    if room(-preferred) > ahead {
        -preferred
    } else {
        preferred
    }
}
