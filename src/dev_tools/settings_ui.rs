//! Draws a settings resource in the dev panels.
//!
//! Plain values sit in an aligned two-column table (name left, control right), nested structs
//! become collapsible sections below them, colours (`[f32; 3]` fields whose name says colour)
//! get a colour picker next to their numbers, and short float arrays stay on one row. Hovering a
//! name shows its doc comment. All tables of a resource start their controls at the same x, just
//! right of the widest name in any of its sections, so the column lines up across sections and
//! stays put when a section opens.
//!
//! This replaces `bevy_inspector::ui_for_resource` for settings: its nested grids put a group's
//! name halfway down beside the group's values and show colours as unlabelled numbers stacked
//! on top of each other, so it is hard to tell which control belongs to which group.
//!
//! A resource with many groups can be split further into named categories
//! ([`show_settings_by_category`]); fields that no category names end up under "Other".

use std::any::type_name;

use bevy::ecs::component::Mutable;
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use bevy::reflect::structs::Struct;
use bevy::reflect::{PartialReflect, ReflectMut, ReflectRef, TypeInfo, TypeRegistry};
use bevy_inspector_egui::bevy_egui::egui;
use bevy_inspector_egui::inspector_egui_impls::InspectorEguiImpl;
use bevy_inspector_egui::reflect_inspector::{Context, InspectorUi};
use bevy_inspector_egui::restricted_world_view::RestrictedWorldView;

/// Space between the name and the control column, and between rows (logical pixels).
const GRID_SPACING: [f32; 2] = [16.0, 4.0];
/// The least distance from the left edge of the resource's area to the control column
/// (logical pixels); beyond that the column follows the widest name of the resource.
const MIN_CONTROLS_OFFSET: f32 = 80.0;
/// Drag speed of the numbers in float arrays (colours, directions, scales).
const ARRAY_DRAG_SPEED: f64 = 0.01;
/// Words that section titles write in capitals.
const ACRONYMS: [&str; 4] = ["ssao", "npc", "fps", "ui"];
/// Title of the section for fields that no category names.
const OTHER_TITLE: &str = "Other";

/// A named group of top-level fields for [`show_settings_by_category`].
pub(super) struct Category {
    pub title: &'static str,
    /// Field names in the order they are shown.
    pub fields: &'static [&'static str],
}

/// Draws the settings resource `R`.
pub(super) fn show_settings<R: Resource<Mutability = Mutable> + Reflect>(
    world: &mut World,
    ui: &mut egui::Ui,
) {
    with_resource::<R>(world, ui, 0, |drawer, value, ui, id| {
        drawer.value(value, ui, id)
    });
}

/// Draws the settings resource `R` with its top-level fields split into collapsible
/// `categories`.
pub(super) fn show_settings_by_category<R: Resource<Mutability = Mutable> + Reflect>(
    world: &mut World,
    ui: &mut egui::Ui,
    categories: &[Category],
) {
    with_resource::<R>(world, ui, 1, |drawer, value, ui, id| {
        let ReflectMut::Struct(value) = value.reflect_mut() else {
            return drawer.value(value, ui, id);
        };
        let mut changed = false;
        for category in categories {
            let id = id.with(category.title);
            egui::CollapsingHeader::new(category.title)
                .id_salt(id)
                .show(ui, |ui| {
                    changed |= drawer.category(value, ui, id, category.fields);
                });
        }
        let named: Vec<&str> = categories
            .iter()
            .flat_map(|category| category.fields.iter().copied())
            .collect();
        let rest: Vec<&str> = field_names(value)
            .into_iter()
            .filter(|name| !named.contains(name))
            .collect();
        if !rest.is_empty() {
            let id = id.with(OTHER_TITLE);
            egui::CollapsingHeader::new(OTHER_TITLE)
                .id_salt(id)
                .show(ui, |ui| {
                    changed |= drawer.fields(value, ui, id, Some(&rest));
                });
        }
        changed
    });
}

/// The top-level field names of a reflected struct type that none of `categories` names.
#[cfg(test)]
pub(super) fn uncategorized(info: &TypeInfo, categories: &[Category]) -> Vec<&'static str> {
    let TypeInfo::Struct(info) = info else {
        return Vec::new();
    };
    info.iter()
        .map(|field| field.name())
        .filter(|name| {
            !categories
                .iter()
                .any(|category| category.fields.contains(name))
        })
        .collect()
}

/// The field names in `categories` that the reflected struct type does not have.
#[cfg(test)]
pub(super) fn unknown_fields(info: &TypeInfo, categories: &[Category]) -> Vec<&'static str> {
    let TypeInfo::Struct(info) = info else {
        return Vec::new();
    };
    categories
        .iter()
        .flat_map(|category| category.fields.iter().copied())
        .filter(|name| info.field(name).is_none())
        .collect()
}

/// Borrows `R` next to the rest of the world (like `bevy_inspector::ui_for_resource`, so values
/// that refer to assets still work), runs `draw` and marks `R` changed when `draw` says so.
///
/// `base_depth` counts the sections that `draw` puts around the top-level fields.
fn with_resource<R: Resource<Mutability = Mutable> + Reflect>(
    world: &mut World,
    ui: &mut egui::Ui,
    base_depth: usize,
    draw: impl FnOnce(&mut Drawer, &mut dyn PartialReflect, &mut egui::Ui, egui::Id) -> bool,
) {
    let registry = world.resource::<AppTypeRegistry>().0.clone();
    let registry = registry.read();
    let Some((mut resource, world_view)) =
        RestrictedWorldView::new(world).split_off_resource_typed::<R>()
    else {
        ui.label(format!("{} is missing", type_name::<R>()));
        return;
    };
    let mut queue = CommandQueue::default();
    let mut context = Context {
        world: Some(world_view),
        queue: Some(&mut queue),
    };
    let id = egui::Id::new(type_name::<R>());
    let mut drawer = Drawer {
        env: InspectorUi::for_bevy(&registry, &mut context),
        controls_x: 0.0,
    };
    let value = resource.bypass_change_detection().as_partial_reflect_mut();
    // One column for the whole resource, wide enough for every name in every section (open or
    // not), so opening a section never moves the controls.
    let widest = drawer.widest_name(ui, value, base_depth);
    drawer.controls_x = ui.cursor().left() + (widest + GRID_SPACING[0]).max(MIN_CONTROLS_OFFSET);
    if draw(&mut drawer, value, ui, id) {
        resource.set_changed();
    }
    queue.apply(world);
}

struct Drawer<'a, 'c> {
    env: InspectorUi<'a, 'c>,
    /// Screen x where the control column starts, the same for every table of the resource so
    /// that sections at different depths line up.
    controls_x: f32,
}

impl Drawer<'_, '_> {
    fn registry(&self) -> &TypeRegistry {
        self.env.type_registry
    }

    /// How far right the widest plain field name of `value` reaches from the left edge of the
    /// resource's area, with `depth` sections around `value` (each indents its contents).
    fn widest_name(&self, ui: &egui::Ui, value: &dyn PartialReflect, depth: usize) -> f32 {
        let ReflectRef::Struct(value) = value.reflect_ref() else {
            return 0.0;
        };
        if !is_group(self.registry(), value.as_partial_reflect()) {
            return 0.0;
        }
        let Some(TypeInfo::Struct(info)) = value.get_represented_type_info() else {
            return 0.0;
        };
        let mut widest: f32 = 0.0;
        for (index, field_info) in info.iter().enumerate() {
            let Some(field) = value.field_at(index) else {
                continue;
            };
            if is_group(self.registry(), field) {
                widest = widest.max(self.widest_name(ui, field, depth + 1));
            } else {
                let text = egui::WidgetText::from(field_info.name()).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    f32::INFINITY,
                    egui::TextStyle::Body,
                );
                widest = widest.max(depth as f32 * ui.spacing().indent + text.size().x);
            }
        }
        widest
    }

    /// Any value: a struct as table plus sections, anything else with the inspector.
    fn value(&mut self, value: &mut dyn PartialReflect, ui: &mut egui::Ui, id: egui::Id) -> bool {
        if is_group(self.registry(), value)
            && let ReflectMut::Struct(value) = value.reflect_mut()
        {
            return self.fields(value, ui, id, None);
        }
        self.env.ui_for_reflect_with_options(value, ui, id, &())
    }

    /// The fields of a category. A category of a single group shows the group's contents
    /// directly instead of one more section around them.
    fn category(
        &mut self,
        value: &mut dyn Struct,
        ui: &mut egui::Ui,
        id: egui::Id,
        names: &[&str],
    ) -> bool {
        if let [name] = names
            && let Some(field) = value.field_mut(name)
            && is_group(self.registry(), field)
            && let ReflectMut::Struct(field) = field.reflect_mut()
        {
            return self.fields(field, ui, id.with(name), None);
        }
        self.fields(value, ui, id, Some(names))
    }

    /// Plain fields in a table, then each nested struct as a collapsible section. `only` picks
    /// and orders the fields; `None` shows all in declaration order.
    fn fields(
        &mut self,
        value: &mut dyn Struct,
        ui: &mut egui::Ui,
        id: egui::Id,
        only: Option<&[&str]>,
    ) -> bool {
        let Some(TypeInfo::Struct(info)) = value.get_represented_type_info() else {
            return self.env.ui_for_reflect(value.as_partial_reflect_mut(), ui);
        };
        let indices: Vec<usize> = match only {
            Some(names) => names
                .iter()
                .filter_map(|name| info.index_of(name))
                .collect(),
            None => (0..value.field_len()).collect(),
        };
        let (groups, plain): (Vec<usize>, Vec<usize>) = indices.into_iter().partition(|&index| {
            value
                .field_at(index)
                .is_some_and(|field| is_group(self.registry(), field))
        });

        let mut changed = false;
        if !plain.is_empty() {
            egui::Grid::new(id.with("values"))
                .num_columns(2)
                .spacing(GRID_SPACING)
                .striped(true)
                .show(ui, |ui| {
                    for index in plain {
                        let Some(field_info) = info.field_at(index) else {
                            continue;
                        };
                        let name = field_info.name();
                        // Pad the name cell so the controls start at `controls_x`.
                        let width = self.controls_x - GRID_SPACING[0] - ui.cursor().left();
                        let label = ui
                            .horizontal(|ui| {
                                ui.set_min_width(width.max(0.0));
                                ui.label(name)
                            })
                            .inner;
                        if let Some(docs) = field_info.docs() {
                            label.on_hover_text(docs.trim());
                        }
                        if let Some(field) = value.field_at_mut(index) {
                            changed |= self.plain(name, field, ui, id.with(index));
                        }
                        ui.end_row();
                    }
                });
        }
        for index in groups {
            let Some(field_info) = info.field_at(index) else {
                continue;
            };
            let name = field_info.name();
            let id = id.with(name);
            let header = egui::CollapsingHeader::new(section_title(name))
                .id_salt(id)
                .show(ui, |ui| {
                    if let Some(field) = value.field_at_mut(index)
                        && let ReflectMut::Struct(field) = field.reflect_mut()
                    {
                        changed |= self.fields(field, ui, id, None);
                    }
                });
            if let Some(docs) = field_info.docs() {
                header.header_response.on_hover_text(docs.trim());
            }
        }
        changed
    }

    /// One control: colour picker, a row of numbers, or whatever the inspector draws.
    fn plain(
        &mut self,
        name: &str,
        value: &mut dyn PartialReflect,
        ui: &mut egui::Ui,
        id: egui::Id,
    ) -> bool {
        let is_colour = name.contains("color") || name.contains("colour");
        if is_colour && let Some(rgb) = value.try_downcast_mut::<[f32; 3]>() {
            return colour_row(ui, rgb);
        }
        if is_colour && let Some(rgb) = value.try_downcast_mut::<Option<[f32; 3]>>() {
            return optional_colour_row(ui, rgb);
        }
        if let Some(values) = value.try_downcast_mut::<[f32; 2]>() {
            return number_row(ui, values);
        }
        if let Some(values) = value.try_downcast_mut::<[f32; 3]>() {
            return number_row(ui, values);
        }
        if let Some(values) = value.try_downcast_mut::<[f32; 4]>() {
            return number_row(ui, values);
        }
        self.env.ui_for_reflect_with_options(value, ui, id, &())
    }
}

/// A nested struct without a widget of its own (`Vec3` and the like have one), shown as a
/// section.
fn is_group(registry: &TypeRegistry, value: &dyn PartialReflect) -> bool {
    if !matches!(value.reflect_ref(), ReflectRef::Struct(_)) {
        return false;
    }
    let Some(info) = value.get_represented_type_info() else {
        return true;
    };
    registry
        .get_type_data::<InspectorEguiImpl>(info.type_id())
        .is_none()
}

fn field_names(value: &dyn Struct) -> Vec<&'static str> {
    match value.get_represented_type_info() {
        Some(TypeInfo::Struct(info)) => info.iter().map(|field| field.name()).collect(),
        _ => Vec::new(),
    }
}

/// `distance_fog` -> `Distance fog`, `npc_lights` -> `NPC lights`.
fn section_title(name: &str) -> String {
    let words: Vec<String> = name
        .split('_')
        .enumerate()
        .map(|(index, word)| {
            if ACRONYMS.contains(&word) {
                word.to_uppercase()
            } else if index == 0 {
                let mut chars = word.chars();
                chars
                    .next()
                    .map(|first| first.to_uppercase().chain(chars).collect())
                    .unwrap_or_default()
            } else {
                word.to_owned()
            }
        })
        .collect();
    words.join(" ")
}

/// Linear RGB: a swatch that opens a picker, then the numbers (they may go above 1).
fn colour_row(ui: &mut egui::Ui, rgb: &mut [f32; 3]) -> bool {
    ui.horizontal(|ui| {
        let mut changed = ui.color_edit_button_rgb(rgb).changed();
        changed |= drag_values(ui, rgb);
        changed
    })
    .inner
}

/// `None` follows something else (the doc comment says what); ticking the box sets a colour.
fn optional_colour_row(ui: &mut egui::Ui, rgb: &mut Option<[f32; 3]>) -> bool {
    ui.horizontal(|ui| {
        let mut custom = rgb.is_some();
        let mut changed = ui
            .checkbox(&mut custom, "")
            .on_hover_text("Off: automatic")
            .changed();
        if changed {
            *rgb = custom.then_some([1.0; 3]);
        }
        match rgb {
            Some(rgb) => {
                changed |= ui.color_edit_button_rgb(rgb).changed();
                changed |= drag_values(ui, rgb);
            }
            None => {
                ui.weak("automatic");
            }
        }
        changed
    })
    .inner
}

fn number_row(ui: &mut egui::Ui, values: &mut [f32]) -> bool {
    ui.horizontal(|ui| drag_values(ui, values)).inner
}

fn drag_values(ui: &mut egui::Ui, values: &mut [f32]) -> bool {
    let mut changed = false;
    for value in values {
        changed |= ui
            .add(egui::DragValue::new(value).speed(ARRAY_DRAG_SPEED))
            .changed();
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_titles_read_like_words() {
        assert_eq!(section_title("distance_fog"), "Distance fog");
        assert_eq!(section_title("ssao"), "SSAO");
        assert_eq!(section_title("npc_lights"), "NPC lights");
        assert_eq!(section_title(""), "");
    }
}
