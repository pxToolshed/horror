use bevy::gltf::GltfPlugin;
use bevy::prelude::*;

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Horror".into(),
                        ..default()
                    }),
                    ..default()
                })
                // Retro pixel textures: nearest filtering by default, also for glTF textures
                // that come without their own sampler.
                .set(ImagePlugin {
                    default_sampler: horror::pixel_art_sampler(),
                })
                .set(GltfPlugin {
                    default_sampler: horror::pixel_art_sampler(),
                    ..default()
                }),
            horror::GamePlugin,
        ))
        .run();
}
