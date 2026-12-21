//! F5: AI panel. Edits each NPC kind's values (Save writes the kind's `.ron`, the source file,
//! not a copy in `target`), shows each NPC's current decision with the scores of all its
//! behaviours, and has buttons to spawn a stalker in front of the player or MOP beside
//! them, remove all NPCs and rebuild the navmesh.
//!
//! While the panel is open, gizmos show per NPC: the field of view for thrown props, every
//! noticed threat with its flight path to the closest point, and where it looks; per stalker
//! the distance band (inner ring `min_distance`, outer ring `max_distance`); per companion its
//! place behind the player (ring of `slot_tolerance`). "Show navmesh" draws the navmesh and the
//! agents' paths (landmass debug drawing).

use avian3d::prelude::*;
use bevy::color::palettes::css;
use bevy::ecs::entity_disabling::Disabled;
use bevy::prelude::*;
use bevy_inspector_egui::bevy_egui::{EguiPrimaryContextPass, egui};
use bevy_landmass::debug::{EnableLandmassDebug, Landmass3dDebugPlugin};
use bevy_landmass::prelude::*;

use super::panels::{Panel, WINDOW_MARGIN, egui_context, panel_open, save_button, save_file};
use super::settings_ui::show_settings;
use crate::npc::{
    BodyShape, CompanionSettings, CompanionSlot, Detail, DetailLevel, LastScores, LightBudget,
    LookTarget, Npc, NpcKind, NpcSettings, Perception, RebuildNavmesh, SpawnNpc, Stalker,
    StalkerSettings, ThreatMemory, settings_file_path, settings_file_text,
};
use crate::player::{Player, PlayerCamera};

/// Window size when first opened (logical pixels); freely resizable afterwards.
const WINDOW_SIZE: [f32; 2] = [340.0, 520.0];
/// Below the stats overlay in the top left corner.
const WINDOW_TOP_OFFSET: f32 = 120.0;
/// How far in front of the player the spawn button puts a stalker (m).
const STALKER_AHEAD: f32 = 6.0;
/// Where the spawn button puts a companion: this far in front of the player and to the right
/// (m).
const COMPANION_AHEAD: f32 = 1.5;
const COMPANION_RIGHT: f32 = 1.0;
/// Highest point above the spawn spot from which the floor is searched (m).
const FLOOR_SEARCH_UP: f32 = 1.5;
/// Deepest point below it (m).
const FLOOR_SEARCH_DOWN: f32 = 6.0;
/// Length of the field-of-view lines (m).
const VIEW_LINE_LENGTH: f32 = 3.0;
/// Height of the rings above the floor (m).
const RING_HEIGHT: f32 = 0.05;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(Landmass3dDebugPlugin {
        draw_on_start: false,
        ..Default::default()
    })
    .init_resource::<ShowGizmos>()
    .add_observer(spawn_ahead)
    .add_systems(
        EguiPrimaryContextPass,
        ai_panel.run_if(panel_open(Panel::Ai)),
    )
    .add_systems(
        Update,
        (draw_npc_gizmos, draw_stalker_gizmos, draw_companion_gizmos)
            .run_if(panel_open(Panel::Ai))
            .run_if(|show: Res<ShowGizmos>| show.0),
    );
}

/// Whether the AI gizmos are drawn while the panel is open.
#[derive(Resource)]
struct ShowGizmos(bool);

impl Default for ShowGizmos {
    fn default() -> Self {
        Self(true)
    }
}

/// Spawns an NPC of a kind near the player (see the constants).
#[derive(Event, Debug, Clone, Copy)]
struct SpawnAhead(NpcKind);

fn ai_panel(world: &mut World) {
    let Some(mut context) = egui_context(world) else {
        return;
    };
    let ctx = context.get_mut();
    let screen = ctx.content_rect();
    let npcs = npc_reports(world);
    let mut spawn = None;
    let mut remove = false;
    let mut rebuild = false;
    egui::Window::new("AI (F5)")
        .default_size(WINDOW_SIZE)
        .pivot(egui::Align2::LEFT_TOP)
        .default_pos([
            screen.left() + WINDOW_MARGIN,
            screen.top() + WINDOW_TOP_OFFSET,
        ])
        .resizable(true)
        .show(ctx, |ui| {
            // Solid scroll bars take their own space instead of covering the controls.
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button("Spawn stalker")
                        .on_hover_text(format!("{STALKER_AHEAD} m in front of the player"))
                        .clicked()
                    {
                        spawn = Some(NpcKind::Stalker);
                    }
                    if ui
                        .button("Spawn companion")
                        .on_hover_text("MOP, just in front of the player to the right")
                        .clicked()
                    {
                        spawn = Some(NpcKind::Companion);
                    }
                });
                ui.horizontal(|ui| {
                    remove = ui.button("Remove NPCs").clicked();
                    rebuild = ui
                        .button("Rebuild navmesh")
                        .on_hover_text("From the static colliders that exist right now")
                        .clicked();
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut world.resource_mut::<ShowGizmos>().0, "Show gizmos");
                    ui.checkbox(
                        &mut world.resource_mut::<EnableLandmassDebug>().0,
                        "Show navmesh",
                    );
                });

                ui.separator();
                if !npcs.is_empty() {
                    let count = |level| npcs.iter().filter(|npc| npc.level == level).count();
                    ui.label(format!(
                        "{} NPCs: {} near, {} mid, {} asleep; {} lit",
                        npcs.len(),
                        count(DetailLevel::Near),
                        count(DetailLevel::Mid),
                        count(DetailLevel::Asleep),
                        npcs.iter().filter(|npc| npc.lit).count(),
                    ));
                }
                if npcs.is_empty() {
                    ui.label(
                        "No NPCs. Place a \"spawn\": \"enemy\" or \"spawn\": \"companion\" \
                         marker in upstruct or use the buttons.",
                    );
                }
                for (index, npc) in npcs.iter().enumerate() {
                    egui::CollapsingHeader::new(format!(
                        "{} {}: {}",
                        npc.name,
                        index + 1,
                        npc.scores.decision
                    ))
                    .id_salt(("npc", index))
                    .default_open(true)
                    .show(ui, |ui| npc_section(ui, npc));
                }

                ui.separator();
                settings_section::<StalkerSettings>(world, ui, "Stalker settings");
                settings_section::<CompanionSettings>(world, ui, "Companion settings");
            });
        });
    if let Some(kind) = spawn {
        world.trigger(SpawnAhead(kind));
    }
    if remove {
        let npcs: Vec<Entity> = world
            .query_filtered::<Entity, (With<Npc>, Allow<Disabled>)>()
            .iter(world)
            .collect();
        for npc in npcs {
            world.despawn(npc);
        }
    }
    if rebuild {
        world.trigger(RebuildNavmesh);
    }
}

fn settings_section<S: NpcSettings>(world: &mut World, ui: &mut egui::Ui, title: &str) {
    egui::CollapsingHeader::new(title)
        .default_open(false)
        .show(ui, |ui| {
            ui.push_id(title, |ui| {
                show_settings::<S>(world, ui);
            });
            let path = settings_file_path::<S>();
            if save_button(ui, &path) {
                save_file(&path, settings_file_text(world.resource::<S>()));
            }
        });
}

/// What the panel shows about one NPC.
struct NpcReport {
    name: String,
    scores: LastScores,
    path: String,
    threats: usize,
    level: DetailLevel,
    lit: bool,
}

fn npc_reports(world: &mut World) -> Vec<NpcReport> {
    world
        .query_filtered::<(
            Option<&Name>,
            &LastScores,
            Option<&AgentState>,
            Option<&ThreatMemory>,
            &Detail,
            &LightBudget,
        ), (With<Npc>, Allow<Disabled>)>()
        .iter(world)
        .map(|(name, scores, state, memory, detail, light)| NpcReport {
            name: name.map_or_else(|| "NPC".to_owned(), |name| name.to_string()),
            scores: scores.clone(),
            path: state.map_or_else(|| "no navigation".to_owned(), |s| format!("{s:?}")),
            threats: memory.map_or(0, |m| m.threats.len()),
            level: detail.level,
            lit: light.lit,
        })
        .collect()
}

fn npc_section(ui: &mut egui::Ui, npc: &NpcReport) {
    let scores = &npc.scores;
    egui::Grid::new(ui.next_auto_id())
        .num_columns(2)
        .show(ui, |ui| {
            for (name, score) in &scores.scores {
                ui.label(name);
                ui.label(score.map_or_else(|| "-".to_owned(), |s| format!("{s:.1}")));
                ui.end_row();
            }
            ui.label("Distance");
            ui.label(
                scores
                    .distance
                    .map_or_else(|| "-".to_owned(), |d| format!("{d:.1} m")),
            );
            ui.end_row();
            ui.label("Path");
            ui.label(&npc.path);
            ui.end_row();
            ui.label("Threats");
            ui.label(npc.threats.to_string());
            ui.end_row();
            ui.label("Detail");
            ui.label(format!("{:?}", npc.level));
            ui.end_row();
            ui.label("Lights");
            ui.label(if npc.lit { "on" } else { "off" });
            ui.end_row();
        });
}

fn spawn_ahead(
    spawn: On<SpawnAhead>,
    mut commands: Commands,
    spatial: SpatialQuery,
    player: Single<(Entity, &GlobalTransform), With<Player>>,
    camera: Single<&GlobalTransform, With<PlayerCamera>>,
) {
    let (player, player_transform) = *player;
    let forward = camera.forward().as_vec3();
    let forward = Vec3::new(forward.x, 0.0, forward.z)
        .try_normalize()
        .unwrap_or(Vec3::NEG_Z);
    let right = forward.cross(Vec3::Y);
    let (offset, facing) = match spawn.0 {
        // Facing the player.
        NpcKind::Stalker => (forward * STALKER_AHEAD, -forward),
        // Looking the same way as the player.
        NpcKind::Companion => (forward * COMPANION_AHEAD + right * COMPANION_RIGHT, forward),
    };
    let spot = player_transform.translation() + offset;
    let filter = SpatialQueryFilter::from_excluded_entities([player]);
    let floor = spatial
        .cast_ray(
            spot + Vec3::Y * FLOOR_SEARCH_UP,
            Dir3::NEG_Y,
            FLOOR_SEARCH_UP + FLOOR_SEARCH_DOWN,
            true,
            &filter,
        )
        .map(|hit| spot + Vec3::Y * (FLOOR_SEARCH_UP - hit.distance));
    let Some(position) = floor else {
        warn!("No floor at the spawn spot; no {} spawned", spawn.0.label());
        return;
    };
    commands.trigger(SpawnNpc {
        kind: spawn.0,
        position,
        forward: facing,
        marker: None,
    });
}

/// A circle lying flat at `centre`.
fn flat_circle(centre: Vec3) -> Isometry3d {
    Isometry3d::new(centre, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
}

/// Field of view, threats and where it looks, for every NPC.
fn draw_npc_gizmos(
    mut gizmos: Gizmos,
    npcs: Query<
        (
            &GlobalTransform,
            &Perception,
            &LookTarget,
            Option<&ThreatMemory>,
        ),
        With<Npc>,
    >,
) {
    for (transform, perception, look, memory) in &npcs {
        let centre = transform.translation();
        let forward = transform.forward().as_vec3();
        let forward = Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero();
        for side in [-1.0, 1.0] {
            let edge = Quat::from_rotation_y(side * perception.vision_half_angle) * forward;
            gizmos.line(
                centre,
                centre + edge * VIEW_LINE_LENGTH,
                css::LIGHT_SKY_BLUE,
            );
        }
        for threat in memory.into_iter().flat_map(|m| &m.threats) {
            let color = if threat.dodged { css::GRAY } else { css::RED };
            let start = threat.closest_point - threat.velocity * threat.time_to_closest;
            gizmos.line(start, threat.closest_point, color);
            gizmos.sphere(
                Isometry3d::from_translation(threat.closest_point),
                0.1,
                color,
            );
        }
        if let Some(point) = look.0 {
            gizmos.line(centre, point, css::ORANGE);
        }
    }
}

fn draw_stalker_gizmos(
    mut gizmos: Gizmos,
    settings: Res<StalkerSettings>,
    stalkers: Query<(&GlobalTransform, &BodyShape), With<Stalker>>,
) {
    for (transform, shape) in &stalkers {
        let feet = transform.translation() - Vec3::Y * (shape.0.float_height - RING_HEIGHT);
        gizmos.circle(flat_circle(feet), settings.min_distance, css::ORANGE_RED);
        gizmos.circle(flat_circle(feet), settings.max_distance, css::GOLD);
    }
}

fn draw_companion_gizmos(
    mut gizmos: Gizmos,
    settings: Res<CompanionSettings>,
    companions: Query<(&GlobalTransform, &CompanionSlot)>,
) {
    for (transform, slot) in &companions {
        let Some(point) = slot.point else {
            continue;
        };
        let spot = point + Vec3::Y * RING_HEIGHT;
        gizmos.circle(flat_circle(spot), settings.slot_tolerance, css::LIME);
        gizmos.line(transform.translation(), spot, css::LIME);
    }
}
