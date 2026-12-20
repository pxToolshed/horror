//! Spring bones: scarves, coat hems, straps, hair and hanging things (a lamp on its cable, a
//! chain) swing while the game runs: when their model moves, in the wind and against the body.
//!
//! upstruct authors the springs (`set_spring`) and, exported with `springs: "extras"`, writes
//! them onto the bones instead of baking them into the clips:
//!
//! ```json
//! { "spring": { "stiffness": 0.5, "damping": 0.3, "gravity": 0.6, "wind": [0, 0, 0],
//!               "limit": 60, "tail": [0, -0.12, 0], "radius": 0.02 } }
//! { "spring_collider": { "radius": 0.14, "tail": [0, 0.25, 0] } }
//! ```
//!
//! - `spring` on a bone: the bone's end (`tail`, in the bone's own coordinates) lags behind and
//!   swings like a damped spring towards where the animation puts it, then the bone turns to
//!   point at it, keeping its length and at most `limit` degrees away from the animated
//!   direction. `stiffness` 0 (floppy) to 1 (stiff), `damping` 0 (swings on long) to 1 (settles
//!   at once), `gravity` 0 to 1, `wind` a steady push (m/s²), `radius` the chain's thickness
//!   (m). The same model as upstruct's preview (`upstruct-commands/src/spring.rs`), so what the
//!   editor shows is what the game does.
//! - The wind of the level ([`WindField`](crate::wind::WindField)) pushes every spring
//!   (`wind_response` in `assets/settings/springs.ron`).
//! - `spring_collider` on a bone: a sphere at the bone (no `tail`) or a capsule from the bone to
//!   `tail`. Springs are pushed out of the colliders of their own model, except those on their
//!   own chain and on the chain's anchor (the neck a scarf hangs from); the chest further up
//!   still counts. They don't collide with the level.
//! - A spring whose bone is hidden or far from every camera rests in its animated pose and costs
//!   nothing. A garment that isn't worn hides its meshes, not the skeleton's bones, so its chain
//!   keeps swinging unseen; that costs a few dozen points at most.
//!
//! Runs after transform propagation and updates the global transforms of the bones and of
//! everything below them itself, so skinning and rigid parts see the swing in the same frame.

use bevy::gltf::GltfExtras;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use serde::Deserialize;

use crate::wind::{WindField, WindZone};

mod settings;

pub use settings::SpringSettings;

/// The longest simulation step in seconds (as in upstruct).
const MAX_STEP: f32 = 1.0 / 120.0;
/// At most this many steps per frame; a longer frame runs in slow motion.
const MAX_STEPS: u32 = 8;
/// Gravity in m/s² at a spring's full gravity.
const GRAVITY: f32 = 9.81;
/// A bone end farther than this from where it should be (metres) jumps there (teleports).
const TELEPORT: f32 = 2.0;
/// Chain thickness when the export names none (metres).
const DEFAULT_RADIUS: f32 = 0.02;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(settings::plugin)
        .add_systems(Update, springs_from_extras)
        .add_systems(PostUpdate, simulate.after(TransformSystems::Propagate));
}

/// A bone that swings (upstruct's `spring`).
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
#[require(SpringState)]
pub struct SpringBone {
    /// 0 (floppy, slow swing) to 1 (stiff, quick).
    pub stiffness: f32,
    /// 0 (swings on long) to 1 (settles at once).
    pub damping: f32,
    /// How much the bone sags under gravity, 0 to 1.
    pub gravity: f32,
    /// A steady push in world axes (m/s²), on top of the level's wind.
    pub wind: Vec3,
    /// The most the bone swings away from its animated direction (radians).
    pub limit: f32,
    /// The bone's end in its own coordinates.
    pub tail: Vec3,
    /// Thickness of the chain against colliders (metres).
    pub radius: f32,
}

/// A body part springs are pushed out of (upstruct's `spring_collider`).
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
pub struct SpringCollider {
    /// Metres.
    pub radius: f32,
    /// End of a capsule in the bone's own coordinates; `None` = a sphere at the bone.
    pub tail: Option<Vec3>,
}

/// What the simulation keeps between frames.
#[derive(Component, Reflect, Debug, Clone, Copy, Default, PartialEq)]
#[reflect(Component)]
pub struct SpringState {
    /// The bone's local transform before the swing (as modelled or animated).
    input: Option<Transform>,
    /// What the simulation wrote last; anything else in `Transform` is new input.
    written: Option<Transform>,
    /// The bone's end in the world and its velocity; `None` = at rest.
    tail: Option<(Vec3, Vec3)>,
}

#[derive(Deserialize)]
struct RawSpring {
    #[serde(default = "half")]
    stiffness: f32,
    #[serde(default = "default_damping")]
    damping: f32,
    #[serde(default)]
    gravity: f32,
    #[serde(default)]
    wind: [f32; 3],
    #[serde(default = "default_limit")]
    limit: f32,
    tail: [f32; 3],
    radius: Option<f32>,
}

fn half() -> f32 {
    0.5
}

fn default_damping() -> f32 {
    0.3
}

fn default_limit() -> f32 {
    60.0
}

#[derive(Deserialize)]
struct RawCollider {
    radius: f32,
    tail: Option<[f32; 3]>,
}

#[derive(Deserialize)]
struct SpringExtras {
    spring: Option<RawSpring>,
    spring_collider: Option<RawCollider>,
}

/// The spring and collider of a node's extras.
fn parse(json: &str) -> (Option<SpringBone>, Option<SpringCollider>) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return (None, None);
    };
    if value.get("spring").is_none() && value.get("spring_collider").is_none() {
        return (None, None);
    }
    let extras: SpringExtras = match serde_json::from_value(value) {
        Ok(extras) => extras,
        Err(error) => {
            warn!("unreadable spring keys ({error}): {json}");
            return (None, None);
        }
    };
    let spring = extras.spring.map(|raw| SpringBone {
        stiffness: raw.stiffness.clamp(0.0, 1.0),
        damping: raw.damping.clamp(0.0, 1.0),
        gravity: raw.gravity.clamp(0.0, 1.0),
        wind: Vec3::from(raw.wind),
        limit: raw.limit.clamp(0.0, 180.0).to_radians(),
        tail: Vec3::from(raw.tail),
        radius: raw.radius.unwrap_or(DEFAULT_RADIUS).max(0.0),
    });
    let collider = extras
        .spring_collider
        .filter(|raw| raw.radius > 0.0)
        .map(|raw| SpringCollider {
            radius: raw.radius,
            tail: raw.tail.map(Vec3::from),
        });
    (spring, collider)
}

fn springs_from_extras(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Changed<GltfExtras>>,
) {
    for (entity, extras) in &nodes {
        let (spring, collider) = parse(&extras.value);
        if let Some(spring) = spring {
            commands.entity(entity).insert(spring);
        }
        if let Some(collider) = collider {
            commands.entity(entity).insert(collider);
        }
    }
}

/// A collider in the world: a segment (`a` = `b` for a sphere) and a radius.
#[derive(Debug, Clone, Copy)]
struct Capsule {
    /// The collider's bone.
    entity: Entity,
    root: Entity,
    a: Vec3,
    b: Vec3,
    radius: f32,
}

impl Capsule {
    /// `point` moved out of the capsule grown by `margin`.
    fn push_out(&self, point: Vec3, margin: f32) -> Vec3 {
        let ab = self.b - self.a;
        let t = if ab.length_squared() > 1e-12 {
            ((point - self.a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let closest = self.a + ab * t;
        let offset = point - closest;
        let radius = self.radius + margin;
        let distance = offset.length();
        if distance >= radius {
            return point;
        }
        let normal = if distance > 1e-6 {
            offset / distance
        } else {
            // Exactly on the axis: push out sideways.
            ab.any_orthonormal_vector()
        };
        closest + normal * radius
    }
}

/// One spring step of `dt`: the bone's end at `at` with `velocity` moves towards `wanted`.
/// Returns the new end and velocity. Mirrors upstruct's `advance`.
fn advance(
    spring: &SpringBone,
    head: Vec3,
    wanted: Vec3,
    (at, velocity): (Vec3, Vec3),
    push: Vec3,
    colliders: &[Capsule],
    dt: f32,
) -> (Vec3, Vec3) {
    let omega = std::f32::consts::TAU * (0.5 + 5.5 * spring.stiffness);
    let zeta = 0.05 + 0.95 * spring.damping;
    let accel = (wanted - at) * omega * omega - velocity * 2.0 * zeta * omega + push;
    let moved_velocity = velocity + accel * dt;
    let mut moved = at + moved_velocity * dt;
    for collider in colliders {
        moved = collider.push_out(moved, spring.radius);
    }
    // Keep the bone's length and the limit from its animated direction.
    let offset = wanted - head;
    let length = offset.length();
    let animated = offset.normalize_or(Vec3::Y);
    let mut dir = (moved - head).normalize_or(animated);
    if animated.angle_between(dir) > spring.limit {
        let axis = animated
            .cross(dir)
            .try_normalize()
            .unwrap_or_else(|| animated.any_orthonormal_vector());
        dir = Quat::from_axis_angle(axis, spring.limit) * animated;
    }
    let next = head + dir * length;
    (next, (next - at) / dt)
}

/// The topmost ancestor of `entity` and how deep below it `entity` is.
fn root_and_depth(entity: Entity, parents: &Query<&ChildOf>) -> (Entity, u32) {
    let mut at = entity;
    let mut depth = 0;
    while let Ok(parent) = parents.get(at) {
        at = parent.parent();
        depth += 1;
    }
    (at, depth)
}

/// The bones whose colliders a spring on `entity` ignores: the spring's own chain (`entity`
/// and the spring bones above it) and the chain's anchor, the first bone above it that doesn't
/// swing (the neck a scarf hangs from). Colliders farther up (the chest) still count.
fn ignored_colliders(
    entity: Entity,
    parents: &Query<&ChildOf>,
    is_spring: &Query<(), With<SpringBone>>,
) -> Vec<Entity> {
    let mut ignored = vec![entity];
    let mut at = entity;
    while let Ok(parent) = parents.get(at) {
        at = parent.parent();
        ignored.push(at);
        if !is_spring.contains(at) {
            break;
        }
    }
    ignored
}

fn simulate(
    time: Res<Time>,
    settings: Res<SpringSettings>,
    field: WindField,
    mut bones: Query<(
        Entity,
        &SpringBone,
        &mut SpringState,
        &mut Transform,
        Option<&InheritedVisibility>,
    )>,
    colliders: Query<(Entity, &SpringCollider)>,
    is_spring: Query<(), With<SpringBone>>,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    rigid: Query<&Transform, Without<SpringBone>>,
    // Disjoint from the cameras and from the wind zones that `field` reads.
    mut globals: Query<&mut GlobalTransform, (Without<Camera3d>, Without<WindZone>)>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
) {
    let delta = time.delta_secs();
    if delta <= 0.0 || bones.is_empty() {
        return;
    }
    let steps = ((delta / MAX_STEP).ceil() as u32).clamp(1, MAX_STEPS);
    let dt = delta / steps as f32;

    let capsules: Vec<Capsule> = colliders
        .iter()
        .filter_map(|(entity, collider)| {
            let global = globals.get(entity).ok()?;
            let a = global.translation();
            let b = collider.tail.map_or(a, |tail| global.transform_point(tail));
            let scale = global.scale().abs().max_element();
            Some(Capsule {
                entity,
                root: root_and_depth(entity, &parents).0,
                a,
                b,
                radius: collider.radius * scale,
            })
        })
        .collect();
    let cameras: Vec<Vec3> = cameras.iter().map(GlobalTransform::translation).collect();

    // Parents first, so a bone sees the swing of the bones above it.
    let mut order: Vec<(u32, Entity, Entity)> = bones
        .iter()
        .map(|item| item.0)
        .map(|entity| {
            let (root, depth) = root_and_depth(entity, &parents);
            (depth, entity, root)
        })
        .collect();
    order.sort_by_key(|(depth, entity, _)| (*depth, *entity));

    let mut updated: HashMap<Entity, GlobalTransform> = HashMap::default();
    for (_, entity, root) in order {
        let Ok((_, spring, mut state, mut transform, visibility)) = bones.get_mut(entity) else {
            continue;
        };
        if state.written != Some(*transform) {
            state.input = Some(*transform);
        }
        let input = state.input.unwrap_or(*transform);
        let parent_global = parents
            .get(entity)
            .ok()
            .and_then(|parent| {
                let parent = parent.parent();
                updated
                    .get(&parent)
                    .copied()
                    .or_else(|| globals.get(parent).ok().copied())
            })
            .unwrap_or_default();
        let animated = parent_global.mul_transform(input);
        let head = animated.translation();
        let wanted = animated.transform_point(spring.tail);
        let visible = visibility.is_none_or(|v| v.get());
        let near = cameras.is_empty()
            || cameras
                .iter()
                .any(|camera| camera.distance(head) <= settings.max_distance);
        if !settings.enabled || !visible || !near || head.distance(wanted) < 1e-6 {
            state.tail = None;
            if *transform != input {
                *transform = input;
            }
            state.written = Some(input);
            updated.insert(entity, animated);
            continue;
        }

        let mut tail = state.tail.unwrap_or((wanted, Vec3::ZERO));
        if tail.0.distance(wanted) > TELEPORT {
            tail = (wanted, Vec3::ZERO);
        }
        let push = Vec3::NEG_Y * GRAVITY * spring.gravity
            + spring.wind
            + field.at(head) * settings.wind_response;
        // Colliders of the same model, but not those of its own chain and its anchor.
        let ignored = ignored_colliders(entity, &parents, &is_spring);
        let own: Vec<Capsule> = capsules
            .iter()
            .filter(|c| c.root == root && !ignored.contains(&c.entity))
            .copied()
            .collect();
        for _ in 0..steps {
            tail = advance(spring, head, wanted, tail, push, &own, dt);
        }
        state.tail = Some(tail);

        let animated_dir = (wanted - head).normalize_or(Vec3::Y);
        let turn =
            Quat::from_rotation_arc(animated_dir, (tail.0 - head).normalize_or(animated_dir));
        let (_, animated_rotation, _) = animated.to_scale_rotation_translation();
        let local_turn = animated_rotation.inverse() * turn * animated_rotation;
        let swung = Transform {
            rotation: (input.rotation * local_turn).normalize(),
            ..input
        };
        *transform = swung;
        state.written = Some(swung);
        updated.insert(entity, parent_global.mul_transform(swung));
    }

    // Global transforms of the bones and of everything below them that doesn't swing itself.
    let mut stack: Vec<(Entity, GlobalTransform)> = Vec::new();
    for (&entity, &global) in &updated {
        if let Ok(mut current) = globals.get_mut(entity) {
            *current = global;
        }
        for child in children.get(entity).into_iter().flatten() {
            if !updated.contains_key(child) {
                stack.push((*child, global));
            }
        }
    }
    while let Some((entity, parent_global)) = stack.pop() {
        let Ok(local) = rigid.get(entity) else {
            continue;
        };
        let global = parent_global.mul_transform(*local);
        if let Ok(mut current) = globals.get_mut(entity) {
            *current = global;
        }
        for child in children.get(entity).into_iter().flatten() {
            stack.push((*child, global));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_springs_and_colliders() {
        let (spring, collider) = parse(
            r#"{ "spring": { "stiffness": 0.2, "gravity": 0.6, "limit": 90, "tail": [0, -0.1, 0] },
                 "slot": "outer" }"#,
        );
        let spring = spring.unwrap();
        assert_eq!(spring.stiffness, 0.2);
        assert_eq!(spring.damping, 0.3);
        assert!((spring.limit - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(spring.tail, Vec3::new(0.0, -0.1, 0.0));
        assert_eq!(spring.radius, DEFAULT_RADIUS);
        assert!(collider.is_none());

        let (spring, collider) =
            parse(r#"{ "spring_collider": { "radius": 0.14, "tail": [0, 0.25, 0] } }"#);
        assert!(spring.is_none());
        assert_eq!(
            collider,
            Some(SpringCollider {
                radius: 0.14,
                tail: Some(Vec3::new(0.0, 0.25, 0.0)),
            })
        );
        assert_eq!(parse(r#"{ "spawn": "player" }"#), (None, None));
    }

    #[test]
    fn a_scarf_ignores_its_neck_but_not_the_chest() {
        let mut world = World::new();
        let chest = world.spawn_empty().id();
        let neck = world.spawn(ChildOf(chest)).id();
        let scarf_1 = world.spawn((ChildOf(neck), spring())).id();
        let scarf_2 = world.spawn((ChildOf(scarf_1), spring())).id();
        let ignored = world
            .run_system_once(
                move |parents: Query<&ChildOf>, is_spring: Query<(), With<SpringBone>>| {
                    ignored_colliders(scarf_2, &parents, &is_spring)
                },
            )
            .unwrap();
        assert_eq!(ignored, vec![scarf_2, scarf_1, neck]);
    }

    use bevy::ecs::system::RunSystemOnce;

    fn spring() -> SpringBone {
        SpringBone {
            stiffness: 0.5,
            damping: 0.3,
            gravity: 0.0,
            wind: Vec3::ZERO,
            limit: 60f32.to_radians(),
            tail: Vec3::NEG_Y * 0.2,
            radius: 0.0,
        }
    }

    #[test]
    fn a_displaced_spring_settles_back() {
        let spring = spring();
        let head = Vec3::ZERO;
        let wanted = Vec3::NEG_Y * 0.2;
        let mut tail = (Vec3::new(0.1, -0.17, 0.0), Vec3::ZERO);
        for _ in 0..600 {
            tail = advance(&spring, head, wanted, tail, Vec3::ZERO, &[], MAX_STEP);
            assert!(
                (tail.0.distance(head) - 0.2).abs() < 1e-4,
                "keeps its length"
            );
        }
        assert!(tail.0.distance(wanted) < 1e-3);
    }

    #[test]
    fn wind_swings_a_spring_up_to_its_limit() {
        let spring = SpringBone {
            limit: 30f32.to_radians(),
            ..spring()
        };
        let head = Vec3::ZERO;
        let wanted = Vec3::NEG_Y * 0.2;
        let mut tail = (wanted, Vec3::ZERO);
        for _ in 0..600 {
            tail = advance(&spring, head, wanted, tail, Vec3::X * 500.0, &[], MAX_STEP);
        }
        let angle = (wanted - head).angle_between(tail.0 - head);
        assert!((angle - spring.limit).abs() < 1e-3, "angle {angle}");
        assert!(tail.0.x > 0.0);
    }

    #[test]
    fn colliders_push_a_spring_out() {
        let spring = SpringBone {
            radius: 0.02,
            ..spring()
        };
        // A chest just in front of where the scarf wants to hang.
        let chest = Capsule {
            entity: Entity::PLACEHOLDER,
            root: Entity::PLACEHOLDER,
            a: Vec3::new(0.0, -0.1, 0.1),
            b: Vec3::new(0.0, -0.5, 0.1),
            radius: 0.12,
        };
        let head = Vec3::ZERO;
        let wanted = Vec3::new(0.0, -0.2, 0.05);
        let wanted = head + (wanted - head).normalize() * 0.2;
        let mut tail = (wanted, Vec3::ZERO);
        for _ in 0..300 {
            tail = advance(&spring, head, wanted, tail, Vec3::ZERO, &[chest], MAX_STEP);
        }
        let closest = Vec3::new(0.0, tail.0.y.clamp(-0.5, -0.1), 0.1);
        assert!(tail.0.distance(closest) >= 0.12 + 0.02 - 1e-3);
    }

    #[test]
    fn a_swinging_chain_turns_its_bones_and_moves_their_children() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .init_resource::<SpringSettings>()
            .init_resource::<crate::wind::Wind>()
            .add_systems(PostUpdate, simulate.after(TransformSystems::Propagate));
        {
            let mut wind = app.world_mut().resource_mut::<crate::wind::Wind>();
            wind.gust_factor = 1.0;
        }
        let root = app.world_mut().spawn(Transform::default()).id();
        let bone = app
            .world_mut()
            .spawn((
                Transform::from_xyz(0.0, 1.0, 0.0),
                ChildOf(root),
                SpringBone {
                    gravity: 1.0,
                    // A sideways push, so the bone swings visibly.
                    wind: Vec3::X * 30.0,
                    ..spring()
                },
            ))
            .id();
        let part = app
            .world_mut()
            .spawn((Transform::from_xyz(0.0, -0.2, 0.0), ChildOf(bone)))
            .id();
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.update();
        }
        let rotation = app.world().get::<Transform>(bone).unwrap().rotation;
        assert!(
            rotation.angle_between(Quat::IDENTITY) > 0.05,
            "the bone swings"
        );
        let part_global = app
            .world()
            .get::<GlobalTransform>(part)
            .unwrap()
            .translation();
        assert!(
            part_global.x > 0.01,
            "the part below follows: {part_global}"
        );
        assert!((part_global.distance(Vec3::Y) - 0.2).abs() < 1e-3);
    }
}
