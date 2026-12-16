//! Frame pacing (bevy_framepace): caps the frame rate and lowers input latency.
//! The limit itself comes from the render settings (`atmosphere/quality.rs`).

use bevy::prelude::*;
use bevy_framepace::FramepacePlugin;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(FramepacePlugin);
}
