//! The two stock M1a voxel materials (vertex colors carry albedo × AO × sky).

use bevy::prelude::*;

#[derive(Resource)]
pub struct VoxelRenderMaterials {
    pub opaque: Handle<StandardMaterial>,
    pub translucent: Handle<StandardMaterial>,
}

pub fn init_voxel_materials(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let opaque = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.85,
        metallic: 0.0,
        reflectance: 0.25,
        alpha_mode: AlphaMode::Opaque,
        ..default()
    });
    // `AlphaMode::Blend` routes to the Transparent3d phase and disables
    // depth writes automatically (no `depth_write_enabled` field in 0.20).
    let translucent = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.15,
        metallic: 0.0,
        reflectance: 0.5,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        ..default()
    });
    commands.insert_resource(VoxelRenderMaterials { opaque, translucent });
}
