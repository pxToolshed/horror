//! Player actions and their bindings. Other modules only read the actions
//! (`Action<Move>` etc.), never keys directly, so bindings stay in one place.

use bevy::prelude::*;
use bevy_enhanced_input::prelude::*;

use super::Player;

pub(super) fn plugin(app: &mut App) {
    app.add_input_context::<Player>();
}

/// Walk (WASD / left stick). x = right, y = forward.
#[derive(InputAction)]
#[action_output(Vec2)]
pub struct Move;

/// Look around (mouse, in pixels). x = horizontal, y = vertical. Scaled by the mouse
/// sensitivity in `MovementSettings` (see `camera`).
#[derive(InputAction)]
#[action_output(Vec2)]
pub struct Look;

/// Crouch while held.
#[derive(InputAction)]
#[action_output(bool)]
pub struct Crouch;

/// Jump while held (only when enabled in `MovementSettings`; holding longer jumps higher).
#[derive(InputAction)]
#[action_output(bool)]
pub struct Jump;

/// Grab the prop in view or use the button or lever in view, or let go of the held prop (see
/// `interaction`).
#[derive(InputAction)]
#[action_output(bool)]
pub struct Grab;

/// Throw the carried prop (see `interaction`).
#[derive(InputAction)]
#[action_output(bool)]
pub struct Throw;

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
            Action::<Jump>::new()
            Bindings [
                Binding(KeyCode::Space)
                --
                Binding(GamepadButton::South)
            ]
            --
            Action::<Grab>::new()
            Bindings [
                Binding(KeyCode::KeyE)
                --
                Binding(GamepadButton::West)
            ]
            --
            Action::<Throw>::new()
            Bindings [
                Binding(MouseButton::Left)
                --
                Binding(GamepadButton::RightTrigger2)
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
