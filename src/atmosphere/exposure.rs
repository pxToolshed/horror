//! Per-zone exposure with smooth blending.
//!
//! Every 3D camera gets an [`ExposureAdaptation`]. If the camera is inside an
//! [`ExposureZone`], that zone's exposure applies, otherwise the level's default exposure
//! (see `level_lighting`), else `exposure.default_ev100` from the render settings. On a switch the exposure blends over a few seconds, faster towards bright
//! than towards dark. This feels like eye adaptation but is fully driven by zones and settings
//! (no automatic luminance metering).
//!
//! Zones come from upstruct volumes (see `zones`).

use bevy::camera::Exposure;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::RenderSettings;
use super::level_lighting::LevelLighting;
use super::zones::{ZoneProbe, ZoneVolume, approach, probe_point, zone_at};

/// Below this distance (in EV) adaptation counts as finished.
const SETTLED_EV: f32 = 0.01;

pub(super) fn plugin(app: &mut App) {
    app.register_required_components::<Camera3d, ExposureAdaptation>()
        .add_systems(
            PostUpdate,
            (pick_target_exposure, adapt_exposure)
                .chain()
                .after(TransformSystems::Propagate),
        );
}

/// Zone with its own exposure; the box comes from the [`ZoneVolume`] on the same entity.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[require(ZoneVolume)]
pub struct ExposureZone {
    /// Exposure in this zone. Higher = darker image.
    pub ev100: f32,
}

/// Current state of a camera's exposure adaptation.
#[derive(Component, Reflect, Debug, Clone, Default)]
#[reflect(Component)]
#[require(Exposure)]
pub struct ExposureAdaptation {
    /// Exposure currently applied.
    pub current_ev100: f32,
    /// Exposure the camera is moving towards.
    pub target_ev100: f32,
    /// Set after the first frame; before that the exposure jumps straight to the target.
    initialized: bool,
}

impl ExposureAdaptation {
    pub fn is_settled(&self) -> bool {
        (self.current_ev100 - self.target_ev100).abs() < SETTLED_EV
    }
}

fn pick_target_exposure(
    settings: Res<RenderSettings>,
    level: Res<LevelLighting>,
    zones: Query<(&ZoneVolume, &GlobalTransform, &ExposureZone)>,
    mut cameras: Query<(
        &GlobalTransform,
        Option<&ZoneProbe>,
        &mut ExposureAdaptation,
    )>,
) {
    let default_ev100 = level.ev100.unwrap_or(settings.exposure.default_ev100);
    for (camera_transform, probe, mut adaptation) in &mut cameras {
        let zone = zone_at(zones.iter(), probe_point(camera_transform, probe));
        adaptation.target_ev100 = zone.map_or(default_ev100, |zone| zone.ev100);
    }
}

fn adapt_exposure(
    time: Res<Time>,
    settings: Res<RenderSettings>,
    mut cameras: Query<(&mut ExposureAdaptation, &mut Exposure)>,
) {
    for (mut adaptation, mut exposure) in &mut cameras {
        let adaptation = &mut *adaptation;
        if !adaptation.initialized {
            adaptation.current_ev100 = adaptation.target_ev100;
            adaptation.initialized = true;
        } else if !adaptation.is_settled() {
            // Higher target EV = brighter environment.
            let secs = if adaptation.target_ev100 > adaptation.current_ev100 {
                settings.exposure.adapt_to_brighter_secs
            } else {
                settings.exposure.adapt_to_darker_secs
            };
            adaptation.current_ev100 = approach(
                adaptation.current_ev100,
                adaptation.target_ev100,
                secs,
                time.delta_secs(),
            );
        }
        if exposure.ev100 != adaptation.current_ev100 {
            exposure.ev100 = adaptation.current_ev100;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_blends_into_zone_exposure() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .init_resource::<RenderSettings>()
            .init_resource::<LevelLighting>()
            .add_plugins(plugin);

        let camera = app.world_mut().spawn(Camera3d::default()).id();
        app.update();
        let default_ev = RenderSettings::default().exposure.default_ev100;
        assert_eq!(
            app.world().get::<Exposure>(camera).unwrap().ev100,
            default_ev
        );

        app.world_mut().spawn((
            ExposureZone { ev100: 5.0 },
            ZoneVolume {
                half_extents: Vec3::splat(5.0),
                ..default()
            },
        ));
        app.update();
        let adaptation = app.world().get::<ExposureAdaptation>(camera).unwrap();
        assert_eq!(adaptation.target_ev100, 5.0);
        assert!(adaptation.current_ev100 > 5.0, "should blend, not jump");
    }

    #[test]
    fn zone_probe_samples_away_from_the_camera() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .init_resource::<RenderSettings>()
            .init_resource::<LevelLighting>()
            .add_plugins(plugin);
        app.world_mut().spawn((
            ExposureZone { ev100: 5.0 },
            ZoneVolume {
                half_extents: Vec3::splat(2.0),
                ..default()
            },
        ));
        // High above the zone, like the iso camera, but probing at the player inside it.
        let camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Transform::from_xyz(0.0, 15.0, 10.0),
                ZoneProbe(Vec3::new(0.0, 1.5, 0.0)),
            ))
            .id();
        app.update();
        app.update();
        let target = |app: &App| {
            app.world()
                .get::<ExposureAdaptation>(camera)
                .unwrap()
                .target_ev100
        };
        assert_eq!(target(&app), 5.0);

        app.world_mut().entity_mut(camera).remove::<ZoneProbe>();
        app.update();
        assert_ne!(target(&app), 5.0);
    }
}
