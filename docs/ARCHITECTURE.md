# Kubi — Voxel Engine Architecture Blueprint

> **Status:** Architecture Blueprint (Approved Design Baseline)  
> **Target Tech Stack:** Rust (Edition 2024) · Bevy `0.20` · Lightyear `0.31` · Avian3D `0.8`

---

## 1. Vision & Design Pillars

**Kubi** is a performant, cheerful multiplayer voxel sandbox engineered from day one so friends can play together smoothly without sacrificing fine-scale destruction or deep world craftability. Its architecture synthesizes three distinct inspirations:

| Inspiration | What Kubi Adopts | Architectural Consequence |
| --- | --- | --- |
| **Minecraft** | Horizontally infinite procedural worlds, instant legibility, effortless drop-in play with friends | Horizontally unbounded `32³` chunk streaming, fast rasterized greedy meshing, low-friction listen/dedicated server UX |
| **Vintage Story** | Rich data-driven materials, crisp sunlit atmosphere, cozy dark caves with warm colored light, tangible craftsmanship | Data-driven `MaterialRegistry` (RON), server-synced manifests, 50 cm RGB + sky voxel lighting, tall `256–512 m` terrain |
| **Teardown** | Fine-scale carving, structural collapse, physical tumbling debris, crisp stylized PBR surfaces | Uniform **25 cm** (`0.25 m`) voxel grid everywhere, stylized PBR voxel shading, bounded local detachment into `avian3d` voxel rigid bodies |

### Non-Negotiable Engine Invariants

1. **Multiplayer-first simulation hygiene:** Even in singleplayer, the game runs a real **loopback client/server** (`ClientApp` ↔ `ServerApp` over `lightyear::crossbeam::CrossbeamIo`). Gameplay logic never reaches into rendering resources or assumes local single-process state.
2. **Compile-time headless isolation:** Simulation, storage, voxel math, and networking protocol crates never depend on `bevy_render`, `bevy_winit`, `bevy_audio`, or GPU drivers.
3. **Predictable CPU & GPU budgets:** Every voxel subsystem (meshing, light propagation, structural detachment, physics colliders, chunk streaming, region compaction) is strictly bounded per tick or per frame so 25 cm density never causes frame hitches.
4. **Friend-group bandwidth friendly:** Server-authoritative terrain streaming targets **2–16 players** on residential upload connections via palette compression + LZ4 + coarse distant LOD tiles.

---

## 2. Tech Stack & Target Ecosystem

| Layer | Crate / Technology | Version | Role & Rationale |
| --- | --- | --- | --- |
| **Language** | Rust | Edition 2024 (`1.100+`) | Zero-cost abstractions, fearless concurrency for async meshing/worldgen/storage |
| **Engine / ECS** | `bevy` | `0.20` | ECS scheduling (`FixedUpdate`, observers, `AsyncComputeTaskPool`), PBR + WESL shaders + `Atmosphere` |
| **Networking** | `lightyear` | `0.31` | Server-authoritative replication, input buffering, client prediction/rollback, interpolation, `CrossbeamIo` → UDP/Netcode/Steam |
| **Physics (M4+)** | `avian3d` + `lightyear_avian3d` | `0.8` / `0.31` | Native Bevy ECS rigid-body solver for dynamic voxel structures, compound colliders, and networked physics |
| **Serialization & Compression** | `serde`, `ron`, `postcard`, `lz4_flex`, `crc32fast` | `1` / `0.12` / `1` / `0.11` / `1` | Human-editable RON material manifests, compact binary wire/disk payloads, sub-millisecond LZ4 chunk compression, CRC32 integrity |
| **Persistence** | Pure-Rust Region Files (`kubi_storage`) | Custom (`KUBIREG1`) | Zero C/SQLite dependencies, crash-safe double-buffered headers, sector-aligned modified-chunk storage |

---

## 3. World Model, Units & Coordinate System

### 3.1 Granularity & Chunk Geometry

Kubi uses a **uniform 25 cm (`0.25 m`) voxel grid everywhere** rather than mixing 1 m blocks with sparse micro-blocks. This gives buildings, trees, terrain strata, and explosions cohesive fine-scale destructibility across the entire world.

| Metric | Value | Derived Property |
| --- | --- | --- |
| **Voxel edge length** | `0.25 m` (`VOXEL_SIZE_METERS`) | `4` voxels/meter · `64` voxels/m³ |
| **Chunk dimensions** | `32 × 32 × 32` voxels (`CHUNK_SIZE = 32`) | `8.0 m × 8.0 m × 8.0 m` (`32,768` voxels/chunk) |
| **Coarse light grid** | `16 × 16 × 16` cells per chunk (`LIGHT_GRID_SIZE = 16`) | `0.50 m` (`2 × 2 × 2` voxels) per light cell |
| **Default vertical bounds** | `cy ∈ 0..32` (`32` chunks tall) | `256 m` height (`1,024` voxels); configurable up to `512 m` (`cy ∈ 0..64`) |
| **Horizontal bounds** | Horizontally unbounded (`cx, cz ∈ i32`) | Streamed dynamically around connected players with distant LOD tiles |
| **Binary LOD cascade** | `25 cm → 50 cm → 1 m → 2 m → 4 m → 8 m` | Power-of-two alignment with `1 m` (`4×4×4` voxels) building grids |

### 3.2 Coordinate Spaces & Negative-Coordinate Rules

Every coordinate space uses distinct Rust newtypes in `kubi_voxel::coords` to eliminate off-by-one and unit-mismatch bugs:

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

// Y-major Z-then-X linear index so X rows are contiguous and Y columns iterate cleanly
pub const fn local_index(x: u32, y: u32, z: u32) -> usize {
    (((y << 10) | (z << 5) | x) & 0x7FFF) as usize
}
```

### 3.3 Large-World Floating-Point Precision

Simulation positions stay cleanly in meters for normal play, and because chunks store integer `ChunkCoord` origins, **camera-relative rendering / floating-origin rebasing** activates automatically whenever the local player moves beyond `±4,096 m` from the current render origin (shifting only client render transforms and chunk mesh origins by an exact chunk-aligned integer offset without perturbing server coordinates).

---

## 4. Workspace Architecture & Crate Boundaries

Kubi is organized as a multi-crate Cargo workspace so compilation boundaries enforce simulation/presentation separation:

```mermaid
flowchart TD
    Voxel["kubi_voxel (Pure Rust: coords, palette chunks, codec, worldgen, greedy mesher, DDA raycast, swept-AABB)"]
    Storage["kubi_storage (Pure Rust: WorldStorage trait, double-buffered KUBIREG1 region files, world.kmeta)"]
    Protocol["kubi_protocol (Headless Bevy + Lightyear 0.31: channels, messages, PlayerInput, replicated components)"]
    Server["kubi_server (Headless ServerPlugin: ServerWorld, chunk streaming, edit validation, persistence, physics)"]
    Client["kubi_client (ClientCorePlugin + ClientRenderPlugin: ClientVoxelWorld, prediction, async meshing, Bevy 3D UI)"]
    App["kubi_app (Binaries: kubi [loopback client+server], kubi_server [dedicated headless binary])"]

    Storage --> Voxel
    Protocol --> Voxel
    Server --> Voxel
    Server --> Storage
    Server --> Protocol
    Client --> Voxel
    Client --> Protocol
    App --> Server
    App --> Client
    App --> Protocol
    App --> Storage
```

### Crate Responsibilities & Dependency Rules

| Crate | Allowed Heavy Deps | Forbidden Deps | Responsibility |
| --- | --- | --- | --- |
| `kubi_voxel` | `glam` / `bevy_math`, `serde`, `postcard`, `lz4_flex` | `bevy_ecs`, `bevy_render`, `lightyear`, `std::net` | Pure voxel kernel: storage, palette compression, noise worldgen, greedy mesher, DDA raycast, character collision |
| `kubi_storage` | `kubi_voxel`, `serde`, `postcard`, `crc32fast` | `bevy_*`, `lightyear`, SQLite/C FFI | Crash-safe Anvil-style binary region storage and world metadata persistence |
| `kubi_protocol` | `kubi_voxel`, `bevy_app`, `bevy_ecs`, `lightyear` | `bevy_render`, `bevy_winit`, `bevy_audio` | Network contract: channels, chunk/delta/manifest messages, replicated components, `PlayerInput` |
| `kubi_server` | `kubi_voxel`, `kubi_storage`, `kubi_protocol`, `bevy` (minimal), `lightyear` (server), `avian3d` (M4) | `bevy_render`, `bevy_winit`, `bevy_pbr`, `bevy_audio` | Authoritative simulation tick, chunk generation/streaming, edit validation, dirty chunk saving |
| `kubi_client` | `kubi_voxel`, `kubi_protocol`, `bevy`, `lightyear` (client), `avian3d` (M4) | `kubi_storage`, `kubi_server` | Split into `KubiClientCorePlugin` (headless testable state/prediction) and `KubiClientRenderPlugin` (3D meshes, camera, UI) |
| `kubi_app` | All workspace crates | — | `kubi` (main-thread client + background-thread Lightyear loopback server) and `kubi_server` (standalone dedicated binary) |

---

## 5. Voxel Storage, Material Registry & Sparse State

### 5.1 Bit-Packed Palette Chunks (`ChunkVoxels`)

Storing raw `u16` arrays for every `32³` chunk consumes `64 KB` per chunk — wasteful for solid underground stone, sky air, or grassy surface chunks that only contain `3–12` materials. Instead, each chunk uses an adaptive palette representation:

```rust
pub enum ChunkVoxels {
    /// ~4 bytes total: uniform air, solid stone, or solid ocean chunks
    Uniform(VoxelId),
    /// Bit-packed indices into `palette` stored in packed `u64` words
    Paletted {
        palette: Vec<VoxelId>,
        bits_per_entry: u8, // 1, 2, 4, 8, or 16
        words: Vec<u64>,
    },
}
```

| Palette Entries | `bits_per_entry` | `words.len()` (`u64`) | Payload Size (`32³`) | Typical Terrain Example |
| --- | --- | --- | --- | --- |
| `1` | `0` (`Uniform`) | `0` | **~4 B** | Underground deep stone, open sky |
| `2` | `1` | `512` | **4 KB** | Surface grass + air, simple floor |
| `3–4` | `2` | `1,024` | **8 KB** | Hills with grass, dirt, stone, air |
| `5–16` | `4` | `2,048` | **16 KB** | Forest chunks, buildings, structures |
| `17–256` | `8` | `4,096` | **32 KB** | Heavily detailed player builds |
| `257–65,535` | `16` | `8,192` | **64 KB** | Worst-case theoretical ceiling |

* **Dynamic promotion & growth:** `set(x, y, z, id)` transparently promotes `Uniform` → `Paletted(1-bit)` when a second material is written, and repacks `bits_per_entry` (`1 → 2 → 4 → 8 → 16`) if `palette.len()` exceeds `1 << bits_per_entry`.
* **Automatic compaction:** Periodically (and before disk/network serialization), `compact()` strips unused palette entries, shrinks bit width if possible, and collapses back to `Uniform(id)` if all `32,768` voxels share one ID.

### 5.2 Data-Driven `MaterialRegistry` (`assets/materials.ron`)

All voxel types are identified by `VoxelId(pub u16)` (`VoxelId::AIR = VoxelId(0)`) and configured via `assets/materials.ron` rather than hardcoded enums:

```rust
pub enum Opacity {
    Empty,       // Air — skipped by mesher and solid collision
    Opaque,      // Stone, Grass, Wood — culls adjacent opaque & translucent faces
    Translucent, // Water, Glass, Ice — rendered in alpha-blended pass
}

pub struct MaterialDef {
    pub id: VoxelId,
    pub name: String,
    pub opacity: Opacity,
    pub albedo: [f32; 4],            // Linear/sRGB RGBA base color
    pub roughness: f32,              // 0.0..=1.0
    pub metallic: f32,               // 0.0..=1.0
    pub emissive: [f32; 3],          // HDR emissive RGB (e.g., lanterns, magma)
    pub density: f32,                // kg/m^3 for Avian3D dynamic rigid bodies
    pub hardness: f32,               // Mining / tool resistance
    pub blast_resistance: f32,       // Explosion attenuation
    pub structural_strength: f32,    // Cantilever / detachment threshold (0 = immovable bedrock)
    pub sound_group: String,         // Audio cue category ("stone", "wood", "dirt", "glass", "water")
}
```

On connection, the server sends `MaterialManifestMsg { registry }` over `MetaChannel` (verifying `manifest_hash()`), guaranteeing server and clients agree on material IDs, opacity, collision rules, and PBR appearance even when mods or world packs customize `materials.ron`.

### 5.3 Sparse Per-Chunk Side-Maps (`ChunkExtras`)

To avoid bloating untouched terrain chunks with per-voxel state bytes (e.g., damage, blast scorch, fluid depth, or multi-voxel hinge/interactable metadata), `ChunkData` keeps `extras: Option<Box<ChunkExtras>>`:

```rust
pub struct ChunkExtras {
    pub damage: HashMap<u16, u8>,       // Partial fracture progress (0..255)
    pub scorch: HashMap<u16, u8>,       // Teardown-style blast soot intensity
    pub fluid_levels: HashMap<u16, u8>, // Cellular fluid fill level (1..=8)
}
```

Undamaged stone and air chunks allocate **zero bytes** for `ChunkExtras`; only chunks touched by combat, explosives, or flowing water allocate sparse maps.

---

## 6. Rendering Pipeline, Surface Style & Translucency

### 6.1 Rasterized Binary Greedy Meshing (`34³` Padded Volume)

Kubi targets high frame rates on friends' laptops and integrated GPUs while keeping full compatibility with Bevy's shadows, PBR lighting, skinned characters, and particle effects:

1. **Snapshot into `34³` `PaddedChunk`:** The center `32³` chunk plus a `1`-voxel border from up to `26` neighbors is copied into a stack/pool-allocated `34³` scratch buffer on `AsyncComputeTaskPool` (zero lock contention on `ClientVoxelWorld`).
2. **Bitmask Face Culling across `±X, ±Y, ±Z`:**
   * Pack occupancy bits along each row into `u64` words (`u64` bitwise shifts cull internal faces 64 voxels at a time).
   * **Opaque pass culling rule:** Emit a face when the voxel is `Opaque` and its neighbor is `Empty` or `Translucent`.
   * **Translucent pass culling rule:** Emit a face when the voxel is `Translucent` and its neighbor is `Empty` **or** a *different* `VoxelId` (so water-to-water internal faces disappear while water-against-glass boundaries remain crisp).
3. **Per-Corner 25 cm AO & Merge Key:**
   * For every exposed face, evaluate the 3 adjacent neighbor voxels at each of the 4 corners (`side1`, `side2`, `corner`) to produce `ao ∈ 0..=3` per vertex.
   * Build 2D slice masks keyed on `(VoxelId, packed_4x_ao_u8)` and greedily merge maximal `(w × h)` rectangles.
   * **AO Diagonal Flip:** Flip the quad diagonal whenever `ao0 + ao2 < ao1 + ao3` to eliminate triangular shading anisotropy artifacts.
4. **Dual-Pass Output:** Output separate `MeshBuffers` (`opaque` and `translucent`), each scaled by `0.25 m` with verified counter-clockwise (CCW) outward triangle winding on all 6 axes.

### 6.2 Stylized PBR Surface Progression

* **Milestone 1:** Baked vertex colors (`albedo × ao_shade × subtle deterministic voxel hash variation`) on Bevy's `StandardMaterial` (separate opaque and `AlphaMode::Blend` translucent materials).
* **Milestone 2:** Compact packed vertex format (`u32` position/normal/corner-AO + `u16` `VoxelId`) consumed by a custom **WESL `ExtendedMaterial`** reading a GPU `MaterialPalette` storage buffer (`SSBO`). This unlocks per-material **roughness, metallic, emissive glow, world-space procedural micro-grain**, and blast-scorch tinting without adding vertex attributes or splitting draw calls by material.

### 6.3 Distant Binary LOD Clipmaps (Milestone 3)

Because `25 cm` chunks cover `8 m` horizontally, viewing `512–1,024 m` at full resolution would explode chunk counts. Kubi uses concentric **binary mipmap rings** anchored around the camera:

| Ring Level | Voxel Size | Chunk Footprint | Typical Range | Purpose |
| --- | --- | --- | --- | --- |
| **LOD 0** | `0.25 m` (`25 cm`) | `8 m` | `0 – 96 m` | Full destructible gameplay, physics, fine details |
| **LOD 1** | `0.50 m` (`50 cm`) | `16 m` | `96 – 192 m` | Near-field structures & foliage silhouettes |
| **LOD 2** | `1.00 m` (`1 m`) | `32 m` | `192 – 384 m` | Mid-distance hills, forests, buildings |
| **LOD 3–4** | `2.00 m – 4.00 m` | `64 – 128 m` | `384 – 1,024+ m` | Horizon mountains, oceans, and sky silhouettes |

Each coarser LOD downsamples `2×2×2` child voxels by dominant non-empty material, allowing the same greedy mesher to generate distant terrain tiles at a fraction of the memory and triangle cost.

---

## 7. Layered Lighting Architecture

Flood-filling Minecraft-style `0..15` block light at `25 cm` resolution creates a severe scaling trap: a `15`-step radius only illuminates `3.75 m`, while matching a `15 m` radius (`60` voxels) visits `O(60³) ≈ 216,000+` voxels per placed torch or explosion.

Kubi solves this with a **three-layer lighting architecture**:

1. **Direct Sun & Atmospheric Sky (Bevy PBR):** Real-time `DirectionalLight` with Cascaded Shadow Maps (`CSM`) + Bevy `Atmosphere` sky + distance aerial perspective for cheerful sunlit exteriors.
2. **25 cm Micro-Crevice AO (Greedy Mesher):** Baked per-voxel corner AO (`0..=3`) computed at full `25 cm` resolution during greedy meshing gives every carved bevel, brick ledge, and cave wall crisp contact darkening at zero runtime shader cost.
3. **Coarse 50 cm Async RGB + Sky Light Grid (`ChunkLightGrid`):**
   * Each `32³` chunk owns a `16 × 16 × 16` (`50 cm` cell) light grid storing `LightCell(u16)`:
     * Bits `0..4`: Red emissive light (`0..=15`)
     * Bits `4..8`: Green emissive light (`0..=15`)
     * Bits `8..12`: Blue emissive light (`0..=15`)
     * Bits `12..16`: Sky exposure (`0..=15`)
   * Total RAM per chunk: **`8 KB`** (`4,096 × 2 bytes`).
   * At `50 cm` cell spacing, a `0..15` propagation range covers `7.5 m` (or `0..31` / `15.5 m` with `8×` fewer cells than `25 cm`), allowing async cross-chunk BFS updates on worker threads without stalling frames during explosions.
   * In Milestone 3, active light grids upload to a GPU 3D texture atlas (`RGBA8` / `R16UI`) sampled with trilinear interpolation in the WESL fragment shader — keeping deep underground caves genuinely pitch-dark while torches, lanterns, and explosions cast warm colored glow across `25 cm` surfaces.

---

## 8. Hybrid Physics & Bounded Teardown-Style Destruction

### 8.1 Character Physics: Deterministic Swept-AABB Grid Controller

Standard physics capsules snag unpredictably on `25 cm` voxel stairs and add unnecessary jitter to rollback netcode. Instead, players and ground mobs use a **pure-Rust deterministic swept-AABB voxel-grid kinematic controller** (`kubi_voxel::collision::step_character`):

* Axis-separated (`Y → X → Z`) AABB sweep against `VoxelId` solidity queries (`O(1)` chunk/voxel lookup).
* **Auto-step-up (`step_height = 0.52 m`):** Walking up `25 cm` slabs and `50 cm` (`2`-voxel) steps feels effortless without jumping.
* Runs identically inside `kubi_server` and `kubi_client` (`With<Predicted>`) in `FixedUpdate`, making client-side movement prediction and server reconciliation exact and lightweight.

### 8.2 Dynamic Voxel Bodies & Lazy Terrain Colliders (`avian3d` `0.8`, M4)

Teardown-style dynamic objects (felled trees, collapsing walls, bridges, carts, blast debris) are represented as **dynamic voxel rigid bodies** simulated with **`avian3d` `0.8`**:

* Each dynamic body stores a compact local voxel grid + `Collider::compound` built by greedy-merging its solid voxels into minimal 3D cuboids.
* Mass, center of mass, and inertia tensor are derived directly from `MaterialDef::density`.
* **Lazy static terrain colliders:** Static terrain chunks do *not* eagerly generate physics trimeshes on load. Instead, a lightweight spatial monitor generates/invalidates greedy-merged `Collider::compound` boxes **only for chunks overlapping active dynamic rigid bodies' wake AABBs**, keeping RAM and explosion remesh latency near zero.
* Synced across the network via `lightyear_avian3d`.

### 8.3 Bounded Structural Detachment Solver (M4)

To achieve satisfying structural collapse in an infinite multiplayer world without letting a tunnel blast trigger a mountain-sized flood-fill:

1. When voxels are destroyed, the server runs a **strictly budgeted local connectivity BFS** (e.g., max radius `16` voxels / `4 m` from the edit boundary, max visited set `4,096` voxels, max detached island `1,024` voxels) seeded from faces adjacent to the destroyed region.
2. Any island that fails to reach a known anchored voxel (bedrock, deep ground, or boundary outside the search cap) **detaches cleanly** into a new `avian3d` dynamic voxel rigid body inheriting impulse from the blast.
3. Un-detached or oversized blasts emit cheap physical micro-debris cubes (`1–2` voxel particles) for immediate tactile punch.

### 8.4 Translucency & Bounded Cellular Water (M5)

* Separate opaque and translucent geometry pipelines exist from Milestone 1 so `Water`, `Glass`, and `Ice` render cleanly without late mesher rewrites.
* Milestone 5 adds a tick-budgeted cellular fluid solver using `ChunkExtras::fluid_levels`, prioritizing active fluid fronts near player edits so breaching a `25 cm` dam drains water naturally without saturating server CPU.

---

## 9. Multiplayer-Ready Architecture (Day-One Loopback)

### 9.1 Process & Thread Model

```
┌───────────────────────────────────────────┐        CrossbeamIo        ┌────────────────────────────────────────────┐
│           Main Thread: ClientApp          │ ◄───────────────────────► │     Background Thread: ServerApp           │
│                                           │     Lightyear 0.31        │                                            │
│  • DefaultPlugins (Window, GPU, Audio)    │     RawClient/RawServer   │  • MinimalPlugins (Headless, zero GPU/UI)  │
│  • ClientPlugins { tick: 60 Hz }          │                           │  • ServerPlugins { tick: 60 Hz }           │
│  • KubiClientCorePlugin (prediction,      │  Channels:                │  • KubiServerPlugin (ServerWorld,          │
│      ClientVoxelWorld, edit requests)     │   - MetaChannel (OrdRel)  │      WorldGenerator, RegionFileStorage,    │
│  • KubiClientRenderPlugin (async mesher,  │   - ChunkBulk (UnordRel)  │      chunk streaming, edit validation)     │
│      Bevy Mesh3d, camera, DDA gizmo, HUD) │   - VoxelDelta (OrdRel)   │                                            │
└───────────────────────────────────────────┘                           └────────────────────────────────────────────┘
```

* **Zero special-case singleplayer path:** Singleplayer connects `ClientApp` and `ServerApp` via `lightyear::crossbeam::CrossbeamIo::new_pair()` paired with `RawClient`/`RawServer`.
* **Path to friends & dedicated servers (M5):**
  * **Host-and-play listen server:** Run `ServerPlugins` + `UdpIo`/`Steam`/`WebTransport` alongside the local client (or bridge `CrossbeamIo` + remote `UdpIo` endpoints on the same `ServerApp`).
  * **Dedicated server (`kubi_server` binary):** Runs the exact same `KubiServerPlugin` with `MinimalPlugins` + `LogPlugin` and binds a real network endpoint — zero simulation code changes required.

### 9.2 Network Protocol & Replication Split

| Data Category | Lightyear Mechanism | Direction | Notes |
| --- | --- | --- | --- |
| **Material Manifest** | `MetaChannel` (`OrderedReliable`) | S → C | `MaterialManifestMsg` sent on `Connected` |
| **Player Entities** | Replicated ECS (`PlayerId`, `PlayerPosition`, `PlayerVelocity`, `PlayerLook`, `PlayerMovementState`) | S → C | Local player is `Predicted`; remote players are `Interpolated` |
| **Player Movement Input** | `lightyear::input::native::InputPlugin::<PlayerInput>` | C → S | Buffered per tick in `FixedPreUpdate`, redundant packet history against loss |
| **Dynamic Voxel Bodies (M4)** | Replicated ECS (`lightyear_avian3d`) + geometry seed/hash | S → C | Interpolated on clients; server-authoritative collisions |
| **Full Chunks & LOD Tiles** | `ChunkBulkChannel` (`UnorderedReliable`) | S → C | Palette + `ChunkCodec` LZ4 payload (`~1–3 KB` typical surface chunk), budgeted per tick sorted by distance |
| **Voxel Edits & Blasts** | `VoxelDeltaChannel` (`OrderedReliable`) | C ↔ S | `VoxelEditRequest` validated for reach/radius on server → `VoxelBatchDeltaMsg` broadcast to clients holding that chunk |

### 9.3 Bandwidth Estimate (2–16 Friends)

* Typical surface `32³` chunk (`palette + LZ4`): **~1.5 KB**.
* On join (`view_distance = 6`, active vertical slice `12` chunks): ~`2,000` non-uniform chunks ≈ `3 MB` streamed smoothly over `2–4` seconds at `1 MB/s` (~`8 Mbps` burst, ~`120 KB/s` steady walking).
* Explosions (`radius = 4–6` voxels) replicate as compact `(local_idx: u16, VoxelId)` batches or a single `VoxelEditRequest` rather than resending whole chunks.

---

## 10. Pure-Rust Anvil-Style Region Persistence (`kubi_storage`)

Kubi stores world saves in pure Rust without SQLite or C FFI, writing **only modified chunks** (untouched chunks regenerate deterministically from `WorldMeta::seed`).

### 10.1 Directory Layout

```text
<world_dir>/
  world.kmeta                # Postcard-serialized WorldMeta + CRC32 (atomic .tmp + rename)
  regions/
    r.<rx>.<rz>.kreg         # 16 × 16 chunk columns × 32 vertical chunks = 8,192 slots/file
```

Region coordinates: `rx = cx.div_euclid(16)`, `rz = cz.div_euclid(16)`.  
Slot index inside region: `((cy - min_cy) * 256) + (cz.rem_euclid(16) * 16) + cx.rem_euclid(16)`.

### 10.2 `KUBIREG1` Binary Format & Crash Safety

Every `.kreg` file uses `4096`-byte sector alignment and **double-buffered metadata headers** so a power loss mid-write can never corrupt an existing save:

```text
Offset 0x00000:  Header Slot A (sector-aligned fixed size)
Offset 0x1A000:  Header Slot B (sector-aligned fixed size)
Offset 0x34000+: Sector-aligned LZ4 Chunk Payloads (each payload includes length + CRC32)
```

Each header slot stores:
* `magic: [u8; 8]` (`b"KUBIREG1"`)
* `version: u16`
* `generation: u64` (strictly monotonic per commit)
* `min_cy: i32`, `max_cy: i32`
* `slot_table: [SlotEntry; 8192]` where `SlotEntry = { sector_offset: u32, byte_len: u32, crc32: u32 }`
* `header_crc32: u32`

**Write & Recovery Protocol:**
1. **Save chunk:** Encode `(ChunkVoxels, Option<ChunkExtras>)` via `ChunkCodec` (LZ4), compute payload CRC32, append padded to `4096`-byte sectors at EOF, and call `file.sync_data()`.
2. **Commit header:** Write the updated `slot_table` with `generation + 1` and new `header_crc32` into the **inactive** header slot (`A` if active is `B`, or vice versa), then call `file.sync_data()`.
3. **Recovery on open:** Read both Header A and Header B, verify magic and `header_crc32`, and adopt whichever valid header has the higher `generation`. If a crash tore the newest header write, the previous consistent generation remains completely intact.
4. **Compaction:** When overwritten dead sectors exceed a fragmentation threshold (e.g. `>35%` dead space and `>4 MB`), `compact_region()` streams live payloads into `r.<rx>.<rz>.kreg.tmp`, writes Header A, calls `sync_all()`, and atomically replaces the file via `std::fs::rename`.

---

## 11. Staged Implementation Roadmap (`M1` – `M6`)

| Milestone | Core Scope | Exit Criteria |
| --- | --- | --- |
| **M1: Engine Base & Loopback Vertical Slice** *(Next)* | Workspace crates, `kubi_voxel` (25 cm palette chunks, noise worldgen, `34³` binary greedy mesher w/ opaque+translucent & 25 cm AO, DDA raycast, swept-AABB controller), `kubi_storage` (`KUBIREG1` region files), `kubi_protocol` + `kubi_server` + `kubi_client` + `kubi_app` Lightyear `0.31` `CrossbeamIo` loopback | `cargo test --workspace` passes unit + full Client/Server loopback E2E persistence tests; `kubi` launches an interactive sunlit 25 cm world where you walk/fly, step up voxels, raycast-target, carve/place voxels, and persist edits to `.kreg` |
| **M2: Stylized PBR Shader & Atmosphere** | GPU `MaterialPalette` SSBO, custom Bevy `0.20` WESL `ExtendedMaterial` (roughness, metallic, emissive, world-space micro-grain), Bevy procedural `Atmosphere` sky + CSM shadow tuning | Distinct matte stone, glossy water/glass, metallic ore, and glowing lanterns rendered in a unified draw setup with zero vertex-format bloat |
| **M3: 50 cm RGB+Sky Lighting & Distant LODs** | Async cross-chunk BFS propagation on `ChunkLightGrid` (`16³` 50 cm cells), GPU 3D light atlas sampling in WESL, binary LOD clipmaps (`50 cm → 4 m`) | Caves transition smoothly into true darkness; placed lanterns cast colored bounce glow; `500–1,000+ m` draw distance runs smoothly |
| **M4: Teardown Physics & Structural Detachment** | `avian3d` `0.8` integration, bounded local detachment solver, compound greedy-box dynamic voxel rigid bodies, lazy static terrain colliders, `lightyear_avian3d` sync | Blasting bridge supports or tree trunks detaches real tumbling multi-voxel rigid bodies that fracture/settle and replicate cleanly |
| **M5: Friend Multiplayer, Water Flow & Scorching** | UDP/Netcode + Steam/relay host-and-play listen server & dedicated server config, bounded cellular fluid flow in `ChunkExtras`, blast scorch & partial voxel damage decals | Friends join over LAN/internet; water drains through `25 cm` breaches; craters leave scorched rims and chipped partial blocks |
| **M6: Gameplay Foundation Hooks** | Tools/inventory/harvesting tied to `MaterialDef::hardness`, multi-voxel interactive contraptions (doors, hinges, carts), biome richness & POIs, spatialized voxel audio | Playable multiplayer sandbox foundation ready for full survival/building/destruction game loops |
