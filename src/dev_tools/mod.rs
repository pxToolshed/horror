//! Only with `--features dev`: debugging aids.
//!
//! - F1: show collision shapes (`physics_debug`)
//! - F2: level panel, switches between the levels in `assets/levels/` (`level_panel`)
//! - F3: stats overlay, cycles compact -> full -> hidden (`stats_overlay`)
//! - F11: movement and view panel, saves `movement.ron`, `view.ron` and `camera_motion.ron`;
//!   test buttons for camera hits, trauma and fear (`player_panel`, `camera_motion_panel`)
//! - F12: rendering and app panel, saves `render.ron`; test buttons for post effects, camera
//!   shock, particles and decals (`render_panel`)
//! - BRP server for Claude/MCP on port 15702 (`remote`)
//!
//! What the panels share (keys, cursor, saving) lives in `panels`.

use bevy::prelude::*;

mod camera_motion_panel;
mod level_panel;
mod panels;
mod physics_debug;
mod player_panel;
mod remote;
mod render_panel;
mod stats_overlay;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        remote::plugin,
        physics_debug::plugin,
        panels::plugin,
        stats_overlay::plugin,
        level_panel::plugin,
        player_panel::plugin,
        render_panel::plugin,
    ));
}
