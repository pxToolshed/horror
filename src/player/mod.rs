//! Player character: physics-based controller (Tnua + Avian), input through
//! bevy_enhanced_input, a first-person camera at eye height and prototype shoulder and iso views.
//!
//! - `input`: actions and key bindings
//! - `movement`: turns input into commands for the Tnua controller
//! - `settings`: movement tuning values from `assets/settings/movement.ron`
//! - `camera`: mouse look, eye height while crouching, cursor grab
//! - `camera_motion`: head bob, breathing, turn sway, landing dip, shake, hits and fear tremor
//! - `character`: the character model from upstruct (Idle/Walk animations, facing)
//! - `view`: prototype cycle between first person, shoulder and isometric views (V), placeholder
//!   body
//! - `view_settings`: start view and camera tuning values from `assets/settings/view.ron`
//! - `shoulder_camera`: over-the-shoulder camera, pulled in front of walls
//! - `iso_camera`: iso camera follow and mouse aim
//! - `occlusion`: walls between iso camera and player turn see-through

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_tnua::builtins::{TnuaBuiltinCrouch, TnuaBuiltinJump};
use bevy_tnua::prelude::*;
use bevy_tnua_avian3d::prelude::*;

use crate::props::GameLayer;

mod camera;
mod camera_motion;
mod character;
mod input;
mod iso_camera;
mod movement;
mod occlusion;
mod settings;
mod shoulder_camera;
mod spawn;
mod view;
mod view_settings;

pub(crate) use camera::{EYE_OFFSET_STANDING, PlayerCamera};
pub use camera_motion::{CameraHit, CameraTrauma, FearLevel};
#[cfg(feature = "dev")]
pub use camera_motion::{CameraMotionSettings, CameraMotionState};
use input::player_actions;
pub(crate) use input::{Grab, Move, Throw};
pub use view::ViewMode;
// Only the dev tools (overlay, panels) read these from outside the player module.
#[cfg(feature = "dev")]
pub use settings::MovementSettings;
#[cfg(feature = "dev")]
pub use view::{IsoCameraSettings, ShoulderCameraSettings};
#[cfg(feature = "dev")]
pub use view_settings::{StartView, ViewSettings};

// Body dimensions in metres. The capsule floats above the ground (Tnua's approach), so
// small steps are climbed automatically.
const CAPSULE_RADIUS: f32 = 0.3;
/// Half the straight part when standing: the top is 1.8 m above the ground, so the eyes
/// (`character::MODEL_EYE_HEIGHT`) are inside with a little headroom.
const CAPSULE_HALF_LENGTH: f32 = 0.425;
/// Half the straight part when crouching: the top is 1.35 m above the ground.
const CROUCHED_CAPSULE_HALF_LENGTH: f32 = 0.2;
/// Distance from capsule centre to ground when standing. Must exceed radius + half length; the
/// gap below the capsule (0.35 m) is the highest step the player walks up.
pub(super) const FLOAT_HEIGHT: f32 = 1.075;
/// How far the capsule centre sinks when crouching: as much as the capsule gets shorter, so the
/// gap below it stays the same.
const CROUCH_OFFSET: f32 = CROUCHED_CAPSULE_HALF_LENGTH - CAPSULE_HALF_LENGTH;
/// Start position when the level has no spawn marker (see `spawn`).
const SPAWN_POINT: Vec3 = Vec3::new(0.0, 1.5, 6.0);

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        TnuaControllerPlugin::<ControlScheme>::new(FixedUpdate),
        input::plugin,
        movement::plugin,
        settings::plugin,
        camera::plugin,
        camera_motion::plugin,
        view::plugin,
        view_settings::plugin,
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
#[require(SpeedFactor, Crouching)]
pub struct Player;

/// Scales the walking speed, e.g. while pushing or dragging something (1 = normal). Set by
/// other features, read by `movement`.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
#[reflect(Component)]
pub struct SpeedFactor(pub f32);

impl Default for SpeedFactor {
    fn default() -> Self {
        Self(1.0)
    }
}

/// View direction in radians. The body itself does not rotate (rotation locked),
/// only the camera does; movement follows `yaw`.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
pub struct LookAngles {
    pub yaw: f32,
    pub pitch: f32,
}

/// Whether the player is crouched. Stays true after letting go of the key while there is no room
/// to stand up (set by `movement`).
#[derive(Component, Reflect, Default, Clone, Copy, Debug, PartialEq)]
#[reflect(Component)]
pub struct Crouching(pub bool);

/// Movements the Tnua controller can perform.
#[derive(TnuaScheme)]
#[scheme(basis = TnuaBuiltinWalk)]
pub enum ControlScheme {
    Crouch(TnuaBuiltinCrouch),
    Jump(TnuaBuiltinJump),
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
        // Props are pushed by `interaction` with a limited force, not by the body itself: every
        // other dynamic body acts as if it had infinite mass against the player.
        Dominance(-1)
        CollisionLayers::new(GameLayer::Player, LayerMask::ALL)
        // Smooths rendering between fixed physics steps
        TransformInterpolation
        // Controller
        TnuaController<ControlScheme>
        // Speeds and jump come from `settings::MovementSettings`.
        TnuaConfig<ControlScheme>(asset_value(settings::initial_controller_config()))
        TnuaAvian3dSensorShape(Collider::cylinder(CAPSULE_RADIUS - 0.01, 0.0))
        @{player_actions()}
        Children [
            PlayerCamera
        ]
    });
}
