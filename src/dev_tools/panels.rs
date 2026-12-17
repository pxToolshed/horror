//! What the dev panels share: their keys, the egui setup and saving to a settings file.
//!
//! - F2: level panel (`level_panel`)
//! - F5: AI panel (`ai_panel`)
//! - F11: movement and view panel (`player_panel`)
//! - F12: rendering and app panel (`render_panel`)
//!
//! Each key opens and closes its panel; several can be open at once. Opening one releases the
//! cursor. While the pointer is over a panel (or a text field is focused), egui swallows clicks
//! and keys so the game doesn't treat them as looking, walking or grabbing the cursor. Clicking
//! next to the panels grabs the cursor for the game as usual.
//!
//! Hovering a value shows its doc comment from the code.

use std::path::Path;

use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_inspector_egui::DefaultInspectorConfigPlugin;
use bevy_inspector_egui::bevy_egui::{
    EguiContext, EguiGlobalSettings, EguiPlugin, PrimaryEguiContext, egui,
};

/// Margin from the window edges (logical pixels).
pub(super) const WINDOW_MARGIN: f32 = 12.0;

pub(super) fn plugin(app: &mut App) {
    if !app.is_plugin_added::<EguiPlugin>() {
        app.add_plugins(EguiPlugin::default());
    }
    if !app.is_plugin_added::<DefaultInspectorConfigPlugin>() {
        app.add_plugins(DefaultInspectorConfigPlugin);
    }
    app.init_resource::<OpenPanels>()
        .add_systems(Startup, absorb_input_over_egui)
        .add_systems(Update, toggle_panels);
}

/// The dev panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Panel {
    Level,
    Ai,
    Player,
    Render,
}

impl Panel {
    const ALL: [Self; 4] = [Self::Level, Self::Ai, Self::Player, Self::Render];

    fn key(self) -> KeyCode {
        match self {
            Self::Level => KeyCode::F2,
            Self::Ai => KeyCode::F5,
            Self::Player => KeyCode::F11,
            Self::Render => KeyCode::F12,
        }
    }
}

/// Which panels are open.
#[derive(Resource, Debug, Default)]
pub(super) struct OpenPanels {
    level: bool,
    ai: bool,
    player: bool,
    render: bool,
}

impl OpenPanels {
    fn flag(&mut self, panel: Panel) -> &mut bool {
        match panel {
            Panel::Level => &mut self.level,
            Panel::Ai => &mut self.ai,
            Panel::Player => &mut self.player,
            Panel::Render => &mut self.render,
        }
    }

    fn is_open(&self, panel: Panel) -> bool {
        match panel {
            Panel::Level => self.level,
            Panel::Ai => self.ai,
            Panel::Player => self.player,
            Panel::Render => self.render,
        }
    }
}

/// Run condition: `panel` is open.
pub(super) fn panel_open(panel: Panel) -> impl Fn(Res<OpenPanels>) -> bool {
    move |panels| panels.is_open(panel)
}

/// Lets egui take mouse and keyboard input away from the game while it needs it.
fn absorb_input_over_egui(mut settings: ResMut<EguiGlobalSettings>) {
    settings.enable_absorb_bevy_input_system = true;
}

fn toggle_panels(
    keys: Res<ButtonInput<KeyCode>>,
    mut panels: ResMut<OpenPanels>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
) {
    for panel in Panel::ALL {
        if !keys.just_pressed(panel.key()) {
            continue;
        }
        let open = panels.flag(panel);
        *open = !*open;
        if *open {
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
        }
    }
}

/// The primary egui context, cloned so the panel can borrow the world while drawing.
pub(super) fn egui_context(world: &mut World) -> Option<EguiContext> {
    world
        .query_filtered::<&mut EguiContext, With<PrimaryEguiContext>>()
        .single(world)
        .ok()
        .cloned()
}

/// Writes `text` to `path` and logs the outcome.
pub(super) fn save_file(path: &str, text: Result<String, ron::Error>) {
    let result = text
        .map_err(|error| error.to_string())
        .and_then(|text| std::fs::write(Path::new(path), text).map_err(|error| error.to_string()));
    match result {
        Ok(()) => info!("Saved {path}"),
        Err(error) => warn!("Could not save {path}: {error}"),
    }
}

/// A "Save to <file>" button; `file` is the path shown and written.
pub(super) fn save_button(ui: &mut egui::Ui, file: &str) -> bool {
    let name = Path::new(file)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(file);
    ui.button(format!("Save to {name}"))
        .on_hover_text(format!("Overwrites {file}"))
        .clicked()
}
