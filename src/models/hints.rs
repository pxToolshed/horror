//! Collision hints that upstruct writes as glTF `extras` on nodes in the "Extras (Bevy)"
//! export mode. Bevy puts them on the node's entity as [`GltfExtras`](bevy::gltf::GltfExtras)
//! (JSON text).
//!
//! ```json
//! { "collision": "mesh" }
//! { "collision": "hull" }
//! { "collision": "box", "center": [0.0, 0.5, 0.0], "size": [1.0, 1.0, 1.0] }
//! { "collision": "none" }
//! ```

use bevy::prelude::*;
use serde::Deserialize;

/// Collision of a glTF node according to upstruct.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum CollisionHint {
    /// Exact triangles of the node's own meshes (not of its child nodes).
    Mesh,
    /// One convex hull around all meshes of the node and its child nodes.
    Hull,
    /// Cuboid in node coordinates: centre and full edge lengths in metres.
    Box { center: Vec3, size: Vec3 },
    /// Explicitly no collider (walk-through geometry). Still counts as a hint, so the
    /// whole-model fallback stays off.
    None,
}

#[derive(Deserialize)]
#[serde(tag = "collision", rename_all = "lowercase")]
enum Raw {
    Mesh,
    Hull,
    Box { center: [f32; 3], size: [f32; 3] },
    None,
}

/// Reads the collision hint from a node's `extras` JSON.
/// `None` if the node has no (or an unknown) hint.
pub(super) fn parse(json: &str) -> Option<CollisionHint> {
    // Ignore unknown keys; without `collision` the node has no collision.
    let extras: serde_json::Value = match serde_json::from_str(json) {
        Ok(extras) => extras,
        Err(error) => {
            warn!("unreadable glTF extras ({error}): {json}");
            return None;
        }
    };
    extras.get("collision")?;
    let raw: Raw = match serde_json::from_value(extras) {
        Ok(raw) => raw,
        Err(error) => {
            warn!("unknown collision hint ({error}): {json}");
            return None;
        }
    };
    Some(match raw {
        Raw::Mesh => CollisionHint::Mesh,
        Raw::Hull => CollisionHint::Hull,
        Raw::Box { center, size } => CollisionHint::Box {
            center: Vec3::from(center),
            size: Vec3::from(size),
        },
        Raw::None => CollisionHint::None,
    })
}

/// Mass of a prop when its node says `"dynamic": true` without a `mass` (kg).
pub(super) const DEFAULT_PROP_MASS: f32 = 5.0;

#[derive(Deserialize)]
struct RawDynamic {
    #[serde(default)]
    dynamic: bool,
    mass: Option<f32>,
}

/// Reads whether a node is a loose physics prop: `{ "dynamic": true, "mass": 6.0 }` (mass in
/// kg, optional). Returns its mass, or `None` for fixed nodes.
pub(super) fn parse_dynamic(json: &str) -> Option<f32> {
    let raw: RawDynamic = serde_json::from_str(json).ok()?;
    if !raw.dynamic {
        return None;
    }
    match raw.mass {
        Some(mass) if mass > 0.0 && mass.is_finite() => Some(mass),
        Some(mass) => {
            warn!("invalid prop mass {mass} kg; using {DEFAULT_PROP_MASS} kg");
            Some(DEFAULT_PROP_MASS)
        }
        None => Some(DEFAULT_PROP_MASS),
    }
}

/// How a drawer slides, see [`parse_drawer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct DrawerHint {
    /// How far it can be pulled out (m).
    pub travel: f32,
    /// How far it is pulled out as modelled (m).
    pub open: f32,
}

#[derive(Deserialize)]
struct RawDrawer {
    drawer: Option<f32>,
    #[serde(default)]
    drawer_open: f32,
}

/// Reads whether a node is a drawer: `{ "drawer": 0.4, "drawer_open": 0.1 }`, how far it can be
/// pulled out along its local +Z and how far it already is as modelled (optional), in metres.
pub(super) fn parse_drawer(json: &str) -> Option<DrawerHint> {
    let raw: RawDrawer = serde_json::from_str(json).ok()?;
    let travel = raw.drawer?;
    if !(travel > 0.0 && travel.is_finite()) {
        warn!("invalid drawer travel {travel} m; the drawer stays fixed");
        return None;
    }
    Some(DrawerHint {
        travel,
        open: raw.drawer_open.clamp(0.0, travel),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_drawers() {
        let parsed = |json| parse_drawer(json).map(|hint| (hint.travel, hint.open));
        assert_eq!(parsed(r#"{"drawer":0.4}"#), Some((0.4, 0.0)));
        assert_eq!(
            parsed(r#"{"drawer":0.4,"drawer_open":0.9}"#),
            Some((0.4, 0.4))
        );
        assert_eq!(parsed(r#"{"drawer":0}"#), None);
        assert_eq!(parsed(r#"{"collision":"mesh"}"#), None);
    }

    #[test]
    fn reads_dynamic_props() {
        assert_eq!(parse_dynamic(r#"{"dynamic":true,"mass":6.5}"#), Some(6.5));
        assert_eq!(
            parse_dynamic(r#"{"dynamic":true,"collision":"hull"}"#),
            Some(DEFAULT_PROP_MASS)
        );
        assert_eq!(
            parse_dynamic(r#"{"dynamic":true,"mass":-1}"#),
            Some(DEFAULT_PROP_MASS)
        );
        assert_eq!(parse_dynamic(r#"{"dynamic":false,"mass":3}"#), None);
        assert_eq!(parse_dynamic(r#"{"collision":"mesh"}"#), None);
    }

    #[test]
    fn collision_hint_beside_dynamic_keys() {
        assert_eq!(
            parse(r#"{"collision":"box","center":[0,0,0],"size":[1,1,1],"dynamic":true,"mass":4}"#),
            Some(CollisionHint::Box {
                center: Vec3::ZERO,
                size: Vec3::ONE,
            })
        );
    }

    #[test]
    fn reads_all_kinds() {
        assert_eq!(parse(r#"{"collision":"mesh"}"#), Some(CollisionHint::Mesh));
        assert_eq!(parse(r#"{"collision":"hull"}"#), Some(CollisionHint::Hull));
        assert_eq!(parse(r#"{"collision":"none"}"#), Some(CollisionHint::None));
        assert_eq!(
            parse(r#"{"collision":"box","center":[0,0.5,0],"size":[1,2,3]}"#),
            Some(CollisionHint::Box {
                center: Vec3::new(0.0, 0.5, 0.0),
                size: Vec3::new(1.0, 2.0, 3.0),
            })
        );
    }

    #[test]
    fn ignores_unknown_keys_and_missing_collision() {
        assert_eq!(
            parse(r#"{"collision":"hull","future":true}"#),
            Some(CollisionHint::Hull)
        );
        assert_eq!(parse(r#"{"author":"upstruct"}"#), None);
    }
}
