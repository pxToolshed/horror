//! Player actions and their bindings. Other modules only read the actions
//! (`Action<Move>` etc.), never keys directly, so bindings stay in one place.

use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;

use super::Player;

/// Mouse sensitivity (radians per pixel).
const MOUSE_SENSITIVITY: f32 = 0.002;

pub(super) fn plugin(app: &mut App) {
    app.add_input_context::<Player>();
}

/// Walk (WASD / left stick). x = right, y = forward.
#[derive(InputAction)]
#[action_output(Vec2)]
pub struct Move;

/// Look around (mouse). x = horizontal, y = vertical.
#[derive(InputAction)]
#[action_output(Vec2)]
pub struct Look;

/// Crouch while held.
#[derive(InputAction)]
#[action_output(bool)]
pub struct Crouch;

/// Switch between first-person and isometric view (prototype, see `view`).
#[derive(InputAction)]
#[action_output(bool)]
pub struct ToggleView;

/// Actions and bindings for the player.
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
