//! What the player aims at: a ray from the camera through the middle of the screen. A prop
//! within reach of the eyes is the [`AimTarget`] (also a drawer, button or lever). A small dot marks the middle of the screen
//! and grows when something can be grabbed or used (or is held).

use avian3d::prelude::*;
use bevy::prelude::*;

use super::hold::Held;
use super::settings::InteractionSettings;
use crate::drawers::Drawer;
use crate::player::{EYE_OFFSET_STANDING, Player, PlayerCamera, ViewMode};
use crate::props::Prop;
use crate::signals::SignalSource;

/// Diameter of the dot (logical pixels): idle, and over something to grab or use.
const DOT_SIZE: f32 = 4.0;
const DOT_SIZE_ACTIVE: f32 = 8.0;
/// Opacity of the dot: idle, and over something to grab or use.
const DOT_ALPHA: f32 = 0.25;
const DOT_ALPHA_ACTIVE: f32 = 0.6;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<AimTarget>()
        .add_systems(Startup, spawn_dot)
        .add_systems(Update, (find_target, update_dot).chain());
}

/// The prop, drawer, button or lever the player could grab or use right now.
#[derive(Resource, Default, Debug)]
pub(super) struct AimTarget(pub Option<Aimed>);

#[derive(Clone, Copy, Debug)]
pub(super) struct Aimed {
    /// The rigid body of the prop, drawer, button or lever.
    pub body: Entity,
    /// Where the ray hit it (world space).
    pub point: Vec3,
}

/// Where the player's eyes are: grabbing is measured from here (also in the shoulder view,
/// whose camera sits behind the player).
pub(super) fn eye_position(player: &GlobalTransform) -> Vec3 {
    player.translation() + Vec3::Y * EYE_OFFSET_STANDING
}

#[derive(Component)]
struct AimDot;

fn spawn_dot(mut commands: Commands) {
    commands.spawn((
        Name::new("Aim dot"),
        AimDot,
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            border_radius: BorderRadius::MAX,
            ..dot_node(DOT_SIZE)
        },
        BackgroundColor(Color::WHITE.with_alpha(DOT_ALPHA)),
        Pickable::IGNORE,
    ));
}

/// Size of the dot, centred on the anchor point.
fn dot_node(size: f32) -> Node {
    Node {
        width: px(size),
        height: px(size),
        margin: UiRect::all(px(-size / 2.0)),
        ..default()
    }
}

fn find_target(
    spatial: SpatialQuery,
    settings: Res<InteractionSettings>,
    view: Res<ViewMode>,
    player: Single<(Entity, &GlobalTransform), With<Player>>,
    camera: Single<&GlobalTransform, With<PlayerCamera>>,
    colliders: Query<&ColliderOf>,
    props: Query<
        (),
        (
            Or<(With<Prop>, With<Drawer>, With<SignalSource>)>,
            Without<Held>,
        ),
    >,
    mut target: ResMut<AimTarget>,
) {
    if *view == ViewMode::Isometric {
        target.0 = None;
        return;
    }
    let (player, player_transform) = *player;
    let eye = eye_position(player_transform);
    let origin = camera.translation();
    let direction = camera.forward();
    let max_distance = settings.reach + origin.distance(eye);
    let filter = SpatialQueryFilter::from_excluded_entities([player]);

    target.0 = spatial
        .cast_ray(origin, direction, max_distance, true, &filter)
        .and_then(|hit| {
            let body = colliders.get(hit.entity).ok()?.body;
            props.get(body).ok()?;
            let point = origin + direction * hit.distance;
            (point.distance(eye) <= settings.reach).then_some(Aimed { body, point })
        });
}

fn update_dot(
    target: Res<AimTarget>,
    held: Query<(), With<Held>>,
    view: Res<ViewMode>,
    mut dot: Single<(&mut Node, &mut BackgroundColor, &mut Visibility), With<AimDot>>,
) {
    let (node, color, visibility) = &mut *dot;
    // The iso view aims with the mouse; the dot would mean nothing there.
    if *view == ViewMode::Isometric {
        **visibility = Visibility::Hidden;
        return;
    }
    let active = target.0.is_some() || !held.is_empty();
    let (size, alpha) = if active {
        (DOT_SIZE_ACTIVE, DOT_ALPHA_ACTIVE)
    } else {
        (DOT_SIZE, DOT_ALPHA)
    };
    let sized = dot_node(size);
    node.width = sized.width;
    node.height = sized.height;
    node.margin = sized.margin;
    color.0 = Color::WHITE.with_alpha(alpha);
    **visibility = Visibility::Inherited;
}
