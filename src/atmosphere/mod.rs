//! Image pipeline and mood (milestone plan "Atmosphere").
//!
//! - `settings`: HDR, tonemapping, anti-aliasing, debanding, shadow quality, bloom, SSAO and volumetric fog for every 3D camera. The values
//!   live in `assets/settings/render.ron` and are picked up immediately in dev builds whenever
//!   the file changes.
//! - `exposure`: fixed exposure per zone (`ExposureZone`) with a smooth blend when switching
//!   zones (feels like eye adaptation but stays fully controllable).
//! - `textures`: default sampler for the retro pixel look ([`pixel_art_sampler`]) and the
//!   texel density shared with upstruct.
//! - `zones`: box volumes from upstruct that override exposure, ambient light, distance fog and sky.
//! - `ambient`: ambient light per zone, blended like the exposure.
//! - `lights`: corrections for glTF lights, shadow candidates and the shadow budget.
//! - `flicker`: flickering lights whose lamp glow flickers along.
//! - `lamps`: a light and its glow as one lamp, dimmed by flickering and switched by signals.
//! - `probes`: baked indirect light (irradiance volumes, reflection probes) from upstruct.
//! - `distance_fog`: base haze per zone, blended like the exposure.
//! - `volumetric`: fog volumes from upstruct for Bevy's volumetric fog (off by default).
//! - `glows`: soft light cones and halos in the fog around lights with `volumetric: true`.
//! - `sky`: procedural pixel sky per zone, with an optional painted sky map from upstruct over it.
//! - `particles`: dust, embers, sparks, debris and smoke as lit pixel squares.
//! - `decals`: projected stains, puddles, blood and bullet holes (runtime and from upstruct).
//! - `post_process`: colour grading, vignette, lens effects and film grain per zone, plus
//!   camera shocks for gameplay ([`CameraShock`]).
//! - `quality`: quality presets (Low to Ultra), the player's settings file, vsync and FPS cap.
//! - `render_scale`: renders the 3D scene at a lower resolution and stretches it over the window.
//! - `emissive`: glTF emissive surfaces follow the exposure (bloom itself is set in `settings`).
//!
//! The module attaches itself to every entity with `Camera3d` without knowing the camera
//! modules of other features.

use bevy::prelude::*;

mod ambient;
mod decals;
mod distance_fog;
mod emissive;
mod exposure;
mod flicker;
mod glows;
mod lamps;
mod level_lighting;
mod lights;
mod particles;
mod post_process;
mod probes;
mod quality;
mod render_scale;
mod settings;
mod sky;
mod textures;
mod volumetric;
mod zones;

pub use decals::{DecalKind, SpawnDecal};
pub use particles::{EffectKind, SpawnEffect};
pub use post_process::CameraShock;
pub use quality::{Quality, UserSettings};
pub use settings::RenderSettings;
pub use textures::pixel_art_sampler;
pub use zones::ZoneProbe;
// Exposed only for the dev tools (overlay).
#[cfg(feature = "dev")]
pub use exposure::ExposureAdaptation;
// Exposed only for the dev tools (sky switch in the level panel).
#[cfg(feature = "dev")]
pub use sky::{SkyFilter, SkyMap, SkyMapChoice, SkyMapOverride};

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        settings::plugin,
        textures::plugin,
        zones::plugin,
        exposure::plugin,
        ambient::plugin,
        lights::plugin,
        lamps::plugin,
        emissive::plugin,
        probes::plugin,
        distance_fog::plugin,
        volumetric::plugin,
        glows::plugin,
        sky::plugin,
        particles::plugin,
        decals::plugin,
        post_process::plugin,
    ))
    .add_plugins((
        level_lighting::plugin,
        quality::plugin,
        render_scale::plugin,
    ));
}
