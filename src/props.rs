//! Physics props: loose objects in a level that the player can push, carry, drag and throw.
//!
//! Neutral module: `models` turns level nodes marked `"dynamic": true` into props, `player`
//! puts the player on its own collision layer, `interaction` moves the props.

use avian3d::dynamics::rigid_body::mass_properties::MassPropertyHelper;
use avian3d::prelude::*;
use bevy::prelude::*;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<Prop>().register_type::<Thrown>();
    app.add_systems(FixedPostUpdate, place_mass_at_colliders);
}

/// Places a prop's centre of mass and inertia where its colliders are.
///
/// A prop's `Mass` sits on its rigid body. When the colliders hang on child nodes (e.g. `box`
/// hints on the parts of a cabinet) and not on the body itself, Avian counts that mass as a
/// point at the body's origin, so a tall cabinet gets its centre of mass at the floor. Here the
/// colliders' own mass distribution is scaled to the prop's mass and set explicitly.
fn place_mass_at_colliders(
    mut commands: Commands,
    changed: Query<&ColliderOf, Or<(Changed<ColliderTransform>, Changed<ColliderMassProperties>)>>,
    props: Query<(&Mass, Option<&ColliderMassProperties>), With<Prop>>,
    helper: MassPropertyHelper,
) {
    let mut done = Vec::new();
    for &ColliderOf { body } in &changed {
        if done.contains(&body) {
            continue;
        }
        done.push(body);
        let Ok((mass, own)) = props.get(body) else {
            continue;
        };
        let mut shape = helper.descendants_mass_properties(body);
        if let Some(own) = own {
            shape += **own;
        }
        if shape.mass <= 0.0 {
            continue;
        }
        shape.set_mass(mass.0, true);
        commands.entity(body).insert((
            CenterOfMass(shape.center_of_mass),
            AngularInertia::new_with_local_frame(
                shape.principal_angular_inertia,
                shape.local_inertial_frame,
            ),
            NoAutoCenterOfMass,
            NoAutoAngularInertia,
        ));
    }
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
    /// A friendly NPC's body: it does not collide with the player, so it never blocks the
    /// player in a narrow passage.
    Ally,
}

impl GameLayer {
    /// Layers of the colliders of a held prop.
    pub fn held() -> CollisionLayers {
        CollisionLayers::new(
            GameLayer::Held,
            [GameLayer::Default, GameLayer::Held, GameLayer::Ally],
        )
    }

    /// Layers of a friendly NPC's body: everything but the player.
    pub fn ally() -> CollisionLayers {
        CollisionLayers::new(
            GameLayer::Ally,
            [GameLayer::Default, GameLayer::Held, GameLayer::Ally],
        )
    }
}
