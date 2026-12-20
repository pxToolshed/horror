//! "Outfit" section of the movement and view panel (F11): what the player wears per slot, one
//! button per preset, the presets themselves and saving them to `outfits.ron`.

use bevy::prelude::*;
use bevy_inspector_egui::bevy_egui::egui;
use bevy_inspector_egui::bevy_inspector;

use super::panels::{save_button, save_file};
use crate::outfits::OutfitSettings;
use crate::player::Player;
use crate::{Wardrobe, Wear, WearPreset};

const OUTFITS_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/settings/outfits.ron");
/// Shown in a slot's list for "wears nothing".
const NOTHING: &str = "(nothing)";

pub(super) fn outfit_section(world: &mut World, ui: &mut egui::Ui) {
    let Ok((player, wardrobe)) = world
        .query_filtered::<(Entity, &Wardrobe), With<Player>>()
        .single(world)
        .map(|(player, wardrobe)| (player, wardrobe.clone()))
    else {
        ui.label("No player.");
        return;
    };

    if wardrobe.slots.is_empty() {
        ui.label("The character model has no garments (upstruct `slot`/`variant`).");
    }
    let mut wear = None;
    egui::Grid::new("outfit_slots")
        .num_columns(2)
        .show(ui, |ui| {
            for (slot, variants) in &wardrobe.slots {
                ui.label(slot);
                let worn = wardrobe.worn.get(slot).cloned().unwrap_or_default();
                let shown = if worn.is_empty() { NOTHING } else { &worn };
                egui::ComboBox::from_id_salt(("outfit_slot", slot))
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for variant in
                            std::iter::once("").chain(variants.iter().map(String::as_str))
                        {
                            let label = if variant.is_empty() { NOTHING } else { variant };
                            if ui.selectable_label(variant == worn, label).clicked() {
                                wear = Some((slot.clone(), variant.to_owned()));
                            }
                        }
                    });
                ui.end_row();
            }
        });
    if let Some((slot, variant)) = wear {
        world.trigger(Wear {
            entity: player,
            slot,
            variant,
        });
    }

    let presets: Vec<String> = world
        .resource::<OutfitSettings>()
        .presets
        .keys()
        .cloned()
        .collect();
    ui.horizontal_wrapped(|ui| {
        ui.label("Wear:");
        for preset in presets {
            if ui.button(&preset).clicked() {
                world.trigger(WearPreset {
                    entity: player,
                    preset,
                });
            }
        }
    });

    ui.collapsing("Presets", |ui| {
        ui.push_id("outfit_presets", |ui| {
            bevy_inspector::ui_for_resource::<OutfitSettings>(world, ui);
        });
        if save_button(ui, OUTFITS_FILE) {
            save_file(
                OUTFITS_FILE,
                world.resource::<OutfitSettings>().to_file_text(),
            );
        }
    });
}
