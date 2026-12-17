//! F2: level panel. Lists the levels in `assets/levels/` (see `models::level_list`) and switches
//! to the one clicked; clicking the current level reloads it. The player starts again at the
//! new level's spawn marker.
//!
//! The level picked last is remembered in a local file (not in the repository) and loaded at
//! the next start.

use std::path::Path;

use bevy::prelude::*;
use bevy_inspector_egui::bevy_egui::{EguiPrimaryContextPass, egui};

use super::panels::{Panel, WINDOW_MARGIN, egui_context, panel_open};
use crate::level::{ActiveLevel, LoadLevel, StartLevel};
use crate::models::{AvailableLevels, LEVELS_DIR};

/// Remembers the level picked last (git-ignored).
const LAST_LEVEL_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/.dev_level");
const ASSETS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");
/// Bottom left, out of the way of the stats overlay (top left) and the other panels (right).
const WINDOW_WIDTH: f32 = 280.0;

pub(super) fn plugin(app: &mut App) {
    if let Some(path) = last_level() {
        info!("Starting with the level picked last: {path}");
        app.insert_resource(StartLevel(path));
    }
    app.add_systems(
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

fn level_panel(world: &mut World) {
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
        });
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
