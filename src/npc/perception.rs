//! What NPCs notice. For now only props flying at them.
//!
//! A prop is a threat when it moves faster than `threat_min_speed`, would pass the NPC's body
//! centre closer than `threat_miss_distance` within `threat_horizon` (straight-line
//! extrapolation; gravity is ignored over such short times) and is inside the NPC's field of
//! view (`vision_half_angle` around its forward direction). Every threat is remembered with the
//! time it was first noticed, so the brain can wait out the reaction time, and whether it has
//! already been dodged, so one throw causes one dodge.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::Npc;
use super::settings::AiSettings;
use crate::props::Prop;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<ThreatMemory>()
        .add_systems(FixedUpdate, notice_threats.in_set(PerceptionSystems));
}

/// Perception runs before the brain makes its suggestions.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct PerceptionSystems;

/// The props an NPC currently sees flying at it.
#[derive(Component, Reflect, Debug, Default, Clone)]
#[reflect(Component)]
pub struct ThreatMemory {
    pub threats: Vec<TrackedThreat>,
}

/// One prop flying at an NPC.
#[derive(Reflect, Debug, Clone, Copy, PartialEq)]
pub struct TrackedThreat {
    /// The prop.
    pub prop: Entity,
    /// When it was first noticed (seconds of game time).
    pub noticed_at: f32,
    /// Its velocity right now (m/s).
    pub velocity: Vec3,
    /// Where its flight path comes closest to the NPC's body centre.
    pub closest_point: Vec3,
    /// Time until it gets there (s).
    pub time_to_closest: f32,
    /// Whether the NPC has already dodged it.
    pub dodged: bool,
}

/// Where a straight flight path comes closest to `target`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Approach {
    /// Time until the closest point (s); negative if it lies behind.
    pub time: f32,
    /// The closest point on the path.
    pub point: Vec3,
    /// Distance between that point and `target` (m).
    pub miss: f32,
}

/// Closest approach of a point moving from `position` with `velocity` to `target`.
pub(super) fn closest_approach(position: Vec3, velocity: Vec3, target: Vec3) -> Approach {
    let speed_squared = velocity.length_squared();
    let time = if speed_squared > f32::EPSILON {
        (target - position).dot(velocity) / speed_squared
    } else {
        0.0
    };
    let point = position + velocity * time;
    Approach {
        time,
        point,
        miss: point.distance(target),
    }
}

/// Whether `point` lies within `half_angle` (rad) of the horizontal `forward` direction, seen
/// from `eye`. Only the horizontal directions count, so a prop thrown from above or below is
/// still seen.
pub(super) fn in_view(eye: Vec3, forward: Vec3, half_angle: f32, point: Vec3) -> bool {
    let to_point = Vec3::new(point.x - eye.x, 0.0, point.z - eye.z);
    let forward = Vec3::new(forward.x, 0.0, forward.z);
    match (to_point.try_normalize(), forward.try_normalize()) {
        (Some(to_point), Some(forward)) => to_point.dot(forward) >= half_angle.cos(),
        // Right on top of the NPC: it notices.
        _ => true,
    }
}

fn notice_threats(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<AiSettings>,
    mut npcs: Query<(Entity, &GlobalTransform, Option<&mut ThreatMemory>), With<Npc>>,
    props: Query<(Entity, &GlobalTransform, &LinearVelocity), With<Prop>>,
) {
    let now = time.elapsed_secs();
    for (npc, transform, memory) in &mut npcs {
        let centre = transform.translation();
        let forward = transform.forward().as_vec3();
        let mut next = Vec::new();
        let previous = memory.as_ref().map(|m| m.threats.as_slice()).unwrap_or(&[]);
        for (prop, prop_transform, velocity) in &props {
            let velocity = velocity.0;
            if velocity.length() < settings.threat_min_speed {
                continue;
            }
            let position = prop_transform.translation();
            let approach = closest_approach(position, velocity, centre);
            let heading_here = approach.time > 0.0 && approach.time <= settings.threat_horizon;
            if !heading_here || approach.miss > settings.threat_miss_distance {
                continue;
            }
            let known = previous.iter().find(|threat| threat.prop == prop);
            // Once noticed, a threat stays noticed even if it leaves the field of view.
            if known.is_none() && !in_view(centre, forward, settings.vision_half_angle, position) {
                continue;
            }
            next.push(TrackedThreat {
                prop,
                noticed_at: known.map_or(now, |threat| threat.noticed_at),
                velocity,
                closest_point: approach.point,
                time_to_closest: approach.time,
                dodged: known.is_some_and(|threat| threat.dodged),
            });
        }
        match memory {
            Some(mut memory) => {
                if memory.threats != next {
                    memory.threats = next;
                }
            }
            None => {
                commands.entity(npc).insert(ThreatMemory { threats: next });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    #[test]
    fn closest_approach_of_a_direct_hit() {
        let approach = closest_approach(
            Vec3::new(0.0, 1.0, 10.0),
            Vec3::new(0.0, 0.0, -5.0),
            Vec3::Y,
        );
        assert!((approach.time - 2.0).abs() < 1e-5);
        assert!(approach.miss < 1e-5);
    }

    #[test]
    fn closest_approach_of_a_near_miss() {
        let approach = closest_approach(
            Vec3::new(0.5, 1.0, 10.0),
            Vec3::new(0.0, 0.0, -10.0),
            Vec3::Y,
        );
        assert!((approach.time - 1.0).abs() < 1e-5);
        assert!((approach.miss - 0.5).abs() < 1e-5);
        assert!(approach.point.distance(Vec3::new(0.5, 1.0, 0.0)) < 1e-5);
    }

    #[test]
    fn a_prop_flying_away_lies_behind() {
        let approach =
            closest_approach(Vec3::new(0.0, 1.0, 5.0), Vec3::new(0.0, 0.0, 5.0), Vec3::Y);
        assert!(approach.time < 0.0);
    }

    #[test]
    fn field_of_view() {
        let eye = Vec3::ZERO;
        let half = FRAC_PI_2 / 2.0;
        assert!(in_view(eye, Vec3::NEG_Z, half, Vec3::new(0.0, 3.0, -5.0)));
        assert!(in_view(eye, Vec3::NEG_Z, half, Vec3::new(2.0, 0.0, -5.0)));
        assert!(!in_view(eye, Vec3::NEG_Z, half, Vec3::new(5.0, 0.0, -1.0)));
        assert!(!in_view(eye, Vec3::NEG_Z, half, Vec3::new(0.0, 0.0, 5.0)));
    }
}
