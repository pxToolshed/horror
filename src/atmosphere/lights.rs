//! Lights from upstruct (glTF `KHR_lights_punctual`) and the shadow budget.
//!
//! Bevy spawns glTF lights as children of their node. upstruct writes the game-specific
//! settings into the node's `extras`:
//!
//! ```json
//! { "shadows": true, "flicker": "fluorescent" }
//! ```
//!
//! Each key may also sit on an ancestor of the light node: the value on the light node wins,
//! else the nearest ancestor that has the key. upstruct writes an instance's own properties on
//! the instance node, so levels put e.g. `flicker` on a lamp component's root and override it
//! per instance.
//!
//! - `shadows`: whether the light may cast shadows at all. Whether it currently does is decided
//!   by the shadow budget: only the `max_point_shadows` / `max_spot_shadows` candidates closest
//!   to the camera get shadows (and contact shadows). Directional lights are not budgeted.
//!   Without the key, glTF lights use the defaults below (glTF itself has no shadow field and
//!   Bevy imports every light without shadows); lights spawned in code keep their own setting.
//! - `flicker`: see `flicker`.
//! - `listen`, `light_on`, `light_transition`: the lamp goes on and off with signals, see `lamps`.
//! - `volumetric`: the light glows in the fog: a soft cone for spot lights, a halo for point
//!   lights (see `glows`), and it scatters in Bevy's volumetric fog where that is on. Off by
//!   default. `volumetric_strength` scales the glow (1 = as the light says).
//!
//! Corrections to Bevy's glTF light import (checked in `bevy_gltf` 0.20.1):
//! - The glTF spec defines light colours as linear, Bevy reads them as sRGB. The colour is
//!   reinterpreted as linear.
//! - Spot lights get `radius = range`, which turns them into huge area-like lights for
//!   specular highlights. The radius is reset to 0 (punctual, as the spec says).
//!
//! Light clustering (checked in `bevy_light`/`bevy_pbr` 0.20.1): by default the clusters end
//! where the farthest light's range ends, but never before the first depth slice (5 m). In a
//! small room every light ends closer than that, so the first and the last slice share one
//! depth, the cluster factors become infinite and GPU clustering can drop lights whose centre is
//! off screen (a lamp just outside the view stops lighting the wall in front of the camera).
//! Every 3D camera therefore gets a fixed far plane for its clusters, see [`cluster_config`].
//!
//! Shadow views (checked in `bevy_pbr` 0.20.1): Bevy removes a point or spot light's shadow views
//! only while it still extracts the light. A light that is hidden or leaves the view while it
//! casts a shadow keeps them, and they are rendered every frame for nothing. See
//! [`remove_stale_shadow_views`].

use bevy::gltf::GltfExtras;
use bevy::light::VolumetricLight;
use bevy::light::cluster::{ClusterConfig, ClusterFarZMode, ClusterZConfig};
use bevy::pbr::{ExtractedPointLight, PointAndSpotLightViewEntities};
use bevy::prelude::*;
use bevy::render::{Render, RenderApp, RenderSystems};
use serde::Deserialize;

use super::RenderSettings;
use super::flicker::{Flicker, FlickerPattern};
use super::glows::GlowStrength;
use super::lamps::{Lamp, LampSwitch, LampTransition};
use crate::signals::Listen;

/// A shadow candidate that currently casts shadows only loses its place to another candidate
/// that is at least this much closer (meters). Avoids shadows toggling back and forth.
const BUDGET_HYSTERESIS: f32 = 2.0;

/// Whether a glTF light without a `shadows` key may cast shadows. Spot and directional lights
/// are the typical shadow casters; point lights need six shadow maps each, so they opt in.
const GLTF_DEFAULT_SHADOWS_POINT: bool = false;
const GLTF_DEFAULT_SHADOWS_SPOT: bool = true;
const GLTF_DEFAULT_SHADOWS_DIRECTIONAL: bool = true;

/// Far end of the light clusters (meters from the camera). Lights farther away than this light
/// nothing; the distance fog hides everything long before. Must stay above Bevy's first
/// depth slice (5 m) so the slices never collapse.
const CLUSTER_FAR_Z: f32 = 100.0;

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
    app.register_required_components_with::<Camera3d, ClusterConfig>(cluster_config)
        .add_systems(Update, (configure_new_lights, update_shadow_budget).chain());
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.add_systems(
            Render,
            remove_stale_shadow_views.in_set(RenderSystems::PrepareAssets),
        );
    }
}

/// Removes the shadow views of lights that are no longer extracted (see the module docs). Bevy's
/// own observer despawns the views with the component, and the component comes back with the
/// light.
fn remove_stale_shadow_views(
    mut commands: Commands,
    lights: Query<
        Entity,
        (
            With<PointAndSpotLightViewEntities>,
            Without<ExtractedPointLight>,
        ),
    >,
) {
    for light in &lights {
        commands
            .entity(light)
            .remove::<PointAndSpotLightViewEntities>();
    }
}

/// Bevy's default cluster layout with a fixed far plane instead of one that follows the
/// lights' ranges (see the module docs).
fn cluster_config() -> ClusterConfig {
    let ClusterConfig::FixedZ {
        total,
        z_slices,
        dynamic_resizing,
        z_config,
    } = ClusterConfig::default()
    else {
        unreachable!("Bevy's default cluster config is FixedZ");
    };
    ClusterConfig::FixedZ {
        total,
        z_slices,
        dynamic_resizing,
        z_config: ClusterZConfig {
            far_z_mode: ClusterFarZMode::Constant(CLUSTER_FAR_Z),
            ..z_config
        },
    }
}

/// The light may cast shadows; the shadow budget decides whether it currently does.
#[derive(Component, Reflect, Debug, Clone, Default)]
#[reflect(Component)]
pub struct ShadowCandidate;

/// Settings from the `extras` of a light's glTF node (or its ancestors).
#[derive(Deserialize, Debug, Default, PartialEq)]
struct LightExtras {
    shadows: Option<bool>,
    flicker: Option<FlickerValue>,
    volumetric: Option<bool>,
    volumetric_strength: Option<f32>,
    listen: Option<String>,
    light_on: Option<bool>,
    light_transition: Option<LampTransition>,
}

impl LightExtras {
    /// Takes every key that is still unset from `farther` (a node higher up).
    fn inherit(&mut self, farther: Self) {
        self.shadows = self.shadows.or(farther.shadows);
        self.flicker = self.flicker.take().or(farther.flicker);
        self.volumetric = self.volumetric.or(farther.volumetric);
        self.volumetric_strength = self.volumetric_strength.or(farther.volumetric_strength);
        self.listen = self.listen.take().or(farther.listen);
        self.light_on = self.light_on.or(farther.light_on);
        self.light_transition = self.light_transition.or(farther.light_transition);
    }
}

/// Light settings resolved over the light node and its ancestors (nearest value wins).
#[derive(Debug, Default)]
struct ResolvedLight {
    extras: LightExtras,
    /// Node that carries the `flicker` value.
    flicker_node: Option<Entity>,
    /// Node that carries the `listen` value.
    listen_node: Option<Entity>,
}

fn resolve_light_extras(
    light: Entity,
    parents: &Query<&ChildOf>,
    extras: &Query<&GltfExtras>,
    asset_roots: &Query<(), With<WorldAssetRoot>>,
) -> ResolvedLight {
    let mut resolved = ResolvedLight::default();
    for node in parents.iter_ancestors(light) {
        if asset_roots.contains(node) {
            break;
        }
        let Ok(node_extras) = extras.get(node) else {
            continue;
        };
        let found = parse_extras(&node_extras.value);
        if resolved.extras.flicker.is_none() && found.flicker.is_some() {
            resolved.flicker_node = Some(node);
        }
        if resolved.extras.listen.is_none() && found.listen.is_some() {
            resolved.listen_node = Some(node);
        }
        resolved.extras.inherit(found);
    }
    resolved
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

pub(super) fn configure_new_lights(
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
        let ResolvedLight {
            extras: hints,
            flicker_node,
            listen_node,
        } = resolve_light_extras(entity, &parents, &extras, &asset_roots);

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
        if hints.volumetric.unwrap_or(false) {
            light.insert(VolumetricLight);
            if let Some(strength) = hints.volumetric_strength {
                light.insert(GlowStrength(strength.max(0.0)));
            }
        }
        let flicker = hints.flicker.as_ref().and_then(FlickerValue::pattern);
        let listen = hints.listen.filter(|channel| !channel.is_empty());
        if flicker.is_none() && listen.is_none() {
            continue;
        }
        // Key above the light node: that node is the lamp whose glow follows the light.
        let light_node = parents.get(entity).ok().map(ChildOf::parent);
        let key_node = if flicker.is_some() {
            flicker_node
        } else {
            listen_node
        };
        let on = listen.is_none() || hints.light_on.unwrap_or(true);
        light.insert(Lamp {
            node: key_node.filter(|node| Some(*node) != light_node),
            power: if on { 1.0 } else { 0.0 },
            ..default()
        });
        if let Some(pattern) = flicker {
            light.insert(Flicker::new(pattern, entity));
        }
        if let Some(channel) = listen {
            light.insert((
                Listen(channel),
                LampSwitch::new(on, hints.light_transition.unwrap_or_default()),
            ));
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
    mut points: Query<
        (
            &GlobalTransform,
            &mut PointLight,
            &Visibility,
            Option<&Lamp>,
        ),
        With<ShadowCandidate>,
    >,
    mut spots: Query<
        (&GlobalTransform, &mut SpotLight, &Visibility, Option<&Lamp>),
        With<ShadowCandidate>,
    >,
    mut directionals: Query<&mut DirectionalLight, With<ShadowCandidate>>,
) {
    let Some(camera) = camera.iter().next() else {
        return;
    };
    let eye = camera.translation();
    let shadows = &settings.shadows;

    let point_scores: Vec<f32> = points
        .iter()
        .map(|(t, l, v, lamp)| score(eye, t, l.range, l.shadow_maps_enabled, lights_up(v, lamp)))
        .collect();
    let enabled = pick_nearest(&point_scores, shadows.max_point_shadows);
    for ((_, mut light, _, _), on) in points.iter_mut().zip(enabled) {
        set_if_changed!(light.shadow_maps_enabled, on);
        set_if_changed!(light.contact_shadows_enabled, on && shadows.contact_shadows);
    }

    let spot_scores: Vec<f32> = spots
        .iter()
        .map(|(t, l, v, lamp)| score(eye, t, l.range, l.shadow_maps_enabled, lights_up(v, lamp)))
        .collect();
    let enabled = pick_nearest(&spot_scores, shadows.max_spot_shadows);
    for ((_, mut light, _, _), on) in spots.iter_mut().zip(enabled) {
        set_if_changed!(light.shadow_maps_enabled, on);
        set_if_changed!(light.contact_shadows_enabled, on && shadows.contact_shadows);
    }

    for mut light in &mut directionals {
        set_if_changed!(light.shadow_maps_enabled, true);
        set_if_changed!(light.contact_shadows_enabled, shadows.contact_shadows);
    }
}

/// Whether a light shines at all: neither hidden (e.g. an NPC light switched off by its budget)
/// nor a lamp switched off (see `lamps`).
fn lights_up(visibility: &Visibility, lamp: Option<&Lamp>) -> bool {
    *visibility != Visibility::Hidden && lamp.is_none_or(|lamp| lamp.power > 0.0)
}

/// Lower = more deserving of a shadow: distance from the camera to the light's reach. A light
/// that doesn't light up gets none.
fn score(eye: Vec3, transform: &GlobalTransform, range: f32, currently_on: bool, lit: bool) -> f32 {
    if !lit {
        return f32::INFINITY;
    }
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
        enabled[index] = scores[index].is_finite();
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
        assert_eq!(hints.volumetric, Some(true));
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
    fn cameras_get_a_fixed_cluster_far_plane_beyond_the_first_slice() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(plugin);
        let camera = app.world_mut().spawn(Camera3d::default()).id();
        let Some(ClusterConfig::FixedZ { z_config, .. }) =
            app.world().entity(camera).get::<ClusterConfig>()
        else {
            panic!("camera has no FixedZ cluster config");
        };
        assert!(
            matches!(z_config.far_z_mode, ClusterFarZMode::Constant(far) if far > z_config.first_slice_depth)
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
        let active = score(Vec3::ZERO, &at(4.0), 10.0, true, true);
        let newcomer = score(Vec3::ZERO, &at(3.0), 10.0, false, true);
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

    #[test]
    fn light_keys_come_from_the_nearest_ancestor() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, configure_new_lights);
        let world = app.world_mut();
        let extras = |json: &str| GltfExtras { value: json.into() };
        let root = world.spawn(WorldAssetRoot::default()).id();
        // Lamp component used twice: root key on the component, override on instance B.
        let spawn_lamp = |world: &mut World, lamp_extras: Option<&str>, light_extras: &str| {
            let mut lamp = world.spawn(ChildOf(root));
            if let Some(json) = lamp_extras {
                lamp.insert(extras(json));
            }
            let lamp = lamp.id();
            let node = world.spawn((ChildOf(lamp), extras(light_extras))).id();
            let light = world.spawn((PointLight::default(), ChildOf(node))).id();
            (lamp, light)
        };
        let (lamp_a, light_a) = spawn_lamp(world, Some(r#"{ "flicker": "candle" }"#), "{}");
        let (lamp_b, light_b) = spawn_lamp(
            world,
            Some(r#"{ "flicker": "off_on", "volumetric": true }"#),
            r#"{ "shadows": true }"#,
        );
        // A key on the light node itself wins over the instance.
        let (_, light_c) = spawn_lamp(
            world,
            Some(r#"{ "flicker": "off_on" }"#),
            r#"{ "flicker": "pulse" }"#,
        );
        app.update();

        let world = app.world();
        let flicker = |light: Entity| world.entity(light).get::<Flicker>().cloned().unwrap();
        let lamp = |light: Entity| world.entity(light).get::<Lamp>().cloned().unwrap();
        assert_eq!(flicker(light_a).pattern, FlickerPattern::Candle);
        assert_eq!(lamp(light_a).node, Some(lamp_a));
        assert_eq!(flicker(light_b).pattern, FlickerPattern::OffOn);
        assert_eq!(lamp(light_b).node, Some(lamp_b));
        assert_eq!(flicker(light_c).pattern, FlickerPattern::Pulse);
        assert_eq!(lamp(light_c).node, None);
        assert!(world.entity(light_b).contains::<VolumetricLight>());
        assert!(world.entity(light_b).contains::<ShadowCandidate>());
        assert!(!world.entity(light_a).contains::<VolumetricLight>());
    }

    #[test]
    fn listening_lights_become_switchable_lamps() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, configure_new_lights);
        let world = app.world_mut();
        let root = world.spawn(WorldAssetRoot::default()).id();
        let room = world
            .spawn((
                ChildOf(root),
                GltfExtras {
                    value: r#"{ "listen": "keller", "light_transition": "glow" }"#.into(),
                },
            ))
            .id();
        let lamp = world
            .spawn((
                ChildOf(room),
                GltfExtras {
                    value: r#"{ "light_on": false }"#.into(),
                },
            ))
            .id();
        let node = world.spawn(ChildOf(lamp)).id();
        let light = world.spawn((PointLight::default(), ChildOf(node))).id();
        let plain = world.spawn((PointLight::default(), ChildOf(root))).id();
        app.update();

        let world = app.world();
        assert_eq!(world.get::<Listen>(light), Some(&Listen("keller".into())));
        let switch = world.get::<LampSwitch>(light).unwrap();
        assert!(!switch.on);
        assert_eq!(switch.transition, LampTransition::Glow);
        // The key sits on the room: its glowing parts all follow the light.
        assert_eq!(world.get::<Lamp>(light).unwrap().node, Some(room));
        assert_eq!(world.get::<Lamp>(light).unwrap().power, 0.0);
        assert!(!world.entity(plain).contains::<Lamp>());
    }
}
