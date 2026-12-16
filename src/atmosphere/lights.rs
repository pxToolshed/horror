//! Lights from upstruct (glTF `KHR_lights_punctual`) and the shadow budget.
//!
//! Bevy spawns glTF lights as children of their node. upstruct writes the game-specific
//! settings into the node's `extras`:
//!
//! ```json
//! { "shadows": true, "flicker": "fluorescent" }
//! ```
//!
//! - `shadows`: whether the light may cast shadows at all. Whether it currently does is decided
//!   by the shadow budget: only the `max_point_shadows` / `max_spot_shadows` candidates closest
//!   to the camera get shadows (and contact shadows). Directional lights are not budgeted.
//!   Without the key, glTF lights use the defaults below (glTF itself has no shadow field and
//!   Bevy imports every light without shadows); lights spawned in code keep their own setting.
//! - `flicker`: see `flicker`.
//! - `volumetric`: the light scatters in volumetric fog (light cones; shafts while it casts
//!   shadows). Off by default because every volumetric light costs per fog pixel.
//!
//! Corrections to Bevy's glTF light import (checked in `bevy_gltf` 0.20.1):
//! - The glTF spec defines light colours as linear, Bevy reads them as sRGB. The colour is
//!   reinterpreted as linear.
//! - Spot lights get `radius = range`, which turns them into huge area-like lights for
//!   specular highlights. The radius is reset to 0 (punctual, as the spec says).

use bevy::gltf::GltfExtras;
use bevy::light::VolumetricLight;
use bevy::prelude::*;
use serde::Deserialize;

use super::RenderSettings;
use super::flicker::{Flicker, FlickerPattern};

/// A shadow candidate that currently casts shadows only loses its place to another candidate
/// that is at least this much closer (meters). Avoids shadows toggling back and forth.
const BUDGET_HYSTERESIS: f32 = 2.0;

/// Whether a glTF light without a `shadows` key may cast shadows. Spot and directional lights
/// are the typical shadow casters; point lights need six shadow maps each, so they opt in.
const GLTF_DEFAULT_SHADOWS_POINT: bool = false;
const GLTF_DEFAULT_SHADOWS_SPOT: bool = true;
const GLTF_DEFAULT_SHADOWS_DIRECTIONAL: bool = true;

/// Assigns only on change, so Bevy's change detection doesn't fire every frame.
macro_rules! set_if_changed {
    ($field:expr, $value:expr) => {{
        let value = $value;
        if $field != value {
            $field = value;
        }
    }};
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (configure_new_lights, update_shadow_budget).chain());
}

/// The light may cast shadows; the shadow budget decides whether it currently does.
#[derive(Component, Reflect, Debug, Clone, Default)]
#[reflect(Component)]
pub struct ShadowCandidate;

/// Settings from the `extras` of a light's glTF node.
#[derive(Deserialize, Debug, Default, PartialEq)]
struct LightExtras {
    shadows: Option<bool>,
    flicker: Option<FlickerValue>,
    #[serde(default)]
    volumetric: bool,
}

/// `"flicker": "candle"`, or the older `"flicker": true` (= candle).
#[derive(Deserialize, Debug, PartialEq)]
#[serde(untagged)]
enum FlickerValue {
    Enabled(bool),
    Pattern(FlickerPattern),
}

impl FlickerValue {
    fn pattern(&self) -> Option<FlickerPattern> {
        match self {
            Self::Enabled(true) => Some(FlickerPattern::Candle),
            Self::Enabled(false) => None,
            Self::Pattern(pattern) => Some(*pattern),
        }
    }
}

fn parse_extras(json: &str) -> LightExtras {
    serde_json::from_str(json).unwrap_or_else(|error| {
        warn!("Light extras not readable ({error}): {json}");
        LightExtras::default()
    })
}

type NewLight = Or<(Added<PointLight>, Added<SpotLight>, Added<DirectionalLight>)>;

fn configure_new_lights(
    mut commands: Commands,
    mut lights: Query<
        (
            Entity,
            Option<&mut PointLight>,
            Option<&mut SpotLight>,
            Option<&mut DirectionalLight>,
        ),
        NewLight,
    >,
    parents: Query<&ChildOf>,
    extras: Query<&GltfExtras>,
    asset_roots: Query<(), With<WorldAssetRoot>>,
) {
    for (entity, mut point, mut spot, mut directional) in &mut lights {
        let from_gltf = parents
            .iter_ancestors(entity)
            .any(|ancestor| asset_roots.contains(ancestor));
        let hints = parents
            .get(entity)
            .ok()
            .and_then(|child_of| extras.get(child_of.parent()).ok())
            .map(|extras| parse_extras(&extras.value))
            .unwrap_or_default();

        // Shadow setting when the extras don't say: type default for glTF, else as spawned.
        let default_shadows = if let Some(light) = point.as_deref_mut() {
            if from_gltf {
                light.color = reinterpret_as_linear(light.color);
                GLTF_DEFAULT_SHADOWS_POINT
            } else {
                light.shadow_maps_enabled
            }
        } else if let Some(light) = spot.as_deref_mut() {
            if from_gltf {
                light.color = reinterpret_as_linear(light.color);
                light.radius = 0.0;
                GLTF_DEFAULT_SHADOWS_SPOT
            } else {
                light.shadow_maps_enabled
            }
        } else if let Some(light) = directional.as_deref_mut() {
            if from_gltf {
                light.color = reinterpret_as_linear(light.color);
                GLTF_DEFAULT_SHADOWS_DIRECTIONAL
            } else {
                light.shadow_maps_enabled
            }
        } else {
            continue;
        };

        let mut light = commands.entity(entity);
        if hints.shadows.unwrap_or(default_shadows) {
            light.insert(ShadowCandidate);
        }
        if hints.volumetric {
            light.insert(VolumetricLight);
        }
        if let Some(pattern) = hints.flicker.as_ref().and_then(FlickerValue::pattern) {
            light.insert(Flicker::new(pattern, entity));
        }
    }
}

/// Bevy's glTF loader reads the (linear) light colour as sRGB; use the same numbers as linear.
fn reinterpret_as_linear(color: Color) -> Color {
    let srgb = color.to_srgba();
    Color::linear_rgba(srgb.red, srgb.green, srgb.blue, srgb.alpha)
}

fn update_shadow_budget(
    settings: Res<RenderSettings>,
    camera: Query<&GlobalTransform, With<Camera3d>>,
    mut points: Query<(&GlobalTransform, &mut PointLight), With<ShadowCandidate>>,
    mut spots: Query<(&GlobalTransform, &mut SpotLight), With<ShadowCandidate>>,
    mut directionals: Query<&mut DirectionalLight, With<ShadowCandidate>>,
) {
    let Some(camera) = camera.iter().next() else {
        return;
    };
    let eye = camera.translation();
    let shadows = &settings.shadows;

    let point_scores: Vec<f32> = points
        .iter()
        .map(|(t, l)| score(eye, t, l.range, l.shadow_maps_enabled))
        .collect();
    let enabled = pick_nearest(&point_scores, shadows.max_point_shadows);
    for ((_, mut light), on) in points.iter_mut().zip(enabled) {
        set_if_changed!(light.shadow_maps_enabled, on);
        set_if_changed!(light.contact_shadows_enabled, on && shadows.contact_shadows);
    }

    let spot_scores: Vec<f32> = spots
        .iter()
        .map(|(t, l)| score(eye, t, l.range, l.shadow_maps_enabled))
        .collect();
    let enabled = pick_nearest(&spot_scores, shadows.max_spot_shadows);
    for ((_, mut light), on) in spots.iter_mut().zip(enabled) {
        set_if_changed!(light.shadow_maps_enabled, on);
        set_if_changed!(light.contact_shadows_enabled, on && shadows.contact_shadows);
    }

    for mut light in &mut directionals {
        set_if_changed!(light.shadow_maps_enabled, true);
        set_if_changed!(light.contact_shadows_enabled, shadows.contact_shadows);
    }
}

/// Lower = more deserving of a shadow: distance from the camera to the light's reach.
fn score(eye: Vec3, transform: &GlobalTransform, range: f32, currently_on: bool) -> f32 {
    let distance = eye.distance(transform.translation());
    let to_reach = (distance - range).max(0.0);
    // Tie-break by distance so the closest light wins among lights that all reach the camera.
    let base = to_reach + distance * 0.01;
    if currently_on {
        base - BUDGET_HYSTERESIS
    } else {
        base
    }
}

/// For each score whether it is among the `budget` lowest.
fn pick_nearest(scores: &[f32], budget: usize) -> Vec<bool> {
    let mut order: Vec<usize> = (0..scores.len()).collect();
    order.sort_by(|&a, &b| scores[a].total_cmp(&scores[b]));
    let mut enabled = vec![false; scores.len()];
    for &index in order.iter().take(budget) {
        enabled[index] = true;
    }
    enabled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shadow_and_flicker_extras() {
        let hints = parse_extras(
            r#"{ "shadows": false, "flicker": "fluorescent", "volumetric": true, "x": 1 }"#,
        );
        assert_eq!(hints.shadows, Some(false));
        assert!(hints.volumetric);
        assert_eq!(
            hints.flicker.and_then(|f| f.pattern()),
            Some(FlickerPattern::Fluorescent)
        );
        let legacy = parse_extras(r#"{ "flicker": true }"#);
        assert_eq!(
            legacy.flicker.and_then(|f| f.pattern()),
            Some(FlickerPattern::Candle)
        );
        assert_eq!(
            parse_extras(r#"{ "collision": "mesh" }"#),
            LightExtras::default()
        );
    }

    #[test]
    fn budget_takes_the_nearest_lights() {
        assert_eq!(
            pick_nearest(&[5.0, 1.0, 3.0, 0.5], 2),
            [false, true, false, true]
        );
        assert_eq!(pick_nearest(&[1.0, 2.0], 5), [true, true]);
        assert_eq!(pick_nearest(&[1.0, 2.0], 0), [false, false]);
    }

    #[test]
    fn active_shadow_keeps_its_place_unless_clearly_beaten() {
        let at = |z: f32| GlobalTransform::from_xyz(0.0, 0.0, z);
        // Both lights reach the camera; the active one is 1 m farther away but keeps the shadow.
        let active = score(Vec3::ZERO, &at(4.0), 10.0, true);
        let newcomer = score(Vec3::ZERO, &at(3.0), 10.0, false);
        assert!(active < newcomer);
    }

    #[test]
    fn gltf_light_colour_is_reinterpreted_as_linear() {
        let color = reinterpret_as_linear(Color::srgb(0.5, 0.25, 1.0)).to_linear();
        assert_eq!((color.red, color.green, color.blue), (0.5, 0.25, 1.0));
    }

    #[test]
    fn gltf_lights_without_shadow_key_use_type_defaults() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, configure_new_lights);
        let world = app.world_mut();
        let root = world.spawn(WorldAssetRoot::default()).id();
        let spawn_in_node = |world: &mut World, light: fn(&mut EntityWorldMut)| {
            let node = world.spawn(ChildOf(root)).id();
            let mut entity = world.spawn(ChildOf(node));
            light(&mut entity);
            entity.id()
        };
        let spot = spawn_in_node(world, |e| {
            e.insert(SpotLight::default());
        });
        let point = spawn_in_node(world, |e| {
            e.insert(PointLight::default());
        });
        let opted_in_point = spawn_in_node(world, |e| {
            e.insert(PointLight::default());
        });
        let node = world
            .entity(opted_in_point)
            .get::<ChildOf>()
            .unwrap()
            .parent();
        world.entity_mut(node).insert(GltfExtras {
            value: r#"{ "shadows": true }"#.into(),
        });
        // Spawned in code, outside of glTF: keeps its own (off) setting.
        let code_spot = world.spawn(SpotLight::default()).id();
        app.update();

        let world = app.world();
        let candidate = |entity: Entity| world.entity(entity).contains::<ShadowCandidate>();
        assert!(candidate(spot));
        assert!(!candidate(point));
        assert!(candidate(opted_in_point));
        assert!(!candidate(code_spot));
    }
}
