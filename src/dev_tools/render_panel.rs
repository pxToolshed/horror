//! F12: rendering and app panel. Edits all render settings (quality preset, render scale,
//! vsync, FPS limit and the whole image pipeline); "Save to render.ron" writes them to the
//! source file, which is applied again through hot reload. Unsaved changes last until restart
//! or until `render.ron` changes.
//!
//! The render settings are grouped into collapsible categories (`RENDER_CATEGORIES`).
//!
//! "Wind & springs" edits `wind.ron` and `springs.ron` (each with its own Save button) and
//! blows a test gust.
//!
//! Test buttons: toggle all post effects (before/after comparison), play a camera shock, spawn
//! the next particle effect in front of the camera, put the next decal where the camera looks.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy_inspector_egui::bevy_egui::{EguiPrimaryContextPass, egui};

use super::panels::{Panel, WINDOW_MARGIN, egui_context, panel_open, save_button, save_file};
use super::settings_ui::{Category, show_settings, show_settings_by_category};
use crate::WindGust;
use crate::atmosphere::{
    CameraShock, DecalKind, EffectKind, Quality, RenderSettings, SpawnDecal, SpawnEffect,
    UserSettings,
};
use crate::player::Player;
use crate::springs::SpringSettings;
use crate::wind::WindSettings;

const RENDER_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/settings/render.ron");
const WIND_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/settings/wind.ron");
const SPRINGS_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/settings/springs.ron");
/// The test gust: wind added at its peak (m/s) and how long it takes (s).
const TEST_GUST: (Vec3, f32) = (Vec3::new(6.0, 0.0, 0.0), 2.5);
/// Window size when first opened (logical pixels); freely resizable afterwards.
const WINDOW_SIZE: [f32; 2] = [440.0, 560.0];
/// How far in front of the camera test particles appear (metres).
const TEST_EFFECT_DISTANCE: f32 = 2.0;
/// How far a test decal may land from the camera (metres).
const TEST_DECAL_RANGE: f32 = 20.0;
/// How the panel groups the fields of `RenderSettings`; a field missing here shows up under
/// "Other" (and fails `render_categories_match_the_settings`).
const RENDER_CATEGORIES: &[Category] = &[
    Category {
        title: "Image & performance",
        fields: &[
            "quality",
            "render_scale",
            "vsync",
            "fps_limit",
            "texel_density",
            "anti_aliasing",
            "tonemapping",
            "deband",
            "exposure",
        ],
    },
    Category {
        title: "Light & shadows",
        fields: &[
            "ambient",
            "shadows",
            "ssao",
            "emissive",
            "light_glow",
            "npc_lights",
        ],
    },
    Category {
        title: "Fog & sky",
        fields: &["distance_fog", "volumetric", "sky"],
    },
    Category {
        title: "Post effects",
        fields: &["post", "bloom"],
    },
    Category {
        title: "Particles & decals",
        fields: &["particles", "decals"],
    },
];

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<TestCounters>()
        .add_systems(Update, quality_from_panel)
        .add_systems(
            EguiPrimaryContextPass,
            render_panel.run_if(panel_open(Panel::Render)),
        );
}

/// Which test effect and decal come next.
#[derive(Resource, Default)]
struct TestCounters {
    effect: usize,
    decal: usize,
}

#[derive(Clone, Copy)]
enum Action {
    TogglePost,
    Shock,
    Effect,
    Decal,
    Gust,
}

fn render_panel(world: &mut World) {
    let Some(mut context) = egui_context(world) else {
        return;
    };
    let ctx = context.get_mut();
    let screen = ctx.content_rect();
    let mut action = None;
    egui::Window::new("Rendering & App (F12)")
        .default_size(WINDOW_SIZE)
        .pivot(egui::Align2::RIGHT_TOP)
        .default_pos([screen.right() - WINDOW_MARGIN, screen.top() + WINDOW_MARGIN])
        .resizable(true)
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let post = world.resource::<RenderSettings>().post.enabled;
                let label = if post {
                    "Turn post effects off"
                } else {
                    "Turn post effects on"
                };
                if ui.button(label).clicked() {
                    action = Some(Action::TogglePost);
                }
                if ui.button("Camera shock").clicked() {
                    action = Some(Action::Shock);
                }
                if ui.button("Particle effect").clicked() {
                    action = Some(Action::Effect);
                }
                if ui.button("Decal").clicked() {
                    action = Some(Action::Decal);
                }
            });
            if save_button(ui, RENDER_FILE) {
                save_file(
                    RENDER_FILE,
                    world.resource::<RenderSettings>().to_file_text(),
                );
            }
            ui.separator();
            // Solid scroll bars take their own space instead of covering the controls.
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            egui::ScrollArea::vertical().show(ui, |ui| {
                show_settings_by_category::<RenderSettings>(world, ui, RENDER_CATEGORIES);
                egui::CollapsingHeader::new("Wind & springs").show(ui, |ui| {
                    if ui
                        .button("Gust")
                        .on_hover_text("Blows a test gust everywhere, also in still rooms")
                        .clicked()
                    {
                        action = Some(Action::Gust);
                    }
                    egui::CollapsingHeader::new("Wind").show(ui, |ui| {
                        show_settings::<WindSettings>(world, ui);
                        if save_button(ui, WIND_FILE) {
                            save_file(WIND_FILE, world.resource::<WindSettings>().to_file_text());
                        }
                    });
                    egui::CollapsingHeader::new("Springs").show(ui, |ui| {
                        show_settings::<SpringSettings>(world, ui);
                        if save_button(ui, SPRINGS_FILE) {
                            save_file(
                                SPRINGS_FILE,
                                world.resource::<SpringSettings>().to_file_text(),
                            );
                        }
                    });
                });
            });
        });
    let result = match action {
        Some(Action::TogglePost) => world.run_system_once(toggle_post),
        Some(Action::Shock) => world.run_system_once(camera_shock),
        Some(Action::Effect) => world.run_system_once(spawn_test_effect),
        Some(Action::Decal) => world.run_system_once(spawn_test_decal),
        Some(Action::Gust) => world.run_system_once(test_gust),
        None => Ok(()),
    };
    if let Err(error) = result {
        warn!("Render panel action failed: {error}");
    }
}

fn toggle_post(mut settings: ResMut<RenderSettings>) {
    settings.post.enabled = !settings.post.enabled;
    let state = if settings.post.enabled { "on" } else { "off" };
    info!("Post-processing: {state}");
}

fn camera_shock(mut commands: Commands) {
    commands.trigger(CameraShock {
        strength: 1.0,
        duration: 1.2,
    });
    info!("Camera shock");
}

fn test_gust(mut commands: Commands) {
    let (velocity, duration) = TEST_GUST;
    commands.trigger(WindGust { velocity, duration });
    info!("Wind gust");
}

fn spawn_test_effect(
    mut commands: Commands,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut counters: ResMut<TestCounters>,
) {
    const EFFECTS: [EffectKind; 4] = [
        EffectKind::Sparks,
        EffectKind::Debris,
        EffectKind::Embers,
        EffectKind::Smoke,
    ];
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    let kind = EFFECTS[counters.effect % EFFECTS.len()];
    counters.effect += 1;
    commands.trigger(SpawnEffect {
        kind,
        position: camera.translation() + camera.forward() * TEST_EFFECT_DISTANCE,
        direction: Vec3::Y,
        count: Some(30),
    });
    info!("Particle effect: {kind:?}");
}

fn spawn_test_decal(
    mut commands: Commands,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    players: Query<Entity, With<Player>>,
    spatial: SpatialQuery,
    mut counters: ResMut<TestCounters>,
) {
    const DECALS: [DecalKind; 5] = [
        DecalKind::Blood,
        DecalKind::BulletHole,
        DecalKind::Scorch,
        DecalKind::Puddle,
        DecalKind::Dirt,
    ];
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    // Look slightly down so a decal lands on the floor when nothing is straight ahead.
    let direction = (camera.forward().as_vec3() - Vec3::Y * 0.5).normalize();
    let Ok(direction) = Dir3::new(direction) else {
        return;
    };
    let Some(hit) = spatial.cast_ray(
        camera.translation(),
        direction,
        TEST_DECAL_RANGE,
        true,
        // The camera sits inside the player's collider; skip it.
        &SpatialQueryFilter::default().with_excluded_entities(players.iter()),
    ) else {
        info!("Decal: nothing within {TEST_DECAL_RANGE} m in view");
        return;
    };
    let kind = DECALS[counters.decal % DECALS.len()];
    counters.decal += 1;
    commands.trigger(SpawnDecal {
        kind,
        position: camera.translation() + direction * hit.distance,
        normal: hit.normal,
        size: None,
        angle: counters.decal as f32,
    });
    info!("Decal: {kind:?}");
}

/// `RenderSettings::quality` only names the resolved preset; editing it in the panel would
/// change the label and nothing else. Hand such an edit to the player's settings instead, so
/// the preset actually applies (and is saved to the user settings file like the options menu
/// would).
fn quality_from_panel(
    settings: Res<RenderSettings>,
    mut user: ResMut<UserSettings>,
    mut last_seen: Local<Option<Quality>>,
) {
    let quality = settings.quality;
    if last_seen
        .replace(quality)
        .is_none_or(|last| last == quality)
    {
        return;
    }
    // Changed by resolving the player's choice: nothing to hand over.
    if user.quality == Some(quality) {
        return;
    }
    user.quality = Some(quality);
    info!("Quality: {quality:?}");
}

#[cfg(test)]
mod tests {
    use bevy::reflect::Typed;

    use super::*;
    use crate::dev_tools::settings_ui::{uncategorized, unknown_fields};

    #[test]
    fn render_categories_match_the_settings() {
        let missing = uncategorized(RenderSettings::type_info(), RENDER_CATEGORIES);
        assert!(missing.is_empty(), "not in RENDER_CATEGORIES: {missing:?}");
        let unknown = unknown_fields(RenderSettings::type_info(), RENDER_CATEGORIES);
        assert!(unknown.is_empty(), "not in RenderSettings: {unknown:?}");
    }
}
