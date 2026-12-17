//! "Camera motion" section of the movement and view panel (F11): the camera motion values, test
//! buttons for hits and trauma, a fear slider, and saving to `camera_motion.ron`.

use bevy::prelude::*;
use bevy_inspector_egui::bevy_egui::egui;
use bevy_inspector_egui::bevy_inspector;

use super::panels::{save_button, save_file};
use crate::player::{CameraMotionSettings, CameraMotionState, LookAngles, Player};
use crate::{CameraHit, CameraTrauma, FearLevel};

const CAMERA_MOTION_FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/settings/camera_motion.ron"
);

/// Test hits: label and direction relative to the view (forward is -Z).
const TEST_HITS: [(&str, Vec3); 4] = [
    ("front", Vec3::NEG_Z),
    ("left", Vec3::NEG_X),
    ("right", Vec3::X),
    ("behind", Vec3::Z),
];
/// Trauma the test buttons add.
const TEST_TRAUMA: [f32; 2] = [0.3, 1.0];

pub(super) fn camera_motion_section(world: &mut World, ui: &mut egui::Ui) {
    ui.push_id("camera_motion", |ui| {
        bevy_inspector::ui_for_resource::<CameraMotionSettings>(world, ui);
    });
    if save_button(ui, CAMERA_MOTION_FILE) {
        save_file(
            CAMERA_MOTION_FILE,
            world.resource::<CameraMotionSettings>().to_file_text(),
        );
    }

    ui.separator();
    ui.label("Test");
    ui.horizontal_wrapped(|ui| {
        ui.label("Hit from");
        for (label, direction) in TEST_HITS {
            if ui.button(label).clicked() {
                test_hit(world, direction);
            }
        }
    });
    ui.horizontal(|ui| {
        for amount in TEST_TRAUMA {
            if ui.button(format!("Trauma +{amount}")).clicked() {
                world.trigger(CameraTrauma(amount));
            }
        }
        let trauma = world.resource::<CameraMotionState>().trauma;
        ui.label(format!("now {trauma:.2}"));
    });
    let mut fear = world.resource::<FearLevel>().0;
    if ui
        .add(egui::Slider::new(&mut fear, 0.0..=1.0).text("Fear level"))
        .on_hover_text("Set by gameplay later; here only for testing (not saved).")
        .changed()
    {
        world.resource_mut::<FearLevel>().0 = fear;
    }
}

/// A full-strength hit from `direction` relative to where the camera looks.
fn test_hit(world: &mut World, direction: Vec3) {
    let yaw = world
        .query_filtered::<&LookAngles, With<Player>>()
        .iter(world)
        .next()
        .map_or(0.0, |angles| angles.yaw);
    world.trigger(CameraHit {
        from: Quat::from_rotation_y(yaw) * direction,
        strength: 1.0,
    });
}
