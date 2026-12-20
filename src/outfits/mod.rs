//! Clothes of characters from upstruct: which garment each slot wears, shown and hidden on the
//! model.
//!
//! - upstruct tags every node of a garment with `slot` (e.g. `top`, `outer`) and `variant`
//!   (e.g. `pajama_shirt`); one variant per slot is worn, or none. `hides` on a garment names
//!   body parts it covers fully; their meshes are hidden while it is worn. The character root's
//!   `variants` (slot -> variant) is the model's default.
//! - [`Wearing`] on a character (the player, later NPCs) holds what it wears. A slot missing
//!   there wears the model's default, then the slot's first variant; `""` wears nothing.
//! - Gameplay changes clothes with `commands.trigger(Wear { .. })` for one slot or
//!   `commands.trigger(WearPreset { .. })` for a named set from `assets/settings/outfits.ron`
//!   (`settings`). The change shows at once.
//! - [`Wardrobe`] on the character lists the slots and variants its model has and what is worn
//!   (for the F11 panel and BRP).
//!
//! Hot reload: a new export of the model shows the same clothes again.

use std::collections::{BTreeMap, BTreeSet};

use bevy::gltf::GltfExtras;
use bevy::prelude::*;
use serde::Deserialize;

mod settings;

pub use settings::OutfitSettings;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(settings::plugin)
        .add_observer(wear)
        .add_observer(wear_preset)
        .add_systems(Update, (tag_garments, apply_outfits).chain());
}

/// What a character wears: slot -> variant (`""` = nothing). Slots not listed wear the model's
/// default. Change it through [`Wear`] and [`WearPreset`], or directly.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
#[reflect(Component)]
pub struct Wearing(pub BTreeMap<String, String>);

/// The garments of a character's model, filled in once the model has spawned.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
#[reflect(Component)]
pub struct Wardrobe {
    /// Each slot's variants, in the order of the model.
    pub slots: BTreeMap<String, Vec<String>>,
    /// The model's default per slot (the character root's `variants`).
    pub defaults: BTreeMap<String, String>,
    /// What is shown now per slot (`""` = nothing).
    pub worn: BTreeMap<String, String>,
}

/// Puts on a garment: `variant` in `slot` (`""` takes the slot's garment off).
#[derive(EntityEvent, Debug, Clone)]
pub struct Wear {
    /// The character.
    pub entity: Entity,
    pub slot: String,
    pub variant: String,
}

/// Puts on a named set of garments from `outfits.ron`; slots the set does not name stay as
/// they are.
#[derive(EntityEvent, Debug, Clone)]
pub struct WearPreset {
    /// The character.
    pub entity: Entity,
    pub preset: String,
}

/// A node of a garment (from its `slot` and `variant` extras).
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component)]
pub struct Garment {
    pub slot: String,
    pub variant: String,
    /// Body parts (node names) hidden while it is worn.
    pub hides: Vec<String>,
}

/// On the model's root node: its default per slot (the `variants` extras).
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component)]
struct DefaultOutfit(BTreeMap<String, String>);

/// On a body mesh hidden because a worn garment covers it.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component)]
struct CoveredByGarment;

#[derive(Deserialize, Default)]
struct OutfitExtras {
    slot: Option<String>,
    variant: Option<String>,
    hides: Option<Vec<String>>,
    variants: Option<BTreeMap<String, String>>,
}

fn parse_extras(json: &str) -> OutfitExtras {
    serde_json::from_str(json).unwrap_or_else(|error| {
        warn!("unreadable outfit extras ({error}): {json}");
        OutfitExtras::default()
    })
}

fn wear(event: On<Wear>, mut wearing: Query<&mut Wearing>) {
    match wearing.get_mut(event.entity) {
        Ok(mut wearing) => {
            wearing.0.insert(event.slot.clone(), event.variant.clone());
        }
        Err(_) => warn!("Wear: {} has no Wearing", event.entity),
    }
}

fn wear_preset(
    event: On<WearPreset>,
    settings: Res<OutfitSettings>,
    mut wearing: Query<&mut Wearing>,
) {
    let Some(preset) = settings.presets.get(&event.preset) else {
        warn!(
            "WearPreset: no preset {:?} in outfits.ron (known: {:?})",
            event.preset,
            settings.presets.keys().collect::<Vec<_>>()
        );
        return;
    };
    match wearing.get_mut(event.entity) {
        Ok(mut wearing) => wearing.0.extend(
            preset
                .iter()
                .map(|(slot, variant)| (slot.clone(), variant.clone())),
        ),
        Err(_) => warn!("WearPreset: {} has no Wearing", event.entity),
    }
}

/// Reads the outfit keys of newly spawned model nodes.
fn tag_garments(nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>, mut commands: Commands) {
    for (entity, extras) in &nodes {
        let extras = parse_extras(&extras.value);
        if let (Some(slot), Some(variant)) = (extras.slot, extras.variant) {
            commands.entity(entity).insert(Garment {
                slot: slot.trim().to_owned(),
                variant: variant.trim().to_owned(),
                hides: extras.hides.unwrap_or_default(),
            });
        }
        if let Some(defaults) = extras.variants {
            commands.entity(entity).insert(DefaultOutfit(defaults));
        }
    }
}

/// Shows the worn garments and hides the rest and the body parts they cover, whenever a
/// character's [`Wearing`] changes or its model (re)spawns.
fn apply_outfits(
    mut wearers: Query<(Entity, Ref<Wearing>, &mut Wardrobe)>,
    new_nodes: Query<(), Or<(Added<Garment>, Added<DefaultOutfit>)>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    garments: Query<&Garment>,
    defaults: Query<&DefaultOutfit>,
    names: Query<&Name>,
    meshes: Query<(), With<Mesh3d>>,
    covered: Query<(), With<CoveredByGarment>>,
    mut visibility: Query<&mut Visibility>,
    mut commands: Commands,
) {
    let model_changed = !new_nodes.is_empty();
    for (wearer, wearing, mut wardrobe) in &mut wearers {
        if !model_changed && !wearing.is_changed() {
            continue;
        }
        let mut slots: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut model_defaults = BTreeMap::new();
        for node in children.iter_descendants(wearer) {
            if let Ok(garment) = garments.get(node) {
                let variants = slots.entry(garment.slot.clone()).or_default();
                if !variants.contains(&garment.variant) {
                    variants.push(garment.variant.clone());
                }
            }
            if let Ok(DefaultOutfit(found)) = defaults.get(node) {
                model_defaults.clone_from(found);
            }
        }
        let worn = worn(&slots, &model_defaults, &wearing.0);
        warn_unknown(wearer, &slots, &wearing.0);

        let mut hidden_parts = BTreeSet::new();
        for node in children.iter_descendants(wearer) {
            let Ok(garment) = garments.get(node) else {
                continue;
            };
            let is_worn = worn.get(&garment.slot) == Some(&garment.variant);
            if is_worn {
                hidden_parts.extend(garment.hides.iter().cloned());
            }
            if let Ok(mut node_visibility) = visibility.get_mut(node) {
                node_visibility.set_if_neq(if is_worn {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
        // Only the meshes right on a covered part: the part may be a bone with more below it.
        for mesh in children.iter_descendants(wearer) {
            if !meshes.contains(mesh) || garments.contains(mesh) {
                continue;
            }
            let part_name = parents
                .get(mesh)
                .ok()
                .and_then(|parent| names.get(parent.parent()).ok());
            let hide = part_name.is_some_and(|name| hidden_parts.contains(name.as_str()));
            if hide {
                commands.entity(mesh).insert(CoveredByGarment);
            } else if covered.contains(mesh) {
                commands.entity(mesh).remove::<CoveredByGarment>();
            } else {
                continue;
            }
            if let Ok(mut mesh_visibility) = visibility.get_mut(mesh) {
                mesh_visibility.set_if_neq(if hide {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                });
            }
        }

        let new_wardrobe = Wardrobe {
            slots,
            defaults: model_defaults,
            worn,
        };
        wardrobe.set_if_neq(new_wardrobe);
    }
}

/// The variant shown per slot: the character's choice, else the model's default, else the
/// slot's first variant.
fn worn(
    slots: &BTreeMap<String, Vec<String>>,
    defaults: &BTreeMap<String, String>,
    wearing: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    slots
        .iter()
        .map(|(slot, variants)| {
            let variant = wearing
                .get(slot)
                .or_else(|| defaults.get(slot))
                .or_else(|| variants.first())
                .cloned()
                .unwrap_or_default();
            (slot.clone(), variant)
        })
        .collect()
}

fn warn_unknown(
    wearer: Entity,
    slots: &BTreeMap<String, Vec<String>>,
    wearing: &BTreeMap<String, String>,
) {
    if slots.is_empty() {
        // The model has no garments (yet): nothing to show or hide.
        return;
    }
    for (slot, variant) in wearing {
        match slots.get(slot) {
            None => warn!("{wearer}: the model has no slot {slot:?}"),
            Some(variants) if !variant.is_empty() && !variants.contains(variant) => {
                warn!("{wearer}: the model has no {variant:?} in slot {slot:?} ({variants:?})");
            }
            Some(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn reads_the_outfit_keys() {
        let extras = parse_extras(
            r#"{"slot":"top","variant":"pajama_shirt","hides":["Torso part"],"first_person":"show"}"#,
        );
        assert_eq!(extras.slot.as_deref(), Some("top"));
        assert_eq!(extras.variant.as_deref(), Some("pajama_shirt"));
        assert_eq!(extras.hides, Some(vec!["Torso part".to_owned()]));
        let root = parse_extras(r#"{"variants":{"top":"pajama_shirt","outer":""}}"#);
        assert_eq!(
            root.variants,
            Some(map(&[("top", "pajama_shirt"), ("outer", "")]))
        );
    }

    #[test]
    fn choice_beats_default_beats_first_variant() {
        let slots = BTreeMap::from([
            (
                "top".to_owned(),
                vec!["undershirt".to_owned(), "pajama_shirt".to_owned()],
            ),
            ("outer".to_owned(), vec!["work_jacket".to_owned()]),
            ("feet".to_owned(), vec!["socks".to_owned()]),
        ]);
        let defaults = map(&[("top", "pajama_shirt"), ("outer", "")]);
        let worn = worn(&slots, &defaults, &map(&[("feet", "")]));
        assert_eq!(
            worn,
            map(&[("top", "pajama_shirt"), ("outer", ""), ("feet", "")])
        );
        let worn = super::worn(&slots, &defaults, &map(&[("outer", "work_jacket")]));
        assert_eq!(worn["outer"], "work_jacket");
        assert_eq!(worn["feet"], "socks");
    }

    /// A model: root (defaults) -> Chest bone -> torso part with a mesh, and two tops.
    struct Model {
        character: Entity,
        torso_mesh: Entity,
        chest_mesh: Entity,
        pajama: Entity,
        undershirt: Entity,
    }

    fn spawn_model(world: &mut World) -> Model {
        let character = world.spawn((Wearing::default(), Wardrobe::default())).id();
        let root = world
            .spawn((
                Name::new("Henry"),
                ChildOf(character),
                Visibility::default(),
                GltfExtras {
                    value: r#"{"variants":{"top":"pajama_shirt"}}"#.to_owned(),
                },
            ))
            .id();
        let chest = world
            .spawn((Name::new("Chest"), ChildOf(root), Visibility::default()))
            .id();
        let chest_mesh = world
            .spawn((Mesh3d::default(), ChildOf(chest), Visibility::default()))
            .id();
        let torso = world
            .spawn((
                Name::new("Torso part"),
                ChildOf(chest),
                Visibility::default(),
            ))
            .id();
        let torso_mesh = world
            .spawn((Mesh3d::default(), ChildOf(torso), Visibility::default()))
            .id();
        let garment = |world: &mut World, json: &str| {
            world
                .spawn((
                    ChildOf(chest),
                    Visibility::default(),
                    GltfExtras {
                        value: json.to_owned(),
                    },
                ))
                .id()
        };
        let undershirt = garment(world, r#"{"slot":"top","variant":"undershirt"}"#);
        let pajama = garment(
            world,
            r#"{"slot":"top","variant":"pajama_shirt","hides":["Torso part","Chest"]}"#,
        );
        Model {
            character,
            torso_mesh,
            chest_mesh,
            pajama,
            undershirt,
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<OutfitSettings>()
            .add_observer(wear)
            .add_observer(wear_preset)
            .add_systems(Update, (tag_garments, apply_outfits).chain());
        app
    }

    fn visibility(app: &App, entity: Entity) -> Visibility {
        *app.world().get::<Visibility>(entity).unwrap()
    }

    #[test]
    fn shows_the_worn_garment_and_hides_what_it_covers() {
        let mut app = app();
        let model = spawn_model(app.world_mut());
        app.update();

        // The model's default.
        assert_eq!(visibility(&app, model.pajama), Visibility::Inherited);
        assert_eq!(visibility(&app, model.undershirt), Visibility::Hidden);
        assert_eq!(visibility(&app, model.torso_mesh), Visibility::Hidden);
        // "Chest" is a bone: only its own mesh is hidden, not what hangs below it.
        assert_eq!(visibility(&app, model.chest_mesh), Visibility::Hidden);
        let wardrobe = app.world().get::<Wardrobe>(model.character).unwrap();
        assert_eq!(wardrobe.worn["top"], "pajama_shirt");
        assert_eq!(wardrobe.slots["top"], ["undershirt", "pajama_shirt"]);

        app.world_mut().trigger(Wear {
            entity: model.character,
            slot: "top".to_owned(),
            variant: "undershirt".to_owned(),
        });
        app.update();
        assert_eq!(visibility(&app, model.pajama), Visibility::Hidden);
        assert_eq!(visibility(&app, model.undershirt), Visibility::Inherited);
        assert_eq!(visibility(&app, model.torso_mesh), Visibility::Inherited);
        assert_eq!(visibility(&app, model.chest_mesh), Visibility::Inherited);
    }

    #[test]
    fn presets_set_the_slots_they_name() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<OutfitSettings>()
            .presets
            .insert("night".to_owned(), map(&[("top", "")]));
        let model = spawn_model(app.world_mut());
        app.update();

        app.world_mut().trigger(WearPreset {
            entity: model.character,
            preset: "night".to_owned(),
        });
        app.update();
        assert_eq!(visibility(&app, model.pajama), Visibility::Hidden);
        assert_eq!(visibility(&app, model.undershirt), Visibility::Hidden);
        assert_eq!(visibility(&app, model.torso_mesh), Visibility::Inherited);
    }
}
