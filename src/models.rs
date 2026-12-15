//! Lädt beim Start alle .glb/.gltf-Dateien aus `assets/models/` und stellt sie
//! nebeneinander in die Szene. Mit dem Feature `dev` (enthält `file_watcher`)
//! werden geänderte Dateien automatisch neu geladen, während die App läuft.

use std::path::Path;

use bevy::asset::io::file::FileAssetReader;
use bevy::prelude::*;

/// Unterordner von `assets/`, aus dem Modelle geladen werden.
const MODELS_DIR: &str = "models";
/// Abstand zwischen den Modellen auf der X-Achse (Meter).
const SPACING: f32 = 2.5;

pub struct ModelsPlugin;

impl Plugin for ModelsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_models);
    }
}

fn spawn_models(mut commands: Commands, asset_server: Res<AssetServer>) {
    let dir = FileAssetReader::get_base_path().join("assets").join(MODELS_DIR);
    let files = model_files(&dir);
    if files.is_empty() {
        info!("Keine Modelle in {} gefunden", dir.display());
        return;
    }

    let offset = (files.len() as f32 - 1.0) * SPACING / 2.0;
    for (i, file) in files.iter().enumerate() {
        let path = format!("{MODELS_DIR}/{file}");
        info!("Lade Modell {path}");
        commands.spawn((
            Name::new(file.clone()),
            WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(path))),
            Transform::from_xyz(i as f32 * SPACING - offset, 0.0, -2.0),
        ));
    }
}

/// Dateinamen aller glTF-Dateien im Ordner, alphabetisch sortiert.
fn model_files(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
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
    files
}
