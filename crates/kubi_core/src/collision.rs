//! Canonical player dimensions and the deterministic 3-phase swept-AABB
//! voxel-grid character controller (vertical → earliest-TOI horizontal → auto step-up).

use bevy_math::{IVec3, Vec3};

use crate::coords::{
    voxel_to_chunk_and_local, voxel_to_world_min, world_pos_to_voxel, ChunkCoord, VoxelCoord,
    VOXEL_SIZE_METERS,
};

/// Half extents of the canonical player AABB (`0.70 m × 1.80 m × 0.70 m` box).
pub const PLAYER_HALF_EXTENTS: Vec3 = Vec3::new(0.35, 0.90, 0.35);
/// Eye height above the player's feet (`1.62 m`).
pub const PLAYER_EYE_HEIGHT: f32 = 1.62;
/// Maximum auto-step height (`0.52 m` — climbs `2`-voxel / `0.50 m` stairs).
pub const STEP_HEIGHT: f32 = 0.52;
/// Maximum block editing reach in meters.
pub const EDIT_REACH_METERS: f32 = 5.0;
/// Default gravity in `m/s²`.
pub const DEFAULT_GRAVITY: f32 = 24.0;
/// Inset keeping swept AABBs off voxel faces so flush contact never double-hits.
pub const COLLISION_SKIN: f32 = 1e-4;

#[inline]
pub fn player_feet_pos(center: Vec3) -> Vec3 {
    Vec3::new(center.x, center.y - PLAYER_HALF_EXTENTS.y, center.z)
}

#[inline]
pub fn player_center_from_feet(feet: Vec3) -> Vec3 {
    Vec3::new(feet.x, feet.y + PLAYER_HALF_EXTENTS.y, feet.z)
}

#[inline]
pub fn player_eye_pos(center: Vec3) -> Vec3 {
    Vec3::new(
        center.x,
        center.y - PLAYER_HALF_EXTENTS.y + PLAYER_EYE_HEIGHT,
        center.z,
    )
}

/// True when the player AABB (inset by `COLLISION_SKIN`) overlaps a voxel's cell.
pub fn player_overlaps_voxel(center: Vec3, half_extents: Vec3, voxel: VoxelCoord) -> bool {
    let p_min = center - half_extents + Vec3::splat(COLLISION_SKIN);
    let p_max = center + half_extents - Vec3::splat(COLLISION_SKIN);
    let v_min = voxel_to_world_min(voxel);
    let v_max = v_min + Vec3::splat(VOXEL_SIZE_METERS);
    p_min.x < v_max.x
        && p_max.x > v_min.x
        && p_min.y < v_max.y
        && p_max.y > v_min.y
        && p_min.z < v_max.z
        && p_max.z > v_min.z
}

/// Read-only collision query surface over some voxel world.
pub trait CollisionWorld {
    fn is_chunk_loaded(&self, chunk: ChunkCoord) -> bool;
    fn is_voxel_solid(&self, voxel: VoxelCoord) -> bool;
}

/// Result of one `step_character` tick.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CharacterState {
    pub center: Vec3,
    pub velocity: Vec3,
    pub grounded: bool,
    /// True when the center's chunk is unloaded: velocity and gravity are frozen.
    pub frozen: bool,
}

/// Maps a sweep-axis position `v` plus transverse columns `(v1, v2)` back to `(x, y, z)`.
#[inline]
fn axis_voxel(axis: usize, v: i32, v1: i32, v2: i32) -> IVec3 {
    match axis {
        0 => IVec3::new(v, v1, v2),
        1 => IVec3::new(v1, v, v2),
        _ => IVec3::new(v1, v2, v),
    }
}

/// Sweeps the AABB along one `axis` by `delta` meters, stopping with a skin
/// inset at the first solid voxel wall. Returns `(new_axis_center, hit, time_of_impact)`.
fn sweep_axis(
    world: &impl CollisionWorld,
    center: Vec3,
    half: Vec3,
    axis: usize,
    delta: f32,
) -> (f32, bool, f32) {
    if delta.abs() < 1e-9 {
        return (center[axis], false, 1.0);
    }
    let (a1, a2) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let min1 = ((center[a1] - half[a1] + COLLISION_SKIN) / VOXEL_SIZE_METERS).floor() as i32;
    let max1 = ((center[a1] + half[a1] - COLLISION_SKIN) / VOXEL_SIZE_METERS).floor() as i32;
    let min2 = ((center[a2] - half[a2] + COLLISION_SKIN) / VOXEL_SIZE_METERS).floor() as i32;
    let max2 = ((center[a2] + half[a2] - COLLISION_SKIN) / VOXEL_SIZE_METERS).floor() as i32;

    let blocked = |v: i32| {
        for v1 in min1..=max1 {
            for v2 in min2..=max2 {
                if world.is_voxel_solid(VoxelCoord(axis_voxel(axis, v, v1, v2))) {
                    return true;
                }
            }
        }
        false
    };

    if delta > 0.0 {
        let lead0 = center[axis] + half[axis];
        let lead1 = lead0 + delta;
        let start_v = ((lead0 - COLLISION_SKIN) / VOXEL_SIZE_METERS).floor() as i32 + 1;
        let end_v = (lead1 / VOXEL_SIZE_METERS).floor() as i32;
        for v in start_v..=end_v {
            if blocked(v) {
                let wall = v as f32 * VOXEL_SIZE_METERS;
                let allowed = (wall - half[axis] - COLLISION_SKIN).max(center[axis]);
                let toi = ((allowed - center[axis]) / delta).clamp(0.0, 1.0);
                return (allowed, true, toi);
            }
        }
    } else {
        let lead0 = center[axis] - half[axis];
        let lead1 = lead0 + delta;
        let start_v = ((lead0 + COLLISION_SKIN) / VOXEL_SIZE_METERS).floor() as i32 - 1;
        let end_v = (lead1 / VOXEL_SIZE_METERS).floor() as i32;
        for v in (end_v..=start_v).rev() {
            if blocked(v) {
                let wall = (v + 1) as f32 * VOXEL_SIZE_METERS;
                let allowed = (wall + half[axis] + COLLISION_SKIN).min(center[axis]);
                let toi = ((allowed - center[axis]) / delta).clamp(0.0, 1.0);
                return (allowed, true, toi);
            }
        }
    }
    (center[axis] + delta, false, 1.0)
}

/// Sweeps `X` and `Z`, resolving the axis with the earliest time-of-impact first
/// so diagonal movement never biases toward one wall. Returns the moved position
/// plus per-axis hit flags.
fn sweep_horizontal_toi(
    world: &impl CollisionWorld,
    mut pos: Vec3,
    half: Vec3,
    dx: f32,
    dz: f32,
) -> (Vec3, bool, bool) {
    let (_, _, toi_x) = sweep_axis(world, pos, half, 0, dx);
    let (_, _, toi_z) = sweep_axis(world, pos, half, 2, dz);
    let (hit_x, hit_z);
    if toi_x <= toi_z {
        let (new_x, hx, _) = sweep_axis(world, pos, half, 0, dx);
        pos.x = new_x;
        hit_x = hx;
        let (new_z, hz, _) = sweep_axis(world, pos, half, 2, dz);
        pos.z = new_z;
        hit_z = hz;
    } else {
        let (new_z, hz, _) = sweep_axis(world, pos, half, 2, dz);
        pos.z = new_z;
        hit_z = hz;
        let (new_x, hx, _) = sweep_axis(world, pos, half, 0, dx);
        pos.x = new_x;
        hit_x = hx;
    }
    (pos, hit_x, hit_z)
}

/// One deterministic character movement tick: freeze inside unloaded chunks,
/// run the vertical sweep, then the earliest-TOI horizontal sweep, and finally
/// the conditional `STEP_HEIGHT` auto step-up when grounded and blocked.
pub fn step_character(
    world: &impl CollisionWorld,
    center: Vec3,
    mut velocity: Vec3,
    half_extents: Vec3,
    gravity: f32,
    dt: f32,
) -> CharacterState {
    // Unloaded-chunk freeze: never integrate gravity or velocity blind.
    let (center_chunk, _) = voxel_to_chunk_and_local(world_pos_to_voxel(center));
    if !world.is_chunk_loaded(center_chunk) {
        return CharacterState {
            center,
            velocity: Vec3::ZERO,
            grounded: false,
            frozen: true,
        };
    }

    velocity.y -= gravity * dt;

    // Phase 1 — vertical sweep.
    let (new_y, hit_y, _) = sweep_axis(world, center, half_extents, 1, velocity.y * dt);
    let pos_y = Vec3::new(center.x, new_y, center.z);
    let mut grounded = hit_y && velocity.y < 0.0;
    if hit_y {
        velocity.y = 0.0;
    }
    if !grounded && velocity.y <= 0.0 {
        let (_, foot_hit, _) = sweep_axis(world, pos_y, half_extents, 1, -2.0 * COLLISION_SKIN);
        grounded = foot_hit;
    }

    // Phase 2 — horizontal sweep, earliest axis of impact first.
    let dx = velocity.x * dt;
    let dz = velocity.z * dt;
    let (pos_horiz, hit_x, hit_z) = sweep_horizontal_toi(world, pos_y, half_extents, dx, dz);
    let mut final_pos = pos_horiz;
    let mut final_vel = Vec3::new(
        if hit_x { 0.0 } else { velocity.x },
        velocity.y,
        if hit_z { 0.0 } else { velocity.z },
    );

    // Phase 3 — conditional auto step-up over low ledges while grounded.
    if grounded && (hit_x || hit_z) {
        let (up_y, _, _) = sweep_axis(world, pos_y, half_extents, 1, STEP_HEIGHT);
        let lifted = up_y - pos_y.y;
        if lifted > COLLISION_SKIN {
            let lifted_pos = Vec3::new(pos_y.x, up_y, pos_y.z);
            let (step_horiz, s_hit_x, s_hit_z) =
                sweep_horizontal_toi(world, lifted_pos, half_extents, dx, dz);
            let (down_y, landed, _) = sweep_axis(
                world,
                step_horiz,
                half_extents,
                1,
                -(lifted + 2.0 * COLLISION_SKIN),
            );
            let dist_normal_sq = (pos_horiz.x - pos_y.x).powi(2) + (pos_horiz.z - pos_y.z).powi(2);
            let dist_step_sq = (step_horiz.x - pos_y.x).powi(2) + (step_horiz.z - pos_y.z).powi(2);
            // Accept only when the step traveled strictly further AND landed on solid ground
            // (never step off ledges into mid-air or clip into low tunnels).
            if landed && dist_step_sq > dist_normal_sq + 1e-7 {
                final_pos = Vec3::new(step_horiz.x, down_y, step_horiz.z);
                final_vel.x = if s_hit_x { 0.0 } else { velocity.x };
                final_vel.z = if s_hit_z { 0.0 } else { velocity.z };
                final_vel.y = 0.0;
                grounded = true;
            }
        }
    }

    CharacterState {
        center: final_pos,
        velocity: final_vel,
        grounded,
        frozen: false,
    }
}

/// Shared in-memory world for the `collision` and `raycast` test suites.
#[cfg(test)]
pub(crate) mod test_util {
    use super::*;
    use std::collections::HashSet;

    /// In-memory `CollisionWorld`: unloaded chunks resolve solid.
    #[derive(Default)]
    pub(crate) struct TestWorld {
        pub(crate) loaded_chunks: HashSet<ChunkCoord>,
        pub(crate) solid_voxels: HashSet<VoxelCoord>,
    }

    impl TestWorld {
        /// Loads the chunk cube `cx, cz ∈ -1..=1`, `cy ∈ -1..=1` and fills a
        /// floor layer at `vy = -1` spanning `vx, vz ∈ -8..=48`.
        pub(crate) fn with_floor() -> Self {
            let mut w = Self::default();
            for cx in -1..=1 {
                for cy in -1..=1 {
                    for cz in -1..=1 {
                        w.loaded_chunks
                            .insert(ChunkCoord(IVec3::new(cx, cy, cz)));
                    }
                }
            }
            w.fill_box(IVec3::new(-8, -1, -8), IVec3::new(48, -1, 48));
            w
        }

        pub(crate) fn fill_box(&mut self, min: IVec3, max: IVec3) {
            for x in min.x..=max.x {
                for y in min.y..=max.y {
                    for z in min.z..=max.z {
                        self.solid_voxels.insert(VoxelCoord(IVec3::new(x, y, z)));
                    }
                }
            }
        }
    }

    impl CollisionWorld for TestWorld {
        fn is_chunk_loaded(&self, chunk: ChunkCoord) -> bool {
            self.loaded_chunks.contains(&chunk)
        }

        fn is_voxel_solid(&self, voxel: VoxelCoord) -> bool {
            let (chunk, _) = voxel_to_chunk_and_local(voxel);
            !self.loaded_chunks.contains(&chunk) || self.solid_voxels.contains(&voxel)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_util::TestWorld;
    use super::*;

    #[test]
    fn player_overlaps_voxel_respects_skin() {
        let voxel = VoxelCoord(IVec3::new(0, 0, 0));
        // Feet exactly on the voxel top: flush contact is not an overlap (skin inset).
        let flush = player_center_from_feet(Vec3::new(0.125, 0.25, 0.125));
        assert!(!player_overlaps_voxel(flush, PLAYER_HALF_EXTENTS, voxel));
        // Sunk 1 cm into the voxel: overlap.
        let sunk = player_center_from_feet(Vec3::new(0.125, 0.24, 0.125));
        assert!(player_overlaps_voxel(sunk, PLAYER_HALF_EXTENTS, voxel));
        // Clear above: no overlap.
        let above = player_center_from_feet(Vec3::new(0.125, 0.26, 0.125));
        assert!(!player_overlaps_voxel(above, PLAYER_HALF_EXTENTS, voxel));
    }

    #[test]
    fn step_up_over_025m_slab() {
        let mut world = TestWorld::with_floor();
        // 1-voxel (0.25 m) slab starting at world x = 1.0 m.
        world.fill_box(IVec3::new(4, 0, -8), IVec3::new(48, 0, 48));

        // Feet flush on the floor, walking +X into the slab face.
        let center = Vec3::new(0.4, 0.9, 1.0);
        let state = step_character(
            &world,
            center,
            Vec3::new(1.0, 0.0, 0.0),
            PLAYER_HALF_EXTENTS,
            0.0,
            1.0,
        );

        let feet = player_feet_pos(state.center);
        assert!(state.grounded, "0.25 m slab must be stepped onto");
        assert!(
            (feet.y - 0.25).abs() < 1e-3,
            "feet must rest on the slab top, got {}",
            feet.y
        );
        assert!(
            state.center.x > 1.0,
            "player must advance onto the slab, got x = {}",
            state.center.x
        );
    }

    #[test]
    fn step_up_over_050m_diagonal_corner() {
        let mut world = TestWorld::with_floor();
        // 2-voxel (0.50 m) corner step occupying vx >= 4 AND vz >= 4.
        world.fill_box(IVec3::new(4, 0, 4), IVec3::new(48, 1, 48));

        // Diagonal walk: dx = dz = 1.0 m in one tick.
        let center = Vec3::new(0.4, 0.9, 0.4);
        let state = step_character(
            &world,
            center,
            Vec3::new(4.0, 0.0, 4.0),
            PLAYER_HALF_EXTENTS,
            0.0,
            0.25,
        );

        let feet = player_feet_pos(state.center);
        assert!(state.grounded, "0.50 m corner step must be stepped onto");
        assert!(
            (feet.y - 0.50).abs() < 1e-3,
            "feet must ascend onto the corner step, got {}",
            feet.y
        );
        assert!(
            state.center.x > 1.0 && state.center.z > 1.0,
            "diagonal step must advance on both axes without wall-axis bias, got ({}, {})",
            state.center.x,
            state.center.z
        );
    }

    #[test]
    fn wall_075m_blocks_step_up() {
        let mut world = TestWorld::with_floor();
        // 3-voxel (0.75 m) wall for vx >= 4 — taller than STEP_HEIGHT (0.52 m).
        world.fill_box(IVec3::new(4, 0, -8), IVec3::new(48, 2, 48));

        let center = Vec3::new(0.4, 0.9, 1.0);
        let state = step_character(
            &world,
            center,
            Vec3::new(1.0, 0.0, 0.0),
            PLAYER_HALF_EXTENTS,
            0.0,
            1.0,
        );

        let stop = 1.0 - PLAYER_HALF_EXTENTS.x - COLLISION_SKIN;
        assert!(
            (state.center.x - stop).abs() < 1e-3,
            "0.75 m wall must block flush, expected {stop}, got {}",
            state.center.x
        );
        assert!(
            player_feet_pos(state.center).y.abs() < 1e-3,
            "feet must stay on the lower floor"
        );
        assert_eq!(state.velocity.x, 0.0);
        assert!(state.grounded);
    }

    #[test]
    fn low_ceiling_rejects_step_up() {
        let mut world = TestWorld::with_floor();
        // 0.25 m slab for vx >= 4 under a full corridor ceiling at vy = 8
        // (bottom 2.0 m — the 0.25 m grid cannot express the plan's nominal
        // 1.90 m; 2.0 m still leaves only 1.75 m clearance above the 0.25 m
        // step, below the 1.80 m player height).
        world.fill_box(IVec3::new(4, 0, -8), IVec3::new(48, 0, 48));
        world.fill_box(IVec3::new(-8, 8, -8), IVec3::new(48, 8, 48));

        let center = Vec3::new(0.4, 0.9, 1.0);
        let state = step_character(
            &world,
            center,
            Vec3::new(1.0, 0.0, 0.0),
            PLAYER_HALF_EXTENTS,
            0.0,
            1.0,
        );

        let feet = player_feet_pos(state.center);
        assert!(
            feet.y.abs() < 1e-3,
            "low ceiling must reject the step-up; feet = {feet}"
        );
        let stop = 1.0 - PLAYER_HALF_EXTENTS.x - COLLISION_SKIN;
        assert!(
            (state.center.x - stop).abs() < 1e-3,
            "player stays below the step, expected {stop}, got {}",
            state.center.x
        );
        assert!(state.grounded);
    }

    #[test]
    fn airborne_wall_brush_does_not_hop() {
        for top_vy in [0, 1] {
            let mut world = TestWorld::with_floor();
            // Ledge of 0.25 m (top_vy = 0) or 0.50 m (top_vy = 1) for vx >= 4.
            world.fill_box(IVec3::new(4, 0, -8), IVec3::new(48, top_vy, 48));

            // Airborne: feet 0.05 m above the floor, slowly falling.
            let center = Vec3::new(0.4, 0.95, 1.0);
            let state = step_character(
                &world,
                center,
                Vec3::new(1.0, -0.01, 0.0),
                PLAYER_HALF_EXTENTS,
                0.0,
                1.0,
            );

            assert!(!state.grounded, "top_vy = {top_vy}: must stay airborne");
            let feet = player_feet_pos(state.center).y;
            assert!(
                feet < 0.1,
                "top_vy = {top_vy}: must not snap onto the ledge, feet = {feet}"
            );
            assert!(
                state.center.x < 0.9,
                "top_vy = {top_vy}: ledge must still block, x = {}",
                state.center.x
            );
            assert_eq!(state.velocity.x, 0.0);
        }
    }

    #[test]
    fn doorway_clearance_3_vs_2_voxel_gap() {
        // Full-height wall plane at vx = 8 (x in [2.0, 2.25)) with a horizontal gap.
        let mut world = TestWorld::with_floor();
        for vz in -8..=48 {
            if !(4..=6).contains(&vz) {
                world.fill_box(IVec3::new(8, 0, vz), IVec3::new(8, 7, vz));
            }
        }
        // 3-voxel gap (z in [1.0, 1.75)): the 0.70 m player fits with 0.025 m margins.
        let pass = step_character(
            &world,
            Vec3::new(1.0, 0.9, 1.375),
            Vec3::new(1.5, 0.0, 0.0),
            PLAYER_HALF_EXTENTS,
            0.0,
            1.0,
        );
        assert!(
            pass.center.x > 2.25,
            "3-voxel doorway must let the player through, x = {}",
            pass.center.x
        );
        assert_eq!(pass.velocity.x, 1.5, "passing keeps horizontal velocity");
        assert!(pass.grounded);

        // 2-voxel gap (z in [1.0, 1.5)): narrower than the 0.70 m player.
        let mut world = TestWorld::with_floor();
        for vz in -8..=48 {
            if !(4..=5).contains(&vz) {
                world.fill_box(IVec3::new(8, 0, vz), IVec3::new(8, 7, vz));
            }
        }
        let blocked = step_character(
            &world,
            Vec3::new(1.0, 0.9, 1.25),
            Vec3::new(1.5, 0.0, 0.0),
            PLAYER_HALF_EXTENTS,
            0.0,
            1.0,
        );
        let stop = 2.0 - PLAYER_HALF_EXTENTS.x - COLLISION_SKIN;
        assert!(
            (blocked.center.x - stop).abs() < 1e-3,
            "2-voxel gap must block, expected {stop}, got {}",
            blocked.center.x
        );
        assert_eq!(blocked.velocity.x, 0.0);
        assert!(blocked.grounded);
    }

    #[test]
    fn unloaded_center_chunk_freezes() {
        // No chunks loaded at all: even with gravity the character must freeze.
        let world = TestWorld::default();
        let center = Vec3::new(4.0, 5.0, 4.0);
        let state = step_character(
            &world,
            center,
            Vec3::new(3.0, 5.0, -2.0),
            PLAYER_HALF_EXTENTS,
            DEFAULT_GRAVITY,
            1.0,
        );

        assert!(state.frozen, "unloaded center chunk must freeze");
        assert_eq!(state.center, center, "center must be unchanged");
        assert_eq!(state.velocity, Vec3::ZERO, "velocity must be zeroed");
        assert!(!state.grounded);
    }

    #[test]
    fn unloaded_neighbor_chunk_is_solid_wall() {
        // Only the spawn column chunks are loaded; chunk (1, 0, 0) is unloaded solid.
        let mut world = TestWorld::default();
        world
            .loaded_chunks
            .insert(ChunkCoord(IVec3::new(0, -1, 0)));
        world.loaded_chunks.insert(ChunkCoord(IVec3::new(0, 0, 0)));
        world.fill_box(IVec3::new(0, -1, 0), IVec3::new(31, -1, 31));

        let center = Vec3::new(4.0, 0.9, 4.0);
        let state = step_character(
            &world,
            center,
            Vec3::new(10.0, 0.0, 0.0),
            PLAYER_HALF_EXTENTS,
            0.0,
            1.0,
        );

        assert!(!state.frozen);
        let stop = 8.0 - PLAYER_HALF_EXTENTS.x - COLLISION_SKIN;
        assert!(
            (state.center.x - stop).abs() < 1e-3,
            "must stop cleanly at the unloaded chunk boundary, expected {stop}, got {}",
            state.center.x
        );
        assert!(
            state.grounded,
            "explicit floor inside the loaded chunk grounds the player"
        );
        assert_eq!(state.velocity.x, 0.0);
    }
}
