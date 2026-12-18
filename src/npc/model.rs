//! An NPC's glTF model from upstruct and its locomotion clips.
//!
//! A kind inserts [`NpcModel`] on its NPC. The model is placed on the floor below the body
//! (the body floats), turned half around (upstruct models face +Z, the game's forward is -Z),
//! and turns with the body. Once the scene has spawned (also after a hot reload), its idle and
//! moving clips are hooked up and [`NpcModelReady`] is triggered on the NPC, so the kind can
//! find the nodes it moves itself (a head to turn, wheels to spin).
//!
//! The moving clip plays while the body moves faster than [`MOVE_START_SPEED`], with a short
//! crossfade, always at its authored speed. (Matching it to the real speed, as the player's walk
//! does, is a small addition once a kind has feet that would slide.) Away from the player
//! (see `detail`) the model holds its pose.

use std::f32::consts::PI;
use std::time::Duration;

use avian3d::prelude::*;
use bevy::ecs::entity_disabling::Disabled;
use bevy::gltf::Gltf;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use super::body::BodyShape;
use super::detail::Detail;

/// Crossfade between the idle and the moving clip.
const CROSSFADE: Duration = Duration::from_millis(200);
/// Horizontal speeds (m/s) at which the moving clip starts and the idle clip comes back. The gap
/// keeps the clips from flickering at the threshold.
const MOVE_START_SPEED: f32 = 0.3;
const MOVE_STOP_SPEED: f32 = 0.15;

pub(super) fn plugin(app: &mut App) {
    app.add_observer(spawn_model)
        .add_systems(Update, play_locomotion);
}

/// The model of an NPC.
#[derive(Component, Debug, Clone)]
pub struct NpcModel {
    /// The glTF file, relative to `assets/`.
    pub path: &'static str,
    /// Clip played while standing.
    pub idle_clip: &'static str,
    /// Clip played while moving.
    pub moving_clip: &'static str,
}

/// Triggered on an NPC once its model scene has spawned (again after a hot reload).
#[derive(EntityEvent, Debug, Clone, Copy)]
pub struct NpcModelReady {
    /// The NPC.
    pub entity: Entity,
    /// The model's scene root.
    pub scene: Entity,
}

/// On the model's scene root, the NPC's child that holds the model.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct NpcModelScene;

/// On the model's `AnimationPlayer`: the NPC, the two clips and which one is playing.
#[derive(Component, Debug, Clone)]
struct Locomotion {
    npc: Entity,
    /// The animation graph, also while it is taken off the player (see `play_locomotion`).
    graph: Handle<AnimationGraph>,
    idle: AnimationNodeIndex,
    moving: AnimationNodeIndex,
    is_moving: bool,
}

/// On the NPC: the loaded glTF, for its named clips.
#[derive(Component, Debug, Clone)]
struct ModelGltf(Handle<Gltf>);

fn spawn_model(
    add: On<Add<NpcModel>>,
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    npcs: Query<(&NpcModel, &BodyShape)>,
) {
    let npc = add.entity;
    let Ok((model, shape)) = npcs.get(npc) else {
        return;
    };
    let path = model.path;
    commands
        .entity(npc)
        .insert(ModelGltf(asset_server.load(path)));
    commands
        .spawn((
            Name::new(path),
            NpcModelScene,
            ChildOf(npc),
            WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(path))),
            // On the floor below the floating body; upstruct models face +Z, the game's
            // forward is -Z.
            Transform::from_xyz(0.0, -shape.0.float_height, 0.0)
                .with_rotation(Quat::from_rotation_y(PI)),
        ))
        .observe(setup_model);
}

/// Runs once the scene has spawned (also after a hot reload): hooks up the clips.
fn setup_model(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    animation_players: Query<(), With<AnimationPlayer>>,
    npcs: Query<(&NpcModel, &ModelGltf)>,
    gltfs: Res<Assets<Gltf>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let scene = ready.entity;
    let Ok(npc) = parents.get(scene).map(ChildOf::parent) else {
        return;
    };
    let Ok((model, gltf)) = npcs.get(npc) else {
        return;
    };
    commands.trigger(NpcModelReady { entity: npc, scene });

    let Some(player) = children
        .iter_descendants(scene)
        .find(|entity| animation_players.contains(*entity))
    else {
        warn!("{}: no animations; the NPC stands still", model.path);
        return;
    };
    let clip = |name: &str| {
        let clip = gltfs
            .get(&gltf.0)
            .and_then(|gltf| gltf.named_animations.get(name).cloned());
        if clip.is_none() {
            warn!("{}: no '{name}' animation", model.path);
        }
        clip
    };
    let (Some(idle), Some(moving)) = (clip(model.idle_clip), clip(model.moving_clip)) else {
        return;
    };
    let (graph, nodes) = AnimationGraph::from_clips([idle, moving]);
    let graph = graphs.add(graph);
    commands.entity(player).insert((
        AnimationGraphHandle(graph.clone()),
        AnimationTransitions::new(),
        Locomotion {
            npc,
            graph,
            idle: nodes[0],
            moving: nodes[1],
            // Starts with the idle clip (see `play_locomotion`).
            is_moving: true,
        },
    ));
}

/// Idle or moving clip depending on the NPC's horizontal speed.
fn play_locomotion(
    mut commands: Commands,
    npcs: Query<(&LinearVelocity, &Detail), Allow<Disabled>>,
    mut players: Query<(
        Entity,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut Locomotion,
        Has<AnimationGraphHandle>,
    )>,
) {
    for (entity, mut player, mut transitions, mut locomotion, animated) in &mut players {
        let Ok((velocity, detail)) = npcs.get(locomotion.npc) else {
            continue;
        };
        // Away from the player the model holds its pose: without its graph, Bevy skips the
        // player's animation targets entirely (a paused clip would still be sampled).
        if !detail.is_near() {
            if animated {
                commands.entity(entity).remove::<AnimationGraphHandle>();
            }
            continue;
        }
        if !animated {
            commands
                .entity(entity)
                .insert(AnimationGraphHandle(locomotion.graph.clone()));
            continue;
        }
        let speed = Vec2::new(velocity.x, velocity.z).length();
        let moving = if locomotion.is_moving {
            speed > MOVE_STOP_SPEED
        } else {
            speed > MOVE_START_SPEED
        };
        let started = player.playing_animations().next().is_none();
        if moving != locomotion.is_moving || started {
            locomotion.is_moving = moving;
            let clip = if moving {
                locomotion.moving
            } else {
                locomotion.idle
            };
            let fade = if started { Duration::ZERO } else { CROSSFADE };
            transitions.play(&mut player, clip, fade).repeat();
        }
    }
}
