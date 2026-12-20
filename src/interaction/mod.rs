//! The player handles physics props ([`Prop`](crate::props::Prop)): walking into them pushes
//! them with a limited force, E grabs the prop in view, left click throws it. E also pulls
//! drawers and presses buttons and throws levers (`signals`).
//!
//! - `aim`: which prop the camera looks at, and the dot in the middle of the screen
//! - `hold`: grabbing; light props are carried in front of the camera, heavy ones dragged at
//!   the grab point; throwing
//! - `push`: walking into props; also slows the player while pushing, carrying or dragging
//! - `settings`: tuning values from `assets/settings/interaction.ron`
//!
//! Only in the first-person and shoulder views; the iso view lets go of everything.

use bevy::prelude::*;

mod aim;
mod hold;
mod push;
mod settings;

#[cfg(feature = "dev")]
pub use settings::InteractionSettings;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((settings::plugin, aim::plugin, hold::plugin, push::plugin));
}
