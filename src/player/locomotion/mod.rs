//! Walking: one gait cycle drives every walk clip of the character, blended by direction and
//! with Idle by speed. No root motion: the controller moves the body, the clips are made in
//! place and only show the steps.
//!
//! - [`Gait`] (on the player) holds the cycle. Its phase (0..1, two steps) advances with the real
//!   horizontal speed after collisions, divided by the stride of the blended clips (their
//!   speed times their length). So the feet keep to the ground at any speed, and walking into a
//!   wall stops the legs. It runs without a model too (camera bob and footsteps).
//! - Directions: up to eight clips ([`DIRECTIONS`]). The walking direction relative to the body
//!   picks the two neighbouring clips that exist and weights them with cos/sin of the way
//!   between them. Next to a forward or backward clip that way is bent by
//!   `straight_preference`, so walking mostly forward shows mostly the forward clip. Missing
//!   directions are left out; with only the first `Walk` clip, it stands in
//!   for every direction.
//! - All walk clips share the phase, so changing direction never makes a foot jump.
//! - Idle blends with walking by speed (`walk_blend_start`..`walk_blend_full`); weights follow
//!   their targets within `blend_time`.
//! - [`Footstep`] is triggered when the phase passes a foot's contact (the strongest clip's
//!   values), once per foot and step, however many clips blend.
//!
//! Values per clip and blending: `settings` (`assets/settings/locomotion.ron`, live in F11).

mod settings;

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use avian3d::prelude::*;
use bevy::gltf::Gltf;
use bevy::prelude::*;
use bevy_tnua::prelude::*;

use super::character::{self, PlayerModel};
use super::{ControlScheme, Player};
pub use settings::LocomotionSettings;

/// The eight walking directions: clip name and angle (radians, 0 = forward, positive = right).
pub const DIRECTIONS: [(&str, f32); 8] = [
    ("WalkForward", 0.0),
    ("WalkForwardRight", FRAC_PI_4),
    ("WalkRight", FRAC_PI_2),
    ("WalkBackwardRight", 3.0 * FRAC_PI_4),
    ("WalkBackward", PI),
    ("WalkBackwardLeft", -3.0 * FRAC_PI_4),
    ("WalkLeft", -FRAC_PI_2),
    ("WalkForwardLeft", -FRAC_PI_4),
];
/// Index of `WalkForward` in [`DIRECTIONS`].
const FORWARD: usize = 0;
/// Index of `WalkBackward` in [`DIRECTIONS`].
const BACKWARD: usize = 4;
/// The directions without clips (the placeholder body): forward, right, backward, left.
const CARDINALS: [bool; 8] = [true, false, true, false, true, false, true, false];
const IDLE_CLIP: &str = "Idle";
/// The first walk clip: stands in for `WalkForward` while that is missing.
const FALLBACK_WALK_CLIP: &str = "Walk";
/// Below this horizontal speed (m/s) the walking direction keeps its last value; standing
/// still has none.
const MIN_DIRECTION_SPEED: f32 = 0.05;
/// A blend reaches 95 % of its target after `blend_time`: exp(-3) ≈ 0.05.
const BLEND_SETTLE: f32 = 3.0;
/// Footsteps only while walking shows at least this much over Idle.
const MIN_FOOTSTEP_WALK_WEIGHT: f32 = 0.5;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(settings::plugin).add_systems(
        Update,
        (advance_gait, play_clips)
            .chain()
            .after(character::pose_model),
    );
}

/// The player's gait: where in the walk cycle the legs are and how the clips blend.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
pub struct Gait {
    /// Position in the walk cycle (0..1, two steps), shared by all walk clips.
    pub phase: f32,
    /// Real horizontal speed (m/s), after collisions.
    pub speed: f32,
    /// Walking direction relative to the body (radians, 0 = forward, positive = right).
    pub angle: f32,
    /// How much walking shows over Idle (0..1).
    pub walk_weight: f32,
    /// Share of each direction of [`DIRECTIONS`] in the walk; sums to 1.
    pub direction_weights: [f32; 8],
    /// Speed the blended walk clips were made for (m/s).
    pub reference_speed: f32,
    /// How fast the walk clips play: speed / reference speed.
    pub playback_rate: f32,
    /// Phases at which the left and right foot land (from the strongest clip).
    pub contacts: [f32; 2],
    /// The foot that landed last.
    pub last_footstep: Option<Foot>,
}

impl Default for Gait {
    fn default() -> Self {
        let mut direction_weights = [0.0; 8];
        direction_weights[FORWARD] = 1.0;
        Self {
            phase: 0.0,
            speed: 0.0,
            angle: 0.0,
            walk_weight: 0.0,
            direction_weights,
            reference_speed: 0.0,
            playback_rate: 0.0,
            contacts: [0.0, 0.5],
            last_footstep: None,
        }
    }
}

/// A foot. Also marks the character's foot bones.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq, Eq)]
#[reflect(Component)]
pub enum Foot {
    Left,
    Right,
}

impl Foot {
    pub const BOTH: [Foot; 2] = [Foot::Left, Foot::Right];

    /// The name of its bone in the character model.
    pub(super) fn bone(self) -> &'static str {
        match self {
            Foot::Left => "LeftFoot",
            Foot::Right => "RightFoot",
        }
    }
}

/// A foot of the player landed. For footstep sounds and noise the enemies hear. Reflected, so
/// it can be watched over BRP.
#[derive(Event, Reflect, Debug, Clone, Copy)]
#[reflect(Event)]
pub struct Footstep {
    pub foot: Foot,
    /// Where the player stands (on the ground below the body).
    pub position: Vec3,
    /// Horizontal speed (m/s).
    pub speed: f32,
}

/// On the model's `AnimationPlayer`: the clips the gait plays.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
pub(super) struct LocomotionClips {
    idle: Option<AnimationNodeIndex>,
    /// Per direction of [`DIRECTIONS`]: the clip, if the model has one.
    walk: [Option<WalkNode>; 8],
}

#[derive(Reflect, Clone, Debug)]
struct WalkNode {
    node: AnimationNodeIndex,
    /// The clip's name in the glTF file (for its settings).
    name: String,
    /// Length (s).
    duration: f32,
}

/// Puts the character's Idle and walk clips on its `AnimationPlayer` (after the scene has
/// spawned, also after a hot reload).
pub(super) fn attach_clips(
    commands: &mut Commands,
    animation_player: Entity,
    gltf: &Gltf,
    clips: &Assets<AnimationClip>,
    graphs: &mut Assets<AnimationGraph>,
    settings: &LocomotionSettings,
    model_path: &str,
) {
    let mut graph = AnimationGraph::new();
    let root = graph.root;
    let mut add = |name: &str| {
        let handle = gltf.named_animations.get(name)?.clone();
        let duration = clips.get(&handle).map(AnimationClip::duration);
        Some((graph.add_clip(handle, 1.0, root), duration))
    };
    let idle = add(IDLE_CLIP).map(|(node, _)| node);
    if idle.is_none() {
        warn!("{model_path}: no '{IDLE_CLIP}' animation");
    }
    let mut walk: [Option<WalkNode>; 8] = Default::default();
    for (slot, (name, _)) in walk.iter_mut().zip(DIRECTIONS) {
        let name = if name == DIRECTIONS[FORWARD].0 && !gltf.named_animations.contains_key(name) {
            FALLBACK_WALK_CLIP
        } else {
            name
        };
        if let Some((node, duration)) = add(name) {
            if settings.clip(name).is_none() {
                warn!("{model_path}: no settings for '{name}'");
            }
            let duration = duration
                .filter(|duration| *duration > 0.0)
                .unwrap_or(settings.cycle_duration);
            *slot = Some(WalkNode {
                node,
                name: name.to_owned(),
                duration,
            });
        }
    }
    let found: Vec<&str> = walk
        .iter()
        .flatten()
        .map(|clip| clip.name.as_str())
        .collect();
    if found.is_empty() {
        warn!("{model_path}: no walk animation; the legs stand still");
    } else {
        info!("{model_path}: walk clips {}", found.join(", "));
    }
    commands.entity(animation_player).insert((
        AnimationGraphHandle(graphs.add(graph)),
        LocomotionClips { idle, walk },
    ));
}

/// Advances the walk cycle, blends the directions and triggers footsteps.
fn advance_gait(
    time: Res<Time>,
    settings: Res<LocomotionSettings>,
    clips: Query<&LocomotionClips>,
    model: Query<&PlayerModel>,
    player: Single<
        (
            &mut Gait,
            &LinearVelocity,
            &Transform,
            &TnuaController<ControlScheme>,
        ),
        With<Player>,
    >,
    mut commands: Commands,
) {
    let (mut gait, velocity, transform, controller) = player.into_inner();
    let dt = time.delta_secs();
    let airborne = controller.is_airborne().unwrap_or(false);
    let clips = clips.iter().next();

    let horizontal = Vec2::new(velocity.x, velocity.z);
    gait.speed = horizontal.length();
    let yaw = model.iter().next().map_or(0.0, |model| model.yaw);
    if gait.speed > MIN_DIRECTION_SPEED {
        gait.angle = body_relative_angle(horizontal, yaw);
    }

    // Blend weights.
    let blend = if settings.blend_time > 0.0 {
        1.0 - (-BLEND_SETTLE / settings.blend_time * dt).exp()
    } else {
        1.0
    };
    let available = match clips {
        Some(clips) => clips.walk.each_ref().map(|clip| clip.is_some()),
        None => CARDINALS,
    };
    let targets = direction_weights(gait.angle, available, settings.straight_preference);
    for (weight, target) in gait.direction_weights.iter_mut().zip(targets) {
        *weight += (target - *weight) * blend;
    }
    if !airborne {
        let target = walk_blend(
            gait.speed,
            settings.walk_blend_start,
            settings.walk_blend_full,
        );
        gait.walk_weight += (target - gait.walk_weight) * blend;
    }

    // The blended clips: the speed they were made for and the distance of one cycle.
    let mut reference_speed = 0.0;
    let mut stride = 0.0;
    let mut strongest = (0.0, None);
    for (index, weight) in gait.direction_weights.iter().copied().enumerate() {
        if weight <= 0.0 {
            continue;
        }
        let (name, duration) = match clips {
            Some(clips) => match &clips.walk[index] {
                Some(clip) => (clip.name.as_str(), clip.duration),
                None => continue,
            },
            None => (DIRECTIONS[index].0, settings.cycle_duration),
        };
        let Some(clip) = settings.clip(name) else {
            continue;
        };
        reference_speed += weight * clip.speed;
        stride += weight * clip.speed * duration;
        if weight > strongest.0 {
            strongest = (weight, Some(clip));
        }
    }
    if let (_, Some(clip)) = strongest {
        gait.contacts = [clip.left_contact, clip.right_contact];
    }
    gait.reference_speed = reference_speed;
    gait.playback_rate = if reference_speed > 0.0 {
        gait.speed / reference_speed
    } else {
        0.0
    };

    // The cycle stands still in the air.
    if airborne || stride <= 0.0 {
        return;
    }
    let previous = gait.phase;
    gait.phase = advance_phase(previous, gait.speed * dt, stride);
    if gait.walk_weight < MIN_FOOTSTEP_WALK_WEIGHT {
        return;
    }
    for (foot, contact) in Foot::BOTH.into_iter().zip(gait.contacts) {
        if passed(previous, gait.phase, contact) {
            gait.last_footstep = Some(foot);
            commands.trigger(Footstep {
                foot,
                position: transform.translation - Vec3::Y * super::FLOAT_HEIGHT,
                speed: gait.speed,
            });
        }
    }
}

/// Weights and seeks the clips to the gait.
fn play_clips(
    gait: Single<&Gait, With<Player>>,
    mut players: Query<(&mut AnimationPlayer, &LocomotionClips)>,
) {
    for (mut player, clips) in &mut players {
        let walking = if clips.walk.iter().any(Option::is_some) {
            gait.walk_weight
        } else {
            0.0
        };
        if let Some(idle) = clips.idle {
            player.play(idle).repeat().set_weight(1.0 - walking);
        }
        for (clip, weight) in clips.walk.iter().zip(gait.direction_weights) {
            if let Some(clip) = clip {
                // Paused: the phase sets the time, so all walk clips stay in step.
                player
                    .play(clip.node)
                    .pause()
                    .set_weight(walking * weight)
                    .set_seek_time(gait.phase * clip.duration);
            }
        }
    }
}

/// The walking direction relative to a body facing `yaw` (radians about +Y, 0 = -Z), from the
/// horizontal velocity (x, z): 0 = forward, positive = right.
fn body_relative_angle(horizontal: Vec2, yaw: f32) -> f32 {
    let local = Quat::from_rotation_y(-yaw) * Vec3::new(horizontal.x, 0.0, horizontal.y);
    local.x.atan2(-local.z)
}

/// How much walking shows over Idle at a speed: 0 up to `start`, 1 from `full`, smooth between.
fn walk_blend(speed: f32, start: f32, full: f32) -> f32 {
    if full <= start {
        return if speed > start { 1.0 } else { 0.0 };
    }
    let t = ((speed - start) / (full - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Weights of the directions of [`DIRECTIONS`] for walking at `angle`, using only the
/// `available` ones: the two neighbours around the angle, cos/sin of the way between them,
/// normalised to sum 1. Neighbours further apart than half a turn are not blended; the nearer
/// one takes it all. When one neighbour is forward or backward and the other is not, the way
/// from it (0..1) is raised to the power `straight_preference` (1 = even), which favours the
/// forward or backward clip.
fn direction_weights(angle: f32, available: [bool; 8], straight_preference: f32) -> [f32; 8] {
    let mut weights = [0.0; 8];
    // Nearest available direction counterclockwise (to the left) and clockwise (to the right).
    let mut left: Option<(usize, f32)> = None;
    let mut right: Option<(usize, f32)> = None;
    for (index, (_, direction)) in DIRECTIONS.iter().enumerate() {
        if !available[index] {
            continue;
        }
        let to_left = (angle - direction).rem_euclid(TAU);
        let to_right = (direction - angle).rem_euclid(TAU);
        if left.is_none_or(|(_, best)| to_left < best) {
            left = Some((index, to_left));
        }
        if right.is_none_or(|(_, best)| to_right < best) {
            right = Some((index, to_right));
        }
    }
    let (Some((left, to_left)), Some((right, to_right))) = (left, right) else {
        return weights;
    };
    let span = to_left + to_right;
    if left == right || span <= f32::EPSILON || span > PI + 1e-3 {
        let nearest = if to_left <= to_right { left } else { right };
        weights[nearest] = 1.0;
        return weights;
    }
    // The way from the left neighbour to the right one (0..1).
    let mut way = to_left / span;
    let straight = |index: usize| index == FORWARD || index == BACKWARD;
    let exponent = straight_preference.max(0.01);
    if straight(left) && !straight(right) {
        way = way.powf(exponent);
    } else if straight(right) && !straight(left) {
        way = 1.0 - (1.0 - way).powf(exponent);
    }
    let t = way * FRAC_PI_2;
    let (w_left, w_right) = (t.cos(), t.sin());
    let sum = w_left + w_right;
    weights[left] = w_left / sum;
    weights[right] = w_right / sum;
    weights
}

/// The phase after walking `distance` (m) with clips that cover `stride` (m) per cycle.
fn advance_phase(phase: f32, distance: f32, stride: f32) -> f32 {
    (phase + distance / stride).rem_euclid(1.0)
}

/// Whether the phase passed `mark` on its way from `previous` to `next` (both 0..1, moving
/// forwards, wrapping at 1).
fn passed(previous: f32, next: f32, mark: f32) -> bool {
    let step = (next - previous).rem_euclid(1.0);
    let to_mark = (mark - previous).rem_euclid(1.0);
    to_mark > 0.0 && to_mark <= step
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [bool; 8] = [true; 8];

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn a_main_direction_plays_its_clip_alone() {
        for (index, (name, angle)) in DIRECTIONS.iter().enumerate() {
            let weights = direction_weights(*angle, ALL, 1.0);
            assert!(close(weights[index], 1.0), "{name}: {weights:?}");
        }
        let weights = direction_weights(PI / 2.0, CARDINALS, 1.0);
        assert!(close(weights[2], 1.0), "{weights:?}");
    }

    #[test]
    fn a_diagonal_without_its_clip_blends_the_neighbours() {
        let weights = direction_weights(FRAC_PI_4, CARDINALS, 1.0);
        assert!(
            close(weights[0], 0.5) && close(weights[2], 0.5),
            "{weights:?}"
        );
        // Closer to forward: more forward, along cos/sin of the way between.
        let weights = direction_weights(FRAC_PI_4 / 2.0, CARDINALS, 1.0);
        let t = 0.25 * FRAC_PI_2;
        let expected = t.cos() / (t.cos() + t.sin());
        assert!(close(weights[0], expected), "{weights:?}");
        assert!(close(weights.iter().sum(), 1.0));
    }

    #[test]
    fn straight_preference_favours_forward_and_backward_on_diagonals() {
        let even = direction_weights(FRAC_PI_4, CARDINALS, 1.0);
        let favoured = direction_weights(FRAC_PI_4, CARDINALS, 2.0);
        assert!(favoured[0] > even[0] && favoured[0] > 0.65, "{favoured:?}");
        assert!(close(favoured.iter().sum(), 1.0));
        // Front left (forward on the right side of the pair) and back right too.
        let favoured = direction_weights(-FRAC_PI_4, CARDINALS, 2.0);
        assert!(favoured[0] > 0.65, "{favoured:?}");
        let favoured = direction_weights(3.0 * FRAC_PI_4, CARDINALS, 2.0);
        assert!(favoured[4] > 0.65, "{favoured:?}");
        // Straight sideways stays the side clip.
        let side = direction_weights(FRAC_PI_2, CARDINALS, 2.0);
        assert!(close(side[2], 1.0), "{side:?}");
    }

    #[test]
    fn backward_left_and_backward_wrap_around() {
        // Just left of straight back: between WalkBackward and WalkLeft.
        let weights = direction_weights(-PI + 0.1, CARDINALS, 1.0);
        assert!(weights[4] > 0.9 && weights[6] > 0.0, "{weights:?}");
        let weights = direction_weights(PI - 0.1, CARDINALS, 1.0);
        assert!(weights[4] > 0.9 && weights[2] > 0.0, "{weights:?}");
    }

    #[test]
    fn missing_clips_fall_back_to_the_nearest() {
        let only_forward = [true, false, false, false, false, false, false, false];
        for angle in [0.0, 1.0, PI, -2.0] {
            let weights = direction_weights(angle, only_forward, 1.0);
            assert!(close(weights[0], 1.0), "{angle}: {weights:?}");
        }
        // Forward and right only: walking left must not blend in right.
        let forward_right = [true, false, true, false, false, false, false, false];
        let weights = direction_weights(-FRAC_PI_2, forward_right, 1.0);
        assert!(close(weights[0], 1.0), "{weights:?}");
        assert_eq!(direction_weights(0.0, [false; 8], 1.0), [0.0; 8]);
    }

    #[test]
    fn angle_is_relative_to_the_body() {
        // Facing -Z (yaw 0): moving -Z is forward, +X is right.
        assert!(close(body_relative_angle(Vec2::new(0.0, -1.0), 0.0), 0.0));
        assert!(close(
            body_relative_angle(Vec2::new(1.0, 0.0), 0.0),
            FRAC_PI_2
        ));
        assert!(close(
            body_relative_angle(Vec2::new(0.0, 1.0), 0.0).abs(),
            PI
        ));
        // Turned left by a quarter (facing -X): moving -X is forward, -Z is right.
        assert!(close(
            body_relative_angle(Vec2::new(-1.0, 0.0), FRAC_PI_2),
            0.0
        ));
        assert!(close(
            body_relative_angle(Vec2::new(0.0, -1.0), FRAC_PI_2),
            FRAC_PI_2
        ));
    }

    #[test]
    fn walk_blends_in_smoothly_with_speed() {
        assert_eq!(walk_blend(0.1, 0.15, 0.6), 0.0);
        assert_eq!(walk_blend(0.7, 0.15, 0.6), 1.0);
        let middle = walk_blend(0.375, 0.15, 0.6);
        assert!(close(middle, 0.5));
    }

    #[test]
    fn contact_marks_are_passed_once() {
        assert!(passed(0.45, 0.55, 0.5));
        assert!(!passed(0.5, 0.55, 0.5));
        assert!(passed(0.45, 0.5, 0.5));
        // Over the loop point.
        assert!(passed(0.95, 0.05, 0.0));
        assert!(!passed(0.05, 0.1, 0.0));
        // Standing still passes nothing.
        assert!(!passed(0.3, 0.3, 0.3));
    }

    /// Walking one stride (the clip's speed times its length) at any speed is one cycle.
    #[test]
    fn a_stride_is_one_cycle() {
        let stride = 1.6 * 1.0;
        assert!(close(advance_phase(0.0, stride * 0.25, stride), 0.25));
        assert!(close(advance_phase(0.9, stride * 0.2, stride), 0.1));
        assert!(close(advance_phase(0.3, stride, stride), 0.3));
    }
}
