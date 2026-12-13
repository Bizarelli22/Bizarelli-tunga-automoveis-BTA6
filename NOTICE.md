# Legal Scope, Non-Affiliation & Open-Source Notice

## 1. Technical Scope & Purpose
This repository contains clean-room, open-source engineering work on a **Direct3D 12 / HLE compatibility and translation runtime** for Windows x64 (`GPL-3.0-or-later`), focused on:
- Memory efficiency (Windows SegmentHeap, lazy virtual reservation, driver cache working-set trimming);
- 8 GB VRAM stability on AMD RDNA 2/3 and NVIDIA GPUs (64 KiB tiled alias-pool packing, 2 MiB reserved geometry chunks, zeroed small-UAV slabs);
- DXR acceleration-structure optimization (deterministic BLAKE3 deduplication of idempotent static BLAS rehydrates);
- AMD FidelityFX FSR 3.1 KeyValue temporal stability calibration and hardware-adaptive launch profiles.

The project is maintained for **software interoperability, graphics architecture research, and educational study**.

## 2. Strict Boundary on Third-Party Property
- **Zero proprietary content:** This repository contains **only source code, build/launch scripts, and technical documentation**. It does **not** include, distribute, or link to copyrighted commercial executables, media archives, encryption keys, firmware dumps, user saves, or pre-compiled shader caches.
- **Official runtime SDKs only:** Optional runtime helpers download only official, publicly redistributable publisher packages (such as Microsoft Direct3D 12 Agility SDK from NuGet and AMD FidelityFX SDK from GPUOpen), verified against pinned SHA-256 digests.
- **No piracy or circumvention support:** Issues, pull requests, or discussions requesting, linking to, or sharing copyrighted third-party binaries or assets are strictly prohibited and will be closed.

## 3. Non-Affiliation & Trademarks
This project is independent and is **not** affiliated with, endorsed by, or sponsored by any hardware vendor, console manufacturer, or software publisher. All trademarks, trade names, and product names are the property of their respective owners.

## 4. License & Open-Source Attribution
Licensed under the **GNU General Public License v3.0 or later** (see [`LICENSE`](LICENSE)).
All third-party libraries under `third-party/` and workspace dependencies retain their respective upstream licenses. This fork builds upon open-source GPL-3.0-or-later community compatibility-layer foundations (`larp` architecture, AMD RDNA workarounds, ultrawide/input/audio/scheduler subsystems), retaining full copyright notices in the corresponding source files.
