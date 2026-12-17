//! F5: AI panel. Edits the NPC values (Save writes `ai.ron`, the source file, not a copy in
//! `target`), shows each NPC's current decision with the scores of all behaviours, and has
//! buttons to spawn a stalker in front of the player, remove all NPCs and rebuild the navmesh.
//!
//! While the panel is open, gizmos show per stalker: the distance band (inner ring
//! `min_distance`, outer ring `max_distance`), the field of view for thrown props, every
//! noticed threat with its flight path to the closest point, and the dodge direction.
//! "Show navmesh" draws the navmesh and the agents' paths (landmass debug drawing).

use avian3d::prelude::*;
use bevy::color::palettes::css;
use bevy::prelude::*;
use bevy_inspector_egui::bevy_egui::{EguiPrimaryContextPass, egui};
use bevy_inspector_egui::bevy_inspector;
use bevy_landmass::debug::{EnableLandmassDebug, Landmass3dDebugPlugin};
use bevy_landmass::prelude::*;
use bevy_yoetz::prelude::*;

use super::panels::{Panel, WINDOW_MARGIN, egui_context, panel_open, save_button, save_file};
use crate::npc::{
    AiSettings, FLOAT_HEIGHT as NPC_FLOAT_HEIGHT, LastScores, Npc, RebuildNavmesh, SpawnStalker,
    Stalker, StalkerBehavior, StalkerBehaviorDodge, ThreatMemory,
};
use crate::player::{Player, PlayerCamera};

const AI_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/settings/ai.ron");
/// Window size when first opened (logical pixels); freely resizable afterwards.
const WINDOW_SIZE: [f32; 2] = [340.0, 480.0];
/// Below the stats overlay in the top left corner.
const WINDOW_TOP_OFFSET: f32 = 120.0;
/// How far in front of the player the spawn button puts a stalker (m).
const SPAWN_AHEAD: f32 = 6.0;
/// Highest point above the spawn spot from which the floor is searched (m).
const FLOOR_SEARCH_UP: f32 = 1.5;
/// Deepest point below it (m).
const FLOOR_SEARCH_DOWN: f32 = 6.0;
/// Length of the field-of-view lines (m).
const VIEW_LINE_LENGTH: f32 = 3.0;
/// Height of the distance rings above the stalker's feet (m).
const RING_HEIGHT: f32 = 0.05;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(Landmass3dDebugPlugin {
        draw_on_start: false,
        ..Default::default()
    })
    .init_resource::<ShowGizmos>()
    .add_observer(spawn_stalker_ahead)
    .add_systems(
        EguiPrimaryContextPass,
        ai_panel.run_if(panel_open(Panel::Ai)),
    )
    .add_systems(
        Update,
        draw_gizmos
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

/// Spawns a stalker on the floor [`SPAWN_AHEAD`] metres in front of the player, facing them.
#[derive(Event, Debug, Clone, Copy)]
struct SpawnStalkerAhead;

fn ai_panel(world: &mut World) {
    let Some(mut context) = egui_context(world) else {
        return;
    };
    let ctx = context.get_mut();
    let screen = ctx.content_rect();
    let npcs = npc_reports(world);
    let mut spawn = false;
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
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal(|ui| {
                    spawn = ui
                        .button("Spawn stalker")
                        .on_hover_text(format!("{SPAWN_AHEAD} m in front of the player"))
                        .clicked();
                    remove = ui.button("Remove NPCs").clicked();
                    rebuild = ui
                        .button("Rebuild navmesh")
                        .on_hover_text("From the static colliders that exist right now")
                        .clicked();
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut world.resource_mut::<ShowGizmos>().0, "Show gizmos");
                    ui.checkbox(&mut world.resource_mut::<EnableLandmassDebug>().0, "Show navmesh");
                });

                ui.separator();
                if npcs.is_empty() {
                    ui.label("No NPCs. Place a \"spawn\": \"enemy\" marker in upstruct or use the button.");
                }
                for (index, npc) in npcs.iter().enumerate() {
                    egui::CollapsingHeader::new(format!("Stalker {}: {}", index + 1, npc.decision))
                        .id_salt(("npc", index))
                        .default_open(true)
                        .show(ui, |ui| npc_section(ui, npc));
                }

                ui.separator();
                egui::CollapsingHeader::new("Settings")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.push_id("ai_settings", |ui| {
                            bevy_inspector::ui_for_resource::<AiSettings>(world, ui);
                        });
                        if save_button(ui, AI_FILE) {
                            save_file(AI_FILE, world.resource::<AiSettings>().to_file_text());
                        }
                    });
            });
        });
    if spawn {
        world.trigger(SpawnStalkerAhead);
    }
    if remove {
        let npcs: Vec<Entity> = world
            .query_filtered::<Entity, With<Npc>>()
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

/// What the panel shows about one NPC.
struct NpcReport {
    decision: String,
    scores: LastScores,
    path: String,
    threats: usize,
}

fn npc_reports(world: &mut World) -> Vec<NpcReport> {
    world
        .query_filtered::<(
            &YoetzAdvisor<StalkerBehavior>,
            Option<&LastScores>,
            Option<&AgentState>,
            Option<&ThreatMemory>,
        ), With<Stalker>>()
        .iter(world)
        .map(|(advisor, scores, state, memory)| NpcReport {
            decision: advisor.active_key().as_ref().map_or_else(
                || "undecided".to_owned(),
                |key| behavior_name(&format!("{key:?}")),
            ),
            scores: scores.cloned().unwrap_or_default(),
            path: state.map_or_else(|| "no navigation".to_owned(), |s| format!("{s:?}")),
            threats: memory.map_or(0, |m| m.threats.len()),
        })
        .collect()
}

/// The behaviour's name without its fields: `Approach { target: 5v1 }` -> `Approach`.
fn behavior_name(debug: &str) -> String {
    debug
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect()
}

fn npc_section(ui: &mut egui::Ui, npc: &NpcReport) {
    let scores = &npc.scores;
    egui::Grid::new(ui.next_auto_id())
        .num_columns(2)
        .show(ui, |ui| {
            let row = |ui: &mut egui::Ui, name: &str, score: Option<f32>| {
                ui.label(name);
                ui.label(score.map_or_else(|| "-".to_owned(), |s| format!("{s:.1}")));
                ui.end_row();
            };
            row(ui, "Idle", Some(scores.idle));
            row(ui, "Approach", scores.approach);
            row(ui, "Hold", scores.hold);
            row(ui, "Retreat", scores.retreat);
            row(ui, "Dodge", scores.dodge);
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
        });
}

fn spawn_stalker_ahead(
    _: On<SpawnStalkerAhead>,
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
    let spot = player_transform.translation() + forward * SPAWN_AHEAD;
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
        warn!("No floor {SPAWN_AHEAD} m in front of the player; no stalker spawned");
        return;
    };
    commands.trigger(SpawnStalker {
        position,
        forward: -forward,
        marker: None,
    });
}

fn draw_gizmos(
    mut gizmos: Gizmos,
    settings: Res<AiSettings>,
    stalkers: Query<
        (
            &GlobalTransform,
            Option<&ThreatMemory>,
            Option<&StalkerBehaviorDodge>,
        ),
        With<Stalker>,
    >,
) {
    for (transform, memory, dodge) in &stalkers {
        let centre = transform.translation();
        let feet = centre - Vec3::Y * (NPC_FLOAT_HEIGHT - RING_HEIGHT);
        let flat = Isometry3d::new(feet, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
        gizmos.circle(flat, settings.min_distance, css::ORANGE_RED);
        gizmos.circle(flat, settings.max_distance, css::GOLD);

        let forward = transform.forward().as_vec3();
        let forward = Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero();
        for side in [-1.0, 1.0] {
            let edge = Quat::from_rotation_y(side * settings.vision_half_angle) * forward;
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
        if let Some(dodge) = dodge {
            gizmos.arrow(
                centre,
                centre + dodge.away * settings.dodge_distance,
                css::LIME,
            );
        }
    }
}
