//! Final image treatment: colour grading, vignette, chromatic aberration, lens distortion and
//! film grain for every 3D camera, plus short camera shocks for gameplay.
//!
//! - Defaults come from `post` in the render settings. Inside a [`PostZone`] the zone's
//!   values apply; switching zones blends over `post.blend_secs`, like exposure and fog.
//! - Gameplay code: `commands.trigger(CameraShock { strength, duration })` briefly raises
//!   vignette, chromatic aberration and lens distortion (hits, scares, dizziness).
//! - Vignette, chromatic aberration and lens distortion are Bevy's built-in effect stack (one
//!   fullscreen pass before tonemapping). Film grain is a small custom fullscreen shader that
//!   runs after tonemapping and anti-aliasing, so the grain stays crisp.

use bevy::core_pipeline::Core3dSystems;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::BoxedSystem;
use bevy::post_process::effect_stack::{ChromaticAberration, LensDistortion, Vignette};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::render::view::ColorGrading;
use bevy::shader::ShaderRef;
use bevy::transform::TransformSystems;

use super::RenderSettings;
use super::zones::{ZoneProbe, ZoneVolume, approach, probe_point, zone_at};

const FILM_GRAIN_SHADER: &str = "shaders/film_grain.wesl";
/// Lens distortion also zooms in a little so the stretched edges stay off screen.
const DISTORTION_ZOOM: f32 = 0.5;

pub(super) fn plugin(app: &mut App) {
    // Bevy's render plugin already requires ColorGrading on cameras; tests run without it.
    let _ = app.try_register_required_components::<Camera3d, ColorGrading>();
    app.add_plugins(FullscreenMaterialPlugin::<FilmGrain>::default())
        .register_required_components::<Camera3d, PostAdaptation>()
        // Bevy's own defaults are strong; start switched off until the settings apply.
        .register_required_components_with::<Camera3d, Vignette>(|| Vignette {
            intensity: 0.0,
            ..default()
        })
        .register_required_components_with::<Camera3d, ChromaticAberration>(|| {
            ChromaticAberration {
                intensity: 0.0,
                ..default()
            }
        })
        .register_required_components_with::<Camera3d, LensDistortion>(|| LensDistortion {
            intensity: 0.0,
            ..default()
        })
        .init_resource::<ShockState>()
        .add_observer(start_shock)
        .add_systems(
            PostUpdate,
            (pick_target_post, blend_post, decay_shock, apply_post)
                .chain()
                .after(TransformSystems::Propagate),
        );
}

/// Zone with its own image treatment; the box comes from the [`ZoneVolume`] on the same
/// entity. Unset values keep the defaults from the render settings.
#[derive(Component, Reflect, Debug, Clone, Default, PartialEq)]
#[reflect(Component)]
#[require(ZoneVolume)]
pub struct PostZone {
    pub temperature: Option<f32>,
    pub tint: Option<f32>,
    pub saturation: Option<f32>,
    pub contrast: Option<f32>,
    pub shadows_lift: Option<f32>,
    pub vignette: Option<f32>,
    pub film_grain: Option<f32>,
}

/// Briefly raises vignette, chromatic aberration and lens distortion, then fades out.
/// A weaker shock doesn't cut a stronger one short.
#[derive(Event, Debug, Clone, Copy)]
pub struct CameraShock {
    /// 0..1; 1 reaches the peak values from `post.shock` in the render settings.
    pub strength: f32,
    /// Seconds until the shock has faded completely.
    pub duration: f32,
}

/// The blended values; one field per blendable setting.
#[derive(Reflect, Debug, Clone, Copy, Default, PartialEq)]
pub struct PostValues {
    pub temperature: f32,
    pub tint: f32,
    pub saturation: f32,
    pub contrast: f32,
    pub shadows_lift: f32,
    pub vignette: f32,
    pub film_grain: f32,
}

impl PostValues {
    fn from_settings(settings: &RenderSettings) -> Self {
        let post = &settings.post;
        Self {
            temperature: post.grading.temperature,
            tint: post.grading.tint,
            saturation: post.grading.saturation,
            contrast: post.grading.contrast,
            shadows_lift: post.grading.shadows_lift,
            vignette: post.vignette.intensity,
            film_grain: post.film_grain.intensity,
        }
    }

    fn with_zone(self, zone: &PostZone) -> Self {
        Self {
            temperature: zone.temperature.unwrap_or(self.temperature),
            tint: zone.tint.unwrap_or(self.tint),
            saturation: zone.saturation.unwrap_or(self.saturation),
            contrast: zone.contrast.unwrap_or(self.contrast),
            shadows_lift: zone.shadows_lift.unwrap_or(self.shadows_lift),
            vignette: zone.vignette.unwrap_or(self.vignette),
            film_grain: zone.film_grain.unwrap_or(self.film_grain),
        }
    }

    fn to_array(self) -> [f32; 7] {
        [
            self.temperature,
            self.tint,
            self.saturation,
            self.contrast,
            self.shadows_lift,
            self.vignette,
            self.film_grain,
        ]
    }

    fn from_array(a: [f32; 7]) -> Self {
        Self {
            temperature: a[0],
            tint: a[1],
            saturation: a[2],
            contrast: a[3],
            shadows_lift: a[4],
            vignette: a[5],
            film_grain: a[6],
        }
    }
}

/// Current state of a camera's post-processing blend.
#[derive(Component, Reflect, Debug, Clone, Default)]
#[reflect(Component)]
pub struct PostAdaptation {
    pub current: PostValues,
    pub target: PostValues,
    /// Set after the first frame; before that the values jump straight to the target.
    initialized: bool,
}

/// How strong the running camera shock is right now (0..1) and how fast it fades.
#[derive(Resource, Debug, Default)]
struct ShockState {
    level: f32,
    fade_per_sec: f32,
}

/// Film grain parameters as the shader sees them (`assets/shaders/film_grain.wesl`).
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Default, Debug, PartialEq)]
#[extract_app(RenderApp)]
pub struct FilmGrain {
    pub intensity: f32,
    pub block_size: f32,
    /// Changes `fps` times per second to pick a new grain pattern.
    pub seed: f32,
    pub shadow_boost: f32,
}

impl FullscreenMaterial for FilmGrain {
    fn fragment_shader() -> ShaderRef {
        FILM_GRAIN_SHADER.into()
    }

    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        // After tonemapping and anti-aliasing: SMAA would treat grain as edges.
        system
            .in_set(Core3dSystems::PostProcess)
            .after(tonemapping)
            .after(bevy::anti_alias::smaa::smaa)
            .after(bevy::anti_alias::fxaa::fxaa)
    }
}

fn pick_target_post(
    settings: Res<RenderSettings>,
    zones: Query<(&ZoneVolume, &GlobalTransform, &PostZone)>,
    mut cameras: Query<(&GlobalTransform, Option<&ZoneProbe>, &mut PostAdaptation)>,
) {
    let defaults = PostValues::from_settings(&settings);
    for (camera_transform, probe, mut adaptation) in &mut cameras {
        let target = match zone_at(zones.iter(), probe_point(camera_transform, probe)) {
            Some(zone) => defaults.with_zone(zone),
            None => defaults,
        };
        if adaptation.target != target {
            adaptation.target = target;
        }
    }
}

fn blend_post(
    time: Res<Time>,
    settings: Res<RenderSettings>,
    mut cameras: Query<&mut PostAdaptation>,
) {
    let secs = settings.post.blend_secs;
    let delta = time.delta_secs();
    for mut adaptation in &mut cameras {
        let a = &mut *adaptation;
        if !a.initialized {
            a.current = a.target;
            a.initialized = true;
            continue;
        }
        if a.current == a.target {
            continue;
        }
        let current = a.current.to_array();
        let target = a.target.to_array();
        a.current = PostValues::from_array(std::array::from_fn(|i| {
            approach(current[i], target[i], secs, delta)
        }));
    }
}

fn start_shock(shock: On<CameraShock>, mut state: ResMut<ShockState>) {
    let strength = shock.strength.clamp(0.0, 1.0);
    if strength < state.level {
        return;
    }
    state.level = strength;
    state.fade_per_sec = strength / shock.duration.max(0.01);
}

fn decay_shock(time: Res<Time>, mut state: ResMut<ShockState>) {
    if state.level > 0.0 {
        state.level = (state.level - state.fade_per_sec * time.delta_secs()).max(0.0);
    }
}

#[allow(clippy::type_complexity)]
fn apply_post(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<RenderSettings>,
    shock: Res<ShockState>,
    mut cameras: Query<(
        Entity,
        &PostAdaptation,
        &mut ColorGrading,
        &mut Vignette,
        &mut ChromaticAberration,
        &mut LensDistortion,
        Option<&mut FilmGrain>,
    )>,
) {
    let post = &settings.post;
    // Ease out: strong at the start, a soft tail.
    let shock = shock.level * shock.level;
    for (entity, adaptation, mut grading, mut vignette, mut aberration, mut distortion, grain) in
        &mut cameras
    {
        if !post.enabled {
            grading.set_if_neq(ColorGrading::default());
            vignette.intensity = 0.0;
            aberration.intensity = 0.0;
            distortion.intensity = 0.0;
            if grain.is_some() {
                commands.entity(entity).remove::<FilmGrain>();
            }
            continue;
        }
        let values = adaptation.current;
        grading.set_if_neq(color_grading(&values, post.grading.hue));

        vignette.intensity = (values.vignette + shock * post.shock.vignette).clamp(0.0, 1.0);
        vignette.radius = post.vignette.radius;
        vignette.smoothness = post.vignette.smoothness;
        let [r, g, b] = post.vignette.color;
        vignette.color = Color::linear_rgb(r, g, b);

        aberration.intensity = post.chromatic_aberration + shock * post.shock.chromatic_aberration;

        distortion.intensity = shock * post.shock.lens_distortion;
        distortion.scale = 1.0 + distortion.intensity.abs() * DISTORTION_ZOOM;

        let film_grain = FilmGrain {
            intensity: values.film_grain,
            block_size: post.film_grain.block_size.max(1.0),
            seed: (time.elapsed_secs() * post.film_grain.fps.max(1.0)).floor() % 4096.0,
            shadow_boost: post.film_grain.shadow_boost,
        };
        let grain_on = post.film_grain.enabled && film_grain.intensity > 1e-4;
        match (grain, grain_on) {
            (Some(mut grain), true) => {
                grain.set_if_neq(film_grain);
            }
            (None, true) => {
                commands.entity(entity).insert(film_grain);
            }
            (Some(_), false) => {
                commands.entity(entity).remove::<FilmGrain>();
            }
            (None, false) => {}
        }
    }
}

fn color_grading(values: &PostValues, hue: f32) -> ColorGrading {
    let mut grading = ColorGrading::default();
    grading.global.temperature = values.temperature;
    grading.global.tint = values.tint;
    grading.global.hue = hue;
    grading.global.post_saturation = values.saturation;
    for section in grading.all_sections_mut() {
        section.contrast = values.contrast;
    }
    grading.shadows.lift = values.shadows_lift;
    grading
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .init_resource::<RenderSettings>()
            .add_plugins(plugin);
        app
    }

    fn advance(app: &mut App, secs: f32) {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            secs,
        )));
        app.update();
    }

    #[test]
    fn camera_gets_defaults_and_blends_into_zone() {
        let mut app = app();
        let camera = app.world_mut().spawn(Camera3d::default()).id();
        app.update();
        let defaults = RenderSettings::default().post;
        let vignette = app.world().get::<Vignette>(camera).unwrap();
        assert_eq!(vignette.intensity, defaults.vignette.intensity);
        let aberration = app.world().get::<ChromaticAberration>(camera).unwrap();
        assert_eq!(aberration.intensity, defaults.chromatic_aberration);
        assert!(
            app.world().get::<FilmGrain>(camera).is_none(),
            "grain is off by default"
        );
        app.world_mut()
            .resource_mut::<RenderSettings>()
            .post
            .film_grain
            .enabled = true;
        app.update();
        assert!(app.world().get::<FilmGrain>(camera).is_some());

        app.world_mut().spawn((
            PostZone {
                saturation: Some(0.2),
                film_grain: Some(0.0),
                ..default()
            },
            ZoneVolume {
                half_extents: Vec3::splat(5.0),
                ..default()
            },
        ));
        app.update();
        let adaptation = app.world().get::<PostAdaptation>(camera).unwrap();
        assert_eq!(adaptation.target.saturation, 0.2);
        assert!(
            adaptation.current.saturation > 0.2,
            "should blend, not jump"
        );

        for _ in 0..40 {
            advance(&mut app, 0.25);
        }
        let grading = app.world().get::<ColorGrading>(camera).unwrap();
        assert!((grading.global.post_saturation - 0.2).abs() < 0.01);
        assert!(
            app.world().get::<FilmGrain>(camera).is_none(),
            "zone without grain removes the pass"
        );
    }

    #[test]
    fn shock_peaks_and_fades() {
        let mut app = app();
        let camera = app.world_mut().spawn(Camera3d::default()).id();
        app.update();
        app.world_mut().trigger(CameraShock {
            strength: 1.0,
            duration: 1.0,
        });
        app.update();
        let shock = RenderSettings::default().post.shock;
        let distortion = app.world().get::<LensDistortion>(camera).unwrap();
        assert!((distortion.intensity - shock.lens_distortion).abs() < 0.05);

        // A weaker shock doesn't cut the running one short.
        app.world_mut().trigger(CameraShock {
            strength: 0.1,
            duration: 0.1,
        });
        app.update();
        assert!(app.world().resource::<ShockState>().level > 0.9);

        // Bevy caps one frame at 0.25 s.
        for _ in 0..5 {
            advance(&mut app, 0.25);
        }
        let distortion = app.world().get::<LensDistortion>(camera).unwrap();
        assert_eq!(distortion.intensity, 0.0);
    }

    #[test]
    fn disabled_turns_everything_off() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<RenderSettings>()
            .post
            .enabled = false;
        let camera = app.world_mut().spawn(Camera3d::default()).id();
        app.update();
        app.update();
        assert_eq!(app.world().get::<Vignette>(camera).unwrap().intensity, 0.0);
        assert_eq!(
            app.world()
                .get::<ChromaticAberration>(camera)
                .unwrap()
                .intensity,
            0.0
        );
        assert!(app.world().get::<FilmGrain>(camera).is_none());
        assert_eq!(
            app.world().get::<ColorGrading>(camera).unwrap(),
            &ColorGrading::default()
        );
    }
}
