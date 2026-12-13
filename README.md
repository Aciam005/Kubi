# Kubi

A performant and cheerful Voxel game. Multiplayer ready to play with friends!

> **Architecture Blueprint:** See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the complete engine specification, system diagrams, automated testing guardrails, and Milestone `1a–6` roadmap.

---

## Design Pillars & Inspirations

Kubi blends three complementary voxel experiences into a clean, vibe-coding-friendly Rust + Bevy codebase built for playing together with friends:

- **Minecraft:** Horizontally infinite procedural worlds, instant visual legibility, and effortless drop-in UDP multiplayer starting in Milestone `1c`.
- **Vintage Story:** Data-driven material depth, sunlit atmospheric vistas, genuinely dark caves lit by warm clustered `PointLight`s, and tangible craftability.
- **Teardown:** Uniform **25 cm** (`0.25 m`) fine-scale voxels everywhere, crisp stylized PBR surfaces, bounded structural collapse, and physical tumbling voxel debris that settles back into the world.

---

## Key Technical Specifications

- **Engine & Language:** Rust (Edition 2024, `1.100+`) + **Bevy `0.20`** (with day-one `[profile.dev.package."*"] opt-level = 3` dev optimization profile)
- **Voxel Grid:** Uniform **25 cm** (`4` voxels/m, `64` voxels/m³) in **`32³` chunks** (`8 m × 8 m × 8 m`), horizontally infinite with `256–512 m` vertical bounds and skirted client-generated binary LOD rings (`25 cm → 4 m`)
- **Chunk & Material Model:** Zero-bit-twiddling `ChunkVoxels` (`Uniform` / `Palette8` / `Direct16`) + `lz4_flex`, data-driven `MaterialRegistry` (RON, server-synced), and sparse per-chunk side-maps (`ChunkExtras`) for damage, scorch, and fluid levels
- **Rendering & Lighting:** Readable `34³` 2D-slice greedy meshing (`Opaque`, `AlphaToCoverage` glass/ice, `Blend` water), standard Bevy vertex layout + fragment-only `.wesl` PBR `ExtendedMaterial`, Bevy `Atmosphere` + `CSM`, `25 cm` opaque-only corner AO, clustered colored `PointLight`s + baked `50 cm` cave Sky Occlusion (`wall_mask` prevents `25 cm` leaks)
- **Hybrid Physics:** Deterministic 3-phase swept-AABB voxel-grid character controller (shared in `kubi_core`) paired with **server-only `avian3d` `0.8`** dynamic voxel rigid bodies, lazy compound static terrain colliders, lock-step multi-source detachment BFS, and sleep-to-revoxelize settling
- **Multiplayer Architecture:** Unified **`lightyear` `0.31`** **UDP + `Netcode`** from Milestone `1c` (`127.0.0.1:0` loopback singleplayer + `--host` / `--connect` friend multiplayer targeting **2–16 friends**), credit-windowed LZ4 chunk streaming, and `CrossbeamIo` for deterministic headless tests
- **Persistence:** Pure-Rust ACID embedded database via **`redb` `4.1`** (`world.redb`, zero C/SQLite dependencies, single-`fsync` batched chunk transactions)

---

## Planned Workspace Architecture

| Crate | Purpose |
| --- | --- |
| `kubi_core` | Headless shared kernel: coordinates, `ChunkVoxels`, `MaterialRegistry`, `fastnoise-lite` worldgen, 2D-slice greedy mesher, DDA raycast, 3-phase swept-AABB collision, `redb` `WorldStorage`, and Lightyear `0.31` protocol types |
| `kubi_server` | Headless authoritative `KubiServerPlugin` (`MinimalPlugins`, zero GPU/window deps): credit-windowed chunk streaming, edit validation, batched `redb` saves, and server-only `avian3d` physics (`M4+`) |
| `kubi_client` | `KubiClientCorePlugin` (prediction & state) + `KubiClientRenderPlugin` (async meshing, Bevy 3D renderer, clustered lights, HUD), plus `kubi` (local/listen/join) and `kubi_server` (dedicated headless) binaries |

---

## Project Status

- **Current Phase:** Vibe-coding-optimized architecture blueprint finalized (`docs/ARCHITECTURE.md`)
- **Next Up — Milestone `1a → 1b → 1c`:**
  - **M1a:** Scaffold the 3-crate workspace and build the visual `25 cm` voxel sandbox kernel (readable greedy meshing, opaque/dithered/water passes, DDA raycast, 3-phase swept-AABB movement, and headless invariant tests).
  - **M1b:** Wire batched crash-safe `redb` world persistence.
  - **M1c:** Connect `kubi_server` and `kubi_client` over Lightyear `0.31` UDP + `Netcode` for local play and LAN/internet friend multiplayer.
