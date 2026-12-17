//! Where the player starts: the level's spawn marker.
//!
//! upstruct marks the start with a point marker `"spawn": "player"`. The marker stands on the
//! floor; its rotation about Y sets the view direction (the marker's -Z is forward).
//!
//! The level loads asynchronously, so the player waits frozen (no physics) until the level
//! scene is ready, then moves to the marker. Without a marker the player stays at
//! [`SPAWN_POINT`](super::SPAWN_POINT). If no scene becomes ready within
//! [`MAX_WAIT_SECS`], the player is released anyway so the game never hangs.
//!
//! Switching the level ([`LoadLevel`]) freezes the player again and repeats this with the new
//! level's marker.

use avian3d::prelude::*;
use bevy::gltf::GltfExtras;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy::world_serialization::WorldInstanceReady;
use serde::Deserialize;

use super::{FLOAT_HEIGHT, LookAngles, Player};
use crate::level::{LevelScene, LoadLevel, in_level};

/// Longest wait for the level (real seconds) before the player is released.
const MAX_WAIT_SECS: f32 = 10.0;
/// Height of the player's body centre above the marker: float height plus a little margin,
/// so the body never starts inside the floor.
const SPAWN_LIFT: f32 = FLOAT_HEIGHT + 0.2;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<SceneReady>()
        .init_resource::<WaitStart>()
        .add_observer(on_scene_ready)
        .add_observer(await_new_level)
        .add_systems(Update, mark_spawn_points)
        .add_systems(
            PostUpdate,
            release_player.after(TransformSystems::Propagate),
        );
}

/// Player that has not been placed yet; its body is disabled meanwhile.
#[derive(Component, Default, Clone)]
#[require(RigidBodyDisabled)]
pub(super) struct AwaitingSpawn;

/// Node of the level where the player starts.
#[derive(Component, Reflect, Debug, Default)]
#[reflect(Component)]
pub struct PlayerSpawn;

/// Set once the level scene has spawned.
#[derive(Resource, Default)]
struct SceneReady(bool);

/// When the wait for the current level began (real seconds since startup).
#[derive(Resource, Default)]
struct WaitStart(f32);

#[derive(Deserialize)]
struct SpawnExtras {
    spawn: Option<String>,
}

fn mark_spawn_points(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>,
) {
    for (entity, extras) in &nodes {
        if is_player_spawn(&extras.value) {
            commands.entity(entity).insert(PlayerSpawn);
        }
    }
}

fn is_player_spawn(json: &str) -> bool {
    matches!(
        serde_json::from_str::<SpawnExtras>(json),
        Ok(SpawnExtras { spawn: Some(kind) }) if kind == "player"
    )
}

fn on_scene_ready(
    ready: On<WorldInstanceReady>,
    parents: Query<&ChildOf>,
    levels: Query<(), With<LevelScene>>,
    mut scene_ready: ResMut<SceneReady>,
) {
    // Props and the player's own character model are scenes too; they say nothing about the
    // level.
    if in_level(ready.entity, &parents, &levels) {
        scene_ready.0 = true;
    }
}

/// A new level is coming: freeze the player until it is there.
fn await_new_level(
    _: On<LoadLevel>,
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut scene_ready: ResMut<SceneReady>,
    mut wait_start: ResMut<WaitStart>,
    players: Query<Entity, With<Player>>,
) {
    scene_ready.0 = false;
    wait_start.0 = time.elapsed_secs();
    for player in &players {
        commands
            .entity(player)
            .insert((AwaitingSpawn, LinearVelocity::ZERO));
    }
}

fn release_player(
    mut commands: Commands,
    time: Res<Time<Real>>,
    scene_ready: Res<SceneReady>,
    wait_start: Res<WaitStart>,
    // Read the extras directly: the marker component may not be inserted yet in the frame
    // the level becomes ready.
    nodes: Query<(&GlobalTransform, &GltfExtras)>,
    mut player: Query<
        (Entity, &mut Transform, &mut LookAngles),
        (With<Player>, With<AwaitingSpawn>),
    >,
) {
    let Ok((entity, mut transform, mut look)) = player.single_mut() else {
        return;
    };
    let timed_out = time.elapsed_secs() - wait_start.0 > MAX_WAIT_SECS;
    if !scene_ready.0 && !timed_out {
        return;
    }
    let spawns: Vec<&GlobalTransform> = nodes
        .iter()
        .filter(|(_, extras)| is_player_spawn(&extras.value))
        .map(|(transform, _)| transform)
        .collect();
    if let Some(spawn) = spawns.first() {
        if spawns.len() > 1 {
            warn!("Several player spawn markers; using the first");
        }
        let (_, rotation, translation) = spawn.to_scale_rotation_translation();
        transform.translation = translation + Vec3::Y * SPAWN_LIFT;
        let forward = rotation * Vec3::NEG_Z;
        look.yaw = yaw_of(forward);
        info!("Player spawned at the level's marker {translation}");
    } else if timed_out && !scene_ready.0 {
        warn!("No level scene became ready; releasing the player at the default spawn point");
    }
    commands
        .entity(entity)
        .remove::<(AwaitingSpawn, RigidBodyDisabled)>();
}

/// Yaw (radians about +Y) whose view direction matches `forward` (0 = looking along -Z).
fn yaw_of(forward: Vec3) -> f32 {
    (-forward.x).atan2(-forward.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaw_matches_view_direction() {
        assert!(yaw_of(Vec3::NEG_Z).abs() < 1e-6);
        // Turning left (+yaw about Y) looks towards -X.
        let yaw = yaw_of(Vec3::NEG_X);
        assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        let rotated = Quat::from_rotation_y(yaw) * Vec3::NEG_Z;
        assert!(rotated.distance(Vec3::NEG_X) < 1e-6);
    }

    #[test]
    fn player_moves_to_the_marker_once_the_level_is_ready() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .add_plugins(plugin);
        let player = app
            .world_mut()
            .spawn((
                Player,
                LookAngles::default(),
                Transform::default(),
                AwaitingSpawn,
            ))
            .id();
        app.world_mut().spawn((
            Transform::from_xyz(3.0, 0.0, -4.0).with_rotation(Quat::from_rotation_y(1.0)),
            GltfExtras {
                value: r#"{ "spawn": "player" }"#.into(),
            },
        ));
        app.update();
        // Not ready yet: the player waits frozen.
        assert!(app.world().entity(player).contains::<RigidBodyDisabled>());

        app.world_mut().resource_mut::<SceneReady>().0 = true;
        app.update();
        let entity = app.world().entity(player);
        assert!(!entity.contains::<AwaitingSpawn>());
        assert!(!entity.contains::<RigidBodyDisabled>());
        let translation = entity.get::<Transform>().unwrap().translation;
        assert!(translation.distance(Vec3::new(3.0, SPAWN_LIFT, -4.0)) < 1e-5);
        assert!((entity.get::<LookAngles>().unwrap().yaw - 1.0).abs() < 1e-5);
    }

    #[test]
    fn switching_the_level_freezes_the_player_again() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .add_plugins(plugin);
        let player = app
            .world_mut()
            .spawn((Player, LookAngles::default(), Transform::default()))
            .id();
        app.world_mut().resource_mut::<SceneReady>().0 = true;
        app.world_mut().trigger(LoadLevel {
            path: "levels/other.glb".into(),
        });
        app.update();
        assert!(!app.world().resource::<SceneReady>().0);
        let entity = app.world().entity(player);
        assert!(entity.contains::<AwaitingSpawn>());
        assert!(entity.contains::<RigidBodyDisabled>());
    }
}
