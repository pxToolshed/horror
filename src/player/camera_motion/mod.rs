//! Procedural camera motion on top of mouse look: walking bob, breathing, turn sway, landing
//! dip, shake (trauma), hit jolts and fear tremor. Tuning in `settings` (`camera_motion.ron`,
//! live in the movement and view panel, F11).
//!
//! The motion is a layer: `remove_motion` takes last frame's offset off the camera before the
//! camera systems place it, `apply_motion` adds the new offset after them, just before
//! transforms are propagated. So the camera systems (and anything else in `Update` that reads
//! the camera transform, such as aiming) always see the steady camera.
//!
//! The walking bob follows the gait (`locomotion`): the head is lowest when a foot lands.
//!
//! Walking bob, breathing, turn sway and the landing dip only move the first-person camera;
//! hits, shake and fear also move the shoulder camera. The iso view stays still.
//!
//! Gameplay code: `commands.trigger(CameraHit { from, strength })`,
//! `commands.trigger(CameraTrauma(amount))` and the [`FearLevel`] resource.

mod settings;

use std::f32::consts::{E, PI, TAU};

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy_tnua::prelude::*;

use super::camera::PlayerCamera;
use super::locomotion::Gait;
use super::settings::MovementSettings;
use super::view::ViewMode;
use super::{ControlScheme, LookAngles, Player};
pub use settings::CameraMotionSettings;

/// Longest frame the springs and phases advance by at once (s); avoids jumps after a hitch.
const MAX_STEP: f32 = 0.1;
/// Springs are integrated in substeps of at most this length (s), so stiff springs stay stable.
const SPRING_SUBSTEP: f32 = 1.0 / 240.0;
/// Offset of the bob's phase from the gait's: the vertical bob (sine of twice the phase) is
/// lowest when a foot lands (gait phases 0 and 0.5).
const BOB_CONTACT_OFFSET: f32 = -PI / 4.0;
/// Turn speeds are only measured over frames at least this long (s); shorter ones give noise.
const MIN_TURN_SAMPLE: f32 = 1.0 / 1000.0;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(settings::plugin)
        .init_resource::<FearLevel>()
        .init_resource::<CameraMotionState>()
        .add_observer(add_hit)
        .add_observer(add_trauma)
        .add_systems(PreUpdate, remove_motion)
        .add_systems(PostUpdate, apply_motion.before(TransformSystems::Propagate));
}

/// Jolts the camera away from where a hit came from and adds trauma (shake). Reflected, so it
/// can be triggered over BRP for testing.
#[derive(Event, Reflect, Debug, Clone, Copy)]
#[reflect(Event)]
pub struct CameraHit {
    /// World direction from the player towards where the hit came from. Only the horizontal
    /// part counts; zero means from the front.
    pub from: Vec3,
    /// 0..1; 1 gives the jolt and trauma from the hit settings.
    pub strength: f32,
}

/// Adds trauma (0..1) to the camera shake: bangs, nearby impacts, a monster close by.
/// Reflected, so it can be triggered over BRP for testing.
#[derive(Event, Reflect, Debug, Clone, Copy)]
#[reflect(Event)]
pub struct CameraTrauma(pub f32);

/// How scared the player is (0..1): trembling camera, faster breathing. Gameplay sets it.
#[derive(Resource, Reflect, Debug, Default, Clone, Copy, PartialEq)]
#[reflect(Resource)]
pub struct FearLevel(pub f32);

/// What the camera motion carries from frame to frame.
#[derive(Resource, Reflect, Debug, Default)]
#[reflect(Resource)]
pub struct CameraMotionState {
    /// Current trauma (0..1); the shake grows with its square.
    pub trauma: f32,
    /// Offset added to the camera this frame, in the parent's space; taken off next frame.
    applied_translation: Vec3,
    /// Rotation added to the camera this frame, in its own space; taken off next frame.
    applied_rotation: Quat,
    /// Time driving shake and tremor (s).
    clock: f32,
    /// Walking bob: how strongly it shows (0..1).
    bob_weight: f32,
    breath_phase: f32,
    last_yaw: Option<f32>,
    sway: Spring,
    landing: Spring,
    /// Hit jolt: pitch, yaw and roll.
    hit: [Spring; 3],
    /// Fastest falling speed since leaving the ground (m/s).
    fall_speed: f32,
    airborne: bool,
}

/// A damped spring pulled towards a target.
#[derive(Reflect, Debug, Default, Clone, Copy, PartialEq)]
struct Spring {
    value: f32,
    velocity: f32,
}

impl Spring {
    fn step(&mut self, target: f32, stiffness: f32, damping: f32, dt: f32) {
        let steps = (dt / SPRING_SUBSTEP).ceil().max(1.0);
        let h = dt / steps;
        for _ in 0..steps as u32 {
            self.velocity += ((target - self.value) * stiffness - self.velocity * damping) * h;
            self.value += self.velocity * h;
        }
    }
}

/// Smooth noise in about -1..1, made of three sines; `seed` gives each channel its own shape.
fn wobble(t: f32, seed: f32) -> f32 {
    ((t + seed).sin() + 0.5 * (2.13 * t + 1.7 * seed).sin() + 0.25 * (4.37 * t + 2.9 * seed).sin())
        / 1.75
}

/// Jolt velocities (pitch, yaw, roll) of a hit from world direction `from`, for a camera
/// looking along `yaw`. The head goes away from the hit: from the front it tips back (up),
/// from the left it turns and tilts to the right.
fn hit_jolt(from: Vec3, yaw: f32, kick: f32, roll_share: f32) -> Vec3 {
    let local = Quat::from_rotation_y(-yaw) * from;
    let local = Vec2::new(local.x, local.z)
        .try_normalize()
        .unwrap_or(Vec2::NEG_Y);
    // Forward is -Z: a hit from the front has local.y = -1.
    Vec3::new(-local.y * kick, local.x * kick, local.x * kick * roll_share)
}

/// How strongly fear trembles (0..1): nothing up to `threshold`, full at fear 1.
fn tremor_strength(fear: f32, threshold: f32) -> f32 {
    if threshold >= 1.0 {
        return 0.0;
    }
    ((fear - threshold) / (1.0 - threshold)).clamp(0.0, 1.0)
}

fn add_hit(
    hit: On<CameraHit>,
    settings: Res<CameraMotionSettings>,
    angles: Single<&LookAngles, With<Player>>,
    mut state: ResMut<CameraMotionState>,
) {
    let hit_settings = &settings.hit;
    if !hit_settings.enabled {
        return;
    }
    let strength = hit.strength.clamp(0.0, 1.0);
    let jolt = hit_jolt(
        hit.from,
        angles.yaw,
        hit_settings.kick * strength,
        hit_settings.roll_share,
    );
    for (spring, velocity) in state.hit.iter_mut().zip(jolt.to_array()) {
        spring.velocity += velocity;
    }
    state.trauma = (state.trauma + hit_settings.trauma * strength).min(1.0);
}

fn add_trauma(trauma: On<CameraTrauma>, mut state: ResMut<CameraMotionState>) {
    state.trauma = (state.trauma + trauma.0.max(0.0)).min(1.0);
}

/// Takes last frame's motion off the camera, so the camera systems start from the steady view.
fn remove_motion(
    mut state: ResMut<CameraMotionState>,
    mut camera: Single<&mut Transform, With<PlayerCamera>>,
) {
    camera.translation -= state.applied_translation;
    camera.rotation = (camera.rotation * state.applied_rotation.inverse()).normalize();
    state.applied_translation = Vec3::ZERO;
    state.applied_rotation = Quat::IDENTITY;
}

/// Offsets one layer adds: angles (pitch, yaw, roll) and a shift (right, up, back), both in
/// the camera's horizontal frame.
#[derive(Default, Clone, Copy)]
struct Offset {
    angles: Vec3,
    shift: Vec3,
}

impl std::ops::AddAssign for Offset {
    fn add_assign(&mut self, other: Self) {
        self.angles += other.angles;
        self.shift += other.shift;
    }
}

fn apply_motion(
    time: Res<Time>,
    settings: Res<CameraMotionSettings>,
    movement: Res<MovementSettings>,
    mode: Res<ViewMode>,
    fear: Res<FearLevel>,
    mut state: ResMut<CameraMotionState>,
    player: Single<
        (
            &LinearVelocity,
            &LookAngles,
            &Gait,
            &TnuaController<ControlScheme>,
        ),
        With<Player>,
    >,
    mut camera: Single<&mut Transform, With<PlayerCamera>>,
) {
    let dt = time.delta_secs().min(MAX_STEP);
    let (velocity, angles, gait, controller) = *player;
    let state = &mut *state;
    let first_person = *mode == ViewMode::FirstPerson;
    let shoulder = *mode == ViewMode::Shoulder;
    let fear = fear.0.clamp(0.0, 1.0);
    state.clock += dt;

    let mut total = Offset::default();

    // Walking bob: follows the gait, fades in and out with the speed.
    let airborne = controller.is_airborne().unwrap_or(false);
    let bob = &settings.bob;
    let speed_ratio =
        (Vec2::new(velocity.x, velocity.z).length() / movement.walk_speed.max(0.01)).min(1.5);
    let bob_target = if bob.enabled && first_person && !airborne {
        speed_ratio.min(1.0)
    } else {
        0.0
    };
    state.bob_weight.smooth_nudge(&bob_target, bob.fade, dt);
    // Half a turn per step: up and down once per step, side to side once per two.
    let phase = gait.phase * TAU + BOB_CONTACT_OFFSET;
    let weight = state.bob_weight;
    total += Offset {
        angles: Vec3::new(bob.pitch * (2.0 * phase).cos(), 0.0, bob.roll * phase.sin()) * weight,
        shift: Vec3::new(
            bob.side * phase.sin(),
            bob.vertical * (2.0 * phase).sin(),
            0.0,
        ) * weight,
    };

    // Breathing: while standing, faster with fear.
    let breathing = &settings.breathing;
    let breaths_per_minute = breathing.rate.lerp(breathing.fear_rate, fear);
    state.breath_phase = (state.breath_phase + TAU * breaths_per_minute / 60.0 * dt) % TAU;
    if breathing.enabled && first_person {
        let breath = state.breath_phase.sin() * (1.0 - state.bob_weight);
        total += Offset {
            angles: Vec3::X * breathing.pitch * breath,
            shift: Vec3::Y * breathing.vertical * breath,
        };
    }

    // Turn sway: tilt into fast turns, spring back.
    let sway = &settings.turn_sway;
    let turn_speed = match state.last_yaw {
        Some(last) if dt > MIN_TURN_SAMPLE => (angles.yaw - last) / dt,
        _ => 0.0,
    };
    state.last_yaw = Some(angles.yaw);
    let sway_target = if sway.enabled && first_person {
        (turn_speed * sway.roll_per_turn_speed).clamp(-sway.max_roll, sway.max_roll)
    } else {
        0.0
    };
    state
        .sway
        .step(sway_target, sway.stiffness, sway.damping, dt);
    if first_person {
        total.angles.z += state.sway.value;
    }

    // Landing dip: kick the spring down by the falling speed.
    let landing = &settings.landing;
    if airborne {
        state.fall_speed = state.fall_speed.max(-velocity.y);
    } else {
        let impact = state.fall_speed - landing.min_speed;
        if state.airborne && impact > 0.0 && landing.enabled && first_person {
            // A kick of dip·ω·e peaks at about `dip` for a critically damped spring.
            let dip = (impact * landing.dip_per_speed).min(landing.max_dip);
            state.landing.velocity -= dip * landing.stiffness.max(0.0).sqrt() * E;
        }
        state.fall_speed = 0.0;
    }
    state.airborne = airborne;
    state
        .landing
        .step(0.0, landing.stiffness, landing.damping, dt);
    state.landing.value = state.landing.value.max(-landing.max_dip);
    if first_person {
        let dip = state.landing.value;
        total += Offset {
            angles: Vec3::X * dip * landing.pitch_per_dip,
            shift: Vec3::Y * dip,
        };
    }

    // Hit jolt.
    let hit = &settings.hit;
    for spring in &mut state.hit {
        spring.step(0.0, hit.stiffness, hit.damping, dt);
    }
    let camera_shakes = first_person || shoulder;
    if camera_shakes {
        total.angles += Vec3::new(state.hit[0].value, state.hit[1].value, state.hit[2].value);
    }

    // Shake from trauma.
    let shake = &settings.shake;
    state.trauma = (state.trauma - shake.decay * dt).max(0.0);
    if shake.enabled && camera_shakes {
        let amount = state.trauma * state.trauma;
        let t = state.clock * shake.frequency;
        total += Offset {
            angles: Vec3::new(
                shake.max_angle * wobble(t, 1.0),
                shake.max_angle * wobble(t, 2.0),
                shake.max_roll * wobble(t, 3.0),
            ) * amount,
            shift: Vec3::new(
                shake.max_offset * wobble(t, 4.0),
                shake.max_offset * wobble(t, 5.0),
                0.0,
            ) * amount,
        };
    }

    // Fear tremor: no roll.
    let fear_settings = &settings.fear;
    if fear_settings.enabled && camera_shakes {
        let amount = tremor_strength(fear, fear_settings.threshold);
        let t = state.clock * fear_settings.frequency;
        total += Offset {
            angles: Vec3::new(
                fear_settings.max_angle * wobble(t, 6.0),
                fear_settings.max_angle * wobble(t, 7.0),
                0.0,
            ) * amount,
            shift: Vec3::new(
                fear_settings.max_offset * wobble(t, 8.0),
                fear_settings.max_offset * wobble(t, 9.0),
                0.0,
            ) * amount,
        };
    }

    let intensity = if settings.enabled {
        settings.intensity.max(0.0)
    } else {
        0.0
    };
    let angles_offset = total.angles * intensity;
    let rotation = Quat::from_euler(
        EulerRot::YXZ,
        angles_offset.y,
        angles_offset.x,
        angles_offset.z,
    );
    let translation = Quat::from_rotation_y(angles.yaw) * (total.shift * intensity);

    camera.translation += translation;
    camera.rotation = (camera.rotation * rotation).normalize();
    state.applied_translation = translation;
    state.applied_rotation = rotation;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_settles_on_target() {
        let mut spring = Spring {
            value: 0.0,
            velocity: 2.0,
        };
        for _ in 0..200 {
            spring.step(0.0, 150.0, 14.0, 1.0 / 60.0);
        }
        assert!(spring.value.abs() < 1e-3);
        assert!(spring.velocity.abs() < 1e-2);
    }

    #[test]
    fn spring_survives_a_long_frame() {
        let mut spring = Spring {
            value: 0.0,
            velocity: 2.0,
        };
        spring.step(0.0, 150.0, 14.0, MAX_STEP);
        assert!(spring.value.is_finite() && spring.value.abs() < 1.0);
    }

    #[test]
    fn wobble_stays_in_range() {
        for i in 0..10_000 {
            let w = wobble(i as f32 * 0.013, 3.0);
            assert!((-1.0..=1.0).contains(&w));
        }
    }

    #[test]
    fn hit_from_the_front_tips_the_head_back() {
        // Looking along -Z, hit from -Z.
        let jolt = hit_jolt(Vec3::NEG_Z, 0.0, 1.0, 0.5);
        assert!(jolt.x > 0.9);
        assert!(jolt.y.abs() < 1e-5 && jolt.z.abs() < 1e-5);
    }

    #[test]
    fn hit_from_the_left_turns_and_tilts_right() {
        // Left of a camera looking along -Z is -X. Turning right lowers yaw, tilting right
        // is a negative roll.
        let jolt = hit_jolt(Vec3::NEG_X, 0.0, 1.0, 0.5);
        assert!(jolt.y < -0.9);
        assert!(jolt.z < -0.4);
    }

    #[test]
    fn hit_direction_follows_the_view() {
        // Turned a quarter to the left (looking along -X), a hit from -X is from the front.
        let jolt = hit_jolt(Vec3::NEG_X, PI / 2.0, 1.0, 0.5);
        assert!(jolt.x > 0.9);
    }

    #[test]
    fn hit_without_direction_counts_as_front() {
        let jolt = hit_jolt(Vec3::Y, 0.0, 1.0, 0.5);
        assert!(jolt.x > 0.9);
    }

    #[test]
    fn tremor_starts_at_threshold() {
        assert_eq!(tremor_strength(0.1, 0.2), 0.0);
        assert_eq!(tremor_strength(1.0, 0.2), 1.0);
        assert!((tremor_strength(0.6, 0.2) - 0.5).abs() < 1e-5);
        assert_eq!(tremor_strength(1.0, 1.0), 0.0);
    }
}
