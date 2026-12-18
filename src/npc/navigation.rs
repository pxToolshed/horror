//! Navmesh and paths for NPCs.
//!
//! The navmesh is built from the level's static colliders (`bevy_rerecast` with its Avian
//! backend), so upstruct levels need nothing extra: what the player collides with, NPCs walk
//! around. Props are dynamic bodies and don't count; NPCs shove them aside.
//!
//! Building happens in the background a moment after the last model scene has spawned (the
//! colliders appear a physics step later), and again whenever a level or model is (re)loaded.
//! The finished navmesh is handed to `bevy_landmass`, which plans the paths and steers the
//! agents around each other.
//!
//! All kinds share one navmesh, built for the most demanding body: the widest radius, the
//! tallest height and the lowest step. A small NPC therefore avoids gaps a big one could not
//! pass and steps a small one could not climb.
//!
//! The player is a landmass character: agents steer around them like around each other.

use avian3d::prelude::LinearVelocity;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use bevy_landmass::PointSampleDistance3d;
use bevy_landmass::prelude::*;
use bevy_rerecast::prelude::*;
use landmass_rerecast::{Island3dBundle, LandmassRerecastPlugin, NavMeshHandle3d};

use super::body::NpcBody;
use super::{Npc, companion, stalker};
use crate::player::Player;

/// Every kind's body; the navmesh is built for all of them.
const BODIES: [NpcBody; 2] = [stalker::BODY, companion::BODY];
/// Wait after the last scene spawned before the navmesh is built (s, real time).
const BUILD_DELAY: f32 = 0.5;
/// Room above the tallest body that an agent needs (m).
const HEADROOM: f32 = 0.15;
/// Agent radius the navmesh keeps away from walls (m): the widest body.
const AGENT_RADIUS: f32 = widest(&BODIES);
/// Height an agent needs above the floor (m): the tallest body plus a little room.
const AGENT_HEIGHT: f32 = tallest(&BODIES) + HEADROOM;
/// Highest step an agent walks up (m): the lowest climb of all bodies.
const WALKABLE_CLIMB: f32 = lowest_climb(&BODIES);
/// How far below an agent's body centre the navmesh is searched (m): bodies float this high.
const SAMPLE_BELOW: f32 = highest_float(&BODIES) + 0.5;
/// How far above an agent's body centre the navmesh is searched (m).
const SAMPLE_ABOVE: f32 = 0.5;
/// Radius of the player for the agents' avoidance (m): the player's capsule.
const PLAYER_RADIUS: f32 = 0.3;

const fn widest(bodies: &[NpcBody]) -> f32 {
    let mut result = 0.0;
    let mut i = 0;
    while i < bodies.len() {
        if bodies[i].radius > result {
            result = bodies[i].radius;
        }
        i += 1;
    }
    result
}

const fn tallest(bodies: &[NpcBody]) -> f32 {
    let mut result = 0.0;
    let mut i = 0;
    while i < bodies.len() {
        if bodies[i].height() > result {
            result = bodies[i].height();
        }
        i += 1;
    }
    result
}

const fn lowest_climb(bodies: &[NpcBody]) -> f32 {
    let mut result = f32::MAX;
    let mut i = 0;
    while i < bodies.len() {
        if bodies[i].climb() < result {
            result = bodies[i].climb();
        }
        i += 1;
    }
    result
}

const fn highest_float(bodies: &[NpcBody]) -> f32 {
    let mut result = 0.0;
    let mut i = 0;
    while i < bodies.len() {
        if bodies[i].float_height > result {
            result = bodies[i].float_height;
        }
        i += 1;
    }
    result
}

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        NavmeshPlugins::default(),
        avian_rerecast::AvianBackendPlugin::default(),
        Landmass3dPlugin::default(),
        LandmassRerecastPlugin::default(),
    ))
    .init_resource::<PendingBuild>()
    .add_systems(Startup, spawn_nav_world)
    .add_systems(Update, (build_when_settled, make_player_a_character))
    .add_systems(
        FixedPreUpdate,
        report_player_velocity.before(LandmassSystems::SyncValues),
    )
    .add_observer(schedule_build_after_scene)
    .add_observer(on_rebuild_requested)
    .add_observer(report_navmesh);
}

/// Finds the nearest navmesh point, e.g. to check that a spot an NPC wants to go to can be
/// reached.
#[derive(SystemParam)]
pub(super) struct NavProjection<'w, 's> {
    nav: Option<Res<'w, NavWorld>>,
    archipelagos: Query<'w, 's, &'static Archipelago3d>,
}

impl NavProjection<'_, '_> {
    /// Whether an agent at `from` can walk to `to`. Places at about the same height count as
    /// reachable without looking for a path (walls in between are the caller's business), so
    /// this only costs something near steps, furniture tops and other floors. Also true when
    /// `from` is off the navmesh: then nothing can be said.
    pub fn reachable(&self, from: Vec3, to: Vec3) -> bool {
        let Some(archipelago) = self
            .nav
            .as_ref()
            .and_then(|nav| self.archipelagos.get(nav.archipelago).ok())
        else {
            return true;
        };
        let distance = sample_distance();
        let Ok(start) = archipelago.sample_point(from, &distance) else {
            return true;
        };
        let Ok(end) = archipelago.sample_point(to, &distance) else {
            return false;
        };
        (start.point().y - end.point().y).abs() <= WALKABLE_CLIMB
            || archipelago
                .find_path(&start, &end, &Default::default(), Default::default())
                .is_ok()
    }

    /// The navmesh point nearest to `point` (searched a little above and below it, as for an
    /// agent's body centre), or `None` without a navmesh or when nothing is near.
    pub fn project(&self, point: Vec3) -> Option<Vec3> {
        let nav = self.nav.as_ref()?;
        let archipelago = self.archipelagos.get(nav.archipelago).ok()?;
        archipelago
            .sample_point(point, &sample_distance())
            .ok()
            .map(|sampled| sampled.point())
    }
}

fn sample_distance() -> PointSampleDistance3d {
    PointSampleDistance3d {
        distance_above: SAMPLE_ABOVE,
        distance_below: SAMPLE_BELOW,
        ..PointSampleDistance3d::from_agent_radius(AGENT_RADIUS)
    }
}

fn make_player_a_character(
    mut commands: Commands,
    nav: Option<Res<NavWorld>>,
    players: Query<Entity, (With<Player>, Without<CharacterSettings>)>,
) {
    let Some(nav) = nav else {
        return;
    };
    for player in &players {
        commands.entity(player).insert(Character3dBundle {
            character: Default::default(),
            settings: CharacterSettings {
                radius: PLAYER_RADIUS,
            },
            archipelago_ref: ArchipelagoRef3d::new(nav.archipelago),
        });
    }
}

/// Agents steer around the player with the player's real velocity.
fn report_player_velocity(mut players: Query<(&mut Velocity3d, &LinearVelocity), With<Player>>) {
    for (mut reported, velocity) in &mut players {
        reported.velocity = velocity.0;
    }
}

/// The navigation world all NPCs belong to.
#[derive(Resource, Debug)]
pub(super) struct NavWorld {
    /// The landmass archipelago (agents and islands).
    pub archipelago: Entity,
    /// The navmesh built from the level.
    pub navmesh: Handle<Navmesh>,
}

/// Builds the navmesh again from the current colliders: `commands.trigger(RebuildNavmesh)`.
#[derive(Event, Debug, Clone, Copy, Default)]
pub struct RebuildNavmesh;

/// Real time at which the navmesh should be built, if a build is waiting.
#[derive(Resource, Debug, Default)]
struct PendingBuild(Option<f32>);

fn spawn_nav_world(mut commands: Commands, navmeshes: Res<Assets<Navmesh>>) {
    let archipelago = commands
        .spawn((
            Name::new("Navigation"),
            Archipelago3d::new(ArchipelagoOptions {
                point_sample_distance: sample_distance(),
                ..ArchipelagoOptions::from_agent_radius(AGENT_RADIUS)
            }),
        ))
        .id();
    let navmesh = navmeshes.reserve_handle();
    commands.spawn((
        Name::new("Navmesh island"),
        Island3dBundle {
            island: Island,
            archipelago_ref: ArchipelagoRef3d::new(archipelago),
            nav_mesh: NavMeshHandle3d(navmesh.clone()),
        },
    ));
    commands.insert_resource(NavWorld {
        archipelago,
        navmesh,
    });
}

/// Every model scene (level, placed models, props) brings colliders: build again once they
/// have settled. An NPC's own model brings none.
fn schedule_build_after_scene(
    ready: On<WorldInstanceReady>,
    time: Res<Time<Real>>,
    parents: Query<&ChildOf>,
    npcs: Query<(), With<Npc>>,
    mut pending: ResMut<PendingBuild>,
) {
    if parents
        .get(ready.entity)
        .is_ok_and(|parent| npcs.contains(parent.parent()))
    {
        return;
    }
    pending.0 = Some(time.elapsed_secs() + BUILD_DELAY);
}

fn on_rebuild_requested(
    _: On<RebuildNavmesh>,
    time: Res<Time<Real>>,
    mut pending: ResMut<PendingBuild>,
) {
    pending.0 = Some(time.elapsed_secs());
}

fn build_when_settled(
    time: Res<Time<Real>>,
    mut pending: ResMut<PendingBuild>,
    nav: Res<NavWorld>,
    mut generator: NavmeshGenerator,
) {
    let Some(at) = pending.0 else {
        return;
    };
    if time.elapsed_secs() < at {
        return;
    }
    pending.0 = None;
    generator.regenerate(&nav.navmesh, navmesh_settings());
    info!("Building the navmesh");
}

fn navmesh_settings() -> NavmeshSettings {
    NavmeshSettings {
        walkable_climb: WALKABLE_CLIMB,
        ..NavmeshSettings::from_agent_3d(AGENT_RADIUS, AGENT_HEIGHT)
    }
}

fn report_navmesh(ready: On<NavmeshReady>, navmeshes: Res<Assets<Navmesh>>) {
    match navmeshes.get(ready.0) {
        Some(navmesh) => info!("Navmesh ready: {} vertices", navmesh.polygon.vertices.len()),
        None => info!("Navmesh ready"),
    }
}
