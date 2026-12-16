//! Bildpipeline und Stimmung (Meilenstein-Plan „Atmosphäre“).
//!
//! - `settings`: HDR, Tonemapping, Kantenglättung und Debanding für jede 3D-Kamera. Die Werte
//!   stehen in `assets/settings/render.ron` und werden im Dev-Build bei jeder Änderung
//!   der Datei sofort übernommen.
//! - `exposure`: feste Belichtung pro Zone ([`ExposureZone`]) mit weicher Überblendung beim
//!   Zonenwechsel (wirkt wie Augenanpassung, bleibt aber vollständig steuerbar).
//!
//! Das Modul hängt sich an jede Entity mit `Camera3d`, ohne die Kamera-Module anderer
//! Features zu kennen.

use bevy::prelude::*;

mod exposure;
mod settings;

pub use settings::RenderSettings;
// Nur für die Dev-Werkzeuge (Overlay, Vergleichstasten) nach außen sichtbar.
#[cfg(feature = "dev")]
pub use exposure::ExposureAdaptation;
#[cfg(feature = "dev")]
pub use settings::{AntiAliasing, SmaaQuality};

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((settings::plugin, exposure::plugin));
}
