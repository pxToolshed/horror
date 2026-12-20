//! Flickering lights, with the lamp's glowing surface flickering along.
//!
//! A light gets a [`Flicker`] from `"flicker": "<pattern>"` in its node's or an ancestor's
//! extras (see `lights`). Every frame the pattern dims its [`Lamp`]: the light and the glowing
//! surfaces of the lamp node (see `lamps` for which node that is).

use bevy::prelude::*;
use serde::Deserialize;

use super::lamps::Lamp;

#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlickerPattern {
    /// Soft, irregular wavering.
    Candle,
    /// Mostly on, now and then a burst of stuttering like a failing tube.
    Fluorescent,
    /// Slow breathing.
    Pulse,
    /// On for a long time, then suddenly off for a moment.
    OffOn,
}

impl FlickerPattern {
    /// Brightness multiplier at time `t` (seconds), between 0 and 1.
    pub fn sample(self, t: f32) -> f32 {
        match self {
            Self::Candle => {
                0.7 + 0.3 * (0.6 * value_noise(t * 4.0) + 0.4 * value_noise(t * 11.3 + 17.0))
            }
            Self::Pulse => 0.65 + 0.35 * (0.5 + 0.5 * (t * std::f32::consts::TAU / 3.0).sin()),
            Self::Fluorescent => {
                // 2-second slots; about one in four stutters.
                let slot = (t * 0.5).floor();
                if hash(slot as u32) < 0.25 && hash((t * 20.0).floor() as u32 ^ 0x5bd1) < 0.5 {
                    0.15
                } else {
                    1.0
                }
            }
            Self::OffOn => {
                // 4-second slots; about one in five starts with an outage of 0.3–1.5 s.
                let slot = (t / 4.0).floor();
                let into_slot = t - slot * 4.0;
                let outage = 0.3 + 1.2 * hash(slot as u32 ^ 0x2c1b);
                if hash(slot as u32 ^ 0x7f4a) < 0.2 && into_slot < outage {
                    0.0
                } else {
                    1.0
                }
            }
        }
    }
}

/// Flickering light: dims its [`Lamp`] (light and glow) by the pattern.
#[derive(Component, Reflect, Debug, Clone)]
#[reflect(Component)]
#[require(Lamp)]
pub struct Flicker {
    pub pattern: FlickerPattern,
    /// Time offset so lamps with the same pattern don't flicker in sync.
    pub phase: f32,
}

impl Flicker {
    pub fn new(pattern: FlickerPattern, light: Entity) -> Self {
        Self {
            pattern,
            phase: 1000.0 * hash(light.to_bits() as u32 ^ (light.to_bits() >> 32) as u32),
        }
    }
}

/// Sets each flickering lamp's share of its brightness for this frame (see `lamps`).
pub(super) fn flicker_lamps(time: Res<Time>, mut lamps: Query<(&Flicker, &mut Lamp)>) {
    let t = time.elapsed_secs();
    for (flicker, mut lamp) in &mut lamps {
        let factor = flicker.pattern.sample(t + flicker.phase);
        if lamp.flicker != factor {
            lamp.flicker = factor;
        }
    }
}

/// Deterministic pseudo random number in [0, 1).
pub(super) fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B1);
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA77);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE3D);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth 1D noise in [0, 1) for t >= 0.
fn value_noise(t: f32) -> f32 {
    let i = t.floor();
    let f = t - i;
    let smooth = f * f * (3.0 - 2.0 * f);
    let a = hash(i as u32);
    let b = hash(i as u32 + 1);
    a + (b - a) * smooth
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATTERNS: [FlickerPattern; 4] = [
        FlickerPattern::Candle,
        FlickerPattern::Fluorescent,
        FlickerPattern::Pulse,
        FlickerPattern::OffOn,
    ];

    fn samples(pattern: FlickerPattern) -> Vec<f32> {
        (0..20_000)
            .map(|i| pattern.sample(i as f32 * 0.01))
            .collect()
    }

    #[test]
    fn patterns_stay_between_zero_and_one() {
        for pattern in PATTERNS {
            for value in samples(pattern) {
                assert!((0.0..=1.0).contains(&value), "{pattern:?}: {value}");
            }
        }
    }

    #[test]
    fn failing_lights_are_mostly_on_but_do_fail() {
        for pattern in [FlickerPattern::Fluorescent, FlickerPattern::OffOn] {
            let values = samples(pattern);
            let on = values.iter().filter(|&&v| v == 1.0).count() as f32 / values.len() as f32;
            assert!(on > 0.8 && on < 1.0, "{pattern:?}: on {on}");
        }
    }

    #[test]
    fn patterns_parse_from_snake_case() {
        let pattern: FlickerPattern = serde_json::from_str(r#""off_on""#).unwrap();
        assert_eq!(pattern, FlickerPattern::OffOn);
    }
}
