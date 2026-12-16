//! Placement files: the level and which models stand where in it.
//!
//! Format (RON); all fields except `model` are optional:
//! ```ron
//! (
//!     // The level itself, exported from upstruct (relative to assets/). Collides as
//!     // `mesh` unless its extras say otherwise.
//!     level: Some("levels/test_level.glb"),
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
//!
//! If the level file is missing or broken, a plain floor is spawned instead so the game still
//! runs.

use avian3d::prelude::*;
use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use serde::Deserialize;
use thiserror::Error;

use super::{Collision, spawn_model};

/// The level that is currently loaded.
const LEVEL_FILE: &str = "levels/test_level.placements.ron";
/// Size of the stand-in floor when the level can't be loaded (metres).
const FALLBACK_FLOOR_SIZE: f32 = 40.0;

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<Placements>()
        .init_asset_loader::<PlacementsLoader>()
        .add_systems(Startup, load_level)
        .add_systems(Update, (apply_placements, fallback_floor).chain());
}

/// Contents of a placement file.
#[derive(Asset, TypePath, Debug, Deserialize)]
pub(super) struct Placements {
    /// The level scene (glTF), relative to `assets/`.
    #[serde(default)]
    pub level: Option<String>,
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

/// The level scene from the placement file.
#[derive(Component)]
struct LevelScene;

/// The stand-in floor for a level that could not be loaded.
#[derive(Component)]
struct FallbackFloor;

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
    if let Some(path) = &level_data.level {
        let entity = spawn_model(
            &mut commands,
            &asset_server,
            path,
            Transform::IDENTITY,
            Collision::Mesh,
        );
        commands.entity(entity).insert((Placed, LevelScene));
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
    info!(
        "{LEVEL_FILE}: level {:?}, {} objects placed",
        level_data.level,
        level_data.objects.len()
    );
}

/// Spawns a plain floor while the level is missing or failed to load, removes it otherwise.
fn fallback_floor(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    levels: Query<&WorldAssetRoot, With<LevelScene>>,
    floors: Query<Entity, With<FallbackFloor>>,
    placements: Res<Assets<Placements>>,
    level: Res<CurrentLevel>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let level_failed = asset_server.load_state(&level.0).is_failed();
    let no_level = placements
        .get(&level.0)
        .is_some_and(|data| data.level.is_none());
    let scene_failed = levels
        .iter()
        .any(|root| asset_server.load_state(&root.0).is_failed());
    let needed = level_failed || no_level || scene_failed;
    match (needed, floors.is_empty()) {
        (true, true) => {
            warn!("No level could be loaded from {LEVEL_FILE}; spawning a plain floor");
            commands.spawn((
                Name::new("Fallback floor"),
                FallbackFloor,
                Mesh3d(meshes.add(Cuboid::new(FALLBACK_FLOOR_SIZE, 0.2, FALLBACK_FLOOR_SIZE))),
                MeshMaterial3d(materials.add(Color::srgb(0.18, 0.18, 0.2))),
                RigidBody::Static,
                Collider::cuboid(FALLBACK_FLOOR_SIZE, 0.2, FALLBACK_FLOOR_SIZE),
                Transform::from_xyz(0.0, -0.1, 0.0),
            ));
        }
        (false, false) => {
            for floor in &floors {
                commands.entity(floor).despawn();
            }
        }
        _ => {}
    }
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
    fn level_is_optional() {
        let data: Placements = ron::from_str(r#"(level: Some("levels/a.glb"))"#).unwrap();
        assert_eq!(data.level.as_deref(), Some("levels/a.glb"));
        assert!(data.objects.is_empty());
        let data: Placements = ron::from_str("()").unwrap();
        assert_eq!(data.level, None);
    }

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
