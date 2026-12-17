//! Dev builds only: finds the levels in `assets/levels/` so the level panel (F2) can offer them.
//!
//! A level is every placement file (`*.placements.ron`) plus every level scene (`*.glb`) that
//! no placement file in the folder names as its `level`. The folder is checked every few
//! seconds, so a freshly exported level shows up without a restart.

use std::time::Duration;

use bevy::asset::io::file::FileAssetReader;
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;

use super::placement::{Placements, is_level_scene};

/// Folder of the levels, relative to `assets/`.
pub const LEVELS_DIR: &str = "levels";
const PLACEMENTS_SUFFIX: &str = ".placements.ron";
const RESCAN_INTERVAL: Duration = Duration::from_secs(2);

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<AvailableLevels>()
        .add_systems(Startup, scan_levels)
        .add_systems(Update, scan_levels.run_if(on_timer(RESCAN_INTERVAL)));
}

/// The levels found in `assets/levels/`, sorted by path.
#[derive(Resource, Debug, Default, PartialEq, Eq)]
pub struct AvailableLevels(pub Vec<String>);

fn scan_levels(mut levels: ResMut<AvailableLevels>) {
    let dir = FileAssetReader::get_base_path()
        .join("assets")
        .join(LEVELS_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let files: Vec<(String, Option<String>)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            let contents = name
                .ends_with(PLACEMENTS_SUFFIX)
                .then(|| std::fs::read_to_string(entry.path()).ok())
                .flatten();
            Some((name, contents))
        })
        .collect();
    let found = find_levels(&files);
    if levels.0 != found {
        info!("Levels in assets/{LEVELS_DIR}: {}", found.join(", "));
        levels.0 = found;
    }
}

/// Picks the levels from the file names of the levels folder; placement files come with their
/// text so their `level` can be read.
fn find_levels(files: &[(String, Option<String>)]) -> Vec<String> {
    let named_scenes: Vec<String> = files
        .iter()
        .filter_map(|(_, text)| text.as_deref())
        .filter_map(|text| ron::from_str::<Placements>(text).ok()?.level)
        .map(|path| normalize(&path))
        .collect();
    let mut levels: Vec<String> = files
        .iter()
        .map(|(name, _)| format!("{LEVELS_DIR}/{name}"))
        .filter(|path| {
            if path.ends_with(PLACEMENTS_SUFFIX) {
                true
            } else {
                is_level_scene(path) && !named_scenes.contains(&normalize(path))
            }
        })
        .collect();
    levels.sort();
    levels
}

/// Asset paths compare case-insensitively on Windows and with either slash.
fn normalize(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> (String, Option<String>) {
        (name.to_owned(), None)
    }

    fn placements(name: &str, text: &str) -> (String, Option<String>) {
        (name.to_owned(), Some(text.to_owned()))
    }

    #[test]
    fn scenes_named_by_a_placement_file_are_not_listed_twice() {
        let files = [
            placements("a.placements.ron", r#"(level: Some("levels/a.glb"))"#),
            file("a.glb"),
            file("b.glb"),
            file("README.md"),
        ];
        assert_eq!(
            find_levels(&files),
            ["levels/a.placements.ron", "levels/b.glb"]
        );
    }

    #[test]
    fn broken_placement_files_are_still_listed() {
        let files = [placements("x.placements.ron", "(oops"), file("x.glb")];
        assert_eq!(
            find_levels(&files),
            ["levels/x.glb", "levels/x.placements.ron"]
        );
    }
}
