//! Physics props: loose objects in a level that the player can push, carry, drag and throw.
//!
//! Neutral module: `models` turns level nodes marked `"dynamic": true` into props, `player`
//! puts the player on its own collision layer, `interaction` moves the props.

use avian3d::prelude::*;
use bevy::prelude::*;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<Prop>().register_type::<Thrown>();
}

/// A loose physics object (the rigid body of a level node marked `"dynamic": true`).
#[derive(Component, Reflect, Debug, Default, Clone, Copy)]
#[reflect(Component, Default)]
pub struct Prop;

/// A prop flying after a throw. Removed once it has slowed down; gameplay that reacts to
/// thrown objects (stunning, hurting) can look for it.
#[derive(Component, Reflect, Debug, Clone, Copy)]
#[reflect(Component)]
pub struct Thrown {
    /// Who threw it.
    pub by: Entity,
}

/// Collision layers of the game.
#[derive(PhysicsLayer, Clone, Copy, Debug, Default)]
pub enum GameLayer {
    /// Everything that does not say otherwise.
    #[default]
    Default,
    /// The player's body.
    Player,
    /// A prop the player is holding: it does not collide with the player, so the player can
    /// neither be shoved by it nor stand on it.
    Held,
}

impl GameLayer {
    /// Layers of the colliders of a held prop.
    pub fn held() -> CollisionLayers {
        CollisionLayers::new(GameLayer::Held, [GameLayer::Default, GameLayer::Held])
    }
}
