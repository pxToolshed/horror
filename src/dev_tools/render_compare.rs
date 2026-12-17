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
//! - Shift+F11: put the next decal where the camera looks
//!
//! Picking another `quality` in the inspector (F4) switches the preset like Shift+F5 does.

use bevy::prelude::*;

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};

use crate::atmosphere::{
    AntiAliasing, CameraShock, DecalKind, EffectKind, Quality, RenderSettings, ShadowFiltering,
    SmaaQuality, SpawnDecal, SpawnEffect, UserSettings,
};
use crate::player::Player;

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
            spawn_test_decal,
            toggle_post_process,
            cycle_quality,
            quality_from_inspector,
        ),
    );
}

fn cycle_tonemapping(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<RenderSettings>) {
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if keys.just_pressed(KeyCode::F5) && !shift {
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

/// Shift+F5 cycles the quality presets like the options menu would (saved to the user
/// settings file).
fn cycle_quality(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<RenderSettings>,
    mut user: ResMut<UserSettings>,
) {
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if keys.just_pressed(KeyCode::F5) && shift {
        let quality = user.quality.unwrap_or(settings.quality).next();
        user.quality = Some(quality);
        info!("Quality: {quality:?}");
    }
}

/// `RenderSettings::quality` only names the resolved preset; editing it in the inspector would
/// change the label and nothing else. Hand such an edit to the player's settings instead, so
/// the preset actually applies (and is saved, like Shift+F5).
fn quality_from_inspector(
    settings: Res<RenderSettings>,
    mut user: ResMut<UserSettings>,
    mut last_seen: Local<Option<Quality>>,
) {
    let quality = settings.quality;
    if last_seen.replace(quality).is_none_or(|last| last == quality) {
        return;
    }
    // Changed by resolving the player's choice: nothing to hand over.
    if user.quality == Some(quality) {
        return;
    }
    user.quality = Some(quality);
    info!("Quality: {quality:?}");
}

/// F2 toggles all post effects, Shift+F2 plays a full-strength camera shock.
fn toggle_post_process(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut settings: ResMut<RenderSettings>,
) {
    if !keys.just_pressed(KeyCode::F2) {
        return;
    }
    if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        commands.trigger(CameraShock {
            strength: 1.0,
            duration: 1.2,
        });
        info!("Camera shock");
        return;
    }
    settings.post.enabled = !settings.post.enabled;
    let state = if settings.post.enabled { "on" } else { "off" };
    info!("Post-processing: {state}");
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
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if !keys.just_pressed(KeyCode::F11) || shift {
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

fn spawn_test_decal(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    players: Query<Entity, With<Player>>,
    spatial: SpatialQuery,
    mut next: Local<usize>,
) {
    const DECALS: [DecalKind; 5] = [
        DecalKind::Blood,
        DecalKind::BulletHole,
        DecalKind::Scorch,
        DecalKind::Puddle,
        DecalKind::Dirt,
    ];
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if !keys.just_pressed(KeyCode::F11) || !shift {
        return;
    }
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    // Look slightly down so a decal lands on the floor when nothing is straight ahead.
    let direction = (camera.forward().as_vec3() - Vec3::Y * 0.5).normalize();
    let Ok(direction) = Dir3::new(direction) else {
        return;
    };
    let Some(hit) = spatial.cast_ray(
        camera.translation(),
        direction,
        20.0,
        true,
        // The camera sits inside the player's collider; skip it.
        &SpatialQueryFilter::default().with_excluded_entities(players.iter()),
    ) else {
        return;
    };
    let kind = DECALS[*next % DECALS.len()];
    *next += 1;
    commands.trigger(SpawnDecal {
        kind,
        position: camera.translation() + direction * hit.distance,
        normal: hit.normal,
        size: None,
        angle: *next as f32,
    });
    info!("Decal: {kind:?}");
}
