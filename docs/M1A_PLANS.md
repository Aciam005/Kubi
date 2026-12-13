# Milestone M1a — Agent Execution Plans (Visual Voxel Sandbox Kernel)

> **Source Blueprint:** [docs/ARCHITECTURE.md](ARCHITECTURE.md) (Milestone `M1a` — Zero Networking) · **Agent Guardrails:** [AGENTS.md](../AGENTS.md)  
> **Target Tech Stack:** Rust (Edition 2024, `1.100+`, MSRV `1.97`) · Bevy `0.20.1` · `fastnoise-lite` `1.1` · `serde` `1.0` · `ron` `0.12` · `postcard` `1.2` · `lz4_flex` `0.14`  
> **Intended Executor:** Step-by-step autonomous coding agent. Read **Section 0** completely before starting **Plan 01**.

---

## 0. Agent Operating Rules & Global Guardrails

### 0.1 How You Must Execute This Document

1. **Execute strictly one plan at a time in order (`Plan 01` → `Plan 07`).** Do not skip ahead or combine plans.
2. **Never start `Plan N + 1` until every command in `Plan N`'s Verification Gate exits with code `0`.**
3. **Never weaken, delete, ignore (`#[ignore]`), or comment out a failing test assertion** to make `cargo test` pass. Fix the code bug instead.
4. **Keep `M1a` strictly zero-networking and zero-physics-crate:**
   * Do **NOT** add `lightyear` (`M1b`), `redb` (`M1c`), or `avian3d` (`M4`) to any `Cargo.toml` during `M1a`.
   * Do **NOT** add `.wesl` shaders yet (`M2`). `M1a` uses stock Bevy `StandardMaterial` with vertex colors.
5. **Inspect crate source before guessing if a compiler error confuses you:** If you hit a Bevy `0.20` or dependency trait/import error, run `cargo fetch` and inspect the installed source directly under `~/.cargo/registry/src/*/`.
6. **Do not put large buffers on the stack:** `32_768`-byte, `65_536`-byte, or `78_608`-byte arrays (`[u8; 32_768]`, `[VoxelId; 32_768]`, `[VoxelId; 39_304]`) inside `Box::new([...])` allocate on the stack first in debug builds and can cause stack overflows. Always allocate via `vec![fill; LEN].into_boxed_slice().try_into().unwrap()`.

### 0.2 Non-Negotiable Crate Dependency & Isolation Rules

| Crate | Allowed Dependencies in M1a | Strictly Forbidden Dependencies |
| --- | --- | --- |
| `kubi_core` | `bevy_math` (`0.20`, `features = ["serialize"]`), `bevy_ecs` (`0.20`), `bevy_app` (`0.20`), `bevy_reflect` (`0.20`), `fastnoise-lite` (`1.1`), `serde` (`1.0`, `features = ["derive"]`), `ron` (`0.12`), `postcard` (`1.2`, `default-features = false, features = ["use-std"]`), `lz4_flex` (`0.14`) | `bevy` (umbrella crate), `bevy_render`, `bevy_winit`, `bevy_pbr`, `bevy_audio`, `bevy_ui`, `avian3d`, `redb`, `kubi_server`, `kubi_client`, **and standalone `glam`** (import `Vec2, Vec3, Vec4, IVec3, UVec3, Quat` from `bevy_math` so there is never a duplicate `glam` version conflict!) |
| `kubi_server` | `kubi_core = { path = "../kubi_core" }`, headless `bevy = { version = "0.20", default-features = false, features = ["std", "async_executor", "multi_threaded", "bevy_log", "bevy_state"] }` | `bevy_render`, `bevy_winit`, `bevy_pbr`, `bevy_audio`, `bevy_ui`, `kubi_client`, `avian3d`, `redb` (added in `M1c`/`M4`) |
| `kubi_client` | `kubi_core = { path = "../kubi_core" }`, `bevy = { version = "0.20", default-features = false, features = ["std", "async_executor", "multi_threaded", "bevy_log", "bevy_state"] }` with `[features] default = ["render"]; render = ["bevy/3d", "bevy/ui"]` and `[[bin]] name = "kubi" required-features = ["render"]` | `kubi_server`, `avian3d`, `redb`. Also when `--no-default-features` is passed, `kubi_client` **must** have zero `bevy_render`, `bevy_winit`, or `bevy_pbr` dependencies |

> **CRITICAL CARGO FEATURE WARNING FOR BEVY `0.20.1`:**  
> `bevy_transform`, `bevy_time`, `bevy_tasks`, `bevy_ecs`, `bevy_app`, `bevy_input`, and `bevy_math` are **unconditional** dependencies of `bevy 0.20.1`. **`"bevy_transform"` is NOT a Cargo feature flag on `bevy 0.20.1`.** Adding `"bevy_transform"` to `bevy = { features = [...] }` will immediately fail Cargo resolution!

### 0.3 Verified Bevy `0.20.1` & Crate API Cheat Sheet (Anti-Hallucination Table)

Do **not** rely on memory from Bevy `0.14–0.18` or older crates. Use **only** the verified column below:

| Topic | Forbidden Legacy / Broken Code | Verified Working Bevy `0.20.1` / Crate Code |
| --- | --- | --- |
| **`postcard` allocation** | `postcard = "1"` without `use-std` (fails: `to_allocvec` missing) | `postcard = { version = "1.2", default-features = false, features = ["use-std"] }` → `postcard::to_allocvec(&val)`, `postcard::from_bytes(&bytes)` |
| **Serde on `Box<[T; 32_768]>`** | `#[derive(Serialize, Deserialize)]` directly on `ChunkVoxels` (`serde` only implements arrays up to `[T; 32]`) | Keep `ChunkVoxels` **un-derived**; convert to/from a private `#[derive(Serialize, Deserialize)] enum ChunkVoxelsWire` using `Vec<u8>` / `Vec<VoxelId>` and `vec.into_boxed_slice().try_into()` |
| **Bevy `features` list** | `features = ["bevy_transform", ...]` (Cargo error: unknown feature) | Omit `"bevy_transform"`; use `features = ["std", "async_executor", "multi_threaded", "bevy_log", "bevy_state"]` |
| **Ambient Lighting** | `commands.insert_resource(AmbientLight { ... })` (`AmbientLight` is a `Camera` component in `0.20`, not a `Resource`!) | `commands.insert_resource(GlobalAmbientLight { color: ..., brightness: 220.0, affects_lightmapped_meshes: true })` |
| **Sun Shadows** | `DirectionalLight { shadows_enabled: true, ..default() }` | `DirectionalLight { shadow_maps_enabled: true, illuminance: 18_000.0, ..default() }` |
| **Translucent `StandardMaterial`** | `StandardMaterial { alpha_mode: AlphaMode::Blend, depth_write_enabled: false, ..default() }` (no such field!) | `StandardMaterial { alpha_mode: AlphaMode::Blend, cull_mode: None, ..default() }` (`AlphaMode::Blend` automatically routes to `Transparent3d` with depth writes disabled) |
| **Wireframe Box Gizmo** | `gizmos.cuboid(transform, color)` | `gizmos.cube(transform, color)` |
| **UI Font Size** | `TextFont { font_size: 15.0, ..default() }` | `TextFont::from_font_size(bevy::text::FontSize::Px(15.0))` |
| **Cursor Lock / Grab** | `window.cursor.grab_mode = ...` or `window.cursor_options` (`CursorOptions` is a separate component on the `PrimaryWindow` entity!) | `Query<&mut CursorOptions, With<PrimaryWindow>>` (`use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};`) |
| **Mouse Motion / Scroll / Exit** | `EventReader<MouseMotion>` or `EventWriter<AppExit>` | Resources `Res<AccumulatedMouseMotion>` and `Res<AccumulatedMouseScroll>` (`use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};`), and `MessageWriter<AppExit>` / `MessageReader<T>` |
| **Spawning 3D Meshes** | `PbrBundle { mesh, material, transform, .. }` | `(Mesh3d(mesh_handle), MeshMaterial3d(mat_handle), Transform::from_translation(origin))` |
| **Mesh & Task Imports** | `bevy::render::mesh::*` or `futures_lite::future::poll_once` | `use bevy::{asset::RenderAssetUsages, mesh::{Indices, Mesh, PrimitiveTopology}};` and `use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};` |
| **RON Fixed-Size Array Fields** | `albedo: [0.0, 0.0, 0.0, 0.0]` (serde's `deserialize_tuple` requires `(` in ron `0.12.3`; fails with `ExpectedStructLike`) | `albedo: (0.0, 0.0, 0.0, 0.0)` RON tuple syntax for `[f32; N]` fields |

### 0.4 Milestone M1a Plan Dependency Roadmap (`Plan 01` – `Plan 07`)

| Plan | Title | Files Created / Modified | Verification Gate |
| --- | --- | --- | --- |
| **Plan 01** | Workspace Scaffold, Fast Cargo Profiles & Headless Crate Boundaries | `Cargo.toml`, `crates/kubi_core/{Cargo.toml,src/lib.rs}`, `crates/kubi_server/{Cargo.toml,src/lib.rs,src/main.rs}`, `crates/kubi_client/{Cargo.toml,src/lib.rs,src/main.rs}` | `cargo check --workspace --all-targets`, `cargo test --workspace`, `cargo run -p kubi_server -- --once`, and `cargo tree` isolation checks |
| **Plan 02** | Coordinate System & Data-Driven Material Registry | `assets/materials.ron`, `crates/kubi_core/src/{coords.rs,materials.rs,lib.rs}` | `cargo test -p kubi_core` (Test Suite #1: coordinate boundaries, `32,768` bijection, material registry validation & FNV-1a hash) |
| **Plan 03** | Plain-Array Palette Chunks, Versioned LZ4 Codec & `25 cm` Noise Worldgen | `crates/kubi_core/src/{chunk.rs,worldgen.rs,lib.rs}` | `cargo test -p kubi_core` (Test Suite #2: palette promotion/compaction, tombstone `modified`, versioned LZ4 codec, deterministic worldgen) |
| **Plan 04** | Readable `34³` 2-Pass Greedy Mesher & Geometric Invariant Tests | `crates/kubi_core/src/{mesher.rs,lib.rs}` | `cargo test -p kubi_core` (Test Suite #3: exact area conservation, outward CCW winding, zero opaque-translucent Z-fight, opaque-only AO) |
| **Plan 05** | Voxel DDA Raycast & 3-Phase Swept-AABB Character Physics | `crates/kubi_core/src/{raycast.rs,collision.rs,lib.rs}` | `cargo test -p kubi_core` (Test Suite #4: DDA raycast + 0.25m/0.50m step-up, 0.75m wall block, low ceiling, airborne brush, unloaded freeze/solidity) |
| **Plan 06** | Headless `ClientVoxelWorld` & Async Bevy `0.20` Chunk Renderer | `crates/kubi_client/src/{lib.rs,world.rs,render/{mod.rs,materials.rs,mesh_tasks.rs}}` | `cargo test -p kubi_client --no-default-features`, `cargo test -p kubi_client`, `cargo check --workspace --all-targets` |
| **Plan 07** | Single-Process Playable Sandbox Preview, Controls, Sunlit Scene, Gizmo & HUD | `crates/kubi_client/src/{sandbox.rs,lib.rs,main.rs,render/{mod.rs,scene.rs,hud.rs}}` | `cargo test --workspace`, `cargo test -p kubi_client --no-default-features`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace`, `cargo tree` checks, and `kubi` verification |

---

## Plan 01: Workspace Scaffold, Fast Cargo Profiles & Headless Crate Boundaries

### Goal
Create the 3-crate Cargo workspace (`kubi_core`, `kubi_server`, `kubi_client`) with mandatory dev optimization profiles (`opt-level = 1` for workspace, `opt-level = 3` for dependencies), a working headless `kubi_server` binary, a `render`-gated `kubi` client binary, and verified crate-isolation boundaries.

### Step-by-Step Instructions

#### Step 1.1: Check Linux System Dependencies (Skip on macOS/Windows)
On Ubuntu/Debian Linux, `bevy/3d` compiles `x11`, `wayland`, and `udev` bindings. Check if the required development headers are installed:
```bash
pkg-config --exists libudev wayland-client xkbcommon x11 xcursor xi xrandr || echo "MISSING_DEPS"
```
If `"MISSING_DEPS"` prints, install them (plus `lld` for faster linking):
```bash
sudo apt-get update && sudo apt-get install -y pkg-config libudev-dev libwayland-dev libxkbcommon-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev lld
```
*(Note: `libasound2-dev` is not needed in M1a because `render` enables `bevy/3d` and `bevy/ui`, omitting `bevy/audio`.)*

#### Step 1.2: Create Root `Cargo.toml`
Write `/Cargo.toml`:
```toml
[workspace]
resolver = "3"
members = [
    "crates/kubi_core",
    "crates/kubi_server",
    "crates/kubi_client",
]

[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.97"
license = "MIT"

[workspace.dependencies]
bevy = { version = "0.20", default-features = false }
bevy_app = "0.20"
bevy_ecs = "0.20"
bevy_math = { version = "0.20", features = ["serialize"] }
bevy_reflect = "0.20"
fastnoise-lite = "1.1"
lz4_flex = "0.14"
postcard = { version = "1.2", default-features = false, features = ["use-std"] }
ron = "0.12"
serde = { version = "1.0", features = ["derive"] }

# Mandatory day-one optimization profile:
# Keeps incremental workspace edits fast (~3s) while running noise worldgen,
# greedy meshing, and Bevy ECS at full optimization (60-120+ FPS).
[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 3
```
*(Optional on Linux: if `lld` is installed, you may also create `.cargo/config.toml` with `[target.x86_64-unknown-linux-gnu]` and `rustflags = ["-C", "link-arg=-fuse-ld=lld"]`, though do not require it if `clang` is missing.)*

#### Step 1.3: Create `crates/kubi_core`
Write `crates/kubi_core/Cargo.toml`:
```toml
[package]
name = "kubi_core"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[dependencies]
bevy_app.workspace = true
bevy_ecs.workspace = true
bevy_math.workspace = true
bevy_reflect.workspace = true
fastnoise-lite.workspace = true
lz4_flex.workspace = true
postcard.workspace = true
ron.workspace = true
serde.workspace = true
```

Write `crates/kubi_core/src/lib.rs`:
```rust
use bevy_app::prelude::*;

pub struct KubiCorePlugin;

impl Plugin for KubiCorePlugin {
    fn build(&self, _app: &mut App) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_plugin_builds_headless() {
        let mut app = App::new();
        app.add_plugins(KubiCorePlugin);
        app.update();
    }
}
```

#### Step 1.4: Create `crates/kubi_server`
Write `crates/kubi_server/Cargo.toml`:
```toml
[package]
name = "kubi_server"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[[bin]]
name = "kubi_server"
path = "src/main.rs"

[dependencies]
kubi_core = { path = "../kubi_core" }
bevy = { workspace = true, features = ["std", "async_executor", "multi_threaded", "bevy_log", "bevy_state"] }
```

Write `crates/kubi_server/src/lib.rs`:
```rust
use bevy::prelude::*;
use kubi_core::KubiCorePlugin;

pub struct KubiServerPlugin;

impl Plugin for KubiServerPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<KubiCorePlugin>() {
            app.add_plugins(KubiCorePlugin);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_plugin_runs_headless_tick() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, KubiServerPlugin));
        app.update();
    }
}
```

Write `crates/kubi_server/src/main.rs` supporting `--once` for automated smoke tests and `4 ms` loop pacing otherwise (note `TransformPlugin` and `StatesPlugin` paths in Bevy `0.20.1`):
```rust
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use kubi_server::KubiServerPlugin;

fn main() {
    let run_once = std::env::args().any(|arg| arg == "--once");

    let mut app = App::new();
    if run_once {
        app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_once()));
    } else {
        app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(
            Duration::from_millis(4),
        )));
    }

    app.add_plugins((
        LogPlugin::default(),
        TransformPlugin,
        StatesPlugin,
        KubiServerPlugin,
    ));

    app.run();
}
```

#### Step 1.5: Create `crates/kubi_client`
Write `crates/kubi_client/Cargo.toml`:
```toml
[package]
name = "kubi_client"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[features]
default = ["render"]
render = ["bevy/3d", "bevy/ui"]

[[bin]]
name = "kubi"
path = "src/main.rs"
required-features = ["render"]

[dependencies]
kubi_core = { path = "../kubi_core" }
bevy = { workspace = true, features = ["std", "async_executor", "multi_threaded", "bevy_log", "bevy_state"] }
```

Write `crates/kubi_client/src/lib.rs`:
```rust
use bevy::prelude::*;
use kubi_core::KubiCorePlugin;

pub struct KubiClientCorePlugin;

impl Plugin for KubiClientCorePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<KubiCorePlugin>() {
            app.add_plugins(KubiCorePlugin);
        }
    }
}

#[cfg(feature = "render")]
pub struct KubiClientRenderPlugin;

#[cfg(feature = "render")]
impl Plugin for KubiClientRenderPlugin {
    fn build(&self, _app: &mut App) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_core_plugin_runs_headless() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, KubiClientCorePlugin));
        app.update();
    }
}
```

Write `crates/kubi_client/src/main.rs`:
```rust
use bevy::prelude::*;
use kubi_client::{KubiClientCorePlugin, KubiClientRenderPlugin};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Kubi (M1a)".into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((KubiClientCorePlugin, KubiClientRenderPlugin))
        .run();
}
```

### Common Mistakes to Avoid
* **Do NOT** put `"bevy_transform"` inside `bevy = { features = [...] }` — it does not exist as a feature in `bevy 0.20.1`.
* **Do NOT** depend on `glam` directly in `kubi_core` — always use `bevy_math::{IVec3, UVec3, Vec3, ...}`.
* **Do NOT** omit `required-features = ["render"]` on `[[bin]] name = "kubi"` — otherwise `cargo test -p kubi_client --no-default-features` will fail trying to compile `main.rs` with `DefaultPlugins`.

### Verification Gate (ALL Must Pass Before Plan 02)
Run in repository root:
```bash
cargo check --workspace --all-targets
cargo test --workspace
cargo test -p kubi_client --no-default-features
cargo run -p kubi_server -- --once
! cargo tree -p kubi_core | grep -E "bevy_render|bevy_winit|bevy_pbr|bevy_audio|bevy_ui|kubi_server|kubi_client"
! cargo tree -p kubi_server | grep -E "bevy_render|bevy_winit|bevy_pbr|bevy_audio|bevy_ui|kubi_client"
! cargo tree -p kubi_client | grep -E "kubi_server"
! cargo tree -p kubi_client --no-default-features | grep -E "bevy_render|bevy_winit|bevy_pbr"
```
*(Expected: every command exits `0`; every `! cargo tree ...` check finds zero matches.)*

---

## Plan 02: Coordinate System & Data-Driven Material Registry

### Goal
Implement negative-safe `25 cm` coordinate conversions, Y-contiguous chunk linear indexing, `assets/materials.ron`, and `MaterialRegistry` with deterministic `manifest_hash()` and **Test Suite #1**.

### Step-by-Step Instructions

#### Step 2.1: Create `crates/kubi_core/src/coords.rs`
Implement the following exact constants, newtypes, and functions using `bevy_math::{IVec3, UVec3, Vec3}`:

1. **Constants:**
   * `pub const VOXEL_SIZE_METERS: f32 = 0.25;`
   * `pub const VOXELS_PER_METER: f32 = 4.0;`
   * `pub const CHUNK_SIZE: u32 = 32;`
   * `pub const CHUNK_SIZE_I32: i32 = 32;`
   * `pub const CHUNK_SIZE_USIZE: usize = 32;`
   * `pub const CHUNK_VOLUME: usize = 32_768;`
   * `pub const CHUNK_SIZE_METERS: f32 = 8.0;`
   * `pub const DEFAULT_MIN_CY: i32 = 0;`
   * `pub const DEFAULT_MAX_CY: i32 = 32;`
2. **Coordinate Newtypes:**
   ```rust
   #[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
   pub struct VoxelCoord(pub IVec3);

   #[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
   pub struct ChunkCoord(pub IVec3);

   #[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
   pub struct LocalVoxelCoord(pub UVec3);
   ```
3. **Negative-Coordinate-Safe Conversions (NEVER use `/`, `%`, or `as i32` truncation on floats):**
   ```rust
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
   ```
4. **X-Major, Z-Middle, Y-Contiguous (`stride = 1`) Linear Indexing:**
   ```rust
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
   ```
   > **Strict Rule:** Never replace `debug_assert!` bounds checks with silent bit-wrapping masks on `x, y, z`.

#### Step 2.2: Create `assets/materials.ron`
Write `/assets/materials.ron` as a RON list `[ ... ]` with IDs `0..=13`. Use bare integer IDs (enabled by `#[serde(transparent)]` on `VoxelId` below):
```ron
[
    (
        id: 0,
        name: "air",
        opacity: Empty,
        albedo: [0.0, 0.0, 0.0, 0.0],
        roughness: 1.0,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 0.0,
        hardness: 0.0,
        blast_resistance: 0.0,
        structural_strength: 0.0,
        sound_group: "none",
    ),
    (
        id: 1,
        name: "bedrock",
        opacity: Opaque,
        albedo: [0.16, 0.16, 0.18, 1.0],
        roughness: 0.95,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 5000.0,
        hardness: 999.0,
        blast_resistance: 999.0,
        structural_strength: 0.0,
        sound_group: "stone",
    ),
    (
        id: 2,
        name: "stone",
        opacity: Opaque,
        albedo: [0.46, 0.48, 0.50, 1.0],
        roughness: 0.88,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 2400.0,
        hardness: 1.5,
        blast_resistance: 6.0,
        structural_strength: 1.0,
        sound_group: "stone",
    ),
    (
        id: 3,
        name: "dirt",
        opacity: Opaque,
        albedo: [0.42, 0.28, 0.17, 1.0],
        roughness: 0.92,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 1500.0,
        hardness: 0.6,
        blast_resistance: 1.5,
        structural_strength: 0.6,
        sound_group: "dirt",
    ),
    (
        id: 4,
        name: "grass",
        opacity: Opaque,
        albedo: [0.27, 0.58, 0.22, 1.0],
        roughness: 0.85,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 1450.0,
        hardness: 0.6,
        blast_resistance: 1.5,
        structural_strength: 0.6,
        sound_group: "dirt",
    ),
    (
        id: 5,
        name: "sand",
        opacity: Opaque,
        albedo: [0.84, 0.77, 0.53, 1.0],
        roughness: 0.90,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 1600.0,
        hardness: 0.5,
        blast_resistance: 1.2,
        structural_strength: 0.4,
        sound_group: "dirt",
    ),
    (
        id: 6,
        name: "wood_trunk",
        opacity: Opaque,
        albedo: [0.36, 0.23, 0.13, 1.0],
        roughness: 0.82,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 750.0,
        hardness: 1.0,
        blast_resistance: 2.5,
        structural_strength: 0.9,
        sound_group: "wood",
    ),
    (
        id: 7,
        name: "leaves",
        opacity: Opaque,
        albedo: [0.18, 0.46, 0.17, 1.0],
        roughness: 0.80,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 300.0,
        hardness: 0.25,
        blast_resistance: 0.5,
        structural_strength: 0.2,
        sound_group: "dirt",
    ),
    (
        id: 8,
        name: "planks",
        opacity: Opaque,
        albedo: [0.64, 0.46, 0.26, 1.0],
        roughness: 0.75,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 680.0,
        hardness: 0.9,
        blast_resistance: 2.2,
        structural_strength: 0.85,
        sound_group: "wood",
    ),
    (
        id: 9,
        name: "brick",
        opacity: Opaque,
        albedo: [0.62, 0.25, 0.20, 1.0],
        roughness: 0.82,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 2100.0,
        hardness: 1.6,
        blast_resistance: 6.5,
        structural_strength: 1.0,
        sound_group: "stone",
    ),
    (
        id: 10,
        name: "water",
        opacity: Translucent,
        albedo: [0.10, 0.42, 0.78, 0.65],
        roughness: 0.10,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 1000.0,
        hardness: 0.0,
        blast_resistance: 100.0,
        structural_strength: 0.0,
        sound_group: "water",
    ),
    (
        id: 11,
        name: "glass",
        opacity: Translucent,
        albedo: [0.85, 0.94, 0.98, 0.35],
        roughness: 0.08,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 2500.0,
        hardness: 0.4,
        blast_resistance: 0.5,
        structural_strength: 0.4,
        sound_group: "glass",
    ),
    (
        id: 12,
        name: "ice",
        opacity: Translucent,
        albedo: [0.68, 0.88, 0.98, 0.75],
        roughness: 0.15,
        metallic: 0.0,
        emissive: [0.0, 0.0, 0.0],
        density: 917.0,
        hardness: 0.5,
        blast_resistance: 0.8,
        structural_strength: 0.5,
        sound_group: "glass",
    ),
    (
        id: 13,
        name: "lantern",
        opacity: Opaque,
        albedo: [0.95, 0.78, 0.38, 1.0],
        roughness: 0.40,
        metallic: 0.2,
        emissive: [4.0, 2.8, 1.2],
        density: 1800.0,
        hardness: 0.5,
        blast_resistance: 1.0,
        structural_strength: 0.6,
        sound_group: "glass",
    ),
]
```

#### Step 2.3: Create `crates/kubi_core/src/materials.rs`
Implement:
1. **`VoxelId` & `Opacity` & `MaterialDef`:**
   ```rust
   #[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
   #[serde(transparent)]
   pub struct VoxelId(pub u16);

   impl VoxelId {
       pub const AIR: Self = Self(0);
   }

   #[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
   pub enum Opacity {
       Empty,
       Opaque,
       Translucent,
   }

   #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
   pub struct MaterialDef {
       pub id: VoxelId,
       pub name: String,
       pub opacity: Opacity,
       pub albedo: [f32; 4],
       pub roughness: f32,
       pub metallic: f32,
       pub emissive: [f32; 3],
       pub density: f32,
       pub hardness: f32,
       pub blast_resistance: f32,
       pub structural_strength: f32,
       pub sound_group: String,
   }

   impl MaterialDef {
       /// Air and non-solid fluids (e.g. Water with `hardness == 0.0`) are non-solid;
       /// Opaque blocks, Glass, and Ice are solid for player collision & raycasting.
       #[inline]
       pub fn is_solid(&self) -> bool {
           match self.opacity {
               Opacity::Empty => false,
               Opacity::Opaque => true,
               Opacity::Translucent => self.hardness > 0.0,
           }
       }

       #[inline]
       pub fn is_targetable(&self) -> bool {
           self.is_solid()
       }
   }
   ```
2. **Embedded Fallback & File Loading:**
   * `pub const BUILTIN_MATERIALS_RON: &str = include_str!("../../../assets/materials.ron");`
   * `MaterialRegistryError` enum (`Io(std::io::Error)`, `Ron(ron::error::SpannedError)`, `MissingAir`, `InvalidAirOpacity`, `DuplicateId(VoxelId)`, `DuplicateName(String)`) implementing `Display` and `std::error::Error`.
   * `MaterialRegistry` holding:
     * `defs: Vec<MaterialDef>` (sorted by `def.id` ascending)
     * `by_id: Vec<Option<MaterialDef>>` (indexed by `id.0 as usize`, `len = max_id + 1`)
     * `by_name: HashMap<String, VoxelId>`
   * Validation inside `MaterialRegistry::from_defs(defs: Vec<MaterialDef>) -> Result<Self, MaterialRegistryError>`:
     * Reject duplicate `def.id` and duplicate `def.name`.
     * Verify `VoxelId::AIR` (`0`) exists and has `opacity == Opacity::Empty`.
     * Populate `by_id` and `by_name`, store `defs` sorted by `id.0`.
   * Methods:
     * `from_ron_str(src: &str) -> Result<Self, MaterialRegistryError>`
     * `load_from_path(path: impl AsRef<Path>) -> Result<Self, MaterialRegistryError>`
     * `load_default() -> Result<Self, MaterialRegistryError>`: tries `"assets/materials.ron"` if `Path::new("assets/materials.ron").exists()`, otherwise parses `BUILTIN_MATERIALS_RON` (so `cargo test -p kubi_core` works even when Cargo sets CWD to `crates/kubi_core/`).
     * `get(&self, id: VoxelId) -> &MaterialDef`: fast `O(1)` slice lookup returning `&AIR` if `id` is out of range or `None` in `by_id`.
     * `try_get(&self, id: VoxelId) -> Option<&MaterialDef>`
     * `id_by_name(&self, name: &str) -> Option<VoxelId>`
     * `iter(&self) -> &[MaterialDef]`
     * `manifest_hash(&self) -> u64`: serialize `self.defs` (sorted by `id`) using `postcard::to_allocvec(&self.defs)` and compute a deterministic **64-bit FNV-1a** hash:
       ```rust
       let bytes = postcard::to_allocvec(&self.defs).expect("MaterialDef serialization");
       let mut hash: u64 = 0xcbf29ce484222325;
       for b in bytes {
           hash ^= b as u64;
           hash = hash.wrapping_mul(0x100000001b3);
       }
       hash
       ```
       **NEVER** use `std::collections::hash_map::DefaultHasher` (unstable across Rust toolchains).

#### Step 2.4: Wire Modules in `crates/kubi_core/src/lib.rs`
Add `pub mod coords;` and `pub mod materials;`.

#### Step 2.5: Required Unit Tests (Test Suite #1)
Add unit tests covering:
1. `world_pos_to_voxel` negative and positive boundaries: `0.0 -> 0`, `0.2499 -> 0`, `0.25 -> 1`, `-0.0001 -> -1`, `-0.25 -> -1`, `-0.2501 -> -2` across X, Y, Z.
2. `voxel_to_chunk_and_local` and `chunk_and_local_to_voxel` round-trip across every combination of `[-65, -64, -33, -32, -31, -1, 0, 1, 31, 32, 33, 63, 64]`, explicitly checking `-1 -> (Chunk(-1), Local(31))` and `-33 -> (Chunk(-2), Local(31))`.
3. Exhaustive `0..32_768` bijection test for `local_index` ↔ `index_to_local`, plus verifying `local_index(x, y + 1, z) == local_index(x, y, z) + 1` (Y-contiguous `stride = 1`).
4. `MaterialRegistry::load_default()` succeeds, `water` has `is_solid() == false`, `glass`/`ice`/`stone` have `is_solid() == true`, `bedrock` has `structural_strength == 0.0`, duplicate ID / missing `AIR` / non-empty `AIR` fail cleanly, and `manifest_hash()` is deterministic across two independent loads.

### Verification Gate (ALL Must Pass Before Plan 03)
```bash
cargo test -p kubi_core
cargo check --workspace --all-targets
```

---

## Plan 03: Plain-Array Palette Chunks, Versioned LZ4 Codec & `25 cm` Noise Worldgen

### Goal
Implement `ChunkVoxels` (`Uniform`/`Palette8`/`Direct16`), `ChunkData` (with `modified` tombstone preservation), versioned `ChunkCodec` (`CHUNK_CODEC_V1` + `postcard` + `lz4_flex`), deterministic `25 cm` `WorldGenerator` with zero-allocation `Uniform` fast-paths and cross-chunk trees, and **Test Suite #2**.

### Step-by-Step Instructions

#### Step 3.1: Create `crates/kubi_core/src/chunk.rs`
1. **Heap-Direct Array Allocators (No Stack Overflow):**
   ```rust
   fn alloc_box_u8(fill: u8) -> Box<[u8; CHUNK_VOLUME]> {
       vec![fill; CHUNK_VOLUME]
           .into_boxed_slice()
           .try_into()
           .expect("CHUNK_VOLUME match")
   }

   fn alloc_box_voxels(fill: VoxelId) -> Box<[VoxelId; CHUNK_VOLUME]> {
       vec![fill; CHUNK_VOLUME]
           .into_boxed_slice()
           .try_into()
           .expect("CHUNK_VOLUME match")
   }
   ```
2. **`ChunkVoxels` Enum & Operations:**
   ```rust
   #[derive(Clone, Debug, PartialEq, Eq)]
   pub enum ChunkVoxels {
       Uniform(VoxelId),
       Palette8 {
           palette: Vec<VoxelId>,
           indices: Box<[u8; CHUNK_VOLUME]>,
       },
       Direct16(Box<[VoxelId; CHUNK_VOLUME]>),
   }
   ```
   Implement:
   * `pub fn new_uniform(id: VoxelId) -> Self { Self::Uniform(id) }`
   * `pub fn get(&self, x: u32, y: u32, z: u32) -> VoxelId` -> calls `self.get_by_index(local_index(x, y, z))`
   * `pub fn get_by_index(&self, idx: usize) -> VoxelId`
   * `pub fn set(&mut self, x: u32, y: u32, z: u32, id: VoxelId) -> bool` (calls `set_by_index(local_index(x, y, z), id)`):
     * `Uniform(old)`: if `*old == id` return `false`. Otherwise allocate `indices = alloc_box_u8(0)`, set `indices[idx] = 1`, replace `*self` with `Palette8 { palette: vec![*old, id], indices }`, return `true`.
     * `Palette8 { palette, indices }`:
       * `let cur = palette[indices[idx] as usize]; if cur == id { return false; }`
       * If `id` is already at position `p` in `palette`, set `indices[idx] = p as u8; return true;`.
       * If `palette.len() < 256`, push `id`, set `indices[idx] = (palette.len() - 1) as u8; return true;`.
       * Otherwise (`palette.len() == 256`), promote to `Direct16`: allocate `direct = alloc_box_voxels(VoxelId::AIR)`, fill `direct[i] = palette[indices[i] as usize]` for `i in 0..CHUNK_VOLUME`, set `direct[idx] = id`, replace `*self = Self::Direct16(direct)`, return `true`.
     * `Direct16(arr)`: if `arr[idx] == id` return `false`; else `arr[idx] = id; return true;`.
   * `pub fn fill_y_column(&mut self, x: u32, z: u32, slice_y0_to_31: &[VoxelId; CHUNK_SIZE_USIZE])` (optional fast helper for worldgen using contiguous `local_index(x, 0, z)..+32`).
   * `pub fn compact(&mut self)`:
     * If `Uniform(_)` -> return immediately.
     * For `Palette8 { palette, indices }`: scan `indices[0..CHUNK_VOLUME]` marking which palette slots are used; collect unique used `VoxelId`s (at most `256`).
       * If `unique.len() == 1`, `*self = ChunkVoxels::Uniform(unique[0]); return;`.
       * If `unique.len() < palette.len()`, build remap table `old_to_new: [u8; 256]` and rewrite `indices` in-place with `*palette = new_palette`.
     * For `Direct16(arr)`: collect unique `VoxelId`s into `new_palette: Vec<VoxelId>` and `map: HashMap<VoxelId, u8>` (stopping if `new_palette.len() > 256`, in which case keep `Direct16`!).
       * If `new_palette.len() == 1`, `*self = ChunkVoxels::Uniform(new_palette[0]);`.
       * If `2..=256`, allocate `indices = alloc_box_u8(0)`, map each voxel, and replace `*self = ChunkVoxels::Palette8 { palette: new_palette, indices }`.
3. **`ChunkData` Struct:**
   ```rust
   #[derive(Clone, Debug, PartialEq, Eq)]
   pub struct ChunkData {
       pub voxels: ChunkVoxels,
       pub modified: bool,
   }
   ```
   * `pub fn new_generated(voxels: ChunkVoxels) -> Self { Self { voxels, modified: false } }`
   * `pub fn set_voxel(&mut self, x: u32, y: u32, z: u32, id: VoxelId) -> bool`: if `self.voxels.set(x, y, z, id)` is `true`, sets `self.modified = true` and returns `true`.
   * `pub fn compact(&mut self)`: calls `self.voxels.compact()` **without modifying `self.modified`**. (A chunk mined from stone to all air stays `modified == true` as a persistence tombstone!)
4. **Versioned `ChunkCodec` (`CHUNK_CODEC_V1 = 1`):**
   * `pub const CHUNK_CODEC_V1: u8 = 1;`
   * Private `#[derive(Serialize, Deserialize)] enum ChunkVoxelsWire<'a>` (or owned `ChunkVoxelsWire` with `Vec<u8>` / `Vec<VoxelId>`).
   * `ChunkCodec::encode(voxels: &ChunkVoxels) -> Result<Vec<u8>, ChunkCodecError>`:
     1. Convert `voxels` to `ChunkVoxelsWire`.
     2. Serialize with `postcard::to_allocvec(&wire)`.
     3. Compress with `lz4_flex::compress_prepend_size(&postcard_bytes)`.
     4. Return `[CHUNK_CODEC_V1]` prepended to `compressed`.
   * `ChunkCodec::decode(bytes: &[u8]) -> Result<ChunkVoxels, ChunkCodecError>`:
     1. Check `bytes.split_first()` -> `EmptyInput` if empty.
     2. Check `version == CHUNK_CODEC_V1` -> `UnsupportedVersion(version)` otherwise.
     3. Decompress with `lz4_flex::decompress_size_prepended(payload)`.
     4. Deserialize `ChunkVoxelsWire` with `postcard::from_bytes(&postcard_bytes)`.
     5. Validate `Palette8`: `!palette.is_empty() && palette.len() <= 256`, `indices.len() == CHUNK_VOLUME`, and every `*idx as usize < palette.len()`.
     6. Validate `Direct16`: `vec.len() == CHUNK_VOLUME`.
     7. Convert `Vec` directly into `Box<[T; CHUNK_VOLUME]>` via `.into_boxed_slice().try_into()` (returning `InvalidPayload` if any check fails — never panic on corrupt data!).

#### Step 3.2: Create `crates/kubi_core/src/worldgen.rs`
1. **Config & Resolved Palette:**
   ```rust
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
   ```
   Resolve `WorldGenPalette` once from `&MaterialRegistry` using `id_by_name(...)`: `bedrock`, `stone`, `dirt`, `grass`, `sand`, `water`, `wood_trunk`, `leaves`.
2. **Noise Setup (`fastnoise-lite` `1.1`):**
   * `continental`: `FastNoiseLite::with_seed(config.seed)`, `NoiseType::OpenSimplex2`, `FractalType::FBm`, `octaves: 4`, `frequency: 0.008`, `lacunarity: 2.0`, `gain: 0.5`.
   * `detail`: `FastNoiseLite::with_seed(config.seed.wrapping_add(1337))`, `NoiseType::OpenSimplex2`, `FractalType::FBm`, `octaves: 2`, `frequency: 0.032`.
   * `surface_height_vy(&self, vx: i32, vz: i32) -> i32`:
     Sample strictly in **world meters** (`wx = vx as f32 * VOXEL_SIZE_METERS`, `wz = vz as f32 * VOXEL_SIZE_METERS`):
     ```rust
     let base = self.continental.get_noise_2d(wx, wz); // ~[-1, 1]
     let fine = self.detail.get_noise_2d(wx, wz);      // ~[-1, 1]
     let meters = 44.0 + base * 16.0 + fine * 3.5;     // ~[24.5 m .. 63.5 m] -> vy ~[98 .. 254]
     (meters / VOXEL_SIZE_METERS).round().clamp(12.0, 960.0) as i32
     ```
3. **Deterministic Cross-Chunk Trees + Zero-Allocation `Uniform` Fast-Paths:**
   * Tree grid: divide the horizontal `VoxelCoord` `(vx, vz)` plane into `16 × 16`-voxel cells (`cell_x = vx.div_euclid(16)`, `cell_z = vz.div_euclid(16)`).
   * Deterministic integer hash of `(seed, cell_x, cell_z)` decides if that cell spawns a tree (~15% chance) and picks trunk height (`16..=22` voxels = `4.0..5.5 m`) and local offset `(4..12, 4..12)` inside the cell so the canopy stays within an `8`-voxel radius of the cell center. Only spawn if `surface_height_vy(trunk_vx, trunk_vz) > sea_level_vy + 6` (not underwater or on wet sand).
   * In `generate_chunk(&self, coord: ChunkCoord) -> ChunkData`:
     * If `coord.0.y < config.min_cy`: return `ChunkData::new_generated(ChunkVoxels::Uniform(palette.bedrock))`.
     * If `coord.0.y >= config.max_cy`: return `ChunkData::new_generated(ChunkVoxels::Uniform(VoxelId::AIR))`.
     * Compute `heights: [i32; 32 * 32]`, tracking `min_surface` and `max_surface`.
     * Let `chunk_min_vy = coord.0.y * CHUNK_SIZE_I32`, `chunk_max_vy = chunk_min_vy + CHUNK_SIZE_I32 - 1`.
     * Max possible tree height above terrain is `28` voxels (`7 m`):
       * If `chunk_min_vy > max_surface.max(config.sea_level_vy) + 28`: return `ChunkData::new_generated(ChunkVoxels::Uniform(VoxelId::AIR))` (**0 heap bytes**!).
       * If `chunk_min_vy >= 4 && chunk_max_vy < min_surface - 12`: return `ChunkData::new_generated(ChunkVoxels::Uniform(palette.stone))` (**0 heap bytes**!).
     * Otherwise populate `ChunkVoxels` column-by-column (`lx in 0..32`, `lz in 0..32`, `ly in 0..32` using strata: `vy < 4 -> bedrock`, `vy < surface - 12 -> stone`, `vy < surface -> sand/dirt`, `vy == surface -> sand/grass`, `surface < vy <= sea_level_vy -> water`, else `AIR`), stamp any trees whose `cell_x/cell_z` bounding box overlaps `[chunk_min_vx..=chunk_max_vx, chunk_min_vz..=chunk_max_vz]` (clipping trunks `2×2` and spherical/rounded leaf canopies cleanly to local `0..32` bounds, only replacing `AIR` voxels so trunks never overwrite terrain strata below root), then call `voxels.compact()` and return `ChunkData::new_generated(voxels)`.

#### Step 3.3: Wire Modules in `crates/kubi_core/src/lib.rs`
Add `pub mod chunk;` and `pub mod worldgen;`.

#### Step 3.4: Required Unit Tests (Test Suite #2 + Worldgen)
Add tests covering:
1. `Uniform(AIR)` → `Palette8` → `Direct16` (inserting `257` distinct `VoxelId(0..=256)`) → overwriting all voxels back to `VoxelId::AIR` → `compact()` collapses back to `ChunkVoxels::Uniform(VoxelId::AIR)` while `ChunkData.modified` **remains `true`**.
2. `Direct16` → `Palette8` compaction when distinct voxels drop from `257` down to `10`.
3. `ChunkCodec::encode` / `decode` round-trip fidelity for `Uniform`, `Palette8`, and `Direct16`; verifies `encoded[0] == CHUNK_CODEC_V1`; verifies `decode(&[])`, `decode(&[0, 1, 2])`, `decode(&[2, 1, 2])`, and corrupted LZ4 payloads return `Err(...)` without panicking.
4. `WorldGenerator`:
   * Same seed produces identical chunks across calls (`generate_chunk` deterministic).
   * High sky chunk `(0, 20, 0)` returns `ChunkVoxels::Uniform(VoxelId::AIR)`.
   * Deep underground chunk `(0, 1, 0)` (verify or pick a column where `surface - 12 > 63`) returns `ChunkVoxels::Uniform(stone)`.
   * Surface chunks contain non-uniform voxels and deterministic tree trunks/leaves match across adjacent chunk borders.

### Verification Gate (ALL Must Pass Before Plan 04)
```bash
cargo test -p kubi_core
cargo check --workspace --all-targets
```

---

## Plan 04: Readable `34³` 2-Pass Greedy Mesher & Geometric Invariant Tests

### Goal
Implement the pure-CPU `34³` `PaddedChunk` 2-pass (`Opaque` + `Translucent`) 2D-slice greedy mesher with opaque-only `25 cm` corner AO and diagonal flipping, plus **Test Suite #3** proving area conservation, outward CCW triangle winding, and zero-Z-fight culling.

### Step-by-Step Instructions

#### Step 4.1: Create `crates/kubi_core/src/mesher.rs`
1. **Constants & `PaddedChunk` (`34³ = 39,304` voxels):**
   * `pub const PADDED_SIZE: usize = 34;`
   * `pub const PADDED_VOLUME: usize = 34 * 34 * 34; // 39_304`
   * `pub const AO_SHADE: [f32; 4] = [0.45, 0.65, 0.82, 1.0];`
   * `PaddedChunk` wraps `Box<[VoxelId; PADDED_VOLUME]>` allocated heap-directly via `vec![VoxelId::AIR; PADDED_VOLUME].into_boxed_slice().try_into().unwrap()`.
   * Index helper:
     ```rust
     #[inline]
     pub const fn padded_index(px: usize, py: usize, pz: usize) -> usize {
         debug_assert!(px < PADDED_SIZE && py < PADDED_SIZE && pz < PADDED_SIZE);
         (px * PADDED_SIZE + pz) * PADDED_SIZE + py
     }
     ```
   * Methods on `PaddedChunk`:
     * `new_air() -> Self`
     * `get_padded(&self, px: usize, py: usize, pz: usize) -> VoxelId`
     * `set_padded(&mut self, px: usize, py: usize, pz: usize, id: VoxelId)`
     * `get_signed(&self, lx: i32, ly: i32, lz: i32) -> VoxelId` (asserts `-1..=32`, maps `px = (lx + 1) as usize`)
     * `from_center_and_fill(center: &ChunkVoxels, border: VoxelId) -> Self` (handy helper for tests: fills borders `px/py/pz == 0 || 33` with `border` and copies `center` into `1..=32`)
2. **Output Types (`PassBuffers` & `MeshBuffers` — Zero `bevy_mesh` Dependency):**
   ```rust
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
   ```
3. **Exact 6-Face Positive-Tangent Table (`u × v == n` on ALL 6 Faces):**
   Implement an array of 6 `FaceSpec` entries matching this exact table so winding and AO signs are mathematically guaranteed:

   | Face | Outward Normal `n` | Tangent `u` (`+u`) | Tangent `v` (`+v`) | Depth Axis `d` | Quad Plane Offset Along `d` |
   | --- | --- | --- | --- | --- | --- |
   | `PosX` | `(+1, 0, 0)` | `(0, +1, 0)` | `(0, 0, +1)` | `X` (`d ∈ 0..32`) | `d + 1` |
   | `NegX` | `(-1, 0, 0)` | `(0, 0, +1)` | `(0, +1, 0)` | `X` (`d ∈ 0..32`) | `d` |
   | `PosY` | `(0, +1, 0)` | `(0, 0, +1)` | `(+1, 0, 0)` | `Y` (`d ∈ 0..32`) | `d + 1` |
   | `NegY` | `(0, -1, 0)` | `(+1, 0, 0)` | `(0, 0, +1)` | `Y` (`d ∈ 0..32`) | `d` |
   | `PosZ` | `(0, 0, +1)` | `(+1, 0, 0)` | `(0, +1, 0)` | `Z` (`d ∈ 0..32`) | `d + 1` |
   | `NegZ` | `(0, 0, -1)` | `(0, +1, 0)` | `(+1, 0, 0)` | `Z` (`d ∈ 0..32`) | `d` |

   Verify mentally: for every row, `u.cross(v) == n` (`PosX`: `Y × Z = X`; `NegX`: `Z × Y = -X`; `PosY`: `Z × X = Y`; `NegY`: `X × Z = -Y`; `PosZ`: `X × Y = Z`; `NegZ`: `Y × X = -Z`). And voxel center coordinate is `p = n_abs * d + u * u_coord + v * v_coord`, where `n_abs = n.abs()`.
4. **Exact 2-Pass Face-Culling Truth Table:**
   For each slice `d in 0..32` and `v_coord in 0..32`, `u_coord in 0..32`:
   * Let `self_id = padded.get_signed(p.x, p.y, p.z)` and `self_mat = registry.get(self_id)`.
   * Let `air = p + n`, `nbr_id = padded.get_signed(air.x, air.y, air.z)`, `nbr_mat = registry.get(nbr_id)`.
   * **`Opacity::Empty`:** emit to neither slice.
   * **`Opacity::Opaque`:** emit into **`opaque_slice`** **iff** `nbr_mat.opacity != Opacity::Opaque` (emits against `Empty` or `Translucent`).
   * **`Opacity::Translucent`:** emit into **`translucent_slice`** **iff** `nbr_mat.opacity == Opacity::Empty || (nbr_mat.opacity == Opacity::Translucent && self_id < nbr_id)`.
     *(Notice: `Translucent` next to `Opaque` emits **zero** faces; `Water` next to `Water` emits **zero** faces; `Water(10)` next to `Glass(11)` emits **exactly one** boundary face from `10 -> 11`!)*
5. **Exact Opaque-Only Corner AO & Diagonal Flip:**
   * Occlusion helper:
     ```rust
     let is_occ = |pos: IVec3| -> bool {
         registry.get(padded.get_signed(pos.x, pos.y, pos.z)).opacity == Opacity::Opaque
     };
     ```
   * Compute 4 corner brightness levels `0..=3` at `air = p + n`:
     * Corner 0 (`-u, -v`): `ao_level(is_occ(air - u), is_occ(air - v), is_occ(air - u - v))`
     * Corner 1 (`+u, -v`): `ao_level(is_occ(air + u), is_occ(air - v), is_occ(air + u - v))`
     * Corner 2 (`+u, +v`): `ao_level(is_occ(air + u), is_occ(air + v), is_occ(air + u + v))`
     * Corner 3 (`-u, +v`): `ao_level(is_occ(air - u), is_occ(air + v), is_occ(air - u + v))`
   * Where `ao_level(s1: bool, s2: bool, c: bool) -> u8`:
     `if s1 && s2 { 0 } else { 3 - (s1 as u8 + s2 as u8 + c as u8) }`
   * Pack into `packed_ao = ao0 | (ao1 << 2) | (ao2 << 4) | (ao3 << 6)`.
   * Slice cell key:
     ```rust
     #[derive(Copy, Clone, PartialEq, Eq)]
     struct SliceCell {
         id: VoxelId,
         packed_ao: u8,
         sky_light: u8, // 15 in M1a (ready for M3 ChunkSkyLight)
     }
     ```
   * **Greedy 2D Expansion & Quad Emission** (run on `opaque_slice`, then on `translucent_slice`):
     For `v0 in 0..32`, `u0 in 0..32`: if `Some(cell) = slice[v0 * 32 + u0]`:
     * Expand `w` while `u0 + w < 32 && slice[v0 * 32 + u0 + w] == Some(cell)`.
     * Expand `h` while `v0 + h < 32` and all `du in 0..w` match `Some(cell)`.
     * Clear `[u0..u0+w] × [v0..v0+h]` in `slice` to `None`.
     * Positions in meters:
       `let base = (n_abs * plane_offset + u * (u0 as i32) + v * (v0 as i32)).as_vec3() * VOXEL_SIZE_METERS;`
       `p0 = base;`
       `p1 = base + (u * (w as i32)).as_vec3() * VOXEL_SIZE_METERS;`
       `p2 = base + (u * (w as i32) + v * (h as i32)).as_vec3() * VOXEL_SIZE_METERS;`
       `p3 = base + (v * (h as i32)).as_vec3() * VOXEL_SIZE_METERS;`
     * Unpack `ao0..ao3` from `cell.packed_ao` and compute `light_k = AO_SHADE[ao_k] * (cell.sky_light as f32 / 15.0)`.
     * Color per vertex `k`: `[mat.albedo[0] * light_k, mat.albedo[1] * light_k, mat.albedo[2] * light_k, mat.albedo[3]]` (**NEVER** scale `albedo[3]` alpha by AO!).
     * UV per vertex: `[cell.id.0 as f32, 0.0]`.
     * Normal per vertex: `n.as_vec3().to_array()`.
     * Push 4 vertices `(p0, p1, p2, p3)` and 6 indices (`base_v = positions.len() as u32 - 4`):
       * If `(ao0 as u16 + ao2 as u16) < (ao1 as u16 + ao3 as u16)` (flipped diagonal):
         `[base_v + 1, base_v + 2, base_v + 3, base_v + 1, base_v + 3, base_v + 0]`
       * Else (standard diagonal):
         `[base_v + 0, base_v + 1, base_v + 2, base_v + 0, base_v + 2, base_v + 3]`
6. **Public Entrypoint:**
   `pub fn mesh_chunk(padded: &PaddedChunk, registry: &MaterialRegistry) -> MeshBuffers` (plus optional `mesh_chunk_with_sky(...)` or `sky_light = 15` default).

#### Step 4.2: Wire Module in `crates/kubi_core/src/lib.rs`
Add `pub mod mesher;`.

#### Step 4.3: Required Unit Tests (Test Suite #3 — Greedy Mesher Geometric & No-Z-Fight Invariants)
Implement a shared test invariant checker `assert_mesher_invariants(padded, registry)` in `mesher::tests`:
1. Independently iterate all `32³ × 6` faces naively using the exact truth table to count `expected_opaque_faces` and `expected_translucent_faces`.
2. Assert total triangle area `sum(0.5 * (p1 - p0).cross(p2 - p0).length())` on `mesh.opaque` equals `expected_opaque_faces as f32 * 0.0625` (within `1e-4`), and same for `mesh.translucent`.
3. Assert **every single emitted triangle** `(i0, i1, i2)` in both `opaque` and `translucent` satisfies `(p1 - p0).cross(p2 - p0).dot(Vec3::from_array(normals[i0])) > 0.0`.
4. Assert buffer lengths match (`positions.len() == normals.len() == colors.len() == uvs.len() == quad_count * 4` and `indices.len() == quad_count * 6`).

Run `assert_mesher_invariants` across:
* **Single opaque voxel** at `(16, 16, 16)`: exactly `6` quads (`0.375 m²`), `0` translucent quads.
* **Flat `32 × 32` stone floor** at `y = 0` (`AIR` borders except `-Y` stone): `+Y` face merges into **1 quad** (`1,024×` compression).
* **3D checkerboard** (`(x + y + z) % 2 == 0` stone): exact `opaque` area and outward normals on all `6` faces.
* **Staircase / AO diagonal-flip corner**: verify at least one quad triggers `ao0 + ao2 < ao1 + ao3` and all triangles still satisfy outward CCW winding (`dot > 0.0`).
* **Water-next-to-Stone (`Translucent` vs `Opaque`):** chunk half `stone`, half `water` (`AIR` above): verify `mesh.translucent` emits **0** vertical faces on the stone-water wall (no Z-fight!) while `mesh.opaque` emits the stone face toward water.
* **Water-next-to-Glass (`10` vs `11`):** half `water`, half `glass`: verify **exactly `1`** boundary face layer (`water -> glass`) is emitted in `mesh.translucent`, and `water`-next-to-`water` emits **0** interior faces.
* **Opaque-only AO:** `stone` floor at `y = 10` with `water` block at `(15, 11, 15)` above it: verify the neighboring `stone` `+Y` floor vertex color remains un-darkened (`AO == 3`, `1.0` shade), whereas placing `stone` at `(15, 11, 15)` darkens the corner.
* **Seeded `WorldGenerator` surface chunk** (generated with terrain + water + trees, padded with generated neighbor chunks): passes `assert_mesher_invariants`.

### Verification Gate (ALL Must Pass Before Plan 05)
```bash
cargo test -p kubi_core
cargo check --workspace --all-targets
```

---

## Plan 05: Voxel DDA Raycast & 3-Phase Swept-AABB Character Physics

### Goal
Implement `dda_raycast` (`raycast.rs`), canonical player dimensions + deterministic 3-phase swept-AABB `step_character` (`collision.rs`), and **Test Suite #4**.

### Step-by-Step Instructions

#### Step 5.1: Create `crates/kubi_core/src/raycast.rs`
1. **`RaycastHit` Struct:**
   ```rust
   #[derive(Copy, Clone, Debug, PartialEq)]
   pub struct RaycastHit {
       pub voxel: VoxelCoord,
       pub normal: IVec3,
       pub adjacent_voxel: VoxelCoord,
       pub distance_meters: f32,
       pub hit_pos_world: Vec3,
   }
   ```
2. **`dda_raycast` Function:**
   ```rust
   pub fn dda_raycast(
       origin: Vec3,
       direction: Vec3,
       max_distance_meters: f32,
       mut is_solid: impl FnMut(VoxelCoord) -> bool,
   ) -> Option<RaycastHit>
   ```
   Implementation rules:
   * If `!origin.is_finite() || !direction.is_finite() || direction.length_squared() < 1e-12 || max_distance_meters <= 0.0`, return `None`.
   * Normalize `dir = direction.normalize()`.
   * Scale to voxel grid: `pos = origin / VOXEL_SIZE_METERS`, `max_t = max_distance_meters / VOXEL_SIZE_METERS`.
   * Start voxel: `let mut curr = pos.floor().as_ivec3();`
   * If `is_solid(VoxelCoord(curr))`: return `Some(RaycastHit { voxel: VoxelCoord(curr), normal: IVec3::ZERO, adjacent_voxel: VoxelCoord(curr), distance_meters: 0.0, hit_pos_world: origin })`.
   * Per axis `i in 0..3`:
     * If `dir[i] > 1e-8`: `step[i] = 1`, `t_delta[i] = 1.0 / dir[i]`, `t_max[i] = ((curr[i] + 1) as f32 - pos[i]) * t_delta[i]`.
     * Else if `dir[i] < -1e-8`: `step[i] = -1`, `t_delta[i] = -1.0 / dir[i]`, `t_max[i] = (pos[i] - curr[i] as f32) * t_delta[i]`. (Note: if `pos[i]` is on an exact integer boundary like `4.0` and `dir[i] < 0`, `t_max[i] == 0.0`, so the very first step enters `curr[i] - 1 = 3` at `distance = 0.0` with normal `+1`, which is exact!)
     * Else: `step[i] = 0`, `t_delta[i] = f32::INFINITY`, `t_max[i] = f32::INFINITY`.
   * Loop up to `max_steps = (max_t.ceil() as usize) * 3 + 4` iterations:
     * Choose axis `a` with smallest `t_max[a]` (check `t_max[1] < t_max[a]`, `t_max[2] < t_max[a]`).
     * `let t = t_max[a]; if t > max_t { return None; }`
     * `let prev = curr;`
     * `curr[a] += step[a];`
     * `t_max[a] += t_delta[a];`
     * If `is_solid(VoxelCoord(curr))`:
       `let mut normal = IVec3::ZERO; normal[a] = -step[a];`
       `let distance_meters = t * VOXEL_SIZE_METERS;`
       `return Some(RaycastHit { voxel: VoxelCoord(curr), normal, adjacent_voxel: VoxelCoord(prev), distance_meters, hit_pos_world: origin + dir * distance_meters });`
   * Return `None` after loop.

#### Step 5.2: Create `crates/kubi_core/src/collision.rs`
1. **Canonical Constants & Position Helpers (`center` = AABB center):**
   ```rust
   pub const PLAYER_HALF_EXTENTS: Vec3 = Vec3::new(0.35, 0.90, 0.35);
   pub const PLAYER_EYE_HEIGHT: f32 = 1.62;
   pub const STEP_HEIGHT: f32 = 0.52;
   pub const EDIT_REACH_METERS: f32 = 5.0;
   pub const DEFAULT_GRAVITY: f32 = 24.0;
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
       Vec3::new(center.x, center.y - PLAYER_HALF_EXTENTS.y + PLAYER_EYE_HEIGHT, center.z)
   }
   ```
   Also implement `pub fn player_overlaps_voxel(center: Vec3, half_extents: Vec3, voxel: VoxelCoord) -> bool`:
   * Player min/max inset by `COLLISION_SKIN`: `[center - half + skin, center + half - skin]`.
   * Voxel min/max: `[voxel_min, voxel_min + 0.25]`.
   * Return `true` iff all 3 axes overlap (`p_min[i] < v_max[i] && p_max[i] > v_min[i]`).
2. **`CollisionWorld` Trait & `CharacterState`:**
   ```rust
   pub trait CollisionWorld {
       fn is_chunk_loaded(&self, chunk: ChunkCoord) -> bool;
       fn is_voxel_solid(&self, voxel: VoxelCoord) -> bool;
   }

   #[derive(Copy, Clone, Debug, PartialEq)]
   pub struct CharacterState {
       pub center: Vec3,
       pub velocity: Vec3,
       pub grounded: bool,
       pub frozen: bool,
   }
   ```
3. **Single-Axis Voxel Sweep (`sweep_axis`):**
   Write `fn sweep_axis(world: &impl CollisionWorld, center: Vec3, half: Vec3, axis: usize, delta: f32) -> (f32, bool, f32)` returning `(new_axis_center, hit, toi)`:
   * If `delta.abs() < 1e-9`, return `(center[axis], false, 1.0)`.
   * Transverse axes `(a1, a2) = match axis { 0 => (1, 2), 1 => (0, 2), _ => (0, 1) }`.
   * Compute transverse integer voxel bounds using `.floor() as i32` (never `as i32` truncation!):
     `min1 = ((center[a1] - half[a1] + COLLISION_SKIN) / VOXEL_SIZE_METERS).floor() as i32`
     `max1 = ((center[a1] + half[a1] - COLLISION_SKIN) / VOXEL_SIZE_METERS).floor() as i32`
     (and same for `a2`).
   * **Positive `delta > 0.0`:**
     * `lead0 = center[axis] + half[axis]`, `lead1 = lead0 + delta`.
     * `start_v = ((lead0 - COLLISION_SKIN) / VOXEL_SIZE_METERS).floor() as i32 + 1`.
     * `end_v = (lead1 / VOXEL_SIZE_METERS).floor() as i32`.
     * Loop `v in start_v..=end_v` (empty loop if `end_v < start_v`):
       * If any voxel `(v, v1, v2)` mapped back to `(x, y, z)` has `world.is_voxel_solid(coord)`:
         * `wall = v as f32 * VOXEL_SIZE_METERS`
         * `allowed = (wall - half[axis] - COLLISION_SKIN).max(center[axis])`
         * `toi = ((allowed - center[axis]) / delta).clamp(0.0, 1.0)`
         * Return `(allowed, true, toi)`
     * Return `(center[axis] + delta, false, 1.0)`.
   * **Negative `delta < 0.0`:**
     * `lead0 = center[axis] - half[axis]`, `lead1 = lead0 + delta`.
     * `start_v = ((lead0 + COLLISION_SKIN) / VOXEL_SIZE_METERS).floor() as i32 - 1`.
     * `end_v = (lead1 / VOXEL_SIZE_METERS).floor() as i32`.
     * Loop `v` descending `(end_v..=start_v).rev()` (empty loop if `start_v < end_v`):
       * If any voxel has `world.is_voxel_solid(coord)`:
         * `wall = (v + 1) as f32 * VOXEL_SIZE_METERS`
         * `allowed = (wall + half[axis] + COLLISION_SKIN).min(center[axis])`
         * `toi = ((allowed - center[axis]) / delta).clamp(0.0, 1.0)`
         * Return `(allowed, true, toi)`
     * Return `(center[axis] + delta, false, 1.0)`.
4. **Earliest-TOI Horizontal Helper (`sweep_horizontal_toi`):**
   * Independently probe `(_, hx, toi_x) = sweep_axis(world, start, half, 0, dx)` and `(_, hz, toi_z) = sweep_axis(world, start, half, 2, dz)`.
   * If `toi_x <= toi_z`: apply `X` sweep on `pos`, then apply `Z` sweep on updated `pos`.
   * Else: apply `Z` sweep on `pos`, then apply `X` sweep on updated `pos`.
   * Return `(pos, hit_x, hit_z)`.
5. **Exact 3-Phase `step_character` Function:**
   ```rust
   pub fn step_character(
       world: &impl CollisionWorld,
       center: Vec3,
       mut velocity: Vec3,
       half_extents: Vec3,
       gravity: f32,
       dt: f32,
   ) -> CharacterState
   ```
   Follow this exact sequence:
   1. **Unloaded-Chunk Freeze:**
      `let (center_chunk, _) = voxel_to_chunk_and_local(world_pos_to_voxel(center));`
      `if !world.is_chunk_loaded(center_chunk) { return CharacterState { center, velocity: Vec3::ZERO, grounded: false, frozen: true }; }`
   2. **Gravity:**
      `velocity.y -= gravity * dt;`
   3. **Phase 1 — Vertical Sweep (`Y`):**
      `let (new_y, hit_y, _) = sweep_axis(world, center, half_extents, 1, velocity.y * dt);`
      `let pos_y = Vec3::new(center.x, new_y, center.z);`
      `let mut grounded = hit_y && velocity.y < 0.0;`
      `if hit_y { velocity.y = 0.0; }`
      `if !grounded && velocity.y <= 0.0 {`
      `    let (_, foot_hit, _) = sweep_axis(world, pos_y, half_extents, 1, -2.0 * COLLISION_SKIN);`
      `    grounded = foot_hit;`
      `}`
   4. **Phase 2 — Horizontal Earliest-TOI Sweep (`X, Z`):**
      `let dx = velocity.x * dt; let dz = velocity.z * dt;`
      `let (pos_horiz, hit_x, hit_z) = sweep_horizontal_toi(world, pos_y, half_extents, dx, dz);`
      `let mut final_pos = pos_horiz;`
      `let mut final_vel = Vec3::new(if hit_x { 0.0 } else { velocity.x }, velocity.y, if hit_z { 0.0 } else { velocity.z });`
   5. **Phase 3 — Conditional Auto-Step-Up (`STEP_HEIGHT = 0.52 m`):**
      Only when `grounded && (hit_x || hit_z)`:
      * `let (up_y, _, _) = sweep_axis(world, pos_y, half_extents, 1, STEP_HEIGHT);`
      * `let lifted = up_y - pos_y.y;`
      * If `lifted > COLLISION_SKIN`:
        * `let lifted_pos = Vec3::new(pos_y.x, up_y, pos_y.z);`
        * `let (step_horiz, s_hit_x, s_hit_z) = sweep_horizontal_toi(world, lifted_pos, half_extents, dx, dz);`
        * `let (down_y, landed, _) = sweep_axis(world, step_horiz, half_extents, 1, -(lifted + 2.0 * COLLISION_SKIN));`
        * `let dist_normal_sq = (pos_horiz.x - pos_y.x).powi(2) + (pos_horiz.z - pos_y.z).powi(2);`
        * `let dist_step_sq = (step_horiz.x - pos_y.x).powi(2) + (step_horiz.z - pos_y.z).powi(2);`
        * If `landed && dist_step_sq > dist_normal_sq + 1e-7`:
          * `final_pos = Vec3::new(step_horiz.x, down_y, step_horiz.z);`
          * `final_vel.x = if s_hit_x { 0.0 } else { velocity.x };`
          * `final_vel.z = if s_hit_z { 0.0 } else { velocity.z };`
          * `final_vel.y = 0.0;`
          * `grounded = true;`
   6. Return `CharacterState { center: final_pos, velocity: final_vel, grounded, frozen: false }`.

#### Step 5.3: Wire Modules in `crates/kubi_core/src/lib.rs`
Add `pub mod collision;` and `pub mod raycast;`.

#### Step 5.4: Required Unit Tests (Test Suite #4 + DDA Raycast)
Build a simple in-memory `TestWorld { loaded_chunks: HashSet<ChunkCoord>, solid_voxels: HashSet<VoxelCoord> }` implementing `CollisionWorld` (`is_chunk_loaded` checks `loaded_chunks`; `is_voxel_solid` returns `true` if chunk is **not** in `loaded_chunks` OR voxel is in `solid_voxels`) and run:
1. **DDA Raycast Tests:**
   * Axis-aligned rays along `+X, -X, +Y, -Y, +Z, -Z` and diagonal ray all hit exact target voxel, outward normal, and `adjacent_voxel == hit.voxel + hit.normal`.
   * Exact integer grid origin (`origin.x = 1.0`, `dir = Vec3::NEG_X`) hits `vx = 3`, not `4`.
   * Target beyond `EDIT_REACH_METERS` returns `None`.
   * Zero-length direction or `NaN` direction returns `None` cleanly.
2. **Swept-AABB Tests (Test Suite #4):**
   * **`0.25 m` slab step-up:** walking horizontally into a `1`-voxel (`0.25 m`) step raises `feet.y` onto the slab (`~slab_top`) with `grounded == true`.
   * **`0.50 m` diagonal step-up:** walking diagonally `(vx = 4.0, vz = 4.0)` into a `2`-voxel (`0.50 m`) corner step ascends cleanly onto `0.50 m` without wall-axis bias snagging.
   * **`0.75 m` wall blocking:** walking into a `3`-voxel (`0.75 m`) step (> `0.52 m`) is blocked horizontally (`center.x` does not cross wall; `feet.y` stays on lower floor).
   * **Low-ceiling step-up rejection:** `0.25 m` step under a ceiling whose bottom is `1.90 m` above the lower floor (`1.65 m` clearance above step < `1.80 m` player height) rejects the step-up and stays below the step.
   * **Airborne non-hopping wall brush:** player with `grounded == false` (`feet.y` slightly above floor while falling/jumping) brushing past a `0.25 m` or `0.50 m` wall ledge does **not** snap up onto the ledge.
   * **`3`-voxel (`0.75 m`) doorway clearance:** `0.70 m` wide player (`PLAYER_HALF_EXTENTS.x = 0.35`) passes straight through a `3`-voxel wide gap and is blocked by a `2`-voxel (`0.50 m`) wide gap.
   * **Unloaded-chunk freeze & solidity:**
     * Character inside an unloaded chunk returns `frozen == true`, `velocity == Vec3::ZERO`, unchanged `center` even with `gravity = 24.0`.
     * Character inside a loaded chunk walking toward an unloaded adjacent chunk stops cleanly at the chunk boundary (`chunk_x * 8.0 - 0.35 - SKIN`).

### Verification Gate (ALL Must Pass Before Plan 06)
```bash
cargo test -p kubi_core
cargo check --workspace --all-targets
```

---

## Plan 06: Headless `ClientVoxelWorld` & Async Bevy `0.20` Chunk Renderer

### Goal
Implement `ClientVoxelWorld` (border dirty propagation, neighbor-ready gating, enclosed-`Uniform` early-out, `34³` snapshot assembly, and `CollisionWorld` adapter) inside `KubiClientCorePlugin` (no `render` feature required!), and implement async `AsyncComputeTaskPool` 2-pass `Mesh3d` rendering inside `KubiClientRenderPlugin`.

### Step-by-Step Instructions

#### Step 6.1: Create `crates/kubi_client/src/world.rs` (Always Compiled, Headless)
1. **Resources:**
   * `#[derive(Resource, Clone)] pub struct SharedMaterialRegistry(pub Arc<MaterialRegistry>);`
   * `#[derive(Resource)] pub struct ClientVoxelWorld`:
     * `chunks: HashMap<ChunkCoord, ChunkData>`
     * `generations: HashMap<ChunkCoord, u64>` (default `0`, incremented whenever a chunk OR any chunk touching its `34³` padded volume changes!)
     * `dirty_mesh_chunks: HashSet<ChunkCoord>`
     * `pub min_cy: i32`, `pub max_cy: i32`, `pub bedrock_id: VoxelId`
2. **Methods on `ClientVoxelWorld`:**
   * `insert_chunk(&mut self, coord: ChunkCoord, data: ChunkData)`:
     Insert into `chunks`, and mark all **loaded** chunks in `(coord.0 + IVec3::new(dx, dy, dz))` for `dx, dy, dz ∈ -1..=1` dirty (incrementing `generations` and inserting into `dirty_mesh_chunks`).
   * `remove_chunk(&mut self, coord: ChunkCoord)`:
     Remove from `chunks`, `dirty_mesh_chunks`, and `generations`.
   * `get_voxel(&self, v: VoxelCoord) -> Option<VoxelId>`
   * `is_voxel_targetable(&self, v: VoxelCoord, registry: &MaterialRegistry) -> bool` (returns `false` if unloaded or out of `min_cy..max_cy`, otherwise `registry.get(id).is_targetable()`).
   * `set_voxel(&mut self, v: VoxelCoord, id: VoxelId) -> bool`:
     * Find `(chunk, local) = voxel_to_chunk_and_local(v)`.
     * If `chunk.0.y < self.min_cy || chunk.0.y >= self.max_cy`, return `false`.
     * Mutate `self.chunks.get_mut(&chunk)?.set_voxel(local.0.x, local.0.y, local.0.z, id)`. If `false`, return `false`.
     * **Dirty-Neighbor Rule (`3×3×3` Corner Neighborhood — up to `8` chunks):**
       ```rust
       let lx = local.0.x;
       let ly = local.0.y;
       let lz = local.0.z;
       let ox_range = if lx == 0 { -1..=0 } else if lx == 31 { 0..=1 } else { 0..=0 };
       let oy_range = if ly == 0 { -1..=0 } else if ly == 31 { 0..=1 } else { 0..=0 };
       let oz_range = if lz == 0 { -1..=0 } else if lz == 31 { 0..=1 } else { 0..=0 };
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
       ```
       Return `true`.
   * `are_cardinal_neighbors_loaded(&self, coord: ChunkCoord) -> bool`:
     Check all `6` cardinal offsets `[(1,0,0), (-1,0,0), (0,1,0), (0,-1,0), (0,0,1), (0,0,-1)]`. For each neighbor `n`: if `n.0.y < self.min_cy || n.0.y >= self.max_cy` treat as satisfied (`true`); otherwise require `self.chunks.contains_key(&n)`.
   * `prepare_mesh_snapshot(&self, coord: ChunkCoord, registry: &MaterialRegistry) -> MeshSnapshotResult`:
     ```rust
     pub enum MeshSnapshotResult {
         NotReady,
         SkipEmpty,
         Ready { generation: u64, padded: PaddedChunk },
     }
     ```
     * If center chunk is not in `self.chunks`, return `SkipEmpty` (or `NotReady` if caller decides, wait: if missing from `chunks`, `SkipEmpty` ensures stale mesh entities get cleaned up!).
     * If `!self.are_cardinal_neighbors_loaded(coord)`, return `NotReady`.
     * **Fast Early-Out:**
       * If `center.voxels == ChunkVoxels::Uniform(VoxelId::AIR)`, return `SkipEmpty`.
       * If `let ChunkVoxels::Uniform(id) = center.voxels` and `registry.get(id).opacity == Opacity::Opaque`:
         Check all `6` cardinal neighbors; if every cardinal neighbor is either `n.0.y < self.min_cy` (bedrock, opaque!) OR is a loaded `ChunkVoxels::Uniform(nid)` with `registry.get(nid).opacity == Opacity::Opaque`, return `SkipEmpty`! (**Zero `78 KB` allocation and zero entities!**)
     * **Owned `34³` Copy (`PaddedChunk`):**
       Allocate `PaddedChunk::new_air()`. Copy center `[0..32]³` into `[1..=32]³`. For each of the `26` neighbors `dx, dy, dz ∈ -1..=1` (skipping `(0, 0, 0)`):
       * Determine source coordinate `nbr = ChunkCoord(coord.0 + IVec3::new(dx, dy, dz))`.
       * Source ranges in neighbor (`x/y/z`): `-1 -> 31..32`, `0 -> 0..32`, `+1 -> 0..1` mapped into padded ranges `0..1`, `1..33`, `33..34`.
       * If `nbr.0.y < self.min_cy`, fill border slice with `self.bedrock_id`.
       * Else if `nbr.0.y >= self.max_cy`, leave as `VoxelId::AIR`.
       * Else if `let Some(nchunk) = self.chunks.get(&nbr)`, copy slice from `nchunk.voxels`.
       Return `MeshSnapshotResult::Ready { generation: self.generation(coord), padded }`.
3. **`ClientCollisionView<'a>` Implementing `CollisionWorld`:**
   ```rust
   pub struct ClientCollisionView<'a> {
       pub world: &'a ClientVoxelWorld,
       pub registry: &'a MaterialRegistry,
   }

   impl CollisionWorld for ClientCollisionView<'_> {
       fn is_chunk_loaded(&self, chunk: ChunkCoord) -> bool {
           if chunk.0.y < self.world.min_cy || chunk.0.y >= self.world.max_cy {
               true
           } else {
               self.world.chunks.contains_key(&chunk)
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
                   None => true, // Unloaded chunks act as solid wall
                   Some(data) => self
                       .registry
                       .get(data.voxels.get(local.0.x, local.0.y, local.0.z))
                       .is_solid(),
               }
           }
       }
   }
   ```

#### Step 6.2: Create Render Modules (`crates/kubi_client/src/render/`)
Behind `#[cfg(feature = "render")] pub mod render;` in `crates/kubi_client/src/lib.rs`:

1. **`crates/kubi_client/src/render/materials.rs`:**
   ```rust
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
   ```
   *(Notice: `StandardMaterial` in Bevy `0.20.1` has NO `depth_write_enabled` field — `AlphaMode::Blend` handles translucent depth-write disabling automatically.)*

2. **`crates/kubi_client/src/render/mesh_tasks.rs`:**
   * Constants: `pub const MAX_MESH_DISPATCH_PER_FRAME: usize = 32;`
   * Resource `ChunkRenderState`:
     * `pub entities: HashMap<ChunkCoord, ChunkMeshEntities>` (`opaque: Option<Entity>`, `translucent: Option<Entity>`)
     * `pub in_flight: HashMap<ChunkCoord, (u64, Task<MeshBuffers>)>`
   * Helper `build_bevy_mesh(pass: &PassBuffers) -> Mesh`:
     ```rust
     use bevy::{
         asset::RenderAssetUsages,
         mesh::{Indices, Mesh, PrimitiveTopology},
     };

     fn build_bevy_mesh(pass: &PassBuffers) -> Mesh {
         let mut mesh = Mesh::new(
             PrimitiveTopology::TriangleList,
             RenderAssetUsages::default(),
         );
         mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pass.positions.clone());
         mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, pass.normals.clone());
         mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, pass.colors.clone());
         mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, pass.uvs.clone());
         mesh.insert_indices(Indices::U32(pass.indices.clone()));
         mesh
     }
     ```
   * System `dispatch_chunk_mesh_tasks`:
     * Collect dirty chunk coords from `world.dirty_chunks_iter()` that are **not** currently in `render_state.in_flight`.
     * Sort candidates by squared distance from camera/focus origin (query `Option<Single<&GlobalTransform, With<Camera3d>>>`, fallback `Vec3::ZERO`) so nearest chunks mesh first.
     * Iterate sorted candidates, counting `dispatched <= MAX_MESH_DISPATCH_PER_FRAME`:
       * Call `world.prepare_mesh_snapshot(coord, &registry.0)`.
       * `NotReady`: leave in `dirty_mesh_chunks` and continue.
       * `SkipEmpty`: remove `coord` from `dirty_mesh_chunks`, and call `despawn_chunk_meshes(&mut commands, &mut render_state, coord)`.
       * `Ready { generation, padded }`: remove `coord` from `dirty_mesh_chunks`, clone `Arc<MaterialRegistry>`, spawn `AsyncComputeTaskPool::get().spawn(async move { mesh_chunk(&padded, &reg) })`, insert into `render_state.in_flight`, increment `dispatched`.
   * System `collect_chunk_mesh_tasks`:
     * Iterate `in_flight` keys (collect keys or drain completed entries):
       * Poll with `bevy::tasks::block_on(bevy::tasks::poll_once(task))`.
       * When `Some(buffers)` completes:
         * Remove from `in_flight`.
         * If `!world.contains_chunk(coord)`: `despawn_chunk_meshes(...)`; continue.
         * If `world.generation(coord) != task_generation`: discard stale mesh and call `world.requeue_dirty(coord)`; continue.
         * Otherwise apply **Zero-Entity Rule** independently to `buffers.opaque` and `buffers.translucent`:
           * If `!pass.is_empty()`: create `Mesh` handle via `meshes.add(build_bevy_mesh(&pass))`. If `slot` already has `Some(entity)`, update `commands.entity(entity).insert(Mesh3d(handle))`; else spawn `(Mesh3d(handle), MeshMaterial3d(mat.clone()), Transform::from_translation(chunk_to_world_origin(coord)))` and store `Some(entity)`.
           * If `pass.is_empty()`: if `slot` had `Some(entity)`, `commands.entity(entity).despawn()` and set `slot = None`.
           * If both `opaque` and `translucent` are `None`, remove `coord` from `render_state.entities`.
   * Expose `pub fn despawn_chunk_meshes(commands: &mut Commands, render_state: &mut ChunkRenderState, coord: ChunkCoord)` so Plan 07 chunk unloading can cleanly despawn chunk entities and cancel in-flight tasks.

#### Step 6.3: Wire Plugins in `crates/kubi_client/src/lib.rs`
* `KubiClientCorePlugin`: loads `MaterialRegistry::load_default()`, inserts `SharedMaterialRegistry` and `ClientVoxelWorld`.
* `KubiClientRenderPlugin` (`#[cfg(feature = "render")]`): inserts `ChunkRenderState`, adds `init_voxel_materials` (`Startup`) and `(dispatch_chunk_mesh_tasks, collect_chunk_mesh_tasks).chain()` (`Update`).

#### Step 6.4: Required Headless Tests in `crates/kubi_client`
Run under both `--no-default-features` and default features:
1. **Border dirty-propagation test:** editing `(0, 0, 0)` marks all `8` loaded corner chunks dirty; editing `(16, 16, 16)` marks only `1` chunk dirty.
2. **Neighbor readiness gate test:** chunk with `5` of `6` cardinal neighbors loaded returns `NotReady`; adding the 6th transitions to `Ready`; chunk at `cy == 0` with `min_cy == 0` treats `cy == -1` as loaded bedrock (`Ready` with only `5` map neighbors!).
3. **Enclosed `Uniform(Opaque)` early-out test:** stone chunk surrounded by `6` uniform stone neighbors returns `SkipEmpty`.
4. **`KubiClientCorePlugin` headless App test:** boots `MinimalPlugins + KubiClientCorePlugin`, inserts chunks, mutates voxels, and steps `ClientCollisionView` via `step_character`.

### Verification Gate (ALL Must Pass Before Plan 07)
```bash
cargo test -p kubi_client --no-default-features
cargo test -p kubi_client
cargo check --workspace --all-targets
```

---

## Plan 07: Single-Process Playable Sandbox Preview, Controls, Sunlit Scene, Gizmo & HUD

### Goal
Wire M1a's single-process playable `25 cm` voxel sandbox preview (`LocalSandboxPlugin`), streaming `WorldGenerator` chunks asynchronously around the player, walk/fly 3-phase swept-AABB movement, mouse-look + cursor lock, DDA raycast yellow block highlight + carve/place editing, sunlit scene + fog, and minimal HUD — keeping `LocalSandboxPlugin` cleanly separable for `M1b`.

### Step-by-Step Instructions

#### Step 7.1: Create `crates/kubi_client/src/sandbox.rs`
Keep M1a's temporary single-process world streaming and local player editing isolated in `LocalSandboxPlugin` (compiled unconditionally or with headless tests in `sandbox.rs` so core gameplay logic is unit-testable even without a GPU!):
1. **Constants & Hotbar Palette:**
   * `pub const VIEW_RADIUS_CHUNKS: i32 = 6;` (`±48 m`)
   * `pub const MAX_COLUMN_GEN_IN_FLIGHT: usize = 4;`
   * `LocalPlayer` component:
     `center: Vec3`, `velocity: Vec3`, `yaw: f32`, `pitch: f32`, `grounded: bool`, `fly_mode: bool`, `selected_idx: usize`.
   * `HotbarMaterials(pub Vec<(VoxelId, String)>)` resource initialized from `SharedMaterialRegistry` in order:
     `["stone", "dirt", "grass", "sand", "wood_trunk", "planks", "brick", "glass", "ice", "water", "lantern"]`.
   * `TargetHit(pub Option<RaycastHit>)` resource.
2. **Startup Spawn & Initial `3 × 3` Columns:**
   * Create `WorldGenerator` (`WorldGenConfig::default()`).
   * Synchronously generate `cx ∈ -1..=1, cz ∈ -1..=1, cy ∈ 0..32` into `ClientVoxelWorld` so the spawn column `(0, *, 0)` has all `26` neighbors ready on frame 1.
   * Spawn `LocalPlayer` at `vx = 16, vz = 16` (`x = 4.0 m, z = 4.0 m`) with `feet_y = (generator.surface_height_vy(16, 16).max(160) + 2) as f32 * VOXEL_SIZE_METERS` (`center = player_center_from_feet(Vec3::new(4.0, feet_y, 4.0))`).
3. **Bounded Async Column Streaming (`Update`):**
   * Track `loaded_columns: HashSet<(i32, i32)>` and `in_flight_columns: HashMap<(i32, i32), Task<Vec<(ChunkCoord, ChunkData)>>>`.
   * Poll completed column tasks (`block_on(poll_once(task))`), inserting all `32` chunks into `ClientVoxelWorld`.
   * Determine player chunk `(pcx, pcz)`. Queue missing columns within `dx^2 + dz^2 <= VIEW_RADIUS_CHUNKS^2`, sorted closest first, spawning up to `MAX_COLUMN_GEN_IN_FLIGHT = 4` background tasks on `AsyncComputeTaskPool::get()`.
   * Unload columns beyond `(VIEW_RADIUS_CHUNKS + 2)^2`: remove from `ClientVoxelWorld` (and in `render` feature, call `despawn_chunk_meshes` so zero leaked entities remain!).
4. **Controls, 60 Hz Physics, Camera Sync & Block Editing:**
   * Configure `Time::<Fixed>::from_hz(60.0)`.
   * **Cursor Lock & Mouse Look (`Update`, `#[cfg(feature = "render")]`):**
     * Query `mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>` (use `Query<&mut CursorOptions, With<PrimaryWindow>>` with `.single_mut()` to handle startup safely).
     * When `cursor.grab_mode != CursorGrabMode::Locked` and `mouse.just_pressed(MouseButton::Left)` -> set `cursor.grab_mode = CursorGrabMode::Locked; cursor.visible = false;` and **return early on that frame** so the lock-click does not accidentally mine a voxel!
     * When `keys.just_pressed(KeyCode::Escape)` -> set `cursor.grab_mode = CursorGrabMode::None; cursor.visible = true;`.
     * While locked: read `Res<AccumulatedMouseMotion>` (`delta`) -> `yaw -= delta.delta.x * 0.0022`, `pitch = (pitch - delta.delta.y * 0.0022).clamp(-1.54, 1.54)`.
   * **Mode & Hotbar Selection (`Update`):**
     * `KeyCode::KeyF` (`just_pressed`): toggle `fly_mode = !fly_mode`, reset `velocity.y = 0.0`.
     * `Digit1..=Digit9`: select hotbar index `0..9`.
     * `Res<AccumulatedMouseScroll>`: `scroll.delta.y > 0.0` steps previous, `< 0.0` steps next (wrapping modulo `hotbar.0.len()`).
   * **60 Hz Movement (`FixedUpdate`):**
     * Horizontal basis from `yaw`: `forward = Vec3::new(-yaw.sin(), 0.0, -yaw.cos())`, `right = Vec3::new(yaw.cos(), 0.0, -yaw.sin())`.
     * Read `WASD`, `ShiftLeft` (`9.0 m/s` walk / `18.0 m/s` fly, else `5.0 m/s` walk / `10.0 m/s` fly), `Space` (in walk mode: if `grounded`, `velocity.y = 8.2`; in fly mode: `+1` vertical), `ControlLeft` (in fly mode: `-1` vertical).
     * If `fly_mode`: `player.center += wish_vel * dt`, `player.grounded = false`.
     * Else: call `kubi_core::collision::step_character(&ClientCollisionView { world: &world, registry: &registry.0 }, player.center, player.velocity, PLAYER_HALF_EXTENTS, DEFAULT_GRAVITY, dt)` and write back `center`, `velocity`, `grounded`.
   * **Camera Sync (`PostUpdate`, `.before(TransformSystems::Propagate)`):**
     * Update `Camera3d` `Transform` to `Transform::from_translation(player_eye_pos(player.center)).with_rotation(Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.0))`.
   * **DDA Target & Block Carve/Place (`Update`):**
     * Eye pos `player_eye_pos(player.center)`, forward vector `Quat::from_euler(EulerRot::YXZ, player.yaw, player.pitch, 0.0) * Vec3::NEG_Z`.
     * Update `TargetHit(dda_raycast(eye, forward, EDIT_REACH_METERS, |v| world.is_voxel_targetable(v, &registry.0)))`.
     * If cursor is locked and `Some(hit) = target_hit.0`:
       * Left click (`just_pressed`): check hit material `structural_strength > 0.0` (never break `bedrock`!) -> `world.set_voxel(hit.voxel, VoxelId::AIR)`.
       * Right click (`just_pressed`): check `hit.normal != IVec3::ZERO`, check existing voxel at `hit.adjacent_voxel` is non-solid (`!is_solid()`), and if `!selected_mat.is_solid() || !player_overlaps_voxel(player.center, PLAYER_HALF_EXTENTS, hit.adjacent_voxel)` -> `world.set_voxel(hit.adjacent_voxel, selected_id)`.

#### Step 7.2: Create Sunlit Scene, Gizmo & HUD (`crates/kubi_client/src/render/{scene.rs,hud.rs}`)
1. **`scene.rs`:**
   * `ClearColor(Color::srgb(0.53, 0.78, 0.96))`
   * `GlobalAmbientLight { color: Color::srgb(0.85, 0.92, 1.0), brightness: 220.0, affects_lightmapped_meshes: true }`
   * Spawn Sun `DirectionalLight`:
     ```rust
     commands.spawn((
         DirectionalLight {
             color: Color::srgb(1.0, 0.97, 0.90),
             illuminance: 18_000.0,
             shadow_maps_enabled: true,
             ..default()
         },
         Transform::from_xyz(60.0, 120.0, 45.0).looking_at(Vec3::ZERO, Vec3::Y),
     ));
     ```
   * Spawn `Camera3d::default()` with:
     ```rust
     DistanceFog {
         color: Color::srgba(0.62, 0.82, 0.97, 1.0),
         falloff: FogFalloff::Linear { start: 40.0, end: 85.0 },
         ..default()
     }
     ```
   * System `draw_target_gizmo` (`Update`): if `Some(hit) = target_hit.0`:
     ```rust
     gizmos.cube(
         Transform::from_translation(voxel_to_world_center(hit.voxel))
             .with_scale(Vec3::splat(VOXEL_SIZE_METERS + 0.004)),
         Color::srgba(1.0, 0.95, 0.2, 0.9),
     );
     ```
2. **`hud.rs`:**
   * Add `bevy::diagnostic::FrameTimeDiagnosticsPlugin::default()` inside `KubiClientRenderPlugin`.
   * Spawn centered `+` crosshair `Node` and top-left `HudText` `Node` (`Text::new(...)`, `TextFont::from_font_size(bevy::text::FontSize::Px(15.0))`, `TextColor(Color::WHITE)`).
   * Update `HudText` every frame with:
     * Smoothed FPS (`diagnostics.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|d| d.smoothed())`)
     * Player `center`, `feet.y`, `VoxelCoord`, `mode` (`FLY` vs `WALK`), `grounded`
     * Selected hotbar material `[idx + 1] name`
     * Loaded chunk count, dirty count, active mesh entity count.

#### Step 7.3: Update `crates/kubi_client/src/main.rs` & Tests
* Gate window/input/render systems inside `crates/kubi_client/src/sandbox.rs` (`CursorOptions`, `ButtonInput`, `AccumulatedMouseMotion`, `AccumulatedMouseScroll`, `despawn_chunk_meshes`) behind `#[cfg(feature = "render")]` (or keep `LocalSandboxPlugin` building cleanly under `--no-default-features` by gating only input/render calls) so `cargo test -p kubi_client --no-default-features` always passes!
* Support `--smoke-test` in `crates/kubi_client/src/main.rs`: when `std::env::args().any(|a| a == "--smoke-test")`, boot with `MinimalPlugins.set(ScheduleRunnerPlugin::run_once())`, `TransformPlugin`, `StatesPlugin`, `KubiClientCorePlugin`, and `LocalSandboxPlugin` (no window/X11/Wayland required!) so headless CI environments can also verify `kubi --smoke-test`; otherwise launch `DefaultPlugins` + `(KubiClientCorePlugin, KubiClientRenderPlugin, LocalSandboxPlugin)` (plus `ClearColor` and `GlobalAmbientLight`).
* Add headless sandbox integration tests inside `crates/kubi_client/src/sandbox.rs`:
  * Boot `MinimalPlugins + TransformPlugin + StatesPlugin + KubiClientCorePlugin + LocalSandboxPlugin`, tick `Startup` + `FixedUpdate` steps (with `Time::<Fixed>` or manual `TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(1.0 / 60.0))`), assert `LocalPlayer` spawned above ground, settles onto solid terrain (`grounded == true`), walks without falling through terrain, and mines/places voxels across chunk borders (`modified == true` and chunk dirtiness updated).

### Final M1a Exit-Criteria Verification Gate
Run ALL commands in repository root:
```bash
cargo test --workspace
cargo test -p kubi_client --no-default-features
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace
cargo run -p kubi_server -- --once
cargo run -p kubi_client --bin kubi -- --smoke-test
! cargo tree -p kubi_core | grep -E "bevy_render|bevy_winit|bevy_pbr|bevy_audio|bevy_ui|kubi_server|kubi_client|lightyear|redb|avian3d"
! cargo tree -p kubi_server | grep -E "bevy_render|bevy_winit|bevy_pbr|bevy_audio|bevy_ui|kubi_client"
! cargo tree -p kubi_client | grep -E "kubi_server|redb|avian3d"
! cargo tree -p kubi_client --no-default-features | grep -E "bevy_render|bevy_winit|bevy_pbr"
```
**Interactive Desktop Check** (when running on a machine with a display/GPU):
```bash
cargo run -p kubi_client --bin kubi
```
Verify manually:
* Sunlit `25 cm` terrain with grass/dirt/stone/sand/trees and translucent water renders smoothly at `60+ FPS`.
* Walking across `25 cm` and `50 cm` steps auto-steps smoothly; `75 cm` walls block movement; `F` toggles fly mode.
* `Left-Click` grabs cursor, yellow DDA wireframe cube outlines targeted `25 cm` voxel, `Left-Click` carves voxels (bedrock protected), `Right-Click` places selected material (`1–9` / mouse wheel) without overlapping the player AABB, and carving across chunk boundaries leaves zero AO seams or Z-fighting.
