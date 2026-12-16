//! Configuration of external crates in one place. Feature modules use their types
//! but do not register the plugins themselves.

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
