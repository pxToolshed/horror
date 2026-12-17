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

use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use bevy_landmass::PointSampleDistance3d;
use bevy_landmass::prelude::*;
use bevy_rerecast::prelude::*;
use landmass_rerecast::{Island3dBundle, LandmassRerecastPlugin, NavMeshHandle3d};

use super::{CAPSULE_HALF_LENGTH, CAPSULE_RADIUS, FLOAT_HEIGHT};

/// Wait after the last scene spawned before the navmesh is built (s, real time).
const BUILD_DELAY: f32 = 0.5;
/// Height an agent needs above the floor (m): the standing body plus a little room.
const AGENT_HEIGHT: f32 = 1.8;
/// Highest step an agent walks up (m): the gap below the floating capsule.
const WALKABLE_CLIMB: f32 = FLOAT_HEIGHT - CAPSULE_HALF_LENGTH - CAPSULE_RADIUS;
/// How far below an agent's body centre the navmesh is searched (m): the body floats this high.
const SAMPLE_BELOW: f32 = FLOAT_HEIGHT + 0.5;
/// How far above an agent's body centre the navmesh is searched (m).
const SAMPLE_ABOVE: f32 = 0.5;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        NavmeshPlugins::default(),
        avian_rerecast::AvianBackendPlugin::default(),
        Landmass3dPlugin::default(),
        LandmassRerecastPlugin::default(),
    ))
    .init_resource::<PendingBuild>()
    .add_systems(Startup, spawn_nav_world)
    .add_systems(Update, build_when_settled)
    .add_observer(schedule_build_after_scene)
    .add_observer(on_rebuild_requested)
    .add_observer(report_navmesh);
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
                point_sample_distance: PointSampleDistance3d {
                    distance_above: SAMPLE_ABOVE,
                    distance_below: SAMPLE_BELOW,
                    ..PointSampleDistance3d::from_agent_radius(CAPSULE_RADIUS)
                },
                ..ArchipelagoOptions::from_agent_radius(CAPSULE_RADIUS)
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
/// have settled.
fn schedule_build_after_scene(
    _: On<WorldInstanceReady>,
    time: Res<Time<Real>>,
    mut pending: ResMut<PendingBuild>,
) {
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
        ..NavmeshSettings::from_agent_3d(CAPSULE_RADIUS, AGENT_HEIGHT)
    }
}

fn report_navmesh(ready: On<NavmeshReady>, navmeshes: Res<Assets<Navmesh>>) {
    match navmeshes.get(ready.0) {
        Some(navmesh) => info!("Navmesh ready: {} vertices", navmesh.polygon.vertices.len()),
        None => info!("Navmesh ready"),
    }
}
