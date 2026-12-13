//! `25 cm` voxel grid coordinate conversions and Y-contiguous chunk indexing.

use bevy_math::{IVec3, UVec3, Vec3};
use serde::{Deserialize, Serialize};

pub const VOXEL_SIZE_METERS: f32 = 0.25;
pub const VOXELS_PER_METER: f32 = 4.0;
pub const CHUNK_SIZE: u32 = 32;
pub const CHUNK_SIZE_I32: i32 = 32;
pub const CHUNK_SIZE_USIZE: usize = 32;
pub const CHUNK_VOLUME: usize = 32_768;
pub const CHUNK_SIZE_METERS: f32 = 8.0;
pub const DEFAULT_MIN_CY: i32 = 0;
pub const DEFAULT_MAX_CY: i32 = 32;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VoxelCoord(pub IVec3);

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChunkCoord(pub IVec3);

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LocalVoxelCoord(pub UVec3);

#[inline]
pub fn world_pos_to_voxel(pos: Vec3) -> VoxelCoord {
    VoxelCoord((pos / VOXEL_SIZE_METERS).floor().as_ivec3())
}

#[inline]
pub fn voxel_to_world_min(v: VoxelCoord) -> Vec3 {
    v.0.as_vec3() * VOXEL_SIZE_METERS
}

#[inline]
pub fn voxel_to_world_center(v: VoxelCoord) -> Vec3 {
    (v.0.as_vec3() + Vec3::splat(0.5)) * VOXEL_SIZE_METERS
}

#[inline]
pub fn chunk_to_world_origin(c: ChunkCoord) -> Vec3 {
    c.0.as_vec3() * CHUNK_SIZE_METERS
}

#[inline]
pub fn voxel_to_chunk_and_local(v: VoxelCoord) -> (ChunkCoord, LocalVoxelCoord) {
    let chunk = IVec3::new(
        v.0.x.div_euclid(CHUNK_SIZE_I32),
        v.0.y.div_euclid(CHUNK_SIZE_I32),
        v.0.z.div_euclid(CHUNK_SIZE_I32),
    );
    let local = UVec3::new(
        v.0.x.rem_euclid(CHUNK_SIZE_I32) as u32,
        v.0.y.rem_euclid(CHUNK_SIZE_I32) as u32,
        v.0.z.rem_euclid(CHUNK_SIZE_I32) as u32,
    );
    (ChunkCoord(chunk), LocalVoxelCoord(local))
}

#[inline]
pub fn chunk_and_local_to_voxel(c: ChunkCoord, l: LocalVoxelCoord) -> VoxelCoord {
    debug_assert!(l.0.x < CHUNK_SIZE && l.0.y < CHUNK_SIZE && l.0.z < CHUNK_SIZE);
    VoxelCoord(c.0 * CHUNK_SIZE_I32 + l.0.as_ivec3())
}

/// X-major, Z-middle, Y-contiguous (`stride = 1`) linear chunk index.
#[inline]
pub const fn local_index(x: u32, y: u32, z: u32) -> usize {
    debug_assert!(x < CHUNK_SIZE && y < CHUNK_SIZE && z < CHUNK_SIZE);
    ((x << 10) | (z << 5) | y) as usize
}

#[inline]
pub const fn index_to_local(idx: usize) -> LocalVoxelCoord {
    debug_assert!(idx < CHUNK_VOLUME);
    let x = ((idx >> 10) & 31) as u32;
    let z = ((idx >> 5) & 31) as u32;
    let y = (idx & 31) as u32;
    LocalVoxelCoord(UVec3::new(x, y, z))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_math::{IVec3, UVec3, Vec3};

    #[test]
    fn world_pos_to_voxel_boundaries_per_axis() {
        let cases: [(f32, i32); 6] = [
            (0.0, 0),
            (0.2499, 0),
            (0.25, 1),
            (-0.0001, -1),
            (-0.25, -1),
            (-0.2501, -2),
        ];
        for axis in 0..3 {
            for (input, expected) in cases {
                let mut pos = Vec3::ZERO;
                pos[axis] = input;
                let v = world_pos_to_voxel(pos).0;
                assert_eq!(
                    [v.x, v.y, v.z][axis],
                    expected,
                    "axis {axis} at input {input}"
                );
            }
        }
    }

    #[test]
    fn chunk_local_round_trip_all_boundaries() {
        let values = [-65, -64, -33, -32, -31, -1, 0, 1, 31, 32, 33, 63, 64];
        for x in values {
            for y in values {
                for z in values {
                    let v = VoxelCoord(IVec3::new(x, y, z));
                    let (c, l) = voxel_to_chunk_and_local(v);
                    assert_eq!(chunk_and_local_to_voxel(c, l), v, "at ({x},{y},{z})");
                }
            }
        }
        // Plan-mandated negative-floor anchors.
        let (c, l) = voxel_to_chunk_and_local(VoxelCoord(IVec3::new(-1, 0, 0)));
        assert_eq!(c, ChunkCoord(IVec3::new(-1, 0, 0)));
        assert_eq!(l, LocalVoxelCoord(UVec3::new(31, 0, 0)));

        let (c, l) = voxel_to_chunk_and_local(VoxelCoord(IVec3::new(-33, 0, 0)));
        assert_eq!(c, ChunkCoord(IVec3::new(-2, 0, 0)));
        assert_eq!(l, LocalVoxelCoord(UVec3::new(31, 0, 0)));
    }

    #[test]
    fn local_index_bijection_and_y_contiguity() {
        for idx in 0..CHUNK_VOLUME {
            let l = index_to_local(idx).0;
            assert_eq!(local_index(l.x, l.y, l.z), idx);
        }
        for x in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                for y in 0..CHUNK_SIZE {
                    let l = index_to_local(local_index(x, y, z)).0;
                    assert_eq!((l.x, l.y, l.z), (x, y, z));
                }
            }
        }
        // Y-contiguous: consecutive y layers are adjacent linear indices.
        for x in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                for y in 0..CHUNK_SIZE - 1 {
                    assert_eq!(local_index(x, y + 1, z), local_index(x, y, z) + 1);
                }
            }
        }
    }
}
