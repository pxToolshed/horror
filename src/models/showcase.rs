//! Nur Dev-Build: Modelle aus `assets/models/`, die in keiner Platzierungsdatei stehen,
//! werden zur Vorschau in einer Reihe aufgestellt. Der Ordner wird jede Sekunde geprüft:
//! neue Dateien erscheinen, gelöschte oder inzwischen platzierte verschwinden.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use bevy::asset::io::file::FileAssetReader;
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;

use super::placement::Placements;
use super::{Collision, spawn_model};

const MODELS_DIR: &str = "models";
const RESCAN_INTERVAL: Duration = Duration::from_secs(1);
/// Abstand zwischen den Modellen (Meter).
const SPACING: f32 = 2.5;
/// Modelle pro Reihe, danach beginnt eine neue Reihe weiter vorne (-Z).
const PER_ROW: usize = 7;
/// Position des ersten Platzes (links).
const FIRST_SLOT: Vec3 = Vec3::new(-7.5, 0.0, 4.0);

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Showcase>()
        .add_systems(Update, sync_showcase.run_if(on_timer(RESCAN_INTERVAL)));
}

/// Angezeigte Vorschau-Modelle: Pfad -> (Entity, Platz-Nummer).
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
        info!("Vorschau: {path} (noch nicht platziert)");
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

/// Pfade (relativ zu `assets/`) aller glTF-Dateien in `assets/models/`, sortiert.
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
