//! The level's default lighting from upstruct: exposure and ambient light outside of any zone.
//!
//! upstruct writes the project's default camera into the glTF scene extras:
//!
//! ```json
//! { "lighting": { "exposure": 9.7, "ambient_colour": [1, 1, 1], "ambient_brightness": 80 } }
//! ```
//!
//! `exposure` is EV100, `ambient_brightness` uses `AmbientLight::brightness` units and the
//! colour is linear RGB. Every value is optional; a missing one (or a level without the key)
//! falls back to `exposure.default_ev100` / `ambient` from the render settings. Zones still
//! override these values inside their volume. Only the level scene counts (see
//! [`LevelScene`]); other models carry their own project's defaults.

use bevy::gltf::GltfSceneExtras;
use bevy::prelude::*;
use serde::Deserialize;

use crate::level::{LevelScene, LoadLevel, in_level};

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<LevelLighting>()
        .add_observer(forget_level_lighting)
        .add_systems(Update, read_level_lighting);
}

/// The next level brings its own defaults (or none).
fn forget_level_lighting(_: On<LoadLevel>, mut level: ResMut<LevelLighting>) {
    level.set_if_neq(LevelLighting::default());
}

/// Default lighting of the loaded level; `None` = use the render settings.
#[derive(Resource, Reflect, Debug, Clone, Default, PartialEq)]
#[reflect(Resource)]
pub struct LevelLighting {
    /// EV100 outside of exposure zones.
    pub ev100: Option<f32>,
    /// Linear RGB tint of the ambient light outside of ambient zones.
    pub ambient_color: Option<[f32; 3]>,
    /// Ambient brightness outside of ambient zones.
    pub ambient_brightness: Option<f32>,
}

#[derive(Deserialize)]
struct SceneExtras {
    lighting: Option<LightingExtras>,
}

#[derive(Deserialize)]
struct LightingExtras {
    exposure: Option<f32>,
    /// upstruct spells it `ambient_colour` here (zone keys use `ambient_color`).
    #[serde(alias = "ambient_colour")]
    ambient_color: Option<[f32; 3]>,
    ambient_brightness: Option<f32>,
}

fn parse(json: &str) -> Option<LevelLighting> {
    let lighting = serde_json::from_str::<SceneExtras>(json).ok()?.lighting?;
    Some(LevelLighting {
        ev100: lighting.exposure,
        ambient_color: lighting.ambient_color,
        ambient_brightness: lighting.ambient_brightness.filter(|b| *b >= 0.0),
    })
}

fn read_level_lighting(
    scenes: Query<(Entity, &GltfSceneExtras), Added<GltfSceneExtras>>,
    parents: Query<&ChildOf>,
    levels: Query<(), With<LevelScene>>,
    mut level: ResMut<LevelLighting>,
) {
    for (entity, extras) in &scenes {
        if !in_level(entity, &parents, &levels) {
            continue;
        }
        if let Some(lighting) = parse(&extras.value)
            && level.set_if_neq(lighting.clone())
        {
            info!("Default lighting from the level: {lighting:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_upstruct_lighting_with_british_spelling() {
        let level = parse(
            r#"{ "lighting": { "exposure": 9.7, "ambient_colour": [1, 0.5, 0], "ambient_brightness": 80 },
                 "texel_density": 32 }"#,
        )
        .unwrap();
        assert_eq!(level.ev100, Some(9.7));
        assert_eq!(level.ambient_color, Some([1.0, 0.5, 0.0]));
        assert_eq!(level.ambient_brightness, Some(80.0));
    }

    #[test]
    fn missing_values_stay_unset() {
        assert_eq!(parse(r#"{ "texel_density": 32 }"#), None);
        let level = parse(r#"{ "lighting": { "ambient_color": [0, 0, 1] } }"#).unwrap();
        assert_eq!(level.ev100, None);
        assert_eq!(level.ambient_brightness, None);
        assert_eq!(level.ambient_color, Some([0.0, 0.0, 1.0]));
    }

    #[test]
    fn scene_extras_set_the_level_lighting() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(plugin);
        app.update();
        assert_eq!(
            *app.world().resource::<LevelLighting>(),
            LevelLighting::default()
        );
        // A prop or character brings its own project's lighting: ignored.
        app.world_mut().spawn(GltfSceneExtras {
            value: r#"{ "lighting": { "exposure": 9 } }"#.into(),
        });
        app.update();
        assert_eq!(app.world().resource::<LevelLighting>().ev100, None);

        let level = app.world_mut().spawn(LevelScene).id();
        app.world_mut().spawn((
            ChildOf(level),
            GltfSceneExtras {
                value: r#"{ "lighting": { "exposure": 5 } }"#.into(),
            },
        ));
        app.update();
        assert_eq!(app.world().resource::<LevelLighting>().ev100, Some(5.0));
    }
}
