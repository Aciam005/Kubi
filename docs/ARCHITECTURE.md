# Kubi — Voxel Engine Architecture Blueprint

> **Status:** Architecture Blueprint (Vibe-Coding Optimized Baseline)  
> **Target Tech Stack:** Rust (Edition 2024, `1.100+`) · Bevy `0.20` · Lightyear `0.31` · Avian3D `0.8` · `redb` `4.1` · `fastnoise-lite` `1.1`

---

## 1. Vision, Design Pillars & Non-Negotiable Invariants

**Kubi** is a performant, cheerful multiplayer voxel sandbox engineered so friends can play together smoothly without sacrificing fine-scale destruction, deep world craftability, or codebase readability. Its architecture synthesizes three distinct inspirations:

| Inspiration | What Kubi Adopts | Architectural Consequence |
| --- | --- | --- |
| **Minecraft** | Horizontally infinite procedural worlds, instant visual legibility, effortless drop-in play with friends | Horizontally unbounded `32³` (`8 m`) chunk streaming, readable 2D-slice greedy meshing, play-with-friends UDP multiplayer working in Milestone 1 (`M1c`) |
| **Vintage Story** | Rich data-driven materials, crisp sunlit atmosphere, cozy dark caves with warm colored light, tangible craftsmanship | Data-driven `MaterialRegistry` (RON), server-synced manifests, Bevy `0.20` clustered colored `PointLight`s + baked `50 cm` cave Sky Occlusion, `256–512 m` terrain height |
| **Teardown** | Fine-scale carving, structural collapse, physical tumbling debris, crisp stylized PBR surfaces | Uniform **25 cm** (`0.25 m`) voxel grid everywhere, stylized PBR fragment shader extension, server-only `avian3d` dynamic voxel rigid bodies & lock-step island detachment with sleep-to-revoxelize settling |

### Non-Negotiable Engine & Vibe-Coding Invariants

1. **Unified multiplayer-first simulation:** Even in singleplayer, the game runs a real authoritative `ServerApp` (`127.0.0.1:0` UDP + Lightyear `Netcode`) alongside `ClientApp` with an explicit shutdown/flush control channel — using the exact same handshake, `ClientId` lifecycle, and replication path as LAN/internet play (`CrossbeamIo` is reserved strictly for socket-free headless `cargo test` suites).
2. **Compile-time headless & server-only physics isolation:** `kubi_core` and `kubi_server` never depend on `bevy_render`, `bevy_winit`, `bevy_pbr`, or `bevy_audio`. Conversely, `kubi_client` never depends on `avian3d` or `redb`.
3. **Zero empty-chunk ECS/RAM bloat & strict tick budgets:** `Uniform` chunks (`Air` or fully enclosed solid terrain) and 0-quad meshes spawn **zero Bevy ECS entities** and allocate **zero heap buffers** (voxels, extras, or sky grids). Every subsystem (meshing, credit-windowed chunk streaming, detachment BFS, lazy colliders, cellular water) is strictly bounded per tick or per frame.
4. **Readable data structures over clever bit-twiddling:** Direct `O(1)` byte/array indexing, standard Bevy vertex layouts with fragment-only `.wesl` extensions, and proven pure-Rust crates (`redb`, `lz4_flex`, `fastnoise-lite`) replace custom binary sector allocators and 6-axis `u64` bit-transposition.
5. **Automated headless verification guardrails:** Every coordinate, meshing, collision, storage, and networking invariant is enforced by deterministic headless `cargo test --workspace` suites so regressions are caught immediately without manual visual guesswork.

---

## 2. Tech Stack, Target Ecosystem & Mandatory Cargo Dev Profile

| Layer | Crate / Technology | Version | Role & Rationale |
| --- | --- | --- | --- |
| **Language** | Rust | Edition 2024 (`1.100+`) | Zero-cost abstractions and safe concurrency for async meshing, worldgen, and storage |
| **Engine / ECS** | `bevy` | `0.20` | ECS scheduling (`FixedUpdate`, observers, `AsyncComputeTaskPool`), clustered PBR, `.wesl` shaders, `Atmosphere` |
| **Networking** | `lightyear` | `0.31` | Server-authoritative replication, input buffering, client prediction/rollback, interpolation, `UdpIo` + `Netcode` (`CrossbeamIo` for headless tests) |
| **Physics (`M4+`)** | `avian3d` + `lightyear_avian3d` | `0.8` / `0.31` | **Server-only** (`kubi_server`) rigid-body solver for dynamic voxel structures, compound colliders, and networked `Interpolated` replication |
| **Noise Worldgen** | `fastnoise-lite` | `1.1` | Pure-Rust, deterministic `f32` noise across platforms for terrain strata, biomes, and client LOD synthesis |
| **Persistence** | `redb` | `4.1` | 100% pure-Rust (zero C/SQLite) ACID embedded copy-on-write B+tree store behind `trait WorldStorage` |
| **Serialization & Compression** | `serde`, `ron`, `postcard`, `lz4_flex`, `crc32fast` | `1` / `0.12` / `1` / `0.11` / `1` | Human-editable RON material manifests, compact binary wire/disk payloads, sub-millisecond LZ4 compression, integrity checks |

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
| **Coarse sky-occlusion grid** | `16 × 16 × 16` cells per chunk (`SKY_GRID_SIZE = 16`) | `0.50 m` (`2 × 2 × 2` voxels) per sky cell |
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

### 3.3 Large-World Floating-Point Precision

Simulation positions stay cleanly in meters for normal play, and because chunks store integer `ChunkCoord` origins, **camera-relative rendering / floating-origin rebasing** activates automatically whenever the local player moves beyond `±4,096 m` from the current render origin (shifting only client render transforms and chunk mesh origins by an exact chunk-aligned integer offset without perturbing server coordinates).

---

## 4. Workspace Architecture & Crate Boundaries

Kubi uses a **3-crate Cargo workspace** (`kubi_core`, `kubi_server`, `kubi_client`) so Rust's Orphan Rule (`E0117`) never forces boilerplate wrapper types between voxel data and ECS/network traits while still enforcing strict compile-time GPU-free and server-only physics isolation:

```mermaid
flowchart TD
    Core["kubi_core (Coords, ChunkVoxels, MaterialRegistry, fastnoise-lite worldgen, 2D greedy mesher, DDA, 3-phase swept-AABB, redb storage, Lightyear protocol)"]
    Server["kubi_server (Headless KubiServerPlugin, credit-windowed streaming, edit validation, batched redb saves, server-only avian3d M4+)"]
    Client["kubi_client (KubiClientCorePlugin, KubiClientRenderPlugin, kubi and kubi_server binaries)"]

    Server --> Core
    Client --> Core
    Client --> Server
```

### Crate Responsibilities & Dependency Rules

| Crate | Allowed Heavy Deps | Forbidden Deps | Responsibility |
| --- | --- | --- | --- |
| `kubi_core` | `glam` / `bevy_math`, `bevy_ecs`, `bevy_app`, `bevy_reflect`, `lightyear` (shared protocol), `fastnoise-lite`, `redb`, `serde`, `ron`, `postcard`, `lz4_flex`, `crc32fast` | `bevy_render`, `bevy_winit`, `bevy_pbr`, `bevy_audio`, `bevy_ui`, `avian3d` | Shared kernel & contract: coordinates, array palette chunks, `MaterialRegistry`, `ChunkCodec` (LZ4), noise worldgen, pure-CPU 2D-slice greedy mesher (`MeshBuffers`), `dda_raycast`, 3-phase `step_character`, `WorldStorage` trait + `RedbWorldStorage`, and Lightyear `0.31` channels/messages/components |
| `kubi_server` | `kubi_core`, `bevy` (minimal headless), `lightyear` (server), `avian3d` + `lightyear_avian3d` (`M4+`) | `bevy_render`, `bevy_winit`, `bevy_pbr`, `bevy_audio`, `bevy_ui` | Headless `KubiServerPlugin`: `ServerWorld`, credit-windowed chunk streaming, edit validation, batched `redb` saves + shutdown flush, and `M4+` server-only `avian3d` dynamic bodies, lazy terrain colliders, and detachment BFS |
| `kubi_client` | `kubi_core`, `kubi_server` (binary wiring), `bevy`, `lightyear` (client) | `avian3d` and direct `redb` usage inside client modules | Library split into `KubiClientCorePlugin` (headless-testable `ClientVoxelWorld`, Lightyear prediction/interpolation, edit requests) and `KubiClientRenderPlugin` (`AsyncComputeTaskPool` meshing, zero-entity empty-chunk culling, Bevy `Mesh3d`, PBR/WESL materials, clustered `PointLight`s, camera, DDA gizmo, HUD), plus binaries `src/bin/kubi.rs` (local host-and-play / `--host` / `--connect`) and `src/bin/kubi_server.rs` (standalone headless dedicated server running `MinimalPlugins` + `KubiServerPlugin`) |

> **Why allowing `bevy_ecs` in `kubi_core` helps non-Rust engineers:** Defining shared components (`PlayerPosition`, `PlayerVelocity`, `VoxelEditRequest`) alongside voxel data in `kubi_core` lets you derive `Component`, `Serialize`, `Deserialize`, and `Reflect` once on the canonical structs — eliminating cross-crate newtype boilerplate and orphan-rule trait errors while keeping `kubi_core` and `kubi_server` 100% free of rendering and windowing dependencies.

---

## 5. Simple Array Palette Chunks, Material Registry & Sparse State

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

* **Trivial mutation & promotion:** `set(x, y, z, id)` checks `Uniform` (no-op if equal, promotes to `Palette8` with `2` entries if different); inside `Palette8`, it appends to `palette` or falls back to `Direct16` only if `palette.len() == 256`. Zero bit-shift math!
* **Automatic compaction:** `compact()` strips unused palette entries and collapses back to `Uniform(id)` (freeing the `32 KB` buffer immediately) whenever all `32,768` voxels share one `VoxelId`.

### 5.2 Data-Driven `MaterialRegistry` (`assets/materials.ron`)

All voxel types are identified by `VoxelId(pub u16)` (`VoxelId::AIR = VoxelId(0)`) and configured via `assets/materials.ron` rather than hardcoded enums:

```rust
pub enum Opacity {
    Empty,               // Air — skipped by mesher and solid collision
    Opaque,              // Stone, Grass, Wood — culls adjacent faces & casts corner AO
    DitheredTranslucent, // Glass, Ice, Foliage — AlphaMode::AlphaToCoverage (depth-write safe)
    BlendedFluid,        // Water — AlphaMode::Blend (depth_write_enabled: false)
}

pub struct MaterialDef {
    pub id: VoxelId,
    pub name: String,
    pub opacity: Opacity,
    pub albedo: [f32; 4],         // Linear RGBA base color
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

### 5.3 Sparse Per-Chunk Side-Maps (`ChunkExtras`)

To avoid bloating untouched terrain chunks with per-voxel state bytes (e.g., damage, blast scorch, or fluid depth), `ChunkData` keeps `extras: Option<Box<ChunkExtras>>`:

```rust
pub struct ChunkExtras {
    pub damage: HashMap<u16, u8>,       // Partial fracture progress (0..255)
    pub scorch: HashMap<u16, u8>,       // Teardown-style blast soot intensity
    pub fluid_levels: HashMap<u16, u8>, // Cellular fluid fill level (1..=8)
}
```

Undamaged stone and air chunks allocate **zero bytes** for `ChunkExtras`; only chunks touched by combat, explosives, or flowing water allocate sparse maps.

---

## 6. Rendering Pipeline, Standard Vertex Layout & Skirted Distant LODs

### 6.1 Readable 2D-Slice Greedy Meshing (`34³` Padded Volume)

Kubi favors clear, debuggable CPU greedy meshing running asynchronously on `AsyncComputeTaskPool` (`~0.2–0.4 ms` per surface chunk):

1. **Fast Early-Out & `34³` `PaddedChunk` Snapshot:**
   * Before copying anything, skip meshing immediately if the center chunk is `Uniform(AIR)` — or if it is `Uniform(Opaque)` and all `6` cardinal neighbor chunks are completely `Uniform(Opaque)` along the boundary.
   * Otherwise, copy the `32³` center chunk plus a `1`-voxel border from up to `26` neighbors into a pooled `34³` `PaddedChunk` array (`~80 KB` scratch) so async meshing has zero lock contention with `ClientVoxelWorld`.
2. **Simple 2D-Slice Face Culling & Greedy Merge (`±X, ±Y, ±Z`):**
   * For each axis and slice `0..32`, build a `32 × 32` face cell array storing `(VoxelId, packed_4x_ao_u8, sky_light_u8)` whenever a voxel face is visible:
     * **Opaque pass rule:** Emit a face when the voxel is `Opaque` and its neighbor is **not** `Opaque` (`Empty`, `DitheredTranslucent`, or `BlendedFluid`).
     * **Dithered / Blended translucent pass rules:** Emit a face when the voxel is `DitheredTranslucent` or `BlendedFluid` and its neighbor is `Empty` **or** has a *different* `VoxelId` (so water-to-water internal faces disappear while water-against-glass boundaries stay crisp).
   * Greedily expand maximal `(w × h)` rectangles over matching `(VoxelId, packed_4x_ao_u8, sky_light_u8)` cells in ~140 lines of straightforward array loops.
3. **Opaque-Only Corner AO & Diagonal Flip:**
   * Evaluate the `3` adjacent neighbor voxels (`side1`, `side2`, `corner`) at each quad vertex. **Only `Opacity::Opaque` neighbors contribute occlusion** (`ao ∈ 0..=3`), preventing water or glass from turning lakebeds and window frames pitch black.
   * Flip the quad triangle diagonal whenever `ao0 + ao2 < ao1 + ao3` to eliminate triangular shading anisotropy.
4. **Three Clean Pass Buffers & Zero-Entity Rule:**
   * Emit separate `MeshBuffers` scaled by `0.25 m` with verified CCW outward triangle winding:
     * `opaque` → `StandardMaterial` (solid)
     * `dithered` → `StandardMaterial` with `AlphaMode::AlphaToCoverage` (glass, ice, foliage — order-independent with working depth writes!)
     * `fluid_blend` → `StandardMaterial` with `AlphaMode::Blend` and `depth_write_enabled: false` (water — prevents intra-chunk triangle-sorting pops against glass)
   * **Zero-Entity Rule:** If a chunk produces `0` quads for a pass, spawn **no** Bevy `Mesh3d` entity for that pass (and despawn any prior entity if a chunk is carved completely empty).

### 6.2 Standard Bevy Vertex Attributes & Fragment-Only `.wesl` PBR (`M1 → M2`)

To keep Bevy `0.20`'s automatic `Mesh::compute_aabb()` frustum culling, depth prepass, and `CascadedShadowMaps` (`CSM`) working untouched without maintaining custom vertex/shadow shaders:

* **Keep Standard Bevy Vertex Attributes:** Emit `Mesh::ATTRIBUTE_POSITION` (`Float32x3`), `ATTRIBUTE_NORMAL` (`Float32x3`), `ATTRIBUTE_COLOR` (`Float32x4` carrying `ao_shade × sky_ambient × voxel_tint`), and `ATTRIBUTE_UV_0` (`Float32x2` packing `[material_id as f32, scorch_or_damage]`).
* **VRAM Budget:** `3,000` loaded surface chunks × `~2,500` greedy-meshed vertices × `48` bytes = **`~360 MB` VRAM**, easily fitting modern integrated and discrete GPUs.
* **Milestone 1 (`M1a`):** Uses stock Bevy `StandardMaterial` vertex colors (`albedo × ao_shade × subtle deterministic voxel hash variation`) across the three material passes.
* **Milestone 2 (`M2`):** Adds a ~35-line **fragment-only** `.wesl` `ExtendedMaterial<StandardMaterial, VoxelMaterialExt>` reading a GPU `MaterialPalette` buffer. Because it leaves the vertex shader stock Bevy, CSM shadows and prepass stay automatic while unlocking per-material **roughness, metallic, emissive glow, procedural world-space micro-grain**, and blast-scorch tinting. All shaders use Bevy `0.20` `.wesl` syntax (`import ...;` and `@if`, not deprecated pre-`0.20` preprocessor directives).

### 6.3 Client-Generated Distant Binary LOD Rings (`M3`)

Because `25 cm` chunks cover `8 m` horizontally, viewing `512–1,024+ m` at full resolution would explode server bandwidth and entity counts (`12`-chunk radius × `32–64` vertical chunks = `14,000–29,000` volumes). Kubi keeps `LOD 0` tight and generates distant terrain **locally on the client from `WorldMeta::seed`**:

| Ring Level | Voxel Size | Chunk Footprint | Typical Range | Data Source & Purpose |
| --- | --- | --- | --- | --- |
| **LOD 0** | `0.25 m` (`25 cm`) | `8 m` | `0 – 80 m` | Authoritative server-streamed chunks: full destructible gameplay, physics, fine builds |
| **LOD 1** | `0.50 m` (`50 cm`) | `16 m` | `80 – 160 m` | Client seed-synthesized `2×2×2` dominant-material downsample (zero server bandwidth) |
| **LOD 2** | `1.00 m` (`1 m`) | `32 m` | `160 – 384 m` | Mid-distance hills, forests, valley silhouettes |
| **LOD 3–4** | `2.00 m – 4.00 m` | `64 – 128 m` | `384 – 1,024+ m` | Horizon mountains, oceans, and sky silhouettes |

* **Perimeter Skirts:** `LOD 1+` chunk meshes extrude a `1`-cell downward/inward boundary skirt along exposed chunk edges so resolution transitions between `LOD N` and `LOD N+1` never reveal bright sky cracks (T-junction seams).

---

## 7. Pragmatic Three-Layer Lighting Architecture

Flood-filling Minecraft-style `0..15` block light at `25 cm` resolution creates a scaling trap, while maintaining a 4-channel `50 cm` RGB+Sky GPU 3D texture atlas adds massive boilerplate and leaks light through `25 cm` (`1`-voxel) walls. Instead, Kubi combines Bevy `0.20`'s native clustered renderer with a lightweight baked sky-occlusion pass:

1. **Direct Sun & Atmospheric Sky (Bevy PBR):** Real-time `DirectionalLight` with Cascaded Shadow Maps (`CSM`) + Bevy `Atmosphere` sky + aerial perspective distance fog for cheerful sunlit exteriors.
2. **25 cm Micro-Crevice AO (Greedy Mesher):** Opaque-only baked per-voxel corner AO (`0..=3`) computed at full `25 cm` resolution during greedy meshing gives every carved bevel, brick ledge, and cave wall crisp contact darkening at zero runtime shader cost.
3. **Clustered Colored `PointLight`s + Coarse `50 cm` Cave Sky Occlusion (`M3`):**
   * **Warm Colored Dynamic Lights (`PointLight`):** Emissive voxels (torches, lanterns, magma, explosion flashes) spawn/pool real Bevy `0.20` clustered `PointLight`s with shadows/attenuation — giving genuine PBR specular glints on wet stone, glass, and metallic ore without writing a CPU RGB light propagator or 3D GPU texture atlas.
   * **Coarse `50 cm` (`16³`) 1-Channel Sky Exposure (`ChunkSkyLight`):**
     * Uses `UniformSky(u8)` (`0` deep underground, `15` open sky — **0 heap bytes**!) or `Box<[SkyCell; 4_096]>` (`8 KB` only for surface/cave-mouth chunks).
     * Each `SkyCell` stores `sky: u8` (`0..=15`) plus a **`3`-bit planar `wall_mask`** (`X/Y/Z`): an axis is marked blocked whenever *either* `2×2` sub-slice of the `2×2×2` cell is opaque, ensuring **`25 cm` player walls and roofs never leak sunlight** across `50 cm` cells.
     * Async vertical-first sky BFS updates `ChunkSkyLight` on worker threads and bakes smooth trilinear sky-ambient attenuation directly into vertex colors during greedy meshing — keeping deep caves pitch-dark except where torches, lanterns, or blasts illuminate them.

---

## 8. Hybrid Physics & Bounded Teardown-Style Destruction

### 8.1 Character Physics: Deterministic 3-Phase Swept-AABB Grid Controller

Standard physics capsules snag unpredictably on `25 cm` voxel stairs and add jitter to rollback netcode. Players and ground mobs use a **pure-Rust deterministic swept-AABB voxel-grid kinematic controller** (`kubi_core::collision::step_character`):

* **Unloaded-Chunk Solidity Rule:** Any voxel coordinate belonging to a chunk not yet loaded in `ClientVoxelWorld` or `ServerWorld` resolves as **Solid** during collision queries, preventing players from falling through the world before surrounding chunks stream in.
* **Exact 3-Phase Sweep Contract:**
  1. **Vertical Sweep (`Y`):** Sweep velocity `vy * dt` vertically first to resolve floor/ceiling contact and compute `grounded: bool`.
  2. **Horizontal Sweep (`dx, dz`):** Sweep horizontally along `X` and `Z`, resolving the axis with the **earliest time-of-impact (`TOI`)** first so diagonal movement never biases toward one wall.
  3. **Conditional Auto-Step-Up (`step_height = 0.52 m`):** *Only if `grounded == true` and horizontal movement was blocked*, test an alternate path from the pre-horizontal pose: `+Y (0.52 m)` → `(dx, dz)` → `-Y (0.52 m)`. Accept the stepped pose only if it travels strictly farther horizontally with sufficient headroom (`50 cm` / `2`-voxel stairs become effortless without making jumping players hop up walls!).
* Runs identically in `kubi_server` and `kubi_client` (`With<Predicted>`) inside `FixedUpdate`.

### 8.2 Server-Only Dynamic Voxel Bodies & Lazy Terrain Colliders (`avian3d` `0.8`, `M4`)

`avian3d` and `lightyear_avian3d` run **strictly inside `kubi_server`** (`kubi_client` has zero `avian3d` dependency, avoiding client rollback hook panics, duplicate terrain collider generation, and heavy client compile times):

* **Dynamic Voxel Rigid Bodies:** Each detached structure (felled tree, collapsing wall, bridge section, blast chunk) stores a compact local voxel grid + `Collider::compound` built by greedy-merging its solid voxels into minimal 3D cuboids, with mass, center of mass, and inertia derived from `MaterialDef::density`.
* **Lazy Static Terrain Colliders:** Static terrain chunks do *not* generate physics colliders on load. A spatial monitor on `kubi_server` builds/invalidates greedy-merged `Collider::compound` boxes **only for chunks intersecting active dynamic bodies' expanded wake AABBs**.
* **Client Visual Sync:** `kubi_server` replicates `(Position, Rotation)` and compact dynamic voxel geometry/hash to clients as `Interpolated` plain visual Bevy entities (`Mesh3d` without `RigidBody`).

### 8.3 Lock-Step Multi-Source Detachment BFS & Sleep-to-Revoxelize Lifecycle (`M4`)

To make entire `8–12 m` trees and unsupported buildings collapse cleanly without triggering mountain-sized flood-fills or leaking permanent physics bodies:

1. **Lock-Step Multi-Source BFS (No `4 m` Radius Cap):**
   * When voxels are destroyed, collect all remaining solid neighbor voxels adjacent to the destroyed region as distinct candidate seeds.
   * Advance each seed's solid-only BFS in lock-step (`1` expansion step per active candidate per round) up to a total work budget of **`MAX_ISLAND_VOXELS = 4,096`**. (Because air is never visited, an entire `10 m` tree only visits `~1,500–3,000` solid voxels!)
   * A seed's component is considered **anchored** *only* if it reaches `vy == 0`, an immovable material (`structural_strength == 0.0`), merges with another seed already proven anchored, or hits `MAX_ISLAND_VOXELS`. There is **no artificial `4 m` Euclidean radius cap**, so tall canopies detach completely when their trunks are cut.
2. **Sleep-to-Revoxelize Lifecycle:**
   * Tiny fragments (`< 8` voxels) spawn as short-lived physical debris that despawns after `10–15 s`.
   * Larger dynamic voxel rigid bodies that come to rest (`linear_vel < ε && angular_vel < ε`) for `2.0 s` automatically **re-voxelize back into the static chunk grid** (snapped to the nearest valid `25 cm` grid cells) and despawn their `RigidBody` — giving automatic `redb` persistence and bounding active physics entity counts permanently.

### 8.4 Bounded Cellular Water & Scorching (`M5`)

* Separate `opaque`, `dithered` (`AlphaToCoverage`), and `fluid_blend` (`Blend`) geometry pipelines exist from `M1a` so `Water`, `Glass`, and `Ice` render cleanly without late mesher rewrites.
* Milestone 5 adds a tick-budgeted cellular fluid solver using `ChunkExtras::fluid_levels`, prioritizing active fluid fronts near player edits so breaching a `25 cm` dam drains water naturally without saturating server CPU.

---

## 9. Unified UDP + Netcode Multiplayer Architecture (`M1c` Onward)

### 9.1 Process, Thread & Shutdown Model

```text
┌─────────────────────────────────────────────┐     UDP + Netcode     ┌────────────────────────────────────────────┐
│            Main Thread: ClientApp           │ ◄───────────────────► │       Background Thread: ServerApp         │
│                                             │     Lightyear 0.31    │                                            │
│  • DefaultPlugins (Window, GPU, Audio)      │     (127.0.0.1:0 or   │  • MinimalPlugins (Headless, zero GPU/UI)  │
│  • ClientPlugins { tick: 60 Hz }            │      <host_ip:port>)  │  • ServerPlugins { tick: 60 Hz }           │
│  • KubiClientCorePlugin (prediction,        │                       │  • KubiServerPlugin (ServerWorld,          │
│      ClientVoxelWorld, edit requests)       │     Control Channel   │      WorldGenerator, RedbWorldStorage,     │
│  • KubiClientRenderPlugin (async mesher,    │ ────────────────────► │      credit-windowed streaming, M4+ Avian) │
│      Mesh3d, clustered lights, DDA, HUD)    │   (Shutdown + Flush)  │                                            │
└─────────────────────────────────────────────┘                       └────────────────────────────────────────────┘
```

* **One Unified Runtime Path:** Singleplayer spawns the background `ServerApp` bound to `127.0.0.1:0` (`UdpIo` + Lightyear `Netcode`) and connects the local `ClientApp` to that ephemeral port. Hosting for friends simply passes `--host 0.0.0.0:7777` (listen server) or runs standalone `kubi_server`, and friends join via `--connect <ip>:7777`.
* **Clean Shutdown & Save Flush:** Exiting the client window triggers `ServerControlMsg::ShutdownAndFlush` over an MPSC control channel, forcing `ServerApp` to commit all dirty chunks in one final `redb` transaction before the client joins the server thread and exits.
* **Headless E2E Tests:** Automated integration tests swap `UdpIo` for Lightyear's `CrossbeamIo` so `cargo test --workspace` exercises full Client/Server replication deterministically without opening OS sockets.

### 9.2 Network Protocol & Credit-Windowed Streaming

| Data Category | Lightyear Mechanism | Direction | Notes |
| --- | --- | --- | --- |
| **Material Manifest** | `MetaChannel` (`OrderedReliable`) | S → C | `MaterialManifestMsg` sent on `Connected` (`manifest_hash` verified) |
| **Player Entities** | Replicated ECS (`PlayerId`, `PlayerPosition`, `PlayerVelocity`, `PlayerLook`, `PlayerMovementState`) | S → C | Local player is `Predicted`; remote players are `Interpolated` |
| **Player Movement Input** | `lightyear::input::native::InputPlugin::<PlayerInput>` | C → S | Buffered per tick in `FixedPreUpdate`, redundant packet history against loss |
| **Dynamic Voxel Bodies (`M4`)** | Replicated ECS `(Position, Rotation, DynamicBodyData)` | S → C | Server-simulated in `avian3d`; `Interpolated` visual meshes on clients |
| **Full Chunks & Column Masks** | `ChunkBulkChannel` (`UnorderedReliable`) | S → C | **Credit-windowed (`≤ 32` in-flight chunks/client)** sorted by distance + view cone; pure-air columns skipped via compact column bitmasks; `ChunkCodec` LZ4 (`~1.5 KB`/chunk) |
| **Voxel Edits & Blasts** | `VoxelDeltaChannel` (`OrderedReliable`) | C ↔ S | `VoxelEditRequest` validated for reach/radius on server → `VoxelBatchDeltaMsg` broadcast to clients holding that chunk |

---

## 10. Pure-Rust ACID Persistence with `redb` (`kubi_core::storage`)

Kubi stores world saves using **`redb` (`4.1`)**, a 100% pure-Rust embedded copy-on-write B+tree key-value store (zero C/SQLite dependencies), accessed behind an abstract `trait WorldStorage`:

### 10.1 Directory & Database Schema

```text
<world_dir>/
  world.redb   # Single pure-Rust ACID database file (copy-on-write B+trees)
```

Inside `world.redb`:
* **`"meta"` table (`&str` → `&[u8]`):** Postcard-encoded `WorldMeta` (`seed`, `min_cy`, `max_cy`, `materials_hash`, `spawn_pos`).
* **`"chunks"` table (`(i32, i32, i32)` → `&[u8]`):** Only **modified** chunks keyed directly by `(cx, cy, cz)`, storing `ChunkCodec::encode(ChunkVoxels, Option<ChunkExtras>)` (Postcard + `lz4_flex` + CRC32). Untouched chunks regenerate deterministically from `WorldMeta::seed`.

### 10.2 Batched Transaction Protocol & Arbitrary Height Support

1. **Zero hard-coded slot limits:** Keying chunks by `(i32, i32, i32)` naturally supports `256 m` (`cy ∈ 0..32`), `512 m` (`cy ∈ 0..64`), or deeper underground caves with zero fixed header offsets.
2. **Single-`fsync` batched commits:** Every `5 s` autosave (and on clean shutdown), `RedbWorldStorage::save_chunks_batch()` opens **one** `write_txn`, writes all dirty chunks (`10` or `500`), and performs **one** ACID `write_txn.commit()` — eliminating per-chunk `fsync` stalls and custom region compaction completely.
3. **Crash safety:** `redb`'s copy-on-write double-buffered root pages guarantee that power loss mid-save leaves the previous committed generation completely intact.

---

## 11. Automated Vibe-Coding Guardrails (`cargo test --workspace`)

Because non-Rust engineers rely heavily on AI agents to iterate safely, Kubi requires **five deterministic headless test suites** from `M1` onward so silent spatial, meshing, physics, or serialization regressions fail `cargo test` immediately:

1. **Coordinate & Index Property Tests:** Negative and positive `world_pos_to_voxel` / `voxel_to_chunk_and_local` boundaries (`-1`, `0`, `31`, `32`, `-32`, `-33`) and `local_index ↔ index_to_local` bijection across all `32,768` indices.
2. **Chunk & Codec Round-Trip Tests:** `ChunkVoxels` transitions (`Uniform` ↔ `Palette8` ↔ `Direct16`), `compact()` collapse back to `Uniform`, and `ChunkCodec` LZ4 + `redb` round-trip fidelity (including `ChunkExtras`).
3. **Greedy Mesher Geometric Invariant Tests:** Verify across synthetic checkerboards, stairs, water-next-to-glass, and randomized `32³` noise chunks that **total greedy-merged quad area equals naive exposed-face count** and every triangle normal satisfies `dot(cross(v1 - v0, v2 - v0), expected_face_normal) > 0.0` (including AO-flipped diagonals).
4. **3-Phase Swept-AABB Movement Tests:** Headless `step_character` assertions for `0.25 m` slab step-up, `0.50 m` diagonal step-up, `0.75 m` wall blocking, non-hopping wall brushes while airborne (`grounded == false`), and solid collision against unloaded chunks.
5. **Headless Loopback + `redb` Persistence E2E Test:** Boot `ServerApp` + `ClientApp` over `CrossbeamIo`, receive `MaterialManifestMsg`, stream initial chunks, send a `VoxelEditRequest`, assert client delta application, flush to a temp `redb` store, reboot `ServerApp`, and verify the edited voxel persists.

---

## 12. Staged Implementation Roadmap (`M1a` – `M6`)

| Milestone | Core Scope | Exit Criteria |
| --- | --- | --- |
| **M1a: Visual Voxel Sandbox Kernel** *(Next — Zero Networking)* | `3`-crate workspace scaffold (`kubi_core`, `kubi_server`, `kubi_client`) + fast Cargo dev profiles, `fastnoise-lite` worldgen, `ChunkVoxels` (`Uniform`/`Palette8`/`Direct16`), `materials.ron`, readable `34³` 2D-slice greedy mesher (`Opaque`, `AlphaToCoverage` glass/ice, `Blend` water, opaque-only `25 cm` AO), `dda_raycast`, 3-phase `step_character`, single-process playable preview | `cargo test -p kubi_core` passes coordinate, mesher invariant, and swept-AABB suites; `kubi` renders a sunlit `25 cm` world at `60+ FPS` where you walk/fly, auto-step stairs, and carve/place voxels |
| **M1b: Crash-Safe Persistence (`redb`)** | `WorldStorage` trait + `RedbWorldStorage` (`redb 4.1`), batched dirty-chunk commits, `5 s` autosave + `AppExit` flush | Edited voxels survive restarts reliably with single-transaction `fsync` commits and zero frame hitches |
| **M1c: Authoritative Multiplayer Split** | Wire `kubi_server` + `kubi_client` over Lightyear `0.31` `UdpIo` + `Netcode` (`127.0.0.1:0` singleplayer + `--host` / `--connect <ip>`), credit-windowed `ChunkBulkChannel` streaming, `MaterialManifestMsg`, predicted movement, server-validated `VoxelEditRequest` → `VoxelBatchDeltaMsg`, `CrossbeamIo` E2E tests | `cargo test --workspace` passes full Client/Server + `redb` E2E test; friends join over LAN / Tailscale and edit the `25 cm` world together |
| **M2: Stylized PBR Fragment Shader & Atmosphere** | Keep standard Bevy vertex layout + add ~35-line fragment-only `.wesl` `ExtendedMaterial` reading GPU `MaterialPalette` buffer (`roughness`, `metallic`, `emissive`, procedural world-space micro-grain), Bevy `Atmosphere` sky + CSM shadow tuning | Matte stone, glossy water/glass, metallic ore, and glowing lanterns render cleanly with working shadows and zero custom vertex/prepass shaders |
| **M3: Clustered Colored Lights, Cave Sky-Occlusion & Skirted LODs** | Bevy `0.20` clustered colored `PointLight`s for emissive voxels/explosions, coarse `50 cm` `ChunkSkyLight` (`wall_mask` blocks `25 cm` leaks, baked into vertices), client seed-generated binary LOD rings (`50 cm → 4 m`) with perimeter skirts | Caves transition into genuine darkness; torches cast warm specular light; `25 cm` rooms never leak sunlight; `500–1,000+ m` horizon renders smoothly |
| **M4: Server-Only Teardown Physics & Collapse** | Server-only `avian3d 0.8`, greedy-box compound dynamic rigid bodies, lazy wake-AABB static terrain colliders, lock-step multi-source detachment BFS (`MAX_ISLAND_VOXELS = 4,096`, no `4 m` radius cap), sleep-to-revoxelize settling, `Interpolated` client visuals | Chopping `8–12 m` trees or blasting bridge supports drops real tumbling voxel bodies that replicate smoothly and settle back into `redb` persistence |
| **M5: Polish, Cellular Water & Blast Scorching** | Tick-budgeted cellular fluid flow (`ChunkExtras::fluid_levels`), blast scorch & partial fracture decals, optional NAT relay/Steam transport polish | Water drains naturally through `25 cm` dam breaches; explosions leave scorched rims and chipped partial blocks |
| **M6: Gameplay Foundation Hooks** | Tools, inventory, and harvesting tied to `MaterialDef::hardness`, multi-voxel interactive contraptions (doors, hinges, carts), biome richness & POIs, spatialized voxel audio | Playable multiplayer sandbox foundation ready for full survival, building, and destruction loops |
