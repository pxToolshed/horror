//! Aktionen der Spielfigur und ihre Belegung. Andere Module lesen nur die Aktionen
//! (`Action<Move>` usw.), nie Tasten direkt; so bleibt die Belegung an einer Stelle.

use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;

use super::Player;

/// Mausempfindlichkeit (Radiant pro Pixel).
const MOUSE_SENSITIVITY: f32 = 0.002;

pub(super) fn plugin(app: &mut App) {
    app.add_input_context::<Player>();
}

/// Laufen (WASD / linker Stick). x = rechts, y = vorwärts.
#[derive(InputAction)]
#[action_output(Vec2)]
pub struct Move;

/// Umschauen (Maus). x = horizontal, y = vertikal.
#[derive(InputAction)]
#[action_output(Vec2)]
pub struct Look;

/// Ducken, solange gehalten.
#[derive(InputAction)]
#[action_output(bool)]
pub struct Crouch;

/// Switch between first-person and isometric view (prototype, see `view`).
#[derive(InputAction)]
#[action_output(bool)]
pub struct ToggleView;

/// Aktionen und Belegungen für die Spielfigur.
pub(super) fn player_actions() -> impl Scene {
    bsn! {
        Actions<Player> [
            Action::<Move>::new()
            DeadZone
            Bindings [
                {preset::cardinal::wasd_keys()}
                --
                {preset::axial::left_stick()}
            ]
            --
            Action::<Look>::new()
            Bindings [
                Binding::mouse_motion()
                ~Scale::splat(MOUSE_SENSITIVITY)
            ]
            --
            Action::<Crouch>::new()
            Bindings [
                Binding(KeyCode::ControlLeft)
                --
                Binding(KeyCode::KeyC)
                --
                Binding(GamepadButton::East)
            ]
            --
            Action::<ToggleView>::new()
            Bindings [
                Binding(KeyCode::KeyV)
                --
                Binding(GamepadButton::Select)
            ]
        ]
    }
}
