//! Emissive materials from glTF react to the camera exposure.
//!
//! glTF has no field for `StandardMaterial::emissive_exposure_weight`, so every material that
//! belongs to a loaded glTF scene gets the weight from `RenderSettings::emissive`. With weight
//! 1.0 emissive values are real luminance (nits, exported by upstruct via
//! `KHR_materials_emissive_strength`) and brighten or dim together with the exposure zones,
//! like the lights from M3. Materials created in code keep their own weight.
//!
//! Fallback: a material whose emissive colour stays at or below [`MAX_EMISSIVE_WITHOUT_NITS`]
//! was exported without an emissive strength (glTF `emissiveFactor` alone is capped at 1.0).
//! It keeps weight 0, a fixed on-screen brightness, so it still glows visibly. Real luminance
//! values are far above that (a dim screen is about 200 nits), so the two cases don't overlap.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::RenderSettings;

/// Highest emissive channel value a material without `KHR_materials_emissive_strength` can have.
const MAX_EMISSIVE_WITHOUT_NITS: f32 = 1.0;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<GltfMaterials>().add_systems(
        Update,
        (collect_gltf_materials, apply_exposure_weight).chain(),
    );
}

/// Materials of meshes inside glTF scenes; only these are touched.
#[derive(Resource, Default)]
pub(super) struct GltfMaterials {
    /// Material and whether its emissive is in nits (decided once, when first seen, so later
    /// changes such as flicker dimming the glow can't flip it).
    all: HashMap<AssetId<StandardMaterial>, bool>,
    /// Collected since the last apply; get the weight even if the settings did not change.
    new: Vec<AssetId<StandardMaterial>>,
}

impl GltfMaterials {
    /// A copy of a material made in code for one mesh (e.g. a lamp's own glow, see `lamps`)
    /// follows the exposure like its original. Decided from the original, so a copy that is
    /// dimmed right away still counts as in nits.
    pub(super) fn adopt_copy(
        &mut self,
        copy: AssetId<StandardMaterial>,
        original: AssetId<StandardMaterial>,
        original_material: &StandardMaterial,
    ) {
        let in_nits = self
            .all
            .get(&original)
            .copied()
            .unwrap_or_else(|| emissive_is_in_nits(original_material.emissive));
        self.all.insert(copy, in_nits);
        self.new.push(copy);
    }
}

fn collect_gltf_materials(
    meshes: Query<
        (Entity, &MeshMaterial3d<StandardMaterial>),
        Added<MeshMaterial3d<StandardMaterial>>,
    >,
    parents: Query<&ChildOf>,
    asset_roots: Query<(), With<WorldAssetRoot>>,
    materials: Res<Assets<StandardMaterial>>,
    mut known: ResMut<GltfMaterials>,
) {
    for (entity, material) in &meshes {
        let id = material.id();
        if known.all.contains_key(&id) {
            continue;
        }
        let from_gltf = parents
            .iter_ancestors(entity)
            .any(|ancestor| asset_roots.contains(ancestor));
        let Some(material) = materials.get(id).filter(|_| from_gltf) else {
            continue;
        };
        let in_nits = emissive_is_in_nits(material.emissive);
        known.all.insert(id, in_nits);
        known.new.push(id);
    }
}

fn emissive_is_in_nits(emissive: LinearRgba) -> bool {
    emissive.red.max(emissive.green).max(emissive.blue) > MAX_EMISSIVE_WITHOUT_NITS
}

fn apply_exposure_weight(
    settings: Res<RenderSettings>,
    mut known: ResMut<GltfMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let ids: Vec<_> = if settings.is_changed() {
        known.new.clear();
        known.all.keys().copied().collect()
    } else if known.new.is_empty() {
        return;
    } else {
        std::mem::take(&mut known.new)
    };
    for id in ids {
        let weight = if known.all.get(&id) == Some(&true) {
            settings.emissive.exposure_weight
        } else {
            0.0
        };
        // Check first: `get_mut` alone would re-upload every material to the GPU.
        let differs = materials
            .get(id)
            .is_some_and(|material| material.emissive_exposure_weight != weight);
        if differs && let Some(mut material) = materials.get_mut(id) {
            material.emissive_exposure_weight = weight;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weight(app: &App, handle: &Handle<StandardMaterial>) -> f32 {
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(handle)
            .unwrap()
            .emissive_exposure_weight
    }

    #[test]
    fn only_gltf_materials_in_nits_get_the_weight_and_follow_settings() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>()
            .init_resource::<RenderSettings>()
            .add_plugins(plugin);

        let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        let nits = StandardMaterial {
            emissive: LinearRgba::rgb(3000.0, 2800.0, 2500.0),
            ..default()
        };
        let from_gltf = materials.add(nits.clone());
        let without_nits = materials.add(StandardMaterial {
            emissive: LinearRgba::rgb(1.0, 0.5, 0.0),
            ..default()
        });
        let from_code = materials.add(nits);
        let world = app.world_mut();
        let root = world.spawn(WorldAssetRoot::default()).id();
        let node = world.spawn(ChildOf(root)).id();
        world.spawn((MeshMaterial3d(from_gltf.clone()), ChildOf(node)));
        world.spawn((MeshMaterial3d(without_nits.clone()), ChildOf(node)));
        world.spawn(MeshMaterial3d(from_code.clone()));
        app.update();

        assert_eq!(weight(&app, &from_gltf), 1.0);
        assert_eq!(weight(&app, &without_nits), 0.0);
        assert_eq!(weight(&app, &from_code), 0.0);

        app.world_mut()
            .resource_mut::<RenderSettings>()
            .emissive
            .exposure_weight = 0.25;
        app.update();
        assert_eq!(weight(&app, &from_gltf), 0.25);
        assert_eq!(weight(&app, &without_nits), 0.0);
        assert_eq!(weight(&app, &from_code), 0.0);
    }
}
