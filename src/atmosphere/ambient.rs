//! Ambient light per zone: how dark "no light" is, and its tint.
//!
//! Every 3D camera gets its own [`AmbientLight`] (which overrides Bevy's `GlobalAmbientLight`)
//! plus an [`AmbientAdaptation`]. Inside an [`AmbientZone`] the zone's colour and brightness
//! apply, otherwise the level's default ambient light (see `level_lighting`), else the
//! `ambient` defaults from the render settings. Switching zones blends over
//! `ambient.blend_secs`.

use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::RenderSettings;
use super::level_lighting::LevelLighting;
use super::zones::{ZoneProbe, ZoneVolume, approach, probe_point, zone_at};

pub(super) fn plugin(app: &mut App) {
    app.register_required_components::<Camera3d, AmbientAdaptation>()
        .add_systems(
            PostUpdate,
            (pick_target_ambient, adapt_ambient)
                .chain()
                .after(TransformSystems::Propagate),
        );
}

/// Zone with its own ambient light; the box comes from the [`ZoneVolume`] on the same entity.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[require(ZoneVolume)]
pub struct AmbientZone {
    pub color: Color,
    /// Same unit as `AmbientLight::brightness` (cd/m² after multiplying with the colour).
    pub brightness: f32,
}

/// Current state of a camera's ambient light blend. Colours are linear RGB.
#[derive(Component, Reflect, Debug, Clone, Default)]
#[reflect(Component)]
#[require(AmbientLight)]
pub struct AmbientAdaptation {
    pub current_color: Vec3,
    pub current_brightness: f32,
    pub target_color: Vec3,
    pub target_brightness: f32,
    /// Set after the first frame; before that the ambient light jumps straight to the target.
    initialized: bool,
}

fn pick_target_ambient(
    settings: Res<RenderSettings>,
    level: Res<LevelLighting>,
    zones: Query<(&ZoneVolume, &GlobalTransform, &AmbientZone)>,
    mut cameras: Query<(&GlobalTransform, Option<&ZoneProbe>, &mut AmbientAdaptation)>,
) {
    let default_color = Vec3::from(level.ambient_color.unwrap_or(settings.ambient.color));
    let default_brightness = level
        .ambient_brightness
        .unwrap_or(settings.ambient.brightness);
    for (camera_transform, probe, mut adaptation) in &mut cameras {
        let point = probe_point(camera_transform, probe);
        let (color, brightness) = match zone_at(zones.iter(), point) {
            Some(zone) => (linear_vec(zone.color), zone.brightness),
            None => (default_color, default_brightness),
        };
        adaptation.target_color = color;
        adaptation.target_brightness = brightness;
    }
}

fn adapt_ambient(
    time: Res<Time>,
    settings: Res<RenderSettings>,
    mut cameras: Query<(&mut AmbientAdaptation, &mut AmbientLight)>,
) {
    let secs = settings.ambient.blend_secs;
    let delta = time.delta_secs();
    for (mut adaptation, mut ambient) in &mut cameras {
        let a = &mut *adaptation;
        if a.initialized {
            a.current_color = Vec3::new(
                approach(a.current_color.x, a.target_color.x, secs, delta),
                approach(a.current_color.y, a.target_color.y, secs, delta),
                approach(a.current_color.z, a.target_color.z, secs, delta),
            );
            a.current_brightness = approach(a.current_brightness, a.target_brightness, secs, delta);
        } else {
            a.current_color = a.target_color;
            a.current_brightness = a.target_brightness;
            a.initialized = true;
        }
        let color = Color::linear_rgb(a.current_color.x, a.current_color.y, a.current_color.z);
        if ambient.color != color || ambient.brightness != a.current_brightness {
            ambient.color = color;
            ambient.brightness = a.current_brightness;
        }
    }
}

fn linear_vec(color: Color) -> Vec3 {
    let linear = color.to_linear();
    Vec3::new(linear.red, linear.green, linear.blue)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_blends_into_zone_ambient() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .init_resource::<RenderSettings>()
            .init_resource::<LevelLighting>()
            .add_plugins(plugin);

        let camera = app.world_mut().spawn(Camera3d::default()).id();
        app.update();
        let defaults = RenderSettings::default().ambient;
        let ambient = app.world().get::<AmbientLight>(camera).unwrap();
        assert_eq!(ambient.brightness, defaults.brightness);

        app.world_mut().spawn((
            AmbientZone {
                color: Color::linear_rgb(0.0, 1.0, 0.0),
                brightness: 5.0,
            },
            ZoneVolume {
                half_extents: Vec3::splat(5.0),
                ..default()
            },
        ));
        app.update();
        let adaptation = app.world().get::<AmbientAdaptation>(camera).unwrap();
        assert_eq!(adaptation.target_brightness, 5.0);
        assert!(
            adaptation.current_brightness > 5.0,
            "should blend, not jump"
        );
    }
}
