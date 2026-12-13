//! Pure-CPU `34³` 2-pass greedy mesher: face-culling truth table,
//! opaque-only `25 cm` corner AO with diagonal flipping, and merge-invariant
//! quad emission into `Opaque` + `Translucent` buffers.

use bevy_math::IVec3;

use crate::chunk::ChunkVoxels;
use crate::coords::{CHUNK_SIZE_I32, CHUNK_SIZE_USIZE, VOXEL_SIZE_METERS};
use crate::materials::{MaterialRegistry, Opacity, VoxelId};

pub const PADDED_SIZE: usize = 34;
pub const PADDED_VOLUME: usize = 34 * 34 * 34; // 39_304
pub const AO_SHADE: [f32; 4] = [0.45, 0.65, 0.82, 1.0];

/// X-major, Z-middle, Y-contiguous (`stride = 1`) padded linear index.
#[inline]
pub const fn padded_index(px: usize, py: usize, pz: usize) -> usize {
    debug_assert!(px < PADDED_SIZE && py < PADDED_SIZE && pz < PADDED_SIZE);
    (px * PADDED_SIZE + pz) * PADDED_SIZE + py
}

fn alloc_box_padded(fill: VoxelId) -> Box<[VoxelId; PADDED_VOLUME]> {
    // Heap-direct: `Box::new([fill; N])` would stage ~78 KB on the stack first.
    vec![fill; PADDED_VOLUME]
        .into_boxed_slice()
        .try_into()
        .expect("PADDED_VOLUME match")
}

/// A `32³` chunk plus a one-voxel border copied from its neighbors, so border
/// faces and `25 cm` corner AO mesh without any neighbor lookups.
#[derive(Clone, Debug)]
pub struct PaddedChunk {
    voxels: Box<[VoxelId; PADDED_VOLUME]>,
}

impl PaddedChunk {
    pub fn new_air() -> Self {
        Self {
            voxels: alloc_box_padded(VoxelId::AIR),
        }
    }

    #[inline]
    pub fn get_padded(&self, px: usize, py: usize, pz: usize) -> VoxelId {
        self.voxels[padded_index(px, py, pz)]
    }

    #[inline]
    pub fn set_padded(&mut self, px: usize, py: usize, pz: usize, id: VoxelId) {
        self.voxels[padded_index(px, py, pz)] = id;
    }

    /// Local coordinates `-1..=32`; `-1` and `32` are the neighbor border cells.
    #[inline]
    pub fn get_signed(&self, lx: i32, ly: i32, lz: i32) -> VoxelId {
        debug_assert!(
            (-1..=32).contains(&lx) && (-1..=32).contains(&ly) && (-1..=32).contains(&lz)
        );
        self.voxels[padded_index((lx + 1) as usize, (ly + 1) as usize, (lz + 1) as usize)]
    }

    /// Fills every border cell with `border` and copies `center` into `1..=32`.
    pub fn from_center_and_fill(center: &ChunkVoxels, border: VoxelId) -> Self {
        let mut out = Self {
            voxels: alloc_box_padded(border),
        };
        for lx in 0..CHUNK_SIZE_USIZE {
            for ly in 0..CHUNK_SIZE_USIZE {
                for lz in 0..CHUNK_SIZE_USIZE {
                    out.voxels[padded_index(lx + 1, ly + 1, lz + 1)] =
                        center.get(lx as u32, ly as u32, lz as u32);
                }
            }
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct PassBuffers {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub quad_count: usize,
}

impl PassBuffers {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.quad_count == 0
    }
}

#[derive(Clone, Debug, Default)]
pub struct MeshBuffers {
    pub opaque: PassBuffers,
    pub translucent: PassBuffers,
}

/// One of the 6 cube faces. `u × v == n` on every row, so quads pushed in
/// `(p0, p1, p2, p3)` order always wind CCW around the outward normal.
#[derive(Copy, Clone)]
struct FaceSpec {
    n: IVec3,
    u: IVec3,
    v: IVec3,
    /// The quad plane sits at `d + plane` along the normal axis.
    plane: i32,
}

const FACES: [FaceSpec; 6] = [
    FaceSpec { n: IVec3::new(1, 0, 0), u: IVec3::new(0, 1, 0), v: IVec3::new(0, 0, 1), plane: 1 }, // PosX
    FaceSpec { n: IVec3::new(-1, 0, 0), u: IVec3::new(0, 0, 1), v: IVec3::new(0, 1, 0), plane: 0 }, // NegX
    FaceSpec { n: IVec3::new(0, 1, 0), u: IVec3::new(0, 0, 1), v: IVec3::new(1, 0, 0), plane: 1 }, // PosY
    FaceSpec { n: IVec3::new(0, -1, 0), u: IVec3::new(1, 0, 0), v: IVec3::new(0, 0, 1), plane: 0 }, // NegY
    FaceSpec { n: IVec3::new(0, 0, 1), u: IVec3::new(1, 0, 0), v: IVec3::new(0, 1, 0), plane: 1 }, // PosZ
    FaceSpec { n: IVec3::new(0, 0, -1), u: IVec3::new(0, 1, 0), v: IVec3::new(1, 0, 0), plane: 0 }, // NegZ
];

/// Greedy merge key for one candidate face cell.
#[derive(Copy, Clone, PartialEq, Eq)]
struct SliceCell {
    id: VoxelId,
    packed_ao: u8,
    sky_light: u8, // fixed 15 in M1a; M3 swaps in ChunkSkyLight
}

#[inline]
fn ao_level(s1: bool, s2: bool, corner: bool) -> u8 {
    if s1 && s2 {
        0
    } else {
        3 - (s1 as u8 + s2 as u8 + corner as u8)
    }
}

/// Truth-table visibility plus opaque-only corner AO for voxel `p` on `face`.
fn visible_cell(
    padded: &PaddedChunk,
    registry: &MaterialRegistry,
    face: &FaceSpec,
    p: IVec3,
) -> Option<SliceCell> {
    let self_id = padded.get_signed(p.x, p.y, p.z);
    let self_opacity = registry.get(self_id).opacity;
    if self_opacity == Opacity::Empty {
        return None;
    }
    let air = p + face.n;
    let nbr_id = padded.get_signed(air.x, air.y, air.z);
    let nbr_opacity = registry.get(nbr_id).opacity;
    let visible = if self_opacity == Opacity::Opaque {
        // Opaque emits against Empty and Translucent alike.
        nbr_opacity != Opacity::Opaque
    } else {
        // Translucent never emits against Opaque (no Z-fighting) and against
        // another Translucent only from the lower-id side.
        nbr_opacity == Opacity::Empty
            || (nbr_opacity == Opacity::Translucent && self_id < nbr_id)
    };
    if !visible {
        return None;
    }

    // Only Opaque neighbors occlude; Translucent and Empty never darken.
    let is_occ = |offset: IVec3| -> bool {
        let q = air + offset;
        registry.get(padded.get_signed(q.x, q.y, q.z)).opacity == Opacity::Opaque
    };
    let (u, v) = (face.u, face.v);
    let ao0 = ao_level(is_occ(-u), is_occ(-v), is_occ(-u - v));
    let ao1 = ao_level(is_occ(u), is_occ(-v), is_occ(u - v));
    let ao2 = ao_level(is_occ(u), is_occ(v), is_occ(u + v));
    let ao3 = ao_level(is_occ(-u), is_occ(v), is_occ(-u + v));
    Some(SliceCell {
        id: self_id,
        packed_ao: ao0 | (ao1 << 2) | (ao2 << 4) | (ao3 << 6),
        sky_light: 15,
    })
}

/// Greedy 2D expansion over one face slice, pushing merged quads.
fn emit_slice(
    face: &FaceSpec,
    plane_base: IVec3,
    slice: &mut [Option<SliceCell>],
    registry: &MaterialRegistry,
    mesh: &mut MeshBuffers,
) {
    let n = face.n;
    for v0 in 0..CHUNK_SIZE_USIZE {
        for u0 in 0..CHUNK_SIZE_USIZE {
            let Some(cell) = slice[v0 * CHUNK_SIZE_USIZE + u0] else {
                continue;
            };
            let mut w = 1;
            while u0 + w < CHUNK_SIZE_USIZE
                && slice[v0 * CHUNK_SIZE_USIZE + u0 + w] == Some(cell)
            {
                w += 1;
            }
            let mut h = 1;
            'height: while v0 + h < CHUNK_SIZE_USIZE {
                for du in 0..w {
                    if slice[(v0 + h) * CHUNK_SIZE_USIZE + u0 + du] != Some(cell) {
                        break 'height;
                    }
                }
                h += 1;
            }
            for dv in 0..h {
                for du in 0..w {
                    slice[(v0 + dv) * CHUNK_SIZE_USIZE + u0 + du] = None;
                }
            }

            let mat = registry.get(cell.id);
            let pass = if mat.opacity == Opacity::Translucent {
                &mut mesh.translucent
            } else {
                &mut mesh.opaque
            };
            let base = (plane_base + face.u * u0 as i32 + face.v * v0 as i32).as_vec3()
                * VOXEL_SIZE_METERS;
            let du_m = (face.u * w as i32).as_vec3() * VOXEL_SIZE_METERS;
            let dv_m = (face.v * h as i32).as_vec3() * VOXEL_SIZE_METERS;
            let corners = [base, base + du_m, base + du_m + dv_m, base + dv_m];

            let ao = [
                cell.packed_ao & 3,
                (cell.packed_ao >> 2) & 3,
                (cell.packed_ao >> 4) & 3,
                (cell.packed_ao >> 6) & 3,
            ];
            let sky = cell.sky_light as f32 / 15.0;
            for (k, pos) in corners.into_iter().enumerate() {
                // AO shade scales rgb only; alpha never darkens.
                let light = AO_SHADE[ao[k] as usize] * sky;
                pass.positions.push(pos.to_array());
                pass.normals.push(n.as_vec3().to_array());
                pass.colors.push([
                    mat.albedo[0] * light,
                    mat.albedo[1] * light,
                    mat.albedo[2] * light,
                    mat.albedo[3],
                ]);
                pass.uvs.push([cell.id.0 as f32, 0.0]);
            }
            pass.quad_count += 1;
            let b = (pass.positions.len() - 4) as u32;
            if (ao[0] as u16 + ao[2] as u16) < (ao[1] as u16 + ao[3] as u16) {
                // Flipped diagonal keeps both triangles CCW under darker corners.
                pass.indices
                    .extend_from_slice(&[b + 1, b + 2, b + 3, b + 1, b + 3, b]);
            } else {
                pass.indices
                    .extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
            }
        }
    }
}

/// Meshes one padded chunk into opaque + translucent quad buffers.
pub fn mesh_chunk(padded: &PaddedChunk, registry: &MaterialRegistry) -> MeshBuffers {
    let mut mesh = MeshBuffers::default();
    let mut slice = vec![None; CHUNK_SIZE_USIZE * CHUNK_SIZE_USIZE];
    for face in &FACES {
        let n_abs = face.n.abs();
        for d in 0..CHUNK_SIZE_I32 {
            for v_coord in 0..CHUNK_SIZE_USIZE {
                for u_coord in 0..CHUNK_SIZE_USIZE {
                    // Voxel center: p = |n| * d + u * u_coord + v * v_coord.
                    let p = n_abs * d + face.u * u_coord as i32 + face.v * v_coord as i32;
                    slice[v_coord * CHUNK_SIZE_USIZE + u_coord] =
                        visible_cell(padded, registry, face, p);
                }
            }
            let plane_base = n_abs * (d + face.plane);
            emit_slice(face, plane_base, &mut slice, registry, &mut mesh);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coords::{voxel_to_chunk_and_local, ChunkCoord, VoxelCoord};
    use crate::worldgen::{WorldGenConfig, WorldGenerator};
    use bevy_math::Vec3;
    use std::collections::HashMap;

    const CARDINALS: [IVec3; 6] = [
        IVec3::new(1, 0, 0),
        IVec3::new(-1, 0, 0),
        IVec3::new(0, 1, 0),
        IVec3::new(0, -1, 0),
        IVec3::new(0, 0, 1),
        IVec3::new(0, 0, -1),
    ];

    fn registry() -> MaterialRegistry {
        MaterialRegistry::load_default().expect("materials")
    }

    fn triangle_area(pass: &PassBuffers, t: &[u32]) -> f32 {
        let p0 = Vec3::from_array(pass.positions[t[0] as usize]);
        let p1 = Vec3::from_array(pass.positions[t[1] as usize]);
        let p2 = Vec3::from_array(pass.positions[t[2] as usize]);
        0.5 * (p1 - p0).cross(p2 - p0).length()
    }

    fn pass_area(pass: &PassBuffers) -> f32 {
        pass.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| triangle_area(pass, t))
            .sum()
    }

    fn quad_positions(pass: &PassBuffers, q: usize) -> [Vec3; 4] {
        let b = q * 4;
        core::array::from_fn(|k| Vec3::from_array(pass.positions[b + k]))
    }

    fn quad_is_on_plane(verts: &[Vec3; 4], axis: usize, value: f32) -> bool {
        verts.iter().all(|p| (p[axis] - value).abs() < 1e-6)
    }

    fn quad_area(verts: &[Vec3; 4]) -> f32 {
        (verts[1] - verts[0]).length() * (verts[3] - verts[0]).length()
    }

    /// Naive truth-table face count, then area conservation, outward CCW
    /// winding on every triangle, and exact buffer lengths.
    fn assert_mesher_invariants(
        padded: &PaddedChunk,
        registry: &MaterialRegistry,
    ) -> MeshBuffers {
        let mesh = mesh_chunk(padded, registry);

        let mut expected_opaque = 0usize;
        let mut expected_translucent = 0usize;
        for x in 0..CHUNK_SIZE_I32 {
            for y in 0..CHUNK_SIZE_I32 {
                for z in 0..CHUNK_SIZE_I32 {
                    let p = IVec3::new(x, y, z);
                    let self_id = padded.get_signed(x, y, z);
                    let self_opacity = registry.get(self_id).opacity;
                    if self_opacity == Opacity::Empty {
                        continue;
                    }
                    for n in CARDINALS {
                        let nbr = p + n;
                        let nbr_id = padded.get_signed(nbr.x, nbr.y, nbr.z);
                        let nbr_opacity = registry.get(nbr_id).opacity;
                        let emits = if self_opacity == Opacity::Opaque {
                            nbr_opacity != Opacity::Opaque
                        } else {
                            nbr_opacity == Opacity::Empty
                                || (nbr_opacity == Opacity::Translucent && self_id < nbr_id)
                        };
                        if emits {
                            if self_opacity == Opacity::Opaque {
                                expected_opaque += 1;
                            } else {
                                expected_translucent += 1;
                            }
                        }
                    }
                }
            }
        }

        let cell_area = VOXEL_SIZE_METERS * VOXEL_SIZE_METERS;
        let opaque_area = pass_area(&mesh.opaque);
        assert!(
            (opaque_area - expected_opaque as f32 * cell_area).abs() < 1e-4,
            "opaque area {opaque_area} != {} from {expected_opaque} naive faces",
            expected_opaque as f32 * cell_area
        );
        let translucent_area = pass_area(&mesh.translucent);
        assert!(
            (translucent_area - expected_translucent as f32 * cell_area).abs() < 1e-4,
            "translucent area {translucent_area} != {} from {expected_translucent} naive faces",
            expected_translucent as f32 * cell_area
        );

        for pass in [&mesh.opaque, &mesh.translucent] {
            assert_eq!(pass.positions.len(), pass.quad_count * 4);
            assert_eq!(pass.normals.len(), pass.quad_count * 4);
            assert_eq!(pass.colors.len(), pass.quad_count * 4);
            assert_eq!(pass.uvs.len(), pass.quad_count * 4);
            assert_eq!(pass.indices.len(), pass.quad_count * 6);
            for t in pass.indices.as_chunks::<3>().0 {
                let p0 = Vec3::from_array(pass.positions[t[0] as usize]);
                let p1 = Vec3::from_array(pass.positions[t[1] as usize]);
                let p2 = Vec3::from_array(pass.positions[t[2] as usize]);
                let n = Vec3::from_array(pass.normals[t[0] as usize]);
                assert!(
                    (p1 - p0).cross(p2 - p0).dot(n) > 0.0,
                    "triangle {t:?} winds against its normal"
                );
            }
        }
        mesh
    }

    #[test]
    fn single_opaque_voxel_emits_six_quads() {
        let reg = registry();
        let stone = reg.id_by_name("stone").unwrap();
        let mut center = ChunkVoxels::new_uniform(VoxelId::AIR);
        center.set(16, 16, 16, stone);
        let padded = PaddedChunk::from_center_and_fill(&center, VoxelId::AIR);

        let mesh = assert_mesher_invariants(&padded, &reg);
        assert_eq!(mesh.opaque.quad_count, 6);
        assert!(mesh.translucent.is_empty());
    }

    #[test]
    fn flat_floor_top_merges_into_one_quad() {
        let reg = registry();
        let stone = reg.id_by_name("stone").unwrap();
        let mut center = ChunkVoxels::new_uniform(VoxelId::AIR);
        for x in 0..32u32 {
            for z in 0..32u32 {
                center.set(x, 0, z, stone);
            }
        }
        let mut padded = PaddedChunk::from_center_and_fill(&center, VoxelId::AIR);
        // AIR borders except -Y stone, which culls the floor's underside.
        for px in 0..PADDED_SIZE {
            for pz in 0..PADDED_SIZE {
                padded.set_padded(px, 0, pz, stone);
            }
        }

        let mesh = assert_mesher_invariants(&padded, &reg);
        let tops: Vec<[Vec3; 4]> = (0..mesh.opaque.quad_count)
            .map(|q| quad_positions(&mesh.opaque, q))
            .filter(|v| quad_is_on_plane(v, 1, VOXEL_SIZE_METERS))
            .collect();
        assert_eq!(tops.len(), 1, "the 1024-cell +Y face must merge into 1 quad");
        let span = |verts: &[Vec3; 4], axis: usize| {
            let values: Vec<f32> = verts.iter().map(|p| p[axis]).collect();
            (
                values.iter().cloned().fold(f32::INFINITY, f32::min),
                values.iter().cloned().fold(f32::NEG_INFINITY, f32::max),
            )
        };
        let (x_min, x_max) = span(&tops[0], 0);
        let (z_min, z_max) = span(&tops[0], 2);
        assert!((x_min - 0.0).abs() < 1e-6 && (x_max - 8.0).abs() < 1e-6);
        assert!((z_min - 0.0).abs() < 1e-6 && (z_max - 8.0).abs() < 1e-6);
    }

    #[test]
    fn checkerboard_exact_area_and_outward_normals() {
        let reg = registry();
        let stone = reg.id_by_name("stone").unwrap();
        let mut center = ChunkVoxels::new_uniform(VoxelId::AIR);
        for x in 0..32u32 {
            for y in 0..32u32 {
                for z in 0..32u32 {
                    if (x + y + z) % 2 == 0 {
                        center.set(x, y, z, stone);
                    }
                }
            }
        }
        let padded = PaddedChunk::from_center_and_fill(&center, VoxelId::AIR);

        let mesh = assert_mesher_invariants(&padded, &reg);
        // No two occupied cells are ever face-adjacent: zero merging happens.
        assert_eq!(mesh.opaque.quad_count, 16_384 * 6);
        assert!(mesh.translucent.is_empty());
    }

    #[test]
    fn ao_diagonal_flip_corner() {
        let reg = registry();
        let stone = reg.id_by_name("stone").unwrap();
        let mut center = ChunkVoxels::new_uniform(VoxelId::AIR);
        for x in 0..32u32 {
            for z in 0..32u32 {
                center.set(x, 0, z, stone);
            }
        }
        // Diagonal occluders darken corners 0 and 2 of voxel (16,0,16)'s +Y
        // face: ao = [2,3,2,3], so ao0+ao2 < ao1+ao3 flips the diagonal.
        center.set(15, 1, 15, stone);
        center.set(17, 1, 17, stone);
        let mut padded = PaddedChunk::from_center_and_fill(&center, VoxelId::AIR);
        for px in 0..PADDED_SIZE {
            for pz in 0..PADDED_SIZE {
                padded.set_padded(px, 0, pz, stone);
            }
        }

        let mesh = assert_mesher_invariants(&padded, &reg);
        // base_v is always a multiple of 4; flipped quads start at base_v + 1.
        let any_flip = mesh
            .opaque
            .indices
            .as_chunks::<6>()
            .0
            .iter()
            .any(|t| t[0] % 4 == 1);
        assert!(any_flip, "expected at least one flipped-diagonal quad");
    }

    #[test]
    fn water_stone_wall_has_zero_zfight() {
        let reg = registry();
        let stone = reg.id_by_name("stone").unwrap();
        let water = reg.id_by_name("water").unwrap();
        let mut center = ChunkVoxels::new_uniform(VoxelId::AIR);
        for y in 0..16u32 {
            for z in 0..32u32 {
                for x in 0..16u32 {
                    center.set(x, y, z, stone);
                }
                for x in 16..32u32 {
                    center.set(x, y, z, water);
                }
            }
        }
        let padded = PaddedChunk::from_center_and_fill(&center, VoxelId::AIR);

        let mesh = assert_mesher_invariants(&padded, &reg);
        // The stone-water wall sits at x = 16 voxels = 4.0 m. Translucent
        // must emit nothing there (water never faces opaque stone).
        for q in 0..mesh.translucent.quad_count {
            let verts = quad_positions(&mesh.translucent, q);
            assert!(
                !quad_is_on_plane(&verts, 0, 4.0),
                "translucent quad {q} on the stone-water wall would Z-fight"
            );
        }
        // Stone still faces the water: 16 y-cells x 32 z-cells x 0.0625 m^2.
        let wall_area: f32 = (0..mesh.opaque.quad_count)
            .map(|q| quad_positions(&mesh.opaque, q))
            .filter(|v| quad_is_on_plane(v, 0, 4.0))
            .map(|v| quad_area(&v))
            .sum();
        assert!(
            (wall_area - 512.0 * VOXEL_SIZE_METERS * VOXEL_SIZE_METERS).abs() < 1e-4,
            "stone->water wall area {wall_area}"
        );
    }

    #[test]
    fn water_glass_boundary_is_single_sided() {
        let reg = registry();
        let stone = reg.id_by_name("stone").unwrap();
        let water = reg.id_by_name("water").unwrap();
        let mut center = ChunkVoxels::new_uniform(VoxelId::AIR);
        for y in 0..32u32 {
            for z in 0..32u32 {
                for x in 0..16u32 {
                    center.set(x, y, z, water);
                }
                for x in 16..32u32 {
                    center.set(x, y, z, reg.id_by_name("glass").unwrap());
                }
            }
        }
        // Solid stone borders cull every face except the water->glass wall.
        let padded = PaddedChunk::from_center_and_fill(&center, stone);

        let mesh = assert_mesher_invariants(&padded, &reg);
        assert!(mesh.opaque.is_empty());
        // Exactly one boundary layer: 32x32 cells x 0.0625 m^2 = 64 m^2, all
        // of it water (id 10) facing glass (id 11); glass never answers back.
        assert!((pass_area(&mesh.translucent) - 1024.0 * VOXEL_SIZE_METERS * VOXEL_SIZE_METERS).abs() < 1e-4);
        for q in 0..mesh.translucent.quad_count {
            let verts = quad_positions(&mesh.translucent, q);
            assert!(
                quad_is_on_plane(&verts, 0, 4.0),
                "translucent quad {q} off the water-glass wall"
            );
            assert_eq!(mesh.translucent.uvs[q * 4][0], water.0 as f32);
        }
    }

    #[test]
    fn ao_is_cast_by_opaque_only() {
        let reg = registry();
        let stone = reg.id_by_name("stone").unwrap();
        let water = reg.id_by_name("water").unwrap();
        let albedo_r = reg.get(stone).albedo[0];

        let floor_top_shades = |occluder: VoxelId| -> Vec<f32> {
            let mut center = ChunkVoxels::new_uniform(VoxelId::AIR);
            for x in 0..32u32 {
                for z in 0..32u32 {
                    center.set(x, 10, z, stone);
                }
            }
            center.set(15, 11, 15, occluder);
            let padded = PaddedChunk::from_center_and_fill(&center, VoxelId::AIR);
            let mesh = assert_mesher_invariants(&padded, &reg);
            let plane_y = 11.0 * VOXEL_SIZE_METERS;
            let mut shades = Vec::new();
            for q in 0..mesh.opaque.quad_count {
                let verts = quad_positions(&mesh.opaque, q);
                if quad_is_on_plane(&verts, 1, plane_y)
                    && mesh.opaque.normals[q * 4] == [0.0, 1.0, 0.0]
                {
                    for k in 0..4 {
                        shades.push(mesh.opaque.colors[q * 4 + k][0] / albedo_r);
                    }
                }
            }
            shades
        };

        // Water above never darkens the floor: every corner stays AO == 3.
        for shade in floor_top_shades(water) {
            assert!((shade - 1.0).abs() < 1e-5, "water darkened the floor: {shade}");
        }

        // Stone above darkens its floor corners down to AO == 2 (0.82 shade).
        let shades = floor_top_shades(stone);
        assert!(!shades.is_empty(), "floor top faces must exist");
        let min = shades.iter().cloned().fold(f32::INFINITY, f32::min);
        assert!((min - AO_SHADE[2]).abs() < 1e-5, "stone corner shade {min}");
        assert!(shades.iter().all(|s| *s <= 1.0 + 1e-5));
    }

    /// Fills the full `34³` padding from generated neighbor chunks, corners
    /// included, since AO corner sampling reads the diagonal border cells too.
    fn padded_from_world(worldgen: &WorldGenerator, center: ChunkCoord) -> PaddedChunk {
        let mut chunks: HashMap<ChunkCoord, ChunkVoxels> = HashMap::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let c = ChunkCoord(center.0 + IVec3::new(dx, dy, dz));
                    chunks.insert(c, worldgen.generate_chunk(c).voxels);
                }
            }
        }
        let mut padded = PaddedChunk::new_air();
        for px in 0..PADDED_SIZE {
            for py in 0..PADDED_SIZE {
                for pz in 0..PADDED_SIZE {
                    let v = IVec3::new(
                        center.0.x * CHUNK_SIZE_I32 + px as i32 - 1,
                        center.0.y * CHUNK_SIZE_I32 + py as i32 - 1,
                        center.0.z * CHUNK_SIZE_I32 + pz as i32 - 1,
                    );
                    let (chunk, local) = voxel_to_chunk_and_local(VoxelCoord(v));
                    let voxels = &chunks[&chunk];
                    padded.set_padded(px, py, pz, voxels.get(local.0.x, local.0.y, local.0.z));
                }
            }
        }
        padded
    }

    #[test]
    fn worldgen_surface_chunk_passes_invariants() {
        let reg = registry();
        let worldgen =
            WorldGenerator::new(WorldGenConfig::default(), &reg).expect("worldgen palette");
        let water = reg.id_by_name("water").unwrap();

        // cy=5 covers vy 160..191. A shoreline chunk mixes water at local y=0
        // (surface < 160) with terrain poking into the band (dirt/sand/stone/
        // grass at local y=0 where surface > 160), so both passes get meshed.
        let mut found = None;
        'search: for cx in -16..=16 {
            for cz in -16..=16 {
                let coord = ChunkCoord(IVec3::new(cx, 5, cz));
                let data = worldgen.generate_chunk(coord);
                if matches!(data.voxels, ChunkVoxels::Uniform(_)) {
                    continue;
                }
                let terrain_ids: [Option<VoxelId>; 4] = [
                    reg.id_by_name("stone"),
                    reg.id_by_name("dirt"),
                    reg.id_by_name("grass"),
                    reg.id_by_name("sand"),
                ];
                let mut has_water = false;
                let mut has_terrain = false;
                for x in 0..32u32 {
                    for z in 0..32u32 {
                        let id = data.voxels.get(x, 0, z);
                        if id == water {
                            has_water = true;
                        } else if terrain_ids.contains(&Some(id)) {
                            has_terrain = true;
                        }
                    }
                }
                if has_water && has_terrain {
                    found = Some(coord);
                    break 'search;
                }
            }
        }
        let coord =
            found.expect("seed 42 must place a shoreline (water + terrain) chunk near the origin");

        let padded = padded_from_world(&worldgen, coord);
        let mesh = assert_mesher_invariants(&padded, &reg);
        assert!(!mesh.opaque.is_empty());
        assert!(
            !mesh.translucent.is_empty(),
            "water surfaces must emit translucent geometry"
        );
    }
}
