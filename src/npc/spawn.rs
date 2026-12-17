//! Where NPCs start: the level's spawn markers.
//!
//! upstruct marks an enemy's start with a point marker `"spawn": "enemy"` (like
//! `"spawn": "player"` for the player). The marker stands on the floor; its -Z is the stalker's
//! view direction. Each marker spawns one stalker once its transform is known; the stalker goes
//! away with its marker (hot reload of the level replaces both). Switching the level removes all
//! NPCs, also those spawned from the AI panel.

use bevy::gltf::GltfExtras;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use serde::Deserialize;

use super::{Npc, SpawnStalker};
use crate::level::LoadLevel;

/// Value of the `spawn` key that marks an enemy's start.
const ENEMY_SPAWN: &str = "enemy";

pub(super) fn plugin(app: &mut App) {
    app.register_type::<EnemySpawn>()
        .add_observer(remove_npcs_on_level_switch)
        .add_systems(Update, (mark_spawn_points, remove_orphans))
        .add_systems(
            PostUpdate,
            spawn_at_markers.after(TransformSystems::Propagate),
        );
}

/// Node of the level where an enemy starts.
#[derive(Component, Reflect, Debug, Default)]
#[reflect(Component)]
pub struct EnemySpawn;

/// Set on a marker once its NPC has been spawned.
#[derive(Component, Debug, Default)]
struct Used;

/// On an NPC: the marker it was spawned from.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct SpawnedFrom(pub Entity);

#[derive(Deserialize)]
struct SpawnExtras {
    spawn: Option<String>,
}

fn is_enemy_spawn(json: &str) -> bool {
    matches!(
        serde_json::from_str::<SpawnExtras>(json),
        Ok(SpawnExtras { spawn: Some(kind) }) if kind == ENEMY_SPAWN
    )
}

fn mark_spawn_points(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>,
) {
    for (entity, extras) in &nodes {
        if is_enemy_spawn(&extras.value) {
            commands.entity(entity).insert(EnemySpawn);
        }
    }
}

fn spawn_at_markers(
    mut commands: Commands,
    markers: Query<(Entity, &GlobalTransform), (With<EnemySpawn>, Without<Used>)>,
) {
    for (marker, transform) in &markers {
        commands.entity(marker).insert(Used);
        commands.trigger(SpawnStalker {
            position: transform.translation(),
            forward: transform.forward().as_vec3(),
            marker: Some(marker),
        });
    }
}

fn remove_orphans(
    mut commands: Commands,
    npcs: Query<(Entity, &SpawnedFrom)>,
    markers: Query<(), With<EnemySpawn>>,
) {
    for (npc, from) in &npcs {
        if !markers.contains(from.0) {
            commands.entity(npc).despawn();
        }
    }
}

fn remove_npcs_on_level_switch(
    _: On<LoadLevel>,
    mut commands: Commands,
    npcs: Query<Entity, With<Npc>>,
) {
    for npc in &npcs {
        commands.entity(npc).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_enemy_markers() {
        assert!(is_enemy_spawn(r#"{ "spawn": "enemy" }"#));
        assert!(!is_enemy_spawn(r#"{ "spawn": "player" }"#));
        assert!(!is_enemy_spawn(r#"{ "dynamic": true }"#));
        assert!(!is_enemy_spawn("not json"));
    }
}
