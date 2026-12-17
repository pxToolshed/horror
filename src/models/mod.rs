//! Models from upstruct (glTF) in the world.
//!
//! - `placement`: reads a placement file (`assets/levels/*.placements.ron`) and puts the
//!   models listed there in place. Changes to the file are picked up immediately in
//!   dev builds.
//! - `level_list` (dev builds only): the levels in `assets/levels/` for the level panel.
//! - `showcase` (dev builds only): models in `assets/models/` that are not in any
//!   placement file yet are lined up in a row for preview.

use bevy::prelude::*;
use serde::Deserialize;

use collision::MeshCollision;
#[cfg(feature = "dev")]
pub use level_list::{AvailableLevels, LEVELS_DIR};

mod collision;
mod hints;
#[cfg(feature = "dev")]
mod level_list;
mod placement;
#[cfg(feature = "dev")]
mod showcase;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((collision::plugin, placement::plugin));

    #[cfg(feature = "dev")]
    app.add_plugins((level_list::plugin, showcase::plugin));
}

/// How a model collides.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Reflect)]
pub enum Collision {
    /// Exact shape from the model's triangles. Good for walls, floors, rocks.
    #[default]
    Mesh,
    /// Convex hull per sub-mesh: faster, but holes and hollows are filled in.
    Hull,
    /// No collision (decoration, things in the air).
    None,
}

/// Spawns the first scene of a glTF file as a static object.
/// `path` is relative to `assets/`, e.g. `models/grave.glb`.
fn spawn_model(
    commands: &mut Commands,
    asset_server: &AssetServer,
    path: &str,
    transform: Transform,
    collision: Collision,
) -> Entity {
    let mut entity = commands.spawn((
        Name::new(path.to_owned()),
        WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(path.to_owned()))),
        transform,
    ));
    if collision != Collision::None {
        entity.insert(MeshCollision(collision));
    }
    entity.id()
}
