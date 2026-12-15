//! Testraum zum Ausprobieren des Controllers: Boden, Wände, Rampe, Stufen und ein
//! niedriger Durchgang zum Ducken. Wird später durch echte Level ersetzt.

use avian3d::prelude::*;
use bevy::prelude::*;

pub(super) fn plugin(app: &mut App) {
    app.insert_resource(ClearColor(Color::srgb(0.02, 0.02, 0.03)))
        .insert_resource(GlobalAmbientLight {
            brightness: 80.0,
            ..default()
        })
        .add_systems(Startup, spawn_test_room);
}

fn spawn_test_room(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let floor_mat = materials.add(Color::srgb(0.18, 0.18, 0.2));
    let wall_mat = materials.add(Color::srgb(0.3, 0.3, 0.32));
    let prop_mat = materials.add(Color::srgb(0.45, 0.4, 0.35));

    let mut block = |size: Vec3, transform: Transform, material: &Handle<StandardMaterial>| {
        commands.spawn((
            Name::new("Block"),
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(material.clone()),
            transform,
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
        ));
    };

    // Boden und Wände (20 x 20 m, 4 m hoch)
    block(
        Vec3::new(20.0, 0.2, 20.0),
        Transform::from_xyz(0.0, -0.1, 0.0),
        &floor_mat,
    );
    for (pos, size) in [
        (Vec3::new(0.0, 2.0, -10.0), Vec3::new(20.0, 4.0, 0.2)),
        (Vec3::new(0.0, 2.0, 10.0), Vec3::new(20.0, 4.0, 0.2)),
        (Vec3::new(-10.0, 2.0, 0.0), Vec3::new(0.2, 4.0, 20.0)),
        (Vec3::new(10.0, 2.0, 0.0), Vec3::new(0.2, 4.0, 20.0)),
    ] {
        block(size, Transform::from_translation(pos), &wall_mat);
    }

    // Rampe (ca. 17°)
    block(
        Vec3::new(3.0, 0.2, 6.0),
        Transform::from_xyz(-6.0, 0.9, -3.0).with_rotation(Quat::from_rotation_x(0.3)),
        &prop_mat,
    );

    // Treppe: 6 Stufen à 15 cm
    for i in 0..6 {
        let h = 0.15 * (i + 1) as f32;
        block(
            Vec3::new(2.0, h, 0.4),
            Transform::from_xyz(5.0, h / 2.0, -2.0 - 0.4 * i as f32),
            &prop_mat,
        );
    }

    // Niedriger Durchgang (1,4 m): nur geduckt passierbar
    block(
        Vec3::new(3.0, 0.3, 2.0),
        Transform::from_xyz(0.0, 1.55, -6.0),
        &wall_mat,
    );
    for x in [-1.6, 1.6] {
        block(
            Vec3::new(0.2, 1.4, 2.0),
            Transform::from_xyz(x, 0.7, -6.0),
            &wall_mat,
        );
    }

    // Licht
    commands.spawn((
        Name::new("Deckenlicht"),
        PointLight {
            intensity: 600_000.0,
            range: 30.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(0.0, 3.6, 0.0),
    ));
}
