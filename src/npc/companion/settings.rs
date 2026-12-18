//! Motte's tuning values, loaded from `assets/settings/companion.ron` (see
//! `npc/settings.rs` for how they are loaded and applied).

use bevy::prelude::*;
use bevy_tnua::builtins::{TnuaBuiltinDashConfig, TnuaBuiltinWalkConfig};
use serde::{Deserialize, Serialize};

use super::super::body::NpcSchemeConfig;
use super::super::detail::DetailRanges;
use super::super::perception::Perception;
use super::super::settings::NpcSettings;
use super::brain::CompanionBehavior;
use super::{BODY, Companion};

/// How Motte behaves. Units: metres, seconds, radians.
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct CompanionSettings {
    /// How far behind the player its place is (m), along the player's walking direction.
    pub slot_behind: f32,
    /// How far to the player's right its place is (m); negative: to the left.
    pub slot_side: f32,
    /// It drives to its place once it is farther from it than this (m).
    pub slot_tolerance: f32,
    /// It also drives once the player is farther away than this (m), wherever its place is.
    pub max_distance: f32,
    /// How strongly being away from its place pushes towards following: score per metre. With
    /// [`consistency_bonus`](Self::consistency_bonus) this sets how far it has to be off before
    /// it starts or stops.
    pub follow_weight: f32,
    /// Bonus score for the behaviour that is already running, so it does not flicker between
    /// following and waiting.
    pub consistency_bonus: f32,
    /// Driving speed while following (m/s).
    pub follow_speed: f32,
    /// Top speed when it has fallen behind (m/s).
    pub catch_up_speed: f32,
    /// Distance to the player at which it drives at full catch-up speed (m); between
    /// `max_distance` and this the speed rises from `follow_speed`.
    pub catch_up_distance: f32,
    /// How fast the speed changes (m/s²).
    pub acceleration: f32,
    /// How fast the body turns (rad/s).
    pub turn_speed: f32,
    /// Farther than this from the player (m) and out of the player's sight, it is moved back
    /// to its place behind the player.
    pub teleport_distance: f32,
    /// How long it has to be far away and out of sight before it is moved back (s).
    pub teleport_unseen_time: f32,
    /// It looks at the player only within this distance (m).
    pub look_distance: f32,
    /// While driving it looks ahead and glances at the player every this many seconds.
    pub glance_interval: f32,
    /// How long a glance at the player lasts (s).
    pub glance_duration: f32,
    /// Highest turning speed of the eye (rad/s).
    pub look_turn_speed: f32,
    /// Highest tilt of the eye up or down (rad).
    pub max_look_pitch: f32,
    /// Brightness of the eye's spotlight as a share of the brightness modelled in upstruct.
    pub eye_light: f32,
    /// A prop counts as a threat only when it flies at least this fast (m/s).
    pub threat_min_speed: f32,
    /// A prop counts as a threat only when its flight path would pass the body centre closer
    /// than this (m).
    pub threat_miss_distance: f32,
    /// A prop counts as a threat only when it would arrive within this time (s).
    pub threat_horizon: f32,
    /// Half the opening angle of the cone in which it notices flying props (rad).
    pub vision_half_angle: f32,
    /// Time between noticing a threat and starting to dodge (s).
    pub reaction_time: f32,
    /// Length of a dodge to the side (m).
    pub dodge_distance: f32,
    /// Speed of a dodge (m/s).
    pub dodge_speed: f32,
    /// How much of it runs by its distance from the player (see `npc/detail.rs`).
    pub detail: DetailRanges,
}

impl Default for CompanionSettings {
    fn default() -> Self {
        Self {
            slot_behind: 1.6,
            slot_side: 0.7,
            slot_tolerance: 0.6,
            max_distance: 3.0,
            follow_weight: 4.0,
            consistency_bonus: 1.0,
            follow_speed: 2.6,
            catch_up_speed: 3.5,
            catch_up_distance: 6.0,
            acceleration: 12.0,
            turn_speed: 6.0,
            teleport_distance: 15.0,
            teleport_unseen_time: 1.0,
            look_distance: 8.0,
            glance_interval: 4.0,
            glance_duration: 1.2,
            look_turn_speed: 4.0,
            max_look_pitch: 0.7,
            eye_light: 0.35,
            threat_min_speed: 4.0,
            threat_miss_distance: 0.8,
            threat_horizon: 1.2,
            vision_half_angle: 1.3,
            reaction_time: 0.15,
            dodge_distance: 1.0,
            dodge_speed: 6.0,
            // Always close to the player (it is put back when lost), so it never sleeps.
            detail: DetailRanges {
                sleep_distance: None,
                ..DetailRanges::default()
            },
        }
    }
}

impl CompanionSettings {
    /// Driving speed (m/s) at a horizontal distance from the player: `follow_speed` up to
    /// `max_distance`, rising to `catch_up_speed` at `catch_up_distance`.
    pub(super) fn speed_at(&self, distance: f32) -> f32 {
        let span = (self.catch_up_distance - self.max_distance).max(f32::EPSILON);
        let share = ((distance - self.max_distance) / span).clamp(0.0, 1.0);
        self.follow_speed + (self.catch_up_speed - self.follow_speed) * share
    }

    /// The controller's top speed (m/s): the faster of the two speeds.
    fn top_speed(&self) -> f32 {
        self.follow_speed.max(self.catch_up_speed)
    }

    /// Share of the top speed for a driving speed.
    pub(super) fn throttle(&self, speed: f32) -> f32 {
        let top = self.top_speed();
        if top > 0.0 { speed / top } else { 0.0 }
    }
}

impl NpcSettings for CompanionSettings {
    type Kind = Companion;
    type Behavior = CompanionBehavior;
    const FILE: &'static str = "settings/companion.ron";
    const EXTENSION: &'static str = "companion.ron";
    const DESCRIPTION: &'static str = "Companion (Motte) behaviour";

    fn controller_config(&self) -> NpcSchemeConfig {
        NpcSchemeConfig {
            basis: TnuaBuiltinWalkConfig {
                speed: self.top_speed(),
                float_height: BODY.float_height,
                acceleration: self.acceleration,
                turning_angvel: self.turn_speed,
                ..Default::default()
            },
            dodge: TnuaBuiltinDashConfig {
                speed: self.dodge_speed,
                brake_to_speed: self.follow_speed,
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
    fn speed_rises_when_falling_behind() {
        let settings = CompanionSettings::default();
        assert_eq!(settings.speed_at(1.0), settings.follow_speed);
        assert_eq!(
            settings.speed_at(settings.max_distance),
            settings.follow_speed
        );
        assert_eq!(settings.speed_at(50.0), settings.catch_up_speed);
        let middle = settings.speed_at((settings.max_distance + settings.catch_up_distance) / 2.0);
        assert!(middle > settings.follow_speed && middle < settings.catch_up_speed);
        assert!((settings.throttle(settings.catch_up_speed) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn saved_text_loads_back() {
        let settings = CompanionSettings {
            slot_side: -0.9,
            ..Default::default()
        };
        let text = settings_file_text(&settings).unwrap();
        let loaded: CompanionSettings = ron::from_str(&text).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn shipped_file_is_valid() {
        let text = include_str!("../../../assets/settings/companion.ron");
        let loaded: CompanionSettings = ron::from_str(text).unwrap();
        assert_eq!(loaded, CompanionSettings::default());
    }
}
