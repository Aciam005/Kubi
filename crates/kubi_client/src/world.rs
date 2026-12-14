//! Headless client voxel world: dirty-chunk tracking, neighbor-ready `34³`
//! mesh snapshots, and the `CollisionWorld` adapter over loaded chunks.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::prelude::*;
use kubi_core::chunk::{ChunkData, ChunkVoxels};
use kubi_core::collision::CollisionWorld;
use kubi_core::coords::{
    voxel_to_chunk_and_local, ChunkCoord, VoxelCoord, CHUNK_SIZE, CHUNK_SIZE_USIZE, DEFAULT_MAX_CY,
    DEFAULT_MIN_CY,
};
use kubi_core::materials::{MaterialRegistry, Opacity, VoxelId};
use kubi_core::mesher::{PaddedChunk, PADDED_SIZE};

/// Shared immutable registry handle handed to off-thread mesh tasks.
#[derive(Resource, Clone)]
pub struct SharedMaterialRegistry(pub Arc<MaterialRegistry>);

const CARDINAL_OFFSETS: [IVec3; 6] = [
    IVec3::new(1, 0, 0),
    IVec3::new(-1, 0, 0),
    IVec3::new(0, 1, 0),
    IVec3::new(0, -1, 0),
    IVec3::new(0, 0, 1),
    IVec3::new(0, 0, -1),
];

#[derive(Resource)]
pub struct ClientVoxelWorld {
    chunks: HashMap<ChunkCoord, ChunkData>,
    /// Bumped whenever a chunk OR any chunk touching its `34³` padded volume
    /// changes, so completed-but-stale mesh tasks get discarded.
    generations: HashMap<ChunkCoord, u64>,
    dirty_mesh_chunks: HashSet<ChunkCoord>,
    pub min_cy: i32,
    pub max_cy: i32,
    pub bedrock_id: VoxelId,
}

impl ClientVoxelWorld {
    pub fn new(min_cy: i32, max_cy: i32, bedrock_id: VoxelId) -> Self {
        Self {
            chunks: HashMap::new(),
            generations: HashMap::new(),
            dirty_mesh_chunks: HashSet::new(),
            min_cy,
            max_cy,
            bedrock_id,
        }
    }

    fn mark_chunk_dirty(&mut self, coord: ChunkCoord) {
        *self.generations.entry(coord).or_insert(0) += 1;
        self.dirty_mesh_chunks.insert(coord);
    }

    /// Inserts (or replaces) a chunk, marking every loaded chunk touching its
    /// `34³` padded volume — itself included — dirty.
    pub fn insert_chunk(&mut self, coord: ChunkCoord, data: ChunkData) {
        self.chunks.insert(coord, data);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let nbr = ChunkCoord(coord.0 + IVec3::new(dx, dy, dz));
                    if self.chunks.contains_key(&nbr) {
                        self.mark_chunk_dirty(nbr);
                    }
                }
            }
        }
    }

    pub fn remove_chunk(&mut self, coord: ChunkCoord) {
        self.chunks.remove(&coord);
        self.dirty_mesh_chunks.remove(&coord);
        self.generations.remove(&coord);
    }

    pub fn contains_chunk(&self, coord: ChunkCoord) -> bool {
        self.chunks.contains_key(&coord)
    }

    /// Number of loaded chunks (HUD readout and sandbox tests).
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Number of chunks queued for a (re)mesh (HUD readout).
    pub fn dirty_count(&self) -> usize {
        self.dirty_mesh_chunks.len()
    }

    /// Whether `coord` is currently queued for a remesh.
    pub fn is_chunk_dirty(&self, coord: ChunkCoord) -> bool {
        self.dirty_mesh_chunks.contains(&coord)
    }

    /// The `modified` tombstone flag of a loaded chunk, if present.
    pub fn chunk_is_modified(&self, coord: ChunkCoord) -> Option<bool> {
        self.chunks.get(&coord).map(|data| data.modified)
    }

    /// Current mesh generation of `coord` (`0` for never-dirtied chunks).
    pub fn generation(&self, coord: ChunkCoord) -> u64 {
        self.generations.get(&coord).copied().unwrap_or(0)
    }

    pub fn dirty_chunks_iter(&self) -> impl Iterator<Item = ChunkCoord> + '_ {
        self.dirty_mesh_chunks.iter().copied()
    }

    /// Removes `coord` from the dirty set once a snapshot has been taken.
    pub fn clear_dirty(&mut self, coord: ChunkCoord) {
        self.dirty_mesh_chunks.remove(&coord);
    }

    /// Re-queues a chunk whose completed mesh task turned out stale.
    pub fn requeue_dirty(&mut self, coord: ChunkCoord) {
        self.dirty_mesh_chunks.insert(coord);
    }

    pub fn get_voxel(&self, v: VoxelCoord) -> Option<VoxelId> {
        let (chunk, local) = voxel_to_chunk_and_local(v);
        Some(
            self.chunks
                .get(&chunk)?
                .voxels
                .get(local.0.x, local.0.y, local.0.z),
        )
    }

    /// `false` when the voxel is unloaded or outside `min_cy..max_cy`.
    pub fn is_voxel_targetable(&self, v: VoxelCoord, registry: &MaterialRegistry) -> bool {
        let (chunk, _) = voxel_to_chunk_and_local(v);
        if chunk.0.y < self.min_cy || chunk.0.y >= self.max_cy {
            return false;
        }
        match self.get_voxel(v) {
            Some(id) => registry.get(id).is_targetable(),
            None => false,
        }
    }

    /// Writes one voxel and propagates border dirt to the `3×3×3` corner
    /// neighborhood (up to `8` chunks) so `25 cm` AO never leaves seams.
    pub fn set_voxel(&mut self, v: VoxelCoord, id: VoxelId) -> bool {
        let (chunk, local) = voxel_to_chunk_and_local(v);
        if chunk.0.y < self.min_cy || chunk.0.y >= self.max_cy {
            return false;
        }
        let Some(data) = self.chunks.get_mut(&chunk) else {
            return false;
        };
        if !data.set_voxel(local.0.x, local.0.y, local.0.z, id) {
            return false;
        }
        let (lx, ly, lz) = (local.0.x, local.0.y, local.0.z);
        let ox_range = if lx == 0 {
            -1..=0
        } else if lx == CHUNK_SIZE - 1 {
            0..=1
        } else {
            0..=0
        };
        let oy_range = if ly == 0 {
            -1..=0
        } else if ly == CHUNK_SIZE - 1 {
            0..=1
        } else {
            0..=0
        };
        let oz_range = if lz == 0 {
            -1..=0
        } else if lz == CHUNK_SIZE - 1 {
            0..=1
        } else {
            0..=0
        };
        for ox in ox_range {
            for oy in oy_range.clone() {
                for oz in oz_range.clone() {
                    let nbr = ChunkCoord(chunk.0 + IVec3::new(ox, oy, oz));
                    if self.chunks.contains_key(&nbr) {
                        self.mark_chunk_dirty(nbr);
                    }
                }
            }
        }
        true
    }

    /// All `6` cardinal neighbors exist, treating `cy < min_cy` as loaded
    /// bedrock and `cy >= max_cy` as loaded sky.
    pub fn are_cardinal_neighbors_loaded(&self, coord: ChunkCoord) -> bool {
        CARDINAL_OFFSETS.iter().all(|&off| {
            let n = ChunkCoord(coord.0 + off);
            n.0.y < self.min_cy || n.0.y >= self.max_cy || self.chunks.contains_key(&n)
        })
    }

    /// True when the center is `Uniform(Opaque)` and every cardinal neighbor
    /// is either virtual bedrock or a loaded `Uniform(Opaque)` chunk.
    fn is_enclosed_uniform_opaque(&self, coord: ChunkCoord, registry: &MaterialRegistry) -> bool {
        for &off in &CARDINAL_OFFSETS {
            let n = ChunkCoord(coord.0 + off);
            if n.0.y < self.min_cy {
                continue; // Virtual bedrock is opaque.
            }
            if n.0.y >= self.max_cy {
                return false; // Sky is empty.
            }
            match self.chunks.get(&n) {
                Some(ChunkData {
                    voxels: ChunkVoxels::Uniform(nid),
                    ..
                }) if registry.get(*nid).opacity == Opacity::Opaque => {}
                _ => return false,
            }
        }
        true
    }

    pub fn prepare_mesh_snapshot(
        &self,
        coord: ChunkCoord,
        registry: &MaterialRegistry,
    ) -> MeshSnapshotResult {
        let Some(center) = self.chunks.get(&coord) else {
            // Missing center: no mesh, and any stale entities must go.
            return MeshSnapshotResult::SkipEmpty;
        };
        if !self.are_cardinal_neighbors_loaded(coord) {
            return MeshSnapshotResult::NotReady;
        }
        match &center.voxels {
            ChunkVoxels::Uniform(VoxelId::AIR) => return MeshSnapshotResult::SkipEmpty,
            ChunkVoxels::Uniform(id)
                if registry.get(*id).opacity == Opacity::Opaque
                    && self.is_enclosed_uniform_opaque(coord, registry) =>
            {
                // Fully enclosed uniform stone: zero `78 KB` allocation,
                // zero entities.
                return MeshSnapshotResult::SkipEmpty;
            }
            _ => {}
        }
        let mut padded = PaddedChunk::from_center_and_fill(&center.voxels, VoxelId::AIR);
        self.fill_padding(&mut padded, coord);
        MeshSnapshotResult::Ready {
            generation: self.generation(coord),
            padded,
        }
    }

    /// Copies the `26` neighbor border slices into the padded volume: below
    /// `min_cy` they become uniform bedrock; above `max_cy` (and for
    /// not-yet-loaded diagonals) they stay AIR until a remesh fixes them.
    fn fill_padding(&self, padded: &mut PaddedChunk, coord: ChunkCoord) {
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let nbr = ChunkCoord(coord.0 + IVec3::new(dx, dy, dz));
                    let bedrock = nbr.0.y < self.min_cy;
                    let voxels = if bedrock {
                        None
                    } else {
                        self.chunks.get(&nbr).map(|data| &data.voxels)
                    };
                    if voxels.is_none() && !bedrock {
                        continue;
                    }
                    let (sx, len_x, dst_x) = axis_span(dx);
                    let (sy, len_y, dst_y) = axis_span(dy);
                    let (sz, len_z, dst_z) = axis_span(dz);
                    for ix in 0..len_x {
                        for iy in 0..len_y {
                            for iz in 0..len_z {
                                let id = match voxels {
                                    Some(v) => {
                                        v.get(sx + ix as u32, sy + iy as u32, sz + iz as u32)
                                    }
                                    None => self.bedrock_id,
                                };
                                padded.set_padded(dst_x + ix, dst_y + iy, dst_z + iz, id);
                            }
                        }
                    }
                }
            }
        }
    }
}

impl Default for ClientVoxelWorld {
    fn default() -> Self {
        Self::new(DEFAULT_MIN_CY, DEFAULT_MAX_CY, VoxelId::AIR)
    }
}

#[derive(Debug)]
pub enum MeshSnapshotResult {
    /// Cardinal neighbors are still streaming in; retry next frame.
    NotReady,
    /// Nothing renderable; stale mesh entities must be despawned.
    SkipEmpty,
    Ready {
        generation: u64,
        padded: PaddedChunk,
    },
}

/// (source start, source len, padded destination start) for one axis offset:
/// `-1` maps the neighbor's last layer into the low border, `+1` its first
/// layer into the high border, `0` the full `32`-cell span.
fn axis_span(offset: i32) -> (u32, usize, usize) {
    match offset {
        -1 => (CHUNK_SIZE - 1, 1, 0),
        0 => (0, CHUNK_SIZE_USIZE, 1),
        _ => (0, 1, PADDED_SIZE - 1),
    }
}

/// Read-only collision adapter over `ClientVoxelWorld`: `cy < min_cy` is
/// solid bedrock, `cy >= max_cy` is open sky, unloaded chunks are solid.
pub struct ClientCollisionView<'a> {
    pub world: &'a ClientVoxelWorld,
    pub registry: &'a MaterialRegistry,
}

impl CollisionWorld for ClientCollisionView<'_> {
    fn is_chunk_loaded(&self, chunk: ChunkCoord) -> bool {
        if chunk.0.y < self.world.min_cy || chunk.0.y >= self.world.max_cy {
            true
        } else {
            self.world.contains_chunk(chunk)
        }
    }

    fn is_voxel_solid(&self, voxel: VoxelCoord) -> bool {
        let (chunk, local) = voxel_to_chunk_and_local(voxel);
        if chunk.0.y < self.world.min_cy {
            true
        } else if chunk.0.y >= self.world.max_cy {
            false
        } else {
            match self.world.chunks.get(&chunk) {
                None => true, // Unloaded chunks act as a solid wall.
                Some(data) => self
                    .registry
                    .get(data.voxels.get(local.0.x, local.0.y, local.0.z))
                    .is_solid(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::KubiClientCorePlugin;
    use kubi_core::collision::{
        player_feet_pos, step_character, COLLISION_SKIN, DEFAULT_GRAVITY, PLAYER_HALF_EXTENTS,
    };

    fn registry() -> MaterialRegistry {
        MaterialRegistry::load_default().expect("materials")
    }

    fn uniform(id: VoxelId) -> ChunkData {
        ChunkData::new_generated(ChunkVoxels::new_uniform(id))
    }

    #[test]
    fn border_edit_marks_corner_neighborhood_dirty() {
        let reg = registry();
        let stone = reg.id_by_name("stone").expect("stone");
        let mut world = ClientVoxelWorld::new(-2, 2, reg.id_by_name("bedrock").expect("bedrock"));

        // 2×2×2 block of chunks at cx, cy, cz ∈ {-1, 0}.
        for x in [-1, 0] {
            for y in [-1, 0] {
                for z in [-1, 0] {
                    world.insert_chunk(ChunkCoord(IVec3::new(x, y, z)), uniform(VoxelId::AIR));
                }
            }
        }
        world.dirty_mesh_chunks.clear();

        // Editing the shared corner voxel (0, 0, 0) dirties all 8 loaded chunks.
        let gen_before = world.generation(ChunkCoord(IVec3::ZERO));
        assert!(world.set_voxel(VoxelCoord(IVec3::ZERO), stone));
        assert_eq!(world.dirty_mesh_chunks.len(), 8);
        for x in [-1, 0] {
            for y in [-1, 0] {
                for z in [-1, 0] {
                    assert!(
                        world.dirty_mesh_chunks.contains(&ChunkCoord(IVec3::new(x, y, z))),
                        "chunk ({x}, {y}, {z}) missing from dirty set"
                    );
                }
            }
        }
        assert!(world.generation(ChunkCoord(IVec3::ZERO)) > gen_before);

        // An interior edit dirties exactly one chunk (itself).
        world.dirty_mesh_chunks.clear();
        assert!(world.set_voxel(VoxelCoord(IVec3::new(16, 16, 16)), stone));
        assert_eq!(world.dirty_mesh_chunks.len(), 1);
        assert!(world.dirty_mesh_chunks.contains(&ChunkCoord(IVec3::ZERO)));

        // Vertical out-of-bounds edits are rejected outright.
        assert!(!world.set_voxel(VoxelCoord(IVec3::new(0, 64, 0)), stone)); // cy == max_cy
        assert!(!world.set_voxel(VoxelCoord(IVec3::new(0, -65, 0)), stone)); // cy < min_cy
    }

    #[test]
    fn neighbor_readiness_gate() {
        let reg = registry();
        let stone = reg.id_by_name("stone").expect("stone");
        let bedrock = reg.id_by_name("bedrock").expect("bedrock");

        let mut world = ClientVoxelWorld::new(0, 4, bedrock);
        let center = ChunkCoord(IVec3::new(0, 1, 0));
        world.insert_chunk(center, uniform(stone));
        for &off in &CARDINAL_OFFSETS {
            if off == IVec3::new(0, -1, 0) {
                continue; // Deliberately missing 6th neighbor.
            }
            world.insert_chunk(ChunkCoord(center.0 + off), uniform(VoxelId::AIR));
        }
        assert!(matches!(
            world.prepare_mesh_snapshot(center, &reg),
            MeshSnapshotResult::NotReady
        ));

        // Completing the 6th cardinal neighbor unblocks the snapshot.
        world.insert_chunk(
            ChunkCoord(center.0 + IVec3::new(0, -1, 0)),
            uniform(VoxelId::AIR),
        );
        assert!(matches!(
            world.prepare_mesh_snapshot(center, &reg),
            MeshSnapshotResult::Ready { .. }
        ));

        // At cy == min_cy the virtual bedrock below satisfies the -Y gate, so
        // a chunk with only 5 map neighbors still snapshots as Ready.
        let mut world = ClientVoxelWorld::new(0, 4, bedrock);
        let floor = ChunkCoord(IVec3::ZERO);
        world.insert_chunk(floor, uniform(stone));
        world.insert_chunk(ChunkCoord(floor.0 + IVec3::new(1, 0, 0)), uniform(stone));
        for off in [
            IVec3::new(-1, 0, 0),
            IVec3::new(0, 1, 0),
            IVec3::new(0, 0, 1),
            IVec3::new(0, 0, -1),
        ] {
            world.insert_chunk(ChunkCoord(floor.0 + off), uniform(VoxelId::AIR));
        }
        assert_eq!(world.chunks.len(), 6);
        match world.prepare_mesh_snapshot(floor, &reg) {
            MeshSnapshotResult::Ready { padded, .. } => {
                // Virtual bedrock fills the whole py == 0 plane, corners too.
                for (px, pz) in [(0, 0), (17, 17), (33, 33)] {
                    assert_eq!(padded.get_padded(px, 0, pz), bedrock);
                }
                // AIR above, stone to the +X side, center copied 1:1.
                assert_eq!(padded.get_padded(17, 33, 17), VoxelId::AIR);
                assert_eq!(padded.get_padded(33, 17, 17), stone);
                assert_eq!(padded.get_padded(1, 1, 1), stone);
                assert_eq!(padded.get_padded(32, 32, 32), stone);
            }
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    #[test]
    fn enclosed_uniform_opaque_early_out() {
        let reg = registry();
        let stone = reg.id_by_name("stone").expect("stone");
        let mut world = ClientVoxelWorld::new(0, 4, reg.id_by_name("bedrock").expect("bedrock"));

        // A stone chunk fully enclosed by uniform stone neighbors never meshes.
        let center = ChunkCoord(IVec3::new(0, 1, 0));
        world.insert_chunk(center, uniform(stone));
        for &off in &CARDINAL_OFFSETS {
            world.insert_chunk(ChunkCoord(center.0 + off), uniform(stone));
        }
        assert!(matches!(
            world.prepare_mesh_snapshot(center, &reg),
            MeshSnapshotResult::SkipEmpty
        ));

        // A uniform-air chunk (mined to a tombstone) skips meshing as well.
        let air_center = ChunkCoord(IVec3::new(10, 1, 0));
        world.insert_chunk(air_center, uniform(VoxelId::AIR));
        for &off in &CARDINAL_OFFSETS {
            world.insert_chunk(ChunkCoord(air_center.0 + off), uniform(VoxelId::AIR));
        }
        assert!(matches!(
            world.prepare_mesh_snapshot(air_center, &reg),
            MeshSnapshotResult::SkipEmpty
        ));
    }

    #[test]
    fn core_plugin_boots_world_and_steps_collision() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, KubiClientCorePlugin));
        app.update();

        let stone = {
            let reg = app.world().resource::<SharedMaterialRegistry>();
            reg.0.id_by_name("stone").expect("stone material")
        };

        // One loaded chunk with a solid stone floor at local y = 0.
        {
            let mut world = app.world_mut().resource_mut::<ClientVoxelWorld>();
            let mut voxels = ChunkVoxels::new_uniform(VoxelId::AIR);
            for x in 0..CHUNK_SIZE {
                for z in 0..CHUNK_SIZE {
                    voxels.set(x, 0, z, stone);
                }
            }
            world.insert_chunk(ChunkCoord(IVec3::ZERO), ChunkData::new_generated(voxels));
        }

        // The player falls from just above the floor and lands grounded on it.
        let view = {
            let world = app.world().resource::<ClientVoxelWorld>();
            let reg = app.world().resource::<SharedMaterialRegistry>();
            ClientCollisionView {
                world,
                registry: &reg.0,
            }
        };
        let mut center = Vec3::new(1.0, 1.2, 1.0);
        let mut velocity = Vec3::ZERO;
        let mut landed = None;
        for _ in 0..120 {
            let state = step_character(
                &view,
                center,
                velocity,
                PLAYER_HALF_EXTENTS,
                DEFAULT_GRAVITY,
                1.0 / 60.0,
            );
            center = state.center;
            velocity = state.velocity;
            if state.grounded {
                landed = Some(state);
                break;
            }
        }
        let landed = landed.expect("lands on the floor within 2 s");
        assert!(!landed.frozen);
        assert_eq!(landed.velocity.y, 0.0);
        let feet = player_feet_pos(landed.center).y;
        assert!((feet - 0.25).abs() <= 2.0 * COLLISION_SKIN);

        // Far from any loaded chunk the center chunk is unloaded → frozen.
        let frozen = step_character(
            &view,
            Vec3::new(1000.0, 1.2, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            PLAYER_HALF_EXTENTS,
            DEFAULT_GRAVITY,
            1.0 / 60.0,
        );
        assert!(frozen.frozen);
        assert_eq!(frozen.center, Vec3::new(1000.0, 1.2, 1.0));
    }
}
