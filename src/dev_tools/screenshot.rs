//! F12 speichert einen Screenshot nach `screenshots/` (nicht im Git).

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, take_screenshot);
}

fn take_screenshot(mut commands: Commands, keys: Res<ButtonInput<KeyCode>>) {
    if keys.just_pressed(KeyCode::F12) {
        save_screenshot(&mut commands);
    }
}

pub(super) fn save_screenshot(commands: &mut Commands) {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let _ = std::fs::create_dir_all("screenshots");
    let path = format!("screenshots/screenshot-{stamp}.png");
    info!("Screenshot: {path}");
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path));
}
