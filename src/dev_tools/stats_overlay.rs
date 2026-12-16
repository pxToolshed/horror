//! Stats-Overlay oben links: Performance und Zustand der Spielfigur. F3 blendet es aus.
//!
//! Neue Werte: eine Zeile in `update_overlay` ergänzen.

use std::fmt::Write;
use std::time::Duration;

use avian3d::prelude::*;
use bevy::diagnostic::{
    DiagnosticPath, DiagnosticsStore, EntityCountDiagnosticsPlugin, FrameTimeDiagnosticsPlugin,
};
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use bevy_tnua::prelude::*;

use crate::atmosphere::{ExposureAdaptation, RenderSettings};
use crate::player::{ControlScheme, ControlSchemeActionDiscriminant, LookAngles, Player, ViewMode};

/// Wie oft der Text aktualisiert wird; jedes Frame wäre unlesbar.
const REFRESH_INTERVAL: Duration = Duration::from_millis(100);
const FONT_SIZE: f32 = 14.0;

pub(super) fn plugin(app: &mut App) {
    // Andere Dev-Tools (z. B. `remote`) bringen die Diagnose-Plugins evtl. schon mit;
    // doppelt hinzufügen würde abstürzen.
    if !app.is_plugin_added::<FrameTimeDiagnosticsPlugin>() {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default());
    }
    if !app.is_plugin_added::<EntityCountDiagnosticsPlugin>() {
        app.add_plugins(EntityCountDiagnosticsPlugin::default());
    }
    app.add_systems(Startup, spawn_overlay).add_systems(
        Update,
        (
            toggle_overlay,
            update_overlay.run_if(on_timer(REFRESH_INTERVAL)),
        ),
    );
}

#[derive(Component)]
struct StatsOverlay;

fn spawn_overlay(mut commands: Commands) {
    commands.spawn((
        Name::new("Stats-Overlay"),
        StatsOverlay,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(FONT_SIZE),
            ..default()
        },
        TextColor(Color::srgb(0.6, 1.0, 0.6)),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
        Node {
            position_type: PositionType::Absolute,
            top: px(8),
            left: px(8),
            padding: UiRect::all(px(6)),
            ..default()
        },
    ));
}

fn toggle_overlay(
    keys: Res<ButtonInput<KeyCode>>,
    mut overlay: Single<&mut Visibility, With<StatsOverlay>>,
) {
    if keys.just_pressed(KeyCode::F3) {
        overlay.toggle_visible_hidden();
    }
}

fn update_overlay(
    diagnostics: Res<DiagnosticsStore>,
    player: Single<
        (
            &Transform,
            &LinearVelocity,
            &LookAngles,
            &TnuaController<ControlScheme>,
        ),
        With<Player>,
    >,
    render: Res<RenderSettings>,
    exposure: Query<&ExposureAdaptation>,
    view: Res<ViewMode>,
    mut overlay: Single<&mut Text, With<StatsOverlay>>,
) {
    let (transform, velocity, look, controller) = *player;
    let smoothed = |path: &DiagnosticPath| {
        diagnostics
            .get(path)
            .and_then(|d| d.smoothed())
            .unwrap_or(0.0)
    };

    let horizontal_speed = velocity.with_y(0.0).length();
    let grounded = match controller.is_airborne() {
        Ok(false) => "am Boden",
        Ok(true) => "in der Luft",
        Err(_) => "?",
    };
    let crouching = matches!(
        controller.action_discriminant(),
        Some(ControlSchemeActionDiscriminant::Crouch)
    );
    let pos = transform.translation;

    let text = &mut overlay.0;
    text.clear();
    let _ = writeln!(
        text,
        "FPS      {:>6.0}  ({:.1} ms)",
        smoothed(&FrameTimeDiagnosticsPlugin::FPS),
        smoothed(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
    );
    let _ = writeln!(
        text,
        "Entities {:>6.0}",
        smoothed(&EntityCountDiagnosticsPlugin::ENTITY_COUNT)
    );
    let _ = writeln!(
        text,
        "Tempo    {horizontal_speed:>6.2} m/s  (vertikal {:+.2})",
        velocity.y
    );
    let _ = writeln!(
        text,
        "Position {:>6.2} {:>6.2} {:>6.2}",
        pos.x, pos.y, pos.z
    );
    let _ = writeln!(text, "View     {:?} (V)", *view);
    let _ = writeln!(
        text,
        "Blick    {:>6.0} / {:.0} Grad",
        look.yaw.to_degrees().rem_euclid(360.0),
        look.pitch.to_degrees()
    );
    let _ = writeln!(
        text,
        "Zustand  {grounded}{}",
        if crouching { ", geduckt" } else { "" }
    );
    let _ = write!(
        text,
        "Render   {:?}, {:?}, shadows {:?}, bloom {}, ssao {}, volumetric {}, post {}",
        render.tonemapping,
        render.anti_aliasing,
        render.shadows.filtering,
        on_off(render.bloom.enabled),
        on_off(render.ssao.enabled),
        on_off(render.volumetric.enabled),
        on_off(render.post.enabled)
    );
    if let Some(adaptation) = exposure.iter().next() {
        let _ = write!(
            text,
            "\nEV100    {:>6.2}{}",
            adaptation.current_ev100,
            if adaptation.is_settled() {
                String::new()
            } else {
                format!(" -> {:.2}", adaptation.target_ev100)
            }
        );
    }
}

fn on_off(enabled: bool) -> &'static str {
    if enabled { "on" } else { "off" }
}
