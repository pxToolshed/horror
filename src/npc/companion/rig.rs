//! The moving parts of MOTTE-07's model, found by their node names in upstruct:
//!
//! - `Radar` (turns about Y) and `Optik` (tilts about X): the eye turret, a [`LookRig`]
//! - `Rad_L` and `Rad_R`: the wheels, turned to match the real speed over the floor (the
//!   driving clip's own wheel turn is overridden), so they never slide
//! - the spotlight in the eye (`Motte_Eye`): dimmed to `eye_light` of its modelled brightness and
//!   kept out of the volumetric fog (cheaper, and it does not light up the whole room)

use std::f32::consts::TAU;

use avian3d::prelude::*;
use bevy::app::AnimationSystems;
use bevy::light::VolumetricLight;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::super::look::LookRig;
use super::super::model::NpcModelReady;
use super::Companion;
use super::settings::CompanionSettings;

const YAW_NODE: &str = "Radar";
const PITCH_NODE: &str = "Optik";
const WHEEL_NODES: [&str; 2] = ["Rad_L", "Rad_R"];
/// Radius of the wheels including the tread (m), measured in upstruct.
const WHEEL_RADIUS: f32 = 0.072;

pub(super) fn plugin(app: &mut App) {
    app.add_observer(rig_model).add_systems(
        PostUpdate,
        (
            turn_wheels
                .after(AnimationSystems)
                .before(TransformSystems::Propagate),
            dim_eye_light,
            tune_look_rig,
        ),
    );
}

/// The eye's turning limits follow the settings (the AI panel changes them live).
fn tune_look_rig(settings: Res<CompanionSettings>, mut rigs: Query<&mut LookRig, With<Companion>>) {
    if !settings.is_changed() {
        return;
    }
    for mut rig in &mut rigs {
        rig.max_pitch = settings.max_look_pitch;
        rig.turn_speed = settings.look_turn_speed;
    }
}

/// On MOTTE-07: its wheel nodes and how far they have turned.
#[derive(Component, Debug, Clone)]
struct Wheels {
    nodes: Vec<Entity>,
    /// Turn about the axle (rad), positive rolling forward.
    angle: f32,
}

/// On the eye's spotlight: its brightness as modelled.
#[derive(Component, Debug, Clone, Copy)]
struct EyeLight {
    modelled: f32,
}

fn rig_model(
    ready: On<NpcModelReady>,
    mut commands: Commands,
    settings: Res<CompanionSettings>,
    companions: Query<(), With<Companion>>,
    children: Query<&Children>,
    names: Query<&Name>,
    transforms: Query<&Transform>,
    spots: Query<&SpotLight>,
) {
    let npc = ready.entity;
    if !companions.contains(npc) {
        return;
    }
    let find = |wanted: &str| {
        let node = children
            .iter_descendants(ready.scene)
            .find(|entity| names.get(*entity).is_ok_and(|name| name.as_str() == wanted));
        if node.is_none() {
            warn!("MOTTE-07: no '{wanted}' node in the model");
        }
        node
    };
    let rest = |node: Entity| transforms.get(node).map_or(Quat::IDENTITY, |t| t.rotation);

    if let (Some(yaw), Some(pitch)) = (find(YAW_NODE), find(PITCH_NODE)) {
        commands.entity(npc).insert(LookRig::new(
            (yaw, rest(yaw)),
            (pitch, rest(pitch)),
            settings.max_look_pitch,
            settings.look_turn_speed,
        ));
    }
    let wheels: Vec<Entity> = WHEEL_NODES.into_iter().filter_map(find).collect();
    commands.entity(npc).insert(Wheels {
        nodes: wheels,
        angle: 0.0,
    });
    for light in children.iter_descendants(ready.scene) {
        if let Ok(spot) = spots.get(light) {
            commands.entity(light).insert(EyeLight {
                modelled: spot.intensity,
            });
        }
    }
}

/// Turns the wheels by the distance driven forward.
fn turn_wheels(
    time: Res<Time>,
    mut companions: Query<(&GlobalTransform, &LinearVelocity, &mut Wheels), With<Companion>>,
    mut transforms: Query<&mut Transform>,
) {
    let dt = time.delta_secs();
    for (transform, velocity, mut wheels) in &mut companions {
        let forward_speed = velocity.0.dot(transform.forward().as_vec3());
        wheels.angle = (wheels.angle + forward_speed / WHEEL_RADIUS * dt).rem_euclid(TAU);
        // upstruct models face +Z: rolling forward turns the wheel's top towards +Z, a positive
        // turn about X.
        let rotation = Quat::from_rotation_x(wheels.angle);
        for &node in &wheels.nodes {
            if let Ok(mut wheel) = transforms.get_mut(node) {
                wheel.rotation = rotation;
            }
        }
    }
}

/// Dims the eye's spotlight and keeps it out of the volumetric fog.
fn dim_eye_light(
    mut commands: Commands,
    settings: Res<CompanionSettings>,
    mut lights: Query<(Entity, Ref<EyeLight>, &mut SpotLight, Has<VolumetricLight>)>,
) {
    for (entity, eye, mut spot, volumetric) in &mut lights {
        if volumetric {
            commands.entity(entity).remove::<VolumetricLight>();
        }
        if settings.is_changed() || eye.is_added() {
            spot.intensity = eye.modelled * settings.eye_light.max(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rolling_forward_lifts_the_front_of_the_wheel_top() {
        use bevy::prelude::*;
        // The top of the wheel (+Y) moves towards +Z (the model's front) for a small positive
        // turn about X.
        let top = Quat::from_rotation_x(0.1) * Vec3::Y;
        assert!(top.z > 0.0);
    }
}
