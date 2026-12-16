//! Kollisionsangaben, die upstruct im Export-Modus „Extras (Bevy)“ als glTF-`extras` an
//! Knoten schreibt. Bevy legt sie als [`GltfExtras`](bevy::gltf::GltfExtras) (JSON-Text) auf
//! die Entity des Knotens.
//!
//! ```json
//! { "collision": "mesh" }
//! { "collision": "hull" }
//! { "collision": "box", "center": [0.0, 0.5, 0.0], "size": [1.0, 1.0, 1.0] }
//! ```

use bevy::prelude::*;
use serde::Deserialize;

/// Kollision eines glTF-Knotens laut upstruct.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum CollisionHint {
    /// Exakte Dreiecke der Meshes des Knotens selbst (nicht seiner Unterknoten).
    Mesh,
    /// Eine konvexe Hülle um alle Meshes des Knotens und seiner Unterknoten.
    Hull,
    /// Quader in Knoten-Koordinaten: Mittelpunkt und volle Kantenlängen in Metern.
    Box { center: Vec3, size: Vec3 },
}

#[derive(Deserialize)]
#[serde(tag = "collision", rename_all = "lowercase")]
enum Raw {
    Mesh,
    Hull,
    Box { center: [f32; 3], size: [f32; 3] },
}

/// Liest die Kollisionsangabe aus dem `extras`-JSON eines Knotens.
/// `None`, wenn der Knoten keine (oder eine unbekannte) Angabe hat.
pub(super) fn parse(json: &str) -> Option<CollisionHint> {
    // Unbekannte Schlüssel ignorieren; fehlt `collision`, hat der Knoten keine Kollision.
    let extras: serde_json::Value = match serde_json::from_str(json) {
        Ok(extras) => extras,
        Err(error) => {
            warn!("glTF-extras nicht lesbar ({error}): {json}");
            return None;
        }
    };
    extras.get("collision")?;
    let raw: Raw = match serde_json::from_value(extras) {
        Ok(raw) => raw,
        Err(error) => {
            warn!("Unbekannte Kollisionsangabe ({error}): {json}");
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
