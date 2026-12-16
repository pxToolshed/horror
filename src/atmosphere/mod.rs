//! Image pipeline and mood (milestone plan "Atmosphere").
//!
//! - `settings`: HDR, tonemapping, anti-aliasing and debanding for every 3D camera. The values
//!   live in `assets/settings/render.ron` and are picked up immediately in dev builds whenever
//!   the file changes.
//! - `exposure`: fixed exposure per zone ([`ExposureZone`]) with a smooth blend when switching
//!   zones (feels like eye adaptation but stays fully controllable).
//! - `textures`: default sampler for the retro pixel look ([`pixel_art_sampler`]).
//!
//! The module attaches itself to every entity with `Camera3d` without knowing the camera
//! modules of other features.

use bevy::prelude::*;

mod exposure;
mod settings;
mod textures;

pub use settings::RenderSettings;
pub use textures::pixel_art_sampler;
// Exposed only for the dev tools (overlay, comparison keys).
#[cfg(feature = "dev")]
pub use exposure::ExposureAdaptation;
#[cfg(feature = "dev")]
pub use settings::{AntiAliasing, SmaaQuality};

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((settings::plugin, exposure::plugin));
}
