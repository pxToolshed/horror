//! The player's character model from upstruct: visible in both views, Idle while standing,
//! Walk while moving.
//!
//! - The model faces +Z in upstruct; it is turned half around so it faces the game's -Z.
//! - First person: the body follows the look direction and the camera sits at its eye height,
//!   just in front of the chest (the body is shifted back a little; the camera itself stays
//!   above the capsule centre, so it never pokes into walls). Parts marked `"first_person":
//!   "hide"` in upstruct (head and neck) are hidden, so the camera does not look out through
//!   them; looking down shows hands, belly, legs and boots. They still cast shadows: they move
//!   to a render layer that only the lights see.
//! - Shoulder: the body always faces the camera's look direction, like in first person; walking
//!   sideways or backwards slides the Walk clip until there are strafe animations.
//! - Isometric: the body turns smoothly towards the walking direction and keeps facing that way
//!   when standing still.
//! - Crouching has no animation yet: the body sinks a little and walks slower.
//! - While the file loads, or if it is missing, the placeholder body from `view` stands in.
//!
//! Hot reload: a new export of the file replaces the model in the running game.

use std::f32::consts::PI;
use std::time::Duration;

use avian3d::prelude::*;
use bevy::camera::visibility::{Layer, RenderLayers};
use bevy::gltf::{Gltf, GltfExtras};
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use serde::Deserialize;

use super::view::ViewMode;
use super::{CROUCH_OFFSET, Crouching, FLOAT_HEIGHT, LookAngles, Player};

/// The character's glTF file, relative to `assets/`.
const MODEL_PATH: &str = "characters/henry.glb";
const IDLE_CLIP: &str = "Idle";
const WALK_CLIP: &str = "Walk";
/// Nodes hidden in first person (with everything below them) when the model marks nothing with
/// `first_person`: they would otherwise sit right in front of the camera.
const FALLBACK_HIDDEN_IN_FIRST_PERSON: [&str; 2] = ["Head", "Neck"];
/// Render layer of the parts hidden in first person. Every light is on it and on the default
/// layer, the camera only on the default layer, so these parts cast shadows without being seen.
const SHADOW_ONLY_LAYER: Layer = 1;

/// Eye height of the model above its soles: the height of its `eye` camera marker in upstruct.
/// The first-person camera sits at this height.
pub(super) const MODEL_EYE_HEIGHT: f32 = 1.685;
/// First person: how far the body sits behind the camera, so the camera is just in front of
/// the chest and looking down shows the body. The `eye` marker's distance in front of the
/// model's origin.
const FIRST_PERSON_BODY_SHIFT: f32 = 0.19;
/// Eye height above the ground while crouching: a little below the top of the crouched capsule.
const CROUCHED_EYE_HEIGHT: f32 = 1.25;
/// How far the body sinks into the ground while crouching, until there is a crouch animation.
pub(super) const CROUCH_MODEL_DROP: f32 = MODEL_EYE_HEIGHT - CROUCHED_EYE_HEIGHT;

/// Crossfade between Idle and Walk.
const CROSSFADE: Duration = Duration::from_millis(200);
/// Horizontal speeds (m/s) at which Walk starts and Idle comes back. The gap keeps the clips
/// from flickering at the threshold.
const WALK_START_SPEED: f32 = 0.3;
const WALK_STOP_SPEED: f32 = 0.15;
/// Horizontal speed at which the Walk clip plays at its authored speed; slower movement
/// (crouching, a half-pushed stick) plays it slower. A property of the clip (its stride), so
/// it stays fixed when the walking speed is tuned; the playback follows the real speed.
const WALK_CLIP_SPEED: f32 = 2.5;
const MIN_WALK_PLAYBACK: f32 = 0.4;
/// How quickly the body turns towards the walking direction in the iso view (higher = faster).
const TURN_SMOOTHING: f32 = 10.0;
/// How quickly the body follows crouching (higher = faster); matches the camera.
const HEIGHT_SMOOTHING: f32 = 10.0;

pub(super) fn plugin(app: &mut App) {
    app.register_required_components_with::<DirectionalLight, RenderLayers>(light_layers)
        .register_required_components_with::<PointLight, RenderLayers>(light_layers)
        .register_required_components_with::<SpotLight, RenderLayers>(light_layers)
        .add_observer(spawn_model)
        .add_systems(
            Update,
            (pose_model, hide_parts_in_first_person, play_locomotion),
        );
}

/// The layers every light is on, wherever it is spawned (levels, NPCs, sky).
fn light_layers() -> RenderLayers {
    RenderLayers::default().with(SHADOW_ONLY_LAYER)
}

/// Pivot of the character model, a child of the player. Turns and sinks; the glTF scene is
/// its child.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
pub struct PlayerModel {
    /// Facing (radians about +Y, 0 = -Z), like [`LookAngles::yaw`].
    pub yaw: f32,
    /// Distance from the capsule centre down to the soles.
    pub feet_below_centre: f32,
}

/// On the [`PlayerModel`] once its scene has spawned; until then the placeholder is shown.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
pub(super) struct ModelReady;

/// A mesh of the character that is hidden in first person (head and neck); it still casts a
/// shadow.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
#[require(RenderLayers)]
struct HiddenInFirstPerson;

/// The `first_person` key of a node: whether it and everything below it shows in first person.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
enum FirstPerson {
    Show,
    Hide,
}

#[derive(Deserialize)]
struct FirstPersonExtras {
    first_person: Option<FirstPerson>,
}

fn parse_first_person(json: &str) -> Option<FirstPerson> {
    match serde_json::from_str::<FirstPersonExtras>(json) {
        Ok(extras) => extras.first_person,
        Err(error) => {
            warn!("{MODEL_PATH}: unreadable first_person extras ({error}): {json}");
            None
        }
    }
}

/// On the model's `AnimationPlayer`: the two clips and which one is playing.
#[derive(Component, Reflect, Clone)]
#[reflect(Component)]
struct Locomotion {
    idle: AnimationNodeIndex,
    walk: AnimationNodeIndex,
    walking: bool,
}

/// The loaded glTF, for its named animation clips.
#[derive(Resource)]
struct CharacterGltf(Handle<Gltf>);

fn spawn_model(add: On<Add<Player>>, mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(CharacterGltf(asset_server.load(MODEL_PATH)));
    let pivot = commands
        .spawn((
            Name::new("Player model"),
            PlayerModel {
                yaw: 0.0,
                feet_below_centre: FLOAT_HEIGHT,
            },
            ChildOf(add.entity),
            Transform::from_xyz(0.0, -FLOAT_HEIGHT, 0.0),
            Visibility::default(),
        ))
        .id();
    commands
        .spawn((
            Name::new(MODEL_PATH),
            ChildOf(pivot),
            WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(MODEL_PATH))),
            // upstruct models face +Z, the game's forward is -Z.
            Transform::from_rotation(Quat::from_rotation_y(PI)),
        ))
        .observe(setup_model);
}

/// Runs once the scene has spawned (also after a hot reload): hooks up the animations and
/// marks the parts hidden in first person.
fn setup_model(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    names: Query<&Name>,
    meshes: Query<(), With<Mesh3d>>,
    extras: Query<&GltfExtras>,
    animation_players: Query<(), With<AnimationPlayer>>,
    gltf: Res<CharacterGltf>,
    gltfs: Res<Assets<Gltf>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let scene = ready.entity;
    if let Ok(parent) = parents.get(scene) {
        commands.entity(parent.parent()).insert(ModelReady);
    }

    let first_person_key = |entity: Entity| {
        extras
            .get(entity)
            .ok()
            .and_then(|extras| parse_first_person(&extras.value))
    };
    let marked = children
        .iter_descendants(scene)
        .any(|entity| first_person_key(entity) == Some(FirstPerson::Hide));
    if !marked {
        warn!("{MODEL_PATH}: nothing marked \"first_person\": \"hide\"; hiding head and neck");
    }
    // Bending parts are skinned meshes next to the skeleton rather than below their bone, so each
    // carries its own key. The nearest key on the way up to the scene decides.
    let hidden = |mesh: Entity| {
        let mut path = std::iter::once(mesh)
            .chain(parents.iter_ancestors(mesh))
            .take_while(|entity| *entity != scene);
        if marked {
            path.find_map(first_person_key) == Some(FirstPerson::Hide)
        } else {
            path.any(|entity| {
                names
                    .get(entity)
                    .is_ok_and(|name| FALLBACK_HIDDEN_IN_FIRST_PERSON.contains(&name.as_str()))
            })
        }
    };
    for part in children.iter_descendants(scene) {
        if meshes.contains(part) && hidden(part) {
            commands.entity(part).insert(HiddenInFirstPerson);
        }
    }
    let Some(player) = children
        .iter_descendants(scene)
        .find(|entity| animation_players.contains(*entity))
    else {
        warn!("{MODEL_PATH}: no animations; the character stands still");
        return;
    };
    let clip = |name: &str| {
        let clip = gltfs
            .get(&gltf.0)
            .and_then(|gltf| gltf.named_animations.get(name).cloned());
        if clip.is_none() {
            warn!("{MODEL_PATH}: no '{name}' animation");
        }
        clip
    };
    let (Some(idle), Some(walk)) = (clip(IDLE_CLIP), clip(WALK_CLIP)) else {
        return;
    };
    let (graph, nodes) = AnimationGraph::from_clips([idle, walk]);
    commands.entity(player).insert((
        AnimationGraphHandle(graphs.add(graph)),
        AnimationTransitions::new(),
        Locomotion {
            idle: nodes[0],
            walk: nodes[1],
            // Starts with Idle (see `play_locomotion`).
            walking: true,
        },
    ));
}

/// Facing, crouch height and the first-person shift of the body.
fn pose_model(
    time: Res<Time>,
    mode: Res<ViewMode>,
    player: Single<(&LookAngles, &LinearVelocity, &Crouching), With<Player>>,
    model: Single<(&mut PlayerModel, &mut Transform)>,
) {
    let (look, velocity, crouching) = player.into_inner();
    let (mut model, mut transform) = model.into_inner();
    let dt = time.delta_secs();

    match *mode {
        ViewMode::FirstPerson | ViewMode::Shoulder => model.yaw = look.yaw,
        ViewMode::Isometric => {
            let horizontal = Vec2::new(velocity.x, velocity.z);
            if horizontal.length() > WALK_START_SPEED {
                let target = (-horizontal.x).atan2(-horizontal.y);
                model.yaw = turn_towards(model.yaw, target, TURN_SMOOTHING, dt);
            }
        }
    }

    let feet_target = if crouching.0 {
        FLOAT_HEIGHT + CROUCH_OFFSET + CROUCH_MODEL_DROP
    } else {
        FLOAT_HEIGHT
    };
    model
        .feet_below_centre
        .smooth_nudge(&feet_target, HEIGHT_SMOOTHING, dt);

    let rotation = Quat::from_rotation_y(model.yaw);
    let shift = match *mode {
        // Backwards is +Z of the pivot (the model faces -Z).
        ViewMode::FirstPerson => rotation * Vec3::new(0.0, 0.0, FIRST_PERSON_BODY_SHIFT),
        ViewMode::Shoulder | ViewMode::Isometric => Vec3::ZERO,
    };
    transform.rotation = rotation;
    transform.translation = shift - Vec3::Y * model.feet_below_centre;
}

/// Turns `from` towards `to` (radians) along the shorter way, framerate independent.
fn turn_towards(from: f32, to: f32, smoothing: f32, dt: f32) -> f32 {
    let difference = (to - from + PI).rem_euclid(2.0 * PI) - PI;
    from + difference * (1.0 - (-smoothing * dt).exp())
}

fn hide_parts_in_first_person(
    mode: Res<ViewMode>,
    mut parts: Query<&mut RenderLayers, With<HiddenInFirstPerson>>,
) {
    let layers = match *mode {
        ViewMode::FirstPerson => RenderLayers::layer(SHADOW_ONLY_LAYER),
        ViewMode::Shoulder | ViewMode::Isometric => RenderLayers::default(),
    };
    for mut part in &mut parts {
        part.set_if_neq(layers.clone());
    }
}

/// Idle or Walk depending on the horizontal speed; Walk plays faster the faster the player moves.
fn play_locomotion(
    velocity: Single<&LinearVelocity, With<Player>>,
    mut players: Query<(
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut Locomotion,
    )>,
) {
    let speed = Vec2::new(velocity.x, velocity.z).length();
    for (mut player, mut transitions, mut locomotion) in &mut players {
        let walking = if locomotion.walking {
            speed > WALK_STOP_SPEED
        } else {
            speed > WALK_START_SPEED
        };
        let started = player.playing_animations().next().is_none();
        if walking != locomotion.walking || started {
            locomotion.walking = walking;
            let clip = if walking {
                locomotion.walk
            } else {
                locomotion.idle
            };
            let fade = if started { Duration::ZERO } else { CROSSFADE };
            transitions.play(&mut player, clip, fade).repeat();
        }
        if walking && let Some(walk) = player.animation_mut(locomotion.walk) {
            walk.set_speed((speed / WALK_CLIP_SPEED).max(MIN_WALK_PLAYBACK));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CAPSULE_HALF_LENGTH, CAPSULE_RADIUS, CROUCHED_CAPSULE_HALF_LENGTH};
    use super::*;

    /// Otherwise the camera could look into a ceiling the capsule fits under.
    #[test]
    fn eyes_are_inside_the_capsule() {
        let standing_top = FLOAT_HEIGHT + CAPSULE_HALF_LENGTH + CAPSULE_RADIUS;
        let crouched_top =
            FLOAT_HEIGHT + CROUCH_OFFSET + CROUCHED_CAPSULE_HALF_LENGTH + CAPSULE_RADIUS;
        assert!(standing_top - MODEL_EYE_HEIGHT > 0.09);
        assert!(crouched_top - CROUCHED_EYE_HEIGHT > 0.09);
    }

    #[test]
    fn hidden_parts_are_seen_by_lights_but_not_by_the_camera() {
        let mut app = App::new();
        app.insert_resource(ViewMode::FirstPerson)
            .add_systems(Update, hide_parts_in_first_person);
        let part = app.world_mut().spawn(HiddenInFirstPerson).id();
        let camera = RenderLayers::default();

        app.update();
        let layers = app.world().get::<RenderLayers>(part).unwrap();
        assert!(!layers.intersects(&camera));
        assert!(layers.intersects(&light_layers()));
        // Everything else stays lit.
        assert!(light_layers().intersects(&camera));

        app.insert_resource(ViewMode::Shoulder);
        app.update();
        let layers = app.world().get::<RenderLayers>(part).unwrap();
        assert!(layers.intersects(&camera));
    }

    #[test]
    fn reads_the_first_person_key() {
        assert_eq!(
            parse_first_person(r#"{"first_person":"hide","region":"torso"}"#),
            Some(FirstPerson::Hide)
        );
        assert_eq!(
            parse_first_person(r#"{"first_person":"show"}"#),
            Some(FirstPerson::Show)
        );
        assert_eq!(parse_first_person(r#"{"region":"torso"}"#), None);
    }

    #[test]
    fn turns_the_short_way_round() {
        // From just left of behind to just right of behind: through PI, not through 0.
        let from = PI - 0.1;
        let to = -PI + 0.1;
        let step = turn_towards(from, to, TURN_SMOOTHING, 0.01);
        assert!(step > from);
        // Fully there after a long time.
        let end = turn_towards(from, to, TURN_SMOOTHING, 10.0);
        assert!((Quat::from_rotation_y(end).angle_between(Quat::from_rotation_y(to))) < 1e-3);
    }
}
