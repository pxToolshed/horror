//! Drawers: parts of furniture that slide along a rail and can never leave it.
//!
//! Neutral module: `models` turns level nodes with a `"drawer"` key into drawers, `interaction`
//! lets the player pull them by hand.
//!
//! A drawer is a kinematic body, not a dynamic one on a joint: this module alone decides where
//! it is, so no pull, throw or collision can force it past its end stops, tilt it or make it
//! jam. Things lying in it are ordinary props and ride along on its floor.

use avian3d::prelude::*;
use bevy::prelude::*;

/// Speed below which a drawer that was let go stops gliding (m/s).
const MIN_GLIDE_SPEED: f32 = 0.01;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<Drawer>()
        .add_systems(FixedUpdate, slide_drawers.in_set(SlideDrawers))
        .add_systems(
            FixedPostUpdate,
            find_rails.after(PhysicsSystems::StepSimulation),
        );
}

/// Moves the drawers; whoever pulls on one ([`Drawer::speed`]) runs before.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SlideDrawers;

/// A drawer: slides along its node's local +Z (the front in UpStruct) between closed and
/// `travel`.
#[derive(Component, Reflect, Debug, Clone, Copy)]
#[reflect(Component)]
#[require(RigidBody::Kinematic, TransformInterpolation)]
pub struct Drawer {
    /// How far it can be pulled out (m).
    pub travel: f32,
    /// How far it is pulled out (m), 0 = closed.
    pub open: f32,
    /// Speed along the rail (m/s), positive opens. Set while someone pulls; otherwise the
    /// drawer glides to a stop.
    pub speed: f32,
    /// How quickly it loses speed when nobody pulls (1/s).
    pub glide_damping: f32,
}

impl Drawer {
    /// A drawer that is modelled `open` metres pulled out.
    pub fn new(travel: f32, open: f32) -> Self {
        Self {
            travel,
            open: open.clamp(0.0, travel),
            speed: 0.0,
            glide_damping: 5.0,
        }
    }

    /// Moves the drawer by one step, up to its end stops.
    fn advance(&mut self, delta_secs: f32) {
        let wanted = self.open + self.speed * delta_secs;
        self.open = wanted.clamp(0.0, self.travel);
        if self.open != wanted {
            self.speed = 0.0;
        }
        self.speed *= (-self.glide_damping * delta_secs).exp();
        if self.speed.abs() < MIN_GLIDE_SPEED {
            self.speed = 0.0;
        }
    }
}

/// Where a drawer runs (world space). Found once physics knows where the body is.
#[derive(Component, Debug, Clone, Copy)]
pub struct Rail {
    /// Position of the body when closed.
    closed: Vec3,
    /// Direction in which the drawer opens.
    pub axis: Vec3,
}

fn find_rails(
    mut commands: Commands,
    drawers: Query<(Entity, &Drawer, &Position, &Rotation), Without<Rail>>,
) {
    for (entity, drawer, position, rotation) in &drawers {
        let axis = rotation.0 * Vec3::Z;
        commands.entity(entity).insert(Rail {
            closed: position.0 - axis * drawer.open,
            axis,
        });
    }
}

fn slide_drawers(
    mut drawers: Query<(&mut Drawer, &Rail, &Position, &mut LinearVelocity)>,
    time: Res<Time>,
) {
    let delta_secs = time.delta_secs();
    for (mut drawer, rail, position, mut velocity) in &mut drawers {
        if drawer.speed != 0.0 {
            drawer.advance(delta_secs);
        }
        // Aiming at the exact place (instead of adding up speeds) keeps the body on its rail.
        let target = rail.closed + rail.axis * drawer.open;
        let offset = target - position.0;
        let wanted = if offset.length_squared() < 1e-10 {
            Vec3::ZERO
        } else {
            offset / delta_secs
        };
        velocity.set_if_neq(LinearVelocity(wanted));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::props::Prop;

    #[test]
    fn stops_at_both_ends() {
        let mut drawer = Drawer::new(0.4, 0.1);
        drawer.speed = 100.0;
        drawer.advance(0.1);
        assert_eq!((drawer.open, drawer.speed), (0.4, 0.0));
        drawer.speed = -100.0;
        drawer.advance(0.1);
        assert_eq!((drawer.open, drawer.speed), (0.0, 0.0));
    }

    #[test]
    fn glides_to_a_stop() {
        let mut drawer = Drawer::new(10.0, 0.0);
        drawer.speed = 1.0;
        for _ in 0..200 {
            drawer.advance(1.0 / 64.0);
        }
        assert_eq!(drawer.speed, 0.0);
        assert!(drawer.open > 0.1 && drawer.open < 0.3, "{}", drawer.open);
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            bevy::world_serialization::WorldSerializationPlugin,
            PhysicsPlugins::default(),
            plugin,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 64.0,
        )));
        app.finish();
        app
    }

    fn run(app: &mut App, secs: f32) {
        for _ in 0..(secs * 64.0) as u32 {
            app.update();
        }
    }

    /// A turned drawer inside a static level, with a prop that has fallen asleep in it, is
    /// pulled hard: it ends exactly at its stop and takes the prop along.
    #[test]
    fn carries_sleeping_props_and_never_leaves_its_rail() {
        let mut app = app();
        let start = Vec3::new(2.0, 1.0, -3.0);
        // Local +Z becomes world +X.
        let turn = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let level = app.world_mut().spawn(RigidBody::Static).id();
        let drawer = app
            .world_mut()
            .spawn((
                Drawer::new(0.4, 0.0),
                Transform::from_translation(start).with_rotation(turn),
                ChildOf(level),
            ))
            .id();
        // Floor and back of the drawer.
        app.world_mut().spawn((
            Collider::cuboid(0.6, 0.02, 0.5),
            Transform::default(),
            ChildOf(drawer),
        ));
        app.world_mut().spawn((
            Collider::cuboid(0.6, 0.15, 0.02),
            Transform::from_xyz(0.0, 0.07, -0.24),
            ChildOf(drawer),
        ));
        let photo = app
            .world_mut()
            .spawn((
                Prop,
                RigidBody::Dynamic,
                Mass(0.1),
                Collider::cuboid(0.12, 0.01, 0.2),
                Transform::from_translation(start + Vec3::Y * 0.016),
            ))
            .id();
        run(&mut app, 3.0);
        assert!(app.world().get::<Sleeping>(photo).is_some(), "still awake");

        for _ in 0..128 {
            app.world_mut().get_mut::<Drawer>(drawer).unwrap().speed = 0.8;
            app.update();
        }
        run(&mut app, 1.0);

        let at = app.world().get::<Position>(drawer).unwrap().0;
        assert!(at.distance(start + Vec3::X * 0.4) < 1e-3, "drawer at {at}");
        let at = app.world().get::<Position>(photo).unwrap().0;
        assert!(at.x > start.x + 0.2, "photo left behind at {at}");
        assert!((at.y - start.y).abs() < 0.05, "photo at {at}");
    }
}
