//! F4 toggles an inspector for the render settings (sliders instead of typing numbers), plus
//! the view mode and iso camera values.
//! Changes last until restart or until `render.ron` is saved; whatever works belongs in the
//! file.
//!
//! Opening it releases the cursor. While the pointer is over the window (or a text field is
//! focused), egui swallows clicks and keys so the game doesn't treat them as looking, walking
//! or grabbing the cursor. Clicking next to the window grabs the cursor for the game as usual.

use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_inspector_egui::DefaultInspectorConfigPlugin;
use bevy_inspector_egui::bevy_egui::{
    EguiContext, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext, egui,
};
use bevy_inspector_egui::bevy_inspector;

use crate::atmosphere::RenderSettings;
use crate::player::{IsoCameraSettings, ShoulderCameraSettings, ViewMode};

/// Window size when first opened (logical pixels); freely resizable afterwards.
const WINDOW_SIZE: [f32; 2] = [420.0, 520.0];
/// Margin from the top-right corner so the stats overlay (left) stays visible.
const WINDOW_MARGIN: f32 = 12.0;

pub(super) fn plugin(app: &mut App) {
    if !app.is_plugin_added::<EguiPlugin>() {
        app.add_plugins(EguiPlugin::default());
    }
    if !app.is_plugin_added::<DefaultInspectorConfigPlugin>() {
        app.add_plugins(DefaultInspectorConfigPlugin);
    }
    app.init_resource::<InspectorVisible>()
        .add_systems(Startup, absorb_input_over_egui)
        .add_systems(Update, toggle_inspector)
        .add_systems(
            EguiPrimaryContextPass,
            inspector_window.run_if(resource_equals(InspectorVisible(true))),
        );
}

#[derive(Resource, Default, PartialEq)]
struct InspectorVisible(bool);

/// Lets egui take mouse and keyboard input away from the game while it needs it.
fn absorb_input_over_egui(mut settings: ResMut<EguiGlobalSettings>) {
    settings.enable_absorb_bevy_input_system = true;
}

fn toggle_inspector(
    keys: Res<ButtonInput<KeyCode>>,
    mut visible: ResMut<InspectorVisible>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
) {
    if !keys.just_pressed(KeyCode::F4) {
        return;
    }
    visible.0 = !visible.0;
    if visible.0 {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
    }
}

fn inspector_window(world: &mut World) {
    let Ok(context) = world
        .query_filtered::<&mut EguiContext, With<PrimaryEguiContext>>()
        .single(world)
    else {
        return;
    };
    let mut context = context.clone();

    let ctx = context.get_mut();
    let screen = ctx.content_rect();
    egui::Window::new("Render settings (F4)")
        .default_size(WINDOW_SIZE)
        .pivot(egui::Align2::RIGHT_TOP)
        .default_pos([screen.right() - WINDOW_MARGIN, screen.top() + WINDOW_MARGIN])
        .resizable(true)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                bevy_inspector::ui_for_resource::<RenderSettings>(world, ui);
                ui.collapsing("View (V)", |ui| {
                    bevy_inspector::ui_for_resource::<ViewMode>(world, ui);
                    // Each resource draws its own grid; separate IDs keep them from clashing.
                    ui.push_id("shoulder_camera", |ui| {
                        bevy_inspector::ui_for_resource::<ShoulderCameraSettings>(world, ui);
                    });
                    ui.push_id("iso_camera", |ui| {
                        bevy_inspector::ui_for_resource::<IsoCameraSettings>(world, ui);
                    });
                });
            });
        });
}
