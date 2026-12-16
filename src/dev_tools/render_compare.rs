//! Comparison keys for the image pipeline (they override `RenderSettings` until
//! `assets/settings/render.ron` is saved again):
//!
//! - F5: cycle tonemappers
//! - F6: toggle anti-aliasing between SMAA and MSAA 4x
//! - F7: toggle shadow filtering between Gaussian and Hardware2x2
//! - F8: toggle bloom on and off
//! - F9: toggle SSAO on and off
//! - F10: toggle volumetric fog on and off
//! - F11: spawn the next particle effect 2 m in front of the camera

use bevy::prelude::*;

use crate::atmosphere::{
    AntiAliasing, EffectKind, RenderSettings, ShadowFiltering, SmaaQuality, SpawnEffect,
};

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            cycle_tonemapping,
            toggle_anti_aliasing,
            toggle_shadow_filtering,
            toggle_bloom,
            toggle_ssao,
            toggle_volumetric,
            spawn_test_effect,
        ),
    );
}

fn cycle_tonemapping(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<RenderSettings>) {
    if keys.just_pressed(KeyCode::F5) {
        settings.tonemapping = settings.tonemapping.next();
        info!("Tonemapping: {:?}", settings.tonemapping);
    }
}

fn toggle_anti_aliasing(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<RenderSettings>) {
    if keys.just_pressed(KeyCode::F6) {
        settings.anti_aliasing = match settings.anti_aliasing {
            AntiAliasing::Msaa4 => AntiAliasing::Smaa(SmaaQuality::High),
            AntiAliasing::Smaa(_) | AntiAliasing::Off => AntiAliasing::Msaa4,
        };
        info!("Anti-aliasing: {:?}", settings.anti_aliasing);
    }
}

fn toggle_shadow_filtering(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<RenderSettings>) {
    if keys.just_pressed(KeyCode::F7) {
        let filtering = &mut settings.shadows.filtering;
        *filtering = match filtering {
            ShadowFiltering::Gaussian => ShadowFiltering::Hardware2x2,
            ShadowFiltering::Hardware2x2 => ShadowFiltering::Gaussian,
        };
        info!("Shadow filtering: {:?}", settings.shadows.filtering);
    }
}

fn toggle_bloom(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<RenderSettings>) {
    if keys.just_pressed(KeyCode::F8) {
        settings.bloom.enabled = !settings.bloom.enabled;
        info!(
            "Bloom: {}",
            if settings.bloom.enabled { "on" } else { "off" }
        );
    }
}

fn toggle_ssao(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<RenderSettings>) {
    if keys.just_pressed(KeyCode::F9) {
        settings.ssao.enabled = !settings.ssao.enabled;
        info!("SSAO: {}", if settings.ssao.enabled { "on" } else { "off" });
    }
}

fn toggle_volumetric(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<RenderSettings>) {
    if keys.just_pressed(KeyCode::F10) {
        settings.volumetric.enabled = !settings.volumetric.enabled;
        let state = if settings.volumetric.enabled {
            "on"
        } else {
            "off"
        };
        info!("Volumetric fog: {state}");
    }
}

fn spawn_test_effect(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut next: Local<usize>,
) {
    const EFFECTS: [EffectKind; 4] = [
        EffectKind::Sparks,
        EffectKind::Debris,
        EffectKind::Embers,
        EffectKind::Smoke,
    ];
    if !keys.just_pressed(KeyCode::F11) {
        return;
    }
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    let kind = EFFECTS[*next % EFFECTS.len()];
    *next += 1;
    commands.trigger(SpawnEffect {
        kind,
        position: camera.translation() + camera.forward() * 2.0,
        direction: Vec3::Y,
        count: Some(30),
    });
    info!("Particle effect: {kind:?}");
}
