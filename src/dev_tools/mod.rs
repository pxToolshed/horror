//! Nur mit `--features dev`: Debug-Hilfen.
//!
//! - F1: Kollisionsformen anzeigen (`physics_debug`)
//! - F3: Stats-Overlay ein/aus (`stats_overlay`)
//! - F12: Screenshot nach `screenshots/` (`screenshot`)

use bevy::prelude::*;

mod physics_debug;
mod screenshot;
mod stats_overlay;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        physics_debug::plugin,
        screenshot::plugin,
        stats_overlay::plugin,
    ));
}
