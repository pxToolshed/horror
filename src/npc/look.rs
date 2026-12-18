//! Turns an NPC's head (or turret) towards a point, on top of its animation.
//!
//! A kind gives its NPC a [`LookRig`] once the model is there: a node that turns about its own Y
//! axis (yaw) and a node below it that tilts about its X axis (pitch); upstruct models look
//! along +Z. Every frame, after the animation and before the transforms are propagated, the two
//! nodes are turned towards [`LookTarget`]. The turn is blended in and out with the target, so
//! the animation's own head motion (a searching look while idle) plays whenever there is
//! nothing to look at. The rig turns at a limited speed, like a servo.

use std::f32::consts::PI;

use bevy::app::AnimationSystems;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::detail::Detail;

/// How fast the look is blended in and out (share per second, higher = faster).
const BLEND_SPEED: f32 = 4.0;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<LookTarget>()
        .register_type::<LookRig>()
        .add_systems(
            PostUpdate,
            (
                // A clip that does not move the nodes leaves them alone; without this they
                // would keep the last look after it fades out.
                reset_rigs.before(AnimationSystems),
                turn_rigs
                    .after(AnimationSystems)
                    .before(TransformSystems::Propagate),
            ),
        );
}

/// The world point an NPC looks at; `None`: nothing, the animation decides.
#[derive(Component, Reflect, Debug, Clone, Copy, Default, PartialEq)]
#[reflect(Component)]
pub struct LookTarget(pub Option<Vec3>);

/// The nodes of an NPC's model that turn to look, and where they currently point.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
pub struct LookRig {
    /// Turns about its own Y axis.
    pub yaw_node: Entity,
    /// Below `yaw_node`; tilts about its own X axis.
    pub pitch_node: Entity,
    /// Highest tilt up or down (rad).
    pub max_pitch: f32,
    /// Highest turning speed (rad/s).
    pub turn_speed: f32,
    /// Current turn about Y relative to the parent (rad).
    pub yaw: f32,
    /// Current tilt, positive upwards (rad).
    pub pitch: f32,
    /// How much of the look shows over the animation (0 to 1).
    pub weight: f32,
    /// The nodes' rotations in the model's rest pose.
    pub yaw_rest: Quat,
    pub pitch_rest: Quat,
}

impl LookRig {
    /// A rig of two nodes in their rest pose.
    pub fn new(
        (yaw_node, yaw_rest): (Entity, Quat),
        (pitch_node, pitch_rest): (Entity, Quat),
        max_pitch: f32,
        turn_speed: f32,
    ) -> Self {
        Self {
            yaw_node,
            pitch_node,
            max_pitch,
            turn_speed,
            yaw: 0.0,
            pitch: 0.0,
            weight: 0.0,
            yaw_rest,
            pitch_rest,
        }
    }
}

fn reset_rigs(rigs: Query<&LookRig>, mut transforms: Query<&mut Transform>) {
    for rig in &rigs {
        for (node, rest) in [
            (rig.yaw_node, rig.yaw_rest),
            (rig.pitch_node, rig.pitch_rest),
        ] {
            if let Ok(mut transform) = transforms.get_mut(node) {
                transform.rotation = rest;
            }
        }
    }
}

/// Yaw (about +Y, 0 = along +Z) and upward pitch of a direction given in the yaw node's parent
/// frame.
pub(super) fn yaw_pitch(direction: Vec3) -> (f32, f32) {
    let yaw = direction.x.atan2(direction.z);
    let horizontal = Vec2::new(direction.x, direction.z).length();
    let pitch = direction.y.atan2(horizontal);
    (yaw, pitch)
}

/// Moves `from` towards `to` (radians) along the shorter way by at most `step`.
fn approach_angle(from: f32, to: f32, step: f32) -> f32 {
    let difference = (to - from + PI).rem_euclid(2.0 * PI) - PI;
    from + difference.clamp(-step, step)
}

fn turn_rigs(
    time: Res<Time>,
    mut npcs: Query<(&LookTarget, &mut LookRig, &Detail)>,
    parents: Query<&ChildOf>,
    globals: Query<&GlobalTransform>,
    mut transforms: Query<&mut Transform>,
) {
    let dt = time.delta_secs();
    for (target, mut rig, detail) in &mut npcs {
        // Away from the player the head rests (see `detail`).
        if !detail.is_near() {
            continue;
        }
        let goal_weight = if target.0.is_some() { 1.0 } else { 0.0 };
        rig.weight += (goal_weight - rig.weight).clamp(-BLEND_SPEED * dt, BLEND_SPEED * dt);
        if rig.weight <= 0.0 {
            continue;
        }
        // Frames from the last propagation; a frame late is not visible at servo speeds.
        let Ok(parent) = parents.get(rig.yaw_node).map(ChildOf::parent) else {
            continue;
        };
        let (Ok(parent_global), Ok(eye)) = (globals.get(parent), globals.get(rig.pitch_node))
        else {
            continue;
        };
        if let Some(point) = target.0 {
            let local = parent_global
                .affine()
                .inverse()
                .transform_vector3(point - eye.translation());
            if local.length_squared() > 1e-6 {
                let (yaw, pitch) = yaw_pitch(local);
                let step = rig.turn_speed * dt;
                rig.yaw = approach_angle(rig.yaw, yaw, step);
                let pitch = pitch.clamp(-rig.max_pitch, rig.max_pitch);
                rig.pitch = approach_angle(rig.pitch, pitch, step);
            }
        }
        let weight = rig.weight.clamp(0.0, 1.0);
        let yaw_rotation = Quat::from_rotation_y(rig.yaw);
        // Tilting +Z up is a negative turn about X.
        let pitch_rotation = Quat::from_rotation_x(-rig.pitch);
        if let Ok(mut transform) = transforms.get_mut(rig.yaw_node) {
            transform.rotation = transform.rotation.slerp(yaw_rotation, weight);
        }
        if let Ok(mut transform) = transforms.get_mut(rig.pitch_node) {
            transform.rotation = transform.rotation.slerp(pitch_rotation, weight);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaw_and_pitch_of_directions() {
        let (yaw, pitch) = yaw_pitch(Vec3::Z);
        assert!(yaw.abs() < 1e-6 && pitch.abs() < 1e-6);
        let (yaw, _) = yaw_pitch(Vec3::X);
        assert!((yaw - PI / 2.0).abs() < 1e-6);
        let (_, pitch) = yaw_pitch(Vec3::new(0.0, 1.0, 1.0));
        assert!((pitch - PI / 4.0).abs() < 1e-6);
    }

    #[test]
    fn tilting_up_raises_the_view() {
        // The rotation used for a positive pitch turns +Z upwards.
        let up = Quat::from_rotation_x(-0.5) * Vec3::Z;
        assert!(up.y > 0.0);
    }

    #[test]
    fn angles_approach_the_short_way() {
        let next = approach_angle(PI - 0.1, -PI + 0.1, 0.05);
        assert!(next > PI - 0.1);
        assert!((approach_angle(0.0, 1.0, 0.25) - 0.25).abs() < 1e-6);
        assert!((approach_angle(0.0, 0.1, 0.25) - 0.1).abs() < 1e-6);
    }
}
