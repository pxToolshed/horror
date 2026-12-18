//! Carries out what an NPC's brain wants ([`Steering`]) through its Tnua controller.
//!
//! - [`MoveGoal::Entity`] and [`MoveGoal::Point`] follow the navmesh path there
//!   (`bevy_landmass`); without a path (no navmesh yet, off the navmesh) the NPC goes straight.
//! - [`MoveGoal::Away`] backs straight away from an entity; walls stop it like they stop the
//!   player.
//! - [`DodgeRequest`]: a quick step to the side ([`TnuaBuiltinDash`]); if a wall is in the way
//!   on that side, the other side is taken.
//!
//! [`Facing`] says where the body turns.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_landmass::prelude::*;
use bevy_tnua::builtins::TnuaBuiltinDash;
use bevy_tnua::prelude::*;

use super::Npc;
use super::body::{BodyShape, NpcScheme};
use super::perception::ThreatMemory;
use crate::props::Prop;

/// A point goal has to move at least this far before the path is planned anew (m).
const RETARGET_DISTANCE: f32 = 0.3;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<Steering>()
        .register_type::<DodgeRequest>()
        .add_systems(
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

/// What an NPC wants to do with its body. The kind's brain writes it, `motion` carries it out.
#[derive(Component, Reflect, Debug, Clone, Default, PartialEq)]
#[reflect(Component)]
pub struct Steering {
    pub goal: MoveGoal,
    /// Share of the controller's top speed (0 to 1).
    pub throttle: f32,
    pub facing: Facing,
}

/// Where an NPC goes.
#[derive(Reflect, Debug, Clone, Copy, Default, PartialEq)]
pub enum MoveGoal {
    /// Stand still.
    #[default]
    Stop,
    /// Go to an entity along the navmesh.
    Entity(Entity),
    /// Go to a point along the navmesh.
    Point(Vec3),
    /// Back straight away from an entity.
    Away(Entity),
}

/// Where an NPC's body turns.
#[derive(Reflect, Debug, Clone, Copy, Default, PartialEq)]
pub enum Facing {
    /// Towards where it is going; keeps its direction while standing.
    #[default]
    Movement,
    /// Towards an entity.
    Entity(Entity),
    /// Towards a point.
    Point(Vec3),
}

/// A quick step to the side, away from a flying prop. Inserted by the kind's brain; `motion`
/// performs it once and marks the threat as dodged.
#[derive(Component, Reflect, Debug, Clone, Copy)]
#[reflect(Component)]
pub struct DodgeRequest {
    pub threat: Entity,
    /// Horizontal unit direction of the step.
    pub away: Vec3,
    /// Length of the step (m).
    pub distance: f32,
}

/// The landmass agent plans a path only while the goal is somewhere to go to.
fn set_path_target(mut npcs: Query<(&Steering, &mut AgentTarget3d), With<Npc>>) {
    for (steering, mut target) in &mut npcs {
        let wanted = match steering.goal {
            MoveGoal::Entity(entity) => AgentTarget3d::Entity(entity),
            MoveGoal::Point(point) => AgentTarget3d::Point(point),
            MoveGoal::Stop | MoveGoal::Away(_) => AgentTarget3d::None,
        };
        let same = match (&*target, &wanted) {
            (AgentTarget3d::None, AgentTarget3d::None) => true,
            (AgentTarget3d::Entity(a), AgentTarget3d::Entity(b)) => a == b,
            // A point that only moved a little (a follow slot) keeps the old target, so the
            // path is not planned anew every frame.
            (AgentTarget3d::Point(a), AgentTarget3d::Point(b)) => {
                a.distance(*b) < RETARGET_DISTANCE
            }
            _ => false,
        };
        if !same {
            *target = wanted;
        }
    }
}

/// Landmass steers around other agents with their real velocity.
fn report_velocity(mut agents: Query<(&mut Velocity3d, &LinearVelocity), With<Npc>>) {
    for (mut reported, velocity) in &mut agents {
        reported.velocity = velocity.0;
    }
}

/// Horizontal unit direction from `from` to `to`, if they are apart.
pub(super) fn flat_direction(from: Vec3, to: Vec3) -> Option<Vec3> {
    Vec3::new(to.x - from.x, 0.0, to.z - from.z).try_normalize()
}

fn feed_controller(
    mut commands: Commands,
    spatial: SpatialQuery,
    positions: Query<&GlobalTransform>,
    props: Query<(), With<Prop>>,
    colliders: Query<&ColliderOf>,
    mut npcs: Query<
        (
            Entity,
            &Steering,
            &BodyShape,
            &mut TnuaController<NpcScheme>,
            Option<&AgentDesiredVelocity3d>,
            Option<&AgentState>,
            Option<&DodgeRequest>,
            Option<&mut ThreatMemory>,
        ),
        With<Npc>,
    >,
) {
    for (entity, steering, shape, mut controller, desired_velocity, agent_state, dodge, memory) in
        &mut npcs
    {
        let Ok(centre) = positions.get(entity).map(GlobalTransform::translation) else {
            continue;
        };
        controller.initiate_action_feeding();
        let position_of = |target: Entity| positions.get(target).ok().map(|t| t.translation());

        let straight = match steering.goal {
            MoveGoal::Stop => None,
            MoveGoal::Entity(target) | MoveGoal::Away(target) => {
                position_of(target).and_then(|p| flat_direction(centre, p))
            }
            MoveGoal::Point(point) => flat_direction(centre, point),
        };
        let direction = match steering.goal {
            MoveGoal::Stop => None,
            MoveGoal::Away(_) => straight.map(|d| -d),
            MoveGoal::Entity(_) | MoveGoal::Point(_) => {
                let path = desired_velocity
                    .filter(|_| agent_state == Some(&AgentState::Moving))
                    .and_then(|velocity| {
                        Vec3::new(velocity.velocity().x, 0.0, velocity.velocity().z).try_normalize()
                    });
                // Arrived at a point: stand instead of creeping onto it. (An entity goal keeps
                // pushing on; the brain decides when it is close enough.)
                let arrived = matches!(steering.goal, MoveGoal::Point(_))
                    && agent_state == Some(&AgentState::ReachedTarget);
                if arrived { None } else { path.or(straight) }
            }
        };
        let motion = direction.unwrap_or(Vec3::ZERO) * steering.throttle.clamp(0.0, 1.0);

        let facing = match steering.facing {
            Facing::Movement => direction.filter(|_| steering.throttle > 0.0),
            Facing::Entity(target) => position_of(target).and_then(|p| flat_direction(centre, p)),
            Facing::Point(point) => flat_direction(centre, point),
        };
        controller.basis = TnuaBuiltinWalk {
            desired_motion: motion,
            desired_forward: facing.and_then(|dir| Dir3::new(dir).ok()),
        };

        let Some(dodge) = dodge else {
            continue;
        };
        commands.entity(entity).remove::<DodgeRequest>();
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
            dodge.distance + shape.0.radius,
        );
        controller.action_trigger(NpcScheme::Dodge(TnuaBuiltinDash {
            displacement: away * dodge.distance,
            desired_forward: facing.and_then(|dir| Dir3::new(dir).ok()),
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

/// `preferred`, unless a wall is closer on that side than on the other one within `reach`.
/// Props don't count; the NPC shoves them aside.
fn free_side(
    spatial: &SpatialQuery,
    npc: Entity,
    is_prop: &dyn Fn(Entity) -> bool,
    centre: Vec3,
    preferred: Vec3,
    reach: f32,
) -> Vec3 {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_direction_ignores_height() {
        let dir = flat_direction(Vec3::ZERO, Vec3::new(3.0, 5.0, 4.0)).unwrap();
        assert!((dir - Vec3::new(0.6, 0.0, 0.8)).length() < 1e-6);
        assert!(flat_direction(Vec3::ZERO, Vec3::Y).is_none());
    }
}
