//! Stellt alle .glb/.gltf-Dateien aus `assets/models/` in einer Reihe in die Szene.
//!
//! Mit dem Feature `dev`:
//! - geänderte Dateien werden neu geladen (Bevy-Feature `file_watcher`),
//! - der Ordner wird regelmäßig geprüft: neue Dateien erscheinen sofort,
//!   gelöschte verschwinden, ohne Neustart.

use std::collections::BTreeMap;
use std::path::PathBuf;

use bevy::asset::io::file::FileAssetReader;
use bevy::prelude::*;

/// Unterordner von `assets/`, aus dem Modelle geladen werden.
const MODELS_DIR: &str = "models";
/// Abstand zwischen den Modellen (Meter).
const SPACING: f32 = 2.5;
/// Modelle pro Reihe, danach beginnt eine neue Reihe weiter vorne (-Z).
const PER_ROW: usize = 7;
/// Position des ersten Platzes (links vorne).
const FIRST_SLOT: Vec3 = Vec3::new(-7.5, 0.0, 4.0);
/// Wie oft der Ordner im Dev-Build auf neue oder gelöschte Dateien geprüft wird.
#[cfg(feature = "dev")]
const RESCAN_INTERVAL_SECS: f32 = 1.0;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<ShownModels>()
        .add_systems(Startup, sync_models);

    #[cfg(feature = "dev")]
    app.add_systems(
        Update,
        sync_models.run_if(bevy::time::common_conditions::on_timer(
            std::time::Duration::from_secs_f32(RESCAN_INTERVAL_SECS),
        )),
    );
}

/// Welche Datei gerade als Modell angezeigt wird, mit Entity und Platz-Nummer.
#[derive(Resource, Default)]
struct ShownModels(BTreeMap<String, (Entity, usize)>);

/// Gleicht die angezeigten Modelle mit dem Inhalt des Ordners ab.
fn sync_models(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut shown: ResMut<ShownModels>,
) {
    let Some(files) = model_files() else {
        return;
    };

    // Gelöschte Dateien entfernen
    shown.0.retain(|file, (entity, _)| {
        let keep = files.contains(file);
        if !keep {
            info!("Entferne Modell {MODELS_DIR}/{file}");
            commands.entity(*entity).despawn();
        }
        keep
    });

    // Neue Dateien auf den ersten freien Platz stellen
    for file in files {
        if shown.0.contains_key(&file) {
            continue;
        }
        let slot = (0..)
            .find(|s| shown.0.values().all(|(_, used)| used != s))
            .unwrap();
        let path = format!("{MODELS_DIR}/{file}");
        info!("Lade Modell {path}");
        let entity = commands
            .spawn((
                Name::new(file.clone()),
                WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(path))),
                Transform::from_translation(slot_position(slot)),
            ))
            .id();
        shown.0.insert(file, (entity, slot));
    }
}

fn slot_position(slot: usize) -> Vec3 {
    let column = (slot % PER_ROW) as f32;
    let row = (slot / PER_ROW) as f32;
    FIRST_SLOT + Vec3::new(column * SPACING, 0.0, -row * SPACING)
}

fn models_dir() -> PathBuf {
    FileAssetReader::get_base_path()
        .join("assets")
        .join(MODELS_DIR)
}

/// Dateinamen aller glTF-Dateien im Ordner, alphabetisch sortiert.
/// `None`, wenn der Ordner nicht gelesen werden kann.
fn model_files() -> Option<Vec<String>> {
    let entries = std::fs::read_dir(models_dir()).ok()?;
    let mut files: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("glb") || e.eq_ignore_ascii_case("gltf"))
        })
        .filter_map(|p| p.file_name()?.to_str().map(String::from))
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
