//! The physics body every NPC gets: a capsule that floats above the floor on a Tnua
//! controller (like the player), a landmass agent for paths, sized per kind.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_landmass::prelude::*;
use bevy_tnua::builtins::TnuaBuiltinDash;
use bevy_tnua::prelude::*;
use bevy_tnua_avian3d::prelude::*;

use super::Npc;
use super::navigation::NavWorld;
use super::spawn::{SpawnNpc, SpawnedFrom};

/// Extra height above the float height at which an NPC starts, so the body never starts
/// inside the floor.
const SPAWN_MARGIN: f32 = 0.2;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<BodyShape>()
        .add_plugins(TnuaControllerPlugin::<NpcScheme>::new(FixedUpdate));
}

/// Dimensions of a kind's body in metres.
#[derive(Reflect, Debug, Clone, Copy, PartialEq)]
pub struct NpcBody {
    /// Capsule radius.
    pub radius: f32,
    /// Half the length of the capsule's straight part.
    pub half_length: f32,
    /// Distance from the capsule centre to the floor when standing. Must exceed radius plus
    /// half length; the gap below the capsule is the highest step the body walks up.
    pub float_height: f32,
}

impl NpcBody {
    /// Highest step the body walks up (m): the gap below the floating capsule.
    pub const fn climb(&self) -> f32 {
        self.float_height - self.half_length - self.radius
    }

    /// Height of the capsule's top above the floor (m).
    pub const fn height(&self) -> f32 {
        self.float_height + self.half_length + self.radius
    }
}

/// On every NPC: its body's dimensions.
#[derive(Component, Reflect, Debug, Clone, Copy)]
#[reflect(Component)]
pub struct BodyShape(pub NpcBody);

/// Movements an NPC's Tnua controller can perform.
#[derive(TnuaScheme)]
#[scheme(basis = TnuaBuiltinWalk)]
pub enum NpcScheme {
    /// A quick step to the side.
    Dodge(TnuaBuiltinDash),
}

/// What the body of a new NPC is made of besides its kind's marker.
pub(super) struct BodySpec {
    pub body: NpcBody,
    /// Its Tnua config (an asset of its own, so the kind's settings can rewrite it).
    pub config: Handle<NpcSchemeConfig>,
    /// The speed landmass plans with (m/s).
    pub agent_speed: f32,
    pub layers: CollisionLayers,
}

/// Spawns the body of a new NPC standing at `spawn.position`, looking along `spawn.forward`.
/// The kind adds its marker, brain and look to the returned entity.
pub(super) fn spawn_body(
    commands: &mut Commands,
    spawn: &SpawnNpc,
    spec: BodySpec,
    nav: Option<&NavWorld>,
) -> Entity {
    let forward = Vec3::new(spawn.forward.x, 0.0, spawn.forward.z)
        .try_normalize()
        .unwrap_or(Vec3::NEG_Z);
    let lift = spec.body.float_height + SPAWN_MARGIN;
    let transform =
        Transform::from_translation(spawn.position + Vec3::Y * lift).looking_to(forward, Vec3::Y);
    let body = spec.body;
    let mut npc = commands.spawn((
        Npc,
        BodyShape(body),
        transform,
        Visibility::default(),
        // Physics: a dynamic body that only turns about Y (Tnua turns it).
        RigidBody::Dynamic,
        Collider::capsule(body.radius, body.half_length * 2.0),
        LockedAxes::new().lock_rotation_x().lock_rotation_z(),
        spec.layers,
        TransformInterpolation,
        TnuaController::<NpcScheme>::default(),
        TnuaConfig::<NpcScheme>(spec.config),
        TnuaAvian3dSensorShape(Collider::cylinder(body.radius - 0.01, 0.0)),
    ));
    if let Some(marker) = spawn.marker {
        npc.insert(SpawnedFrom(marker));
    }
    if let Some(nav) = nav {
        npc.insert((
            Agent3dBundle {
                agent: Default::default(),
                settings: AgentSettings {
                    radius: body.radius,
                    desired_speed: spec.agent_speed,
                    max_speed: spec.agent_speed * 1.5,
                },
                archipelago_ref: ArchipelagoRef3d::new(nav.archipelago),
            },
            AgentTarget3d::None,
        ));
    }
    info!("{} spawned at {}", spawn.kind.label(), spawn.position);
    npc.id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn climb_is_the_gap_below_the_capsule() {
        let body = NpcBody {
            radius: 0.3,
            half_length: 0.35,
            float_height: 1.0,
        };
        assert!((body.climb() - 0.35).abs() < 1e-6);
        assert!((body.height() - 1.65).abs() < 1e-6);
    }
}
