//! The stalker's tuning values, loaded from `assets/settings/stalker.ron` (see
//! `npc/settings.rs` for how they are loaded and applied).

use bevy::prelude::*;
use bevy_tnua::builtins::{TnuaBuiltinDashConfig, TnuaBuiltinWalkConfig};
use serde::{Deserialize, Serialize};

use super::super::body::NpcSchemeConfig;
use super::super::detail::DetailRanges;
use super::super::perception::Perception;
use super::super::settings::NpcSettings;
use super::brain::StalkerBehavior;
use super::{BODY, Stalker};

/// How the stalker behaves. Units: metres, seconds, radians.
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct StalkerSettings {
    /// The stalker comes closer while the player is farther away than this (m).
    pub max_distance: f32,
    /// The stalker backs away while the player is closer than this (m). Between the two
    /// distances it stands and watches.
    pub min_distance: f32,
    /// How strongly being outside the distance band pushes towards approaching or backing
    /// away: score per metre. With [`consistency_bonus`](Self::consistency_bonus) this sets how
    /// far past a distance the stalker has to be before it changes its mind.
    pub distance_weight: f32,
    /// Bonus score for the behaviour that is already running, so the stalker does not flicker
    /// between two behaviours at a boundary.
    pub consistency_bonus: f32,
    /// Walking speed when approaching (m/s).
    pub walk_speed: f32,
    /// Speed when backing away (m/s).
    pub retreat_speed: f32,
    /// How fast the speed changes (m/s²).
    pub acceleration: f32,
    /// How fast the stalker turns to face the player (rad/s).
    pub turn_speed: f32,
    /// A prop counts as a threat only when it flies at least this fast (m/s).
    pub threat_min_speed: f32,
    /// A prop counts as a threat only when its flight path would pass the stalker's body
    /// centre closer than this (m).
    pub threat_miss_distance: f32,
    /// A prop counts as a threat only when it would arrive within this time (s).
    pub threat_horizon: f32,
    /// Half the opening angle of the cone in which the stalker notices flying props (rad);
    /// throws from outside it (e.g. from behind) are not noticed.
    pub vision_half_angle: f32,
    /// Time between noticing a threat and starting to dodge (s).
    pub reaction_time: f32,
    /// Length of a dodge step to the side (m).
    pub dodge_distance: f32,
    /// Speed of a dodge step (m/s).
    pub dodge_speed: f32,
    /// How much of it runs by its distance from the player (see `npc/detail.rs`).
    pub detail: DetailRanges,
}

impl Default for StalkerSettings {
    fn default() -> Self {
        Self {
            max_distance: 7.0,
            min_distance: 5.0,
            distance_weight: 4.0,
            consistency_bonus: 1.0,
            walk_speed: 2.0,
            retreat_speed: 1.6,
            acceleration: 20.0,
            turn_speed: 6.0,
            threat_min_speed: 4.0,
            threat_miss_distance: 1.0,
            threat_horizon: 1.5,
            vision_half_angle: 1.05,
            reaction_time: 0.2,
            dodge_distance: 1.5,
            dodge_speed: 7.0,
            detail: DetailRanges::default(),
        }
    }
}

impl StalkerSettings {
    /// Share of the walking speed when backing away.
    pub(super) fn retreat_factor(&self) -> f32 {
        if self.walk_speed > 0.0 {
            self.retreat_speed / self.walk_speed
        } else {
            0.0
        }
    }
}

impl NpcSettings for StalkerSettings {
    type Kind = Stalker;
    type Behavior = StalkerBehavior;
    const FILE: &'static str = "settings/stalker.ron";
    const EXTENSION: &'static str = "stalker.ron";
    const DESCRIPTION: &'static str = "Stalker behaviour";

    fn controller_config(&self) -> NpcSchemeConfig {
        NpcSchemeConfig {
            basis: TnuaBuiltinWalkConfig {
                speed: self.walk_speed,
                float_height: BODY.float_height,
                acceleration: self.acceleration,
                turning_angvel: self.turn_speed,
                ..Default::default()
            },
            dodge: TnuaBuiltinDashConfig {
                speed: self.dodge_speed,
                // After the step the stalker slows down to walking again.
                brake_to_speed: self.walk_speed,
                ..Default::default()
            },
        }
    }

    fn perception(&self) -> Perception {
        Perception {
            threat_min_speed: self.threat_min_speed,
            threat_miss_distance: self.threat_miss_distance,
            threat_horizon: self.threat_horizon,
            vision_half_angle: self.vision_half_angle,
        }
    }

    fn consistency_bonus(&self) -> f32 {
        self.consistency_bonus
    }

    fn detail(&self) -> DetailRanges {
        self.detail
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::settings::settings_file_text;
    use super::*;

    #[test]
    fn saved_text_loads_back() {
        let settings = StalkerSettings {
            max_distance: 9.0,
            ..Default::default()
        };
        let text = settings_file_text(&settings).unwrap();
        let loaded: StalkerSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn shipped_file_is_valid() {
        let text = include_str!("../../../assets/settings/stalker.ron");
        let loaded: StalkerSettings = ron::from_str(text).unwrap();
        assert_eq!(loaded, StalkerSettings::default());
    }
}
