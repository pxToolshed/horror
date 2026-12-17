//! Level-wide defaults and the level switch. The level itself comes from upstruct (see
//! `models::placement`).
//!
//! Which level is loaded: [`StartLevel`] at startup, then whatever [`LoadLevel`] asks for.
//! The other modules react to [`LoadLevel`] (placement swaps the models, the player waits for
//! the new spawn marker, level-derived atmosphere values are reset), so they never need to know
//! about each other.

use bevy::prelude::*;

/// Level loaded when no other is chosen (relative to `assets/`).
pub(crate) const DEFAULT_LEVEL: &str = "levels/test_level.placements.ron";

pub(super) fn plugin(app: &mut App) {
    // Visible only where neither level nor sky covers the screen.
    app.insert_resource(ClearColor(Color::srgb(0.02, 0.02, 0.03)))
        .init_resource::<StartLevel>()
        .init_resource::<ActiveLevel>();
}

/// The level that is loaded right now (path as in [`LoadLevel`]); set by `models::placement`.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ActiveLevel(pub String);

/// Level loaded at startup: a placement file (`*.placements.ron`) or a bare level scene
/// (`*.glb`), relative to `assets/`. Dev builds replace it with the last level picked.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub(crate) struct StartLevel(pub String);

impl Default for StartLevel {
    fn default() -> Self {
        Self(DEFAULT_LEVEL.to_owned())
    }
}

/// Switches to another level: `commands.trigger(LoadLevel { path })`. `path` is a placement
/// file (`*.placements.ron`) or a bare level scene (`*.glb`), relative to `assets/`.
/// Triggering the current level again reloads it.
#[derive(Event, Debug, Clone, PartialEq, Eq)]
pub(crate) struct LoadLevel {
    pub path: String,
}

/// Root of the level scene (set by `models::placement`).
///
/// Every upstruct export carries its project's defaults (lighting, texel density) in the scene
/// extras. Only the level's count; props and the player character must not override them.
#[derive(Component, Reflect, Default)]
#[reflect(Component)]
pub(crate) struct LevelScene;

/// Whether `entity` is the level scene or part of it.
pub(crate) fn in_level(
    entity: Entity,
    parents: &Query<&ChildOf>,
    levels: &Query<(), With<LevelScene>>,
) -> bool {
    levels.contains(entity)
        || parents
            .iter_ancestors(entity)
            .any(|ancestor| levels.contains(ancestor))
}
