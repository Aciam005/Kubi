//! Async `AsyncComputeTaskPool` chunk meshing: snapshot dispatch, non-blocking
//! task polling, stale-generation discard, and the zero-entity rule.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::prelude::*;
use bevy::tasks::{block_on, poll_once, AsyncComputeTaskPool, Task};

use kubi_core::coords::{chunk_to_world_origin, ChunkCoord};
use kubi_core::mesher::{mesh_chunk, MeshBuffers, PassBuffers};

use crate::render::materials::VoxelRenderMaterials;
use crate::world::{ClientVoxelWorld, MeshSnapshotResult, SharedMaterialRegistry};

/// Upper bound on new mesh tasks spawned per frame.
pub const MAX_MESH_DISPATCH_PER_FRAME: usize = 32;

#[derive(Default)]
pub struct ChunkMeshEntities {
    pub opaque: Option<Entity>,
    pub translucent: Option<Entity>,
}

#[derive(Resource, Default)]
pub struct ChunkRenderState {
    pub entities: HashMap<ChunkCoord, ChunkMeshEntities>,
    pub in_flight: HashMap<ChunkCoord, (u64, Task<MeshBuffers>)>,
}

fn build_bevy_mesh(pass: &PassBuffers) -> Mesh {
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pass.positions.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, pass.normals.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, pass.colors.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, pass.uvs.clone());
    mesh.insert_indices(Indices::U32(pass.indices.clone()));
    mesh
}

/// Despawns both pass entities of `coord` and drops any in-flight task
/// (Plan 07 chunk unloading calls this to leave no orphans behind).
pub fn despawn_chunk_meshes(
    commands: &mut Commands,
    render_state: &mut ChunkRenderState,
    coord: ChunkCoord,
) {
    if let Some(slots) = render_state.entities.remove(&coord) {
        for entity in [slots.opaque, slots.translucent].into_iter().flatten() {
            commands.entity(entity).despawn();
        }
    }
    render_state.in_flight.remove(&coord);
}

pub fn dispatch_chunk_mesh_tasks(
    mut commands: Commands,
    mut world: ResMut<ClientVoxelWorld>,
    registry: Res<SharedMaterialRegistry>,
    mut render_state: ResMut<ChunkRenderState>,
    camera: Option<Single<&GlobalTransform, With<Camera3d>>>,
) {
    let focus = camera.map(|c| c.translation()).unwrap_or_default();
    let mut candidates: Vec<ChunkCoord> = world
        .dirty_chunks_iter()
        .filter(|coord| !render_state.in_flight.contains_key(coord))
        .collect();
    candidates.sort_by(|a, b| {
        let dist = |c: &ChunkCoord| (chunk_to_world_origin(*c) - focus).length_squared();
        dist(a).total_cmp(&dist(b))
    });

    let mut dispatched = 0;
    for coord in candidates {
        if dispatched == MAX_MESH_DISPATCH_PER_FRAME {
            break;
        }
        match world.prepare_mesh_snapshot(coord, &registry.0) {
            MeshSnapshotResult::NotReady => {} // Wait for the missing neighbor.
            MeshSnapshotResult::SkipEmpty => {
                world.clear_dirty(coord);
                despawn_chunk_meshes(&mut commands, &mut render_state, coord);
            }
            MeshSnapshotResult::Ready {
                generation,
                padded,
            } => {
                world.clear_dirty(coord);
                let reg = Arc::clone(&registry.0);
                let task = AsyncComputeTaskPool::get()
                    .spawn(async move { mesh_chunk(&padded, &reg) });
                render_state.in_flight.insert(coord, (generation, task));
                dispatched += 1;
            }
        }
    }
}

pub fn collect_chunk_mesh_tasks(
    mut commands: Commands,
    mut world: ResMut<ClientVoxelWorld>,
    mut render_state: ResMut<ChunkRenderState>,
    materials: Res<VoxelRenderMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let coords: Vec<ChunkCoord> = render_state.in_flight.keys().copied().collect();
    for coord in coords {
        // `poll_once` takes the task by `&mut`, so pending tasks stay parked
        // in the map untouched; only completed ones are removed below.
        let Some((generation, task)) = render_state
            .in_flight
            .get_mut(&coord)
            .map(|(task_gen, task)| (*task_gen, task))
        else {
            continue;
        };
        let Some(buffers) = block_on(poll_once(task)) else {
            continue; // Still running on the compute pool.
        };
        render_state.in_flight.remove(&coord);

        if !world.contains_chunk(coord) {
            despawn_chunk_meshes(&mut commands, &mut render_state, coord);
            continue;
        }
        if world.generation(coord) != generation {
            // The chunk changed while meshing: discard and re-queue.
            world.requeue_dirty(coord);
            continue;
        }

        // Zero-Entity Rule per pass: empty passes spawn nothing and despawn
        // whatever they had; if both end up empty the chunk has no entities.
        let mut slots = render_state.entities.remove(&coord).unwrap_or_default();
        apply_pass(
            &mut commands,
            &mut meshes,
            &materials.opaque,
            coord,
            &buffers.opaque,
            &mut slots.opaque,
        );
        apply_pass(
            &mut commands,
            &mut meshes,
            &materials.translucent,
            coord,
            &buffers.translucent,
            &mut slots.translucent,
        );
        if slots.opaque.is_some() || slots.translucent.is_some() {
            render_state.entities.insert(coord, slots);
        }
    }
}

fn apply_pass(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: &Handle<StandardMaterial>,
    coord: ChunkCoord,
    pass: &PassBuffers,
    slot: &mut Option<Entity>,
) {
    if pass.is_empty() {
        if let Some(entity) = slot.take() {
            commands.entity(entity).despawn();
        }
        return;
    }
    let mesh = meshes.add(build_bevy_mesh(pass));
    match slot {
        Some(entity) => {
            commands.entity(*entity).insert(Mesh3d(mesh));
        }
        None => {
            *slot = Some(
                commands
                    .spawn((
                        Mesh3d(mesh),
                        MeshMaterial3d(material.clone()),
                        Transform::from_translation(chunk_to_world_origin(coord)),
                    ))
                    .id(),
            );
        }
    }
}
