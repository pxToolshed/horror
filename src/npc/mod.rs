//! Non-player characters. For now one kind: the stalker, an enemy that follows the player,
//! keeps a distance and dodges props thrown at it.
//!
//! The AI runs in three steps, each in its own module:
//!
//! - `perception`: what the NPC notices (for now: props flying at it, in its field of view)
//! - `brain`: decides what to do. Every behaviour gets a score each physics step, the highest
//!   wins (utility AI with `bevy-yoetz`); the winner shows up as a component on the NPC.
//! - `motion`: carries the decision out through the NPC's Tnua controller, the same physics
//!   controller the player uses; paths come from `navigation`.
//!
//! Further modules:
//!
//! - `navigation`: navmesh built from the level's static colliders (`bevy_rerecast` with the
//!   Avian backend), paths and steering from `bevy_landmass`
//! - `spawn`: level markers `"spawn": "enemy"` from upstruct
//! - `settings`: tuning values from `assets/settings/ai.ron`

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_landmass::prelude::*;
use bevy_tnua::builtins::TnuaBuiltinDash;
use bevy_tnua::prelude::*;
use bevy_tnua_avian3d::prelude::*;
use bevy_yoetz::prelude::*;

mod brain;
mod motion;
mod navigation;
mod perception;
mod settings;
mod spawn;

#[cfg(feature = "dev")]
pub use brain::{LastScores, StalkerBehavior, StalkerBehaviorDodge};
#[cfg(feature = "dev")]
pub use navigation::RebuildNavmesh;
#[cfg(feature = "dev")]
pub use perception::ThreatMemory;
#[cfg(feature = "dev")]
pub use settings::AiSettings;

// Body dimensions in metres: the same capsule as the player's, so the navmesh built for one
// fits both.
const CAPSULE_RADIUS: f32 = 0.3;
const CAPSULE_HALF_LENGTH: f32 = 0.35;
/// Distance from capsule centre to ground when standing (like the player's).
pub(crate) const FLOAT_HEIGHT: f32 = 1.0;
/// Height of the body centre above the spawn point, with a little margin so the body never
/// starts inside the floor.
const SPAWN_LIFT: f32 = FLOAT_HEIGHT + 0.2;
/// Colour of the placeholder body.
const BODY_COLOR: Color = Color::srgb(0.08, 0.07, 0.07);
/// Colour of the placeholder "face" that shows where the stalker looks.
const FACE_COLOR: Color = Color::srgb(0.55, 0.5, 0.45);

pub(super) fn plugin(app: &mut App) {
    app.register_type::<Npc>()
        .register_type::<Stalker>()
        .add_plugins((
            TnuaControllerPlugin::<NpcScheme>::new(FixedUpdate),
            YoetzPlugin::<brain::StalkerBehavior>::new(FixedUpdate),
            settings::plugin,
            navigation::plugin,
            perception::plugin,
            brain::plugin,
            motion::plugin,
            spawn::plugin,
        ))
        .add_observer(spawn_stalker);
}

/// Any non-player character.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
pub struct Npc;

/// An enemy that follows the player at a distance and dodges thrown props.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
#[require(Npc)]
pub struct Stalker;

/// Movements an NPC's Tnua controller can perform.
#[derive(TnuaScheme)]
#[scheme(basis = TnuaBuiltinWalk)]
pub enum NpcScheme {
    /// A quick step to the side.
    Dodge(TnuaBuiltinDash),
}

/// Spawns a stalker standing at `position` (on the floor), looking along `forward`:
/// `commands.trigger(SpawnStalker { .. })`.
#[derive(Event, Debug, Clone, Copy)]
pub struct SpawnStalker {
    /// Point on the floor.
    pub position: Vec3,
    /// View direction; only the horizontal part counts.
    pub forward: Vec3,
    /// The level marker it came from; the stalker goes away with it.
    pub marker: Option<Entity>,
}

fn spawn_stalker(
    spawn: On<SpawnStalker>,
    mut commands: Commands,
    settings: Res<settings::AiSettings>,
    nav: Option<Res<navigation::NavWorld>>,
    mut configs: ResMut<Assets<NpcSchemeConfig>>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let forward = Vec3::new(spawn.forward.x, 0.0, spawn.forward.z)
        .try_normalize()
        .unwrap_or(Vec3::NEG_Z);
    let transform = Transform::from_translation(spawn.position + Vec3::Y * SPAWN_LIFT)
        .looking_to(forward, Vec3::Y);
    let mut npc = commands.spawn((
        Name::new("Stalker"),
        Stalker,
        transform,
        Visibility::default(),
        // Physics: a dynamic body that only turns about Y (Tnua turns it towards its target).
        RigidBody::Dynamic,
        Collider::capsule(CAPSULE_RADIUS, CAPSULE_HALF_LENGTH * 2.0),
        LockedAxes::new().lock_rotation_x().lock_rotation_z(),
        TransformInterpolation,
        TnuaController::<NpcScheme>::default(),
        TnuaConfig::<NpcScheme>(configs.add(settings.controller_config())),
        TnuaAvian3dSensorShape(Collider::cylinder(CAPSULE_RADIUS - 0.01, 0.0)),
        YoetzAdvisor::<brain::StalkerBehavior>::new(settings.consistency_bonus),
    ));
    if let Some(marker) = spawn.marker {
        npc.insert(spawn::SpawnedFrom(marker));
    }
    if let Some(nav) = nav {
        npc.insert((
            Agent3dBundle {
                agent: Default::default(),
                settings: AgentSettings {
                    radius: CAPSULE_RADIUS,
                    desired_speed: settings.walk_speed,
                    max_speed: settings.walk_speed * 1.5,
                },
                archipelago_ref: ArchipelagoRef3d::new(nav.archipelago),
            },
            AgentTarget3d::None,
        ));
    }
    // Placeholder body: a dark capsule with a pale "face" on the side it looks at.
    if let (Some(mut meshes), Some(mut materials)) = (meshes, materials) {
        let body = (
            Mesh3d(meshes.add(Capsule3d::new(CAPSULE_RADIUS, CAPSULE_HALF_LENGTH * 2.0))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: BODY_COLOR,
                perceptual_roughness: 0.9,
                ..default()
            })),
        );
        let face = (
            Mesh3d(meshes.add(Cuboid::new(0.3, 0.12, 0.05))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: FACE_COLOR,
                perceptual_roughness: 0.8,
                ..default()
            })),
            Transform::from_xyz(0.0, CAPSULE_HALF_LENGTH + 0.1, -CAPSULE_RADIUS),
        );
        npc.with_children(|parent| {
            parent.spawn(body);
            parent.spawn(face);
        });
    }
    info!("Stalker spawned at {}", spawn.position);
}
