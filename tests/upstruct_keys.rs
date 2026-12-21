//! The keys the game reads from UpStruct's extras, compared with the editor's key list.
//!
//! `.claude/skills/game-keys.json` is a copy of `skills/game-keys.json` in pxToolshed/upstruct
//! (the `editor-sync` skill brings it over together with the UpStruct skills). Every key in it
//! must be sorted into [`READ`] or [`IGNORED`], so a new editor key is a decision, not a surprise;
//! a key the game needs before the editor offers it goes into [`EXPECTED_FROM_EDITOR`].

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Keys of the editor's list that the game reads.
const READ: &[&str] = &[
    // Zones (`atmosphere/zones.rs`).
    "zone_priority",
    "exposure_ev100",
    "ambient_brightness",
    "ambient_color",
    "distance_fog_color",
    "distance_fog_visibility",
    "distance_fog_sun_scattering",
    "sky_zenith_color",
    "sky_horizon_color",
    "sky_cloud_color",
    "sky_cloud_coverage",
    "sky_stars",
    "particles_dust",
    "grading_temperature",
    "grading_tint",
    "grading_saturation",
    "grading_contrast",
    "grading_shadows_lift",
    "vignette",
    "film_grain",
    // Fog volumes (`atmosphere/volumetric.rs`).
    "fog_density",
    "fog_color",
    "fog_absorption",
    "fog_scattering",
    "fog_asymmetry",
    "fog_noise",
    "fog_wind",
    // Particles (`atmosphere/particles.rs`).
    "particles",
    "particles_rate",
    // Decals (`atmosphere/decals.rs`).
    "decal",
    "decal_texture",
    "decal_size",
    "decal_depth",
    // Light probes (`atmosphere/probes.rs`).
    "irradiance_volume",
    "reflection_probe",
    "probe_intensity",
    "probe_falloff",
    // Lights (`atmosphere/lights.rs`, `atmosphere/flicker.rs`).
    "flicker",
    "volumetric",
    // Sky maps (`atmosphere/sky.rs`).
    "sky_texture",
    "sky_texture_brightness",
    "sky_texture_filter",
    // Spawn points (`player/spawn.rs`, `npc/spawn.rs`).
    "spawn",
    // Physics props (`models/hints.rs`, `props.rs`).
    "dynamic",
    "mass",
    // First-person body (`player/character.rs`).
    "first_person",
    // Clothes (`outfits/mod.rs`).
    "slot",
    "variant",
    "hides",
    // Drawers (`models/hints.rs`, `drawers.rs`).
    "drawer",
    "drawer_open",
    // Wind-blown cloth and flags (`wind/cloth.rs`).
    "wind",
    "wind_pin",
    "wind_strength",
    // Wind of a level and wind zones (`wind/mod.rs`).
    "level_wind",
    "zone_wind",
    // Buttons and levers (`models/hints.rs`, `signals/`).
    "trigger",
    "trigger_kind",
    "trigger_on",
    "trigger_once",
    "trigger_delay",
    // Receivers: switchable lamps (`atmosphere/lamps.rs`) and zones (`atmosphere/zones.rs`).
    "listen",
    "light_on",
    "light_transition",
    "ambient_brightness_off",
];

/// Keys of the editor's list that the game does not read yet (see CLAUDE.md).
const IGNORED: &[&str] = &["bake", "socket", "grip", "camera", "fov", "near"];

/// Keys the game reads that the editor's list does not offer yet. Each one needs an issue in
/// pxToolshed/upstruct (the `editor-sync` skill opens it); once the editor offers the key, the
/// test below asks to move it to [`READ`].
const EXPECTED_FROM_EDITOR: &[&str] = &[
    // Zones (`atmosphere/zones.rs`): the distance fog curve.
    "distance_fog_falloff",
    // Lights (`atmosphere/lights.rs`, `atmosphere/glows.rs`): brightness of the glow.
    "volumetric_strength",
];

/// Keys the game reads that the editor writes through its export rather than its key list:
/// collision hints, a light's shadow switch, the texel density, the level lighting and the
/// garments a character wears by default.
const FROM_EXPORT: &[&str] = &[
    "collision",
    "shadows",
    "texel_density",
    "lighting",
    "variants",
    // Spring bones and their colliders (`springs/mod.rs`), with the export's `springs: "extras"`.
    "spring",
    "spring_collider",
];

fn editor_keys() -> BTreeSet<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".claude/skills/game-keys.json");
    let text = fs::read_to_string(&path).expect(".claude/skills/game-keys.json: run editor-sync");
    let file: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert_eq!(file["format"], "upstruct-game-keys");
    file["keys"]
        .as_array()
        .expect("a key list")
        .iter()
        .map(|key| key["name"].as_str().expect("a key name").to_owned())
        .collect()
}

fn sorted(keys: &[&str]) -> BTreeSet<String> {
    let set: BTreeSet<String> = keys.iter().map(|k| (*k).to_owned()).collect();
    assert_eq!(set.len(), keys.len(), "a key is listed twice");
    set
}

#[test]
fn every_editor_key_is_read_or_ignored() {
    let editor = editor_keys();
    let read = sorted(READ);
    let ignored = sorted(IGNORED);
    let both: Vec<_> = read.intersection(&ignored).collect();
    assert!(both.is_empty(), "both READ and IGNORED: {both:?}");

    let new: Vec<_> = editor
        .iter()
        .filter(|k| !read.contains(*k) && !ignored.contains(*k))
        .collect();
    assert!(
        new.is_empty(),
        "the editor offers new keys {new:?}: ask the user whether the game should read them \
         (READ) or not yet (IGNORED)"
    );
    let gone: Vec<_> = read
        .union(&ignored)
        .filter(|k| !editor.contains(*k))
        .collect();
    assert!(
        gone.is_empty(),
        "the editor no longer offers {gone:?}: renamed or removed there, adapt the game"
    );
}

#[test]
fn expected_keys_are_not_offered_yet() {
    let editor = editor_keys();
    let offered: Vec<_> = sorted(EXPECTED_FROM_EDITOR)
        .into_iter()
        .filter(|k| editor.contains(k))
        .collect();
    assert!(
        offered.is_empty(),
        "the editor offers {offered:?} now: move them from EXPECTED_FROM_EDITOR to READ and \
         close their issues in pxToolshed/upstruct"
    );
}

/// Catches a key the game stopped reading or reads under another name: each listed key must
/// still appear in `src/` as a string (`"key"`) or a serde field (`key:`).
#[test]
fn listed_keys_appear_in_the_source() {
    fn collect(dir: &Path, text: &mut String) {
        for entry in fs::read_dir(dir).expect("src") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                collect(&path, text);
            } else if path.extension().is_some_and(|e| e == "rs") {
                text.push_str(&fs::read_to_string(&path).expect("a source file"));
            }
        }
    }
    let mut source = String::new();
    collect(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut source,
    );
    let missing: Vec<_> = READ
        .iter()
        .chain(EXPECTED_FROM_EDITOR)
        .chain(FROM_EXPORT)
        .filter(|key| {
            !source.contains(&format!("\"{key}\"")) && !source.contains(&format!(" {key}:"))
        })
        .collect();
    assert!(
        missing.is_empty(),
        "listed but not found in src/: {missing:?}"
    );
}
