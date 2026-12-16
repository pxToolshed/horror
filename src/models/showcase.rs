//! Dev builds only: models in `assets/models/` that are in no placement file are lined
//! up in a row for preview. The folder is checked every second: new files appear,
//! deleted ones and ones placed in the meantime disappear.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use bevy::asset::io::file::FileAssetReader;
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;

use super::placement::Placements;
use super::{Collision, spawn_model};

const MODELS_DIR: &str = "models";
const RESCAN_INTERVAL: Duration = Duration::from_secs(1);
/// Spacing between the models (metres).
const SPACING: f32 = 2.5;
/// Models per row; after that a new row starts further ahead (-Z).
const PER_ROW: usize = 7;
/// Position of the first slot (left).
const FIRST_SLOT: Vec3 = Vec3::new(-7.5, 0.0, 4.0);

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Showcase>()
        .add_systems(Update, sync_showcase.run_if(on_timer(RESCAN_INTERVAL)));
}

/// Preview models on display: path -> (entity, slot number).
#[derive(Resource, Default)]
struct Showcase(BTreeMap<String, (Entity, usize)>);

fn sync_showcase(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    placements: Res<Assets<Placements>>,
    mut showcase: ResMut<Showcase>,
) {
    let Some(files) = model_files() else {
        return;
    };
    let placed: HashSet<&str> = placements
        .iter()
        .flat_map(|(_, p)| p.objects.iter().map(|o| o.model.as_str()))
        .collect();
    let wanted: Vec<String> = files
        .into_iter()
        .filter(|path| !placed.contains(path.as_str()))
        .collect();

    showcase.0.retain(|path, (entity, _)| {
        let keep = wanted.contains(path);
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });

    for path in wanted {
        if showcase.0.contains_key(&path) {
            continue;
        }
        let slot = (0..)
            .find(|s| showcase.0.values().all(|(_, used)| used != s))
            .unwrap();
        info!("preview: {path} (not placed yet)");
        let transform = Transform::from_translation(slot_position(slot));
        let entity = spawn_model(
            &mut commands,
            &asset_server,
            &path,
            transform,
            Collision::Mesh,
        );
        showcase.0.insert(path, (entity, slot));
    }
}

fn slot_position(slot: usize) -> Vec3 {
    let column = (slot % PER_ROW) as f32;
    let row = (slot / PER_ROW) as f32;
    FIRST_SLOT + Vec3::new(column * SPACING, 0.0, -row * SPACING)
}

/// Paths (relative to `assets/`) of all glTF files in `assets/models/`, sorted.
fn model_files() -> Option<Vec<String>> {
    let dir = FileAssetReader::get_base_path()
        .join("assets")
        .join(MODELS_DIR);
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("glb") || e.eq_ignore_ascii_case("gltf"))
        })
        .filter_map(|p| Some(format!("{MODELS_DIR}/{}", p.file_name()?.to_str()?)))
        .collect();
    files.sort();
    Some(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_fill_rows_left_to_right() {
        assert_eq!(slot_position(0), FIRST_SLOT);
        assert_eq!(slot_position(1), FIRST_SLOT + Vec3::X * SPACING);
        assert_eq!(slot_position(PER_ROW), FIRST_SLOT - Vec3::Z * SPACING);
    }
}
