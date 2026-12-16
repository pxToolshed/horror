//! Modelle aus upstruct (glTF) in der Welt.
//!
//! - `placement`: liest eine Platzierungsdatei (`assets/levels/*.placements.ron`) und stellt
//!   die dort eingetragenen Modelle an ihre Position. Änderungen an der Datei werden im
//!   Dev-Build sofort übernommen.
//! - `showcase` (nur Dev-Build): Modelle aus `assets/models/`, die noch in keiner
//!   Platzierungsdatei stehen, werden zur Vorschau in einer Reihe aufgestellt.

use bevy::prelude::*;
use serde::Deserialize;

use collision::MeshCollision;

mod collision;
mod hints;
mod placement;
#[cfg(feature = "dev")]
mod showcase;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((collision::plugin, placement::plugin));

    #[cfg(feature = "dev")]
    app.add_plugins(showcase::plugin);
}

/// Wie ein Modell kollidiert.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Reflect)]
pub enum Collision {
    /// Exakte Form aus den Dreiecken des Modells. Gut für Wände, Böden, Felsen.
    #[default]
    Mesh,
    /// Konvexe Hülle je Teil-Mesh: schneller, aber Löcher und Mulden werden gefüllt.
    Hull,
    /// Keine Kollision (Deko, Dinge in der Luft).
    None,
}

/// Spawnt die erste Szene einer glTF-Datei als statisches Objekt.
/// `path` ist relativ zu `assets/`, z. B. `models/grab.glb`.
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
