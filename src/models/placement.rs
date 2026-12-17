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
//! A level is either such a placement file or a bare level scene (`*.glb`), which behaves like
//! a placement file with only `level` set. Which one is loaded: [`StartLevel`], then every
//! [`LoadLevel`].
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
use crate::level::{ActiveLevel, LevelScene, LoadLevel, StartLevel};
/// Size of the stand-in floor when the level can't be loaded (metres).
const FALLBACK_FLOOR_SIZE: f32 = 40.0;

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<Placements>()
        .init_asset_loader::<PlacementsLoader>()
        .add_observer(switch_level)
        .add_systems(Startup, load_start_level)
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

/// The stand-in floor for a level that could not be loaded.
#[derive(Component)]
struct FallbackFloor;

fn load_start_level(mut commands: Commands, start: Res<StartLevel>) {
    commands.trigger(LoadLevel {
        path: start.0.clone(),
    });
}

/// Whether `path` is a bare level scene rather than a placement file.
pub(super) fn is_level_scene(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.ends_with(".glb") || path.ends_with(".gltf")
}

/// Removes the current level and starts loading the requested one.
fn switch_level(
    load: On<LoadLevel>,
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut placements: ResMut<Assets<Placements>>,
    placed: Query<Entity, With<Placed>>,
    mut active: ResMut<ActiveLevel>,
) {
    for entity in &placed {
        commands.entity(entity).despawn();
    }
    let path = load.path.clone();
    let handle = if is_level_scene(&path) {
        placements.add(Placements {
            level: Some(path.clone()),
            objects: Vec::new(),
        })
    } else {
        asset_server.load(path.clone())
    };
    info!("Loading level {path}");
    commands.insert_resource(CurrentLevel(handle));
    active.0 = path;
}

/// Places all models again once a level was picked or its file has been loaded or changed.
fn apply_placements(
    mut commands: Commands,
    mut events: MessageReader<AssetEvent<Placements>>,
    asset_server: Res<AssetServer>,
    level: Res<CurrentLevel>,
    active: Res<ActiveLevel>,
    placements: Res<Assets<Placements>>,
    placed: Query<Entity, With<Placed>>,
) {
    let file_changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&level.0) || e.is_modified(&level.0));
    if !file_changed && !level.is_changed() {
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
        "{}: level {:?}, {} objects placed",
        active.0,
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
    active: Res<ActiveLevel>,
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
            warn!(
                "No level could be loaded from {}; spawning a plain floor",
                active.0
            );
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
    fn level_scenes_are_told_apart_from_placement_files() {
        assert!(is_level_scene("levels/a.glb"));
        assert!(is_level_scene("levels/A.GLTF"));
        assert!(!is_level_scene("levels/a.placements.ron"));
    }

    #[test]
    fn switching_to_a_bare_scene_replaces_the_level() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<bevy::world_serialization::WorldAsset>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<ActiveLevel>()
            .insert_resource(StartLevel("levels/first.glb".into()))
            .add_plugins(plugin);
        app.update();
        app.update();
        let levels = |app: &mut App| {
            app.world_mut()
                .query_filtered::<&Name, With<LevelScene>>()
                .iter(app.world())
                .map(|name| name.as_str().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(levels(&mut app), ["levels/first.glb"]);

        app.world_mut().trigger(LoadLevel {
            path: "levels/second.glb".into(),
        });
        app.update();
        assert_eq!(levels(&mut app), ["levels/second.glb"]);
        assert_eq!(app.world().resource::<ActiveLevel>().0, "levels/second.glb");
    }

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
