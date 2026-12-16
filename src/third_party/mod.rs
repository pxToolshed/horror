//! Konfiguration externer Crates an einer Stelle. Feature-Module nutzen deren Typen,
//! registrieren die Plugins aber nicht selbst.

use bevy::prelude::*;

mod avian;
mod enhanced_input;
mod framepace;
mod mipmaps;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        avian::plugin,
        enhanced_input::plugin,
        framepace::plugin,
        mipmaps::plugin,
    ));
}
