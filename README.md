# Kubi

A performant and cheerful Voxel game. Multiplayer ready to play with friends!

> **Architecture Blueprint:** See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the complete engine specification, system diagrams, Bevy `0.20` / Lightyear `0.31` AI coding guardrails, automated testing suites, and Milestone `1a–6` roadmap.

---

## Design Pillars & Inspirations

Kubi blends three complementary voxel experiences into a clean, vibe-coding-friendly Rust + Bevy codebase built for playing together with friends:

- **Minecraft:** Horizontally infinite procedural worlds, instant visual legibility, and effortless drop-in UDP multiplayer starting in Milestone `1b`.
- **Vintage Story:** Data-driven material depth, sunlit atmospheric vistas, genuinely dark caves lit by coalesced warm clustered `PointLight`s, and tangible craftability.
- **Teardown:** Uniform **25 cm** (`0.25 m`) fine-scale voxels everywhere, crisp stylized PBR surfaces, per-component structural collapse, and physical tumbling voxel debris that settles solidly back into the world.

---

## Key Technical Specifications

- **Engine & Language:** Rust (Edition 2024, `1.100+`) + **Bevy `0.20`** (with day-one `[profile.dev.package."*"] opt-level = 3` dev optimization profile)
- **Voxel Grid:** Uniform **25 cm** (`4` voxels/m, `64` voxels/m³) in **`32³` chunks** (`8 m × 8 m × 8 m`), horizontally infinite with `256–512 m` vertical bounds, 1:1 world-meter coordinates (`Transform.translation == WorldPos`), and octant-aligned skirted client-generated binary LOD rings (`25 cm → 4 m`)
- **Chunk & Material Model:** Zero-bit-twiddling `ChunkVoxels` (`Uniform` / `Palette8` / `Direct16`) + versioned `lz4_flex` `0.14` payloads (`ChunkExtras` deferred cleanly to `M5`), and data-driven `MaterialRegistry` (RON, server-synced)
- **Rendering & Lighting:** Readable `34³` 2D-slice greedy meshing (`Opaque` + depth-write-disabled `Blend` translucent passes with zero-Z-fight culling), standard Bevy vertex layout + fragment-only `.wesl` PBR `ExtendedMaterial`, Bevy `Atmosphere` + `CSM`, `25 cm` opaque-only corner AO, coalesced clustered `PointLight`s + direct `25 cm` (`32³`) cave Sky Occlusion
- **Hybrid Physics:** Deterministic 3-phase swept-AABB voxel-grid character controller (shared in `kubi_core`) paired with **server-only `avian3d` `0.8`** (`default-features = false`) dynamic voxel rigid bodies, kinematic player collider proxies, lazy compound static terrain colliders, per-component detachment BFS, and inverse sleep-to-revoxelize settling
- **Multiplayer Architecture:** Unified **`lightyear` `0.31`** **UDP + `Netcode`** from Milestone `1b` via an OS child-process `kubi_server` (`127.0.0.1:0` singleplayer + `--host` / `--connect` friend multiplayer targeting **2–16 friends**), credit-windowed LZ4 chunk streaming, server-confirmed edits, and single-threaded `CrossbeamIo` E2E tests
- **Persistence:** Pure-Rust ACID embedded database via **`redb` `5`** inside `kubi_server` (`world.redb`, zero C/SQLite dependencies, `"meta"`, `"chunks"` with `Uniform(AIR)` tombstones, `"players"`, single-`fsync` batched commits)

---

## Planned Workspace Architecture

| Crate | Purpose |
| --- | --- |
| `kubi_core` | Headless shared kernel (zero `redb` / `avian3d` / render deps): coordinates, `ChunkVoxels`, `MaterialRegistry`, `fastnoise-lite` worldgen, 2-pass 2D-slice greedy mesher, DDA raycast, 3-phase swept-AABB collision, `DynamicBodyTransform`, and Lightyear `0.31` protocol types |
| `kubi_server` | Headless authoritative `KubiServerPlugin` + standalone **`kubi_server`** binary (`MinimalPlugins`, zero GPU/window deps): credit-windowed chunk streaming, edit validation, `redb` `WorldStorage` (`M1c`), stdin-EOF flush, and server-only `avian3d` physics (`M4+`) |
| `kubi_client` | Zero dependency on `kubi_server`: `KubiClientCorePlugin` (prediction & state) + `KubiClientRenderPlugin` (async meshing, Bevy 3D renderer, coalesced lights, HUD), plus **`kubi`** binary (child-process local/host launcher or `--connect`) |

---

## Project Status

- **Current Phase:** Adversarial-reviewed, vibe-coding-ready architecture blueprint finalized (`docs/ARCHITECTURE.md`)
- **Next Up — Milestone `1a → 1b → 1c`:**
  - **M1a:** Scaffold the 3-crate workspace and build the visual `25 cm` voxel sandbox kernel (2-pass greedy meshing, DDA raycast, 3-phase swept-AABB movement, and headless invariant tests).
  - **M1b:** Launch the headless `kubi_server` binary (child-process singleplayer/host + dedicated server) over Lightyear `0.31` UDP + `Netcode` for friend multiplayer and single-threaded `CrossbeamIo` E2E tests.
  - **M1c:** Wire batched crash-safe `redb 5` persistence (`"meta"`, `"chunks"`, `"players"`) exclusively inside `kubi_server` with stdin-EOF/shutdown flush.
