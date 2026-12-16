//! Vergleichstasten für die Bildpipeline (überschreiben `RenderSettings` bis zum nächsten
//! Speichern von `assets/settings/render.ron`):
//!
//! - F5: Tonemapper durchschalten
//! - F6: Kantenglättung zwischen SMAA und MSAA 4x wechseln

use bevy::prelude::*;

use crate::atmosphere::{AntiAliasing, RenderSettings, SmaaQuality};

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (cycle_tonemapping, toggle_anti_aliasing));
}

fn cycle_tonemapping(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<RenderSettings>) {
    if keys.just_pressed(KeyCode::F5) {
        settings.tonemapping = settings.tonemapping.next();
        info!("Tonemapping: {:?}", settings.tonemapping);
    }
}

fn toggle_anti_aliasing(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<RenderSettings>) {
    if keys.just_pressed(KeyCode::F6) {
        settings.anti_aliasing = match settings.anti_aliasing {
            AntiAliasing::Msaa4 => AntiAliasing::Smaa(SmaaQuality::High),
            AntiAliasing::Smaa(_) | AntiAliasing::Off => AntiAliasing::Msaa4,
        };
        info!("Kantenglättung: {:?}", settings.anti_aliasing);
    }
}
