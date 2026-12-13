# Kubi

A performant and cheerful Voxel game. Multiplayer ready to play with friends!

> **Architecture Blueprint:** See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the complete engine specification, system diagrams, binary formats, and Milestone 1–6 roadmap.

---

## Design Pillars & Inspirations

Kubi blends three complementary voxel experiences into a cohesive Rust + Bevy codebase built for playing together with friends:

- **Minecraft:** Horizontally infinite procedural worlds, instant visual legibility, and frictionless drop-in multiplayer.
- **Vintage Story:** Data-driven material depth, sunlit atmospheric vistas, genuinely dark caves lit by warm colored light, and tangible craftability.
- **Teardown:** Uniform **25 cm** (`0.25 m`) fine-scale voxels everywhere, crisp stylized PBR surfaces, bounded structural collapse, and physical tumbling voxel debris.

---

## Key Technical Specifications

- **Engine & Language:** Rust (Edition 2024) + **Bevy `0.20`**
- **Voxel Grid:** Uniform **25 cm** (`4` voxels/m, `64` voxels/m³) in **`32³` chunks** (`8 m × 8 m × 8 m`), horizontally infinite with `256–512 m` vertical bounds and binary LOD clipmaps (`25 cm → 8 m`)
- **Chunk & Material Model:** Bit-packed palette chunks (`0/1/2/4/8/16`-bit over `u64` words), data-driven `MaterialRegistry` (RON, server-synced), and sparse per-chunk side-maps (`ChunkExtras`) for damage, scorch, and fluid levels
- **Rendering & Lighting:** Rasterized `34³` binary greedy meshing with separate Opaque and Translucent passes, stylized PBR voxel shading, Bevy dynamic sun + `Atmosphere` sky, 25 cm baked corner AO, and a coarse `50 cm` (`16³`) async RGB + Sky voxel light grid
- **Hybrid Physics:** Deterministic swept-AABB voxel-grid character controller (shared between server and predicted client) paired with **`avian3d` `0.8`** dynamic voxel rigid bodies, lazy greedy-box static terrain colliders, and a bounded local detachment solver
- **Multiplayer Architecture:** Full loopback client/server from day one via **`lightyear` `0.31`** over `CrossbeamIo` (`RawClient`/`RawServer`), targeting **2–16 friends** (host-and-play listen server + standalone headless dedicated server) with server-authoritative LZ4 chunk streaming
- **Persistence:** Pure-Rust Anvil-style binary region files (`r.<rx>.<rz>.kreg`) with `4096`-byte sectors, double-buffered crash-safe headers, and per-chunk CRC32 integrity

---

## Planned Workspace Architecture

| Crate | Purpose |
| --- | --- |
| `kubi_voxel` | Pure-Rust voxel math, palette chunks, LZ4 `ChunkCodec`, noise worldgen, greedy mesher, DDA raycast, character collision |
| `kubi_storage` | Pure-Rust `WorldStorage` trait and crash-safe double-buffered binary region files (`KUBIREG1`) |
| `kubi_protocol` | Shared headless Lightyear `0.31` channels, chunk/delta/manifest messages, inputs, and replicated components |
| `kubi_server` | Headless authoritative simulation (`MinimalPlugins`, zero GPU/window deps), chunk streaming, validation, persistence |
| `kubi_client` | `KubiClientCorePlugin` (state & client prediction) + `KubiClientRenderPlugin` (async meshing, Bevy 3D renderer, HUD) |
| `kubi_app` | `kubi` (loopback client + background server thread) and `kubi_server` (standalone dedicated server binary) |

---

## Project Status

- **Current Phase:** Architecture blueprint finalized (`docs/ARCHITECTURE.md`)
- **Next Up — Milestone 1:** Scaffold Cargo workspace and build the full headless-isolated Lightyear loopback vertical slice (worldgen, 25 cm binary greedy meshing, opaque + translucent passes, DDA voxel editing, swept-AABB movement, and region persistence).
