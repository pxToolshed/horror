//! Distance fog: the base haze that swallows the distance.
//!
//! Every 3D camera gets a [`DistanceFog`] plus a [`DistanceFogAdaptation`]. Inside a
//! [`DistanceFogZone`] the zone's colour and visibility apply (each one optional), otherwise
//! the `distance_fog` defaults from the render settings. Switching zones blends over
//! `distance_fog.blend_secs`, like exposure and ambient light.
//!
//! The fog colour is an on-screen colour: Bevy applies distance fog after the exposure, so it
//! does not brighten or darken with the exposure zones.

use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::RenderSettings;
use super::zones::{ZoneVolume, approach, zone_at};

pub(super) fn plugin(app: &mut App) {
    app.register_required_components::<Camera3d, DistanceFogAdaptation>()
        .add_systems(
            PostUpdate,
            (pick_target_fog, adapt_fog)
                .chain()
                .after(TransformSystems::Propagate),
        );
}

/// Zone with its own distance fog; the box comes from the [`ZoneVolume`] on the same entity.
/// Missing values fall back to the render settings.
#[derive(Component, Reflect, Debug, Clone, Default, PartialEq)]
#[reflect(Component)]
#[require(ZoneVolume)]
pub struct DistanceFogZone {
    /// Linear RGB on-screen colour.
    pub color: Option<Vec3>,
    /// Distance in meters at which objects are barely visible any more.
    pub visibility: Option<f32>,
}

/// Current state of a camera's fog blend.
#[derive(Component, Reflect, Debug, Clone, Default)]
#[reflect(Component)]
pub struct DistanceFogAdaptation {
    pub current_color: Vec3,
    pub current_visibility: f32,
    pub target_color: Vec3,
    pub target_visibility: f32,
    initialized: bool,
}

fn pick_target_fog(
    settings: Res<RenderSettings>,
    zones: Query<(&ZoneVolume, &GlobalTransform, &DistanceFogZone)>,
    mut cameras: Query<(&GlobalTransform, &mut DistanceFogAdaptation)>,
) {
    let defaults = &settings.distance_fog;
    for (camera_transform, mut adaptation) in &mut cameras {
        let zone = zone_at(zones.iter(), camera_transform.translation());
        adaptation.target_color = zone
            .and_then(|zone| zone.color)
            .unwrap_or(Vec3::from(defaults.color));
        adaptation.target_visibility = zone
            .and_then(|zone| zone.visibility)
            .unwrap_or(defaults.visibility);
    }
}

fn adapt_fog(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<RenderSettings>,
    mut cameras: Query<(Entity, &mut DistanceFogAdaptation, Option<&mut DistanceFog>)>,
) {
    let secs = settings.distance_fog.blend_secs;
    let delta = time.delta_secs();
    for (entity, mut adaptation, fog) in &mut cameras {
        if !settings.distance_fog.enabled {
            if fog.is_some() {
                commands.entity(entity).remove::<DistanceFog>();
            }
            continue;
        }
        let a = &mut *adaptation;
        if a.initialized {
            a.current_color = Vec3::new(
                approach(a.current_color.x, a.target_color.x, secs, delta),
                approach(a.current_color.y, a.target_color.y, secs, delta),
                approach(a.current_color.z, a.target_color.z, secs, delta),
            );
            a.current_visibility = approach(a.current_visibility, a.target_visibility, secs, delta);
        } else {
            a.current_color = a.target_color;
            a.current_visibility = a.target_visibility;
            a.initialized = true;
        }
        let wanted = DistanceFog {
            color: Color::linear_rgb(a.current_color.x, a.current_color.y, a.current_color.z),
            falloff: FogFalloff::from_visibility(a.current_visibility.max(0.1)),
            ..default()
        };
        match fog {
            Some(mut fog) => {
                // `FogFalloff` has no `PartialEq`; compare the exponential density instead.
                if fog.color != wanted.color
                    || exponential_density(&fog.falloff) != exponential_density(&wanted.falloff)
                {
                    fog.color = wanted.color;
                    fog.falloff = wanted.falloff;
                }
            }
            None => {
                commands.entity(entity).insert(wanted);
            }
        }
    }
}

fn exponential_density(falloff: &FogFalloff) -> Option<f32> {
    match falloff {
        FogFalloff::Exponential { density } => Some(*density),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn density(fog: &DistanceFog) -> f32 {
        exponential_density(&fog.falloff).unwrap()
    }

    #[test]
    fn camera_blends_into_zone_fog_and_keeps_default_colour() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .init_resource::<RenderSettings>()
            .add_plugins(plugin);

        let camera = app.world_mut().spawn(Camera3d::default()).id();
        app.update();
        let defaults = RenderSettings::default().distance_fog;
        let fog = app.world().get::<DistanceFog>(camera).unwrap().clone();
        let default_density = density(&fog);

        // Zone with shorter visibility only; the colour stays the default.
        app.world_mut().spawn((
            DistanceFogZone {
                color: None,
                visibility: Some(defaults.visibility / 4.0),
            },
            ZoneVolume {
                half_extents: Vec3::splat(5.0),
                ..default()
            },
        ));
        for _ in 0..3 {
            app.update();
        }
        let adaptation = app.world().get::<DistanceFogAdaptation>(camera).unwrap();
        assert_eq!(adaptation.target_visibility, defaults.visibility / 4.0);
        assert_eq!(adaptation.target_color, Vec3::from(defaults.color));
        let fog = app.world().get::<DistanceFog>(camera).unwrap();
        assert!(density(fog) >= default_density);

        app.world_mut()
            .resource_mut::<RenderSettings>()
            .distance_fog
            .enabled = false;
        app.update();
        app.update();
        assert!(app.world().get::<DistanceFog>(camera).is_none());
    }
}
