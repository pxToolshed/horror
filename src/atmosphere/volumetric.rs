//! Volumetric fog: visible light cones and light shafts inside fog volumes from upstruct.
//!
//! The camera gets Bevy's `VolumetricFog` (settings `volumetric`). Fog only exists inside
//! volume nodes that carry a `fog_density` key; every other key is optional:
//!
//! ```json
//! { "volume": { "shape": "box", "center": [0, 1.5, 0], "size": [8, 3, 6] },
//!   "fog_density": 0.15,
//!   "fog_color": [1, 1, 1],
//!   "fog_absorption": 0.3, "fog_scattering": 0.3, "fog_asymmetry": 0.8,
//!   "fog_noise": 0.6,
//!   "fog_wind": [0.3, 0, 0.1] }
//! ```
//!
//! - `fog_noise` (0..1): how patchy the fog is. The game generates a tiling 3D noise texture per
//!   volume (cells of [`NOISE_CELL_METERS`]), so no extra asset is needed.
//! - `fog_wind` (m/s): the noise drifts with this velocity.
//!
//! Only lights with `volumetric: true` (see `lights`) scatter in the fog. While such a light
//! casts shadows (shadow budget), it produces shafts; otherwise a soft cone.

use bevy::asset::RenderAssetUsages;
use bevy::gltf::GltfExtras;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::FogVolume;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use serde::Deserialize;

use super::zones::VolumeExtras;

/// Size of one noise blob in meters (before the finer second octave).
const NOISE_CELL_METERS: f32 = 2.0;
/// Most noise cells per axis; very large volumes get larger blobs instead of bigger textures.
const MAX_NOISE_CELLS: u32 = 8;
/// Texels per noise cell; the texture is filtered linearly, so few are enough.
const TEXELS_PER_CELL: u32 = 8;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<NoiseTextures>()
        .add_systems(Update, (fog_volumes_from_extras, drift_fog));
}

/// Moves the density noise of a fog volume (UVW units per second).
#[derive(Component, Reflect, Debug, Clone, Default)]
#[reflect(Component)]
pub struct FogDrift {
    pub uvw_per_sec: Vec3,
}

#[derive(Deserialize)]
struct FogExtras {
    volume: Option<VolumeExtras>,
    fog_density: Option<f32>,
    fog_color: Option<[f32; 3]>,
    fog_absorption: Option<f32>,
    fog_scattering: Option<f32>,
    fog_asymmetry: Option<f32>,
    #[serde(default)]
    fog_noise: f32,
    #[serde(default)]
    fog_wind: [f32; 3],
}

#[derive(Debug, PartialEq)]
struct ParsedFog {
    center: Vec3,
    size: Vec3,
    density: f32,
    color: Option<Vec3>,
    absorption: Option<f32>,
    scattering: Option<f32>,
    asymmetry: Option<f32>,
    noise: f32,
    wind: Vec3,
}

fn parse(json: &str) -> Option<ParsedFog> {
    let extras: FogExtras = serde_json::from_str(json).ok()?;
    let density = extras.fog_density?;
    let Some(volume) = extras.volume else {
        warn!("Fog volume without `volume` ignored");
        return None;
    };
    if volume.shape != "box" {
        warn!(
            "Fog volume with unsupported shape `{}` ignored",
            volume.shape
        );
        return None;
    }
    Some(ParsedFog {
        center: Vec3::from(volume.center),
        size: Vec3::from(volume.size).max(Vec3::splat(0.01)),
        density: density.max(0.0),
        color: extras.fog_color.map(Vec3::from),
        absorption: extras.fog_absorption,
        scattering: extras.fog_scattering,
        asymmetry: extras.fog_asymmetry,
        noise: extras.fog_noise.clamp(0.0, 1.0),
        wind: Vec3::from(extras.fog_wind),
    })
}

/// Generated noise textures, shared by volumes with the same strength and cell counts.
#[derive(Resource, Default)]
struct NoiseTextures(HashMap<(u8, UVec3), Handle<Image>>);

fn fog_volumes_from_extras(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>,
    mut noise_textures: ResMut<NoiseTextures>,
    mut images: ResMut<Assets<Image>>,
) {
    for (entity, extras) in &nodes {
        let Some(fog) = parse(&extras.value) else {
            continue;
        };
        let defaults = FogVolume::default();
        let density_texture = (fog.noise > 0.0).then(|| {
            let cells = noise_cells(fog.size);
            // Strength in steps of 0.1 so similar volumes share a texture.
            let strength = (fog.noise * 10.0).round() as u8;
            noise_textures
                .0
                .entry((strength, cells))
                .or_insert_with(|| images.add(noise_image(cells, f32::from(strength) / 10.0)))
                .clone()
        });
        commands.spawn((
            Name::new("Fog volume"),
            Transform::from_translation(fog.center).with_scale(fog.size),
            FogVolume {
                fog_color: fog
                    .color
                    .map(|c| Color::linear_rgb(c.x, c.y, c.z))
                    .unwrap_or(defaults.fog_color),
                density_factor: fog.density,
                density_texture,
                absorption: fog.absorption.unwrap_or(defaults.absorption),
                scattering: fog.scattering.unwrap_or(defaults.scattering),
                scattering_asymmetry: fog.asymmetry.unwrap_or(defaults.scattering_asymmetry),
                ..defaults
            },
            // The noise texture spans the volume once (UVW 0..1), so meters become UVW units.
            FogDrift {
                uvw_per_sec: fog.wind / fog.size,
            },
            ChildOf(entity),
        ));
    }
}

fn drift_fog(time: Res<Time>, mut volumes: Query<(&FogDrift, &mut FogVolume)>) {
    let delta = time.delta_secs();
    for (drift, mut volume) in &mut volumes {
        if drift.uvw_per_sec == Vec3::ZERO || volume.density_texture.is_none() {
            continue;
        }
        // Wrap to keep the offset small; the texture tiles.
        let offset = (volume.density_texture_offset + drift.uvw_per_sec * delta).fract();
        volume.density_texture_offset = offset;
    }
}

/// Noise cells per axis so blobs are about [`NOISE_CELL_METERS`] wide.
fn noise_cells(size: Vec3) -> UVec3 {
    (size / NOISE_CELL_METERS)
        .round()
        .as_uvec3()
        .clamp(UVec3::ONE, UVec3::splat(MAX_NOISE_CELLS))
}

/// Tiling 3D value noise (two octaves) as fog density multiplier:
/// `1 - strength` in the thinnest spots, 1.0 in the thickest.
fn noise_image(cells: UVec3, strength: f32) -> Image {
    let size = cells * TEXELS_PER_CELL;
    let mut data = Vec::with_capacity((size.x * size.y * size.z) as usize);
    for z in 0..size.z {
        for y in 0..size.y {
            for x in 0..size.x {
                let uvw = (UVec3::new(x, y, z).as_vec3() + 0.5) / size.as_vec3();
                let n = (tiling_value_noise(uvw, cells, 0) * 2.0
                    + tiling_value_noise(uvw, cells * 2, 1))
                    / 3.0;
                let density = 1.0 - strength + strength * n;
                data.push((density.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: size.z,
        },
        TextureDimension::D3,
        data,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    // Smooth and repeating, unlike the pixel-art default sampler.
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// Value noise in 0..1 that repeats every `cells` lattice cells across UVW 0..1.
fn tiling_value_noise(uvw: Vec3, cells: UVec3, seed: u32) -> f32 {
    let p = uvw * cells.as_vec3();
    let base = p.floor();
    let t = p - base;
    let smooth = t * t * (Vec3::splat(3.0) - 2.0 * t);
    let corner = |dx: u32, dy: u32, dz: u32| {
        let c = (base.as_uvec3() + UVec3::new(dx, dy, dz)) % cells;
        lattice_value(c, seed)
    };
    let x00 = corner(0, 0, 0).lerp(corner(1, 0, 0), smooth.x);
    let x10 = corner(0, 1, 0).lerp(corner(1, 1, 0), smooth.x);
    let x01 = corner(0, 0, 1).lerp(corner(1, 0, 1), smooth.x);
    let x11 = corner(0, 1, 1).lerp(corner(1, 1, 1), smooth.x);
    let y0 = x00.lerp(x10, smooth.y);
    let y1 = x01.lerp(x11, smooth.y);
    y0.lerp(y1, smooth.z)
}

fn lattice_value(cell: UVec3, seed: u32) -> f32 {
    let mut h = cell.x.wrapping_mul(0x8da6_b343)
        ^ cell.y.wrapping_mul(0xd816_3841)
        ^ cell.z.wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x1656_67b1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h & 0xffff) as f32 / 65535.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fog_volume_and_ignores_other_nodes() {
        let fog = parse(
            r#"{ "volume": { "shape": "box", "center": [0, 1.5, 0], "size": [8, 3, 6] },
                 "fog_density": 0.15, "fog_noise": 2.0, "fog_wind": [0.3, 0, 0] }"#,
        )
        .unwrap();
        assert_eq!(fog.size, Vec3::new(8.0, 3.0, 6.0));
        assert_eq!(fog.density, 0.15);
        assert_eq!(fog.noise, 1.0);
        assert_eq!(fog.wind, Vec3::new(0.3, 0.0, 0.0));
        assert_eq!(fog.color, None);

        assert!(parse(r#"{ "volume": { "shape": "box", "size": [1, 1, 1] } }"#).is_none());
        assert!(parse(r#"{ "fog_density": 0.1 }"#).is_none());
    }

    #[test]
    fn noise_tiles_and_respects_strength() {
        let cells = UVec3::new(2, 3, 1);
        // Opposite faces of the volume match, so the scrolling texture has no seams.
        for &(y, z) in &[(0.1, 0.2), (0.7, 0.9)] {
            let start = tiling_value_noise(Vec3::new(0.0, y, z), cells, 0);
            let end = tiling_value_noise(Vec3::new(1.0 - 1e-6, y, z), cells, 0);
            assert!((start - end).abs() < 1e-3);
        }

        let image = noise_image(UVec3::splat(1), 0.5);
        let data = image.data.unwrap();
        assert_eq!(data.len(), 8 * 8 * 8);
        // Strength 0.5: density between 0.5 and 1.0.
        assert!(data.iter().all(|&v| v >= 127));
        assert!(data.iter().any(|&v| v < 255));
    }

    #[test]
    fn noise_cells_follow_volume_size() {
        assert_eq!(noise_cells(Vec3::new(8.0, 3.0, 0.5)), UVec3::new(4, 2, 1));
        assert_eq!(noise_cells(Vec3::splat(100.0)), UVec3::splat(8));
    }
}
