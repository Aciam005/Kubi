//! M1a single-process playable sandbox: bounded local chunk streaming around
//! the player, 60 Hz swept-AABB movement, mouse-look + hotbar controls, and
//! DDA carve/place editing. `M1b` replaces the streaming and edit paths with
//! authoritative server replication, which is why everything local lives in
//! this one separable plugin.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseButton};
use bevy::input::ButtonInput;
use bevy::prelude::*;
use bevy::tasks::{block_on, poll_once, AsyncComputeTaskPool, Task};

use kubi_core::chunk::ChunkData;
use kubi_core::collision::{
    player_center_from_feet, player_eye_pos, player_overlaps_voxel, step_character,
    DEFAULT_GRAVITY, EDIT_REACH_METERS, PLAYER_HALF_EXTENTS,
};
use kubi_core::coords::{
    voxel_to_chunk_and_local, world_pos_to_voxel, ChunkCoord, VOXEL_SIZE_METERS,
};
use kubi_core::materials::VoxelId;
use kubi_core::raycast::{dda_raycast, RaycastHit};
use kubi_core::worldgen::{WorldGenConfig, WorldGenerator};

use crate::world::{ClientCollisionView, ClientVoxelWorld, SharedMaterialRegistry};

#[cfg(feature = "render")]
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
#[cfg(feature = "render")]
use crate::render::mesh_tasks::{despawn_chunk_meshes, ChunkRenderState};

/// Horizontal streaming radius around the player (`±48 m`).
pub const VIEW_RADIUS_CHUNKS: i32 = 6;
/// Upper bound on concurrently generating column tasks.
pub const MAX_COLUMN_GEN_IN_FLIGHT: usize = 4;

const HOTBAR_MATERIAL_NAMES: [&str; 11] = [
    "stone",
    "dirt",
    "grass",
    "sand",
    "wood_trunk",
    "planks",
    "brick",
    "glass",
    "ice",
    "water",
    "lantern",
];

/// The local player: canonical `center`-based AABB position plus look state.
#[derive(Component, Clone)]
pub struct LocalPlayer {
    pub center: Vec3,
    pub velocity: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub grounded: bool,
    pub fly_mode: bool,
    pub selected_idx: usize,
}

/// Placeable hotbar materials resolved from the shared registry.
#[derive(Resource)]
pub struct HotbarMaterials(pub Vec<(VoxelId, String)>);

/// Current DDA raycast hit under the crosshair.
#[derive(Resource, Default)]
pub struct TargetHit(pub Option<RaycastHit>);

/// Cursor lock state; the frame that grabs the cursor must not also edit.
#[derive(Resource, Default)]
pub struct CursorLockState {
    pub locked: bool,
    pub just_locked: bool,
}

#[derive(Resource)]
pub struct SharedWorldGenerator(pub Arc<WorldGenerator>);

/// One fully generated vertical column of chunks.
type ColumnChunks = Vec<(ChunkCoord, ChunkData)>;

#[derive(Resource, Default)]
struct SandboxStreamState {
    loaded_columns: HashSet<(i32, i32)>,
    in_flight_columns: HashMap<(i32, i32), Task<ColumnChunks>>,
}

pub struct LocalSandboxPlugin;

impl Plugin for LocalSandboxPlugin {
    fn build(&self, app: &mut App) {
        // Headless apps have no InputPlugin; provide fresh button/scroll
        // stores so movement and editing stay unit-testable without a GPU.
        // The render app's InputPlugin keeps feeding these same resources.
        app.insert_resource(ButtonInput::<KeyCode>::default())
            .insert_resource(ButtonInput::<MouseButton>::default())
            .insert_resource(AccumulatedMouseMotion::default())
            .insert_resource(AccumulatedMouseScroll::default())
            .insert_resource(Time::<Fixed>::from_hz(60.0))
            .insert_resource(TargetHit::default())
            .insert_resource(CursorLockState::default())
            .insert_resource(SandboxStreamState::default())
            .add_systems(Startup, setup_sandbox)
            .add_systems(FixedUpdate, fixed_move_player)
            .add_systems(Update, stream_columns_around_player);

        // Streaming despawns chunk meshes under the render feature, so make
        // this plugin self-sufficient even without KubiClientRenderPlugin
        // (headless tests boot only MinimalPlugins).
        #[cfg(feature = "render")]
        app.init_resource::<ChunkRenderState>();

        // Mouse-look must run before editing so the lock-click never mines.
        #[cfg(feature = "render")]
        let edit_chain = (
            cursor_lock_and_mouse_look,
            mode_and_hotbar_input,
            update_target_and_click_edit,
        );
        #[cfg(not(feature = "render"))]
        let edit_chain = (mode_and_hotbar_input, update_target_and_click_edit);
        app.add_systems(Update, edit_chain.chain());

        #[cfg(feature = "render")]
        app.add_systems(
            PostUpdate,
            sync_camera_to_player.before(TransformSystems::Propagate),
        );
    }
}

/// Spawns the world generator, the synchronously loaded spawn columns, the
/// local player, and the hotbar palette.
fn setup_sandbox(
    mut commands: Commands,
    registry: Res<SharedMaterialRegistry>,
    mut world: ResMut<ClientVoxelWorld>,
    mut stream: ResMut<SandboxStreamState>,
) {
    let config = WorldGenConfig {
        min_cy: world.min_cy,
        max_cy: world.max_cy,
        ..WorldGenConfig::default()
    };
    let sea_level = config.sea_level_vy;
    let generator = WorldGenerator::new(config, &registry.0).expect("worldgen materials");
    // `+2` voxels above the surface per the plan, plus `+48` (12 m) extra
    // clearance: neighboring columns inside the 0.7 m spawn AABB can sit
    // several meters higher (detail noise) and tree canopies reach ~7 m
    // above their column, so the plain `+2` formula spawns inside solid
    // voxels. Gravity settles the player the rest of the way.
    let spawn_feet_vy = generator.surface_height_vy(16, 16).max(sea_level) + 2 + 48;
    let feet = Vec3::new(4.0, spawn_feet_vy as f32 * VOXEL_SIZE_METERS, 4.0);

    // The 3×3 spawn columns make chunk (0, *, 0) mesh- and collision-ready
    // on frame 1; everything else streams in asynchronously.
    for cx in -1..=1 {
        for cz in -1..=1 {
            for cy in world.min_cy..world.max_cy {
                let coord = ChunkCoord(IVec3::new(cx, cy, cz));
                world.insert_chunk(coord, generator.generate_chunk(coord));
            }
            stream.loaded_columns.insert((cx, cz));
        }
    }

    commands.spawn(LocalPlayer {
        center: player_center_from_feet(feet),
        velocity: Vec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        grounded: false,
        fly_mode: false,
        selected_idx: 0,
    });
    commands.insert_resource(SharedWorldGenerator(Arc::new(generator)));

    let hotbar = HOTBAR_MATERIAL_NAMES
        .iter()
        .map(|name| {
            // `materials.ron` is compile-time validated by the kubi_core
            // test suite, so every hotbar name must resolve.
            let id = registry.0.id_by_name(name).expect("hotbar material");
            (id, (*name).to_owned())
        })
        .collect();
    commands.insert_resource(HotbarMaterials(hotbar));
}

/// Polls finished column tasks, unloads far columns, and queues missing
/// columns (closest first) within the view radius.
fn stream_columns_around_player(
    #[cfg(feature = "render")] mut commands: Commands,
    mut world: ResMut<ClientVoxelWorld>,
    generator: Res<SharedWorldGenerator>,
    mut stream: ResMut<SandboxStreamState>,
    player: Option<Single<&LocalPlayer>>,
    #[cfg(feature = "render")] mut render_state: ResMut<ChunkRenderState>,
) {
    let Some(player) = player else { return };
    let (player_chunk, _) = voxel_to_chunk_and_local(world_pos_to_voxel(player.center));
    let (pcx, pcz) = (player_chunk.0.x, player_chunk.0.z);

    // 1. Collect completed columns into the world.
    let pending: Vec<(i32, i32)> = stream.in_flight_columns.keys().copied().collect();
    for col in pending {
        let Some(task) = stream.in_flight_columns.get_mut(&col) else {
            continue;
        };
        let Some(chunks) = block_on(poll_once(task)) else {
            continue; // Still generating on the compute pool.
        };
        stream.in_flight_columns.remove(&col);
        for (coord, data) in chunks {
            world.insert_chunk(coord, data);
        }
        stream.loaded_columns.insert(col);
    }

    // 2. Unload columns beyond the keep radius, despawning their meshes.
    let keep = VIEW_RADIUS_CHUNKS + 2;
    let far: Vec<(i32, i32)> = stream
        .loaded_columns
        .iter()
        .copied()
        .filter(|&(cx, cz)| (cx - pcx).pow(2) + (cz - pcz).pow(2) > keep * keep)
        .collect();
    for (cx, cz) in far {
        stream.loaded_columns.remove(&(cx, cz));
        for cy in world.min_cy..world.max_cy {
            let coord = ChunkCoord(IVec3::new(cx, cy, cz));
            if world.contains_chunk(coord) {
                world.remove_chunk(coord);
            }
            #[cfg(feature = "render")]
            despawn_chunk_meshes(&mut commands, &mut render_state, coord);
        }
    }

    // 3. Queue missing columns, nearest first, within the in-flight budget.
    let mut candidates: Vec<(i32, i32)> = Vec::new();
    for dx in -VIEW_RADIUS_CHUNKS..=VIEW_RADIUS_CHUNKS {
        for dz in -VIEW_RADIUS_CHUNKS..=VIEW_RADIUS_CHUNKS {
            if dx * dx + dz * dz > VIEW_RADIUS_CHUNKS * VIEW_RADIUS_CHUNKS {
                continue;
            }
            let col = (pcx + dx, pcz + dz);
            if stream.loaded_columns.contains(&col)
                || stream.in_flight_columns.contains_key(&col)
            {
                continue;
            }
            candidates.push(col);
        }
    }
    candidates.sort_by_key(|&(cx, cz)| (cx - pcx).pow(2) + (cz - pcz).pow(2));
    let budget = MAX_COLUMN_GEN_IN_FLIGHT.saturating_sub(stream.in_flight_columns.len());
    for (cx, cz) in candidates.into_iter().take(budget) {
        let worldgen = Arc::clone(&generator.0);
        let (min_cy, max_cy) = (world.min_cy, world.max_cy);
        let task = AsyncComputeTaskPool::get().spawn(async move {
            let mut out = Vec::with_capacity((max_cy - min_cy) as usize);
            for cy in min_cy..max_cy {
                let coord = ChunkCoord(IVec3::new(cx, cy, cz));
                out.push((coord, worldgen.generate_chunk(coord)));
            }
            out
        });
        stream.in_flight_columns.insert((cx, cz), task);
    }
}

/// Locks/unlocks the cursor and applies accumulated mouse motion to the
/// player's yaw/pitch while locked.
#[cfg(feature = "render")]
fn cursor_lock_and_mouse_look(
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mut lock: ResMut<CursorLockState>,
    mut player: Query<&mut LocalPlayer>,
) {
    let Ok(mut cursor) = cursor.single_mut() else {
        return;
    };
    lock.just_locked = false;

    if cursor.grab_mode != CursorGrabMode::Locked && mouse_buttons.just_pressed(MouseButton::Left)
    {
        // The click that grabs the cursor must not also mine a voxel; the
        // edit system re-checks `just_locked` on this same frame.
        cursor.grab_mode = CursorGrabMode::Locked;
        cursor.visible = false;
        lock.locked = true;
        lock.just_locked = true;
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
        lock.locked = false;
        return;
    }
    if !lock.locked {
        return;
    }
    let Ok(mut player) = player.single_mut() else {
        return;
    };
    player.yaw -= motion.delta.x * 0.0022;
    player.pitch = (player.pitch - motion.delta.y * 0.0022).clamp(-1.54, 1.54);
}

/// Toggles fly mode and selects hotbar slots via digit keys / mouse wheel.
fn mode_and_hotbar_input(
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    hotbar: Res<HotbarMaterials>,
    mut player: Query<&mut LocalPlayer>,
) {
    let Ok(mut player) = player.single_mut() else {
        return;
    };
    if keys.just_pressed(KeyCode::KeyF) {
        player.fly_mode = !player.fly_mode;
        player.velocity.y = 0.0;
    }

    let digits = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    for (idx, key) in digits.into_iter().enumerate() {
        if idx < hotbar.0.len() && keys.just_pressed(key) {
            player.selected_idx = idx;
        }
    }

    let len = hotbar.0.len();
    if len > 0 {
        if scroll.delta.y > 0.0 {
            player.selected_idx = (player.selected_idx + len - 1) % len;
        } else if scroll.delta.y < 0.0 {
            player.selected_idx = (player.selected_idx + 1) % len;
        }
    }
}

/// 60 Hz player movement: swept-AABB walking with auto-step, or free flight.
fn fixed_move_player(
    time: Res<Time>,
    world: Res<ClientVoxelWorld>,
    registry: Res<SharedMaterialRegistry>,
    keys: Res<ButtonInput<KeyCode>>,
    mut player: Query<&mut LocalPlayer>,
) {
    let Ok(mut player) = player.single_mut() else {
        return;
    };
    let dt = time.delta_secs();

    let forward = Vec3::new(-player.yaw.sin(), 0.0, -player.yaw.cos());
    let right = Vec3::new(player.yaw.cos(), 0.0, -player.yaw.sin());
    let mut wish = Vec3::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        wish += forward;
    }
    if keys.pressed(KeyCode::KeyS) {
        wish -= forward;
    }
    if keys.pressed(KeyCode::KeyD) {
        wish += right;
    }
    if keys.pressed(KeyCode::KeyA) {
        wish -= right;
    }

    if player.fly_mode {
        let speed = if keys.pressed(KeyCode::ShiftLeft) {
            18.0
        } else {
            10.0
        };
        let mut vel = wish.normalize_or_zero() * speed;
        if keys.pressed(KeyCode::Space) {
            vel.y += speed;
        }
        if keys.pressed(KeyCode::ControlLeft) {
            vel.y -= speed;
        }
        player.center += vel * dt;
        player.grounded = false;
    } else {
        let speed = if keys.pressed(KeyCode::ShiftLeft) {
            9.0
        } else {
            5.0
        };
        let wish = wish.normalize_or_zero() * speed;
        player.velocity.x = wish.x;
        player.velocity.z = wish.z;
        if keys.pressed(KeyCode::Space) && player.grounded {
            player.velocity.y = 8.2;
        }
        let state = step_character(
            &ClientCollisionView {
                world: &world,
                registry: &registry.0,
            },
            player.center,
            player.velocity,
            PLAYER_HALF_EXTENTS,
            DEFAULT_GRAVITY,
            dt,
        );
        player.center = state.center;
        player.velocity = state.velocity;
        player.grounded = state.grounded;
    }
}

/// Updates the DDA target every frame and applies carve/place clicks.
fn update_target_and_click_edit(
    mut world: ResMut<ClientVoxelWorld>,
    registry: Res<SharedMaterialRegistry>,
    hotbar: Res<HotbarMaterials>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut target: ResMut<TargetHit>,
    #[cfg(feature = "render")] lock: Res<CursorLockState>,
    player: Query<&LocalPlayer>,
) {
    let Ok(player) = player.single() else {
        return;
    };

    // DDA target update (independent of cursor state; the gizmo wants it).
    let eye = player_eye_pos(player.center);
    let forward = Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.0) * Vec3::NEG_Z;
    let reg = &registry.0;
    target.0 = dda_raycast(eye, forward, EDIT_REACH_METERS, |v| {
        world.is_voxel_targetable(v, reg)
    });

    #[cfg(feature = "render")]
    {
        // Clicks edit only while the cursor is locked, and never on the
        // frame that performed the grab.
        if !lock.locked || lock.just_locked {
            return;
        }
    }

    let Some(hit) = target.0 else {
        return;
    };

    if mouse.just_pressed(MouseButton::Left) {
        // Bedrock (`structural_strength == 0.0`) is unbreakable.
        let id = world.get_voxel(hit.voxel).unwrap_or(VoxelId::AIR);
        if registry.0.get(id).structural_strength > 0.0 {
            world.set_voxel(hit.voxel, VoxelId::AIR);
        }
    }

    if mouse.just_pressed(MouseButton::Right) && hit.normal != IVec3::ZERO {
        // Placement requires a non-solid existing cell; solid selections
        // additionally may never overlap the player AABB.
        let placeable = matches!(
            world.get_voxel(hit.adjacent_voxel),
            Some(existing) if !registry.0.get(existing).is_solid()
        );
        if !placeable {
            return;
        }
        let selected = hotbar.0[player.selected_idx.min(hotbar.0.len() - 1)].0;
        if !registry.0.get(selected).is_solid()
            || !player_overlaps_voxel(player.center, PLAYER_HALF_EXTENTS, hit.adjacent_voxel)
        {
            world.set_voxel(hit.adjacent_voxel, selected);
        }
    }
}

/// Keeps the 3D camera at the player's eye with the player's look rotation.
#[cfg(feature = "render")]
fn sync_camera_to_player(
    player: Query<&LocalPlayer>,
    mut camera: Query<&mut Transform, With<Camera3d>>,
) {
    let Ok(mut camera) = camera.single_mut() else {
        return;
    };
    let Ok(player) = player.single() else {
        return;
    };
    *camera = Transform::from_translation(player_eye_pos(player.center))
        .with_rotation(Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;
    use kubi_core::collision::{player_feet_pos, CollisionWorld, COLLISION_SKIN};
    use kubi_core::coords::VoxelCoord;

    use crate::KubiClientCorePlugin;

    /// Headless sandbox app with a deterministic 1/60 s virtual clock so each
    /// `app.update()` advances exactly one `FixedUpdate` tick.
    fn sandbox_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins((
            TransformPlugin,
            StatesPlugin,
            KubiClientCorePlugin,
            LocalSandboxPlugin,
        ));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            Duration::from_secs_f32(1.0 / 60.0),
        ));
        app
    }

    fn read_player(app: &mut App) -> LocalPlayer {
        let world = app.world_mut();
        let mut query = world.query::<&LocalPlayer>();
        query.single(world).expect("one LocalPlayer").clone()
    }

    fn write_player(app: &mut App, f: impl FnOnce(&mut LocalPlayer)) {
        let world = app.world_mut();
        let mut query = world.query::<&mut LocalPlayer>();
        let mut player = query.single_mut(world).expect("one LocalPlayer");
        f(&mut player);
    }

    fn press_key(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
    }

    fn press_mouse(app: &mut App, button: MouseButton) {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(button);
    }

    fn release_all_input(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
    }

    /// The player AABB (skin-inset) must never overlap a solid voxel.
    fn assert_no_solid_overlap(app: &mut App) {
        let player = read_player(app);
        let world = app.world().resource::<ClientVoxelWorld>();
        let registry = app.world().resource::<SharedMaterialRegistry>();
        let view = ClientCollisionView {
            world,
            registry: &registry.0,
        };
        let min = world_pos_to_voxel(player.center - PLAYER_HALF_EXTENTS);
        let max = world_pos_to_voxel(player.center + PLAYER_HALF_EXTENTS);
        for vx in min.0.x..=max.0.x {
            for vy in min.0.y..=max.0.y {
                for vz in min.0.z..=max.0.z {
                    let voxel = VoxelCoord(IVec3::new(vx, vy, vz));
                    if player_overlaps_voxel(player.center, PLAYER_HALF_EXTENTS, voxel) {
                        assert!(
                            !view.is_voxel_solid(voxel),
                            "player AABB overlaps solid voxel {voxel:?} at {}",
                            player.center
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn sandbox_boots_with_player_and_spawn_columns() {
        let mut app = sandbox_app();
        app.update();

        let player = read_player(&mut app);
        assert_eq!(player.center.x, 4.0);
        assert_eq!(player.center.z, 4.0);

        // Spawn feet: 2 voxels + 12 m clearance above the terrain (or sea)
        // surface at (16, 16), minus at most one fixed tick of gravity fall.
        let expected_feet = {
            let generator = app.world().resource::<SharedWorldGenerator>();
            let surface = generator.0.surface_height_vy(16, 16).max(160) + 2 + 48;
            surface as f32 * VOXEL_SIZE_METERS
        };
        let feet_y = player_feet_pos(player.center).y;
        assert!(
            feet_y > expected_feet - 0.1 && feet_y <= expected_feet,
            "feet {feet_y} should start just above {expected_feet}"
        );
        assert_no_solid_overlap(&mut app);

        // The synchronous 3×3 spawn columns are fully loaded on frame 1.
        let world = app.world().resource::<ClientVoxelWorld>();
        for cx in -1..=1 {
            for cz in -1..=1 {
                for cy in world.min_cy..world.max_cy {
                    assert!(world.contains_chunk(ChunkCoord(IVec3::new(cx, cy, cz))));
                }
            }
        }
        assert!(world.chunk_count() >= 9 * (world.max_cy - world.min_cy) as usize);

        // Hotbar palette resolves in the planned order.
        let hotbar = app.world().resource::<HotbarMaterials>();
        assert_eq!(hotbar.0.len(), 11);
        let registry = app.world().resource::<SharedMaterialRegistry>();
        assert_eq!(hotbar.0[0].0, registry.0.id_by_name("stone").unwrap());
        assert_eq!(hotbar.0[10].1, "lantern");

        // The DDA target resource exists from frame 1.
        assert!(app.world().contains_resource::<TargetHit>());
    }

    #[test]
    fn player_settles_and_walks_on_terrain() {
        let mut app = sandbox_app();
        app.update();

        // Gravity settles the player onto solid terrain (or a lakebed).
        let mut grounded = false;
        for _ in 0..300 {
            app.update();
            if read_player(&mut app).grounded {
                grounded = true;
                break;
            }
        }
        assert!(grounded, "player must settle onto terrain within 5 s");
        assert_no_solid_overlap(&mut app);

        // Grounded and motionless: feet and velocity are stable tick to tick.
        let settled = read_player(&mut app);
        assert_eq!(settled.velocity.y, 0.0);
        app.update();
        let settled_again = read_player(&mut app);
        assert!(settled_again.grounded);
        let delta = (player_feet_pos(settled_again.center).y
            - player_feet_pos(settled.center).y)
            .abs();
        assert!(delta <= COLLISION_SKIN, "feet drifted {delta}");

        // Walking forward (yaw 0 -> -Z) stays on top of the terrain.
        let start = read_player(&mut app).center;
        press_key(&mut app, KeyCode::KeyW);
        for tick in 0..120 {
            app.update();
            if tick % 10 == 0 {
                assert_no_solid_overlap(&mut app);
            }
        }
        release_all_input(&mut app);
        let end = read_player(&mut app);
        assert_no_solid_overlap(&mut app);

        let walked = Vec2::new(end.center.x - start.x, end.center.z - start.z).length();
        assert!(walked > 0.25, "player should walk, moved {walked} m");
    }

    #[test]
    fn mine_and_place_across_chunk_border() {
        let mut app = sandbox_app();
        app.update();

        // Simulate a locked cursor: the render build gates click edits on
        // cursor lock, and the headless build has no cursor at all.
        app.world_mut().resource_mut::<CursorLockState>().locked = true;

        // Freeze the player mid-air in fly mode so the aim stays exact.
        write_player(&mut app, |player| {
            player.fly_mode = true;
            player.velocity = Vec3::ZERO;
            player.yaw = -std::f32::consts::FRAC_PI_2; // look toward +X
            player.pitch = -1.54; // nearly straight down
        });

        // Topmost solid voxel of the chunk-border column (31, *, 16).
        let vy_top = {
            let world = app.world().resource::<ClientVoxelWorld>();
            let registry = app.world().resource::<SharedMaterialRegistry>();
            let view = ClientCollisionView {
                world,
                registry: &registry.0,
            };
            (world.min_cy * 32..world.max_cy * 32)
                .rev()
                .find(|&vy| view.is_voxel_solid(VoxelCoord(IVec3::new(31, vy, 16))))
                .expect("a solid voxel in the border column")
        };
        let target = VoxelCoord(IVec3::new(31, vy_top, 16));
        let above = VoxelCoord(IVec3::new(31, vy_top + 1, 16));
        let over_above = VoxelCoord(IVec3::new(31, vy_top + 2, 16));

        // Hover 1 m above the voxel's top face, slightly -X of its center so
        // the pitched-down ray still lands inside the column.
        let voxel_top = (vy_top + 1) as f32 * VOXEL_SIZE_METERS;
        write_player(&mut app, |player| {
            player.center = Vec3::new(7.87, voxel_top + 1.0 + 0.90, 4.125);
        });
        app.update();
        let hit = app
            .world()
            .resource::<TargetHit>()
            .0
            .expect("DDA must target the border voxel");
        assert_eq!(hit.voxel, target);
        assert_eq!(hit.adjacent_voxel, above);

        // Right click places the selected hotbar material (stone) on top;
        // everything above the topmost solid is air or water, both legal.
        press_mouse(&mut app, MouseButton::Right);
        app.update();
        release_all_input(&mut app);
        let stone = app.world().resource::<HotbarMaterials>().0[0].0;
        let world = app.world().resource::<ClientVoxelWorld>();
        assert_eq!(world.get_voxel(above), Some(stone));

        // Sink the player so its AABB overlaps the next placement cell: a
        // solid placement overlapping the player must be rejected.
        write_player(&mut app, |player| {
            player.center = Vec3::new(7.87, over_above.0.y as f32 * VOXEL_SIZE_METERS + 0.90, 4.125);
        });
        {
            let player = read_player(&mut app);
            assert!(player_overlaps_voxel(
                player.center,
                PLAYER_HALF_EXTENTS,
                over_above
            ));
        }
        press_mouse(&mut app, MouseButton::Right);
        app.update();
        release_all_input(&mut app);
        let world = app.world().resource::<ClientVoxelWorld>();
        assert_eq!(
            world.get_voxel(over_above),
            Some(VoxelId::AIR),
            "placement overlapping the player AABB must be rejected"
        );

        // Left click now mines the placed stone. The border voxel (x == 31)
        // must mark BOTH touching chunks dirty and set `modified`.
        let cy = (vy_top + 1).div_euclid(32);
        let home_chunk = ChunkCoord(IVec3::new(0, cy, 0));
        let far_chunk = ChunkCoord(IVec3::new(1, cy, 0));
        let gen_before = {
            let world = app.world().resource::<ClientVoxelWorld>();
            (world.generation(home_chunk), world.generation(far_chunk))
        };
        press_mouse(&mut app, MouseButton::Left);
        app.update();
        release_all_input(&mut app);

        let world = app.world().resource::<ClientVoxelWorld>();
        assert_eq!(world.get_voxel(above), Some(VoxelId::AIR));
        assert_eq!(world.chunk_is_modified(home_chunk), Some(true));
        assert!(world.is_chunk_dirty(home_chunk));
        assert!(world.is_chunk_dirty(far_chunk));
        assert!(world.generation(home_chunk) > gen_before.0);
        assert!(world.generation(far_chunk) > gen_before.1);

        // Bedrock protection: from inside the bedrock layer the DDA start
        // voxel itself is bedrock, and bedrock survives the pickaxe.
        let bedrock_id = {
            let registry = app.world().resource::<SharedMaterialRegistry>();
            registry.0.id_by_name("bedrock").unwrap()
        };
        write_player(&mut app, |player| {
            player.center = Vec3::new(7.60, 0.2, 4.125);
        });
        app.update();
        let hit = app
            .world()
            .resource::<TargetHit>()
            .0
            .expect("DDA must start inside a bedrock voxel");
        assert_eq!(hit.voxel, VoxelCoord(IVec3::new(30, 3, 16)));
        press_mouse(&mut app, MouseButton::Left);
        app.update();
        release_all_input(&mut app);
        let world = app.world().resource::<ClientVoxelWorld>();
        assert_eq!(
            world.get_voxel(VoxelCoord(IVec3::new(30, 3, 16))),
            Some(bedrock_id),
            "bedrock must be unbreakable"
        );
    }
}
