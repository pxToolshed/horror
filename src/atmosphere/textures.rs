//! Retro pixel textures: sharp texels up close, calm image in the distance.
//!
//! - [`pixel_art_sampler`] is the default sampler for every image (set in `main.rs` for both
//!   `ImagePlugin` and `GltfPlugin`). Textures exported by upstruct bring their own glTF
//!   sampler, which Bevy uses on top of this default.
//! - Mipmaps are generated at load time (`third_party/mipmaps.rs`), because upstruct embeds
//!   plain PNGs without mip levels in the `.glb`.
//! - [`TexelDensity`]: texels per meter of the level textures. upstruct decides it; the game
//!   only needs it where it creates pixels itself (particle sizes, decal snapping). It comes
//!   from `texel_density` in the render settings, overridden by a `texel_density` key in the
//!   level's scene extras (older levels: any node of the level), so game and editor can't
//!   drift apart.

use bevy::gltf::{GltfExtras, GltfSceneExtras};
use bevy::image::{ImageFilterMode, ImageSamplerDescriptor};
use bevy::prelude::*;
use serde::Deserialize;

use super::RenderSettings;
use crate::level::{LevelScene, LoadLevel, in_level};

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<TexelDensity>()
        .add_observer(forget_level_density)
        .add_systems(Update, update_texel_density);
}

/// The next level declares its own density; until then the render settings apply.
fn forget_level_density(
    _: On<LoadLevel>,
    settings: Res<RenderSettings>,
    mut density: ResMut<TexelDensity>,
) {
    density.set_if_neq(TexelDensity {
        texels_per_meter: settings.texel_density,
        from_scene: false,
    });
}

/// Texels per meter of the level textures.
#[derive(Resource, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Resource)]
pub struct TexelDensity {
    pub texels_per_meter: f32,
    /// Set once a glTF scene declared its density; the settings no longer apply then.
    from_scene: bool,
}

impl Default for TexelDensity {
    fn default() -> Self {
        Self {
            texels_per_meter: 32.0,
            from_scene: false,
        }
    }
}

impl TexelDensity {
    /// Size of one texel in meters.
    pub fn texel(&self) -> f32 {
        1.0 / self.texels_per_meter.max(1.0)
    }

    /// Rounds a position to the texel grid.
    pub fn snap(&self, position: Vec3) -> Vec3 {
        (position * self.texels_per_meter).round() / self.texels_per_meter.max(1.0)
    }
}

#[derive(Deserialize)]
struct DensityExtras {
    texel_density: Option<f32>,
}

fn update_texel_density(
    settings: Res<RenderSettings>,
    nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>,
    scenes: Query<(Entity, &GltfSceneExtras), Added<GltfSceneExtras>>,
    parents: Query<&ChildOf>,
    levels: Query<(), With<LevelScene>>,
    mut density: ResMut<TexelDensity>,
) {
    // upstruct writes it into the scene extras; older levels had it on any node. Only the
    // level counts: props and characters carry their own project's density.
    let values = scenes
        .iter()
        .map(|(entity, extras)| (entity, &extras.value))
        .chain(nodes.iter().map(|(entity, extras)| (entity, &extras.value)))
        .filter(|(entity, _)| in_level(*entity, &parents, &levels))
        .map(|(_, json)| json);
    for json in values {
        if let Ok(DensityExtras {
            texel_density: Some(value),
        }) = serde_json::from_str(json)
            && value > 0.0
        {
            let new = TexelDensity {
                texels_per_meter: value,
                from_scene: true,
            };
            if density.set_if_neq(new) {
                info!("Texel density from the level: {value} texels per meter");
            }
        }
    }
    if !density.from_scene && settings.is_changed() {
        density.set_if_neq(TexelDensity {
            texels_per_meter: settings.texel_density,
            from_scene: false,
        });
    }
}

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

    #[test]
    fn scene_density_wins_over_settings() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<RenderSettings>()
            .add_plugins(plugin);
        app.world_mut()
            .resource_mut::<RenderSettings>()
            .texel_density = 16.0;
        app.update();
        assert_eq!(
            app.world().resource::<TexelDensity>().texels_per_meter,
            16.0
        );

        // Another model's density is ignored, the level's wins over the settings.
        app.world_mut().spawn(GltfSceneExtras {
            value: r#"{ "texel_density": 128 }"#.into(),
        });
        let level = app.world_mut().spawn(LevelScene).id();
        app.world_mut().spawn((
            ChildOf(level),
            GltfSceneExtras {
                value: r#"{ "lighting": { "exposure": 9.7 }, "texel_density": 64 }"#.into(),
            },
        ));
        app.update();
        app.world_mut()
            .resource_mut::<RenderSettings>()
            .texel_density = 8.0;
        app.update();
        let density = *app.world().resource::<TexelDensity>();
        assert_eq!(density.texels_per_meter, 64.0);
        assert_eq!(
            density.snap(Vec3::new(0.007, 0.0, 0.02)),
            Vec3::new(0.0, 0.0, 0.015625)
        );
    }
}
