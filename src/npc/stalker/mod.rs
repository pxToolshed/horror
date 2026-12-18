//! The stalker: an enemy that follows the player at a distance and dodges thrown props.
//!
//! - `brain`: its decisions (approach, hold, retreat, dodge) and what it then asks for
//! - `settings`: tuning values from `assets/settings/stalker.ron`
//!
//! It has no model yet: a dark capsule with a pale "face" on the side it looks at.

use bevy::prelude::*;
use bevy_yoetz::prelude::*;

use super::body::{BodyForm, BodySpec, NpcBody, NpcSchemeConfig, spawn_body};
use super::navigation::NavWorld;
use super::settings::{NpcSettings, settings_plugin};
use super::spawn::{NpcKind, SpawnNpc};

mod brain;
mod settings;

pub use settings::StalkerSettings;

/// The stalker's body: the same capsule as the player's, so the navmesh fits both.
pub(super) const BODY: NpcBody = NpcBody {
    form: BodyForm::Capsule,
    radius: 0.3,
    half_length: 0.425,
    float_height: 1.075,
};
/// Colour of the placeholder body.
const BODY_COLOR: Color = Color::srgb(0.08, 0.07, 0.07);
/// Colour of the placeholder "face" that shows where the stalker looks.
const FACE_COLOR: Color = Color::srgb(0.55, 0.5, 0.45);

pub(super) fn plugin(app: &mut App) {
    app.register_type::<Stalker>()
        .add_plugins((
            YoetzPlugin::<brain::StalkerBehavior>::new(FixedUpdate),
            settings_plugin::<StalkerSettings>,
            brain::plugin,
        ))
        .add_observer(spawn_stalker);
}

/// An enemy that follows the player at a distance and dodges thrown props.
#[derive(Component, Reflect, Default, Clone)]
#[reflect(Component)]
pub struct Stalker;

fn spawn_stalker(
    spawn: On<SpawnNpc>,
    mut commands: Commands,
    settings: Res<StalkerSettings>,
    nav: Option<Res<NavWorld>>,
    mut configs: ResMut<Assets<NpcSchemeConfig>>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    if spawn.kind != NpcKind::Stalker {
        return;
    }
    let npc = spawn_body(
        &mut commands,
        &spawn,
        BodySpec {
            body: BODY,
            config: configs.add(settings.controller_config()),
            agent_speed: settings.walk_speed,
            layers: Default::default(),
        },
        nav.as_deref(),
    );
    commands.entity(npc).insert((
        Name::new("Stalker"),
        Stalker,
        YoetzAdvisor::<brain::StalkerBehavior>::new(settings.consistency_bonus),
    ));
    // Placeholder body: a dark capsule with a pale "face" on the side it looks at.
    if let (Some(mut meshes), Some(mut materials)) = (meshes, materials) {
        let body = (
            Mesh3d(meshes.add(Capsule3d::new(BODY.radius, BODY.half_length * 2.0))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: BODY_COLOR,
                perceptual_roughness: 0.9,
                ..default()
            })),
        );
        let face = (
            Mesh3d(meshes.add(Cuboid::new(0.3, 0.12, 0.05))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: FACE_COLOR,
                perceptual_roughness: 0.8,
                ..default()
            })),
            Transform::from_xyz(0.0, BODY.half_length + 0.1, -BODY.radius),
        );
        commands.entity(npc).with_children(|parent| {
            parent.spawn(body);
            parent.spawn(face);
        });
    }
}
