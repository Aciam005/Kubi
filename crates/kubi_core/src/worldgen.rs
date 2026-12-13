//! Deterministic `25 cm` noise terrain with cross-chunk-safe trees.

use std::fmt;

use bevy_math::IVec3;
use fastnoise_lite::{FastNoiseLite, FractalType, NoiseType};

use crate::chunk::{ChunkData, ChunkVoxels};
use crate::coords::{
    ChunkCoord, CHUNK_SIZE_I32, CHUNK_SIZE_USIZE, DEFAULT_MAX_CY, DEFAULT_MIN_CY, VOXEL_SIZE_METERS,
};
use crate::materials::{MaterialRegistry, VoxelId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldGenConfig {
    pub seed: i32,
    pub min_cy: i32,
    pub max_cy: i32,
    pub sea_level_vy: i32,
}

impl Default for WorldGenConfig {
    fn default() -> Self {
        Self {
            seed: 42,
            min_cy: DEFAULT_MIN_CY,
            max_cy: DEFAULT_MAX_CY,
            sea_level_vy: 160, // 40.0 m
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct WorldGenPalette {
    pub bedrock: VoxelId,
    pub stone: VoxelId,
    pub dirt: VoxelId,
    pub grass: VoxelId,
    pub sand: VoxelId,
    pub water: VoxelId,
    pub wood_trunk: VoxelId,
    pub leaves: VoxelId,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct MissingWorldGenMaterial(pub &'static str);

impl fmt::Display for MissingWorldGenMaterial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "worldgen requires a material named `{}`", self.0)
    }
}

impl std::error::Error for MissingWorldGenMaterial {}

impl WorldGenPalette {
    pub fn resolve(registry: &MaterialRegistry) -> Result<Self, MissingWorldGenMaterial> {
        let id =
            |name: &'static str| registry.id_by_name(name).ok_or(MissingWorldGenMaterial(name));
        Ok(Self {
            bedrock: id("bedrock")?,
            stone: id("stone")?,
            dirt: id("dirt")?,
            grass: id("grass")?,
            sand: id("sand")?,
            water: id("water")?,
            wood_trunk: id("wood_trunk")?,
            leaves: id("leaves")?,
        })
    }
}

/// One planned tree, derived purely from `(seed, cell_x, cell_z)`.
#[derive(Copy, Clone, Debug)]
struct TreePlan {
    trunk_vx: i32,
    trunk_vz: i32,
    trunk_height: i32, // 16..=22 voxels (4.0..5.5 m)
    surface: i32,      // surface_height_vy at the trunk column
}

/// Deterministic FNV-1a over the little-endian bytes of `(seed, cell_x, cell_z)`.
fn cell_hash(seed: i32, cell_x: i32, cell_z: i32) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in seed
        .to_le_bytes()
        .into_iter()
        .chain(cell_x.to_le_bytes())
        .chain(cell_z.to_le_bytes())
    {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Rounded canopy radii for layers `dy = -2..=3` above the trunk top. Canopy
/// tops out at `surface + 22 + 3 = surface + 25`, under the `+28` fast-path
/// bound, and never leaves its 16x16 cell (trunk offset 4..=11, radius <= 4).
const CANOPY_RADII: [i32; 6] = [3, 4, 4, 3, 2, 1];

/// All world-voxel stamps of one tree, trunk-first so the canopy's AIR-only
/// rule never overwrites the trunk.
fn tree_stamps(plan: &TreePlan, palette: &WorldGenPalette) -> Vec<(IVec3, VoxelId)> {
    let top = plan.surface + plan.trunk_height;
    let mut out = Vec::new();
    // 2x2 trunk from just above the surface up to the trunk top.
    for dy in 1..=plan.trunk_height {
        for dx in 0..2 {
            for dz in 0..2 {
                out.push((
                    IVec3::new(plan.trunk_vx + dx, plan.surface + dy, plan.trunk_vz + dz),
                    palette.wood_trunk,
                ));
            }
        }
    }
    for (layer, &r) in CANOPY_RADII.iter().enumerate() {
        let dy = layer as i32 - 2;
        for ox in -r..=r {
            for oz in -r..=r {
                if ox * ox + oz * oz <= r * r {
                    out.push((
                        IVec3::new(plan.trunk_vx + ox, top + dy, plan.trunk_vz + oz),
                        palette.leaves,
                    ));
                }
            }
        }
    }
    out
}

pub struct WorldGenerator {
    config: WorldGenConfig,
    palette: WorldGenPalette,
    continental: FastNoiseLite,
    detail: FastNoiseLite,
}

impl WorldGenerator {
    pub fn new(
        config: WorldGenConfig,
        registry: &MaterialRegistry,
    ) -> Result<Self, MissingWorldGenMaterial> {
        let palette = WorldGenPalette::resolve(registry)?;

        let mut continental = FastNoiseLite::with_seed(config.seed);
        continental.set_noise_type(Some(NoiseType::OpenSimplex2));
        continental.set_fractal_type(Some(FractalType::FBm));
        continental.set_fractal_octaves(Some(4));
        continental.set_frequency(Some(0.008));
        continental.set_fractal_lacunarity(Some(2.0));
        continental.set_fractal_gain(Some(0.5));

        let mut detail = FastNoiseLite::with_seed(config.seed.wrapping_add(1337));
        detail.set_noise_type(Some(NoiseType::OpenSimplex2));
        detail.set_fractal_type(Some(FractalType::FBm));
        detail.set_fractal_octaves(Some(2));
        detail.set_frequency(Some(0.032));

        Ok(Self {
            config,
            palette,
            continental,
            detail,
        })
    }

    /// Terrain surface height in voxel Y at world voxel column `(vx, vz)`.
    pub fn surface_height_vy(&self, vx: i32, vz: i32) -> i32 {
        // Sample strictly in world meters.
        let wx = vx as f32 * VOXEL_SIZE_METERS;
        let wz = vz as f32 * VOXEL_SIZE_METERS;
        let base = self.continental.get_noise_2d(wx, wz); // ~[-1, 1]
        let fine = self.detail.get_noise_2d(wx, wz); // ~[-1, 1]
        let meters = 44.0 + base * 16.0 + fine * 3.5; // ~[24.5 .. 63.5] m -> vy ~[98 .. 254]
        (meters / VOXEL_SIZE_METERS)
            .round()
            .clamp(12.0, 960.0) as i32
    }

    fn tree_at_cell(&self, cell_x: i32, cell_z: i32) -> Option<TreePlan> {
        let h = cell_hash(self.config.seed, cell_x, cell_z);
        if h % 100 >= 15 {
            return None;
        }
        let trunk_height = 16 + ((h >> 13) % 7) as i32; // 16..=22
        let trunk_vx = cell_x * 16 + 4 + ((h >> 20) % 8) as i32; // local offset 4..=11
        let trunk_vz = cell_z * 16 + 4 + ((h >> 26) % 8) as i32;
        let surface = self.surface_height_vy(trunk_vx, trunk_vz);
        // No trees underwater or on wet sand.
        if surface <= self.config.sea_level_vy + 6 {
            return None;
        }
        Some(TreePlan {
            trunk_vx,
            trunk_vz,
            trunk_height,
            surface,
        })
    }

    pub fn generate_chunk(&self, coord: ChunkCoord) -> ChunkData {
        let (cx, cy, cz) = (coord.0.x, coord.0.y, coord.0.z);
        if cy < self.config.min_cy {
            return ChunkData::new_generated(ChunkVoxels::new_uniform(self.palette.bedrock));
        }
        if cy >= self.config.max_cy {
            return ChunkData::new_generated(ChunkVoxels::new_uniform(VoxelId::AIR));
        }

        let chunk_min_vx = cx * CHUNK_SIZE_I32;
        let chunk_min_vz = cz * CHUNK_SIZE_I32;
        let chunk_min_vy = cy * CHUNK_SIZE_I32;
        let chunk_max_vy = chunk_min_vy + CHUNK_SIZE_I32 - 1;

        let mut heights = [0i32; (CHUNK_SIZE_I32 * CHUNK_SIZE_I32) as usize];
        let mut min_surface = i32::MAX;
        let mut max_surface = i32::MIN;
        for lx in 0..CHUNK_SIZE_I32 {
            for lz in 0..CHUNK_SIZE_I32 {
                let h = self.surface_height_vy(chunk_min_vx + lx, chunk_min_vz + lz);
                heights[(lx * CHUNK_SIZE_I32 + lz) as usize] = h;
                min_surface = min_surface.min(h);
                max_surface = max_surface.max(h);
            }
        }

        // Zero-heap fast paths.
        // Trees reach at most `surface + 28`, so air above that is truly empty.
        if chunk_min_vy > max_surface.max(self.config.sea_level_vy) + 28 {
            return ChunkData::new_generated(ChunkVoxels::new_uniform(VoxelId::AIR));
        }
        // `chunk_min_vy >= 4` keeps the vy < 4 bedrock strata out of range.
        if chunk_min_vy >= 4 && chunk_max_vy < min_surface - 12 {
            return ChunkData::new_generated(ChunkVoxels::new_uniform(self.palette.stone));
        }

        let mut voxels = ChunkVoxels::new_uniform(VoxelId::AIR);
        let beach_vy = self.config.sea_level_vy + 2;
        for lx in 0..CHUNK_SIZE_USIZE {
            for lz in 0..CHUNK_SIZE_USIZE {
                let surface = heights[lx * CHUNK_SIZE_USIZE + lz];
                let mut column = [VoxelId::AIR; CHUNK_SIZE_USIZE];
                for (ly, slot) in column.iter_mut().enumerate() {
                    let vy = chunk_min_vy + ly as i32;
                    *slot = if vy < 4 {
                        self.palette.bedrock
                    } else if vy < surface - 12 {
                        self.palette.stone
                    } else if vy < surface {
                        if surface <= beach_vy {
                            self.palette.sand
                        } else {
                            self.palette.dirt
                        }
                    } else if vy == surface {
                        if surface <= beach_vy {
                            self.palette.sand
                        } else {
                            self.palette.grass
                        }
                    } else if vy <= self.config.sea_level_vy {
                        self.palette.water
                    } else {
                        VoxelId::AIR
                    };
                }
                voxels.fill_y_column(lx as u32, lz as u32, &column);
            }
        }

        // Trees: each 16x16 cell (and every canopy inside it) sits fully
        // inside one 32-wide chunk, so scanning the cells overlapping this
        // chunk's xz extent finds every tree that can stamp into it.
        let chunk_max_vx = chunk_min_vx + CHUNK_SIZE_I32 - 1;
        let chunk_max_vz = chunk_min_vz + CHUNK_SIZE_I32 - 1;
        let cell_x_min = chunk_min_vx.div_euclid(16);
        let cell_x_max = chunk_max_vx.div_euclid(16);
        let cell_z_min = chunk_min_vz.div_euclid(16);
        let cell_z_max = chunk_max_vz.div_euclid(16);
        for cell_x in cell_x_min..=cell_x_max {
            for cell_z in cell_z_min..=cell_z_max {
                let Some(plan) = self.tree_at_cell(cell_x, cell_z) else {
                    continue;
                };
                for (v, id) in tree_stamps(&plan, &self.palette) {
                    let l = IVec3::new(
                        v.x - chunk_min_vx,
                        v.y - chunk_min_vy,
                        v.z - chunk_min_vz,
                    );
                    if (0..CHUNK_SIZE_I32).contains(&l.x)
                        && (0..CHUNK_SIZE_I32).contains(&l.y)
                        && (0..CHUNK_SIZE_I32).contains(&l.z)
                    {
                        let (lx, ly, lz) = (l.x as u32, l.y as u32, l.z as u32);
                        // Trees only replace AIR so trunks never carve terrain.
                        if voxels.get(lx, ly, lz) == VoxelId::AIR {
                            voxels.set(lx, ly, lz, id);
                        }
                    }
                }
            }
        }

        voxels.compact();
        ChunkData::new_generated(voxels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coords::{voxel_to_chunk_and_local, VoxelCoord};
    use std::collections::HashMap;

    fn make_gen() -> WorldGenerator {
        let registry = MaterialRegistry::load_default().expect("materials");
        WorldGenerator::new(WorldGenConfig::default(), &registry).expect("worldgen palette")
    }

    #[test]
    fn same_seed_generates_identical_chunks() {
        let worldgen = make_gen();
        for coord in [
            ChunkCoord(IVec3::new(0, 4, 0)),
            ChunkCoord(IVec3::new(-1, 5, 2)),
            ChunkCoord(IVec3::new(3, 3, -7)),
        ] {
            let a = worldgen.generate_chunk(coord);
            let b = make_gen().generate_chunk(coord);
            assert_eq!(a, b, "chunk {coord:?}");
        }

        // Different seeds produce different terrain.
        let registry = MaterialRegistry::load_default().unwrap();
        let other =
            WorldGenerator::new(WorldGenConfig { seed: 43, ..Default::default() }, &registry)
                .unwrap();
        let mut differs = false;
        for vx in 0..64 {
            if worldgen.surface_height_vy(vx, 0) != other.surface_height_vy(vx, 0) {
                differs = true;
                break;
            }
        }
        assert!(differs, "seed 43 should change some surface heights");
    }

    #[test]
    fn sky_underground_and_below_world_fast_paths() {
        let worldgen = make_gen();
        let sky = worldgen.generate_chunk(ChunkCoord(IVec3::new(0, 20, 0)));
        assert_eq!(sky.voxels, ChunkVoxels::Uniform(VoxelId::AIR));
        assert!(!sky.modified);

        // Surface >= 98 vy everywhere, so vy 32..63 at (0, 1, 0) is deep stone.
        let deep = worldgen.generate_chunk(ChunkCoord(IVec3::new(0, 1, 0)));
        assert_eq!(deep.voxels, ChunkVoxels::Uniform(worldgen.palette.stone));
        assert!(!deep.modified);

        let below = worldgen.generate_chunk(ChunkCoord(IVec3::new(0, -1, 0)));
        assert_eq!(below.voxels, ChunkVoxels::Uniform(worldgen.palette.bedrock));
    }

    #[test]
    fn surface_chunks_are_non_uniform() {
        let worldgen = make_gen();
        let any_surface = (0..=7).any(|cy| {
            !matches!(
                worldgen.generate_chunk(ChunkCoord(IVec3::new(0, cy, 0))).voxels,
                ChunkVoxels::Uniform(_)
            )
        });
        assert!(any_surface, "some chunk in cy 0..=7 must contain strata");
    }

    #[test]
    fn trees_stamp_identically_across_chunk_borders() {
        let worldgen = make_gen();
        // Find a tree whose stamps straddle a horizontal chunk-y border.
        let mut found: Option<(TreePlan, i32)> = None;
        'outer: for cy in 2..=9 {
            let border_vy = cy * CHUNK_SIZE_I32;
            for cell_x in -2..=4 {
                for cell_z in -16..=16 {
                    if let Some(plan) = worldgen.tree_at_cell(cell_x, cell_z) {
                        let span_top = plan.surface + plan.trunk_height + 3;
                        if plan.surface + 1 < border_vy && span_top >= border_vy {
                            found = Some((plan, border_vy));
                            break 'outer;
                        }
                    }
                }
            }
        }
        let Some((plan, _border_vy)) = found else {
            panic!("seed 42 must place a tree straddling some chunk-y border near the origin");
        };

        // First stamp per world voxel wins (trunk stamps precede canopy stamps).
        let mut expected: HashMap<IVec3, VoxelId> = HashMap::new();
        for (v, id) in tree_stamps(&plan, &worldgen.palette) {
            expected.entry(v).or_insert(id);
        }
        let mut chunk_cache: HashMap<ChunkCoord, ChunkVoxels> = HashMap::new();
        for (v, want) in expected {
            // Trees only stamp into AIR; skip positions covered by terrain or
            // water. The trunk column always passes (vy > surface > sea + 6).
            if v.y <= worldgen.surface_height_vy(v.x, v.z).max(worldgen.config.sea_level_vy) {
                continue;
            }
            let (chunk, local) = voxel_to_chunk_and_local(VoxelCoord(v));
            let voxels = chunk_cache
                .entry(chunk)
                .or_insert_with(|| worldgen.generate_chunk(chunk).voxels);
            assert_eq!(
                voxels.get(local.0.x, local.0.y, local.0.z),
                want,
                "tree voxel {v:?} in chunk {chunk:?}"
            );
        }
    }
}
