//! Flickering lights, with the lamp's glowing surface flickering along.
//!
//! A light gets a [`Flicker`] from `"flicker": "<pattern>"` in its node's or an ancestor's
//! extras (see `lights`).
//! The light's intensity is multiplied by the pattern every frame.
//!
//! The lamp's glow: every mesh with an emissive material below the lamp node gets its own copy of
//! the material. The lamp node is the ancestor that carries the `flicker` key, or, when the key
//! sits on the light node itself, the light node's parent (the lamp component instance in
//! upstruct, e.g. holder + tube + light). The copy's emission is multiplied by the same
//! pattern. Copying keeps other lamps
//! sharing the material (or the texture atlas) steady. If the light node sits directly at the
//! scene root there is no lamp group, and only the light flickers.

use std::collections::HashMap;

use bevy::prelude::*;
use serde::Deserialize;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (init_flicker, apply_flicker).chain());
}

#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlickerPattern {
    /// Soft, irregular wavering.
    Candle,
    /// Mostly on, now and then a burst of stuttering like a failing tube.
    Fluorescent,
    /// Slow breathing.
    Pulse,
    /// On for a long time, then suddenly off for a moment.
    OffOn,
}

impl FlickerPattern {
    /// Brightness multiplier at time `t` (seconds), between 0 and 1.
    pub fn sample(self, t: f32) -> f32 {
        match self {
            Self::Candle => {
                0.7 + 0.3 * (0.6 * value_noise(t * 4.0) + 0.4 * value_noise(t * 11.3 + 17.0))
            }
            Self::Pulse => 0.65 + 0.35 * (0.5 + 0.5 * (t * std::f32::consts::TAU / 3.0).sin()),
            Self::Fluorescent => {
                // 2-second slots; about one in four stutters.
                let slot = (t * 0.5).floor();
                if hash(slot as u32) < 0.25 && hash((t * 20.0).floor() as u32 ^ 0x5bd1) < 0.5 {
                    0.15
                } else {
                    1.0
                }
            }
            Self::OffOn => {
                // 4-second slots; about one in five starts with an outage of 0.3–1.5 s.
                let slot = (t / 4.0).floor();
                let into_slot = t - slot * 4.0;
                let outage = 0.3 + 1.2 * hash(slot as u32 ^ 0x2c1b);
                if hash(slot as u32 ^ 0x7f4a) < 0.2 && into_slot < outage {
                    0.0
                } else {
                    1.0
                }
            }
        }
    }
}

/// Flickering light. Base values are captured on the first frame.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
pub struct Flicker {
    pub pattern: FlickerPattern,
    /// Time offset so lamps with the same pattern don't flicker in sync.
    pub phase: f32,
    /// Lamp node whose glowing meshes flicker along; `None` = the light node's parent.
    pub lamp: Option<Entity>,
    base_intensity: f32,
    #[reflect(ignore)]
    glow: Vec<(Handle<StandardMaterial>, LinearRgba)>,
}

impl Flicker {
    pub fn new(pattern: FlickerPattern, light: Entity) -> Self {
        Self {
            pattern,
            phase: 1000.0 * hash(light.to_bits() as u32 ^ (light.to_bits() >> 32) as u32),
            lamp: None,
            base_intensity: 0.0,
            glow: Vec::new(),
        }
    }

    /// Lamp node whose glowing meshes flicker along (see the module docs).
    pub fn with_lamp(mut self, lamp: Option<Entity>) -> Self {
        self.lamp = lamp;
        self
    }
}

fn init_flicker(
    mut new: Query<
        (
            Entity,
            &mut Flicker,
            Option<&PointLight>,
            Option<&SpotLight>,
            Option<&DirectionalLight>,
        ),
        Added<Flicker>,
    >,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    asset_roots: Query<(), With<WorldAssetRoot>>,
    mut meshes: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, mut flicker, point, spot, directional) in &mut new {
        flicker.base_intensity = point
            .map(|l| l.intensity)
            .or(spot.map(|l| l.intensity))
            .or(directional.map(|l| l.illuminance))
            .unwrap_or_default();

        // The lamp node from the extras, else: light entity -> light node -> lamp group.
        let group = flicker
            .lamp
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

        let mut copies: HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>> =
            HashMap::new();
        for descendant in children.iter_descendants(group) {
            let Ok(mut mesh_material) = meshes.get_mut(descendant) else {
                continue;
            };
            let original = mesh_material.0.id();
            let copy = match copies.get(&original) {
                Some(copy) => copy.clone(),
                None => {
                    let Some(material) = materials.get(original).cloned() else {
                        continue;
                    };
                    if material.emissive == LinearRgba::BLACK {
                        continue;
                    }
                    let emissive = material.emissive;
                    let copy = materials.add(material);
                    flicker.glow.push((copy.clone(), emissive));
                    copies.insert(original, copy.clone());
                    copy
                }
            };
            mesh_material.0 = copy;
        }
    }
}

fn apply_flicker(
    time: Res<Time>,
    mut lights: Query<(
        &Flicker,
        Option<&mut PointLight>,
        Option<&mut SpotLight>,
        Option<&mut DirectionalLight>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let t = time.elapsed_secs();
    for (flicker, point, spot, directional) in &mut lights {
        let factor = flicker.pattern.sample(t + flicker.phase);
        let intensity = flicker.base_intensity * factor;
        if let Some(mut light) = point {
            light.intensity = intensity;
        } else if let Some(mut light) = spot {
            light.intensity = intensity;
        } else if let Some(mut light) = directional {
            light.illuminance = intensity;
        }
        for (handle, base) in &flicker.glow {
            if let Some(mut material) = materials.get_mut(handle) {
                material.emissive = *base * factor;
            }
        }
    }
}

/// Deterministic pseudo random number in [0, 1).
fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B1);
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA77);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE3D);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth 1D noise in [0, 1) for t >= 0.
fn value_noise(t: f32) -> f32 {
    let i = t.floor();
    let f = t - i;
    let smooth = f * f * (3.0 - 2.0 * f);
    let a = hash(i as u32);
    let b = hash(i as u32 + 1);
    a + (b - a) * smooth
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATTERNS: [FlickerPattern; 4] = [
        FlickerPattern::Candle,
        FlickerPattern::Fluorescent,
        FlickerPattern::Pulse,
        FlickerPattern::OffOn,
    ];

    fn samples(pattern: FlickerPattern) -> Vec<f32> {
        (0..20_000)
            .map(|i| pattern.sample(i as f32 * 0.01))
            .collect()
    }

    #[test]
    fn patterns_stay_between_zero_and_one() {
        for pattern in PATTERNS {
            for value in samples(pattern) {
                assert!((0.0..=1.0).contains(&value), "{pattern:?}: {value}");
            }
        }
    }

    #[test]
    fn failing_lights_are_mostly_on_but_do_fail() {
        for pattern in [FlickerPattern::Fluorescent, FlickerPattern::OffOn] {
            let values = samples(pattern);
            let on = values.iter().filter(|&&v| v == 1.0).count() as f32 / values.len() as f32;
            assert!(on > 0.8 && on < 1.0, "{pattern:?}: on {on}");
        }
    }

    #[test]
    fn patterns_parse_from_snake_case() {
        let pattern: FlickerPattern = serde_json::from_str(r#""off_on""#).unwrap();
        assert_eq!(pattern, FlickerPattern::OffOn);
    }

    #[test]
    fn emissive_of_the_lamp_flickers_but_shared_material_stays() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin))
            .init_asset::<StandardMaterial>()
            .add_plugins(plugin);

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
        let other_lamp_tube = world
            .spawn((MeshMaterial3d(shared.clone()), ChildOf(root)))
            .id();
        world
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
                .get::<MeshMaterial3d<StandardMaterial>>(other_lamp_tube)
                .unwrap()
                .0
                .id(),
            shared.id()
        );
        let flicker = world.get::<Flicker>(light).unwrap();
        assert_eq!(flicker.glow.len(), 1);
        assert_eq!(flicker.base_intensity, PointLight::default().intensity);
    }
}
