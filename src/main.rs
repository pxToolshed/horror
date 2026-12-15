use bevy::prelude::*;

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Horror".into(),
                    ..default()
                }),
                ..default()
            }),
            horror::GamePlugin,
        ))
        .run();
}
