//! Level-wide defaults. The level itself comes from upstruct (see `models::placement`).

use bevy::prelude::*;

pub(super) fn plugin(app: &mut App) {
    // Visible only where neither level nor sky covers the screen.
    app.insert_resource(ClearColor(Color::srgb(0.02, 0.02, 0.03)));
}
