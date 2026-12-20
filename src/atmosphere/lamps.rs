//! Lamps: a light together with its glowing surfaces, dimmed by flickering (`flicker`) and
//! switched on and off by signals (see `signals`).
//!
//! A light that flickers or listens to a channel gets a [`Lamp`]. Its brightness is the
//! modelled one times [`Lamp::flicker`] times [`Lamp::power`], for the light and for the glow:
//! every mesh with an emissive material below the lamp node gets its own copy of the material,
//! whose emission follows the light. The lamp node is the ancestor that carries the `flicker`
//! (or else the `listen`) key, or, when the key sits on the light node itself, the light node's
//! parent (the lamp component instance in upstruct, e.g. holder + tube + light). Copying keeps
//! other lamps sharing the material (or the texture atlas) steady. If the light node sits
//! directly at the scene root there is no lamp group, and only the light changes.
//!
//! Switching, from the light's extras (or an ancestor's, like the other light keys):
//!
//! ```json
//! { "listen": "keller_licht", "light_on": true, "light_transition": "fluorescent" }
//! ```
//!
//! - `listen`: the channel; a pulse toggles the lamp, a state sets it.
//! - `light_on`: whether it is on when the level starts (default on).
//! - `light_transition`: `instant` (default), `glow` (a bulb: comes up quickly, fades out
//!   slowly) or `fluorescent` (a tube: stutters before it is fully on, goes out at once).
//!
//! A switchable lamp must not be baked into the level's light (upstruct's `bake` key), or its
//! light stays in the room when it is off.

use bevy::prelude::*;
use serde::Deserialize;

use super::emissive::GltfMaterials;
use super::flicker::{flicker_lamps, hash};
use super::lights::configure_new_lights;
use super::zones::approach;
use crate::signals::{Listen, Signal};

/// A bulb's glow: time to come up to about 95 % (s).
const GLOW_ON_SECS: f32 = 0.15;
/// A bulb's glow: time to fade to about 5 % (s).
const GLOW_OFF_SECS: f32 = 0.8;
/// How long a tube stutters before it is fully on (s).
const TUBE_START_SECS: f32 = 0.9;
/// How often the stuttering tube changes (per second).
const TUBE_STUTTER_RATE: f32 = 14.0;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<Lamp>()
        .register_type::<LampSwitch>()
        .add_observer(switch_on_signal)
        .add_systems(
            Update,
            (init_lamps, (flicker_lamps, switch_lamps), apply_lamps)
                .chain()
                .after(configure_new_lights),
        );
}

/// A light and its glow, dimmed by its flicker and its power (see the module docs).
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
pub struct Lamp {
    /// Lamp node whose glowing meshes follow the light; `None` = the light node's parent.
    pub node: Option<Entity>,
    /// Share of the brightness left by flickering (1 = steady).
    pub flicker: f32,
    /// Share of the brightness left by switching (1 = on, 0 = off).
    pub power: f32,
    /// The light's modelled intensity (illuminance for directional lights).
    pub(super) base_intensity: f32,
    #[reflect(ignore)]
    pub(super) glow: Vec<(Handle<StandardMaterial>, LinearRgba)>,
}

impl Default for Lamp {
    fn default() -> Self {
        Self {
            node: None,
            flicker: 1.0,
            power: 1.0,
            base_intensity: 0.0,
            glow: Vec::new(),
        }
    }
}

/// A lamp that goes on and off with the signals on its channel ([`Listen`] on the same entity).
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[require(Lamp)]
pub struct LampSwitch {
    /// Whether it is switched on (the light may still be coming up or fading out).
    pub on: bool,
    pub transition: LampTransition,
    /// Seconds since it was switched on, while a tube is starting.
    since_on: f32,
}

impl LampSwitch {
    pub fn new(on: bool, transition: LampTransition) -> Self {
        Self {
            on,
            transition,
            since_on: TUBE_START_SECS,
        }
    }
}

/// How a lamp goes on and off.
#[derive(Reflect, Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LampTransition {
    /// At once.
    #[default]
    Instant,
    /// A bulb: comes up quickly, fades out slowly.
    Glow,
    /// A tube: stutters before it is fully on, goes out at once.
    Fluorescent,
}

fn init_lamps(
    mut new: Query<
        (
            Entity,
            &mut Lamp,
            Option<&PointLight>,
            Option<&SpotLight>,
            Option<&DirectionalLight>,
        ),
        Added<Lamp>,
    >,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    asset_roots: Query<(), With<WorldAssetRoot>>,
    mut meshes: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut gltf_materials: Option<ResMut<GltfMaterials>>,
) {
    for (entity, mut lamp, point, spot, directional) in &mut new {
        lamp.base_intensity = point
            .map(|l| l.intensity)
            .or(spot.map(|l| l.intensity))
            .or(directional.map(|l| l.illuminance))
            .unwrap_or_default();

        // The lamp node from the extras, else: light entity -> light node -> lamp group.
        let group = lamp
            .node
            .or_else(|| {
                parents
                    .get(entity)
                    .ok()
                    .and_then(|node| parents.get(node.parent()).ok())
                    .map(ChildOf::parent)
            })
            .filter(|group| !asset_roots.contains(*group) && parents.get(*group).is_ok());
        let Some(group) = group else {
            continue;
        };

        let mut copies: Vec<(AssetId<StandardMaterial>, Handle<StandardMaterial>)> = Vec::new();
        for descendant in children.iter_descendants(group) {
            let Ok(mut mesh_material) = meshes.get_mut(descendant) else {
                continue;
            };
            let original = mesh_material.0.id();
            let copy = match copies.iter().find(|(id, _)| *id == original) {
                Some((_, copy)) => copy.clone(),
                None => {
                    let Some(material) = materials.get(original).cloned() else {
                        continue;
                    };
                    if material.emissive == LinearRgba::BLACK {
                        continue;
                    }
                    let emissive = material.emissive;
                    let copy = materials.add(material.clone());
                    if let Some(gltf_materials) = gltf_materials.as_deref_mut() {
                        gltf_materials.adopt_copy(copy.id(), original, &material);
                    }
                    lamp.glow.push((copy.clone(), emissive));
                    copies.push((original, copy.clone()));
                    copy
                }
            };
            mesh_material.0 = copy;
        }
    }
}

fn switch_on_signal(signal: On<Signal>, mut lamps: Query<(&Listen, &mut LampSwitch)>) {
    for (listen, mut switch) in &mut lamps {
        if !listen.hears(&signal) {
            continue;
        }
        let on = signal.apply_to(switch.on);
        if on != switch.on {
            switch.on = on;
            switch.since_on = 0.0;
        }
    }
}

fn switch_lamps(time: Res<Time>, mut lamps: Query<(&mut LampSwitch, &mut Lamp)>) {
    let delta = time.delta_secs();
    for (mut switch, mut lamp) in &mut lamps {
        if switch.on && switch.since_on < TUBE_START_SECS {
            switch.since_on += delta;
        }
        let power = lamp_power(
            switch.transition,
            switch.on,
            switch.since_on,
            lamp.power,
            delta,
        );
        if lamp.power != power {
            lamp.power = power;
        }
    }
}

/// A switched lamp's share of its brightness this frame.
fn lamp_power(
    transition: LampTransition,
    on: bool,
    since_on: f32,
    current: f32,
    delta: f32,
) -> f32 {
    let target = if on { 1.0 } else { 0.0 };
    match transition {
        LampTransition::Instant => target,
        LampTransition::Glow => {
            let secs = if on { GLOW_ON_SECS } else { GLOW_OFF_SECS };
            let power = approach(current, target, secs, delta);
            if (power - target).abs() < 0.002 {
                target
            } else {
                power
            }
        }
        LampTransition::Fluorescent if on && since_on < TUBE_START_SECS => tube_start(since_on),
        LampTransition::Fluorescent => target,
    }
}

/// A starting tube: dark at first, then stuttering flashes.
fn tube_start(secs: f32) -> f32 {
    let slot = (secs * TUBE_STUTTER_RATE).floor() as u32;
    if slot == 0 {
        return 0.0;
    }
    match hash(slot ^ 0x3a71) {
        n if n < 0.5 => 0.0,
        n if n < 0.75 => 0.35,
        _ => 1.0,
    }
}

fn apply_lamps(
    mut lamps: Query<
        (
            &Lamp,
            Option<&mut PointLight>,
            Option<&mut SpotLight>,
            Option<&mut DirectionalLight>,
        ),
        Changed<Lamp>,
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (lamp, point, spot, directional) in &mut lamps {
        let factor = lamp.flicker * lamp.power;
        let intensity = lamp.base_intensity * factor;
        if let Some(mut light) = point {
            light.intensity = intensity;
        } else if let Some(mut light) = spot {
            light.intensity = intensity;
        } else if let Some(mut light) = directional {
            light.illuminance = intensity;
        }
        for (handle, base) in &lamp.glow {
            if let Some(mut material) = materials.get_mut(handle) {
                material.emissive = *base * factor;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atmosphere::flicker::{Flicker, FlickerPattern};

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin))
            .init_asset::<StandardMaterial>()
            .add_plugins(plugin);
        app
    }

    /// A lamp group (tube + light node) and another tube sharing its material.
    fn spawn_lamp(app: &mut App) -> (Entity, Entity, Entity, Handle<StandardMaterial>) {
        let glow = Color::linear_rgb(4.0, 4.0, 4.0);
        let shared = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                emissive: glow.into(),
                ..default()
            });
        let world = app.world_mut();
        let root = world.spawn_empty().id();
        let lamp = world.spawn(ChildOf(root)).id();
        let tube = world
            .spawn((MeshMaterial3d(shared.clone()), ChildOf(lamp)))
            .id();
        let node = world.spawn(ChildOf(lamp)).id();
        let light = world.spawn((PointLight::default(), ChildOf(node))).id();
        let other_tube = world
            .spawn((MeshMaterial3d(shared.clone()), ChildOf(root)))
            .id();
        (light, tube, other_tube, shared)
    }

    fn emissive(app: &App, mesh: Entity) -> LinearRgba {
        let handle = &app
            .world()
            .get::<MeshMaterial3d<StandardMaterial>>(mesh)
            .unwrap()
            .0;
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(handle)
            .unwrap()
            .emissive
    }

    #[test]
    fn emissive_of_the_lamp_flickers_but_shared_material_stays() {
        let mut app = app();
        let (light, tube, other_tube, shared) = spawn_lamp(&mut app);
        app.world_mut()
            .entity_mut(light)
            .insert(Flicker::new(FlickerPattern::OffOn, light));
        app.update();

        let world = app.world();
        let tube_material = &world
            .get::<MeshMaterial3d<StandardMaterial>>(tube)
            .unwrap()
            .0;
        assert_ne!(tube_material.id(), shared.id(), "lamp gets its own copy");
        assert_eq!(
            world
                .get::<MeshMaterial3d<StandardMaterial>>(other_tube)
                .unwrap()
                .0
                .id(),
            shared.id()
        );
        let lamp = world.get::<Lamp>(light).unwrap();
        assert_eq!(lamp.glow.len(), 1);
        assert_eq!(lamp.base_intensity, PointLight::default().intensity);
    }

    #[test]
    fn signals_switch_the_light_and_its_glow() {
        let mut app = app();
        let (light, tube, other_tube, _) = spawn_lamp(&mut app);
        app.world_mut().entity_mut(light).insert((
            Listen("keller".into()),
            LampSwitch::new(true, LampTransition::Instant),
        ));
        app.update();
        let modelled = PointLight::default().intensity;
        assert_eq!(
            app.world().get::<PointLight>(light).unwrap().intensity,
            modelled
        );

        app.world_mut().trigger(Signal::state("keller", false));
        app.update();
        assert_eq!(app.world().get::<PointLight>(light).unwrap().intensity, 0.0);
        assert_eq!(emissive(&app, tube).with_alpha(1.0), LinearRgba::BLACK);
        assert_ne!(emissive(&app, other_tube), LinearRgba::BLACK);

        app.world_mut().trigger(Signal::pulse("other"));
        app.update();
        assert_eq!(app.world().get::<PointLight>(light).unwrap().intensity, 0.0);

        app.world_mut().trigger(Signal::pulse("keller"));
        app.update();
        assert_eq!(
            app.world().get::<PointLight>(light).unwrap().intensity,
            modelled
        );
    }

    #[test]
    fn lamps_that_start_off_are_dark_from_the_first_frame() {
        let mut app = app();
        let (light, _, _, _) = spawn_lamp(&mut app);
        app.world_mut().entity_mut(light).insert((
            Lamp {
                power: 0.0,
                ..default()
            },
            Listen("keller".into()),
            LampSwitch::new(false, LampTransition::Glow),
        ));
        app.update();
        assert_eq!(app.world().get::<PointLight>(light).unwrap().intensity, 0.0);
    }

    #[test]
    fn bulbs_fade_and_tubes_stutter() {
        // A bulb fades out over a while, not at once.
        let mut power = 1.0;
        for _ in 0..10 {
            power = lamp_power(LampTransition::Glow, false, 0.0, power, 0.02);
        }
        assert!(power > 0.2 && power < 1.0, "{power}");
        for _ in 0..200 {
            power = lamp_power(LampTransition::Glow, false, 0.0, power, 0.02);
        }
        assert_eq!(power, 0.0);

        // A tube starts dark, flickers, and ends fully on; it goes out at once.
        let start: Vec<f32> = (0..90)
            .map(|i| {
                lamp_power(
                    LampTransition::Fluorescent,
                    true,
                    i as f32 * 0.01,
                    0.0,
                    0.01,
                )
            })
            .collect();
        assert_eq!(start[0], 0.0);
        assert!(start.contains(&1.0) && start.iter().skip(10).any(|&p| p < 1.0));
        assert_eq!(
            lamp_power(
                LampTransition::Fluorescent,
                true,
                TUBE_START_SECS,
                0.0,
                0.01
            ),
            1.0
        );
        assert_eq!(
            lamp_power(LampTransition::Fluorescent, false, 0.0, 1.0, 0.01),
            0.0
        );
    }
}
