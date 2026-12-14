pub mod sandbox;
pub mod world;

use std::sync::Arc;

use bevy::prelude::*;
use kubi_core::coords::{DEFAULT_MAX_CY, DEFAULT_MIN_CY};
use kubi_core::materials::{MaterialRegistry, VoxelId};
use kubi_core::KubiCorePlugin;

use crate::world::{ClientVoxelWorld, SharedMaterialRegistry};

#[cfg(feature = "render")]
pub mod render;

pub struct KubiClientCorePlugin;

impl Plugin for KubiClientCorePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<KubiCorePlugin>() {
            app.add_plugins(KubiCorePlugin);
        }
        // The embedded `assets/materials.ron` copy is compile-time validated
        // by the kubi_core test suite; a failure here means a broken manifest.
        let registry = MaterialRegistry::load_default().expect("materials manifest");
        let bedrock_id = registry.id_by_name("bedrock").unwrap_or(VoxelId::AIR);
        app.insert_resource(SharedMaterialRegistry(Arc::new(registry)));
        app.insert_resource(ClientVoxelWorld::new(
            DEFAULT_MIN_CY,
            DEFAULT_MAX_CY,
            bedrock_id,
        ));
    }
}

#[cfg(feature = "render")]
pub struct KubiClientRenderPlugin;

#[cfg(feature = "render")]
impl Plugin for KubiClientRenderPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(bevy::diagnostic::FrameTimeDiagnosticsPlugin::default())
            .init_resource::<render::mesh_tasks::ChunkRenderState>()
            .add_systems(
                Startup,
                (
                    render::materials::init_voxel_materials,
                    render::scene::setup_scene,
                    render::hud::setup_hud,
                ),
            )
            .add_systems(
                Update,
                (
                    render::mesh_tasks::dispatch_chunk_mesh_tasks,
                    render::mesh_tasks::collect_chunk_mesh_tasks,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (render::hud::update_hud_text, render::scene::draw_target_gizmo),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_core_plugin_runs_headless() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, KubiClientCorePlugin));
        app.update();
    }
}
