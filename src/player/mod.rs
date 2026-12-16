//! Player character: physics-based controller (Tnua + Avian), input through
//! bevy_enhanced_input, a first-person camera at eye height and prototype shoulder and iso views.
//!
//! - `input`: actions and key bindings
//! - `movement`: turns input into commands for the Tnua controller
//! - `camera`: mouse look, eye height while crouching, cursor grab
//! - `character`: the character model from upstruct (Idle/Walk animations, facing)
//! - `view`: prototype cycle between first person, shoulder and isometric views (V), placeholder
//!   body
//! - `shoulder_camera`: over-the-shoulder camera, pulled in front of walls
//! - `iso_camera`: iso camera follow and mouse aim
//! - `occlusion`: walls between iso camera and player turn see-through

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_tnua::builtins::{TnuaBuiltinCrouch, TnuaBuiltinCrouchConfig, TnuaBuiltinWalkConfig};
use bevy_tnua::prelude::*;
use bevy_tnua_avian3d::prelude::*;

mod camera;
mod character;
mod input;
mod iso_camera;
mod movement;
mod occlusion;
mod shoulder_camera;
mod spawn;
mod view;

use camera::PlayerCamera;
use input::player_actions;
// Only the dev tools (overlay, inspector) read these from outside the player module.
#[cfg(feature = "dev")]
pub use view::{IsoCameraSettings, ShoulderCameraSettings, ViewMode};

// Body dimensions in metres. The capsule floats above the ground (Tnua's approach), so
// small steps are climbed automatically.
const CAPSULE_RADIUS: f32 = 0.3;
const CAPSULE_HALF_LENGTH: f32 = 0.35;
/// Distance from capsule centre to ground when standing. Must exceed radius + half length.
pub(super) const FLOAT_HEIGHT: f32 = 1.0;
/// How far the capsule sinks when crouching.
const CROUCH_OFFSET: f32 = -0.3;
const WALK_SPEED: f32 = 2.5;
const CROUCH_SPEED: f32 = 1.2;
/// Start position when the level has no spawn marker (see `spawn`).
const SPAWN_POINT: Vec3 = Vec3::new(0.0, 1.5, 6.0);

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        TnuaControllerPlugin::<ControlScheme>::new(FixedUpdate),
        input::plugin,
        movement::plugin,
        camera::plugin,
        view::plugin,
        shoulder_camera::plugin,
        iso_camera::plugin,
        occlusion::plugin,
        spawn::plugin,
        character::plugin,
    ))
    .add_systems(Startup, spawn_player);
}

/// Marks the player character.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
pub struct Player;

/// View direction in radians. The body itself does not rotate (rotation locked),
/// only the camera does; movement follows `yaw`.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
pub struct LookAngles {
    pub yaw: f32,
    pub pitch: f32,
}

/// Movements the Tnua controller can perform.
#[derive(TnuaScheme)]
#[scheme(basis = TnuaBuiltinWalk)]
pub enum ControlScheme {
    Crouch(TnuaBuiltinCrouch),
}

fn spawn_player(mut commands: Commands) {
    commands.spawn_scene(bsn! {
        #Player
        Player
        LookAngles
        Visibility
        Transform::from_translation(SPAWN_POINT)
        spawn::AwaitingSpawn
        // Physics: a dynamic body that cannot tip over
        RigidBody::Dynamic
        Collider::capsule(CAPSULE_RADIUS, CAPSULE_HALF_LENGTH * 2.0)
        LockedAxes::ROTATION_LOCKED
        // Smooths rendering between fixed physics steps
        TransformInterpolation
        // Controller
        TnuaController<ControlScheme>
        TnuaConfig<ControlScheme>(asset_value(ControlSchemeConfig {
            basis: TnuaBuiltinWalkConfig {
                speed: WALK_SPEED,
                float_height: FLOAT_HEIGHT,
                acceleration: 30.0,
                ..Default::default()
            },
            crouch: TnuaBuiltinCrouchConfig {
                float_offset: CROUCH_OFFSET,
                ..Default::default()
            },
        }))
        TnuaAvian3dSensorShape(Collider::cylinder(CAPSULE_RADIUS - 0.01, 0.0))
        @{player_actions()}
        Children [
            PlayerCamera
        ]
    });
}
