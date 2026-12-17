//! F2: level panel. Lists the levels in `assets/levels/` (see `models::level_list`) and switches
//! to the one clicked; clicking the current level reloads it. The player starts again at the
//! new level's spawn marker.
//!
//! The level picked last is remembered in a local file (not in the repository) and loaded at
//! the next start.
//!
//! Below the levels, the sky section lists the sky maps in `assets/levels/skies/` (rescanned
//! while the panel is open) and lays one over the sky instead of the level's own, or none.
//! The choice is for trying skies out: it stays across level switches until "Level default"
//! is picked again, is not saved and changes no level file.

use std::path::Path;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_inspector_egui::bevy_egui::{EguiPrimaryContextPass, egui};

use super::panels::{Panel, WINDOW_MARGIN, egui_context, panel_open};
use crate::atmosphere::{SkyFilter, SkyMap, SkyMapChoice, SkyMapOverride};
use crate::level::{ActiveLevel, LoadLevel, StartLevel};
use crate::models::{AvailableLevels, LEVELS_DIR};

/// Remembers the level picked last (git-ignored).
const LAST_LEVEL_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/.dev_level");
const ASSETS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");
/// Bottom left, out of the way of the stats overlay (top left) and the other panels (right).
const WINDOW_WIDTH: f32 = 280.0;
/// Sky maps, relative to `assets/`.
const SKIES_DIR: &str = "levels/skies";
/// How often the sky list is read again while the panel is open (new exports show up).
const SKY_RESCAN: Duration = Duration::from_secs(1);

pub(super) fn plugin(app: &mut App) {
    if let Some(path) = last_level() {
        info!("Starting with the level picked last: {path}");
        app.insert_resource(StartLevel(path));
    }
    app.init_resource::<AvailableSkies>().add_systems(
        EguiPrimaryContextPass,
        level_panel.run_if(panel_open(Panel::Level)),
    );
}

/// The level picked last, if its file still exists.
fn last_level() -> Option<String> {
    let path = std::fs::read_to_string(LAST_LEVEL_FILE).ok()?;
    let path = path.trim().to_owned();
    Path::new(ASSETS_DIR).join(&path).is_file().then_some(path)
}

/// Sky maps in [`SKIES_DIR`] (asset paths) and when they were read.
#[derive(Resource, Default)]
struct AvailableSkies {
    paths: Vec<String>,
    scanned: Option<Instant>,
}

impl AvailableSkies {
    fn rescan_if_due(&mut self) {
        if self.scanned.is_some_and(|at| at.elapsed() < SKY_RESCAN) {
            return;
        }
        self.scanned = Some(Instant::now());
        let names = std::fs::read_dir(Path::new(ASSETS_DIR).join(SKIES_DIR))
            .map(|entries| {
                entries
                    .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.paths = sky_maps(names);
    }
}

/// The sky maps among `names` (file names in [`SKIES_DIR`]): `.ktx2` files without the
/// distance files next to them, sorted, as asset paths.
fn sky_maps(names: Vec<String>) -> Vec<String> {
    let mut paths: Vec<String> = names
        .into_iter()
        .filter(|name| name.ends_with(".ktx2") && !name.ends_with(".depth.ktx2"))
        .map(|name| format!("{SKIES_DIR}/{name}"))
        .collect();
    paths.sort();
    paths
}

fn level_panel(world: &mut World) {
    world.resource_mut::<AvailableSkies>().rescan_if_due();
    let level_sky = world
        .query::<&SkyMap>()
        .iter(world)
        .next()
        .map(|map| (map.path().to_owned(), map.filter()));
    let mut sky_choice = world.resource::<SkyMapOverride>().0.clone();
    let Some(mut context) = egui_context(world) else {
        return;
    };
    let ctx = context.get_mut();
    let screen = ctx.content_rect();
    let active = world.resource::<ActiveLevel>().0.clone();
    let mut picked = None;
    egui::Window::new("Level (F2)")
        .pivot(egui::Align2::LEFT_BOTTOM)
        .default_pos([
            screen.left() + WINDOW_MARGIN,
            screen.bottom() - WINDOW_MARGIN,
        ])
        .default_width(WINDOW_WIDTH)
        .resizable(true)
        .show(ctx, |ui| {
            let levels = &world.resource::<AvailableLevels>().0;
            if levels.is_empty() {
                ui.label(format!("No levels in assets/{LEVELS_DIR}/"));
            }
            for path in levels {
                let name = path
                    .strip_prefix(LEVELS_DIR)
                    .map(|name| name.trim_start_matches('/'))
                    .unwrap_or(path);
                let current = *path == active;
                let hover = if current {
                    "Current level; click to reload"
                } else {
                    "Switch to this level"
                };
                if ui
                    .selectable_label(current, name)
                    .on_hover_text(hover)
                    .clicked()
                {
                    picked = Some(path.clone());
                }
            }
            ui.separator();
            ui.weak(format!("Current: {active}"));

            ui.separator();
            ui.strong("Sky");
            sky_section(
                ui,
                &world.resource::<AvailableSkies>().paths,
                level_sky.as_ref(),
                &mut sky_choice,
            );
        });
    let mut sky_override = world.resource_mut::<SkyMapOverride>();
    if sky_override.0 != sky_choice {
        sky_override.0 = sky_choice;
    }
    if let Some(path) = picked {
        remember(&path);
        world.trigger(LoadLevel { path });
    }
}

fn remember(path: &str) {
    if let Err(error) = std::fs::write(LAST_LEVEL_FILE, path) {
        warn!("Could not remember the level in {LAST_LEVEL_FILE}: {error}");
    }
}

fn sky_section(
    ui: &mut egui::Ui,
    skies: &[String],
    level_sky: Option<&(String, SkyFilter)>,
    choice: &mut SkyMapChoice,
) {
    let level_label = match level_sky {
        Some((path, _)) => format!("Level default ({})", sky_name(path)),
        None => "Level default (none)".to_owned(),
    };
    if ui
        .selectable_label(*choice == SkyMapChoice::Level, level_label)
        .on_hover_text("The sky map the level sets with `sky_texture`")
        .clicked()
    {
        *choice = SkyMapChoice::Level;
    }
    if ui
        .selectable_label(*choice == SkyMapChoice::None, "None")
        .on_hover_text("Only the procedural sky")
        .clicked()
    {
        *choice = SkyMapChoice::None;
    }
    if skies.is_empty() {
        ui.weak(format!("No sky maps in assets/{SKIES_DIR}/"));
    }
    for path in skies {
        let current = matches!(choice, SkyMapChoice::File { path: p, .. } if p == path);
        if ui
            .selectable_label(current, sky_name(path))
            .on_hover_text("Lay this sky map over the sky instead of the level's")
            .clicked()
            && !current
        {
            // The level knows how its own map was exported; any other starts smooth.
            let filter = level_sky
                .filter(|(level_path, _)| level_path == path)
                .map_or(SkyFilter::Smooth, |(_, filter)| *filter);
            *choice = SkyMapChoice::File {
                path: path.clone(),
                filter,
            };
        }
    }
    if let SkyMapChoice::File { filter, .. } = choice {
        ui.horizontal(|ui| {
            ui.label("Filter:");
            for option in SkyFilter::ALL {
                ui.selectable_value(filter, option, option.name())
                    .on_hover_text("Should match the export's sky_sampling");
            }
        });
    }
    ui.weak("Not saved; stays across level switches.");
}

/// `levels/skies/forest.ktx2` -> `forest`.
fn sky_name(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.strip_suffix(".ktx2").unwrap_or(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_list_skips_distance_files_and_other_files() {
        let names = ["forest.ktx2", "forest.depth.ktx2", "a.ktx2", "notes.txt"];
        assert_eq!(
            sky_maps(names.map(String::from).to_vec()),
            ["levels/skies/a.ktx2", "levels/skies/forest.ktx2"]
        );
        assert_eq!(sky_name("levels/skies/forest.ktx2"), "forest");
    }
}
