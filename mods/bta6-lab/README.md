# BTA6 Lab (`BTA6_Lab.asi`) — Sovereign F4 Trainer Extensions

This directory holds BTA6's original clean-room extensions compiled into `mods/BTA6_Lab.asi` on top of upstream **Kerosene** (`v0.15.0-alpha`, `GPL-3.0-or-later`).

## BTA6 Original Additions

1. **Native PC Mouse & Direct Slider Engine ([bta6_mouse.h](src/bta6_mouse.h))**
   - **Non-invasive hover tracking**: highlights the hovered row only when the cursor actually moves (`> 1.5 px`), preserving 100% simultaneous keyboard (`WASD` / `Arrow` / `Numpad`) and gamepad (`D-Pad` / `A` / `B`) control without fighting focus.
   - **Full WASD + Gamepad + Mouse Navigation**: `W`/`S`/`A`/`D` navigate rows and step sliders while `F4` is open (suppressed from gameplay movement via `addMenuKeys`, and automatically suspended while typing in text boxes or when `F4` is closed), seamlessly coexisting with Gamepad `D-Pad`, `Arrows`/`Numpad`, and direct Mouse pointer/drag.
   - **Native `bta6.exe` Host Detection**: recognizes `bta6*.exe` automatically so fresh installs always default to `F4` (Menu), `F2` (Free Camera / Ghost Observer), `F3` (Clean HUD), `F11` (Noclip), and `F12` (First Person) with zero collision against `F9` Telemetry or `F10` Settings.
   - **1-click row interaction**: left-clicking opens submenus, triggers actions, toggles switches, and steps `<` / `>` arrows on lists and numeric sliders.
   - **Smooth live slider dragging**: holding left-click on any `Int` or `Float` bar smoothly scrubs the value in real time with step quantization and persists via `remember::changed()`.
   - **1:1 Mouse Wheel bridge**: reads `bta6_take_panel_wheel()` exported by `bta6.exe` so scrolling works natively while gameplay weapon/camera wheel input stays cleanly isolated.
   - **Quick Back / Close**: right-clicking anywhere (or left-clicking the top breadcrumb bar) steps back one submenu, or closes `F4` at the root menu.

2. **Quick Waypoint Teleport on Main Menu**
   - Promotes 1-click **Teleport to Waypoint** (`bookmarks::waypoint()`) and **Undo Last Teleport** (`bookmarks::undo()`) directly onto `F4`'s Main Menu, backed by safe collision-streaming ground/water landing.

3. **Sovereign Data Isolation & BTA6 LAB Identity**
   - Uses `mods/BTA6_Lab/` as its persistent data, settings, and localization directory (`util::dataDir()`).
   - Displays sovereign **`BTA6 LAB`** header wordmark, **`bta6.lab`** / **`bta6`** footer badge, and **`BTA6 Lab v%s`** startup toast (with `first_person_key=none` by default so native `F7` First Person never duplicates).

## Host Integration

- `BTA6_QoL.asi` listens to `kerosene.menu_opened` / `kerosene.menu_closed` and calls `bta6_set_panel_open(1/0)` on `bta6.exe`.
- While `F4` is open, `bta6.exe` (`mnk.rs`) releases camera capture, shows `IDC_ARROW`, blocks stray gameplay clicks/wheel, and forwards wheel deltas through `bta6_take_panel_wheel()` while keeping `WASD` movement/driving intact.

## Upstream Attribution

- Built on upstream [Kerosene](https://github.com/KeroseneMenu/Kerosene) `v0.15.0-alpha` (`GPL-3.0-or-later`) and [ViceHook](https://github.com/ViceHook/ViceHook) `v0.36.0`.
