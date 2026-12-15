//! Nur mit `--features dev`: Debug-Hilfen. F1 schaltet die Kollisionsformen ein/aus.

use avian3d::prelude::*;
use bevy::prelude::*;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(PhysicsDebugPlugin)
        .add_systems(Startup, hide_physics_gizmos)
        .add_systems(Update, toggle_physics_gizmos);
}

fn hide_physics_gizmos(mut store: ResMut<GizmoConfigStore>) {
    store.config_mut::<PhysicsGizmos>().0.enabled = false;
}

fn toggle_physics_gizmos(keys: Res<ButtonInput<KeyCode>>, mut store: ResMut<GizmoConfigStore>) {
    if keys.just_pressed(KeyCode::F1) {
        let config = &mut store.config_mut::<PhysicsGizmos>().0;
        config.enabled = !config.enabled;
    }
}
