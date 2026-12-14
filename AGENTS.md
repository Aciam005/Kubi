# AGENTS.md — Kubi AI Coding Guardrails & Repository Guide

**Kubi** is a performant, cheerful multiplayer `25 cm` (`0.25 m`) uniform-voxel sandbox built in **Rust (Edition 2024, `1.100+`, MSRV `1.97`) + Bevy `0.20.1`**, with **Lightyear `0.31`** UDP + `Netcode` (`M1b+`), **server-only `redb 5`** persistence (`M1c+`), and **server-only `avian3d 0.8`** rigid-body collapse (`M4+`).

## Canonical Documents

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — Complete engine blueprint, subsystem specifications, data models, networking protocol, and `M1a–M6` roadmap.
- [docs/M1A_PLANS.md](docs/M1A_PLANS.md) — 7 sequential, verification-gated execution plans for Milestone `M1a` (Visual Voxel Sandbox Kernel — zero networking).

---

## 0. Milestone M1a Progress Ledger (update after every completed plan)

| Plan | Status |
| --- | --- |
| **01** — Workspace Scaffold, Fast Cargo Profiles & Headless Crate Boundaries | ✅ **Complete (2026-12-13)** — all gates green: `cargo check --workspace --all-targets`, `cargo test --workspace`, `cargo test -p kubi_client --no-default-features`, `cargo run -p kubi_server -- --once`, and all `4` `cargo tree` isolation audits. Host: Windows (`win32`), rustc `1.100.1`; Linux system-dep step (Plan 01 Step 1.1) not applicable. |
| **02** — Coordinate System & Data-Driven Material Registry | ✅ **Complete (2026-12-13)** — both gates green: `cargo test -p kubi_core` (`7/7`, Test Suite #1) and `cargo check --workspace --all-targets`. Deviation: `assets/materials.ron` uses RON tuple syntax `(…)` for `albedo`/`emissive` because ron `0.12.3` rejects `[…]` for serde fixed-size arrays (`ExpectedStructLike`). |
| **03** — Palette Chunks, Versioned LZ4 Codec & Noise Worldgen | ✅ **Complete (2026-12-14)** — both gates green: `cargo test -p kubi_core` (`16/16`) and `cargo check --workspace --all-targets`. The transient `fastnoise-lite`/`lz4_flex` unused-dependency warnings are gone (both consumed). Deviations: `ChunkCodec::decode` validates the LZ4 size header against a `256 KiB` cap (`MAX_DECOMPRESSED_BYTES`) before `decompress_size_prepended` so a corrupt header cannot trigger multi-GiB allocations; worldgen beach strata (`sand` vs `dirt`/`grass`) resolved via `surface <= sea_level_vy + 2`; tree canopy is a fixed rounded blob (radii `[3,4,4,3,2,1]` for `dy -2..=3` above the trunk top, max `surface + 25` < the `+28` AIR fast-path bound) stamped through a shared `tree_stamps` helper so chunk clipping and the cross-border test use one geometry definition. (`gen` is a reserved keyword in Edition 2024 — test helpers use `make_gen`/`worldgen`.) |
| **04** — `34³` 2-Pass Greedy Mesher | ✅ **Complete (2026-12-14)** — both gates green: `cargo test -p kubi_core` (`24/24`, Test Suite #3) and `cargo check --workspace --all-targets`. Deviations: the mesher test-suite names its worldgen variable `worldgen` because `gen` is a reserved Edition 2024 keyword (same as Plan 03); the single-occluder AO test pins the darkest corner shade to `AO_SHADE[2] = 0.82` (corner level 2), and the worldgen invariant test scans `cy = 5, cx/cz ∈ -16..=16` for the first *shoreline* chunk (water + terrain in one chunk) so both opaque and translucent passes are exercised; `mesh_chunk` hardcodes `sky_light = 15` — the plan's optional `mesh_chunk_with_sky` variant is deferred to `M3`. |
| **05** — Voxel DDA Raycast & 3-Phase Swept-AABB Character Physics | ✅ **Complete (2026-12-14)** — both gates green: `cargo test -p kubi_core` (`38/38`, Test Suite #4 + DDA) and `cargo check --workspace --all-targets`. Deviations: the low-ceiling step-up rejection test places the corridor ceiling at `vy = 8` (bottom `2.0 m`) because the `0.25 m` grid cannot express the plan's nominal `1.90 m` — the resulting `1.75 m` clearance above the `0.25 m` step is still below the `1.80 m` player height so the rejection path is identical; the shared `TestWorld` fixture lives in `#[cfg(test)] pub(crate) mod test_util` inside `collision.rs` so the `raycast` and `collision` suites reuse one `CollisionWorld` implementation (unloaded chunks resolve solid); the DDA reach-boundary test pins the exact cut (voxel `20` face at `5.0 m` is reachable at `4.875 m`, voxel `21` is not); also fixed `3` pre-existing `clippy::chunks_exact_to_as_chunks` lints in `mesher.rs` tests plus a doc-list lint in the new `step_character` docs (`cargo clippy -p kubi_core --all-targets -- -D warnings` is now clean, protecting Plan 07's workspace gate). |
| **06** — Headless `ClientVoxelWorld` & Async Chunk Renderer | ✅ **Complete (2026-12-14)** — all three gates green: `cargo test -p kubi_client --no-default-features` (`5/5`), `cargo test -p kubi_client` (`5/5`, `kubi` bin builds), and `cargo check --workspace --all-targets`; `cargo clippy -p kubi_client --all-targets -- -D warnings` kept clean for both feature sets and both `kubi_client` `cargo tree` isolation audits re-ran silent. Deviations: `prepare_mesh_snapshot` reuses Plan 03's `PaddedChunk::from_center_and_fill` for the center copy instead of a manual `[0..32]³` loop; `collect_chunk_mesh_tasks` polls in place via `block_on(poll_once(&mut Task))` — `poll_once` consumes what it polls, so a remove-then-reinsert flow would drop pending tasks (pending tasks stay parked in `in_flight`); missing *diagonal* neighbors at valid `cy` leave their border cells AIR (only cardinals gate readiness) and self-heal via `insert_chunk`'s dirty `3×3×3` propagation; one closure binding avoids the reserved Edition 2024 keyword `gen` (same as Plans 03–04). |
| **07** — Single-Process Playable Sandbox Preview, Controls & HUD | ✅ **Complete (2026-12-14)** — all gates green: `cargo test --workspace` (`47/47`), `cargo test -p kubi_client --no-default-features` (`8/8`), `cargo clippy --workspace --all-targets -- -D warnings` (plus the `--no-default-features` clippy kept clean), `cargo build --workspace`, `cargo run -p kubi_server -- --once`, `cargo run -p kubi_client --bin kubi -- --smoke-test`, and all `4` `cargo tree` isolation audits; the interactive desktop check booted a windowed Vulkan app that ran `60 s` with zero panics (walk/mine feel left for manual verification). Deviations: the plan's spawn formula `surface.max(160) + 2` places the `0.70 m` AABB inside a neighboring column's terrain bump on seed `42` (detail noise rises ±`14` voxels within the footprint, so the AABB overlapped solid voxel `(14, 196, 17)` while `surface(16, 16) == 194`), fixed as `+ 2 + 48` voxels (`12 m` clearance over terrain bumps *and* tree canopies, gravity settles the rest); `bevy 0.20.1` gates `bevy::input::keyboard`/`mouse` behind `bevy/keyboard`+`bevy/mouse` features, so the `kubi_client` bevy dep gained `"keyboard"`, `"mouse"` and `render` gained `"bevy/default_font"` (without an embedded font the HUD `Text` renders nothing); `LocalSandboxPlugin` inserts default `ButtonInput<KeyCode>`/`ButtonInput<MouseButton>`/`AccumulatedMouseMotion`/`AccumulatedMouseScroll` resources and (under `render`) `ChunkRenderState` so it boots standalone under `MinimalPlugins` — the render app's `InputPlugin` keeps feeding those same resources; carve/place clicks require a locked cursor only under the `render` feature (`CursorLockState.locked`/`just_locked`, with the grab frame never mining), and headless tests simulate lock by setting the resource; the HUD FPS reads `Res<DiagnosticsStore>` (`bevy 0.20` moved reading off the `Diagnostics` system param); `Time::delta_secs()` is the `0.20` name for the fixed dt; the sandbox test suite pins exact aim via fly-mode hover + `pitch = -1.54`/`yaw = -π/2` DDA targeting of the topmost border-column voxel, exercising place → overlap-reject → mine → bedrock-immunity in that order. |

---

## 1. Agent Operating Workflow (Mandatory)

1. **Read before editing:** Read the relevant section of `docs/ARCHITECTURE.md` and the active milestone plan file (e.g. `docs/M1A_PLANS.md`) before writing code.
2. **Execute one plan / vertical slice at a time:** Do not move to the next plan or step until `cargo check`, `cargo test`, and crate-boundary checks all exit with code `0`.
3. **Never weaken tests:** Never delete, comment out, relax tolerances on, or `#[ignore]` a failing test assertion to make `cargo test` green. Fix the implementation bug.
4. **Verify crate source locally before guessing APIs:** `lightyear 0.31` docs failed to build on `docs.rs` and LLM pretraining skews toward Bevy `0.14–0.18`. Whenever unsure of a trait, type, or module path, run `cargo fetch` and inspect `~/.cargo/registry/src/*/` directly.
5. **Respect milestone boundaries:** Never pull future-milestone dependencies early. Keep `M1a` free of `lightyear`, `redb`, `avian3d`, and `.wesl` shaders (`lightyear` enters in `M1b`, `redb` in `M1c`, `.wesl` PBR in `M2`, and `avian3d` in `M4`).

---

## 2. 3-Crate Workspace & Compile-Time Isolation Rules

| Crate | Purpose & Allowed Stack | Strictly Forbidden |
| --- | --- | --- |
| `crates/kubi_core` | Shared headless kernel & protocol (`coords`, `materials`, `chunk`, `worldgen`, `mesher`, `raycast`, `collision`, and `M1b+` `protocol`). Uses `bevy_math`, `bevy_ecs`, `bevy_app`, `bevy_reflect`, `fastnoise-lite`, `serde`, `ron`, `postcard`, `lz4_flex` (`lightyear` core/prediction/input in `M1b+`). | `bevy` umbrella crate, `bevy_render`, `bevy_winit`, `bevy_pbr`, `bevy_audio`, `bevy_ui`, `avian3d`, `redb`, `kubi_server`, `kubi_client`, **and standalone `glam`** (always import `Vec2, Vec3, Vec4, IVec3, UVec3, Quat` from `bevy_math` so `glam` versions never conflict). |
| `crates/kubi_server` | Headless `KubiServerPlugin` + standalone `kubi_server` binary (`MinimalPlugins` + `ScheduleRunnerPlugin::run_loop(Duration::from_millis(4))` + `LogPlugin` + `TransformPlugin` + `StatesPlugin`). Owns `redb 5` (`M1c+`) and `avian3d 0.8` (`default-features = false`, `M4+`). | `bevy_render`, `bevy_winit`, `bevy_pbr`, `bevy_audio`, `bevy_ui`, `kubi_client`. |
| `crates/kubi_client` | `KubiClientCorePlugin` (headless-testable under `--no-default-features`) + `#[cfg(feature = "render")] KubiClientRenderPlugin` (`render = ["bevy/3d", "bevy/ui"]`) + `kubi` binary (`required-features = ["render"]`). | `kubi_server`, `redb`, `avian3d` (and zero `bevy_render`, `bevy_winit`, or `bevy_pbr` when compiled with `--no-default-features`). |

- **Mandatory Cargo Dev Profile:** Root `Cargo.toml` must always retain `[profile.dev] opt-level = 1` and `[profile.dev.package."*"] opt-level = 3`. Unoptimized `25 cm` worldgen and greedy meshing run below `5 FPS`.
- **Build both binaries together (`M1b+`):** Because `kubi` launches sibling executable `kubi_server` as an OS child process even in singleplayer, always run `cargo build --workspace` before `cargo run -p kubi_client --bin kubi`.

---

## 3. Non-Negotiable Engine Invariants

### 3.1 Coordinates & `25 cm` Scale (`kubi_core::coords`)
- Uniform grid: `VOXEL_SIZE_METERS = 0.25` (`4` voxels/m), `CHUNK_SIZE = 32` (`8.0 m` chunks, `32,768` voxels/chunk), and `1:1` world-meter transforms (`Transform.translation == WorldPos`).
- Always use `floor()`, `div_euclid`, and `rem_euclid`. **Never** use `/`, `%`, or `as i32` float truncation on coordinates.
- Linear chunk indexing (`((x << 10) | (z << 5) | y)`) is X-major, Z-middle, Y-contiguous (`stride = 1`). Never replace `debug_assert!` bounds checks in `local_index` / `index_to_local` with silent bit-masks.

### 3.2 Heap-Direct Allocation & Zero-Entity Rule
- `ChunkVoxels::Uniform` allocates **0 heap bytes** (`ChunkSkyLight::Uniform` in `M3` likewise allocates 0 heap bytes).
- **Never** allocate `32 KB`–`78 KB` arrays (`[u8; 32_768]`, `[VoxelId; 32_768]`, `[VoxelId; 39_304]`) via `Box::new([fill; LEN])` (allocates on the stack first in debug builds). Always allocate directly on the heap via `vec![fill; LEN].into_boxed_slice().try_into().unwrap()`.
- Any chunk pass (`opaque` or `translucent`) producing `0` quads spawns **zero** Bevy ECS entities, and despawns any prior entity when carved empty.

### 3.3 2-Pass Greedy Meshing & Border Rules (`kubi_core::mesher` & `kubi_client`)
- **Neighbor-readiness gate:** Never schedule a chunk for meshing until all `6` cardinal neighbors exist in `ClientVoxelWorld` (treat `cy < min_cy` as opaque bedrock and `cy >= max_cy` as empty sky).
- **Fast early-out:** Skip meshing immediately when center is `Uniform(AIR)` or when center + all `6` cardinal neighbors are `Uniform(Opaque)`.
- **Border dirty propagation:** Editing any chunk border voxel (`x, y, z ∈ {0, 31}`) must mark all loaded chunks touching that voxel's `3×3×3` corner neighborhood dirty (up to `8` chunks including self) so `25 cm` corner AO never leaves boundary seams.
- **2-pass culling truth table:** `Opaque` emits against non-`Opaque`; `Translucent` emits only against `Empty` or `Translucent` with `self.id < neighbor.id` (**zero** translucent faces against `Opaque` neighbors to prevent Z-fighting).
- **AO & vertex attributes:** Only `Opacity::Opaque` neighbors cast corner AO; never multiply vertex alpha (`albedo[3]`) by AO shade; keep standard Bevy vertex attributes (`POSITION`, `NORMAL`, `COLOR`, `UV_0`).

### 3.4 Character Physics (`kubi_core::collision`)
- Canonical `center`-based AABB: `PLAYER_HALF_EXTENTS = Vec3::new(0.35, 0.90, 0.35)`, `PLAYER_EYE_HEIGHT = 1.62` above feet, `STEP_HEIGHT = 0.52`, `EDIT_REACH_METERS = 5.0`.
- Unloaded chunks resolve as **solid** in collision queries, and an unloaded center chunk freezes velocity and gravity.

### 3.5 Codec, Tombstones & Deterministic Hashing
- `ChunkData.modified` stays `true` even after `compact()` collapses a mined chunk to `Uniform(VoxelId::AIR)` so emptied chunks persist as tombstones.
- `ChunkCodec::encode` always prepends plaintext `CHUNK_CODEC_V1 = 1` before `lz4_flex::compress_prepend_size(&postcard_bytes)` (`M5` introduces `CHUNK_CODEC_V2` with `ChunkExtras`).
- `MaterialRegistry::manifest_hash()` must use a deterministic algorithm (64-bit FNV-1a over canonical bytes), **never** `std::collections::hash_map::DefaultHasher`.

---

## 4. Verified Bevy `0.20.1` / Lightyear `0.31` / Crate Cheat Sheet

| Subsystem | Forbidden Legacy / Broken Pattern | Verified Working API / Config |
| --- | --- | --- |
| **Cargo Features** | `bevy = { features = ["bevy_transform", ...] }`, default `lightyear` or default `avian3d` | `"bevy_transform"` is **not** a feature flag in `bevy 0.20.1` (omit it); `avian3d = { version = "0.8", default-features = false, features = ["3d", "parry-f32", "parallel"] }`; explicit `lightyear = { version = "0.31", default-features = false, ... }` per `docs/ARCHITECTURE.md` §11 |
| **`postcard`** | `postcard = "1"` without `use-std` (`to_allocvec` missing) | `postcard = { version = "1.2", default-features = false, features = ["use-std"] }` |
| **Serde on `ChunkVoxels`** | `#[derive(Serialize, Deserialize)]` on `Box<[T; 32_768]>` (`serde` stops at `[T; 32]`) | Serialize via a private `ChunkVoxelsWire` DTO using `Vec<u8>` / `Vec<VoxelId>` with length & palette-bounds checks on decode |
| **RON Fixed-Size Array Fields** | `albedo: [0.0, 0.0, 0.0, 0.0]` (serde's `deserialize_tuple` requires `(` in ron `0.12.3`; fails with `ExpectedStructLike`) | `albedo: (0.0, 0.0, 0.0, 0.0)` RON tuple syntax for `[f32; N]` fields |
| **Ambient Lighting** | `commands.insert_resource(AmbientLight { ... })` (`AmbientLight` is a `Camera` component) | `commands.insert_resource(GlobalAmbientLight { color, brightness, affects_lightmapped_meshes: true })` |
| **Sun Shadows** | `DirectionalLight { shadows_enabled: true, ..default() }` | `DirectionalLight { shadow_maps_enabled: true, ..default() }` |
| **Translucent PBR** | `StandardMaterial { alpha_mode: AlphaMode::Blend, depth_write_enabled: false, ..default() }` | `StandardMaterial { alpha_mode: AlphaMode::Blend, cull_mode: None, ..default() }` (`AlphaMode::Blend` disables depth writes automatically) |
| **Wireframe Gizmo** | `gizmos.cuboid(transform, color)` | `gizmos.cube(transform, color)` |
| **UI Font Size** | `TextFont { font_size: 15.0, ..default() }` | `TextFont::from_font_size(bevy::text::FontSize::Px(15.0))` |
| **Cursor Grab** | `window.cursor.grab_mode` or `window.cursor_options` | `Query<&mut CursorOptions, With<PrimaryWindow>>` (`bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow}`) |
| **Input & App Events** | `EventReader<MouseMotion>` / `EventWriter<AppExit>` | `Res<AccumulatedMouseMotion>`, `Res<AccumulatedMouseScroll>`, and `MessageReader<T>` / `MessageWriter<T>` (Lightyear: `MessageReceiver<T>` / `MessageSender<T>`) |
| **Mesh Spawning** | `PbrBundle { mesh, material, transform, .. }` | `(Mesh3d(mesh), MeshMaterial3d(mat), Transform::from_translation(pos))` |
| **Observers** | `trigger: Trigger<OnAdd, T>` | `trigger: On<Add<T>>` (`trigger.entity`) |
| **`.wesl` Shaders (`M2+`)** | `.wgsl` `#import` / `#ifdef` | `.wesl` with `import ...;` and `@if(PREPASS_PIPELINE) { ... } @else { ... }` |
| **Lightyear Protocol & Connections (`M1b+`)** | `#[protocol]`, `ChannelDirection`, `ClientConfig` / `ServerConfig`, `InputSystemSet::BufferInputs` | `app.component::<T>().replicate().predict().add_linear_interpolation()`, `app.register_message::<M>().add_direction(...)`, `app.add_channel::<C>(...).add_direction(...)`; `FixedPreUpdate` in `InputSystems::WriteClientInputs`; entity-based `(Client, ReplicationReceiver, ..., NetcodeClient, UdpIo)` + `Connect` and `(Endpoint, ServerUdpIo, NetcodeServer)` + `Start` |

---

## 5. Verification & Dependency-Audit Commands

### Linux System Dependencies (for `kubi_client` `render` feature)
```bash
pkg-config --exists libudev wayland-client xkbcommon x11 xcursor xi xrandr || \
  sudo apt-get update && sudo apt-get install -y pkg-config libudev-dev libwayland-dev libxkbcommon-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev lld
```

### Standard Workspace Verification Gate
```bash
cargo check --workspace --all-targets
cargo test --workspace
cargo test -p kubi_client --no-default-features
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace
```

### Crate-Boundary Isolation Audits
```bash
! cargo tree -p kubi_core | grep -E "bevy_render|bevy_winit|bevy_pbr|bevy_audio|bevy_ui|kubi_server|kubi_client|avian3d|redb"
! cargo tree -p kubi_server | grep -E "bevy_render|bevy_winit|bevy_pbr|bevy_audio|bevy_ui|kubi_client"
! cargo tree -p kubi_client | grep -E "kubi_server|avian3d|redb"
! cargo tree -p kubi_client --no-default-features | grep -E "bevy_render|bevy_winit|bevy_pbr"
```
