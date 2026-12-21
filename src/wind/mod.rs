//! Wind: one field that cloth, flags and spring bones move in.
//!
//! - The level's wind blows everywhere no wind zone says otherwise: the level's `level_wind`
//!   key (m/s, on any node of the level, like `sky_texture`), else `velocity` in
//!   `assets/settings/wind.ron`. A zone volume from upstruct with `zone_wind` replaces it inside (`[0, 0, 0]`
//!   = still air, e.g. a closed room; a draughty corridor gets its own). Overlapping zones:
//!   the higher `zone_priority` wins, like the atmosphere zones.
//! - Random gusts swell the wind now and then (`gusts` in the settings), turbulence keeps it
//!   from being perfectly steady. Gusts scale the wind, so still air stays still.
//! - Gameplay can blow on purpose: `commands.trigger(WindGust { velocity, duration })` adds a
//!   gust everywhere, also in still rooms (a curtain that suddenly billows).
//! - [`WindField::at`] gives the wind at a point (m/s, world). `cloth` moves meshes tagged with
//!   `wind: cloth` or `flag` in a vertex shader; the spring bones (`springs`) read the field too.
//!   `plants` bends meshes tagged with `wind: plant` (scattered grass, reeds) in a shared
//!   shader that reads the level's wind, gusts and turbulence but no zones.
//!
//! ```json
//! { "volume": { "shape": "box", "center": [0, 1, 0], "size": [8, 3, 6] },
//!   "zone_priority": 1, "zone_wind": [0, 0, 0] }
//! ```

use bevy::ecs::system::SystemParam;
use bevy::gltf::GltfExtras;
use bevy::prelude::*;
use serde::Deserialize;

mod cloth;
mod plants;
mod settings;

pub use settings::WindSettings;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((settings::plugin, cloth::plugin, plants::plugin))
        .init_resource::<Wind>()
        .add_observer(start_gust)
        .add_systems(Update, (wind_zones_from_extras, update_wind).chain());
}

/// The wind of the level this node belongs to (upstruct's `level_wind`, m/s, world). Goes away
/// with the level.
#[derive(Component, Reflect, Debug, Clone, Copy, Default, PartialEq)]
#[reflect(Component)]
pub struct LevelWind(pub Vec3);

/// The wind right now, before zones and turbulence (see [`WindField`]).
#[derive(Resource, Reflect, Debug, Clone, Default, PartialEq)]
#[reflect(Resource)]
pub struct Wind {
    /// The level's wind: its `level_wind`, else the settings (m/s, world).
    pub level: Vec3,
    /// Factor of the random gusts on the level and zone wind (1 = no gust).
    pub gust_factor: f32,
    /// Sum of the gameplay gusts ([`WindGust`]) right now (m/s, world).
    pub gust_velocity: Vec3,
    /// Turbulence from the settings (0 = steady).
    pub turbulence: f32,
    /// Seconds the wind has been blowing (virtual time), for the cloth shader.
    pub time: f32,
    /// Seconds until the next random gust starts.
    next_gust: f32,
    /// The random gust blowing now: (age in s, duration in s, strength).
    gust: Option<(f32, f32, f32)>,
    /// Gameplay gusts blowing now: (age in s, duration in s, peak velocity).
    gusts: Vec<(f32, f32, Vec3)>,
}

/// Blows a gust everywhere, also where the air is still: the wind grows to `velocity` (m/s,
/// world, added to the wind there) and fades again over `duration` seconds.
#[derive(Event, Debug, Clone, Copy, PartialEq)]
pub struct WindGust {
    pub velocity: Vec3,
    pub duration: f32,
}

/// A box volume from upstruct with its own wind (`zone_wind`).
#[derive(Component, Reflect, Debug, Clone, Default, PartialEq)]
#[reflect(Component)]
#[require(Transform)]
pub struct WindZone {
    /// The wind inside (m/s, world).
    pub velocity: Vec3,
    /// Centre of the box in local space (metres).
    pub center: Vec3,
    /// Half extents in metres (before scaling).
    pub half_extents: Vec3,
    /// With overlapping zones the higher priority wins.
    pub priority: i32,
}

impl WindZone {
    fn contains(&self, transform: &GlobalTransform, point: Vec3) -> bool {
        let local = transform.affine().inverse().transform_point3(point) - self.center;
        local.abs().cmple(self.half_extents).all()
    }
}

/// Reads the wind at a point: zones, gusts and turbulence included.
#[derive(SystemParam)]
pub struct WindField<'w, 's> {
    wind: Res<'w, Wind>,
    zones: Query<'w, 's, (&'static WindZone, &'static GlobalTransform)>,
}

impl WindField<'_, '_> {
    /// The wind at `point` (m/s, world).
    pub fn at(&self, point: Vec3) -> Vec3 {
        let zone = self
            .zones
            .iter()
            .filter(|(zone, transform)| zone.contains(transform, point))
            .max_by_key(|(zone, _)| zone.priority)
            .map(|(zone, _)| zone.velocity);
        let base = zone.unwrap_or(self.wind.level) * self.wind.gust_factor;
        base * turbulence(self.wind.turbulence, self.wind.time, point) + self.wind.gust_velocity
    }

    /// Seconds the wind has been blowing (virtual time).
    pub fn time(&self) -> f32 {
        self.wind.time
    }
}

/// Factor around 1 that wanders slowly with time and place (`amount` 0 = always 1).
/// `assets/shaders/wind_plant.wesl` repeats this formula: change both together.
fn turbulence(amount: f32, time: f32, point: Vec3) -> f32 {
    let phase = point.x * 0.13 + point.z * 0.11;
    let wander = (time * 0.71 + phase).sin() * 0.6 + (time * 1.93 + phase * 2.3).sin() * 0.4;
    (1.0 + amount * 0.4 * wander).max(0.0)
}

/// Swell of a gust over its life: 0 at the start and end, 1 in the middle.
fn gust_envelope(age: f32, duration: f32) -> f32 {
    if duration <= 0.0 || !(0.0..=duration).contains(&age) {
        return 0.0;
    }
    (std::f32::consts::PI * age / duration).sin().powi(2)
}

fn start_gust(gust: On<WindGust>, mut wind: ResMut<Wind>) {
    if gust.duration > 0.0 {
        wind.gusts.push((0.0, gust.duration, gust.velocity));
    }
}

fn update_wind(
    time: Res<Time>,
    settings: Res<WindSettings>,
    levels: Query<&LevelWind>,
    mut wind: ResMut<Wind>,
) {
    let delta = time.delta_secs();
    let wind = wind.as_mut();
    wind.time += delta;
    wind.level = levels
        .iter()
        .next()
        .map_or(Vec3::from(settings.velocity), |level| level.0);
    wind.turbulence = settings.turbulence;

    // Random gusts: one at a time, the next one after a random pause.
    let gusts = &settings.gusts;
    if let Some((age, duration, _)) = &mut wind.gust {
        *age += delta;
        if *age > *duration {
            wind.gust = None;
        }
    } else if gusts.strength > 0.0 && gusts.duration > 0.0 {
        wind.next_gust -= delta;
        if wind.next_gust <= 0.0 {
            let [min, max] = gusts.every;
            wind.next_gust = min.max(0.0) + rand_unit(wind.time) * (max - min).max(0.0);
            wind.gust = Some((0.0, gusts.duration, gusts.strength));
        }
    }
    wind.gust_factor = 1.0
        + wind.gust.map_or(0.0, |(age, duration, strength)| {
            strength * gust_envelope(age, duration)
        });

    // Gameplay gusts.
    for (age, _, _) in &mut wind.gusts {
        *age += delta;
    }
    wind.gusts.retain(|(age, duration, _)| age <= duration);
    wind.gust_velocity = wind
        .gusts
        .iter()
        .map(|&(age, duration, velocity)| velocity * gust_envelope(age, duration))
        .sum();
}

/// A number in 0..1 from `seed` (no RNG crate needed for gust pauses).
fn rand_unit(seed: f32) -> f32 {
    ((seed * 12.9898).sin() * 43_758.547).fract().abs()
}

#[derive(Deserialize)]
struct LevelWindExtras {
    level_wind: Option<[f32; 3]>,
}

#[derive(Deserialize)]
struct WindZoneExtras {
    volume: Option<VolumeExtras>,
    #[serde(default)]
    zone_priority: i32,
    zone_wind: Option<[f32; 3]>,
}

#[derive(Deserialize)]
struct VolumeExtras {
    shape: String,
    #[serde(default)]
    center: [f32; 3],
    size: [f32; 3],
}

/// The wind zone a node's extras describe, if any.
fn parse_zone(json: &str) -> Option<WindZone> {
    let extras: WindZoneExtras = serde_json::from_str(json).ok()?;
    let velocity = extras.zone_wind?;
    let Some(volume) = extras.volume else {
        warn!("`zone_wind` on a node without a volume ignored: {json}");
        return None;
    };
    if volume.shape != "box" {
        warn!(
            "Wind zone with unsupported shape `{}` ignored",
            volume.shape
        );
        return None;
    }
    Some(WindZone {
        velocity: Vec3::from(velocity),
        center: Vec3::from(volume.center),
        half_extents: Vec3::from(volume.size) / 2.0,
        priority: extras.zone_priority,
    })
}

fn wind_zones_from_extras(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Changed<GltfExtras>>,
) {
    for (entity, extras) in &nodes {
        if let Some(zone) = parse_zone(&extras.value) {
            commands.entity(entity).insert(zone);
        }
        if let Ok(LevelWindExtras {
            level_wind: Some(velocity),
        }) = serde_json::from_str(&extras.value)
        {
            commands
                .entity(entity)
                .insert(LevelWind(Vec3::from(velocity)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_wind_zone() {
        let zone = parse_zone(
            r#"{ "volume": { "shape": "box", "center": [0, 1, 0], "size": [4, 2, 6] },
                 "zone_priority": 2, "zone_wind": [1.5, 0, 0], "exposure_ev100": 7 }"#,
        )
        .unwrap();
        assert_eq!(zone.velocity, Vec3::new(1.5, 0.0, 0.0));
        assert_eq!(zone.half_extents, Vec3::new(2.0, 1.0, 3.0));
        assert_eq!(zone.priority, 2);
        assert!(parse_zone(r#"{ "volume": { "shape": "box", "size": [1, 1, 1] } }"#).is_none());
    }

    #[test]
    fn gusts_swell_and_fade() {
        assert_eq!(gust_envelope(0.0, 2.0), 0.0);
        assert!((gust_envelope(1.0, 2.0) - 1.0).abs() < 1e-6);
        assert!(gust_envelope(2.0, 2.0) < 1e-6);
        assert_eq!(gust_envelope(3.0, 2.0), 0.0);
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<WindSettings>()
            .init_resource::<Wind>()
            .add_observer(start_gust)
            .add_systems(Update, (wind_zones_from_extras, update_wind).chain());
        app
    }

    fn wind_at(app: &mut App, point: Vec3) -> Vec3 {
        app.world_mut()
            .run_system_once(move |field: WindField| field.at(point))
            .unwrap()
    }

    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn zones_replace_the_level_wind() {
        let mut app = app();
        {
            let mut settings = app.world_mut().resource_mut::<WindSettings>();
            settings.velocity = [2.0, 0.0, 0.0];
            settings.turbulence = 0.0;
            settings.gusts.strength = 0.0;
        }
        app.world_mut().spawn((
            WindZone {
                velocity: Vec3::ZERO,
                center: Vec3::ZERO,
                half_extents: Vec3::splat(1.0),
                priority: 0,
            },
            GlobalTransform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
        ));
        app.update();
        assert_eq!(wind_at(&mut app, Vec3::ZERO), Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(wind_at(&mut app, Vec3::new(10.0, 0.5, 0.0)), Vec3::ZERO);
    }

    #[test]
    fn a_level_brings_its_own_wind() {
        let mut app = app();
        {
            let mut settings = app.world_mut().resource_mut::<WindSettings>();
            settings.velocity = [2.0, 0.0, 0.0];
            settings.turbulence = 0.0;
            settings.gusts.strength = 0.0;
        }
        let level = app
            .world_mut()
            .spawn(GltfExtras {
                value: r#"{ "level_wind": [0, 0, 7] }"#.to_owned(),
            })
            .id();
        app.update();
        app.update();
        assert_eq!(wind_at(&mut app, Vec3::ZERO), Vec3::new(0.0, 0.0, 7.0));
        app.world_mut().entity_mut(level).despawn();
        app.update();
        assert_eq!(wind_at(&mut app, Vec3::ZERO), Vec3::new(2.0, 0.0, 0.0));
    }

    #[test]
    fn a_gameplay_gust_reaches_still_air() {
        let mut app = app();
        {
            let mut settings = app.world_mut().resource_mut::<WindSettings>();
            settings.velocity = [0.0; 3];
            settings.gusts.strength = 0.0;
        }
        app.world_mut().trigger(WindGust {
            velocity: Vec3::X * 4.0,
            duration: 1.0,
        });
        // Let some time pass so the gust has swollen.
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_millis(60));
            app.update();
        }
        assert!(wind_at(&mut app, Vec3::ZERO).x > 0.0);
    }
}
