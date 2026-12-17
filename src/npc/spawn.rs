//! Where NPCs start: the level's spawn markers, and [`SpawnNpc`].
//!
//! upstruct marks an NPC's start with a point marker whose `spawn` key names the kind (like
//! `"spawn": "player"` for the player): `"enemy"` for a stalker, `"companion"` for MOTTE-07. The
//! marker stands on the floor; its -Z is the NPC's view direction. Each marker spawns one NPC
//! once its transform is known; the NPC goes away with its marker (hot reload of the level
//! replaces both). Switching the level removes all NPCs, also those spawned from the AI panel.

use bevy::gltf::GltfExtras;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use serde::Deserialize;

use super::Npc;
use crate::level::LoadLevel;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<NpcSpawnPoint>()
        .register_type::<SpawnNpc>()
        .add_observer(remove_npcs_on_level_switch)
        .add_systems(Update, (mark_spawn_points, remove_orphans))
        .add_systems(
            PostUpdate,
            spawn_at_markers.after(TransformSystems::Propagate),
        );
}

/// The kinds of NPC. Each kind's module spawns it when [`SpawnNpc`] names it.
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NpcKind {
    /// An enemy that keeps its distance and dodges thrown props (`npc/stalker`).
    Stalker,
    /// MOTTE-07, the friendly robot that follows the player (`npc/companion`).
    Companion,
}

impl NpcKind {
    /// The kind a level marker's `spawn` value asks for (`None` for `"player"` and unknown
    /// values).
    pub fn from_marker(value: &str) -> Option<Self> {
        match value {
            "enemy" => Some(Self::Stalker),
            "companion" => Some(Self::Companion),
            _ => None,
        }
    }

    /// Display name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Stalker => "Stalker",
            Self::Companion => "Companion",
        }
    }
}

/// Spawns an NPC of `kind` standing at `position` (on the floor), looking along `forward`:
/// `commands.trigger(SpawnNpc { .. })`, or over BRP with `world.trigger_event` (dev builds).
#[derive(Event, Reflect, Debug, Clone, Copy)]
#[reflect(Event)]
pub struct SpawnNpc {
    pub kind: NpcKind,
    /// Point on the floor.
    pub position: Vec3,
    /// View direction; only the horizontal part counts.
    pub forward: Vec3,
    /// The level marker it came from; the NPC goes away with it.
    pub marker: Option<Entity>,
}

/// Node of the level where an NPC starts.
#[derive(Component, Reflect, Debug)]
#[reflect(Component)]
pub struct NpcSpawnPoint(pub NpcKind);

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

fn marker_kind(json: &str) -> Option<NpcKind> {
    match serde_json::from_str::<SpawnExtras>(json) {
        Ok(SpawnExtras { spawn: Some(value) }) => NpcKind::from_marker(&value),
        _ => None,
    }
}

fn mark_spawn_points(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>,
) {
    for (entity, extras) in &nodes {
        if let Some(kind) = marker_kind(&extras.value) {
            commands.entity(entity).insert(NpcSpawnPoint(kind));
        }
    }
}

fn spawn_at_markers(
    mut commands: Commands,
    markers: Query<(Entity, &NpcSpawnPoint, &GlobalTransform), Without<Used>>,
) {
    for (marker, point, transform) in &markers {
        commands.entity(marker).insert(Used);
        commands.trigger(SpawnNpc {
            kind: point.0,
            position: transform.translation(),
            forward: transform.forward().as_vec3(),
            marker: Some(marker),
        });
    }
}

fn remove_orphans(
    mut commands: Commands,
    npcs: Query<(Entity, &SpawnedFrom)>,
    markers: Query<(), With<NpcSpawnPoint>>,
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
    fn recognises_npc_markers() {
        assert_eq!(
            marker_kind(r#"{ "spawn": "enemy" }"#),
            Some(NpcKind::Stalker)
        );
        assert_eq!(
            marker_kind(r#"{ "spawn": "companion" }"#),
            Some(NpcKind::Companion)
        );
        assert_eq!(marker_kind(r#"{ "spawn": "player" }"#), None);
        assert_eq!(marker_kind(r#"{ "dynamic": true }"#), None);
        assert_eq!(marker_kind("not json"), None);
    }
}
