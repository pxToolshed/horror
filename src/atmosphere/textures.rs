//! Retro pixel textures: sharp texels up close, calm image in the distance.
//!
//! - [`pixel_art_sampler`] is the default sampler for every image (set in `main.rs` for both
//!   `ImagePlugin` and `GltfPlugin`). Textures exported by upstruct bring their own glTF
//!   sampler, which Bevy uses on top of this default.
//! - Mipmaps are generated at load time (`third_party/mipmaps.rs`), because upstruct embeds
//!   plain PNGs without mip levels in the `.glb`.

use bevy::image::{ImageFilterMode, ImageSamplerDescriptor};

/// Nearest filtering for magnification and minification (sharp texels), but a linear blend
/// between mip levels so no hard lines appear where the mip level changes.
/// Matches glTF `magFilter: NEAREST`, `minFilter: NEAREST_MIPMAP_LINEAR`.
pub fn pixel_art_sampler() -> ImageSamplerDescriptor {
    ImageSamplerDescriptor {
        mipmap_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::nearest()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampler_is_nearest_with_linear_mip_blend() {
        let sampler = pixel_art_sampler();
        assert_eq!(sampler.mag_filter, ImageFilterMode::Nearest);
        assert_eq!(sampler.min_filter, ImageFilterMode::Nearest);
        assert_eq!(sampler.mipmap_filter, ImageFilterMode::Linear);
        // Anisotropic filtering requires linear filters in wgpu and must stay off.
        assert_eq!(sampler.anisotropy_clamp, 1);
    }
}
