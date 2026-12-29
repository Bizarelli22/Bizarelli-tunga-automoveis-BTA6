# BTA6 Quality of Life Pack (`BTA6_QoL.asi`)

100% original Rust PC Quality-of-Life plugin for **BTA6** (hot-reloadable via `mods/BTA6_QoL/settings.ini` and configurable visually inside **Biza's Launcher -> Mods**).

## Features
- **Phone Auto-Pilot:** Automatically engages native GPS driving (`TASK_VEHICLE_DRIVE_TO_COORD`) when raising the phone while driving with an active waypoint, and releases cleanly on phone close, handbrake, manual override, arrival, or exit.
- **Manual Auto-Pilot & Wander Fallback:** Supports configurable Tap / Hold / Double-Tap triggers.
- **Highway Cruise Control:** Holds cruising speed and releases automatically on brake, handbrake, or collision.
- **One-Tap Vehicle Ergonomics:** Door lock/unlock, all windows up/down, turn signals & hazard lights, keep-engine-running on short tap exit vs. engine-off on hold, optional walk toggle, and personal vehicle protection.
- **Native Phone Focus Bridge:** Subscribes to panel open/close events and pushes live cellphone state into the BTA6 host runtime (`bta6_set_phone_active`) so `WASD` D-Pad navigation never conflicts with movement or driving.

## Building Standalone
1. Clone the open-source `vicehook` SDK alongside this repository (`../vicehook/sdk/rust/vicehook`), or override the dependency path via Cargo config.
2. Run:
   ```powershell
   cargo build --release --manifest-path mods/bta6-qol/Cargo.toml
   ```
3. Copy `target/release/BTA6_QoL.dll` to `mods/BTA6_QoL.asi`.
