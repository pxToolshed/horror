//! Spielfigur aus der Ich-Perspektive: physikbasierter Controller (Tnua + Avian),
//! Eingaben über bevy_enhanced_input und eine Kamera auf Augenhöhe.
//!
//! - `input`: Aktionen und Tastenbelegung
//! - `movement`: übersetzt Eingaben in Befehle für den Tnua-Controller
//! - `camera`: Mausblick, Augenhöhe beim Ducken, Mauszeiger fangen
//! - `view`: prototype toggle between first person and an isometric view (V), placeholder body
//! - `iso_camera`: iso camera follow and mouse aim
//! - `occlusion`: walls between iso camera and player turn see-through

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_tnua::builtins::{TnuaBuiltinCrouch, TnuaBuiltinCrouchConfig, TnuaBuiltinWalkConfig};
use bevy_tnua::prelude::*;
use bevy_tnua_avian3d::prelude::*;

mod camera;
mod input;
mod iso_camera;
mod movement;
mod occlusion;
mod view;

use camera::PlayerCamera;
use input::player_actions;
pub use view::{IsoCameraSettings, ViewMode};

// Körpermaße in Metern. Die Kapsel schwebt über dem Boden (Tnua-Prinzip), dadurch
// werden kleine Stufen automatisch überwunden.
const CAPSULE_RADIUS: f32 = 0.3;
const CAPSULE_HALF_LENGTH: f32 = 0.35;
/// Abstand Kapselmitte zum Boden im Stand. Muss größer sein als Radius + halbe Länge.
const FLOAT_HEIGHT: f32 = 1.0;
/// Wie weit die Kapsel beim Ducken absinkt.
const CROUCH_OFFSET: f32 = -0.3;
const WALK_SPEED: f32 = 2.5;
const CROUCH_SPEED: f32 = 1.2;
const SPAWN_POINT: Vec3 = Vec3::new(0.0, 1.5, 6.0);

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        TnuaControllerPlugin::<ControlScheme>::new(FixedUpdate),
        input::plugin,
        movement::plugin,
        camera::plugin,
        view::plugin,
        iso_camera::plugin,
        occlusion::plugin,
    ))
    .add_systems(Startup, spawn_player);
}

/// Markiert die Spielfigur.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
pub struct Player;

/// Blickrichtung in Radiant. Der Körper selbst dreht sich nicht (Rotation gesperrt),
/// nur die Kamera; die Bewegung richtet sich nach `yaw`.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
pub struct LookAngles {
    pub yaw: f32,
    pub pitch: f32,
}

/// Bewegungsarten, die der Tnua-Controller ausführen kann.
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
        // Physik: dynamischer Körper, der nicht umkippen kann
        RigidBody::Dynamic
        Collider::capsule(CAPSULE_RADIUS, CAPSULE_HALF_LENGTH * 2.0)
        LockedAxes::ROTATION_LOCKED
        // Glättet die Darstellung zwischen den festen Physik-Schritten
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
