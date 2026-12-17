//! Only with `--features dev`: debugging aids.
//!
//! - F1: show collision shapes (`physics_debug`)
//! - F2: toggle all post effects, Shift+F2: play a camera shock (`render_compare`)
//! - F3: stats overlay, cycles compact -> full -> hidden (`stats_overlay`)
//! - F4: inspector for the render settings, player movement and the cameras (`inspector`)
//! - F5: cycle tonemappers, Shift+F5: cycle quality presets (saved to the user settings),
//!   F6: toggle SMAA/MSAA, F7: toggle shadow filtering,
//!   F8: toggle bloom, F9: toggle SSAO, F10: toggle volumetric fog,
//!   F11: spawn a test particle effect, Shift+F11: place a test decal (`render_compare`)
//! - F12: screenshot to `screenshots/` (`screenshot`)
//! - BRP server for Claude/MCP on port 15702 (`remote`)

use bevy::prelude::*;

mod inspector;
mod physics_debug;
mod remote;
mod render_compare;
mod screenshot;
mod stats_overlay;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        remote::plugin,
        physics_debug::plugin,
        screenshot::plugin,
        stats_overlay::plugin,
        inspector::plugin,
        render_compare::plugin,
    ));
}
