//! Collision hints that upstruct writes as glTF `extras` on nodes in the "Extras (Bevy)"
//! export mode. Bevy puts them on the node's entity as [`GltfExtras`](bevy::gltf::GltfExtras)
//! (JSON text).
//!
//! ```json
//! { "collision": "mesh" }
//! { "collision": "hull" }
//! { "collision": "box", "center": [0.0, 0.5, 0.0], "size": [1.0, 1.0, 1.0] }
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
}

#[derive(Deserialize)]
#[serde(tag = "collision", rename_all = "lowercase")]
enum Raw {
    Mesh,
    Hull,
    Box { center: [f32; 3], size: [f32; 3] },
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_all_kinds() {
        assert_eq!(parse(r#"{"collision":"mesh"}"#), Some(CollisionHint::Mesh));
        assert_eq!(parse(r#"{"collision":"hull"}"#), Some(CollisionHint::Hull));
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
