//! Generates mipmaps at load time for every `StandardMaterial` texture
//! (bevy_mod_mipmap_generator). upstruct embeds PNGs without mip levels; without mipmaps,
//! nearest-filtered textures shimmer and show moiré in the distance.

use bevy::prelude::*;
use bevy_mod_mipmap_generator::{MipmapGeneratorPlugin, MipmapGeneratorSettings, generate_mipmaps};

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(MipmapGeneratorPlugin)
        .insert_resource(MipmapGeneratorSettings {
            // The generator writes this into every sampler it touches. Anything above 1
            // requires linear filtering in wgpu and would break the nearest-filtered look.
            anisotropic_filtering: 1,
            ..default()
        })
        .add_systems(Update, generate_mipmaps::<StandardMaterial>);
}
