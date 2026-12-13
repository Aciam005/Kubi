# Kubi — Voxel Engine Architecture Blueprint

> **Status:** Architecture Blueprint (Adversarial-Reviewed, Vibe-Coding Ready)  
> **Target Tech Stack:** Rust (Edition 2024, `1.100+`) · Bevy `0.20` · Lightyear `0.31` · Avian3D `0.8` · `redb` `5` · `fastnoise-lite` `1.1`

---

## 1. Vision, Design Pillars & Non-Negotiable Invariants

**Kubi** is a performant, cheerful multiplayer voxel sandbox engineered so friends can play together smoothly without sacrificing fine-scale destruction, deep world craftability, or codebase readability. Its architecture synthesizes three distinct inspirations:

| Inspiration | What Kubi Adopts | Architectural Consequence |
| --- | --- | --- |
| **Minecraft** | Horizontally infinite procedural worlds, instant visual legibility, effortless drop-in play with friends | Horizontally unbounded `32³` (`8 m`) chunk streaming, readable 2D-slice greedy meshing, play-with-friends UDP multiplayer working in Milestone 1 (`M1b`) |
| **Vintage Story** | Rich data-driven materials, crisp sunlit atmosphere, cozy dark caves with warm colored light, tangible craftsmanship | Data-driven `MaterialRegistry` (RON), server-synced manifests, Bevy `0.20` clustered colored `PointLight`s + `25 cm` cave Sky Occlusion, `256–512 m` terrain height |
| **Teardown** | Fine-scale carving, structural collapse, physical tumbling debris, crisp stylized PBR surfaces | Uniform **25 cm** (`0.25 m`) voxel grid everywhere, stylized PBR fragment shader extension, server-only `avian3d` dynamic voxel rigid bodies & per-component island detachment with inverse sleep-to-revoxelize settling |

### Non-Negotiable Engine & Vibe-Coding Invariants

1. **Child-process multiplayer-first simulation:** Even in singleplayer, the `kubi` client launches a real headless `kubi_server` OS child process (`127.0.0.1:0` UDP + Lightyear `Netcode`) with stdin-EOF shutdown/flush — using the exact same handshake, `PeerId` lifecycle, and replication path as LAN/internet play while guaranteeing zero shared Bevy global state (`TaskPoolPlugin`, `LogPlugin`) across apps. (`CrossbeamIo` is reserved strictly for single-threaded deterministic `cargo test` suites.)
2. **Compile-time headless & zero-coupling isolation:** `kubi_core` and `kubi_server` never depend on `bevy_render`, `bevy_winit`, `bevy_pbr`, or `bevy_audio`. `kubi_client` never depends on `kubi_server`, `avian3d`, or `redb`.
3. **Zero empty-chunk ECS/RAM bloat & strict tick budgets:** `Uniform` chunks (`Air` or enclosed solid terrain) and 0-quad meshes spawn **zero Bevy ECS entities** and allocate **zero heap voxel/sky buffers**. Every subsystem (meshing, credit-windowed chunk streaming, detachment BFS, lazy colliders, cellular water) is strictly bounded per tick or per frame.
4. **Readable data structures over clever bit-twiddling:** Direct `O(1)` byte/array indexing, standard Bevy vertex layouts with fragment-only `.wesl` extensions, 1:1 world-meter transforms, and proven pure-Rust crates (`redb`, `lz4_flex`, `fastnoise-lite`) replace custom binary sector allocators and 6-axis `u64` bit-transposition.
5. **Automated headless verification guardrails:** Every coordinate, meshing, collision, storage, and networking invariant is enforced by deterministic headless `cargo test --workspace` suites so regressions are caught immediately without manual visual guesswork.

---

## 2. Tech Stack, Target Ecosystem & Mandatory Cargo Dev Profile

| Layer | Crate / Technology | Version | Role & Rationale |
| --- | --- | --- | --- |
| **Language** | Rust | Edition 2024 (`1.100+`) | Safe concurrency and zero-cost abstractions for async meshing, worldgen, and storage |
| **Engine / ECS** | `bevy` | `0.20` | ECS scheduling (`FixedUpdate`, `On<Add<T>>` observers, `AsyncComputeTaskPool`), clustered PBR, `.wesl` shaders, `Atmosphere` |
| **Networking** | `lightyear` | `0.31` | Server-authoritative replication, input buffering, client prediction/rollback, interpolation, `UdpIo` / `ServerUdpIo` + `Netcode` (`CrossbeamIo` for headless tests) |
| **Physics (`M4+`)** | `avian3d` | `0.8` | **Server-only** (`kubi_server`, `default-features = false`) rigid-body solver for dynamic voxel structures, player collider proxies, and lazy static terrain colliders |
| **Noise Worldgen** | `fastnoise-lite` | `1.1` | Pure-Rust, deterministic `f32` noise across platforms for terrain strata, biomes, and client LOD synthesis |
| **Persistence (`M1c`)** | `redb` | `5` | **Server-only** (`kubi_server`) 100% pure-Rust ACID embedded copy-on-write B+tree store behind `trait WorldStorage` |
| **Serialization & Compression** | `serde`, `ron`, `postcard`, `lz4_flex` | `1` / `0.12` / `1` / `0.14` | Human-editable RON material manifests, versioned binary wire/disk payloads, sub-millisecond LZ4 compression |

### Mandatory Day-One Cargo Optimization Profile

Unoptimized Rust debug builds run `25 cm` noise worldgen and greedy meshing at **`< 5 FPS`**. The root workspace `Cargo.toml` must configure dependency optimization from commit one so incremental compiles stay under `~3 s` while runtime simulation runs at `120+ FPS`:

```toml
[profile.dev]
opt-level = 1 # Light optimization for workspace code while keeping fast edit-compile loops

[profile.dev.package."*"]
opt-level = 3 # Full optimization for Bevy, fastnoise-lite, lz4_flex, redb, and avian3d
```

On Linux, pairing this profile with `lld` or `mold` in `.cargo/config.toml` keeps link times fast across multi-crate edits.

---

## 3. World Model, Units & Coordinate System

### 3.1 Granularity & Chunk Geometry

Kubi uses a **uniform 25 cm (`0.25 m`) voxel grid everywhere** rather than mixing `1 m` blocks with sparse micro-blocks. This gives buildings, trees, terrain strata, and explosions cohesive fine-scale destructibility across the entire world.

| Metric | Value | Derived Property |
| --- | --- | --- |
| **Voxel edge length** | `0.25 m` (`VOXEL_SIZE_METERS`) | `4` voxels/meter · `64` voxels/m³ |
| **Chunk dimensions** | `32 × 32 × 32` voxels (`CHUNK_SIZE = 32`) | `8.0 m × 8.0 m × 8.0 m` (`32,768` voxels/chunk) |
| **Sky-occlusion grid (`M3`)** | `32 × 32 × 32` cells per chunk (`Uniform(u8)` or `Box<[u8; 32_768]>`) | Direct `25 cm` (`1:1` voxel) sky exposure; zero heap bytes for uniform air/underground chunks |
| **Default vertical bounds** | `cy ∈ 0..32` (`32` chunks tall) | `256 m` height (`1,024` voxels); configurable up to `512 m` (`cy ∈ 0..64`) |
| **Horizontal bounds** | Horizontally unbounded (`cx, cz ∈ i32`) | Credit-windowed `LOD 0` streaming around players + client-generated distant LOD rings |
| **Binary LOD cascade** | `25 cm → 50 cm → 1 m → 2 m → 4 m` | Power-of-two alignment with `1 m` (`4×4×4` voxels) building grids |

### 3.2 Coordinate Spaces & Negative-Coordinate Rules

Every coordinate space uses distinct Rust newtypes in `kubi_core::coords` to eliminate off-by-one and unit-mismatch bugs:

* **`WorldPos` (`glam::Vec3` / Bevy `Transform`):** Continuous simulation meters. `1.0` unit = `1.0 m` (`4` voxels).
* **`VoxelCoord(pub IVec3)`:** Discrete global 25 cm voxel indices. Voxel `(vx, vy, vz)` occupies `[vx * 0.25, (vx + 1) * 0.25)` on each axis.
* **`ChunkCoord(pub IVec3)`:** Discrete chunk coordinates where chunk `(cx, cy, cz)` spans voxel indices `[cx*32 .. (cx+1)*32)` along each axis.
* **`LocalVoxelCoord(pub UVec3)`:** Coordinates within a chunk, `x, y, z ∈ 0..32`.

```rust
// Negative-coordinate-safe conversions (NEVER use `/` or `%` or `as i32` truncation)
pub fn world_pos_to_voxel(pos: Vec3) -> VoxelCoord {
    VoxelCoord((pos / VOXEL_SIZE_METERS).floor().as_ivec3())
}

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

// X-major Z-then-Y linear index so Y columns are contiguous (stride = 1)
// for fast heightmap fills and vertical sky-occlusion sweeps.
#[inline]
pub const fn local_index(x: u32, y: u32, z: u32) -> usize {
    debug_assert!(x < 32 && y < 32 && z < 32);
    ((x << 10) | (z << 5) | y) as usize
}

#[inline]
pub const fn index_to_local(idx: usize) -> LocalVoxelCoord {
    debug_assert!(idx < 32_768);
    let x = ((idx >> 10) & 31) as u32;
    let z = ((idx >> 5) & 31) as u32;
    let y = (idx & 31) as u32;
    LocalVoxelCoord(UVec3::new(x, y, z))
}
```

> **Strict Rule:** Out-of-bounds local indices must be caught immediately by `debug_assert!` in development and testing — **never** silence out-of-range coordinates with bitwise wrapping masks.

### 3.3 1:1 Meter Coordinate Invariant (`Transform.translation == WorldPos`)

Kubi keeps a **single canonical meter coordinate space** across server physics, client prediction, Lightyear replication, raycasts, `PointLight`s, chunk mesh transforms, and world-space `.wesl` micro-grain shaders (`Transform.translation == WorldPos`). Within a `±8,192 m` (`16 km × 16 km`) play area around spawn, `32`-bit `f32` precision is `≤ 1 mm` (`< 1/250th` of a `25 cm` voxel), eliminating dual-origin translation bugs across the entire `M1–M6` roadmap.

---

## 4. Workspace Architecture, Crate Boundaries & File Layout

Kubi uses a **3-crate Cargo workspace** (`kubi_core`, `kubi_server`, `kubi_client`) where **`kubi_client` has zero dependency on `kubi_server`**, enforcing true headless compilation of `kubi_server` and clean child-process isolation while keeping shared ECS/Lightyear protocol types in `kubi_core` to avoid Rust Orphan Rule (`E0117`) wrappers:

```mermaid
flowchart TD
    Core["kubi_core (Coords, ChunkVoxels, MaterialRegistry, worldgen, 2D greedy mesher, DDA, swept-AABB, Lightyear protocol)"]
    Server["kubi_server (Headless KubiServerPlugin, RedbWorldStorage, credit-windowed streaming, edit validation, M4+ avian3d, kubi_server bin)"]
    Client["kubi_client (KubiClientCorePlugin, KubiClientRenderPlugin, child-process launcher, kubi bin)"]

    Server --> Core
    Client --> Core
```

### Crate Responsibilities & Dependency Rules

| Crate | Allowed Heavy Deps | Forbidden Deps | Responsibility |
| --- | --- | --- | --- |
| `kubi_core` | `glam` / `bevy_math`, `bevy_ecs`, `bevy_app`, `bevy_reflect`, `lightyear` (shared protocol/prediction), `fastnoise-lite`, `serde`, `ron`, `postcard`, `lz4_flex` | `bevy_render`, `bevy_winit`, `bevy_pbr`, `bevy_audio`, `bevy_ui`, `avian3d`, `redb` | Shared kernel & contract: coordinates, `ChunkVoxels`, `MaterialRegistry`, versioned `ChunkCodec` (LZ4), deterministic noise worldgen, pure-CPU 2D-slice greedy mesher (`MeshBuffers`), `dda_raycast`, 3-phase `step_character`, `DynamicBodyTransform`, and Lightyear `0.31` channels/messages/components |
| `kubi_server` | `kubi_core`, `bevy` (`MinimalPlugins`, `bevy_log`, `bevy_transform`, `bevy_state`), `lightyear` (`server`, `udp`, `netcode`), `redb` (`M1c`), `avian3d` (`default-features = false`, `M4+`) | `bevy_render`, `bevy_winit`, `bevy_pbr`, `bevy_audio`, `bevy_ui` | Headless `KubiServerPlugin` + **`crates/kubi_server/src/main.rs`** binary (`kubi_server`): `ServerWorld`, `RedbWorldStorage`, credit-windowed chunk streaming, edit validation, batched `redb` saves + stdin-EOF/Ctrl-C flush, and `M4+` server-only `avian3d` physics |
| `kubi_client` | `kubi_core`, `bevy`, `lightyear` (`client`, `udp`, `netcode`) | `kubi_server`, `avian3d`, `redb` | Library split into `KubiClientCorePlugin` (headless-testable `ClientVoxelWorld`, Lightyear prediction/interpolation, edit requests) and `KubiClientRenderPlugin` (behind default `render` Cargo feature: `AsyncComputeTaskPool` meshing, zero-entity empty-chunk culling, Bevy `Mesh3d`, PBR/WESL materials, clustered `PointLight`s, camera, DDA gizmo, HUD), plus **`crates/kubi_client/src/main.rs`** (`[[bin]] name = "kubi"`, local child-process host / `--host` / `--connect`) |

### Planned Workspace Directory Tree

```text
Kubi/
├── Cargo.toml                  # Workspace members + mandatory [profile.dev] opt-level settings
├── assets/
│   ├── materials.ron           # Canonical MaterialRegistry data
│   └── shaders/
│       └── voxel_pbr.wesl      # M2 fragment-only ExtendedMaterial shader
└── crates/
    ├── kubi_core/src/
    │   ├── lib.rs
    │   ├── coords.rs           # VoxelCoord, ChunkCoord, LocalVoxelCoord, local_index
    │   ├── chunk.rs            # ChunkVoxels, ChunkData, ChunkCodec (versioned LZ4)
    │   ├── materials.rs        # VoxelId, Opacity, MaterialDef, MaterialRegistry
    │   ├── worldgen.rs         # Deterministic fastnoise-lite terrain & tree generator
    │   ├── mesher.rs           # Pure-CPU 34³ 2-pass greedy mesher + corner AO
    │   ├── raycast.rs          # Voxel DDA raycast
    │   ├── collision.rs        # Canonical player constants + 3-phase step_character
    │   └── protocol.rs         # Shared Lightyear 0.31 components, messages, channels, PlayerInput
    ├── kubi_server/src/
    │   ├── lib.rs              # KubiServerPlugin (used by binary & headless CrossbeamIo E2E tests)
    │   ├── main.rs             # Standalone headless `kubi_server` binary + stdin-EOF watchdog
    │   ├── world.rs            # ServerWorld, credit-windowed chunk streaming, edit validation
    │   ├── storage.rs          # M1c WorldStorage trait + RedbWorldStorage
    │   └── physics.rs          # M4+ server-only avian3d, detachment BFS, inverse revoxelization
    └── kubi_client/src/
        ├── lib.rs              # KubiClientCorePlugin + #[cfg(feature = "render")] KubiClientRenderPlugin
        ├── main.rs             # `kubi` client binary + child-process `kubi_server` launcher
        ├── world.rs            # ClientVoxelWorld, prediction & server-confirmed delta application
        └── render/             # Chunk mesh tasks, 2-pass materials, sky/lights, DDA gizmo, HUD
```

---

## 5. Simple Array Palette Chunks & Material Registry

### 5.1 Plain-Array Palette Chunks (`ChunkVoxels`)

Rather than maintaining complex variable-bit-width `u64` bit-packing and live bit-width repacking code, `ChunkVoxels` uses **three simple, `O(1)`-indexed variants** at runtime and relies on `lz4_flex` for sub-millisecond disk/wire compression:

```rust
pub enum ChunkVoxels {
    /// ~2 bytes inline, 0 heap bytes: pure air, deep solid stone, or uniform ocean
    Uniform(VoxelId),
    /// 32 KB flat u8 array + compact palette (covers 99.99% of surface & built chunks)
    Palette8 {
        palette: Vec<VoxelId>, // up to 256 unique materials in this chunk
        indices: Box<[u8; 32_768]>,
    },
    /// 64 KB fallback only if a single chunk ever exceeds 256 distinct materials
    Direct16(Box<[VoxelId; 32_768]>),
}
```

| Variant | Palette Capacity | Runtime RAM (`32³`) | Typical LZ4 Payload | Typical Terrain Example |
| --- | --- | --- | --- | --- |
| `Uniform(VoxelId)` | `1` | **0 heap B** (`~2 B`) | `~12 B` (or omitted via column bitmask) | Underground deep stone, open sky, solid ocean interior |
| `Palette8` | `2..=256` | **32 KB** (`Box<[u8; 32_768]>`) | **~1 – 2.5 KB** | Surface terrain, caves, forests, player builds |
| `Direct16` | `257..=65,535` | **64 KB** (`Box<[VoxelId; 32_768]>`) | **~4 – 12 KB** | Extreme multi-material builds |

* **Trivial mutation & promotion:** `set(x, y, z, id)` checks `Uniform` (no-op if equal, promotes to `Palette8` with `2` entries if different); inside `Palette8`, it appends to `palette` or falls back to `Direct16` only if `palette.len() == 256`. Zero bit-shift math.
* **Automatic compaction & persistence tombstone:** `compact()` strips unused palette entries and collapses back to `Uniform(id)` (freeing the `32 KB` buffer immediately) whenever all `32,768` voxels share one `VoxelId`. Crucially, **`ChunkData` keeps a `modified: bool` flag** so a player-mined chunk that collapses to `Uniform(AIR)` is still saved to disk rather than regenerating its original terrain on reload.

### 5.2 Data-Driven `MaterialRegistry` (`assets/materials.ron`)

All voxel types are identified by `VoxelId(pub u16)` (`VoxelId::AIR = VoxelId(0)`) and configured via `assets/materials.ron` rather than hardcoded enums:

```rust
pub enum Opacity {
    Empty,       // Air — skipped by mesher and solid collision
    Opaque,      // Stone, Grass, Wood — culls adjacent faces & casts corner AO
    Translucent, // Water, Glass, Ice — AlphaMode::Blend (depth_write_enabled: false)
}

pub struct MaterialDef {
    pub id: VoxelId,
    pub name: String,
    pub opacity: Opacity,
    pub albedo: [f32; 4],         // Linear RGBA base color (alpha < 1.0 for Translucent)
    pub roughness: f32,           // 0.0..=1.0
    pub metallic: f32,            // 0.0..=1.0
    pub emissive: [f32; 3],       // HDR emissive RGB (e.g., lanterns, magma)
    pub density: f32,             // kg/m^3 for server Avian3D dynamic rigid bodies
    pub hardness: f32,            // Mining / tool resistance
    pub blast_resistance: f32,    // Explosion attenuation
    pub structural_strength: f32, // Detachment anchor strength (0.0 = immovable bedrock)
    pub sound_group: String,      // Audio cue category ("stone", "wood", "dirt", "glass", "water")
}
```

On connection, the server sends `MaterialManifestMsg { registry }` over `MetaChannel` (verifying `manifest_hash()`), guaranteeing server and clients agree on material IDs, opacity, collision rules, and PBR appearance even when mods or world packs customize `materials.ron`.

### 5.3 Versioned `ChunkCodec` & Deferred `ChunkExtras` (`M5`)

Because `postcard` uses a compact non-self-describing binary wire/disk format, `ChunkCodec::encode` **always prepends a `1`-byte format version tag** (`const CHUNK_CODEC_V1: u8 = 1`) before `lz4_flex::compress_prepend_size(&postcard_bytes)`. `M1–M4` keep `ChunkVoxels` free of unused per-voxel hash maps (`CHUNK_CODEC_V1`); **`ChunkExtras` (`fluid_levels`, `scorch`, `damage`) is deferred cleanly to `M5` as `CHUNK_CODEC_V2`**, keeping early milestones clean and preventing save-schema churn.

---

## 6. Rendering Pipeline, 2-Pass Greedy Meshing & Grid-Aligned LODs

### 6.1 Readable 2D-Slice Greedy Meshing (`34³` Padded Volume)

Kubi favors clear, debuggable CPU greedy meshing running asynchronously on `AsyncComputeTaskPool` (`~0.2–0.4 ms` per surface chunk):

1. **Neighbor Readiness Gate & Owned `34³` `PaddedChunk` Snapshot:**
   * **Unloaded-neighbor rule:** Do not schedule a chunk for meshing until all `6` cardinal neighbor chunks exist in `ClientVoxelWorld` (treating `cy < 0` as `Opaque` bedrock and `cy >= max_cy` as `Empty` sky). This prevents underground X-ray cave flashes and redundant remesh churn while streaming.
   * **Dirty-neighbor rule:** Editing a chunk border voxel (`x, y, z ∈ {0, 31}`) must mark all adjacent chunks touching that voxel's `3×3×3` corner neighborhood dirty (up to `7` neighbors at a chunk corner) so `25 cm` corner AO never leaves boundary seams.
   * **Fast early-out & simple owned copy:** Skip meshing immediately if the center chunk is `Uniform(AIR)` — or if it is `Uniform(Opaque)` and all `6` cardinal neighbor chunks are `Uniform(Opaque)`. Otherwise, copy the `32³` center chunk plus a `1`-voxel border from up to `26` neighbors into an owned `Box<[VoxelId; 39_304]>` (`~78 KB`, `~1.5 µs` allocation — no cross-thread object pool boilerplate).
2. **Exact 2-Pass Face-Culling Truth Table (`±X, ±Y, ±Z`):**
   For each axis and slice `0..32`, emit a face into the `32 × 32` slice buffer storing `(VoxelId, packed_4x_ao_u8, sky_light_u8)` strictly according to:
   * **`Opaque` voxel:** Emit an `opaque` face **iff** the neighbor voxel is **not** `Opaque` (`Empty` or `Translucent`).
   * **`Translucent` voxel:** Emit a `translucent` face **iff** the neighbor is `Empty`, **or** the neighbor is `Translucent` with `self.id < neighbor.id` (e.g., `Water` next to `Glass` emits one clean boundary face; `Translucent` next to `Opaque` emits **zero** faces so lakebeds and window frames never Z-fight!).
   * Greedily expand maximal `(w × h)` rectangles over matching `(VoxelId, packed_4x_ao_u8, sky_light_u8)` cells in ~130 lines of straightforward array loops.
3. **Opaque-Only Corner AO & Diagonal Flip:**
   * Evaluate the `3` adjacent neighbor voxels (`side1`, `side2`, `corner`) at each quad vertex. **Only `Opacity::Opaque` neighbors contribute occlusion** (`ao ∈ 0..=3`), preventing water or glass from turning lakebeds and window frames pitch black.
   * Flip the quad triangle diagonal whenever `ao0 + ao2 < ao1 + ao3` to eliminate triangular shading anisotropy.
4. **Two Clean Pass Buffers & Zero-Entity Rule:**
   * Emit separate `MeshBuffers` scaled by `0.25 m` with verified CCW outward triangle winding:
     * `opaque` → `StandardMaterial` (`AlphaMode::Opaque`)
     * `translucent` → `StandardMaterial` (`AlphaMode::Blend`, `depth_write_enabled: false` for water, glass, and ice)
   * **Zero-Entity Rule:** If a chunk produces `0` quads for a pass, spawn **no** Bevy `Mesh3d` entity for that pass (and despawn any prior entity if a chunk is carved completely empty).

### 6.2 Standard Bevy Vertex Attributes & Fragment-Only `.wesl` PBR (`M1 → M2`)

To keep Bevy `0.20`'s automatic `Mesh::compute_aabb()` frustum culling, depth prepass, and `CascadedShadowMaps` (`CSM`) working untouched without maintaining custom vertex/shadow shaders:

* **Keep Standard Bevy Vertex Attributes:** Emit `Mesh::ATTRIBUTE_POSITION` (`Float32x3`), `ATTRIBUTE_NORMAL` (`Float32x3`), `ATTRIBUTE_COLOR` (`Float32x4` carrying `albedo * ao_shade * sky_light`), and `ATTRIBUTE_UV_0` (`Float32x2` carrying `[material_id as f32, damage_or_scorch]`).
* **VRAM Budget:** `3,000` loaded surface chunks × `~2,500` greedy-meshed vertices × `48` bytes = **`~360 MB` VRAM**, easily fitting modern integrated and discrete GPUs.
* **Milestone 1 (`M1a`):** Uses stock Bevy `StandardMaterial` with vertex colors (`albedo * ao_shade * sky_light`) **without** per-voxel vertex color jitter — guaranteeing maximal greedy quad merging (`10×–30×` fewer triangles on flat terrain and walls).
* **Milestone 2 (`M2`):** Adds a ~40-line **fragment-only** `.wesl` `ExtendedMaterial<StandardMaterial, VoxelMaterialExt>` reading a fixed GPU uniform array `#[uniform(100)] materials: [GpuMaterial; 256]` (`8 KB` total, WebGL2/cross-GPU safe). Inside the fragment shader:
  * Decode material ID safely with `let mat_id = u32(round(in.uv.x));` (preventing GPU barycentric `f32` interpolation drift from truncating `12.0` to `11`).
  * Compute crisp `25 cm` per-voxel color/grain variation in world space (`let vox = floor(in.world_position.xyz * 4.0 - in.world_normal * 0.01);`) so greedy-merged quads still exhibit fine `25 cm` surface texture!
  * Apply per-material `roughness`, `metallic`, `emissive`, and blast-scorch tinting (`in.uv.y`), and preserve `@if(PREPASS_PIPELINE)` handling matching Bevy `0.20`'s `extended_material.wesl`. All shaders use Bevy `0.20` `.wesl` syntax (`import ...;` and `@if(...)`).

### 6.3 Grid-Aligned Skirted Distant Binary LOD Rings (`M3`)

Because `25 cm` chunks cover `8 m` horizontally, viewing `512–1,024+ m` at full resolution would explode server bandwidth and entity counts. Kubi keeps `LOD 0` tight and generates distant terrain **locally on the client from `WorldMeta::seed`**:

| Ring Level | Voxel Size | Chunk Footprint | Typical Range | Data Source & Purpose |
| --- | --- | --- | --- | --- |
| **LOD 0** | `0.25 m` (`25 cm`) | `8 m` | `0 – 80 m` | Authoritative server-streamed chunks: full destructible gameplay, physics, fine builds |
| **LOD 1** | `0.50 m` (`50 cm`) | `16 m` | `80 – 160 m` | Client seed-synthesized `2×2×2` dominant-material downsample (zero server bandwidth) |
| **LOD 2** | `1.00 m` (`1 m`) | `32 m` | `160 – 384 m` | Mid-distance hills, forests, valley silhouettes |
| **LOD 3–4** | `2.00 m – 4.00 m` | `64 – 128 m` | `384 – 1,024+ m` | Horizon mountains, oceans, and sky silhouettes |

* **Octant Alignment & Overlap Prevention:** Every LOD ring boundary snaps to exact multiples of the **next coarser** grid (`16 m`, `32 m`, `64 m`, `128 m`). Each `16 m` `LOD 1` chunk is suppressed **only when all `2×2×2` child `LOD 0` chunks inside it are streamed and meshed** (repeating recursively per `2×2×2` octant across `LOD 1 ↔ 2 ↔ 3 ↔ 4`), preventing `LOD 0` and `LOD 1` meshes from ever overlapping and Z-fighting.
* **Perimeter Skirts:** `LOD 1+` chunk meshes extrude a `1`-cell downward skirt along exposed chunk edges so resolution transitions between `LOD N` and `LOD N+1` never reveal bright sky cracks.

---

## 7. Pragmatic Three-Layer Lighting Architecture

Flood-filling Minecraft-style `0..15` RGB block light at `25 cm` resolution creates a scaling trap, while maintaining a 4-channel `50 cm` GPU 3D texture atlas adds shader complexity and leaks sunlight through `25 cm` walls/roofs. Kubi combines Bevy `0.20`'s native clustered renderer with a direct `25 cm` sky-occlusion array:

1. **Direct Sun & Atmospheric Sky (Bevy PBR):** Real-time `DirectionalLight` with Cascaded Shadow Maps (`CSM`) + Bevy `Atmosphere` sky + aerial perspective distance fog for cheerful sunlit exteriors.
2. **25 cm Micro-Crevice AO (Greedy Mesher):** Opaque-only baked per-voxel corner AO (`0..=3`) computed at full `25 cm` resolution during greedy meshing gives every carved bevel, brick ledge, and cave wall crisp contact darkening at zero runtime shader cost.
3. **Coalesced Clustered `PointLight`s + Direct `25 cm` Cave Sky Occlusion (`M3`):**
   * **Coalesced Colored Dynamic Lights (`PointLight`):** Emissive voxels (torches, lanterns, magma, explosion flashes) spawn/pool Bevy `0.20` clustered `PointLight`s with **`shadows_enabled: false` by default** (avoiding 6 cubemap shadow passes per light). Adjacent emissive voxels in a chunk are coalesced into connected cluster centroids (**`≤ 8` lights per chunk**, scaling range/intensity by cluster size) and globally pooled to the **`≤ 128` nearest active lights** so a `4 m × 4 m` magma pool never exhausts Bevy's light clusters.
   * **Direct `25 cm` (`32³`) 1-Channel Sky Exposure (`ChunkSkyLight`):**
     * Uses `ChunkSkyLight::Uniform(u8)` (`0` deep underground, `15` open sky — **0 heap bytes** for ~90% of chunks!) or `ChunkSkyLight::Grid(Box<[u8; 32_768]>)` (`32 KB` only for surface, cave-mouth, and building chunks).
     * Vertical top-down column sweep + `1`-channel BFS propagates sky exposure (`0..=15`) asynchronously on worker threads, and greedy meshing simply reads `sky_at(voxel + face_normal)` directly into vertex colors — **completely leak-proof against `25 cm` player walls and `25 cm` roofs**, with zero coarse-cell bit-packing math.

---

## 8. Hybrid Physics & Bounded Teardown-Style Destruction

### 8.1 Character Physics: Deterministic 3-Phase Swept-AABB Grid Controller

Standard physics capsules snag unpredictably on `25 cm` voxel stairs and add jitter to rollback netcode. Players and ground mobs use a **pure-Rust deterministic swept-AABB voxel-grid kinematic controller** (`kubi_core::collision::step_character`):

* **Canonical Shared Dimensions:**
  * `PLAYER_HALF_EXTENTS`: `Vec3::new(0.35, 0.90, 0.35)` (`0.70 m × 1.80 m × 0.70 m` box — fits cleanly through `3`-voxel / `0.75 m` gaps and `4`-voxel / `1.00 m` doorways with comfortable `f32` margin).
  * `PLAYER_EYE_HEIGHT`: `1.62 m` above feet.
  * `STEP_HEIGHT`: `0.52 m` (climbs `2`-voxel / `0.50 m` stairs seamlessly).
  * `EDIT_REACH_METERS`: `5.0 m`.
* **Unloaded-Chunk Solidity & Spawn-Freeze Rule:** Any voxel coordinate in an unloaded chunk resolves as **Solid** during collision queries. In addition, if the chunk containing a character's center is not yet loaded locally (or, on the server, not yet acked as streamed to a newly joined client), **freeze velocity and gravity** on both server and client so login never causes a 1-second rollback storm.
* **Exact 3-Phase Sweep Contract:**
  1. **Vertical Sweep (`Y`):** Sweep velocity `vy * dt` vertically first to resolve floor/ceiling contact and compute `grounded: bool`.
  2. **Horizontal Sweep (`dx, dz`):** Sweep horizontally along `X` and `Z`, resolving the axis with the **earliest time-of-impact (`TOI`)** first so diagonal movement never biases toward one wall.
  3. **Conditional Auto-Step-Up (`step_height = 0.52 m`):** *Only if `grounded == true` and horizontal movement was blocked*, test an alternate path from the pre-horizontal pose: sweep `+Y` up to `0.52 m` (stopping cleanly at low ceilings) → sweep `(dx, dz)` → sweep `-Y` up to `0.52 m`. Accept the stepped pose **only** if horizontal travel strictly increased **and** the final `-Y` sweep landed on solid ground (preventing accidental stepping off ledges into mid-air or clipping low tunnels).
* Runs identically in `kubi_server` and `kubi_client` (`With<Predicted>`) inside `FixedUpdate`.

### 8.2 Server-Only Dynamic Voxel Bodies & Lazy Terrain Colliders (`avian3d` `0.8`, `M4`)

`avian3d` runs **strictly inside `kubi_server`** (`default-features = false, features = ["3d", "parry-f32", "parallel"]`). `kubi_client` has zero `avian3d` dependency, avoiding client rollback hook panics, duplicate terrain collider generation, and heavy client compile times:

* **Dynamic Voxel Rigid Bodies:** Each detached structure (felled tree, collapsing wall, bridge section, blast chunk) stores a compact local voxel grid + `Collider::compound` built by greedy-merging its solid voxels into minimal 3D cuboids, with mass, center of mass, and inertia derived from `MaterialDef::density`.
* **Kinematic Player Collider Proxies:** For each connected player, `kubi_server` updates a kinematic `RigidBody::Kinematic` + `Collider::cuboid(0.70, 1.80, 0.70)` matching their `PlayerPosition`, so players can push and walk across tumbling debris without bringing `avian3d` into client prediction.
* **Lazy Static Terrain Colliders:** Static terrain chunks do *not* generate physics colliders on load. A spatial monitor on `kubi_server` builds/invalidates greedy-merged `Collider::compound` boxes **only for chunks intersecting active dynamic bodies' expanded wake AABBs**.
* **Client Visual Sync (Zero `avian3d` Types in Protocol):** `kubi_core` defines a plain `DynamicBodyTransform { pub pos: Vec3, pub rot: Quat }` (implementing Bevy/Lightyear `Ease`). After physics steps, a 5-line `kubi_server` system copies Avian `(Position, Rotation)` into `DynamicBodyTransform`, which replicates to clients as `Interpolated` visual `Mesh3d` entities.

### 8.3 Per-Component Detachment BFS & Inverse Sleep-to-Revoxelize (`M4`)

To make entire `8–12 m` trees and unsupported buildings collapse cleanly without triggering mountain-sized flood-fills, misclassifying severed trees as anchored, or leaving Swiss-cheese holes:

1. **Per-Component Lock-Step BFS with Union-Find Merging:**
   * When voxels are destroyed, collect all remaining solid neighbor voxels adjacent to the destroyed region as distinct candidate seeds.
   * Advance active candidate queues in lock-step (`1` step per active component per round) using Union-Find to merge queues that meet.
   * **Per-component anchor budget:** Track `MAX_ISLAND_VOXELS = 4,096` **independently per connected component** (not globally across all seeds!). A component is marked `Anchored` — and immediately stops expanding — if it reaches `vy == 0`, an immovable material (`structural_strength == 0.0`), an unloaded chunk, merges with an `Anchored` component, or visits `4,096` voxels of its own. Thus a `2,500`-voxel tree adjacent to solid ground stops expanding the ground at `4,096` while the severed tree finishes cleanly and detaches!
2. **Inverse Sleep-to-Revoxelize Lifecycle:**
   * Tiny fragments (`< 8` voxels) spawn as short-lived physical debris that despawns after `10–15 s`.
   * Larger dynamic voxel rigid bodies at rest (`linear_vel < ε && angular_vel < ε` for `2.0 s`, with **no overlapping player AABB**) revoxelize into the static world using **inverse target-cell sampling**: iterate each `25 cm` world cell inside the body's world AABB, transform the cell center into the body's local grid, and place the sampled voxel into the world (skipping occupied world cells or displacing up `1` cell if open, never overwriting existing builds, and suppressing detachment BFS during revoxelization writes). This prevents rotated `45°` bodies from leaving internal air holes and guarantees automatic `redb` persistence.

### 8.4 Bounded Cellular Water & Scorching (`M5`)

* Separate `opaque` and `translucent` geometry pipelines exist from `M1a` so `Water`, `Glass`, and `Ice` render cleanly without late mesher rewrites.
* Milestone 5 adds a tick-budgeted cellular fluid solver using `ChunkExtras::fluid_levels` (`CHUNK_CODEC_V2`), prioritizing active fluid fronts near player edits with a per-chunk client remesh cooldown (`~10 Hz`) so breaching a `25 cm` dam drains water naturally without saturating server CPU or client meshing queues.

---

## 9. Child-Process UDP + Netcode Multiplayer Architecture (`M1b` Onward)

### 9.1 Process Isolation, Handshake & Clean Shutdown Model

```text
┌─────────────────────────────────────────────┐     UDP + Netcode     ┌────────────────────────────────────────────┐
│       Process 1: `kubi` (ClientApp)         │ ◄───────────────────► │  Process 2: `kubi_server` (Headless OS     │
│                                             │     Lightyear 0.31    │  child process or standalone VPS server)   │
│  • DefaultPlugins (Window, GPU, Audio)      │   (127.0.0.1:0 or     │                                            │
│  • ClientPlugins { tick: 60 Hz }            │    <host_ip:port>)    │  • MinimalPlugins (4 ms loop) + Log +      │
│  • KubiClientCorePlugin (prediction,        │                       │    Transform + States + ServerPlugins      │
│      ClientVoxelWorld, edit requests)       │   stdin EOF Watchdog  │  • KubiServerPlugin (ServerWorld,          │
│  • KubiClientRenderPlugin (async mesher,    │ ────────────────────► │    WorldGenerator, RedbWorldStorage M1c,   │
│      Mesh3d, clustered lights, DDA, HUD)    │  (Flush redb & exit)  │    credit-windowed streaming, M4+ Avian)   │
└─────────────────────────────────────────────┘                       └────────────────────────────────────────────┘
```

* **One Unified Runtime Path via OS Child Process:**
  * **Singleplayer:** `kubi` spawns sibling executable `kubi_server --bind 127.0.0.1:0 --parent-stdin-watchdog --world <path>` with piped `stdin`/`stdout`.
  * **Host & Play (`--host 0.0.0.0:7777`):** `kubi` spawns `kubi_server --bind 0.0.0.0:7777 --parent-stdin-watchdog --world <path>` and connects locally to `127.0.0.1:7777` while friends join via `--connect <ip>:7777`.
  * **Dedicated Server:** Run `kubi_server --bind 0.0.0.0:7777 --world <path>` standalone on any headless Linux/Windows/macOS machine (zero GPU/window/audio shared library dependencies).
* **Deterministic Socket Handshake:** Once Lightyear `ServerUdpIo` binds its socket, `kubi_server` emits `KUBI_SERVER_BOUND=<ip>:<port>\n` on `stdout` and flushes; `kubi` parses that line and connects `NetcodeClient` + `UdpIo` to that exact address.
* **Headless Server Pacing & Crash-Safe Shutdown:** `kubi_server` sets `ScheduleRunnerPlugin::run_loop(Duration::from_millis(4))` so it never busy-spins a CPU core at 100%, and includes `TransformPlugin`, `StatesPlugin`, and `LogPlugin`. Under `--parent-stdin-watchdog`, an OS pipe reader blocks on `stdin`: when `kubi` exits or crashes, `stdin` reaches `EOF`, triggering `AppExit` so `kubi_server` commits all dirty chunks and player positions in one final `redb` transaction (`kubi` waits up to `5 s` for graceful child exit).
* **Headless E2E Tests:** Automated integration tests swap `UdpIo` for Lightyear's `CrossbeamIo` in a **single-threaded deterministic loop** (`server_app.update(); client_app.update();`) so `cargo test --workspace` exercises full Client/Server replication with zero OS sockets, zero threads, and zero timing flakiness.

### 9.2 Network Protocol & Credit-Windowed Streaming

| Data Category | Lightyear Mechanism | Direction | Notes |
| --- | --- | --- | --- |
| **Material Manifest** | `MetaChannel` (`OrderedReliable`) | S → C | `MaterialManifestMsg` sent on `Connected` (`manifest_hash` verified) |
| **Player Entities** | Replicated ECS (`PlayerId`, `PlayerPosition`, `PlayerVelocity`, `PlayerLook`, `PlayerMovementState`) | S → C | Local player is `Predicted`; remote players are `Interpolated` |
| **Player Movement Input** | `lightyear::input::native::InputPlugin::<PlayerInput>` | C → S | Buffered in `FixedPreUpdate` (`InputSystems::WriteClientInputs`), redundant packet history against loss |
| **Dynamic Voxel Bodies (`M4`)** | Replicated ECS (`DynamicBodyTransform`, `DynamicBodyData`) | S → C | Server-simulated in `avian3d`; `Interpolated` visual meshes on clients via `Ease` |
| **Full Chunks & Column Masks** | `ChunkBulkChannel` (`UnorderedReliable`) | S → C | **Credit-windowed (`≤ 32` in-flight chunks/client)** sorted by distance + view cone; pure-air columns skipped via compact column bitmasks; `ChunkCodec` LZ4 (`~1.5 KB`/chunk) |
| **Voxel Edits & Blasts** | `VoxelDeltaChannel` (`OrderedReliable`) | C ↔ S | **Server-confirmed edits:** client plays local audio/tool visual immediately, but mutates `ClientVoxelWorld` only upon receiving validated `VoxelBatchDeltaMsg` from `kubi_server` (eliminating ghost terrain desyncs) |

---

## 10. Pure-Rust ACID Persistence with `redb` (`kubi_server::storage`, `M1c`)

Kubi stores world saves using **`redb` (`5`)**, a 100% pure-Rust embedded copy-on-write B+tree key-value store (zero C/SQLite dependencies), isolated strictly inside `kubi_server` behind `trait WorldStorage`:

### 10.1 Directory & Database Schema

```text
<world_dir>/
  world.redb   # Single pure-Rust ACID database file (copy-on-write B+trees)
```

Inside `world.redb`:
* **`"meta"` table (`&str` → `&[u8]`):** Postcard-encoded `WorldMeta` (`seed`, `min_cy`, `max_cy`, `materials_hash`, `spawn_pos`).
* **`"chunks"` table (`(i32, i32, i32)` → `&[u8]`):** Modified chunks keyed directly by `(cx, cy, cz)`, storing `ChunkCodec::encode(...)` (version tag + Postcard + `lz4_flex`). Untouched chunks regenerate deterministically from `WorldMeta::seed`. **Any chunk with `modified == true` — including chunks mined down to `Uniform(AIR)` — is persisted** so emptied caves stay empty across restarts.
* **`"players"` table (`u64` → `&[u8]`):** Postcard-encoded `PlayerSave { pos, look }` keyed by `PeerId` so friends rejoin where they logged out.

### 10.2 Batched Transaction Protocol & Arbitrary Height Support

1. **Zero hard-coded slot limits:** Keying chunks by `(i32, i32, i32)` naturally supports `256 m` (`cy ∈ 0..32`), `512 m` (`cy ∈ 0..64`), or deeper underground caves with zero fixed header offsets.
2. **Single-`fsync` batched commits:** Every `5 s` autosave (and on clean shutdown / stdin `EOF`), `RedbWorldStorage::save_batch()` opens **one** `write_txn`, writes all dirty chunks (`10` or `500`) and dirty player records, and performs **one** ACID `write_txn.commit()` — eliminating per-chunk `fsync` stalls and custom region compaction completely.
3. **Crash safety:** `redb`'s copy-on-write double-buffered root pages guarantee that power loss mid-save leaves the previous committed generation completely intact.

---

## 11. AI Agent Guardrails: Bevy `0.20` & Lightyear `0.31` API Cheat Sheet

Because `lightyear 0.31.0` docs failed to build on `docs.rs` and LLM pretraining weights heavily bias toward older Bevy `0.14–0.18` and Lightyear `0.16–0.25` APIs, AI coding agents working on Kubi **must** follow these verified rules:

1. **Inspect local crate sources first:** Run `cargo fetch` and read `~/.cargo/registry/src/*/lightyear-*` and `~/.cargo/registry/src/*/bevy_*-0.20*` directly whenever unsure of a trait bound or module path.
2. **Build both workspace binaries together:** Because `kubi` launches the `kubi_server` child binary from the same executable directory, run `cargo build --workspace` before running `cargo run -p kubi_client --bin kubi`.
3. **Explicit Lightyear & Avian Cargo Features:** `lightyear = "0.31"` disables `udp`, `netcode`, `crossbeam`, and `input_native` by default, while `avian3d = "0.8"` enables `debug-plugin` (`bevy_render`) by default:
   * `kubi_core`: `lightyear = { version = "0.31", default-features = false, features = ["replication", "prediction", "interpolation", "input_native"] }`
   * `kubi_server`: `lightyear = { version = "0.31", default-features = false, features = ["server", "udp", "netcode", "input_native", "crossbeam"] }` (`crossbeam` under `[dev-dependencies]` if preferred) and `avian3d = { version = "0.8", default-features = false, features = ["3d", "parry-f32", "parallel"] }`
   * `kubi_client`: `lightyear = { version = "0.31", default-features = false, features = ["client", "prediction", "interpolation", "udp", "netcode", "input_native"] }` (plus `crossbeam` in `[dev-dependencies]`)

### Forbidden Legacy Patterns vs. Verified Bevy `0.20` / Lightyear `0.31` APIs

| Subsystem | Forbidden Legacy Pattern | Verified Bevy `0.20` / Lightyear `0.31` API |
| --- | --- | --- |
| **Observers** | `trigger: Trigger<OnAdd, T>` | `trigger: On<Add<T>>` (`trigger.entity`) |
| **App Events / Messages** | `EventReader<AppExit>` / `EventWriter<T>` | `MessageReader<AppExit>` / `MessageWriter<T>` (and Lightyear `MessageReceiver<T>` / `MessageSender<T>`) |
| **3D Mesh Spawning** | `PbrBundle { mesh, material, transform, .. }` | `(Mesh3d(handle), MeshMaterial3d(mat), Transform::from_xyz(...))` |
| **Shaders (`M2`)** | `.wgsl` with `#import` / `#ifdef` | `.wesl` with `import ...;` and `@if(PREPASS_PIPELINE) { ... } @else { ... }` |
| **Protocol Registration** | Old `#[protocol]` derive / `ChannelDirection` | `app.component::<T>().replicate().predict().add_linear_interpolation()`, `app.register_message::<M>().add_direction(...)`, `app.add_channel::<C>(...).add_direction(...)` |
| **Input Buffering** | `InputSystemSet::BufferInputs` | `FixedPreUpdate` in `InputSystems::WriteClientInputs`, mutating `ActionState<PlayerInput>` on `With<InputMarker<PlayerInput>>` |
| **Client & Server Entities** | Old `ClientConfig` / `ServerConfig` resources | Spawn connection entities: `(Client, ReplicationReceiver, Link::default(), LocalAddr(...), PeerAddr(...), NetcodeClient::new(...), UdpIo::default())` + `commands.trigger(Connect { entity })`; Server `(Endpoint::default(), LocalAddr(...), ServerUdpIo, NetcodeServer::new(...))` + `commands.trigger(Start { entity })`, attaching `ReplicationSender` on `On<Add<LinkOf>>` and `ControlledBy` on `On<Add<Connected>>` |

---

## 12. Automated Vibe-Coding Guardrails (`cargo test --workspace`)

Kubi requires **five deterministic headless test suites** from `M1` onward so silent spatial, meshing, physics, or serialization regressions fail `cargo test` immediately:

1. **Coordinate & Index Property Tests (`M1a`):** Negative and positive `world_pos_to_voxel` / `voxel_to_chunk_and_local` boundaries (`-1`, `0`, `31`, `32`, `-32`, `-33`) and `local_index ↔ index_to_local` bijection across all `32,768` indices.
2. **Chunk & Versioned Codec Round-Trip Tests (`M1a` / `M1c`):** `ChunkVoxels` transitions (`Uniform` ↔ `Palette8` ↔ `Direct16`), `compact()` collapse back to `Uniform`, `modified == true` preservation on `Uniform(AIR)`, and `ChunkCodec` versioned LZ4 round-trip fidelity.
3. **Greedy Mesher Geometric & No-Z-Fight Invariant Tests (`M1a`):** Verify across synthetic checkerboards, stairs, water-next-to-glass, water-next-to-stone, and randomized `32³` noise chunks that:
   * **total greedy-merged quad area equals naive exposed-face count**;
   * **zero translucent faces are emitted against opaque neighbors**, and two adjacent different translucent blocks emit **exactly one** boundary face (`self.id < neighbor.id`);
   * every triangle normal satisfies `dot(cross(v1 - v0, v2 - v0), expected_face_normal) > 0.0` (including AO-flipped diagonals).
4. **3-Phase Swept-AABB Movement Tests (`M1a`):** Headless `step_character` assertions for `0.25 m` slab step-up, `0.50 m` diagonal step-up, `0.75 m` wall blocking, low-ceiling step-up rejection, non-hopping wall brushes while airborne (`grounded == false`), and unloaded-chunk freeze/solidity.
5. **Deterministic Single-Threaded Loopback + `redb` Persistence E2E Test (`M1b` / `M1c`):** Step `server_app.update()` and `client_app.update()` in lock-step on one test thread over Lightyear `CrossbeamIo`, receive `MaterialManifestMsg`, stream initial chunks, send a `VoxelEditRequest`, assert server-confirmed `VoxelBatchDeltaMsg` application (including carving a chunk down to `Uniform(AIR)`), flush to a temp `redb` store, reboot `server_app`, and verify both the edited `Uniform(AIR)` chunk and player save persist.

---

## 13. Staged Implementation Roadmap (`M1a` – `M6`)

| Milestone | Core Scope | Exit Criteria |
| --- | --- | --- |
| **M1a: Visual Voxel Sandbox Kernel** *(Next — Zero Networking)* | `3`-crate workspace scaffold (`kubi_core`, `kubi_server`, `kubi_client`) + fast Cargo dev profiles, `fastnoise-lite` worldgen, `ChunkVoxels` (`Uniform`/`Palette8`/`Direct16`), `materials.ron`, readable `34³` 2D-slice greedy mesher (`Opaque` + `Blend` translucent, opaque-only `25 cm` AO, neighbor-ready gating), `dda_raycast`, 3-phase `step_character`, single-process playable preview | `cargo test -p kubi_core` passes coordinate, mesher invariant, and swept-AABB suites; `kubi` renders a sunlit `25 cm` world at `60+ FPS` where you walk/fly, auto-step stairs, and carve/place voxels |
| **M1b: Child-Process Authoritative Multiplayer** | Implement `kubi_server` standalone headless binary + `kubi` child-process launcher (`127.0.0.1:0` / `--host` / `--connect`), Lightyear `0.31` `UdpIo`/`ServerUdpIo` + `Netcode`, credit-windowed `ChunkBulkChannel` streaming, `MaterialManifestMsg`, predicted movement, server-confirmed `VoxelEditRequest` → `VoxelBatchDeltaMsg`, single-threaded `CrossbeamIo` E2E test | `cargo test --workspace` passes deterministic Client/Server E2E test; `kubi_server` compiles with zero GPU/window deps; friends join over LAN / Tailscale and edit the `25 cm` world together |
| **M1c: Crash-Safe Server Persistence (`redb 5`)** | Wire `WorldStorage` trait + `RedbWorldStorage` (`redb 5`) exclusively inside `kubi_server` (`"meta"`, `"chunks"`, `"players"` tables), versioned `ChunkCodec` LZ4, `Uniform(AIR)` tombstone saves, `5 s` batched autosave + stdin-EOF/shutdown flush | Edited chunks (including mined-to-air chunks) and player positions survive restarts and client crashes reliably with single-transaction `fsync` commits and zero frame hitches |
| **M2: Stylized PBR Fragment Shader & Atmosphere** | Keep standard Bevy vertex layout + add ~40-line fragment-only `.wesl` `ExtendedMaterial` reading `#[uniform(100)] materials: [GpuMaterial; 256]`, `u32(round(in.uv.x))` decoding, crisp world-space `25 cm` micro-grain, `@if(PREPASS_PIPELINE)` support, Bevy `Atmosphere` sky + CSM shadow tuning | Matte stone, glossy water/glass, metallic ore, and glowing lanterns render cleanly with working shadows, prepass, and crisp `25 cm` surface grain |
| **M3: Coalesced Clustered Lights, `25 cm` Sky-Occlusion & Octant-Aligned LODs** | Bevy `0.20` clustered `PointLight`s coalesced per chunk (`≤ 8` centroid lights/chunk, `shadows_enabled: false`, `≤ 128` active pool), `25 cm` (`32³`) `ChunkSkyLight` (`Uniform` or `32 KB` grid — zero `25 cm` roof leaks), client seed-generated binary LOD rings (`50 cm → 4 m`) snapped to `2×2×2` octant bounds with perimeter skirts | Caves transition into genuine darkness; torches and magma pools light caves smoothly without cluster blowups; `25 cm` rooms never leak sunlight; `500–1,000+ m` horizon renders without LOD Z-fighting |
| **M4: Server-Only Teardown Physics & Collapse** | Server-only `avian3d 0.8` (`default-features = false`), greedy-box compound dynamic rigid bodies, kinematic player AABB proxies, lazy wake-AABB static terrain colliders, per-component lock-step detachment BFS (`MAX_ISLAND_VOXELS = 4,096`), inverse sleep-to-revoxelize settling, `DynamicBodyTransform` `Interpolated` client visuals | Chopping `8–12 m` trees or blasting bridge supports drops real tumbling voxel bodies that replicate smoothly and settle solidly back into `redb` persistence |
| **M5: Polish, Cellular Water & Blast Scorching** | Versioned `CHUNK_CODEC_V2` with sparse `ChunkExtras` (`fluid_levels`, `scorch`, `damage`), tick-budgeted cellular fluid flow with `~10 Hz` client remesh cap, blast scorch & fracture decals | Water drains naturally through `25 cm` dam breaches; explosions leave scorched rims and chipped partial blocks |
| **M6: Gameplay Foundation Hooks** | Tools, inventory, and harvesting tied to `MaterialDef::hardness`, multi-voxel interactive contraptions (doors, hinges, carts), biome richness & POIs, spatialized voxel audio | Playable multiplayer sandbox foundation ready for full survival, building, and destruction loops |
