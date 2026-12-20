//! F11: movement and view panel. Edits the player movement values, the walk animation,
//! pushing/carrying/throwing props, the current and start view and the shoulder and iso camera,
//! the camera motion (`camera_motion_panel`) and the player's clothes (`outfit_panel`); the Save
//! buttons write `movement.ron`, `locomotion.ron`, `interaction.ron`, `view.ron`,
//! `camera_motion.ron` and `outfits.ron` (the source files,
//! not copies in `target`). Saved files are applied again through hot reload.

use bevy::prelude::*;
use bevy_inspector_egui::bevy_egui::{EguiPrimaryContextPass, egui};
use bevy_inspector_egui::bevy_inspector;

use super::camera_motion_panel::camera_motion_section;
use super::outfit_panel::outfit_section;
use super::panels::{Panel, WINDOW_MARGIN, egui_context, panel_open, save_button, save_file};
use crate::interaction::InteractionSettings;
use crate::player::{
    IsoCameraSettings, LocomotionSettings, MovementSettings, ShoulderCameraSettings, StartView,
    ViewMode, ViewSettings,
};

const MOVEMENT_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/settings/movement.ron");
const LOCOMOTION_FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/settings/locomotion.ron"
);
const INTERACTION_FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/settings/interaction.ron"
);
const VIEW_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/settings/view.ron");
/// Window size when first opened (logical pixels); freely resizable afterwards.
const WINDOW_SIZE: [f32; 2] = [380.0, 520.0];
/// Left of the render panel, which sits in the top right corner.
const WINDOW_RIGHT_OFFSET: f32 = 460.0;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        EguiPrimaryContextPass,
        player_panel.run_if(panel_open(Panel::Player)),
    );
}

fn player_panel(world: &mut World) {
    let Some(mut context) = egui_context(world) else {
        return;
    };
    let ctx = context.get_mut();
    let screen = ctx.content_rect();
    egui::Window::new("Movement & View (F11)")
        .default_size(WINDOW_SIZE)
        .pivot(egui::Align2::RIGHT_TOP)
        .default_pos([
            screen.right() - WINDOW_RIGHT_OFFSET,
            screen.top() + WINDOW_MARGIN,
        ])
        .resizable(true)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::CollapsingHeader::new("Movement")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.push_id("movement", |ui| {
                            bevy_inspector::ui_for_resource::<MovementSettings>(world, ui);
                        });
                        if save_button(ui, MOVEMENT_FILE) {
                            save_file(
                                MOVEMENT_FILE,
                                world.resource::<MovementSettings>().to_file_text(),
                            );
                        }
                    });
                egui::CollapsingHeader::new("Walk animation")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.push_id("locomotion", |ui| {
                            bevy_inspector::ui_for_resource::<LocomotionSettings>(world, ui);
                        });
                        if save_button(ui, LOCOMOTION_FILE) {
                            save_file(
                                LOCOMOTION_FILE,
                                world.resource::<LocomotionSettings>().to_file_text(),
                            );
                        }
                    });
                egui::CollapsingHeader::new("Interaction")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.push_id("interaction", |ui| {
                            bevy_inspector::ui_for_resource::<InteractionSettings>(world, ui);
                        });
                        if save_button(ui, INTERACTION_FILE) {
                            save_file(
                                INTERACTION_FILE,
                                world.resource::<InteractionSettings>().to_file_text(),
                            );
                        }
                    });
                egui::CollapsingHeader::new("View")
                    .default_open(true)
                    .show(ui, |ui| {
                        // Each resource draws its own grid; separate IDs keep them from clashing.
                        ui.label("Current view (V)");
                        ui.push_id("view_mode", |ui| {
                            bevy_inspector::ui_for_resource::<ViewMode>(world, ui);
                        });
                        ui.label("Start view");
                        ui.push_id("start_view", |ui| {
                            bevy_inspector::ui_for_resource::<StartView>(world, ui);
                        });
                        ui.collapsing("Shoulder camera", |ui| {
                            ui.push_id("shoulder_camera", |ui| {
                                bevy_inspector::ui_for_resource::<ShoulderCameraSettings>(
                                    world, ui,
                                );
                            });
                        });
                        ui.collapsing("Iso camera", |ui| {
                            ui.push_id("iso_camera", |ui| {
                                bevy_inspector::ui_for_resource::<IsoCameraSettings>(world, ui);
                            });
                        });
                        if save_button(ui, VIEW_FILE) {
                            save_file(VIEW_FILE, view_settings(world).to_file_text());
                        }
                    });
                egui::CollapsingHeader::new("Camera motion")
                    .default_open(true)
                    .show(ui, |ui| camera_motion_section(world, ui));
                egui::CollapsingHeader::new("Outfit")
                    .default_open(false)
                    .show(ui, |ui| outfit_section(world, ui));
            });
        });
}

fn view_settings(world: &World) -> ViewSettings {
    ViewSettings {
        start_view: world.resource::<StartView>().0,
        shoulder: world.resource::<ShoulderCameraSettings>().clone(),
        iso: world.resource::<IsoCameraSettings>().clone(),
    }
}
