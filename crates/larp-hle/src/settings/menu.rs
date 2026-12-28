//! The settings menu over the game: toggled with F10, driven by a pad's
//! d-pad or left stick, A and B and the shoulders, or by the keyboard's
//! arrows, Enter, Escape, Tab and the page keys (`crate::modules::gameinput`
//! gives the buttons held at each of its polls). While it is open, and
//! until everything is let go after it closes, the title is given no pad
//! or keyboard input. Drawn by `larp_gpu::overlay`.

use std::time::{Duration, Instant};

use larp_game::settings::{Page, PresetId, Target, When};
use larp_gpu::overlay::{self, Band, Panel, Row, Span, Tone};

use crate::modules::gameinput::menumouse::MenuSideButtons;
use crate::modules::gameinput::mnk;
use crate::vehicle::AutoCenterMode;

use super::{Pick, QUEUED, State, file, save, state};

/// The menu's actions, as bits of what is held.
pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;
pub const TOGGLE: u32 = 0x100;
/// F7 switches the `first_person` option even when the menu is closed.
pub const FIRST_PERSON: u32 = 0x200;
/// Backspace resets the currently selected bind row back to its default.
pub const RESET_ROW: u32 = 0x400;

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);

const COLUMNS: u16 = 84;
/// Options shown at once; the list scrolls past them.
const VISIBLE: usize = 15;
const LABEL_AT: u16 = 2;
const VALUE_AT: u16 = 38;
const ALT_AT: u16 = 54;
const WHEN_AT: u16 = 69;
/// Rows of the selected option's description.
const ABOUT_ROWS: usize = 2;
/// Rows of when its change takes effect.
const EFFECT_ROWS: usize = 2;

const PAGES: [Page; 2] = [Page::Picture, Page::Untested];
const CONTROLS_PAGE: usize = 2;
const HOTKEYS_PAGE: usize = 3;
const PAGE_COUNT: usize = 4;

const HOTKEY_ROWS: &[(&str, &str, &str, &str)] = &[
    ("BTA6 Settings Panel", "F10", "LB + RB + Dpad Down", "Opens/closes BTA6 Settings with exclusive focus."),
    ("Performance Telemetry HUD", "F9", "LB + RB + Dpad Up", "Toggles FPS, frametime, VRAM and RAM HUD ONLY (never triggers freecam)."),
    ("BTA6 Lab (Weather/Time/TP)", "F4", "RB + Dpad Left", "Opens/closes BTA6 Lab overlay with exclusive focus (game paused behind)."),
    ("First-Person Camera", "F7", "F10 -> Picture", "Toggles native first-person mode live."),
    ("Release / Lock Cursor", "F6", "Mouse only", "Frees or re-captures mouse cursor at any time."),
    ("Force On-Foot Mode", "F5", "Keyboard only", "Temporarily disables keyboard driving overrides."),
    ("Vehicle Camera Auto-Center", "F8", "F10 -> Controls", "Cycles vehicle camera auto-center (auto 1.5s / off / on)."),
    ("Aim Sensitivity - / +", "[ / ]", "F10 -> Controls", "Adjusts live 1:1 mouse sensitivity without opening menus."),
    ("Right-Stick Mouse (Minigame)", "Hold Alt", "Right Stick", "Routes mouse to 360-deg virtual right stick for lockpick/hotwire."),
    ("Menu Navigation (Tab)", "Arrows / Tab", "Dpad / LB-RB", "Navigate menus and switch between Picture, Untested, Controls and Hotkeys."),
];

const AIM_SENS_STEPS: &[f32] = &[
    0.0004, 0.0006, 0.0008, 0.0010, 0.0012, 0.0015, 0.0018, 0.0022, 0.0026, 0.0030, 0.0040, 0.0050,
    0.0060,
];

const STICK_SENS_STEPS: &[f32] = &[0.045, 0.075, 0.100, 0.135, 0.175, 0.220, 0.280, 0.350];
const MODE_SCALE_STEPS: &[f32] = &[0.25, 0.50, 0.65, 0.80, 1.00, 1.25, 1.50, 2.00];
const HOLD_MS_STEPS: &[u32] = &[180, 220, 250, 280, 320, 380, 450, 500];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ControlFilter {
    #[default]
    All,
    Qol,
    Combat,
    Vehicles,
    Menus,
    Movement,
    Minigames,
}

impl ControlFilter {
    const ALL: [Self; 7] = [
        Self::All,
        Self::Qol,
        Self::Combat,
        Self::Vehicles,
        Self::Menus,
        Self::Movement,
        Self::Minigames,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::All => "Todos",
            Self::Qol => "QoL & Prompts",
            Self::Combat => "Combate",
            Self::Vehicles => "Veiculos",
            Self::Menus => "Menus & Celular",
            Self::Movement => "Movimento",
            Self::Minigames => "Minigames",
        }
    }

    fn matches(self, cat: mnk::ControlCategory) -> bool {
        match self {
            Self::All => true,
            Self::Qol => false,
            Self::Combat => cat == mnk::ControlCategory::Combat,
            Self::Vehicles => cat == mnk::ControlCategory::Vehicles,
            Self::Menus => cat == mnk::ControlCategory::Menus,
            Self::Movement => cat == mnk::ControlCategory::Movement,
            Self::Minigames => cat == mnk::ControlCategory::Minigames,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum ControlRow {
    Filter,
    ControlPreset,
    WasdMenuNav,
    VehicleShiftConfirm,
    MenuSideButtons,
    ShowAltPrompt,
    HoldThresholdMs,
    PromptStyle,
    AimSensitivity,
    AimAdsScale,
    VehicleSensScale,
    FirstPersonSensScale,
    AimMode,
    CrouchMode,
    StickSensitivity,
    InvertY,
    SprintMode,
    KeyboardDriving,
    VehicleAutoCenter,
    NativeActions,
    WheelWeaponSwitch,
    Bind(usize),
    ResetDefaults,
}

fn control_rows(filter: ControlFilter) -> Vec<ControlRow> {
    let mut rows = vec![ControlRow::Filter];
    if matches!(filter, ControlFilter::All | ControlFilter::Qol) {
        rows.extend_from_slice(&[
            ControlRow::ControlPreset,
            ControlRow::WasdMenuNav,
            ControlRow::VehicleShiftConfirm,
            ControlRow::MenuSideButtons,
            ControlRow::ShowAltPrompt,
            ControlRow::HoldThresholdMs,
            ControlRow::PromptStyle,
            ControlRow::AimSensitivity,
            ControlRow::AimAdsScale,
            ControlRow::VehicleSensScale,
            ControlRow::FirstPersonSensScale,
            ControlRow::AimMode,
            ControlRow::CrouchMode,
            ControlRow::StickSensitivity,
            ControlRow::InvertY,
            ControlRow::SprintMode,
            ControlRow::KeyboardDriving,
            ControlRow::VehicleAutoCenter,
            ControlRow::NativeActions,
            ControlRow::WheelWeaponSwitch,
        ]);
    }
    for (i, meta) in mnk::CONTROLS.iter().enumerate() {
        if filter.matches(meta.category) {
            rows.push(ControlRow::Bind(i));
        }
    }
    rows.push(ControlRow::ResetDefaults);
    rows
}

fn nearest_idx(steps: &[f32], cur: f32) -> usize {
    steps
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - cur).abs().total_cmp(&(*b - cur).abs()))
        .map_or(0, |(i, _)| i)
}

#[derive(Clone, Copy, Debug)]
struct Rebind {
    control_idx: usize,
    /// `0` = Primary slot, `1` = Alternate slot.
    slot: usize,
    /// Wait for the Enter/A press that started rebinding to be released first.
    wait_release: bool,
}

#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    page: usize,
    /// Active category filter on `CONTROLS_PAGE`.
    control_filter: ControlFilter,
    /// Focused binding slot (`0` = Primary, `1` = Alternate) on `ControlRow::Bind`.
    bind_slot: usize,
    /// Per page: the option the cursor is on and the first one shown.
    cursor: [usize; PAGE_COUNT],
    top: [usize; PAGE_COUNT],
    /// While a value is being chosen: its index in the option's picks
    /// (0 the default on settings pages).
    edit: Option<usize>,
    /// Staged multi-setting batch edits (`opt_index -> Pick`) for `When::Reset`
    /// and `When::Start` options so multiple changes commit in 1 atomic write
    /// and 1 frame reset via the Apply action.
    staged: std::collections::BTreeMap<usize, Pick>,
    /// Staged next-launch resolution choice (`None` = unchanged, `Some(None)` = default,
    /// `Some(Some("2560x1440"))` = explicit resolution synced to Launcher).
    staged_resolution: Option<Option<String>>,
    /// Persisted next-launch resolution synced to Launcher during this session.
    synced_resolution: Option<String>,
    /// While listening for a key or Mouse1..Mouse5 click to rebind.
    rebind: Option<Rebind>,
    /// Swallow keys until all keys are released after a rebind finishes.
    rebind_swallow: bool,
    /// What was held at the last poll.
    held: u32,
    /// The direction repeating and when it repeats next.
    repeat: Option<(u32, Instant)>,
    /// Closed, and the title gets nothing until all is let go.
    swallow: bool,
    /// A line for the next panel (status / feedback note).
    note: Option<String>,
}

impl Menu {
    fn pending_count(&self) -> usize {
        self.staged.len() + usize::from(self.staged_resolution.is_some())
    }
}

/// Row items on the Picture / Untested pages.
#[derive(Clone, Copy, Debug)]
enum SettingsRow {
    Apply,
    Preset,
    Resolution(usize),
    Opt(usize),
}

/// The rows of settings page `page`: when staged batch edits exist, leads with
/// the atomic `Apply` row; page 0 (Graphics) includes the canonical Quality
/// Preset switcher and next-start Resolution selector (synced to Launcher),
/// followed by non-launch, non-ini-only options on that page.
fn settings_rows(s: &State, page: usize) -> Vec<SettingsRow> {
    let mut rows = Vec::new();
    if s.menu.pending_count() > 0 {
        rows.push(SettingsRow::Apply);
    }
    if page == 0 {
        rows.push(SettingsRow::Preset);
        if let Some(res_idx) = s.opts.iter().position(|o| o.def.key == "resolution") {
            rows.push(SettingsRow::Resolution(res_idx));
        }
    }
    for i in 0..s.opts.len() {
        if s.opts[i].def.page == PAGES[page]
            && !s.opts[i].def.at_launch()
            && !s.opts[i].def.ini_only()
        {
            rows.push(SettingsRow::Opt(i));
        }
    }
    rows
}

fn preset_from_choice(idx: usize) -> Option<PresetId> {
    idx.checked_sub(1).and_then(|i| PresetId::ALL.get(i).copied())
}

fn detect_active_preset(s: &State) -> (Option<usize>, &'static str) {
    for (idx, &preset) in PresetId::ALL.iter().enumerate() {
        let matches = preset.entries().iter().all(|&(key, val)| {
            s.opts
                .iter()
                .find(|o| o.def.key == key)
                .is_some_and(|o| o.wanted.is_some_and(|ci| o.def.choices[ci].text == val))
        });
        if matches {
            return (Some(idx + 1), preset.id());
        }
    }
    let all_default = PresetId::Low.entries().iter().all(|&(key, _)| {
        s.opts
            .iter()
            .find(|o| o.def.key == key)
            .is_some_and(|o| o.wanted.is_none())
    });
    if all_default {
        (Some(0), "default")
    } else {
        (None, "custom")
    }
}

/// Applies a canonical quality preset (or resets all preset-managed keys to
/// `default`) in one atomic file save and at most one settings-manager batch.
fn apply_preset_batch(s: &mut State, preset: Option<PresetId>) {
    let mut changed_count = 0usize;
    let mut queued_block = false;
    let keys_and_vals: Vec<(&str, Option<&str>)> = match preset {
        Some(p) => p.entries().iter().map(|&(k, v)| (k, Some(v))).collect(),
        None => PresetId::Low.entries().iter().map(|&(k, _)| (k, None)).collect(),
    };
    for (key, val_opt) in keys_and_vals {
        let Some(o) = s.opts.iter().position(|o| o.def.key == key) else {
            continue;
        };
        let def = s.opts[o].def;
        let to: Pick = match val_opt {
            Some(v) => def.choices.iter().position(|c| c.text == v),
            None => None,
        };
        if s.opts[o].wanted == to {
            continue;
        }
        s.opts[o].wanted = to;
        let text = to.map_or("default", |i| def.choices[i].text);
        s.file.set(def.key, text, def.page);
        let when = s.opts[o].when(s.live);
        match when {
            When::Now | When::Reset if !def.target.in_block() => {
                s.opts[o].running = to;
                super::ours(def.target, to.map(|i| def.choices[i].value));
            }
            When::Now | When::Reset => {
                s.opts[o].queued = Some(to);
                queued_block = true;
            }
            When::Start(_) => {}
        }
        changed_count += 1;
    }
    if queued_block {
        QUEUED.store(true, std::sync::atomic::Ordering::Release);
    }
    let name = preset.map_or("default", PresetId::id);
    if changed_count == 0 {
        s.menu.note = Some(format!("Quality preset already at {name}."));
        return;
    }
    let saved = if !s.writable {
        format!("not written ({} unreadable)", s.path.display())
    } else {
        match save(&s.path, &s.file.text()) {
            Ok(()) => format!("saved to {}", s.path.display()),
            Err(e) => format!("save failed ({e})"),
        }
    };
    println!(
        "settings       menu: quality_preset -> {name} ({changed_count} options updated in 1 batch); {saved}"
    );
    s.menu.note = Some(format!(
        "Applied preset '{name}' ({changed_count} options updated cleanly)."
    ));
}

fn index(pick: Pick) -> usize {
    pick.map_or(0, |i| i + 1)
}

fn pick(index: usize) -> Pick {
    index.checked_sub(1)
}

/// Whether the menu leaves out choice `index` (as [`index`] counts) of
/// `def`: Native / DLAA on a Series S, where the title asserts at a native
/// render size (`larp_gpu::dlss` answers it as Quality there anyway).
fn hidden(def: &larp_game::settings::Setting, index: usize) -> bool {
    matches!(def.target, Target::UpscalerScale)
        && pick(index).is_some_and(|i| def.choices[i].value >= 0.98)
        && larp_gpu::console::current() == larp_gpu::console::Console::SeriesS
}

/// The next choice from `from` by `step` (1 or `n - 1`) of `n`, past those
/// the menu leaves out.
fn step_choice(def: &larp_game::settings::Setting, from: usize, step: usize, n: usize) -> usize {
    let mut at = from;
    for _ in 0..n {
        at = (at + step) % n;
        if !hidden(def, at) {
            break;
        }
    }
    at
}

/// The menu's share of a poll of the input (without raw keyboard keys).
pub fn input(held: u32, anything: bool) -> bool {
    input_with_keys(held, anything, &[])
}

/// The menu's share of a poll of the input: `held` actions, `anything` pressed,
/// and `raw_vks` (currently held keyboard virtual keys for live key rebinding).
/// Returns true if the title is to get no input from this poll.
pub fn input_with_keys(held: u32, anything: bool, raw_vks: &[u8]) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return false;
    };

    // While listening for a rebind, capture the next keyboard key or Mouse1..Mouse5 click.
    if s.menu.open
        && let Some(mut rb) = s.menu.rebind
    {
        if rb.wait_release {
            mnk::set_capturing_rebind(false);
            let _ = mnk::take_rebind_mouse_vk();
            if (held & CONFIRM) == 0 && raw_vks.is_empty() {
                rb.wait_release = false;
                s.menu.rebind = Some(rb);
                mnk::set_capturing_rebind(true);
            }
            s.menu.held = held;
            return true;
        }
        let is_modifier = |vk: u8| matches!(vk, 0x10..=0x12 | 0xA0..=0xA5);
        let key_vk = mnk::take_rebind_mouse_vk()
            .or_else(|| raw_vks.iter().copied().find(|&vk| vk != 0 && !is_modifier(vk)))
            .or_else(|| raw_vks.iter().copied().find(|&vk| vk != 0));
        if let Some(vk) = key_vk {
            mnk::set_capturing_rebind(false);
            if vk == 0x79 /* VK_F10 */ {
                close(s);
                s.menu.held = held;
                return true;
            }
            s.menu.rebind = None;
            s.menu.rebind_swallow = true;
            let meta = mnk::CONTROLS[rb.control_idx];
            let slot_lbl = if rb.slot == 0 { "Primaria" } else { "Alternativa" };
            if vk == 0x1B /* Esc */ {
                s.menu.note = Some("Rebind cancelado.".to_owned());
            } else if vk == 0x2E /* Delete */ {
                s.menu.note = Some(match mnk::set_binding_slot(meta.key, rb.slot, None) {
                    Ok(path) => format!(
                        "Limpo {} [{slot_lbl}] (salvo em {}; prompts atualizados).",
                        meta.label,
                        path.file_name().and_then(|n| n.to_str()).unwrap_or("bindings.ini")
                    ),
                    Err(e) => format!("Erro ao limpar {} [{slot_lbl}] ({e}).", meta.label),
                });
            } else {
                let name = mnk::vk_name(vk);
                let conflict = mnk::find_same_category_conflict(meta.key, vk);
                s.menu.note = Some(match mnk::set_binding_slot(meta.key, rb.slot, Some(vk)) {
                    Ok(path) => {
                        let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("bindings.ini");
                        if let Some(other) = conflict {
                            format!(
                                "{} [{slot_lbl}] -> {name} (AVISO: mesmo contexto de '{}'; salvo em {fname}).",
                                meta.label, other.label
                            )
                        } else {
                            format!(
                                "{} [{slot_lbl}] -> {name} ({fname}; prompts atualizados).",
                                meta.label
                            )
                        }
                    }
                    Err(e) => format!("Nao foi possivel vincular {} -> {name} ({e}).", meta.label),
                });
            }
            show(s);
        }
        s.menu.held = held;
        return true;
    }

    if s.menu.open && s.menu.rebind_swallow {
        let _ = mnk::take_rebind_mouse_vk();
        if raw_vks.is_empty() && held == 0 {
            s.menu.rebind_swallow = false;
        }
        s.menu.held = held;
        return true;
    }

    let pressed = held & !s.menu.held;
    s.menu.held = held;
    if pressed & FIRST_PERSON != 0
        && let Some(o) = s.opts.iter().position(|o| o.def.target == Target::FirstPerson)
    {
        change(s, o, Some(usize::from(!crate::firstperson::on())));
        if s.menu.open {
            show(s);
        }
    }
    if pressed & TOGGLE != 0 {
        if s.menu.open {
            close(s);
        } else {
            s.menu.open = true;
            s.menu.swallow = false;
            show(s);
        }
        return true;
    }
    if !s.menu.open {
        if s.menu.swallow && anything {
            return true;
        }
        s.menu.swallow = false;
        return false;
    }
    let now = Instant::now();
    let mut act = pressed;
    match s.menu.repeat {
        _ if pressed & DIRECTIONS != 0 => {
            let d = pressed & DIRECTIONS;
            s.menu.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
        }
        Some((d, _)) if held & d == 0 => s.menu.repeat = None,
        Some((d, at)) if now >= at => {
            act |= d;
            s.menu.repeat = Some((d, now + REPEAT_EVERY));
        }
        _ => {}
    }
    if act != 0 {
        act_on(s, act);
        if s.menu.open {
            show(s);
        }
    }
    true
}

/// Closes the settings menu immediately without swallowing the next frame
/// (used when an external overlay such as BTA6 Lab acquires exclusive focus).
pub fn force_close() {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return;
    };
    if s.menu.open {
        close(s);
        s.menu.swallow = false;
    }
}

fn close(s: &mut State) {
    mnk::set_capturing_rebind(false);
    s.menu.open = false;
    s.menu.edit = None;
    s.menu.rebind = None;
    s.menu.rebind_swallow = false;
    s.menu.repeat = None;
    s.menu.note = None;
    s.menu.swallow = true;
    overlay::hide();
}

fn control_choice_count(row: ControlRow) -> usize {
    match row {
        ControlRow::Filter => ControlFilter::ALL.len(),
        ControlRow::ControlPreset => mnk::ControlPreset::ALL.len(),
        ControlRow::WasdMenuNav | ControlRow::ShowAltPrompt => 2,
        ControlRow::HoldThresholdMs => HOLD_MS_STEPS.len(),
        ControlRow::VehicleShiftConfirm => mnk::VehicleShiftConfirm::ALL.len(),
        ControlRow::MenuSideButtons => MenuSideButtons::ALL.len(),
        ControlRow::AimSensitivity => AIM_SENS_STEPS.len(),
        ControlRow::AimAdsScale
        | ControlRow::VehicleSensScale
        | ControlRow::FirstPersonSensScale => MODE_SCALE_STEPS.len(),
        ControlRow::AimMode | ControlRow::CrouchMode => 2,
        ControlRow::StickSensitivity => STICK_SENS_STEPS.len(),
        ControlRow::InvertY
        | ControlRow::KeyboardDriving
        | ControlRow::NativeActions
        | ControlRow::WheelWeaponSwitch => 2,
        ControlRow::SprintMode => mnk::SprintMode::ALL.len(),
        ControlRow::VehicleAutoCenter => 3,
        ControlRow::PromptStyle => mnk::PromptMode::ALL.len(),
        ControlRow::Bind(_) | ControlRow::ResetDefaults => 0,
    }
}

fn control_current_idx(s: &State, row: ControlRow) -> usize {
    match row {
        ControlRow::Filter => ControlFilter::ALL
            .iter()
            .position(|&f| f == s.menu.control_filter)
            .unwrap_or(0),
        ControlRow::ControlPreset => 0,
        ControlRow::WasdMenuNav => usize::from(mnk::wasd_menu_nav()),
        ControlRow::HoldThresholdMs => HOLD_MS_STEPS
            .iter()
            .enumerate()
            .min_by_key(|(_, ms)| ms.abs_diff(mnk::hold_threshold_ms()))
            .map_or(3, |(i, _)| i),
        ControlRow::VehicleShiftConfirm => mnk::VehicleShiftConfirm::ALL
            .iter()
            .position(|&m| m == mnk::vehicle_shift_confirm())
            .unwrap_or(0),
        ControlRow::MenuSideButtons => MenuSideButtons::ALL
            .iter()
            .position(|&m| m == mnk::menu_side_buttons())
            .unwrap_or(0),
        ControlRow::ShowAltPrompt => usize::from(mnk::show_alt_prompt()),
        ControlRow::AimSensitivity => nearest_idx(AIM_SENS_STEPS, mnk::aim_sensitivity()),
        ControlRow::AimAdsScale => nearest_idx(MODE_SCALE_STEPS, mnk::aim_ads_scale()),
        ControlRow::VehicleSensScale => nearest_idx(MODE_SCALE_STEPS, mnk::vehicle_sens_scale()),
        ControlRow::FirstPersonSensScale => nearest_idx(MODE_SCALE_STEPS, mnk::first_person_sens_scale()),
        ControlRow::AimMode => usize::from(mnk::aim_mode() == mnk::HoldToggleMode::Toggle),
        ControlRow::CrouchMode => usize::from(mnk::crouch_mode() == mnk::HoldToggleMode::Toggle),
        ControlRow::StickSensitivity => nearest_idx(STICK_SENS_STEPS, mnk::stick_sensitivity()),
        ControlRow::InvertY => usize::from(mnk::invert_y()),
        ControlRow::SprintMode => mnk::SprintMode::ALL
            .iter()
            .position(|&m| m == mnk::sprint_mode())
            .unwrap_or(0),
        ControlRow::KeyboardDriving => usize::from(mnk::keyboard_driving_setting()),
        ControlRow::VehicleAutoCenter => match mnk::vehicle_auto_center_mode() {
            AutoCenterMode::Off => 0,
            AutoCenterMode::Auto => 1,
            AutoCenterMode::On => 2,
        },
        ControlRow::NativeActions => usize::from(mnk::native_actions_enabled()),
        ControlRow::WheelWeaponSwitch => usize::from(mnk::wheel_weapon_switch_enabled()),
        ControlRow::PromptStyle => mnk::PromptMode::ALL
            .iter()
            .position(|&m| m == mnk::prompt_mode())
            .unwrap_or(0),
        ControlRow::Bind(_) | ControlRow::ResetDefaults => 0,
    }
}

fn control_choice_text(row: ControlRow, idx: usize) -> String {
    match row {
        ControlRow::Filter => ControlFilter::ALL
            .get(idx)
            .copied()
            .unwrap_or_default()
            .label()
            .to_owned(),
        ControlRow::ControlPreset => mnk::ControlPreset::ALL
            .get(idx)
            .copied()
            .unwrap_or(mnk::ControlPreset::Bta6Pc)
            .label()
            .to_owned(),
        ControlRow::WasdMenuNav | ControlRow::ShowAltPrompt => {
            if idx != 0 { "on" } else { "off" }.to_owned()
        }
        ControlRow::HoldThresholdMs => {
            format!("{} ms", HOLD_MS_STEPS[idx.min(HOLD_MS_STEPS.len() - 1)])
        }
        ControlRow::VehicleShiftConfirm => mnk::VehicleShiftConfirm::ALL
            .get(idx)
            .copied()
            .unwrap_or_default()
            .as_str()
            .to_owned(),
        ControlRow::MenuSideButtons => match MenuSideButtons::ALL.get(idx).copied().unwrap_or_default() {
            MenuSideButtons::ConfirmBack => "confirm (M4/M5)".to_owned(),
            MenuSideButtons::Tabs => "tabs (LB/RB)".to_owned(),
            MenuSideButtons::Bindings => "bindings".to_owned(),
        },
        ControlRow::AimSensitivity => {
            format!("{:.4}", AIM_SENS_STEPS[idx.min(AIM_SENS_STEPS.len() - 1)])
        }
        ControlRow::AimAdsScale
        | ControlRow::VehicleSensScale
        | ControlRow::FirstPersonSensScale => {
            format!("{:.2}x", MODE_SCALE_STEPS[idx.min(MODE_SCALE_STEPS.len() - 1)])
        }
        ControlRow::AimMode | ControlRow::CrouchMode => {
            if idx != 0 { "toggle" } else { "hold" }.to_owned()
        }
        ControlRow::StickSensitivity => {
            format!("{:.3}", STICK_SENS_STEPS[idx.min(STICK_SENS_STEPS.len() - 1)])
        }
        ControlRow::InvertY
        | ControlRow::KeyboardDriving
        | ControlRow::NativeActions
        | ControlRow::WheelWeaponSwitch => {
            if idx != 0 { "on" } else { "off" }.to_owned()
        }
        ControlRow::SprintMode => mnk::SprintMode::ALL
            .get(idx)
            .copied()
            .unwrap_or_default()
            .as_str()
            .to_owned(),
        ControlRow::VehicleAutoCenter => match idx {
            0 => "off",
            1 => "auto (1.5s)",
            _ => "on",
        }
        .to_owned(),
        ControlRow::PromptStyle => mnk::PromptMode::ALL
            .get(idx)
            .copied()
            .unwrap_or_default()
            .as_str()
            .to_owned(),
        ControlRow::Bind(_) | ControlRow::ResetDefaults => String::new(),
    }
}

fn apply_control_choice(s: &mut State, row: ControlRow, idx: usize) {
    let file_label = |p: &std::path::Path| {
        p.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("bindings.ini")
            .to_owned()
    };
    let res = match row {
        ControlRow::Filter => {
            s.menu.control_filter = ControlFilter::ALL.get(idx).copied().unwrap_or_default();
            s.menu.cursor[CONTROLS_PAGE] = 0;
            s.menu.top[CONTROLS_PAGE] = 0;
            Ok(format!("Categoria -> {}", s.menu.control_filter.label()))
        }
        ControlRow::ControlPreset => {
            let preset = mnk::ControlPreset::ALL
                .get(idx)
                .copied()
                .unwrap_or(mnk::ControlPreset::Bta6Pc);
            mnk::apply_control_preset(preset).map(|p| {
                format!("Perfil '{}' aplicado ({}; prompts atualizados).", preset.label(), file_label(&p))
            })
        }
        ControlRow::WasdMenuNav => {
            let on = idx != 0;
            mnk::set_wasd_menu_nav(on).map(|p| {
                format!("WasdMenuNav -> {} ({})", if on { "on" } else { "off" }, file_label(&p))
            })
        }
        ControlRow::HoldThresholdMs => {
            let ms = HOLD_MS_STEPS[idx.min(HOLD_MS_STEPS.len() - 1)];
            mnk::set_hold_threshold_ms(ms)
                .map(|p| format!("Tempo de Segurar (Hold) -> {ms} ms ({})", file_label(&p)))
        }
        ControlRow::VehicleShiftConfirm => {
            let mode = mnk::VehicleShiftConfirm::ALL.get(idx).copied().unwrap_or_default();
            mnk::set_vehicle_shift_confirm(mode)
                .map(|p| format!("VehicleShiftConfirm -> {} ({})", mode.as_str(), file_label(&p)))
        }
        ControlRow::MenuSideButtons => {
            let mode = MenuSideButtons::ALL.get(idx).copied().unwrap_or_default();
            mnk::set_menu_side_buttons(mode)
                .map(|p| format!("MenuSideButtons -> {} ({})", mode.as_str(), file_label(&p)))
        }
        ControlRow::ShowAltPrompt => {
            let on = idx != 0;
            mnk::set_show_alt_prompt(on).map(|p| {
                format!(
                    "ShowAltPrompt -> {} ({}; prompts atualizados)",
                    if on { "on" } else { "off" },
                    file_label(&p)
                )
            })
        }
        ControlRow::AimSensitivity => {
            let v = AIM_SENS_STEPS[idx.min(AIM_SENS_STEPS.len() - 1)];
            mnk::set_aim_sensitivity(v).map(|p| format!("AimSensitivity -> {v:.4} ({})", file_label(&p)))
        }
        ControlRow::AimAdsScale => {
            let v = MODE_SCALE_STEPS[idx.min(MODE_SCALE_STEPS.len() - 1)];
            mnk::set_aim_ads_scale(v).map(|p| format!("AimAdsScale -> {v:.2}x ({})", file_label(&p)))
        }
        ControlRow::VehicleSensScale => {
            let v = MODE_SCALE_STEPS[idx.min(MODE_SCALE_STEPS.len() - 1)];
            mnk::set_vehicle_sens_scale(v).map(|p| format!("VehicleSensScale -> {v:.2}x ({})", file_label(&p)))
        }
        ControlRow::FirstPersonSensScale => {
            let v = MODE_SCALE_STEPS[idx.min(MODE_SCALE_STEPS.len() - 1)];
            mnk::set_first_person_sens_scale(v).map(|p| format!("FirstPersonSensScale -> {v:.2}x ({})", file_label(&p)))
        }
        ControlRow::AimMode => {
            let mode = if idx != 0 { mnk::HoldToggleMode::Toggle } else { mnk::HoldToggleMode::Hold };
            mnk::set_aim_mode(mode).map(|p| format!("AimMode -> {} ({})", mode.as_str(), file_label(&p)))
        }
        ControlRow::CrouchMode => {
            let mode = if idx != 0 { mnk::HoldToggleMode::Toggle } else { mnk::HoldToggleMode::Hold };
            mnk::set_crouch_mode(mode).map(|p| format!("CrouchMode -> {} ({})", mode.as_str(), file_label(&p)))
        }
        ControlRow::StickSensitivity => {
            let v = STICK_SENS_STEPS[idx.min(STICK_SENS_STEPS.len() - 1)];
            mnk::set_stick_sensitivity(v).map(|p| format!("Sensitivity -> {v:.3} ({})", file_label(&p)))
        }
        ControlRow::InvertY => {
            let on = idx != 0;
            mnk::set_invert_y(on).map(|p| {
                format!("InvertY -> {} ({})", if on { "on" } else { "off" }, file_label(&p))
            })
        }
        ControlRow::SprintMode => {
            let mode = mnk::SprintMode::ALL.get(idx).copied().unwrap_or_default();
            mnk::set_sprint_mode(mode)
                .map(|p| format!("SprintMode -> {} ({})", mode.as_str(), file_label(&p)))
        }
        ControlRow::KeyboardDriving => {
            let on = idx != 0;
            mnk::set_keyboard_driving(on).map(|p| {
                format!("KeyboardDriving -> {} ({})", if on { "on" } else { "off" }, file_label(&p))
            })
        }
        ControlRow::VehicleAutoCenter => {
            let mode = match idx {
                0 => AutoCenterMode::Off,
                1 => AutoCenterMode::Auto,
                _ => AutoCenterMode::On,
            };
            mnk::set_vehicle_auto_center_mode(mode)
                .map(|p| format!("VehicleAutoCenter -> {} ({})", mode.as_str(), file_label(&p)))
        }
        ControlRow::NativeActions => {
            let on = idx != 0;
            mnk::set_native_actions_enabled(on).map(|p| {
                format!("NativeActions -> {} ({})", if on { "on" } else { "off" }, file_label(&p))
            })
        }
        ControlRow::WheelWeaponSwitch => {
            let on = idx != 0;
            mnk::set_wheel_weapon_switch_enabled(on).map(|p| {
                format!(
                    "WheelWeaponSwitch -> {} ({})",
                    if on { "on" } else { "off" },
                    file_label(&p)
                )
            })
        }
        ControlRow::PromptStyle => {
            let mode = mnk::PromptMode::ALL.get(idx).copied().unwrap_or_default();
            mnk::set_prompt_mode(mode).map(|p| {
                format!("Prompts -> {} (ao vivo, {})", mode.as_str(), file_label(&p))
            })
        }
        ControlRow::Bind(_) | ControlRow::ResetDefaults => return,
    };
    s.menu.note = Some(match res {
        Ok(msg) => msg,
        Err(e) => format!("Could not save bindings.ini ({e})."),
    });
}

fn act_on_controls(s: &mut State, act: u32) {
    let list = control_rows(s.menu.control_filter);
    let at = s.menu.cursor[CONTROLS_PAGE].min(list.len().saturating_sub(1));
    let Some(&row) = list.get(at) else { return };
    s.menu.note = None;

    if let Some(e) = s.menu.edit {
        let n = control_choice_count(row).max(1);
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some((e + n - 1) % n);
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some((e + 1) % n);
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            apply_control_choice(s, row, e);
        } else if act & BACK != 0 {
            s.menu.edit = None;
        }
        return;
    }

    if act & UP != 0 {
        s.menu.cursor[CONTROLS_PAGE] = (at + list.len() - 1) % list.len();
    } else if act & DOWN != 0 {
        s.menu.cursor[CONTROLS_PAGE] = (at + 1) % list.len();
    } else if act & PREV_PAGE != 0 {
        s.menu.page = (s.menu.page + PAGE_COUNT - 1) % PAGE_COUNT;
    } else if act & NEXT_PAGE != 0 {
        s.menu.page = (s.menu.page + 1) % PAGE_COUNT;
    } else if act & (LEFT | RIGHT) != 0 {
        match row {
            ControlRow::Filter => {
                let n = ControlFilter::ALL.len();
                let cur = ControlFilter::ALL
                    .iter()
                    .position(|&f| f == s.menu.control_filter)
                    .unwrap_or(0);
                let next = if act & LEFT != 0 { (cur + n - 1) % n } else { (cur + 1) % n };
                s.menu.control_filter = ControlFilter::ALL[next];
                s.menu.cursor[CONTROLS_PAGE] = 0;
                s.menu.top[CONTROLS_PAGE] = 0;
                return;
            }
            ControlRow::Bind(_) => {
                // Dota 2 style: Left/Right switches focused slot between Primary (0) and Alternate (1).
                s.menu.bind_slot = if s.menu.bind_slot == 0 { 1 } else { 0 };
                return;
            }
            _ => {
                s.menu.page = if act & LEFT != 0 {
                    (s.menu.page + PAGE_COUNT - 1) % PAGE_COUNT
                } else {
                    (s.menu.page + 1) % PAGE_COUNT
                };
            }
        }
    } else if act & CONFIRM != 0 {
        if let ControlRow::Filter = row {
            s.menu.edit = Some(control_current_idx(s, row));
            return;
        }
        if !mnk::enabled() {
            s.menu.note = Some("Mouse & Keyboard inactive (check Enabled=1 or bindings.ini syntax).".to_owned());
            return;
        }
        match row {
            ControlRow::Bind(i) => {
                s.menu.rebind = Some(Rebind {
                    control_idx: i,
                    slot: s.menu.bind_slot,
                    wait_release: true,
                });
                return;
            }
            ControlRow::ResetDefaults => {
                s.menu.note = Some(match mnk::reset_defaults() {
                    Ok(p) => format!(
                        "Controles restaurados para o padrao ({}; prompts atualizados).",
                        p.file_name().and_then(|n| n.to_str()).unwrap_or("bindings.ini")
                    ),
                    Err(e) => format!("Could not reset bindings.ini ({e})."),
                });
            }
            _ => s.menu.edit = Some(control_current_idx(s, row)),
        }
    } else if act & RESET_ROW != 0 {
        if let ControlRow::Bind(i) = row {
            let meta = mnk::CONTROLS[i];
            s.menu.note = Some(match mnk::reset_binding(meta.key) {
                Ok(p) => format!(
                    "{} restaurado para '{}' ({}).",
                    meta.label,
                    meta.default_text,
                    p.file_name().and_then(|n| n.to_str()).unwrap_or("bindings.ini")
                ),
                Err(e) => format!("Erro ao restaurar {} ({e}).", meta.label),
            });
        }
    } else if act & BACK != 0 {
        close(s);
        return;
    }

    let page = s.menu.page;
    let at = s.menu.cursor[page];
    let top = &mut s.menu.top[page];
    if at < *top {
        *top = at;
    } else if at >= *top + VISIBLE {
        *top = at + 1 - VISIBLE;
    }
}

fn act_on_hotkeys(s: &mut State, act: u32) {
    let n = HOTKEY_ROWS.len();
    let at = s.menu.cursor[HOTKEYS_PAGE].min(n.saturating_sub(1));
    if act & UP != 0 {
        s.menu.cursor[HOTKEYS_PAGE] = (at + n - 1) % n;
    } else if act & DOWN != 0 {
        s.menu.cursor[HOTKEYS_PAGE] = (at + 1) % n;
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (HOTKEYS_PAGE + PAGE_COUNT - 1) % PAGE_COUNT;
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (HOTKEYS_PAGE + 1) % PAGE_COUNT;
    } else if act & BACK != 0 {
        close(s);
        return;
    }
    let at = s.menu.cursor[HOTKEYS_PAGE];
    let top = &mut s.menu.top[HOTKEYS_PAGE];
    if at < *top {
        *top = at;
    } else if at >= *top + VISIBLE {
        *top = at + 1 - VISIBLE;
    }
}

fn act_on(s: &mut State, act: u32) {
    let page = s.menu.page;
    if page == CONTROLS_PAGE {
        act_on_controls(s, act);
        return;
    }
    if page == HOTKEYS_PAGE {
        act_on_hotkeys(s, act);
        return;
    }
    let list = settings_rows(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let Some(&row_item) = list.get(at) else { return };
    s.menu.note = None;
    if let Some(e) = s.menu.edit {
        match row_item {
            SettingsRow::Apply => {
                s.menu.edit = None;
            }
            SettingsRow::Preset => {
                let n = PresetId::ALL.len() + 1;
                if act & (UP | LEFT) != 0 {
                    s.menu.edit = Some((e + n - 1) % n);
                } else if act & (DOWN | RIGHT) != 0 {
                    s.menu.edit = Some((e + 1) % n);
                } else if act & CONFIRM != 0 {
                    s.menu.edit = None;
                    s.menu.staged.clear();
                    apply_preset_batch(s, preset_from_choice(e));
                } else if act & BACK != 0 {
                    s.menu.edit = None;
                }
            }
            SettingsRow::Resolution(res_idx) => {
                let def = s.opts[res_idx].def;
                let n = def.choices.len() + 1;
                if act & (UP | LEFT) != 0 {
                    s.menu.edit = Some((e + n - 1) % n);
                } else if act & (DOWN | RIGHT) != 0 {
                    s.menu.edit = Some((e + 1) % n);
                } else if act & CONFIRM != 0 {
                    s.menu.edit = None;
                    let chosen = pick(e).map(|i| def.choices[i].text.to_owned());
                    let current = s
                        .menu
                        .synced_resolution
                        .as_deref()
                        .or_else(|| s.opts[res_idx].env.as_ref().map(|(t, _)| t.as_str()));
                    if chosen.as_deref() == current {
                        s.menu.staged_resolution = None;
                    } else {
                        s.menu.staged_resolution = Some(chosen);
                        s.menu.note = Some(format!(
                            "Resolucao na fila ({} pendente(s)). Selecione 'Aplicar' no topo para salvar no Launcher.",
                            s.menu.pending_count()
                        ));
                    }
                } else if act & BACK != 0 {
                    s.menu.edit = None;
                }
            }
            SettingsRow::Opt(o) => {
                let def = s.opts[o].def;
                let n = def.choices.len() + 1;
                if act & (UP | LEFT) != 0 {
                    s.menu.edit = Some(step_choice(def, e, n - 1, n));
                } else if act & (DOWN | RIGHT) != 0 {
                    s.menu.edit = Some(step_choice(def, e, 1, n));
                } else if act & CONFIRM != 0 {
                    s.menu.edit = None;
                    if !hidden(def, e) {
                        let to = pick(e);
                        let when = s.opts[o].when(s.live);
                        if matches!(when, When::Now) && s.menu.pending_count() == 0 {
                            change(s, o, to);
                        } else if s.opts[o].wanted == to {
                            s.menu.staged.remove(&o);
                            s.menu.note = Some(format!("{} voltou ao valor salvo.", def.label));
                        } else {
                            s.menu.staged.insert(o, to);
                            s.menu.note = Some(format!(
                                "{} na fila ({} pendente(s)). Selecione 'Aplicar' no topo para gravar tudo em 1 lote.",
                                def.label,
                                s.menu.pending_count()
                            ));
                        }
                    }
                } else if act & BACK != 0 {
                    s.menu.edit = None;
                }
            }
        }
        return;
    }
    if act & UP != 0 {
        s.menu.cursor[page] = (at + list.len() - 1) % list.len();
    } else if act & DOWN != 0 {
        s.menu.cursor[page] = (at + 1) % list.len();
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (page + PAGE_COUNT - 1) % PAGE_COUNT;
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (page + 1) % PAGE_COUNT;
    } else if act & RESET_ROW != 0 && s.menu.pending_count() > 0 {
        let n = s.menu.pending_count();
        s.menu.staged.clear();
        s.menu.staged_resolution = None;
        s.menu.note = Some(format!("{n} alteracao(oes) pendente(s) descartada(s)."));
        if s.menu.cursor[page] > 0 {
            s.menu.cursor[page] -= 1;
        }
    } else if act & CONFIRM != 0 {
        match row_item {
            SettingsRow::Apply => {
                commit_staged_batch(s);
                s.menu.cursor[page] = 0;
                s.menu.top[page] = 0;
            }
            SettingsRow::Preset => {
                let (active_idx, _) = detect_active_preset(s);
                s.menu.edit = Some(active_idx.unwrap_or(2));
            }
            SettingsRow::Resolution(res_idx) => {
                let def = s.opts[res_idx].def;
                let cur_text = s
                    .menu
                    .staged_resolution
                    .as_ref()
                    .and_then(|o| o.as_deref())
                    .or(s.menu.synced_resolution.as_deref())
                    .or_else(|| s.opts[res_idx].env.as_ref().map(|(t, _)| t.as_str()));
                let cur_idx = cur_text
                    .and_then(|txt| def.choices.iter().position(|c| c.text.eq_ignore_ascii_case(txt)))
                    .map_or(0, |i| i + 1);
                s.menu.edit = Some(cur_idx);
            }
            SettingsRow::Opt(o) => match s.opts[o].def.env.filter(|_| s.opts[o].env.is_some()) {
                Some(var) => {
                    s.menu.note = Some(format!(
                        "Fixed by {var} in the environment: not changed here."
                    ))
                }
                None => {
                    let cur = s.menu.staged.get(&o).copied().unwrap_or(s.opts[o].wanted);
                    s.menu.edit = Some(index(cur));
                }
            },
        }
    } else if act & BACK != 0 {
        close(s);
        return;
    }
    let page = s.menu.page;
    let at = s.menu.cursor[page];
    let top = &mut s.menu.top[page];
    if at < *top {
        *top = at;
    } else if at >= *top + VISIBLE {
        *top = at + 1 - VISIBLE;
    }
}

/// Commits all staged batch edits in one deduplicated atomic `settings.ini` write,
/// at most one frame reset, and writes `launcher-sync.json` whenever any option
/// requires a restart (including `resolution`) so the external Launcher updates
/// automatically and the player only needs to press Play.
fn commit_staged_batch(s: &mut State) {
    let staged = std::mem::take(&mut s.menu.staged);
    let staged_res = s.menu.staged_resolution.take();
    let mut changed_count = 0usize;
    let mut queued_block = false;
    let mut restart_keys: Vec<String> = Vec::new();

    for (o, to) in staged {
        let def = s.opts[o].def;
        if s.opts[o].wanted == to {
            continue;
        }
        s.opts[o].wanted = to;
        let text = to.map_or("default", |i| def.choices[i].text);
        s.file.set(def.key, text, def.page);
        let when = s.opts[o].when(s.live);
        match when {
            When::Now | When::Reset if !def.target.in_block() => {
                s.opts[o].running = to;
                super::ours(def.target, to.map(|i| def.choices[i].value));
            }
            When::Now | When::Reset => {
                s.opts[o].queued = Some(to);
                queued_block = true;
            }
            When::Start(_) => {
                restart_keys.push(def.key.to_owned());
            }
        }
        changed_count += 1;
    }
    if queued_block {
        QUEUED.store(true, std::sync::atomic::Ordering::Release);
    }

    let mut res_sync: Option<String> = None;
    if let Some(chosen) = staged_res {
        let next = chosen.unwrap_or_else(|| "default".to_owned());
        s.menu.synced_resolution = Some(next.clone());
        res_sync = Some(next);
        restart_keys.push("resolution".to_owned());
        changed_count += 1;
    }

    if changed_count == 0 {
        s.menu.note = Some("Nenhuma alteracao pendente para aplicar.".to_owned());
        return;
    }

    let ini_status = if !s.writable {
        format!("nao salvo ({} ilegivel)", s.path.display())
    } else {
        match save(&s.path, &s.file.text()) {
            Ok(()) => "settings.ini salvo sem duplicatas".to_owned(),
            Err(e) => format!("falha ao salvar ({e})"),
        }
    };
    let _ = super::write_launcher_sync(&s.path, res_sync.as_deref(), &restart_keys);
    println!(
        "settings       menu: batch apply ({changed_count} opcoes, restart_keys={restart_keys:?}); {ini_status}"
    );

    if !restart_keys.is_empty() {
        s.menu.note = Some(format!(
            "SALVO & SINCRONIZADO! {} opcao(oes) exigem reiniciar ({}) — feche e clique em Jogar no Launcher.",
            restart_keys.len(),
            restart_keys.join(", ")
        ));
    } else {
        s.menu.note = Some(format!(
            "Aplicado em 1 lote ({changed_count} opcoes, 1 reset) — {ini_status}."
        ));
    }
}

/// The file's value of option `o` becomes `to`: written to the file at
/// once, and given to the title at once or at the next start.
fn change(s: &mut State, o: usize, to: Pick) {
    let opt = &mut s.opts[o];
    if opt.wanted == to {
        return;
    }
    let (was, def) = (opt.text(opt.wanted), opt.def);
    opt.wanted = to;
    let text = to.map_or("default", |i| def.choices[i].text);
    s.file.set(def.key, text, def.page);
    let saved = if !s.writable {
        format!(
            "not written: {} could not be read at the start",
            s.path.display()
        )
    } else {
        match save(&s.path, &s.file.text()) {
            Ok(()) => format!("written to {}", s.path.display()),
            Err(e) => format!("not written to {} ({e})", s.path.display()),
        }
    };
    let opt = &mut s.opts[o];
    let when = match opt.when(s.live) {
        w @ (When::Now | When::Reset) if !def.target.in_block() => {
            opt.running = to;
            super::ours(def.target, to.map(|i| def.choices[i].value));
            if w == When::Now { "at once, by the layer" } else { "at the title's frame reset, which the layer asks for" }
                .to_owned()
        }
        w @ (When::Now | When::Reset) => {
            opt.queued = Some(to);
            QUEUED.store(true, std::sync::atomic::Ordering::Release);
            if w == When::Now { "at once" } else { "at once, by the title's frame reset" }.to_owned()
        }
        When::Start(why) => format!("at the next start ({why})"),
    };
    println!(
        "settings       menu: {} {} -> {}, {when}; {saved}",
        def.key,
        was,
        opt.text(to)
    );
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("one line at least");
        if !line.is_empty() && line.len() + 1 + word.len() > width {
            lines.push(word.to_owned());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    Span { column, text: text.into(), tone }
}

fn row(band: Band, spans: Vec<Span>) -> Row {
    Row { band, spans }
}

fn rule() -> Row {
    row(Band::Rule, Vec::new())
}

fn when_text(when: When) -> (&'static str, Tone) {
    match when {
        When::Now => ("now", Tone::Now),
        When::Reset => ("now, resets", Tone::Now),
        When::Start(_) => ("next start", Tone::Later),
    }
}

fn title_bar(page: usize) -> Row {
    let mut title = vec![span(1, "BIZA'S · BTA6", Tone::Value)];
    let mut column = 24;
    for (i, name) in ["Graficos", "Avancado", "Controles", "Atalhos"].iter().enumerate() {
        let tone = if i == page { Tone::Now } else { Tone::Dim };
        let text = if i == page {
            format!("[{name}]")
        } else {
            format!(" {name} ")
        };
        let width = text.len() as u16 + 3;
        title.push(span(column, text, tone));
        column += width;
    }
    row(Band::Title, title)
}

fn control_row_view(s: &State, r: ControlRow) -> (&'static str, String, &'static str, &'static str) {
    match r {
        ControlRow::Filter => (
            "Categoria (<- / ->)",
            format!("< {} >", s.menu.control_filter.label()),
            "filtro",
            "Filtre controles por contexto estilo Dota 2 (QoL, Combate, Veiculos, Menus & Celular, Movimento, Minigames).",
        ),
        ControlRow::ControlPreset => (
            "Perfil de Controles (1-clique)",
            "Enter escolher".to_owned(),
            "preset",
            "Aplica layout completo instantaneamente: BTA6 PC Padrao, GTA V PC Classico ou FPS Tatico.",
        ),
        ControlRow::WasdMenuNav => (
            "WASD em Menus / Celular",
            if mnk::wasd_menu_nav() { "on" } else { "off" }.to_owned(),
            "now",
            "Permite usar W/A/S/D como setas direcionais ao abrir o celular na mao, paineis in-world, menus e F10.",
        ),
        ControlRow::HoldThresholdMs => (
            "Tempo de Segurar (Hold)",
            format!("{} ms", mnk::hold_threshold_ms()),
            "now",
            "Limite entre Toque curto (Tap) e Segurar (Hold) para acoes duplas (ex: F motor ligado vs desligado).",
        ),
        ControlRow::VehicleShiftConfirm => (
            "Shift confirma no carro",
            mnk::vehicle_shift_confirm().as_str().to_owned(),
            "now",
            "auto: Shift confirma no celular/paineis ou carro parado sem travar lean em movimento; on: sempre confirma; off: so Enter.",
        ),
        ControlRow::MenuSideButtons => (
            "Mouse4/5 em Menus/Celular",
            match mnk::menu_side_buttons() {
                MenuSideButtons::ConfirmBack => "confirm (M4/M5)",
                MenuSideButtons::Tabs => "tabs (LB/RB)",
                MenuSideButtons::Bindings => "bindings",
            }
            .to_owned(),
            "now",
            "Define os botoes laterais do mouse em menus/mapa/celular: confirm (M4=Aceitar, M5=Voltar), tabs (LB/RB) ou bindings.",
        ),
        ControlRow::ShowAltPrompt => (
            "Mostrar Alt-Key na tela",
            if mnk::show_alt_prompt() { "on" } else { "off" }.to_owned(),
            "now",
            "Exibe a tecla Primaria + Alternativa empilhadas nos icones da tela (ex: Shift / Enter, Q / M5). Atualiza ao vivo.",
        ),
        ControlRow::AimSensitivity => (
            "Aim sensitivity",
            format!("{:.4}", mnk::aim_sensitivity()),
            "now",
            "1:1 native mouse sensitivity (rad/count). Hotkeys: [ / ] adjust live.",
        ),
        ControlRow::AimAdsScale => (
            "ADS aim scale",
            format!("{:.2}x", mnk::aim_ads_scale()),
            "now",
            "Mouse sensitivity multiplier while aiming down sights / zoomed.",
        ),
        ControlRow::VehicleSensScale => (
            "Vehicle sens scale",
            format!("{:.2}x", mnk::vehicle_sens_scale()),
            "now",
            "Mouse sensitivity multiplier inside cars, boats and aircraft.",
        ),
        ControlRow::FirstPersonSensScale => (
            "First-person scale",
            format!("{:.2}x", mnk::first_person_sens_scale()),
            "now",
            "Mouse sensitivity multiplier while First-Person view (F7) is active.",
        ),
        ControlRow::AimMode => (
            "Aim trigger mode",
            mnk::aim_mode().as_str().to_owned(),
            "now",
            "Hold RMB to aim (classic) or Toggle aim on foot with one click.",
        ),
        ControlRow::CrouchMode => (
            "Crouch trigger mode",
            mnk::crouch_mode().as_str().to_owned(),
            "now",
            "Hold Ctrl to crouch or Toggle crouch on foot with one press.",
        ),
        ControlRow::StickSensitivity => (
            "Stick sensitivity",
            format!("{:.3}", mnk::stick_sensitivity()),
            "now",
            "Mouse-to-right-stick speed (used on weapon wheel and Alt RightStickMouse).",
        ),
        ControlRow::InvertY => (
            "Invert Y",
            if mnk::invert_y() { "on" } else { "off" }.to_owned(),
            "now",
            "Invert vertical 1:1 mouse aiming.",
        ),
        ControlRow::SprintMode => (
            "Sprint mode",
            mnk::sprint_mode().as_str().to_owned(),
            "now",
            "Optional Auto-Sprint mode: tap (auto-tap A), holda (hold A), click/hold (LS for Standard FPS).",
        ),
        ControlRow::KeyboardDriving => (
            "Keyboard driving",
            if mnk::keyboard_driving_setting() { "on" } else { "off" }.to_owned(),
            "now",
            "W/S gas/brake, Shift/Ctrl lean, Space handbrake (boats keep jump), Q/E aircraft yaw. F5 toggles.",
        ),
        ControlRow::VehicleAutoCenter => (
            "Vehicle auto-center",
            match mnk::vehicle_auto_center_mode() {
                AutoCenterMode::Off => "off",
                AutoCenterMode::Auto => "auto (1.5s)",
                AutoCenterMode::On => "on",
            }
            .to_owned(),
            if crate::vehicle::auto_center_hook_active() { "now" } else { "next start" },
            "Vehicle follow camera: auto (1.5s mouse hold), off (never), or on (stock). F8 cycles live.",
        ),
        ControlRow::NativeActions => (
            "Native PC actions",
            if mnk::native_actions_enabled() { "on" } else { "off" }.to_owned(),
            "now",
            "Surgical native PC controls: wheel weapon switch, H headlights, G quick-throw, X shoulder, Ctrl dive, RMB car aim.",
        ),
        ControlRow::WheelWeaponSwitch => (
            "Wheel weapon switch",
            if mnk::wheel_weapon_switch_enabled() { "on" } else { "off" }.to_owned(),
            "now",
            "Scroll wheel cycles weapons on foot and items inside Weapon Wheel (Map zoom and Menus unaffected).",
        ),
        ControlRow::PromptStyle => (
            "Button prompts",
            mnk::prompt_mode().as_str().to_owned(),
            "now",
            "Estilo dos icones na tela em tempo real: auto (PC key caps), keys, xbox ou playstation.",
        ),
        ControlRow::Bind(i) => {
            let m = mnk::CONTROLS[i];
            (m.label, mnk::format_binding(m.key), "rebind", m.about)
        }
        ControlRow::ResetDefaults => (
            "Reset controls to defaults",
            "press Enter".to_owned(),
            "now",
            "Restore all default Mouse & Keyboard settings and bindings in bindings.ini.",
        ),
    }
}

fn show_controls(s: &State) {
    let list = control_rows(s.menu.control_filter);
    let at = s.menu.cursor[CONTROLS_PAGE].min(list.len().saturating_sub(1));
    let top = s.menu.top[CONTROLS_PAGE];
    let mut rows = Vec::new();
    rows.push(title_bar(CONTROLS_PAGE));
    rows.push(row(
        Band::Plain,
        vec![
            span(1, "Controles Ao Vivo (<-/-> troca Primaria/Alternativa; Tab muda aba)", Tone::Dim),
            span(WHEN_AT + 4, format!("{}/{}", at + 1, list.len()), Tone::Dim),
        ],
    ));
    rows.push(row(
        Band::Plain,
        vec![
            span(LABEL_AT, "ACAO / OPCAO", Tone::Dim),
            span(VALUE_AT, "PRIMARIA", Tone::Dim),
            span(ALT_AT, "ALTERNATIVA", Tone::Dim),
            span(WHEN_AT, "MODO", Tone::Dim),
        ],
    ));

    for slot in 0..VISIBLE {
        let Some(&item) = list.get(top + slot) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        let selected = top + slot == at;
        let (label, value, when, _) = control_row_view(s, item);
        let label_tone = if selected { Tone::Heading } else { Tone::Text };
        let when_tone = match when {
            "next start" => Tone::Later,
            "rebind" | "filtro" => Tone::Dim,
            _ => Tone::Now,
        };
        let mut spans = vec![span(LABEL_AT, label, label_tone)];
        if let ControlRow::Bind(i) = item {
            let m = mnk::CONTROLS[i];
            let [p_vk, a_vk] = mnk::binding_slots(m.key);
            let p_str = mnk::format_slot(p_vk);
            let a_str = mnk::format_slot(a_vk);
            if let Some(rb) = s.menu.rebind.filter(|_| selected) {
                if rb.slot == 0 {
                    spans.push(span(VALUE_AT, "[ Tecla/Mouse.. ]", Tone::Later));
                    spans.push(span(ALT_AT, a_str, Tone::Dim));
                } else {
                    spans.push(span(VALUE_AT, p_str, Tone::Dim));
                    spans.push(span(ALT_AT, "[ Tecla/Mouse.. ]", Tone::Later));
                }
                spans.push(span(WHEN_AT, "ouvindo", Tone::Later));
            } else if selected {
                let p_disp = if s.menu.bind_slot == 0 { format!("[{p_str}]") } else { p_str };
                let a_disp = if s.menu.bind_slot == 1 { format!("[{a_str}]") } else { a_str };
                spans.push(span(VALUE_AT, p_disp, if s.menu.bind_slot == 0 { Tone::Now } else { Tone::Value }));
                spans.push(span(ALT_AT, a_disp, if s.menu.bind_slot == 1 { Tone::Now } else { Tone::Value }));
                spans.push(span(WHEN_AT, if s.menu.bind_slot == 0 { "primaria" } else { "alt" }, Tone::Now));
            } else {
                spans.push(span(VALUE_AT, p_str, Tone::Value));
                spans.push(span(ALT_AT, a_str, Tone::Dim));
                spans.push(span(WHEN_AT, "rebind", Tone::Dim));
            }
        } else if let Some(e) = s.menu.edit.filter(|_| selected) {
            spans.push(span(VALUE_AT, format!("< {} >", control_choice_text(item, e)), Tone::Value));
            spans.push(span(WHEN_AT, when, when_tone));
        } else {
            spans.push(span(VALUE_AT, value, Tone::Value));
            spans.push(span(WHEN_AT, when, when_tone));
        }
        rows.push(row(if selected { Band::Selected } else { Band::Plain }, spans));
    }

    rows.push(rule());
    let about_text = list.get(at).map_or("", |&item| control_row_view(s, item).3);
    let mut about = wrap(about_text, (COLUMNS - 2) as usize);
    about.resize(ABOUT_ROWS, String::new());
    for line in about.into_iter().take(ABOUT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Text)]));
    }

    let effect_text = if let Some(rb) = s.menu.rebind {
        let which = if rb.slot == 0 { "PRIMARIA" } else { "ALTERNATIVA" };
        format!("Pressione qualquer tecla, Mouse1..Mouse5 ou Scroll para [{which}]. Esc cancela; Delete limpa o slot.")
    } else if let Some(ControlRow::Bind(i)) = list.get(at).copied() {
        let m = mnk::CONTROLS[i];
        let preview = mnk::format_prompt_preview(m.key);
        format!(
            "Tela: {preview} | Padrao: {}. <-/-> Primaria/Alt, Enter vincula, Backspace restaura esta linha.",
            m.default_text
        )
    } else {
        "Aplica ao vivo em bindings.ini e atualiza prompts. Atalhos: F5 a pe, F6 cursor, F8 auto-center, [/] sens.".to_owned()
    };
    let mut effect = wrap(&effect_text, (COLUMNS - 2) as usize);
    effect.resize(EFFECT_ROWS, String::new());
    for line in effect.into_iter().take(EFFECT_ROWS) {
        rows.push(row(
            Band::Plain,
            vec![span(1, line, if s.menu.rebind.is_some() { Tone::Later } else { Tone::Now })],
        ));
    }

    let status = s.menu.note.clone().unwrap_or_else(|| match mnk::bindings_path() {
        Some(p) => format!("File: {}", p.display()),
        None => "Inactive: Mouse & Keyboard disabled (LARP_MNK=0, Enabled=0, or invalid bindings.ini).".to_owned(),
    });
    let max_status = (COLUMNS - 2) as usize;
    let status = if status.chars().count() > max_status {
        let tail: String = status
            .chars()
            .rev()
            .take(max_status - 3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("...{tail}")
    } else {
        status
    };
    rows.push(row(Band::Plain, vec![span(1, status, Tone::Later)]));
    rows.push(rule());
    let hints = if s.menu.rebind.is_some() {
        "Press key or Mouse1-5   Esc cancel   Delete clear"
    } else if s.menu.edit.is_some() {
        "Left/Right choose   A/Enter set   B/Esc cancel"
    } else {
        "Up/Down move  Left/Right tab  Enter edit/rebind  Esc close  F10 hide"
    };
    rows.push(row(Band::Plain, vec![span(1, hints, Tone::Dim)]));
    overlay::show(Panel { columns: COLUMNS, rows });
}

fn show_hotkeys(s: &State) {
    let at = s.menu.cursor[HOTKEYS_PAGE].min(HOTKEY_ROWS.len().saturating_sub(1));
    let top = s.menu.top[HOTKEYS_PAGE];
    let mut rows = Vec::new();
    rows.push(title_bar(HOTKEYS_PAGE));
    rows.push(row(
        Band::Plain,
        vec![
            span(1, "Individual Panel Hotkeys + Gamepad Alt Shortcuts (zero collisions).", Tone::Dim),
            span(WHEN_AT + 6, format!("{}/{}", at + 1, HOTKEY_ROWS.len()), Tone::Dim),
        ],
    ));
    rows.push(rule());
    rows.push(row(
        Band::Plain,
        vec![
            span(LABEL_AT, "Action / Panel", Tone::Dim),
            span(VALUE_AT, "Keyboard", Tone::Dim),
            span(56, "Gamepad Alt", Tone::Dim),
        ],
    ));
    for slot in 0..(VISIBLE - 1) {
        let Some(&(label, kb, pad, _)) = HOTKEY_ROWS.get(top + slot) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        let selected = top + slot == at;
        rows.push(row(
            if selected { Band::Selected } else { Band::Plain },
            vec![
                span(LABEL_AT, label, if selected { Tone::Heading } else { Tone::Text }),
                span(VALUE_AT, kb, Tone::Value),
                span(56, pad, Tone::Now),
            ],
        ));
    }
    rows.push(rule());
    let about_text = HOTKEY_ROWS.get(at).map_or("", |r| r.3);
    let mut about = wrap(about_text, (COLUMNS - 2) as usize);
    about.resize(ABOUT_ROWS, String::new());
    for line in about.into_iter().take(ABOUT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Text)]));
    }
    rows.push(row(
        Band::Plain,
        vec![span(1, "Unified Focus Arbiter: only one overlay holds input at a time.", Tone::Now)],
    ));
    rows.push(row(
        Band::Plain,
        vec![span(1, "Gamepad Alt: LB+RB+Down = Settings | LB+RB+Up = Telemetry | RB+Left = Lab.", Tone::Later)],
    ));
    rows.push(row(Band::Plain, Vec::new()));
    rows.push(rule());
    rows.push(row(
        Band::Plain,
        vec![span(1, "Up/Down move  Left/Right tab  Esc close  F10 hide", Tone::Dim)],
    ));
    overlay::show(Panel { columns: COLUMNS, rows });
}

/// The panel for the menu as it stands, shown from the next present.
fn show(s: &State) {
    let page = s.menu.page;
    if page == CONTROLS_PAGE {
        show_controls(s);
        return;
    }
    if page == HOTKEYS_PAGE {
        show_hotkeys(s);
        return;
    }
    let list = settings_rows(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let top = s.menu.top[page];
    let mut rows = Vec::new();
    rows.push(title_bar(page));
    let about_page = match PAGES[page] {
        Page::Picture => "BTA6 Graficos Nativos · presets reais e aplicacao imediata.",
        Page::Untested => "BTA6 Motor Avancado · reflexos, agua, GI, sombras e BVH (sem NO-OPs).",
    };
    rows.push(row(
        Band::Plain,
        vec![
            span(1, about_page, Tone::Dim),
            span(WHEN_AT + 6, format!("{}/{}", at + 1, list.len()), Tone::Dim),
        ],
    ));
    rows.push(rule());
    for slot in 0..VISIBLE {
        let Some(&item) = list.get(top + slot) else {
            rows.push(row(Band::Plain, Vec::new()));
            continue;
        };
        let selected = top + slot == at;
        let label_tone = if selected { Tone::Heading } else { Tone::Text };
        let mut spans = Vec::new();
        match item {
            SettingsRow::Apply => {
                let n = s.menu.pending_count();
                spans.push(span(LABEL_AT, format!(">>> APLICAR {n} ALTERACAO(OES) <<<"), Tone::Now));
                spans.push(span(VALUE_AT, "[Enter] Salvar & Aplicar".to_owned(), Tone::Now));
                spans.push(span(WHEN_AT, "1 lote", Tone::Now));
            }
            SettingsRow::Preset => {
                spans.push(span(LABEL_AT, "Quality preset", label_tone));
                let val = if let Some(e) = s.menu.edit.filter(|_| selected) {
                    let txt = preset_from_choice(e).map_or("default", PresetId::id);
                    format!("< {txt} >")
                } else {
                    detect_active_preset(s).1.to_owned()
                };
                spans.push(span(VALUE_AT, val, Tone::Value));
                spans.push(span(WHEN_AT, "1 batch", Tone::Now));
            }
            SettingsRow::Resolution(res_idx) => {
                let def = s.opts[res_idx].def;
                let staged_mark = if s.menu.staged_resolution.is_some() { "* " } else { "" };
                spans.push(span(LABEL_AT, format!("{staged_mark}Resolution (1080p/1440p/4K)"), label_tone));
                let val = if let Some(e) = s.menu.edit.filter(|_| selected) {
                    let txt = pick(e).map_or("default", |i| def.choices[i].text);
                    format!("< {txt} >")
                } else {
                    s.menu
                        .staged_resolution
                        .as_ref()
                        .map(|o| o.as_deref().unwrap_or("default").to_owned())
                        .or_else(|| s.menu.synced_resolution.clone())
                        .or_else(|| s.opts[res_idx].env.as_ref().map(|(t, _)| t.clone()))
                        .unwrap_or_else(|| "default".to_owned())
                };
                spans.push(span(VALUE_AT, val, if s.menu.staged_resolution.is_some() { Tone::Later } else { Tone::Value }));
                spans.push(span(WHEN_AT, "next start", Tone::Later));
            }
            SettingsRow::Opt(o) => {
                let opt = &s.opts[o];
                let staged = s.menu.staged.get(&o).copied();
                let label = if staged.is_some() {
                    format!("* {}", opt.def.label)
                } else {
                    opt.def.label.to_owned()
                };
                spans.push(span(LABEL_AT, label, label_tone));
                match (&opt.env, s.menu.edit.filter(|_| selected)) {
                    (Some((text, _)), _) => {
                        spans.push(span(VALUE_AT, text.clone(), Tone::Fixed));
                        spans.push(span(WHEN_AT, "environment", Tone::Fixed));
                    }
                    (None, Some(e)) => {
                        spans.push(span(
                            VALUE_AT,
                            format!("< {} >", opt.text(pick(e))),
                            Tone::Value,
                        ));
                        let (w, t) = when_text(opt.when(s.live));
                        spans.push(span(WHEN_AT, w, t));
                    }
                    (None, None) => {
                        let shown = staged.unwrap_or(opt.wanted);
                        spans.push(span(
                            VALUE_AT,
                            opt.text(shown),
                            if staged.is_some() { Tone::Later } else { Tone::Value },
                        ));
                        let (w, t) = when_text(opt.when(s.live));
                        spans.push(span(WHEN_AT, if staged.is_some() { "pendente" } else { w }, if staged.is_some() { Tone::Later } else { t }));
                    }
                }
            }
        }
        rows.push(row(
            if selected {
                Band::Selected
            } else {
                Band::Plain
            },
            spans,
        ));
    }
    rows.push(rule());
    let selected_item = list.get(at).copied();
    let (about_str, impact_line, effect, effect_tone, state_line, selected_in_block) = match selected_item {
        Some(SettingsRow::Apply) => (
            "Grava todas as alteracoes pendentes em 1 unica escrita atomica sem duplicatas e aplica em 1 unico reset de frame.",
            format!("Pendencias na fila: {} | Backspace descarta tudo sem alterar o disco.", s.menu.pending_count()),
            "Opcoes que exigem reinicio sao sincronizadas automaticamente com o Launcher (basta fechar e clicar em Jogar).".to_owned(),
            Tone::Now,
            String::new(),
            false,
        ),
        Some(SettingsRow::Resolution(_)) => (
            "Escolhe a resolucao de saida (1080p, 1440p, 4K ou Ultrawide) para a proxima abertura; sincroniza direto com o Launcher.",
            "Impact: CPU [L]  GPU [VH]  VRAM [VH]  RAM [L]   (4K requer Series X >= 12 GB + Balanced/Perf)".to_owned(),
            "Exige reiniciar o jogo: clique em Aplicar para sincronizar com o Launcher, depois feche e clique em Jogar.".to_owned(),
            Tone::Later,
            String::new(),
            false,
        ),
        Some(SettingsRow::Preset) => {
            let preview = s
                .menu
                .edit
                .and_then(preset_from_choice)
                .or_else(|| detect_active_preset(s).0.and_then(preset_from_choice));
            let desc = match preview {
                Some(p) => p.description(),
                None => "Applies 50 verified CPU/GPU engine levers in 1 batch without touching resolution, upscaler, or TAA.",
            };
            (
                desc,
                "Impact: CPU [VH]  GPU [VH]  VRAM [H]  RAM [M]   (real scaling, zero res trick)".to_owned(),
                "Applies all preset levers in 1 frame reset and writes settings.ini once.".to_owned(),
                Tone::Now,
                String::new(),
                false,
            )
        }
        Some(SettingsRow::Opt(o)) => {
            let opt = &s.opts[o];
            let imp = opt.def.impact();
            let imp_line = format!(
                "Impact: CPU [{}]  GPU [{}]  VRAM [{}]  RAM [{}]",
                imp.cpu.tag(),
                imp.gpu.tag(),
                imp.vram.tag(),
                imp.ram.tag()
            );
            let (eff, tone, run_line) = match (&opt.env, opt.def.env) {
                (Some((text, _)), Some(var)) => (
                    format!("Fixed by {var}={text} in the environment; the file's value is not used."),
                    Tone::Fixed,
                    String::new(),
                ),
                _ => {
                    let when = opt.when(s.live);
                    let tone = if matches!(when, When::Now | When::Reset) {
                        Tone::Now
                    } else {
                        Tone::Later
                    };
                    let running = if opt.wanted != opt.running && !matches!(when, When::Now | When::Reset) {
                        format!("This run: {}.", opt.text(opt.running))
                    } else {
                        super::ours_status(opt.def.target)
                    };
                    (file::when(when), tone, running)
                }
            };
            (opt.def.about, imp_line, eff, tone, run_line, opt.def.target.in_block())
        }
        None => ("", String::new(), String::new(), Tone::Dim, String::new(), false),
    };
    let mut about = wrap(about_str, (COLUMNS - 2) as usize);
    about.resize(ABOUT_ROWS, String::new());
    for line in about.into_iter().take(ABOUT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, Tone::Text)]));
    }
    rows.push(row(Band::Plain, vec![span(1, impact_line, Tone::Value)]));
    let mut effect = wrap(&effect, (COLUMNS - 2) as usize);
    effect.resize(EFFECT_ROWS, String::new());
    for line in effect.into_iter().take(EFFECT_ROWS) {
        rows.push(row(Band::Plain, vec![span(1, line, effect_tone)]));
    }
    let line = s.menu.note.clone().unwrap_or(state_line);
    rows.push(row(Band::Plain, vec![span(1, line, Tone::Later)]));
    if s.manager.is_none() && selected_in_block {
        let last = rows.len() - 1;
        rows[last] = row(
            Band::Plain,
            vec![span(
                1,
                "No hooks for this build: the title's settings are not changed.",
                Tone::Fixed,
            )],
        );
    }
    rows.push(rule());
    let hints = if s.menu.edit.is_some() {
        "Left/Right choose   A/Enter set   B/Esc cancel"
    } else if s.menu.pending_count() > 0 {
        "Up/Down move  Enter edit/Aplicar  Backspace discard batch  Esc close  F10 hide"
    } else {
        "Up/Down move   Left/Right page   A/Enter change   B/Esc close   F10 hide"
    };
    rows.push(row(Band::Plain, vec![span(1, hints, Tone::Dim)]));
    overlay::show(Panel {
        columns: COLUMNS,
        rows,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The screen effects' help texts carry their warnings: each is shown whole in the
    /// panel's rows for it, and each label fits before the value's column.
    #[test]
    fn the_screen_effects_help_fits_the_panel() {
        for key in ["depth_of_field", "vignette", "aim_vignette", "dark_edges", "heat_haze"] {
            let def = larp_game::settings::SETTINGS.iter().find(|s| s.key == key).expect(key);
            let about = wrap(def.about, (COLUMNS - 2) as usize);
            assert!(about.len() <= ABOUT_ROWS, "{key}: {about:?}");
            assert!(def.about.starts_with("Experimental"), "{key}");
            assert!(def.label.chars().count() < usize::from(VALUE_AT - LABEL_AT), "{key}");
        }
    }
}
