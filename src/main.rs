mod models;

use bevy::prelude::*;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Horror".into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(models::ModelsPlugin)
        .insert_resource(ClearColor(Color::srgb(0.02, 0.02, 0.03)))
        .add_systems(Startup, setup)
        .run();
}

/// Minimale Testszene: Boden, ein Würfel, ein Licht und eine Kamera.
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Boden
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(10.0, 10.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.2, 0.2, 0.22))),
    ));

    // Würfel
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.5, 0.45, 0.4))),
        Transform::from_xyz(0.0, 0.5, 0.0),
    ));

    // Licht
    commands.spawn((
        PointLight {
            intensity: 400_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(3.0, 5.0, 3.0),
    ));

    // Kamera
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(-4.0, 3.0, 6.0).looking_at(Vec3::new(0.0, 0.5, 0.0), Vec3::Y),
    ));
}
