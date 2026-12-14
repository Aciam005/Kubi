//! Sunlit M1a scene: sky color, ambient light, shadow-casting sun, fogged
//! 3D camera, and the yellow DDA target gizmo.

use bevy::prelude::*;

use kubi_core::coords::{voxel_to_world_center, VOXEL_SIZE_METERS};

use crate::sandbox::TargetHit;

pub fn setup_scene(mut commands: Commands) {
    commands.insert_resource(ClearColor(Color::srgb(0.53, 0.78, 0.96)));
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.85, 0.92, 1.0),
        brightness: 220.0,
        affects_lightmapped_meshes: true,
    });

    commands.spawn((
        DirectionalLight {
            color: Color::srgb(1.0, 0.97, 0.90),
            illuminance: 18_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(60.0, 120.0, 45.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    commands.spawn((
        Camera3d::default(),
        Transform::default(),
        DistanceFog {
            color: Color::srgba(0.62, 0.82, 0.97, 1.0),
            falloff: FogFalloff::Linear {
                start: 40.0,
                end: 85.0,
            },
            ..default()
        },
    ));
}

/// Outlines the DDA-targeted `25 cm` voxel with a slightly inflated cube.
pub fn draw_target_gizmo(target: Res<TargetHit>, mut gizmos: Gizmos) {
    let Some(hit) = target.0 else {
        return;
    };
    gizmos.cube(
        Transform::from_translation(voxel_to_world_center(hit.voxel))
            .with_scale(Vec3::splat(VOXEL_SIZE_METERS + 0.004)),
        Color::srgba(1.0, 0.95, 0.2, 0.9),
    );
}
