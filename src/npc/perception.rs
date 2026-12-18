//! What NPCs notice. For now only props flying at them.
//!
//! A prop is a threat when it moves faster than `threat_min_speed`, would pass the NPC's body
//! centre closer than `threat_miss_distance` within `threat_horizon` (straight-line
//! extrapolation; gravity is ignored over such short times) and is inside the NPC's field of
//! view (`vision_half_angle` around its forward direction). Every threat is remembered with the
//! time it was first noticed, so the brain can wait out the reaction time, and whether it has
//! already been dodged, so one throw causes one dodge.
//!
//! The thresholds are per NPC ([`Perception`]); each kind's settings fill them in.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::Npc;
use super::detail::Detail;
use crate::props::Prop;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<ThreatMemory>()
        .register_type::<Perception>()
        .add_systems(FixedUpdate, notice_threats.in_set(PerceptionSystems));
}

/// Perception runs before the brain makes its suggestions.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct PerceptionSystems;

/// What an NPC notices. Units: metres, seconds, radians.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
pub struct Perception {
    /// A prop counts as a threat only when it flies at least this fast (m/s).
    pub threat_min_speed: f32,
    /// A prop counts as a threat only when its flight path would pass the body centre closer
    /// than this (m).
    pub threat_miss_distance: f32,
    /// A prop counts as a threat only when it would arrive within this time (s).
    pub threat_horizon: f32,
    /// Half the opening angle of the cone in which flying props are noticed (rad).
    pub vision_half_angle: f32,
}

impl Default for Perception {
    fn default() -> Self {
        Self {
            threat_min_speed: 4.0,
            threat_miss_distance: 1.0,
            threat_horizon: 1.5,
            vision_half_angle: 1.05,
        }
    }
}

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

fn notice_threats(
    mut commands: Commands,
    time: Res<Time>,
    mut npcs: Query<
        (
            Entity,
            &GlobalTransform,
            &Perception,
            &Detail,
            Option<&mut ThreatMemory>,
        ),
        With<Npc>,
    >,
    props: Query<(Entity, &GlobalTransform, &LinearVelocity), With<Prop>>,
) {
    let now = time.elapsed_secs();
    for (npc, transform, settings, detail, memory) in &mut npcs {
        // Threats only matter up close (see `detail`).
        if !detail.is_near() {
            continue;
        }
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

    #[test]
    fn dodge_goes_to_the_side_the_prop_misses_on() {
        // Prop flies along -Z and passes to the left (-X) of the NPC: step right (+X).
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
