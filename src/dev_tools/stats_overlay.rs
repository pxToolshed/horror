//! Stats overlay in the top left: performance and player state.
//!
//! F3 cycles compact (FPS and GPU time only) -> full -> hidden. It starts compact so it
//! covers as little of the view as possible. Drawn as an egui window like the panels, but it
//! only shows: clicks pass through and the cursor stays with the game.
//!
//! New values: add a line in `update_overlay`.

use std::collections::VecDeque;
use std::fmt::Write;
use std::time::Duration;

use avian3d::prelude::*;
use bevy::diagnostic::{
    DiagnosticPath, DiagnosticsStore, EntityCountDiagnosticsPlugin, FrameTimeDiagnosticsPlugin,
};
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::time::common_conditions::on_timer;
use bevy_inspector_egui::bevy_egui::{EguiPrimaryContextPass, egui};
use bevy_tnua::prelude::*;

use super::foot_drift::{DRIFT_TOLERANCE, FootDrift};
use super::panels::egui_context;
use crate::atmosphere::{ExposureAdaptation, RenderSettings};
use crate::player::{
    ControlScheme, ControlSchemeActionDiscriminant, DIRECTIONS, Foot, Gait, LookAngles, Player,
    ViewMode,
};

/// How often the text is refreshed; every frame would be unreadable.
const REFRESH_INTERVAL: Duration = Duration::from_millis(100);
/// Distance from the top left corner (logical pixels).
const MARGIN: f32 = 8.0;
const TEXT_COLOR: egui::Color32 = egui::Color32::from_rgb(153, 255, 153);
/// Frames kept for the "1 % low" value (about 15 s at 60 FPS).
const FRAME_HISTORY: usize = 1000;
/// How many of the most expensive GPU passes are listed.
const GPU_PASSES_SHOWN: usize = 5;

pub(super) fn plugin(app: &mut App) {
    // Other dev tools (e.g. `remote`) may already bring the diagnostics plugins;
    // adding them twice would panic.
    if !app.is_plugin_added::<FrameTimeDiagnosticsPlugin>() {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default());
    }
    if !app.is_plugin_added::<EntityCountDiagnosticsPlugin>() {
        app.add_plugins(EntityCountDiagnosticsPlugin::default());
    }
    // GPU time per render pass (Vulkan and DX12; elsewhere only CPU time).
    if !app.is_plugin_added::<RenderDiagnosticsPlugin>() {
        app.add_plugins(RenderDiagnosticsPlugin);
    }
    app.init_resource::<FrameTimes>()
        .init_resource::<OverlayMode>()
        .init_resource::<StatsText>()
        .add_systems(
            Update,
            (
                toggle_overlay,
                record_frame_time,
                update_overlay.run_if(on_timer(REFRESH_INTERVAL)),
            ),
        )
        .add_systems(
            EguiPrimaryContextPass,
            draw_overlay.run_if(not(resource_equals(OverlayMode::Hidden))),
        );
}

/// The overlay text, refreshed every [`REFRESH_INTERVAL`].
#[derive(Resource, Default)]
struct StatsText(String);

/// How much the overlay shows; F3 moves to the next mode.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
enum OverlayMode {
    /// One or two lines: FPS, 1 % low, GPU total.
    #[default]
    Compact,
    /// Everything.
    Full,
    Hidden,
}

impl OverlayMode {
    fn next(self) -> Self {
        match self {
            Self::Compact => Self::Full,
            Self::Full => Self::Hidden,
            Self::Hidden => Self::Compact,
        }
    }
}

/// Recent frame times in milliseconds, for the "1 % low" value.
#[derive(Resource, Default)]
struct FrameTimes(VecDeque<f32>);

impl FrameTimes {
    /// FPS of the slowest 1 % of the recorded frames.
    fn one_percent_low(&self) -> Option<f32> {
        if self.0.len() < 100 {
            return None;
        }
        let mut sorted: Vec<f32> = self.0.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        let slow = sorted[sorted.len() * 99 / 100];
        (slow > 0.0).then(|| 1000.0 / slow)
    }
}

fn record_frame_time(time: Res<Time<Real>>, mut times: ResMut<FrameTimes>) {
    if times.0.len() == FRAME_HISTORY {
        times.0.pop_front();
    }
    times.0.push_back(time.delta_secs() * 1000.0);
}

fn toggle_overlay(keys: Res<ButtonInput<KeyCode>>, mut mode: ResMut<OverlayMode>) {
    if keys.just_pressed(KeyCode::F3) {
        *mode = mode.next();
    }
}

fn draw_overlay(world: &mut World) {
    let Some(mut context) = egui_context(world) else {
        return;
    };
    let text = &world.resource::<StatsText>().0;
    egui::Window::new("Stats (F3)")
        .fixed_pos([MARGIN, MARGIN])
        .resizable(false)
        .collapsible(false)
        // Display only: the pointer passes through, so egui never takes input from the game.
        .interactable(false)
        .show(context.get_mut(), |ui| {
            ui.label(egui::RichText::new(text).monospace().color(TEXT_COLOR));
        });
}

fn update_overlay(
    diagnostics: Res<DiagnosticsStore>,
    player: Single<
        (
            &Transform,
            &LinearVelocity,
            &LookAngles,
            &Gait,
            &TnuaController<ControlScheme>,
        ),
        With<Player>,
    >,
    foot_drift: Res<FootDrift>,
    render: Res<RenderSettings>,
    frame_times: Res<FrameTimes>,
    exposure: Query<&ExposureAdaptation>,
    view: Res<ViewMode>,
    mode: Res<OverlayMode>,
    mut overlay: ResMut<StatsText>,
) {
    if *mode == OverlayMode::Hidden {
        return;
    }
    let (transform, velocity, look, gait, controller) = *player;
    let smoothed = |path: &DiagnosticPath| {
        diagnostics
            .get(path)
            .and_then(|d| d.smoothed())
            .unwrap_or(0.0)
    };

    let horizontal_speed = velocity.with_y(0.0).length();
    let grounded = match controller.is_airborne() {
        Ok(false) => "grounded",
        Ok(true) => "airborne",
        Err(_) => "?",
    };
    let crouching = matches!(
        controller.action_discriminant(),
        Some(ControlSchemeActionDiscriminant::Crouch)
    );
    let pos = transform.translation;

    let text = &mut overlay.0;
    text.clear();
    let _ = write!(
        text,
        "FPS      {:>6.0}  ({:.1} ms)",
        smoothed(&FrameTimeDiagnosticsPlugin::FPS),
        smoothed(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
    );
    match frame_times.one_percent_low() {
        Some(low) => {
            let _ = writeln!(text, "  1% low {low:.0}");
        }
        None => text.push('\n'),
    }
    // The most expensive render passes on the GPU.
    let mut passes: Vec<(&str, f64)> = diagnostics
        .iter()
        .filter_map(|d| {
            let path = d.path().as_str();
            let name = path.strip_prefix("render/")?.strip_suffix("/elapsed_gpu")?;
            Some((name, d.smoothed()?))
        })
        .collect();
    if passes.is_empty() && *mode == OverlayMode::Compact {
        // Drop the trailing newline of the FPS line.
        text.pop();
        return;
    }
    if !passes.is_empty() {
        passes.sort_by(|a, b| b.1.total_cmp(&a.1));
        let total: f64 = passes.iter().map(|p| p.1).sum();
        let _ = write!(text, "GPU      {total:>6.2} ms total");
        if *mode == OverlayMode::Compact {
            return;
        }
        text.push('\n');
        for (name, ms) in passes.iter().take(GPU_PASSES_SHOWN) {
            let _ = writeln!(text, "  {ms:>6.2} ms  {name}");
        }
    }
    let _ = writeln!(
        text,
        "Entities {:>6.0}",
        smoothed(&EntityCountDiagnosticsPlugin::ENTITY_COUNT)
    );
    let _ = writeln!(
        text,
        "Speed    {horizontal_speed:>6.2} m/s  (vertical {:+.2})",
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
        "Look     {:>6.0} / {:.0} deg",
        look.yaw.to_degrees().rem_euclid(360.0),
        look.pitch.to_degrees()
    );
    let _ = writeln!(
        text,
        "State    {grounded}{}",
        if crouching { ", crouching" } else { "" }
    );
    write_gait(text, gait, &foot_drift);
    let _ = write!(
        text,
        "Render   {:?}, {:?}, shadows {:?}, bloom {}, ssao {}, volumetric {}, glows {}, post {}",
        render.tonemapping,
        render.anti_aliasing,
        render.shadows.filtering,
        on_off(render.bloom.enabled),
        on_off(render.ssao.enabled),
        on_off(render.volumetric.enabled),
        on_off(render.light_glow.enabled),
        on_off(render.post.enabled)
    );
    let _ = write!(
        text,
        "\nQuality  {:?}, scale {:.0} %, vsync {}, fps cap {}",
        render.quality,
        render.render_scale * 100.0,
        on_off(render.vsync),
        if render.fps_limit == 0 {
            "off".to_string()
        } else {
            render.fps_limit.to_string()
        }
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

/// The walk animation: speed against the clips' speed, direction, blend, phase and foot drift.
fn write_gait(text: &mut String, gait: &Gait, drift: &FootDrift) {
    let _ = writeln!(
        text,
        "Walk     {:>6.2} / {:.2} m/s  x{:.2}  {:+.0} deg",
        gait.speed,
        gait.reference_speed,
        gait.playback_rate,
        gait.angle.to_degrees()
    );
    let mut clips: Vec<(&str, f32)> = DIRECTIONS
        .iter()
        .zip(gait.direction_weights)
        .filter(|(_, weight)| *weight >= 0.01)
        .map(|((name, _), weight)| (*name, weight))
        .collect();
    clips.sort_by(|a, b| b.1.total_cmp(&a.1));
    let clips: Vec<String> = clips
        .iter()
        .map(|(name, weight)| format!("{name} {:.0} %", weight * 100.0))
        .collect();
    let _ = writeln!(
        text,
        "Blend    walk {:.0} %: {}",
        gait.walk_weight * 100.0,
        clips.join(", ")
    );
    let foot = match gait.last_footstep {
        Some(Foot::Left) => "left",
        Some(Foot::Right) => "right",
        None => "-",
    };
    let drift_text = |index: usize| match drift.last[index] {
        Some(drift) => format!(
            "{:.1} cm{}",
            drift * 100.0,
            if drift > DRIFT_TOLERANCE { " !" } else { "" }
        ),
        None => "-".to_string(),
    };
    let _ = writeln!(
        text,
        "Gait     phase {:.2}, last step {foot}, drift L {} R {}",
        gait.phase,
        drift_text(0),
        drift_text(1)
    );
}

fn on_off(enabled: bool) -> &'static str {
    if enabled { "on" } else { "off" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f3_cycles_compact_full_hidden() {
        let start = OverlayMode::default();
        assert_eq!(start, OverlayMode::Compact);
        assert_eq!(start.next(), OverlayMode::Full);
        assert_eq!(start.next().next(), OverlayMode::Hidden);
        assert_eq!(start.next().next().next(), OverlayMode::Compact);
    }
}
