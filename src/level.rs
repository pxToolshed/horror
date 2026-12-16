//! Level-wide defaults. The level itself comes from upstruct (see `models::placement`).

use bevy::prelude::*;

pub(super) fn plugin(app: &mut App) {
    // Visible only where neither level nor sky covers the screen.
    app.insert_resource(ClearColor(Color::srgb(0.02, 0.02, 0.03)));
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
