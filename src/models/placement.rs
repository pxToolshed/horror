//! Placement files: which models stand where in the level.
//!
//! Format (RON); all fields except `model` are optional:
//! ```ron
//! (
//!     objects: [
//!         (
//!             model: "models/grave.glb",  // relative to assets/
//!             position: (2.0, 0.0, -3.0), // metres; y = 0 is the floor
//!             rotation: (0.0, 45.0, 0.0), // degrees around x, y, z
//!             scale: 1.0,
//!             collision: Mesh,            // Mesh | Hull | None
//!         ),
//!     ],
//! )
//! ```

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use serde::Deserialize;
use thiserror::Error;

use super::{Collision, spawn_model};

/// The level that is currently loaded.
const LEVEL_FILE: &str = "levels/test_room.placements.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<Placements>()
        .init_asset_loader::<PlacementsLoader>()
        .add_systems(Startup, load_level)
        .add_systems(Update, apply_placements);
}

/// Contents of a placement file.
#[derive(Asset, TypePath, Debug, Deserialize)]
pub(super) struct Placements {
    #[serde(default)]
    pub objects: Vec<Placement>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Placement {
    pub model: String,
    #[serde(default)]
    pub position: Vec3,
    /// Degrees around x, y, z.
    #[serde(default)]
    pub rotation: Vec3,
    #[serde(default = "one")]
    pub scale: f32,
    #[serde(default)]
    pub collision: Collision,
}

fn one() -> f32 {
    1.0
}

impl Placement {
    fn transform(&self) -> Transform {
        let r = self.rotation;
        Transform {
            translation: self.position,
            rotation: Quat::from_euler(
                EulerRot::YXZ,
                r.y.to_radians(),
                r.x.to_radians(),
                r.z.to_radians(),
            ),
            scale: Vec3::splat(self.scale),
        }
    }
}

/// Handle to the placement file of the current level.
#[derive(Resource)]
pub(super) struct CurrentLevel(pub Handle<Placements>);

/// Marks models that come from the placement file.
#[derive(Component)]
struct Placed;

fn load_level(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(CurrentLevel(asset_server.load(LEVEL_FILE)));
}

/// Places all models again once the file has been loaded or changed.
fn apply_placements(
    mut commands: Commands,
    mut events: MessageReader<AssetEvent<Placements>>,
    asset_server: Res<AssetServer>,
    level: Res<CurrentLevel>,
    placements: Res<Assets<Placements>>,
    placed: Query<Entity, With<Placed>>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&level.0) || e.is_modified(&level.0));
    if !changed {
        return;
    }
    let Some(level_data) = placements.get(&level.0) else {
        return;
    };

    for entity in &placed {
        commands.entity(entity).despawn();
    }
    for object in &level_data.objects {
        let entity = spawn_model(
            &mut commands,
            &asset_server,
            &object.model,
            object.transform(),
            object.collision,
        );
        commands.entity(entity).insert(Placed);
    }
    info!("{LEVEL_FILE}: {} objects placed", level_data.objects.len());
}

#[derive(Default, TypePath)]
struct PlacementsLoader;

#[derive(Debug, Error)]
enum PlacementsLoaderError {
    #[error("could not read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("error in the placement file: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for PlacementsLoader {
    type Asset = Placements;
    type Settings = ();
    type Error = PlacementsLoaderError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(ron::de::from_bytes(&bytes)?)
    }

    fn extensions(&self) -> &[&str] {
        &["placements.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_fields_have_defaults() {
        let data: Placements = ron::from_str(r#"(objects: [(model: "models/a.glb")])"#).unwrap();
        let object = &data.objects[0];
        assert_eq!(object.position, Vec3::ZERO);
        assert_eq!(object.scale, 1.0);
        assert_eq!(object.collision, Collision::Mesh);
    }

    #[test]
    fn rotation_is_in_degrees() {
        let data: Placements = ron::from_str(
            r#"(objects: [(model: "m.glb", position: (1.0, 0.0, 2.0), rotation: (0.0, 90.0, 0.0), collision: None)])"#,
        )
        .unwrap();
        let transform = data.objects[0].transform();
        assert_eq!(transform.translation, Vec3::new(1.0, 0.0, 2.0));
        assert!((transform.forward().x - -1.0).abs() < 1e-5);
        assert_eq!(data.objects[0].collision, Collision::None);
    }
}
