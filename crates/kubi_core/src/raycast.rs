//! Voxel-grid DDA raycast used for block targeting within edit reach.

use bevy_math::{IVec3, Vec3};

use crate::coords::{VoxelCoord, VOXEL_SIZE_METERS};

/// A solid-voxel hit along a ray, in both voxel and world-meter coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RaycastHit {
    /// The solid voxel that stopped the ray.
    pub voxel: VoxelCoord,
    /// Outward face normal of the hit voxel (`IVec3::ZERO` when the ray starts inside a solid voxel).
    pub normal: IVec3,
    /// The voxel adjacent to the hit face — the placement target.
    pub adjacent_voxel: VoxelCoord,
    /// Ray travel distance in meters.
    pub distance_meters: f32,
    /// World-space position where the ray touches the hit voxel's face.
    pub hit_pos_world: Vec3,
}

/// Marches from `origin` along `direction` through the `25 cm` voxel grid and
/// returns the first solid voxel hit within `max_distance_meters`.
pub fn dda_raycast(
    origin: Vec3,
    direction: Vec3,
    max_distance_meters: f32,
    mut is_solid: impl FnMut(VoxelCoord) -> bool,
) -> Option<RaycastHit> {
    if !origin.is_finite()
        || !direction.is_finite()
        || direction.length_squared() < 1e-12
        || max_distance_meters <= 0.0
    {
        return None;
    }
    let dir = direction.normalize();
    let pos = origin / VOXEL_SIZE_METERS;
    let max_t = max_distance_meters / VOXEL_SIZE_METERS;
    let mut curr = pos.floor().as_ivec3();
    if is_solid(VoxelCoord(curr)) {
        return Some(RaycastHit {
            voxel: VoxelCoord(curr),
            normal: IVec3::ZERO,
            adjacent_voxel: VoxelCoord(curr),
            distance_meters: 0.0,
            hit_pos_world: origin,
        });
    }

    let mut step = [0i32; 3];
    let mut t_delta = [0.0f32; 3];
    let mut t_max = [0.0f32; 3];
    for i in 0..3 {
        if dir[i] > 1e-8 {
            step[i] = 1;
            t_delta[i] = 1.0 / dir[i];
            t_max[i] = ((curr[i] + 1) as f32 - pos[i]) * t_delta[i];
        } else if dir[i] < -1e-8 {
            step[i] = -1;
            t_delta[i] = -1.0 / dir[i];
            // An exact integer-boundary origin yields t_max == 0.0, so the very
            // first step enters the negative-side voxel at distance 0.0.
            t_max[i] = (pos[i] - curr[i] as f32) * t_delta[i];
        } else {
            step[i] = 0;
            t_delta[i] = f32::INFINITY;
            t_max[i] = f32::INFINITY;
        }
    }

    // Every axis crossing costs at least 1 unit of t, so 3 * max_t bounds the walk.
    let max_steps = (max_t.ceil() as usize) * 3 + 4;
    for _ in 0..max_steps {
        // Smallest t_max wins; ties resolve to the lowest axis index.
        let mut a = 0;
        if t_max[1] < t_max[a] {
            a = 1;
        }
        if t_max[2] < t_max[a] {
            a = 2;
        }
        let t = t_max[a];
        if t > max_t {
            return None;
        }
        let prev = curr;
        curr[a] += step[a];
        t_max[a] += t_delta[a];
        if is_solid(VoxelCoord(curr)) {
            let mut normal = IVec3::ZERO;
            normal[a] = -step[a];
            let distance_meters = t * VOXEL_SIZE_METERS;
            return Some(RaycastHit {
                voxel: VoxelCoord(curr),
                normal,
                adjacent_voxel: VoxelCoord(prev),
                distance_meters,
                hit_pos_world: origin + dir * distance_meters,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::test_util::TestWorld;
    use crate::collision::{CollisionWorld, EDIT_REACH_METERS};
    use crate::coords::ChunkCoord;
    use bevy_math::IVec3;

    /// Loads chunks `cx ∈ -1..=2, cy = 0, cz = 0` (all raycast test voxels live
    /// in them) and marks the given voxels solid.
    fn ray_world(solid: &[IVec3]) -> TestWorld {
        let mut w = TestWorld::default();
        for cx in -1..=2 {
            w.loaded_chunks
                .insert(ChunkCoord(IVec3::new(cx, 0, 0)));
        }
        for s in solid {
            w.solid_voxels.insert(VoxelCoord(*s));
        }
        w
    }

    fn cast(world: &TestWorld, origin: Vec3, dir: Vec3, max: f32) -> Option<RaycastHit> {
        dda_raycast(origin, dir, max, |v| world.is_voxel_solid(v))
    }

    fn assert_hit(hit: &RaycastHit, voxel: IVec3, normal: IVec3, dist: f32) {
        assert_eq!(hit.voxel.0, voxel, "hit voxel");
        assert_eq!(hit.normal, normal, "outward normal");
        assert_eq!(
            hit.adjacent_voxel.0,
            voxel + normal,
            "adjacent must equal voxel + normal"
        );
        assert!(
            (hit.distance_meters - dist).abs() < 1e-4,
            "distance {}, expected {}",
            hit.distance_meters,
            dist
        );
    }

    #[test]
    fn dda_hits_axis_aligned_and_diagonal_targets() {
        let o = Vec3::new(0.125, 0.125, 0.125);

        let w = ray_world(&[IVec3::new(4, 0, 0)]);
        let hit = cast(&w, o, Vec3::X, EDIT_REACH_METERS).expect("+X ray must hit");
        assert_hit(&hit, IVec3::new(4, 0, 0), IVec3::new(-1, 0, 0), 0.875);
        assert_eq!(hit.hit_pos_world, Vec3::new(1.0, 0.125, 0.125));

        let w = ray_world(&[IVec3::new(0, 0, 0)]);
        let hit = cast(&w, Vec3::new(2.125, 0.125, 0.125), Vec3::NEG_X, EDIT_REACH_METERS)
            .expect("-X ray must hit");
        assert_hit(&hit, IVec3::new(0, 0, 0), IVec3::new(1, 0, 0), 1.875);
        assert_eq!(hit.hit_pos_world, Vec3::new(0.25, 0.125, 0.125));

        let w = ray_world(&[IVec3::new(0, 3, 0)]);
        let hit = cast(&w, o, Vec3::Y, EDIT_REACH_METERS).expect("+Y ray must hit");
        assert_hit(&hit, IVec3::new(0, 3, 0), IVec3::new(0, -1, 0), 0.625);
        assert_eq!(hit.hit_pos_world, Vec3::new(0.125, 0.75, 0.125));

        let w = ray_world(&[IVec3::new(0, 0, 0)]);
        let hit = cast(&w, Vec3::new(0.125, 5.125, 0.125), Vec3::NEG_Y, EDIT_REACH_METERS)
            .expect("-Y ray must hit");
        assert_hit(&hit, IVec3::new(0, 0, 0), IVec3::new(0, 1, 0), 4.875);
        assert_eq!(hit.hit_pos_world, Vec3::new(0.125, 0.25, 0.125));

        let w = ray_world(&[IVec3::new(0, 0, 4)]);
        let hit = cast(&w, o, Vec3::Z, EDIT_REACH_METERS).expect("+Z ray must hit");
        assert_hit(&hit, IVec3::new(0, 0, 4), IVec3::new(0, 0, -1), 0.875);
        assert_eq!(hit.hit_pos_world, Vec3::new(0.125, 0.125, 1.0));

        let w = ray_world(&[IVec3::new(0, 0, 0)]);
        let hit = cast(&w, Vec3::new(0.125, 0.125, 2.125), Vec3::NEG_Z, EDIT_REACH_METERS)
            .expect("-Z ray must hit");
        assert_hit(&hit, IVec3::new(0, 0, 0), IVec3::new(0, 0, 1), 1.875);
        assert_eq!(hit.hit_pos_world, Vec3::new(0.125, 0.125, 0.25));

        // Diagonal through exact voxel corners: axis-0-first tie-breaking enters
        // (3, 3, 3) through its -Z face at the grid corner (0.75, 0.75, 0.75).
        let w = ray_world(&[IVec3::new(3, 3, 3)]);
        let hit = cast(&w, o, Vec3::splat(1.0), EDIT_REACH_METERS).expect("diagonal ray must hit");
        assert_hit(&hit, IVec3::new(3, 3, 3), IVec3::new(0, 0, -1), 0.625 * 3.0f32.sqrt());
        for c in [hit.hit_pos_world.x, hit.hit_pos_world.y, hit.hit_pos_world.z] {
            assert!(
                (c - 0.75).abs() < 1e-4,
                "diagonal hit pos must be the (0.75, 0.75, 0.75) corner, got {c}"
            );
        }
    }

    #[test]
    fn dda_starting_inside_solid_returns_zero_hit() {
        let w = ray_world(&[IVec3::new(0, 0, 0)]);
        let o = Vec3::new(0.125, 0.125, 0.125);
        let hit = cast(&w, o, Vec3::X, EDIT_REACH_METERS).expect("origin voxel is solid");
        assert_eq!(hit.voxel.0, IVec3::ZERO);
        assert_eq!(hit.normal, IVec3::ZERO);
        assert_eq!(hit.adjacent_voxel.0, IVec3::ZERO);
        assert_eq!(hit.distance_meters, 0.0);
        assert_eq!(hit.hit_pos_world, o);
    }

    #[test]
    fn dda_exact_grid_boundary_enters_negative_side() {
        // Origin exactly on the voxel boundary x = 1.0 m (vx = 4): moving -X must
        // step into vx = 3 at distance 0, never report vx = 4.
        let w = ray_world(&[IVec3::new(3, 0, 0)]);
        let hit = cast(&w, Vec3::new(1.0, 0.125, 0.125), Vec3::NEG_X, EDIT_REACH_METERS)
            .expect("boundary ray must hit");
        assert_eq!(hit.voxel.0, IVec3::new(3, 0, 0), "must hit vx = 3, not vx = 4");
        assert_eq!(hit.normal, IVec3::new(1, 0, 0));
        assert_eq!(hit.adjacent_voxel.0, IVec3::new(4, 0, 0));
        assert!(hit.distance_meters.abs() < 1e-9);
    }

    #[test]
    fn dda_respects_max_reach() {
        // Voxel (20, 0, 0)'s face sits at exactly 5.0 m; the ray reaches it at 4.875 m.
        let w = ray_world(&[IVec3::new(20, 0, 0)]);
        let hit = cast(&w, Vec3::new(0.125, 0.125, 0.125), Vec3::X, EDIT_REACH_METERS)
            .expect("5.0 m face is within reach");
        assert_eq!(hit.voxel.0, IVec3::new(20, 0, 0));

        // One voxel further (face at 5.25 m) is beyond EDIT_REACH_METERS.
        let w = ray_world(&[IVec3::new(21, 0, 0)]);
        assert!(
            cast(&w, Vec3::new(0.125, 0.125, 0.125), Vec3::X, EDIT_REACH_METERS).is_none(),
            "target beyond reach must return None"
        );

        let w = ray_world(&[IVec3::new(60, 0, 0)]);
        assert!(
            cast(&w, Vec3::new(0.125, 0.125, 0.125), Vec3::X, EDIT_REACH_METERS).is_none(),
            "far target must return None"
        );
    }

    #[test]
    fn dda_rejects_degenerate_inputs() {
        let w = ray_world(&[]);
        let o = Vec3::new(0.125, 0.125, 0.125);
        assert!(cast(&w, o, Vec3::ZERO, EDIT_REACH_METERS).is_none(), "zero direction");
        assert!(cast(&w, o, Vec3::splat(f32::NAN), EDIT_REACH_METERS).is_none(), "NaN direction");
        assert!(cast(&w, Vec3::splat(f32::NAN), Vec3::X, EDIT_REACH_METERS).is_none(), "NaN origin");
        assert!(cast(&w, o, Vec3::X, 0.0).is_none(), "zero reach");
        assert!(cast(&w, o, Vec3::X, -1.0).is_none(), "negative reach");
    }
}
