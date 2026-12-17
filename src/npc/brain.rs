//! What every kind's brain shares.
//!
//! Each kind has its own `YoetzSuggestion` enum and suggests its behaviours in
//! [`YoetzSystems::Suggest`]; perception runs before that. The kind writes the scores of its
//! last decision into [`LastScores`], and [`record_decision`] adds the name of the behaviour
//! that won, so the AI panel can show every NPC the same way.

use bevy::prelude::*;
use bevy_yoetz::prelude::*;

use super::perception::PerceptionSystems;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<LastScores>()
        .configure_sets(FixedUpdate, PerceptionSystems.before(YoetzSystems::Suggest));
}

/// The scores of an NPC's last decision, for the AI panel.
#[derive(Component, Reflect, Debug, Default, Clone, PartialEq)]
#[reflect(Component)]
pub struct LastScores {
    /// The behaviour that won.
    pub decision: String,
    /// Every behaviour of the kind with its score; `None`: not possible right now.
    pub scores: Vec<(String, Option<f32>)>,
    /// Horizontal distance to the player (m).
    pub distance: Option<f32>,
}

impl LastScores {
    /// Replaces the scores, keeping the decision.
    pub(super) fn set_scores(&mut self, scores: Vec<(String, Option<f32>)>, distance: Option<f32>) {
        self.scores = scores;
        self.distance = distance;
    }
}

/// Copies the name of the behaviour that won into [`LastScores::decision`].
pub(super) fn record_decision<S: YoetzSuggestion>(
    mut npcs: Query<(&YoetzAdvisor<S>, &mut LastScores)>,
) where
    S::Key: std::fmt::Debug,
{
    for (advisor, mut last) in &mut npcs {
        let decision = advisor.active_key().as_ref().map_or_else(
            || "undecided".to_owned(),
            |key| behavior_name(&format!("{key:?}")),
        );
        if last.decision != decision {
            last.decision = decision;
        }
    }
}

/// The behaviour's name without its fields: `Approach { target: 5v1 }` -> `Approach`.
fn behavior_name(debug: &str) -> String {
    debug
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect()
}

/// Score of a behaviour that grows with how far a value is past a limit: `base` at the limit,
/// `weight` more per unit beyond it (and less before it).
pub(super) fn past_limit(base: f32, weight: f32, value: f32, limit: f32) -> f32 {
    base + weight * (value - limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn behaviour_name_drops_the_fields() {
        assert_eq!(behavior_name("Approach { target: 5v1 }"), "Approach");
        assert_eq!(behavior_name("Idle"), "Idle");
    }

    #[test]
    fn score_grows_past_the_limit() {
        assert_eq!(past_limit(10.0, 4.0, 7.0, 5.0), 18.0);
        assert_eq!(past_limit(10.0, 4.0, 5.0, 5.0), 10.0);
        assert_eq!(past_limit(10.0, 4.0, 4.0, 5.0), 6.0);
    }
}
