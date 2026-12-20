//! Foot drift: how far a planted foot slides while it should stand still. A foot counts as
//! planted from its contact phase for [`STANCE_SHARE`] of the walk cycle; its bone (the ankle)
//! should keep its place then. A clip whose speed setting does not fit, or contacts at other
//! phases, show up here. Measured while walking fully shows over Idle.
//!
//! The stats overlay (F3, full) shows the last stance's largest drift per foot. With the
//! collision shapes (F1) a line runs from where the foot landed to where it is now: green while
//! within [`DRIFT_TOLERANCE`], red beyond.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use crate::player::{Foot, Gait, Player};

/// Share of the walk cycle after a foot's contact during which the ankle should keep its place.
/// Shorter than the stance: the heel lifts well before the toes push off.
const STANCE_SHARE: f32 = 0.3;
/// Drift (m) that still counts as planted; the ankle moves a little as the foot rolls.
pub(super) const DRIFT_TOLERANCE: f32 = 0.03;
/// Walking must show at least this much over Idle to measure.
const MIN_WALK_WEIGHT: f32 = 0.95;
const MARKER_RADIUS: f32 = 0.05;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<FootDrift>()
        .add_systems(PostUpdate, measure_drift.after(TransformSystems::Propagate))
        .add_systems(Update, draw_drift);
}

/// Per foot (left, right): where it landed, the drift so far in this stance and the largest
/// drift of the last finished stance (m).
#[derive(Resource, Default, Debug)]
pub(super) struct FootDrift {
    anchors: [Option<Vec3>; 2],
    current: [Vec3; 2],
    drift: [f32; 2],
    pub(super) last: [Option<f32>; 2],
}

fn measure_drift(
    gait: Single<&Gait, With<Player>>,
    feet: Query<(&Foot, &GlobalTransform)>,
    mut drift: ResMut<FootDrift>,
) {
    for (foot, transform) in &feet {
        let index = *foot as usize;
        let position = transform.translation();
        let since_contact = (gait.phase - gait.contacts[index]).rem_euclid(1.0);
        let planted = gait.walk_weight >= MIN_WALK_WEIGHT && since_contact < STANCE_SHARE;
        drift.current[index] = position;
        match (planted, drift.anchors[index]) {
            (true, None) => {
                drift.anchors[index] = Some(position);
                drift.drift[index] = 0.0;
            }
            (true, Some(anchor)) => {
                let distance = (position - anchor).with_y(0.0).length();
                drift.drift[index] = drift.drift[index].max(distance);
            }
            (false, Some(_)) => {
                drift.anchors[index] = None;
                drift.last[index] = Some(drift.drift[index]);
            }
            (false, None) => {}
        }
    }
}

fn draw_drift(store: Res<GizmoConfigStore>, drift: Res<FootDrift>, mut gizmos: Gizmos) {
    if !store.config::<PhysicsGizmos>().0.enabled {
        return;
    }
    for index in 0..2 {
        let Some(anchor) = drift.anchors[index] else {
            continue;
        };
        let color = if drift.drift[index] > DRIFT_TOLERANCE {
            Color::srgb(1.0, 0.2, 0.2)
        } else {
            Color::srgb(0.2, 1.0, 0.2)
        };
        let current = drift.current[index].with_y(anchor.y);
        gizmos.line(anchor, current, color);
        gizmos.circle(
            Isometry3d::new(anchor, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            MARKER_RADIUS,
            color,
        );
    }
}
