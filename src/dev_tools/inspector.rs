//! F4 blendet einen Inspector für die Render-Einstellungen ein (Schieberegler statt
//! Zahlen tippen). Änderungen gelten nur bis zum Neustart bzw. bis `render.ron` gespeichert
//! wird; was gefällt, gehört in die Datei.
//!
//! Beim Öffnen wird der Mauszeiger freigegeben. Solange die Maus über dem Fenster ist (oder
//! ein Eingabefeld aktiv ist), schluckt egui Klicks und Tasten, damit das Spiel sie nicht
//! als Umschauen, Laufen oder „Maus fangen“ versteht. Ein Klick neben das Fenster fängt
//! die Maus wie gewohnt wieder fürs Spiel.

use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_inspector_egui::DefaultInspectorConfigPlugin;
use bevy_inspector_egui::bevy_egui::{
    EguiContext, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext, egui,
};
use bevy_inspector_egui::bevy_inspector;

use crate::atmosphere::RenderSettings;

/// Fenstergröße beim ersten Öffnen (logische Pixel); danach frei veränderbar.
const WINDOW_SIZE: [f32; 2] = [420.0, 520.0];
/// Abstand vom rechten oberen Fensterrand, damit das Stats-Overlay (links) frei bleibt.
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

/// Lässt egui Maus- und Tastatureingaben wegnehmen, solange es sie selbst braucht.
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
    egui::Window::new("Render-Einstellungen (F4)")
        .default_size(WINDOW_SIZE)
        .pivot(egui::Align2::RIGHT_TOP)
        .default_pos([screen.right() - WINDOW_MARGIN, screen.top() + WINDOW_MARGIN])
        .resizable(true)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                bevy_inspector::ui_for_resource::<RenderSettings>(world, ui);
            });
        });
}
