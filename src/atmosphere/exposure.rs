//! Belichtung pro Zone mit weicher Überblendung.
//!
//! Jede 3D-Kamera bekommt eine [`ExposureAdaptation`]. Steht die Kamera in einer
//! [`ExposureZone`], gilt deren Belichtung, sonst `exposure.default_ev100` aus den
//! Render-Einstellungen. Beim Wechsel blendet die Belichtung über einige Sekunden um,
//! nach hell schneller als nach dunkel. Das wirkt wie Augenanpassung, ist aber vollständig
//! durch Zonen und Einstellungen bestimmt (keine automatische Helligkeitsmessung).
//!
//! Zonen kommen später als `extras` aus upstruct; bis dahin lassen sie sich per Code oder
//! über BRP spawnen.

use bevy::camera::Exposure;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::RenderSettings;

/// Ab diesem Abstand (in EV) gilt die Anpassung als abgeschlossen.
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

/// Quaderförmiger Bereich mit eigener Belichtung, zentriert auf den eigenen Ursprung
/// (Drehung und Skalierung des Transforms werden berücksichtigt).
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[require(Transform)]
pub struct ExposureZone {
    /// Belichtung in dieser Zone. Höher = dunkleres Bild.
    pub ev100: f32,
    /// Halbe Kantenlängen in Metern (vor Skalierung).
    pub half_extents: Vec3,
    /// Bei überlappenden Zonen gewinnt die höhere Priorität.
    pub priority: i32,
}

impl ExposureZone {
    fn contains(&self, zone_transform: &GlobalTransform, point: Vec3) -> bool {
        let local = zone_transform.affine().inverse().transform_point3(point);
        local.abs().cmple(self.half_extents).all()
    }
}

/// Aktueller Stand der Belichtungsanpassung einer Kamera.
#[derive(Component, Reflect, Debug, Clone, Default)]
#[reflect(Component)]
#[require(Exposure)]
pub struct ExposureAdaptation {
    /// Belichtung, die gerade angewendet wird.
    pub current_ev100: f32,
    /// Belichtung, auf die sich die Kamera zubewegt.
    pub target_ev100: f32,
    /// Erst nach dem ersten Frame gesetzt; davor springt die Belichtung direkt aufs Ziel.
    initialized: bool,
}

impl ExposureAdaptation {
    pub fn is_settled(&self) -> bool {
        (self.current_ev100 - self.target_ev100).abs() < SETTLED_EV
    }
}

fn pick_target_exposure(
    settings: Res<RenderSettings>,
    zones: Query<(&ExposureZone, &GlobalTransform)>,
    mut cameras: Query<(&GlobalTransform, &mut ExposureAdaptation)>,
) {
    for (camera_transform, mut adaptation) in &mut cameras {
        let position = camera_transform.translation();
        let zone = zones
            .iter()
            .filter(|(zone, transform)| zone.contains(transform, position))
            .max_by_key(|(zone, _)| zone.priority);
        let target = zone.map_or(settings.exposure.default_ev100, |(zone, _)| zone.ev100);
        adaptation.target_ev100 = target;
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
            // Höherer EV-Zielwert = hellere Umgebung.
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

/// Exponentielle Annäherung: nach `secs` Sekunden sind ca. 95 % des Abstands geschafft.
/// `secs <= 0` springt sofort.
fn approach(current: f32, target: f32, secs: f32, delta: f32) -> f32 {
    if secs <= 0.0 {
        return target;
    }
    // ln(20) ≈ 3: nach `secs` bleibt e^-3 ≈ 5 % des Abstands übrig.
    let mut value = current;
    value.smooth_nudge(&target, 3.0 / secs, delta);
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_respects_rotation_and_extents() {
        let zone = ExposureZone {
            ev100: 7.0,
            half_extents: Vec3::new(4.0, 2.0, 1.0),
            priority: 0,
        };
        let transform = GlobalTransform::from(
            Transform::from_xyz(10.0, 0.0, 0.0)
                .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
        );
        // Um 90° gedreht: die lange Seite (x = 4) zeigt jetzt entlang z.
        assert!(zone.contains(&transform, Vec3::new(10.0, 0.0, 3.5)));
        assert!(!zone.contains(&transform, Vec3::new(13.5, 0.0, 0.0)));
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

    #[test]
    fn camera_blends_into_zone_exposure() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .init_resource::<RenderSettings>()
            .add_plugins(plugin);

        let camera = app.world_mut().spawn(Camera3d::default()).id();
        app.update();
        let default_ev = RenderSettings::default().exposure.default_ev100;
        assert_eq!(
            app.world().get::<Exposure>(camera).unwrap().ev100,
            default_ev
        );

        app.world_mut().spawn(ExposureZone {
            ev100: 5.0,
            half_extents: Vec3::splat(5.0),
            priority: 0,
        });
        app.update();
        let adaptation = app.world().get::<ExposureAdaptation>(camera).unwrap();
        assert_eq!(adaptation.target_ev100, 5.0);
        assert!(
            adaptation.current_ev100 > 5.0,
            "soll überblenden, nicht springen"
        );
    }
}
