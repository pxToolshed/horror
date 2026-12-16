//! Emissive materials from glTF react to the camera exposure.
//!
//! glTF has no field for `StandardMaterial::emissive_exposure_weight`, so every material that
//! belongs to a loaded glTF scene gets the weight from `RenderSettings::emissive`. With weight
//! 1.0 emissive values are real luminance (nits, exported by upstruct via
//! `KHR_materials_emissive_strength`) and brighten or dim together with the exposure zones,
//! like the lights from M3. Materials created in code keep their own weight.

use bevy::platform::collections::HashSet;
use bevy::prelude::*;

use super::RenderSettings;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<GltfMaterials>().add_systems(
        Update,
        (collect_gltf_materials, apply_exposure_weight).chain(),
    );
}

/// Materials of meshes inside glTF scenes; only these are touched.
#[derive(Resource, Default)]
struct GltfMaterials {
    all: HashSet<AssetId<StandardMaterial>>,
    /// Collected since the last apply; get the weight even if the settings did not change.
    new: Vec<AssetId<StandardMaterial>>,
}

fn collect_gltf_materials(
    meshes: Query<
        (Entity, &MeshMaterial3d<StandardMaterial>),
        Added<MeshMaterial3d<StandardMaterial>>,
    >,
    parents: Query<&ChildOf>,
    asset_roots: Query<(), With<WorldAssetRoot>>,
    mut known: ResMut<GltfMaterials>,
) {
    for (entity, material) in &meshes {
        let from_gltf = parents
            .iter_ancestors(entity)
            .any(|ancestor| asset_roots.contains(ancestor));
        let id = material.id();
        if from_gltf && known.all.insert(id) {
            known.new.push(id);
        }
    }
}

fn apply_exposure_weight(
    settings: Res<RenderSettings>,
    mut known: ResMut<GltfMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let weight = settings.emissive.exposure_weight;
    let ids: Vec<_> = if settings.is_changed() {
        known.new.clear();
        known.all.iter().copied().collect()
    } else if known.new.is_empty() {
        return;
    } else {
        std::mem::take(&mut known.new)
    };
    for id in ids {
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
    fn only_gltf_materials_get_the_weight_and_follow_settings() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>()
            .init_resource::<RenderSettings>()
            .add_plugins(plugin);

        let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        let from_gltf = materials.add(StandardMaterial::default());
        let from_code = materials.add(StandardMaterial::default());
        let world = app.world_mut();
        let root = world.spawn(WorldAssetRoot::default()).id();
        let node = world.spawn(ChildOf(root)).id();
        world.spawn((MeshMaterial3d(from_gltf.clone()), ChildOf(node)));
        world.spawn(MeshMaterial3d(from_code.clone()));
        app.update();

        assert_eq!(weight(&app, &from_gltf), 1.0);
        assert_eq!(weight(&app, &from_code), 0.0);

        app.world_mut()
            .resource_mut::<RenderSettings>()
            .emissive
            .exposure_weight = 0.25;
        app.update();
        assert_eq!(weight(&app, &from_gltf), 0.25);
        assert_eq!(weight(&app, &from_code), 0.0);
    }
}
