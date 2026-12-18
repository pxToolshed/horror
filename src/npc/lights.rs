//! A budget for the lights NPCs carry in their models (an eye, a beacon).
//!
//! Every light costs GPU time on every pixel it reaches, so only
//! `RenderSettings::npc_lights.max_lit` NPCs light up their surroundings at once (set by the
//! quality preset). An NPC's lights go on and off together, fading over `fade_time`:
//!
//! 1. NPCs with [`KeepsLight`] (the companion) always keep theirs.
//! 2. The other slots go to the nearest NPCs in view; one that is lit keeps its slot until
//!    another is [`HYSTERESIS`] metres nearer, so two NPCs at the same distance don't flicker.
//!
//! Sleeping NPCs (see `detail`) get none. A light that is off is hidden, so it costs nothing
//! and gets no shadow. Its glowing material stays, so the NPC still looks switched on.
//!
//! Kinds that dim a light of their own set [`NpcLight::scale`] instead of its intensity.

use bevy::camera::Projection;
use bevy::ecs::entity_disabling::Disabled;
use bevy::prelude::*;

use super::Npc;
use super::detail::Detail;
use super::model::NpcModelReady;
use crate::atmosphere::RenderSettings;

/// A lit NPC keeps its light until another one is this much nearer (m).
const HYSTERESIS: f32 = 2.0;
/// NPCs this close to the camera count as in view in any direction: their light reaches the
/// player even from behind (m).
const ALWAYS_IN_VIEW: f32 = 6.0;
/// Added to the camera's view cone, so an NPC just outside the picture can light into it
/// (rad).
const VIEW_MARGIN: f32 = 0.3;

pub(super) fn plugin(app: &mut App) {
    app.register_type::<NpcLight>()
        .register_type::<LightBudget>()
        .add_observer(find_lights)
        .add_systems(Update, (assign_lights, fade_lights).chain());
}

/// On an NPC kind that always keeps its lights on (outside the budget's count).
#[derive(Component, Reflect, Debug, Clone, Copy, Default)]
#[reflect(Component)]
pub struct KeepsLight;

/// On every light in an NPC's model.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
pub struct NpcLight {
    /// The NPC it belongs to.
    pub npc: Entity,
    /// Its intensity as modelled.
    pub modelled: f32,
    /// Share of the modelled intensity; kinds dim their lights with this.
    pub scale: f32,
}

/// On every NPC: whether its lights are on, and how far faded in.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq, Default)]
#[reflect(Component)]
pub struct LightBudget {
    /// The NPC has lights at all (set once its model is there).
    pub has_lights: bool,
    /// Its lights should be on.
    pub lit: bool,
    /// 0 = off, 1 = fully on.
    pub level: f32,
}

fn find_lights(
    ready: On<NpcModelReady>,
    mut commands: Commands,
    children: Query<&Children>,
    spots: Query<&SpotLight>,
    points: Query<&PointLight>,
    mut npcs: Query<&mut LightBudget>,
) {
    let mut found = false;
    for entity in children.iter_descendants(ready.scene) {
        let modelled = if let Ok(spot) = spots.get(entity) {
            spot.intensity
        } else if let Ok(point) = points.get(entity) {
            point.intensity
        } else {
            continue;
        };
        found = true;
        // Off until the budget gives the NPC a slot.
        commands.entity(entity).insert((
            NpcLight {
                npc: ready.entity,
                modelled,
                scale: 1.0,
            },
            Visibility::Hidden,
        ));
    }
    if let Ok(mut budget) = npcs.get_mut(ready.entity) {
        budget.has_lights = found;
    }
}

/// Decides which NPCs have their lights on.
fn assign_lights(
    settings: Res<RenderSettings>,
    camera: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
    mut npcs: Query<
        (&GlobalTransform, &Detail, Has<KeepsLight>, &mut LightBudget),
        (With<Npc>, Allow<Disabled>),
    >,
) {
    let Some((camera, projection)) = camera.iter().next() else {
        return;
    };
    let eye = camera.translation();
    let forward = camera.forward().as_vec3();
    let half_view = match projection {
        Projection::Perspective(p) => {
            // Half the diagonal field of view.
            let half_height = (p.fov * 0.5).tan();
            (half_height * Vec2::new(p.aspect_ratio, 1.0).length()).atan()
        }
        _ => std::f32::consts::FRAC_PI_2,
    };

    let mut candidates = Vec::new();
    for (index, (transform, detail, keeps, budget)) in npcs.iter().enumerate() {
        if !budget.has_lights || detail.level == super::detail::DetailLevel::Asleep {
            continue;
        }
        if keeps {
            candidates.push((index, f32::NEG_INFINITY));
            continue;
        }
        let offset = transform.translation() - eye;
        let distance = offset.length();
        let in_view =
            distance < ALWAYS_IN_VIEW || forward.angle_between(offset) < half_view + VIEW_MARGIN;
        if in_view {
            let bonus = if budget.lit { HYSTERESIS } else { 0.0 };
            candidates.push((index, distance - bonus));
        }
    }
    candidates.sort_by(|a, b| a.1.total_cmp(&b.1));
    let max_lit = settings.npc_lights.max_lit;
    let mut lit = vec![false; npcs.iter().count()];
    for (rank, &(index, score)) in candidates.iter().enumerate() {
        lit[index] = score == f32::NEG_INFINITY || rank < max_lit;
    }
    for ((_, _, _, mut budget), lit) in npcs.iter_mut().zip(lit) {
        if budget.lit != lit {
            budget.lit = lit;
        }
    }
}

/// Fades each NPC's lights towards on or off and applies the result to its lights.
fn fade_lights(
    time: Res<Time>,
    settings: Res<RenderSettings>,
    mut npcs: Query<&mut LightBudget, Allow<Disabled>>,
    mut lights: Query<(
        &NpcLight,
        &mut Visibility,
        Option<&mut SpotLight>,
        Option<&mut PointLight>,
    )>,
) {
    let step = time.delta_secs() / settings.npc_lights.fade_time.max(0.01);
    for mut budget in &mut npcs {
        let goal = if budget.lit { 1.0 } else { 0.0 };
        if budget.level != goal {
            budget.level += (goal - budget.level).clamp(-step, step);
        }
    }
    for (light, mut visibility, spot, point) in &mut lights {
        let level = npcs.get(light.npc).map_or(0.0, |budget| budget.level);
        let intensity = light.modelled * light.scale * level;
        if let Some(mut spot) = spot
            && spot.intensity != intensity
        {
            spot.intensity = intensity;
        }
        if let Some(mut point) = point
            && point.intensity != intensity
        {
            point.intensity = intensity;
        }
        visibility.set_if_neq(if level > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_diagonal_view_is_wider_than_half_the_vertical_one() {
        let p = PerspectiveProjection::default();
        let half_height = (p.fov * 0.5).tan();
        let half_view = (half_height * Vec2::new(16.0 / 9.0, 1.0).length()).atan();
        assert!(half_view > p.fov * 0.5);
        assert!(half_view < std::f32::consts::FRAC_PI_2);
    }
}
