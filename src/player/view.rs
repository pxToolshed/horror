//! Prototype: cycle between the first-person view, an over-the-shoulder view and an isometric
//! view from above at an angle (V / gamepad Select), to compare them before deciding on one.
//!
//! [`ViewMode`] is the single source of truth. Systems of the other player modules use the run
//! conditions [`in_first_person`] / [`in_shoulder`] / [`in_isometric`]. Switching adjusts the
//! camera projection and the cursor. The placeholder body stands in for the character model
//! (`character`) in the third-person views while the model is not there (still loading, or the
//! file is missing).
//!
//! The iso camera itself (follow, aim, walls in the way) lives in `iso_camera`, the shoulder
//! camera in `shoulder_camera`.

use std::f32::consts::FRAC_PI_4;

use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_enhanced_input::prelude::*;
use serde::{Deserialize, Serialize};

use super::camera::{EYE_OFFSET_STANDING, PlayerCamera};
use super::character::ModelReady;
use super::input::ToggleView;
use super::{CAPSULE_HALF_LENGTH, CAPSULE_RADIUS, LookAngles, Player};

/// View at startup unless `assets/settings/view.ron` says otherwise.
pub(super) const DEFAULT_VIEW_MODE: ViewMode = ViewMode::FirstPerson;
/// Vertical field of view in first person (Bevy's default).
const FIRST_PERSON_FOV: f32 = FRAC_PI_4;

/// Placeholder body: a capsule like the collider plus a "nose" that shows the facing.
const BODY_COLOR: Color = Color::srgb(0.55, 0.5, 0.45);
const NOSE_SIZE: Vec3 = Vec3::new(0.12, 0.08, 0.2);
const NOSE_HEIGHT: f32 = 0.45;

pub(super) fn plugin(app: &mut App) {
    app.insert_resource(DEFAULT_VIEW_MODE)
        .init_resource::<IsoCameraSettings>()
        .init_resource::<ShoulderCameraSettings>()
        .add_observer(toggle_view)
        .add_observer(spawn_body)
        .add_systems(
            Update,
            (
                apply_view_mode,
                show_placeholder,
                face_body.run_if(not(in_first_person)),
            ),
        );
}

/// Which camera perspective the game uses right now.
#[derive(Resource, Reflect, Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[reflect(Resource)]
pub enum ViewMode {
    /// Through the character's eyes.
    #[default]
    FirstPerson,
    /// Third person, close behind and to the right of the character.
    Shoulder,
    /// From above at an angle, following the character; the mouse aims.
    Isometric,
}

impl ViewMode {
    /// V cycles: first person, shoulder, iso, first person.
    fn next(self) -> Self {
        match self {
            Self::FirstPerson => Self::Shoulder,
            Self::Shoulder => Self::Isometric,
            Self::Isometric => Self::FirstPerson,
        }
    }
}

/// Shoulder camera tuning; tweakable live in the movement and view panel (F11) or over BRP.
#[derive(Resource, Reflect, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct ShoulderCameraSettings {
    /// Distance behind the eyes (meters).
    pub distance: f32,
    /// Sideways offset; positive = over the right shoulder (meters).
    pub side: f32,
    /// Height above the eyes (meters).
    pub height: f32,
    /// Vertical field of view (radians).
    pub fov: f32,
    /// Radius of the sphere swept from the head to the camera; keeps the near plane out of walls.
    pub collision_radius: f32,
    /// How quickly the camera moves back out after a wall pushed it in (higher = faster).
    /// Pushing in is immediate.
    pub recover_smoothing: f32,
}

impl Default for ShoulderCameraSettings {
    fn default() -> Self {
        Self {
            distance: 1.2,
            side: 0.5,
            height: 0.1,
            fov: 55f32.to_radians(),
            collision_radius: 0.2,
            recover_smoothing: 6.0,
        }
    }
}

/// Iso camera tuning; tweakable live in the movement and view panel (F11) or over BRP.
#[derive(Resource, Reflect, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct IsoCameraSettings {
    /// Rotation around the vertical axis (radians). 45° looks along the room diagonal.
    pub yaw: f32,
    /// Downward tilt (radians). 90° would be straight top-down.
    pub pitch: f32,
    /// Distance from the focus point (meters).
    pub distance: f32,
    /// Vertical field of view (radians). Narrow = flatter, closer to a true isometric look.
    pub fov: f32,
    /// Focus point above the capsule center (meters).
    pub focus_height: f32,
    /// Walls between camera and player become this transparent (0 = invisible).
    pub occluder_alpha: f32,
}

impl Default for IsoCameraSettings {
    fn default() -> Self {
        Self {
            yaw: FRAC_PI_4,
            pitch: 55f32.to_radians(),
            distance: 16.0,
            fov: 30f32.to_radians(),
            focus_height: 0.0,
            occluder_alpha: 0.2,
        }
    }
}

pub fn in_first_person(mode: Res<ViewMode>) -> bool {
    *mode == ViewMode::FirstPerson
}

pub fn in_shoulder(mode: Res<ViewMode>) -> bool {
    *mode == ViewMode::Shoulder
}

pub fn in_isometric(mode: Res<ViewMode>) -> bool {
    *mode == ViewMode::Isometric
}

/// Visual stand-in for the player while there is no character model, only shown in the
/// third-person views. Rotated to the look direction.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
pub struct PlayerBody;

fn toggle_view(_: On<Start<ToggleView>>, mut mode: ResMut<ViewMode>) {
    *mode = mode.next();
}

fn spawn_body(
    add: On<Add<Player>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let material = materials.add(BODY_COLOR);
    commands.spawn((
        Name::new("Player body (placeholder)"),
        PlayerBody,
        ChildOf(add.entity),
        Transform::default(),
        // `show_placeholder` decides.
        Visibility::Hidden,
        children![
            (
                Mesh3d(meshes.add(Capsule3d::new(CAPSULE_RADIUS, CAPSULE_HALF_LENGTH * 2.0))),
                MeshMaterial3d(material.clone()),
            ),
            (
                Mesh3d(meshes.add(Cuboid::from_size(NOSE_SIZE))),
                MeshMaterial3d(material),
                Transform::from_xyz(0.0, NOSE_HEIGHT, -CAPSULE_RADIUS),
            ),
        ],
    ));
}

/// The placeholder shows only in the third-person views and only while the character model is missing.
fn show_placeholder(
    mode: Res<ViewMode>,
    models: Query<(), With<ModelReady>>,
    mut body: Query<&mut Visibility, With<PlayerBody>>,
) {
    let visibility = if *mode != ViewMode::FirstPerson && models.is_empty() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut body in &mut body {
        body.set_if_neq(visibility);
    }
}

/// Everything that changes once per switch: projection, camera pose, cursor.
/// Remembers what it applied last instead of relying on change detection, so a switch is not
/// lost if the camera does not exist yet.
fn apply_view_mode(
    mut applied: Local<Option<ViewMode>>,
    mode: Res<ViewMode>,
    iso: Res<IsoCameraSettings>,
    shoulder: Res<ShoulderCameraSettings>,
    camera: Single<(&mut Projection, &mut Transform), With<PlayerCamera>>,
    mut angles: Single<&mut LookAngles, With<Player>>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
) {
    if *applied == Some(*mode) {
        return;
    }
    *applied = Some(*mode);

    let (mut projection, mut transform) = camera.into_inner();
    if let Projection::Perspective(perspective) = projection.as_mut() {
        perspective.fov = match *mode {
            ViewMode::FirstPerson => FIRST_PERSON_FOV,
            ViewMode::Shoulder => shoulder.fov,
            ViewMode::Isometric => iso.fov,
        };
    }
    match *mode {
        ViewMode::FirstPerson => {
            // Back to eye height; keep the yaw the player was aiming at, look straight ahead.
            *transform = Transform::from_xyz(0.0, EYE_OFFSET_STANDING, 0.0);
            angles.pitch = 0.0;
            release_confined_cursor(&mut cursor);
        }
        ViewMode::Shoulder => {
            // `shoulder_camera` places the camera every frame; look straight ahead to start.
            angles.pitch = 0.0;
            release_confined_cursor(&mut cursor);
        }
        ViewMode::Isometric => {
            // The mouse aims with a visible cursor; it stays inside the window.
            cursor.grab_mode = CursorGrabMode::Confined;
            cursor.visible = true;
        }
    }
}

/// Coming from the iso view the cursor is confined and visible; free it, a click grabs it again
/// for mouse look. Switching between first person and shoulder keeps a grabbed cursor grabbed.
fn release_confined_cursor(cursor: &mut CursorOptions) {
    if cursor.grab_mode == CursorGrabMode::Confined {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
    }
}

/// Turns the placeholder body towards the look direction.
fn face_body(
    angles: Single<&LookAngles, With<Player>>,
    mut body: Single<&mut Transform, With<PlayerBody>>,
) {
    body.rotation = Quat::from_rotation_y(angles.yaw);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v_cycles_through_all_views() {
        let mut mode = ViewMode::FirstPerson;
        let mut seen = Vec::new();
        for _ in 0..3 {
            mode = mode.next();
            seen.push(mode);
        }
        assert_eq!(
            seen,
            [
                ViewMode::Shoulder,
                ViewMode::Isometric,
                ViewMode::FirstPerson
            ]
        );
    }
}
