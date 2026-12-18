//! The physics body every NPC gets: a capsule or a flat cylinder that floats above the floor
//! on a Tnua controller (like the player), a landmass agent for paths, sized per kind.

use avian3d::parry::shape::SharedShape;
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

/// Shape of a kind's body.
#[derive(Reflect, Debug, Clone, Copy, PartialEq)]
pub enum BodyForm {
    /// A capsule: `half_length` is half its straight part, the round ends add `radius` above
    /// and below.
    Capsule,
    /// An upright cylinder with rounded edges, for bodies wider than they are high:
    /// `half_length` is half its full height.
    RoundCylinder {
        /// Radius of the rounded edges (m), less than the radius and the half length.
        border: f32,
    },
}

/// Dimensions of a kind's body in metres.
#[derive(Reflect, Debug, Clone, Copy, PartialEq)]
pub struct NpcBody {
    pub form: BodyForm,
    /// Radius of the body.
    pub radius: f32,
    /// Half the length of the capsule's straight part, or half the cylinder's height.
    pub half_length: f32,
    /// Distance from the body's centre to the floor when standing. Must exceed the half
    /// height; the gap below the body is the highest step it walks up.
    pub float_height: f32,
}

impl NpcBody {
    /// Half the body's full height (m).
    pub const fn half_height(&self) -> f32 {
        match self.form {
            BodyForm::Capsule => self.half_length + self.radius,
            BodyForm::RoundCylinder { .. } => self.half_length,
        }
    }

    /// Highest step the body walks up (m): the gap below the floating body.
    pub const fn climb(&self) -> f32 {
        self.float_height - self.half_height()
    }

    /// Height of the body's top above the floor (m).
    pub const fn height(&self) -> f32 {
        self.float_height + self.half_height()
    }

    /// The body's collider, centred on the body.
    fn collider(&self) -> Collider {
        match self.form {
            BodyForm::Capsule => Collider::capsule(self.radius, self.half_length * 2.0),
            BodyForm::RoundCylinder { border } => Collider::from(SharedShape::round_cylinder(
                self.half_length - border,
                self.radius - border,
                border,
            )),
        }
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
        body.collider(),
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
            form: BodyForm::Capsule,
            radius: 0.3,
            half_length: 0.35,
            float_height: 1.0,
        };
        assert!((body.climb() - 0.35).abs() < 1e-6);
        assert!((body.height() - 1.65).abs() < 1e-6);
    }

    #[test]
    fn climb_is_the_gap_below_the_cylinder() {
        let body = NpcBody {
            form: BodyForm::RoundCylinder { border: 0.04 },
            radius: 0.3,
            half_length: 0.1,
            float_height: 0.4,
        };
        assert!((body.climb() - 0.3).abs() < 1e-6);
        assert!((body.height() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn round_cylinder_collider_keeps_the_outer_size() {
        let body = NpcBody {
            form: BodyForm::RoundCylinder { border: 0.04 },
            radius: 0.3,
            half_length: 0.1,
            float_height: 0.4,
        };
        let aabb = body.collider().aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
        assert!((aabb.max.y - 0.1).abs() < 1e-4);
        assert!((aabb.max.x - 0.3).abs() < 1e-4);
    }
}
