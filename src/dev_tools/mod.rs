//! Only with `--features dev`: debugging aids.
//!
//! - F1: show collision shapes (`physics_debug`) and how far planted feet slide (`foot_drift`)
//! - F2: level panel, switches between the levels in `assets/levels/` (`level_panel`)
//! - F3: stats overlay, cycles compact -> full -> hidden; the full overlay includes the walk
//!   animation and foot drift (`stats_overlay`)
//! - F5: AI panel: NPC settings per kind (saves `stalker.ron` and `companion.ron`), each NPC's
//!   decision and scores, spawn and navmesh buttons; draws distances, field of view, threats,
//!   where NPCs look and the navmesh (`ai_panel`)
//! - F11: movement and view panel, saves `movement.ron`, `locomotion.ron`, `view.ron`,
//!   `camera_motion.ron` and `outfits.ron`; test buttons for camera hits, trauma and fear; the
//!   player's clothes per slot and preset (`player_panel`, `camera_motion_panel`, `outfit_panel`)
//! - F12: rendering and app panel, saves `render.ron`; test buttons for post effects, camera
//!   shock, particles and decals (`render_panel`)
//! - BRP server for Claude/MCP on port 15702 (`remote`)
//!
//! What the panels share (keys, cursor, saving) lives in `panels`; how they draw settings
//! (aligned tables, collapsible groups, colour pickers) in `settings_ui`.

use bevy::prelude::*;

mod ai_panel;
mod camera_motion_panel;
mod foot_drift;
mod level_panel;
mod outfit_panel;
mod panels;
mod physics_debug;
mod player_panel;
mod remote;
mod render_panel;
mod settings_ui;
mod stats_overlay;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        remote::plugin,
        physics_debug::plugin,
        foot_drift::plugin,
        panels::plugin,
        stats_overlay::plugin,
        level_panel::plugin,
        player_panel::plugin,
        render_panel::plugin,
        ai_panel::plugin,
    ));
}
