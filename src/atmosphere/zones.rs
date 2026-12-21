//! Atmosphere zones: box volumes from upstruct that override exposure and ambient light.
//!
//! upstruct exports volumes as glTF nodes with `extras` (see the upstruct requirements of the
//! atmosphere plan). A volume becomes a zone as soon as it carries one of the zone keys:
//!
//! ```json
//! { "volume": { "shape": "box", "center": [0, 1, 0], "size": [8, 3, 6] },
//!   "zone_priority": 1,
//!   "exposure_ev100": 7.0,
//!   "ambient_color": [0.4, 0.6, 0.5], "ambient_brightness": 15.0,
//!   "distance_fog_color": [0.02, 0.025, 0.03], "distance_fog_visibility": 25.0,
//!   "distance_fog_sun_scattering": 0.0, "distance_fog_falloff": "exponential",
//!   "sky_zenith_color": [0.01, 0.02, 0.01], "sky_horizon_color": [0.05, 0.08, 0.04],
//!   "sky_cloud_color": [0.02, 0.03, 0.02], "sky_cloud_coverage": 0.9, "sky_stars": 0.0,
//!   "particles_dust": 0.8,
//!   "grading_temperature": -0.1, "grading_tint": 0.0, "grading_saturation": 0.8,
//!   "grading_contrast": 1.1, "grading_shadows_lift": 0.0, "vignette": 0.5, "film_grain": 0.06 }
//! ```
//!
//! A zone can darken with the lights on a channel (see `signals`, `ambient`):
//! `"listen": "keller_licht", "ambient_brightness_off": 0.5` uses that ambient brightness while
//! the lights are off, and `"light_on": false` starts the zone with its lights off.
//!
//! Each key adds its own component ([`ExposureZone`](super::ExposureZone),
//! [`AmbientZone`](super::AmbientZone), [`DistanceFogZone`](super::DistanceFogZone), [`SkyZone`](super::SkyZone),
//! [`DustZone`](super::particles::DustZone), [`PostZone`](super::post_process::PostZone)) next to
//! the shared [`ZoneVolume`].

use bevy::gltf::GltfExtras;
use bevy::prelude::*;
use serde::Deserialize;

use super::ambient::AmbientZone;
use super::distance_fog::DistanceFogZone;
use super::exposure::ExposureZone;
use super::particles::DustZone;
use super::post_process::PostZone;
use super::settings::FogCurve;
use super::sky::SkyZone;
use crate::signals::Listen;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, zones_from_extras);
}

/// Box in the local space of its entity. Rotation and scale of the transform are respected.
#[derive(Component, Reflect, Debug, Clone, Default, PartialEq)]
#[reflect(Component)]
#[require(Transform)]
pub struct ZoneVolume {
    /// Center of the box in local space (meters).
    pub center: Vec3,
    /// Half extents in meters (before scaling).
    pub half_extents: Vec3,
    /// With overlapping zones the higher priority wins.
    pub priority: i32,
}

impl ZoneVolume {
    pub fn contains(&self, transform: &GlobalTransform, point: Vec3) -> bool {
        let local = transform.affine().inverse().transform_point3(point) - self.center;
        local.abs().cmple(self.half_extents).all()
    }
}

/// Where a camera samples the atmosphere zones (and keeps its dust and nearby emitters running),
/// when that should not be the camera itself: e.g. a view from far above samples at the player,
/// so the camera gets the mood of the room the player stands in. Without it the camera's own
/// position counts. World coordinates; whoever moves the camera keeps it up to date.
#[derive(Component, Reflect, Debug, Clone, Copy, Default, PartialEq)]
#[reflect(Component)]
pub struct ZoneProbe(pub Vec3);

/// The point at which a camera samples the zones: its [`ZoneProbe`], else its own position.
pub(super) fn probe_point(camera: &GlobalTransform, probe: Option<&ZoneProbe>) -> Vec3 {
    probe.map_or(camera.translation(), |probe| probe.0)
}

/// The highest-priority zone containing `point`.
pub(super) fn zone_at<'a, Z: 'a>(
    zones: impl Iterator<Item = (&'a ZoneVolume, &'a GlobalTransform, &'a Z)>,
    point: Vec3,
) -> Option<&'a Z> {
    zones
        .filter(|(volume, transform, _)| volume.contains(transform, point))
        .max_by_key(|(volume, _, _)| volume.priority)
        .map(|(_, _, zone)| zone)
}

/// Exponential approach: after `secs` seconds about 95 % of the distance is covered.
/// `secs <= 0` jumps immediately.
pub(super) fn approach(current: f32, target: f32, secs: f32, delta: f32) -> f32 {
    if secs <= 0.0 {
        return target;
    }
    // ln(20) ≈ 3: after `secs`, e^-3 ≈ 5 % of the distance remains.
    let mut value = current;
    value.smooth_nudge(&target, 3.0 / secs, delta);
    value
}

#[derive(Deserialize)]
struct ZoneExtras {
    volume: Option<VolumeExtras>,
    #[serde(default)]
    zone_priority: i32,
    exposure_ev100: Option<f32>,
    ambient_color: Option<[f32; 3]>,
    ambient_brightness: Option<f32>,
    ambient_brightness_off: Option<f32>,
    listen: Option<String>,
    light_on: Option<bool>,
    distance_fog_color: Option<[f32; 3]>,
    distance_fog_visibility: Option<f32>,
    distance_fog_sun_scattering: Option<f32>,
    /// `"exponential"` or `"exponential_squared"`.
    distance_fog_falloff: Option<FogCurve>,
    sky_zenith_color: Option<[f32; 3]>,
    sky_horizon_color: Option<[f32; 3]>,
    sky_cloud_color: Option<[f32; 3]>,
    sky_cloud_coverage: Option<f32>,
    sky_stars: Option<f32>,
    particles_dust: Option<f32>,
    grading_temperature: Option<f32>,
    grading_tint: Option<f32>,
    grading_saturation: Option<f32>,
    grading_contrast: Option<f32>,
    grading_shadows_lift: Option<f32>,
    vignette: Option<f32>,
    film_grain: Option<f32>,
}

/// The `volume` key shared by all volume nodes (zones, light probes).
#[derive(Deserialize)]
pub(super) struct VolumeExtras {
    pub shape: String,
    /// Center in the node's local space (meters).
    #[serde(default)]
    pub center: [f32; 3],
    /// Full size in meters.
    pub size: [f32; 3],
}

/// What a node's extras describe, if it is a zone.
#[derive(Debug, PartialEq)]
struct ParsedZone {
    volume: ZoneVolume,
    exposure: Option<f32>,
    ambient: Option<AmbientZone>,
    /// The channel whose lights darken the zone.
    listen: Option<String>,
    distance_fog: Option<DistanceFogZone>,
    sky: Option<SkyZone>,
    dust: Option<DustZone>,
    post: Option<PostZone>,
}

fn parse(json: &str) -> Option<ParsedZone> {
    let extras: ZoneExtras = serde_json::from_str(json).ok()?;
    let volume = extras.volume?;
    let ambient = extras.ambient_brightness.map(|brightness| {
        // upstruct writes colours linear (like material colours).
        let [r, g, b] = extras.ambient_color.unwrap_or([1.0; 3]);
        AmbientZone {
            brightness_off: extras.ambient_brightness_off,
            lit: extras.light_on.unwrap_or(true),
            ..AmbientZone::new(Color::linear_rgb(r, g, b), brightness)
        }
    });
    if extras.ambient_brightness_off.is_some() && ambient.is_none() {
        warn!("`ambient_brightness_off` without `ambient_brightness` ignored");
    }
    // Only the ambient light follows the zone's lights so far.
    let listen = extras
        .listen
        .filter(|channel| !channel.is_empty())
        .filter(|_| ambient.as_ref().is_some_and(|a| a.brightness_off.is_some()));
    // Fog colour is an on-screen colour (fog is applied after exposure).
    let distance_fog = DistanceFogZone {
        color: extras.distance_fog_color.map(Vec3::from),
        visibility: extras.distance_fog_visibility,
        sun_scattering: extras.distance_fog_sun_scattering,
        falloff: extras.distance_fog_falloff,
    };
    let distance_fog = (distance_fog != DistanceFogZone::default()).then_some(distance_fog);
    let sky = SkyZone {
        zenith_color: extras.sky_zenith_color.map(Vec3::from),
        horizon_color: extras.sky_horizon_color.map(Vec3::from),
        cloud_color: extras.sky_cloud_color.map(Vec3::from),
        cloud_coverage: extras.sky_cloud_coverage,
        stars: extras.sky_stars,
    };
    let sky = (sky != SkyZone::default()).then_some(sky);
    let post = PostZone {
        temperature: extras.grading_temperature,
        tint: extras.grading_tint,
        saturation: extras.grading_saturation,
        contrast: extras.grading_contrast,
        shadows_lift: extras.grading_shadows_lift,
        vignette: extras.vignette,
        film_grain: extras.film_grain,
    };
    let post = (post != PostZone::default()).then_some(post);
    if extras.exposure_ev100.is_none()
        && ambient.is_none()
        && distance_fog.is_none()
        && sky.is_none()
        && extras.particles_dust.is_none()
        && post.is_none()
    {
        return None;
    }
    if volume.shape != "box" {
        warn!(
            "Atmosphere zone with unsupported shape `{}` ignored",
            volume.shape
        );
        return None;
    }
    Some(ParsedZone {
        volume: ZoneVolume {
            center: Vec3::from(volume.center),
            half_extents: Vec3::from(volume.size) / 2.0,
            priority: extras.zone_priority,
        },
        exposure: extras.exposure_ev100,
        ambient,
        listen,
        distance_fog,
        sky,
        dust: extras.particles_dust.map(|density| DustZone { density }),
        post,
    })
}

fn zones_from_extras(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>,
) {
    for (entity, extras) in &nodes {
        let Some(zone) = parse(&extras.value) else {
            continue;
        };
        let mut entity = commands.entity(entity);
        entity.insert(zone.volume);
        if let Some(ev100) = zone.exposure {
            entity.insert(ExposureZone { ev100 });
        }
        if let Some(ambient) = zone.ambient {
            entity.insert(ambient);
        }
        if let Some(channel) = zone.listen {
            entity.insert(Listen(channel));
        }
        if let Some(fog) = zone.distance_fog {
            entity.insert(fog);
        }
        if let Some(sky) = zone.sky {
            entity.insert(sky);
        }
        if let Some(dust) = zone.dust {
            entity.insert(dust);
        }
        if let Some(post) = zone.post {
            entity.insert(post);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_zone() {
        let zone = parse(
            r#"{ "volume": { "shape": "box", "center": [0, 1, 0], "size": [8, 2, 6] },
                 "zone_priority": 2, "exposure_ev100": 7.0,
                 "ambient_color": [0.5, 0.25, 0.0], "ambient_brightness": 15.0,
                 "trigger": "lights_out" }"#,
        )
        .unwrap();
        assert_eq!(zone.volume.center, Vec3::Y);
        assert_eq!(zone.volume.half_extents, Vec3::new(4.0, 1.0, 3.0));
        assert_eq!(zone.volume.priority, 2);
        assert_eq!(zone.exposure, Some(7.0));
        let ambient = zone.ambient.unwrap();
        assert_eq!(ambient.color, Color::linear_rgb(0.5, 0.25, 0.0));
        assert_eq!(ambient.brightness, 15.0);
        assert_eq!(ambient.brightness_off, None);
        assert_eq!(zone.listen, None);
    }

    #[test]
    fn zones_darken_with_their_lights() {
        let zone = parse(
            r#"{ "volume": { "shape": "box", "size": [4, 3, 4] },
                 "ambient_brightness": 15.0, "ambient_brightness_off": 0.5,
                 "listen": "keller_licht", "light_on": false }"#,
        )
        .unwrap();
        let ambient = zone.ambient.unwrap();
        assert_eq!(ambient.brightness_off, Some(0.5));
        assert!(!ambient.lit);
        assert_eq!(zone.listen.as_deref(), Some("keller_licht"));

        // Nothing to switch: the zone doesn't listen.
        let zone = parse(
            r#"{ "volume": { "shape": "box", "size": [4, 3, 4] },
                 "ambient_brightness": 15.0, "listen": "keller_licht" }"#,
        )
        .unwrap();
        assert_eq!(zone.listen, None);
    }

    #[test]
    fn post_keys_alone_make_a_zone() {
        let zone = parse(
            r#"{ "volume": { "shape": "box", "size": [4, 3, 4] },
                 "grading_saturation": 0.6, "vignette": 0.5 }"#,
        )
        .unwrap();
        let post = zone.post.unwrap();
        assert_eq!(post.saturation, Some(0.6));
        assert_eq!(post.vignette, Some(0.5));
        assert_eq!(post.film_grain, None);
    }

    #[test]
    fn plain_volumes_and_other_nodes_are_not_zones() {
        // A trigger volume without zone keys belongs to gameplay, not to the atmosphere.
        assert!(
            parse(r#"{ "volume": { "shape": "box", "size": [1, 1, 1] }, "trigger": "x" }"#)
                .is_none()
        );
        assert!(parse(r#"{ "collision": "mesh" }"#).is_none());
        assert!(parse(r#"{ "exposure_ev100": 7.0 }"#).is_none());
    }

    #[test]
    fn volume_respects_center_rotation_and_extents() {
        let volume = ZoneVolume {
            center: Vec3::new(0.0, 0.0, 1.0),
            half_extents: Vec3::new(4.0, 2.0, 1.0),
            priority: 0,
        };
        let transform = GlobalTransform::from(
            Transform::from_xyz(10.0, 0.0, 0.0)
                .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
        );
        // Rotated by 90° around y: local +z points along world +x, local +x along world -z.
        assert!(volume.contains(&transform, Vec3::new(11.5, 0.0, -3.5)));
        assert!(!volume.contains(&transform, Vec3::new(9.5, 0.0, -3.5)));
    }

    #[test]
    fn approach_reaches_about_95_percent_after_secs() {
        let mut value = 0.0;
        for _ in 0..100 {
            value = approach(value, 10.0, 2.0, 0.02);
        }
        assert!((value - 9.5).abs() < 0.1, "{value}");
        assert_eq!(approach(0.0, 10.0, 0.0, 0.016), 10.0);
    }
}
