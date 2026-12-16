//! Baked indirect light from upstruct: irradiance volumes and reflection probes.
//!
//! upstruct bakes the bounced light of a room and exports it next to the glTF file. The volume
//! node references the files in its `extras`; paths are relative to the glTF file:
//!
//! ```json
//! { "volume": { "shape": "box", "center": [0, 1.5, 0], "size": [8, 3, 6] },
//!   "irradiance_volume": "station07/hall.irradiance.ktx2",
//!   "reflection_probe": { "diffuse": "station07/hall.diffuse.ktx2",
//!                         "specular": "station07/hall.specular.ktx2" },
//!   "probe_intensity": 1.0,
//!   "probe_falloff": [0.1, 0.1, 0.1] }
//! ```
//!
//! Each reference becomes a Bevy light probe (a child of the node, scaled to the volume).
//! Bevy picks the irradiance volume for diffuse and the reflection probe for specular light;
//! overlapping probes blend inside their falloff. Without baked data nothing is spawned and
//! the ambient light per zone stays the only indirect light, so the game works either way.
//! The zone ambient light is always added on top (fill light).

use bevy::gltf::GltfExtras;
use bevy::light::{EnvironmentMapLight, IrradianceVolume, LightProbe};
use bevy::prelude::*;
use serde::Deserialize;

use super::zones::VolumeExtras;

/// Baked values are luminance in nits, so no scaling is needed by default.
const DEFAULT_PROBE_INTENSITY: f32 = 1.0;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, probes_from_extras);
}

#[derive(Deserialize)]
struct ProbeExtras {
    volume: Option<VolumeExtras>,
    irradiance_volume: Option<String>,
    reflection_probe: Option<ReflectionFiles>,
    probe_intensity: Option<f32>,
    #[serde(default)]
    probe_falloff: [f32; 3],
}

#[derive(Debug, PartialEq, Deserialize)]
struct ReflectionFiles {
    diffuse: String,
    specular: String,
}

/// What a node's extras describe, if it carries baked light.
#[derive(Debug, PartialEq)]
struct ParsedProbe {
    /// Transform of the probe relative to the node: the unit cube scaled to the volume.
    transform: Transform,
    falloff: Vec3,
    intensity: f32,
    irradiance_volume: Option<String>,
    reflection: Option<ReflectionFiles>,
}

fn parse(json: &str) -> Option<ParsedProbe> {
    let extras: ProbeExtras = serde_json::from_str(json).ok()?;
    if extras.irradiance_volume.is_none() && extras.reflection_probe.is_none() {
        return None;
    }
    let Some(volume) = extras.volume else {
        warn!("Light probe without `volume` ignored");
        return None;
    };
    if volume.shape != "box" {
        warn!(
            "Light probe with unsupported shape `{}` ignored",
            volume.shape
        );
        return None;
    }
    Some(ParsedProbe {
        transform: Transform::from_translation(Vec3::from(volume.center))
            .with_scale(Vec3::from(volume.size)),
        falloff: Vec3::from(extras.probe_falloff).clamp(Vec3::ZERO, Vec3::ONE),
        intensity: extras.probe_intensity.unwrap_or(DEFAULT_PROBE_INTENSITY),
        irradiance_volume: extras.irradiance_volume,
        reflection: extras.reflection_probe,
    })
}

fn probes_from_extras(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>,
    parents: Query<&ChildOf>,
    asset_roots: Query<&WorldAssetRoot>,
    asset_server: Res<AssetServer>,
) {
    for (entity, extras) in &nodes {
        let Some(probe) = parse(&extras.value) else {
            continue;
        };
        // Paths in the extras are relative to the glTF file the node comes from.
        let Some(gltf_path) = parents
            .iter_ancestors(entity)
            .find_map(|ancestor| asset_roots.get(ancestor).ok())
            .and_then(|root| root.0.path())
        else {
            warn!("Light probe outside of a glTF scene ignored");
            continue;
        };
        let load = |file: &str| -> Option<Handle<Image>> {
            match gltf_path.resolve_embed_str(file) {
                Ok(path) => Some(asset_server.load::<Image>(path)),
                Err(error) => {
                    warn!("Light probe file `{file}` invalid: {error}");
                    None
                }
            }
        };
        let light_probe = (
            LightProbe {
                falloff: probe.falloff,
            },
            probe.transform,
            ChildOf(entity),
        );
        if let Some(voxels) = probe.irradiance_volume.as_deref().and_then(load) {
            commands.spawn((
                Name::new("Irradiance volume"),
                light_probe.clone(),
                IrradianceVolume {
                    voxels,
                    intensity: probe.intensity,
                    ..default()
                },
            ));
        }
        if let Some(files) = &probe.reflection
            && let (Some(diffuse_map), Some(specular_map)) =
                (load(&files.diffuse), load(&files.specular))
        {
            commands.spawn((
                Name::new("Reflection probe"),
                light_probe,
                EnvironmentMapLight {
                    diffuse_map,
                    specular_map,
                    intensity: probe.intensity,
                    ..default()
                },
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::AssetPath;

    #[test]
    fn parses_probe_with_both_kinds() {
        let probe = parse(
            r#"{ "volume": { "shape": "box", "center": [0, 1.5, 0], "size": [8, 3, 6] },
                 "irradiance_volume": "a/hall.irradiance.ktx2",
                 "reflection_probe": { "diffuse": "a/d.ktx2", "specular": "a/s.ktx2" },
                 "probe_falloff": [0.1, 2.0, -1.0], "zone_priority": 3 }"#,
        )
        .unwrap();
        assert_eq!(probe.transform.translation, Vec3::new(0.0, 1.5, 0.0));
        assert_eq!(probe.transform.scale, Vec3::new(8.0, 3.0, 6.0));
        assert_eq!(probe.falloff, Vec3::new(0.1, 1.0, 0.0));
        assert_eq!(probe.intensity, DEFAULT_PROBE_INTENSITY);
        assert_eq!(
            probe.irradiance_volume.as_deref(),
            Some("a/hall.irradiance.ktx2")
        );
        assert_eq!(
            probe.reflection,
            Some(ReflectionFiles {
                diffuse: "a/d.ktx2".into(),
                specular: "a/s.ktx2".into()
            })
        );
    }

    #[test]
    fn nodes_without_baked_light_are_ignored() {
        // A plain zone has no probe keys.
        assert!(
            parse(r#"{ "volume": { "shape": "box", "size": [1, 1, 1] }, "exposure_ev100": 7 }"#)
                .is_none()
        );
        assert!(parse(r#"{ "irradiance_volume": "x.ktx2" }"#).is_none());
        assert!(parse("not json").is_none());
    }

    #[test]
    fn files_resolve_next_to_the_gltf() {
        let gltf = AssetPath::parse("levels/station07.glb#Scene0");
        let resolved = gltf.resolve_embed_str("station07/hall.ktx2").unwrap();
        assert_eq!(resolved, AssetPath::parse("levels/station07/hall.ktx2"));
    }
}
