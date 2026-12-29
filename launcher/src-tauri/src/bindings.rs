use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::settings;

pub const ACTION_KEYS: &[&str] = &[
    "MoveUp",
    "MoveDown",
    "MoveLeft",
    "MoveRight",
    "Sprint",
    "RT",
    "LT",
    "A",
    "B",
    "X",
    "Y",
    "LB",
    "RB",
    "LS",
    "RS",
    "Menu",
    "View",
    "DpadUp",
    "DpadDown",
    "DpadLeft",
    "DpadRight",
    "Headlights",
    "QuickThrow",
    "SwitchShoulder",
    "Dive",
    "VehicleAim",
    "Reload",
    "MeleeAttack",
    "VehicleDuck",
    "VehicleHorn",
    "ConvertibleRoof",
    "VehicleMenu",
    "Handbrake",
    "AircraftYawLeft",
    "AircraftYawRight",
    "Focus",
    "RightStickMouse",
    "LookUp",
    "LookDown",
    "LookLeft",
    "LookRight",
];

/// Newer native/vehicle/minigame action keys whose defaults are filled in when
/// loading an older `bindings.ini` that didn't mention them at all.
const BACKFILL_ACTIONS: &[&str] = &[
    "Headlights",
    "QuickThrow",
    "SwitchShoulder",
    "Dive",
    "VehicleAim",
    "Reload",
    "MeleeAttack",
    "VehicleDuck",
    "VehicleHorn",
    "ConvertibleRoof",
    "VehicleMenu",
    "Handbrake",
    "AircraftYawLeft",
    "AircraftYawRight",
    "Focus",
    "RightStickMouse",
];

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingsPayload {
    pub path: PathBuf,
    pub exists: bool,
    pub bindings: Bindings,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Bindings {
    pub sensitivity: f32,
    pub native_aim: bool,
    pub aim_sensitivity: f32,
    pub aim_ads_scale: f32,
    pub vehicle_sens_scale: f32,
    pub first_person_sens_scale: f32,
    pub aim_mode: String,
    pub crouch_mode: String,
    pub invert_y: bool,
    pub menu_mouse: bool,
    pub wasd_menu_nav: bool,
    pub vehicle_shift_confirm: String,
    pub menu_side_buttons: String,
    pub show_alt_prompt: bool,
    pub hold_threshold_ms: u32,
    pub prompts: String,
    pub keyboard_driving: bool,
    pub vehicle_auto_center: String,
    pub native_actions: bool,
    pub wheel_weapon_switch: bool,
    pub sprint_mode: String,
    pub keys: BTreeMap<String, Vec<String>>,
}

impl Default for Bindings {
    fn default() -> Self {
        let mut keys = BTreeMap::new();
        for &(action, list) in &[
            ("MoveUp", &["W"][..]),
            ("MoveDown", &["S"][..]),
            ("MoveLeft", &["A"][..]),
            ("MoveRight", &["D"][..]),
            // Default is empty because A = Shift, Enter maps Shift directly to
            // Run/Sprint on the title's Classic scheme without crouching.
            ("Sprint", &[][..]),
            ("RT", &["Mouse1"][..]),
            ("LT", &["Mouse2"][..]),
            ("A", &["Shift", "Enter"][..]),
            ("B", &["R", "Backspace"][..]),
            ("X", &["Space", "X"][..]),
            ("Y", &["F"][..]),
            ("LB", &["Tab"][..]),
            ("RB", &["Q", "Mouse5"][..]),
            ("LS", &["Ctrl"][..]),
            ("RS", &["C", "Mouse3"][..]),
            ("Menu", &["Esc"][..]),
            ("View", &["V"][..]),
            ("DpadUp", &["Up"][..]),
            ("DpadDown", &["Down"][..]),
            ("DpadLeft", &["Left"][..]),
            ("DpadRight", &["E", "Right"][..]),
            ("Headlights", &["H"][..]),
            ("QuickThrow", &["G"][..]),
            ("SwitchShoulder", &["X"][..]),
            ("Dive", &["Ctrl"][..]),
            ("VehicleAim", &["Mouse2"][..]),
            ("Reload", &["R"][..]),
            ("MeleeAttack", &[][..]),
            ("VehicleDuck", &["X"][..]),
            ("VehicleHorn", &["E"][..]),
            ("ConvertibleRoof", &["T"][..]),
            ("VehicleMenu", &["Z"][..]),
            ("Handbrake", &["Space"][..]),
            ("AircraftYawLeft", &["Q"][..]),
            ("AircraftYawRight", &["E"][..]),
            ("Focus", &["CapsLock", "Mouse4"][..]),
            ("RightStickMouse", &["Alt"][..]),
            ("LookUp", &["I"][..]),
            ("LookDown", &["K"][..]),
            ("LookLeft", &["J"][..]),
            ("LookRight", &["L"][..]),
        ] {
            keys.insert(
                action.to_owned(),
                list.iter().map(|s| (*s).to_owned()).collect(),
            );
        }
        Self {
            sensitivity: 0.135,
            native_aim: true,
            aim_sensitivity: 0.0015,
            aim_ads_scale: 1.0,
            vehicle_sens_scale: 1.0,
            first_person_sens_scale: 1.0,
            aim_mode: "hold".to_owned(),
            crouch_mode: "hold".to_owned(),
            invert_y: false,
            menu_mouse: true,
            wasd_menu_nav: true,
            vehicle_shift_confirm: "auto".to_owned(),
            menu_side_buttons: "confirm".to_owned(),
            show_alt_prompt: true,
            hold_threshold_ms: 280,
            prompts: "auto".to_owned(),
            keyboard_driving: true,
            vehicle_auto_center: "auto".to_owned(),
            native_actions: true,
            wheel_weapon_switch: true,
            sprint_mode: "tap".to_owned(),
            keys,
        }
    }
}

pub fn resolve_path(bindings: &Path, game_dir: &Path, base: &Path) -> PathBuf {
    if !bindings.as_os_str().is_empty() {
        return bindings.to_owned();
    }
    if !game_dir.as_os_str().is_empty() {
        return game_dir.join("bindings.ini");
    }
    base.join("bindings.ini")
}

fn parse_flag(input: &str) -> Option<bool> {
    match input.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

fn is_unbound(input: &str) -> bool {
    matches!(
        input.trim().to_ascii_lowercase().as_str(),
        "" | "none" | "unbound" | "off"
    )
}

fn normalize_sprint_mode(input: &str) -> Option<&'static str> {
    match input.trim().to_ascii_lowercase().as_str() {
        "click" => Some("click"),
        "hold" | "holdls" => Some("hold"),
        "tap" | "tapa" => Some("tap"),
        "holda" => Some("holda"),
        _ => None,
    }
}

fn normalize_prompts(input: &str) -> Option<&'static str> {
    match input.trim().to_ascii_lowercase().as_str() {
        "auto" => Some("auto"),
        "keys" | "keycaps" | "keyboard" | "kb" => Some("keys"),
        "xbox" => Some("xbox"),
        "playstation" | "ps" | "dualsense" => Some("playstation"),
        _ => None,
    }
}

fn normalize_hold_toggle(input: &str) -> Option<&'static str> {
    match input.trim().to_ascii_lowercase().as_str() {
        "hold" | "0" | "off" => Some("hold"),
        "toggle" | "1" | "on" => Some("toggle"),
        _ => None,
    }
}

fn normalize_auto_center(input: &str) -> Option<&'static str> {
    match input.trim().to_ascii_lowercase().as_str() {
        "auto" | "delay" | "pc" => Some("auto"),
        "0" | "off" | "false" | "no" | "never" => Some("off"),
        "1" | "on" | "true" | "yes" | "stock" => Some("on"),
        _ => None,
    }
}

fn normalize_vehicle_shift_confirm(input: &str) -> Option<&'static str> {
    match input.trim().to_ascii_lowercase().as_str() {
        "auto" | "smart" => Some("auto"),
        "1" | "on" | "true" | "yes" | "always" => Some("on"),
        "0" | "off" | "false" | "no" | "never" => Some("off"),
        _ => None,
    }
}

fn normalize_menu_side_buttons(input: &str) -> Option<&'static str> {
    match input.trim().to_ascii_lowercase().as_str() {
        "confirm" | "confirm_back" | "ab" | "accept" => Some("confirm"),
        "tabs" | "shoulders" | "lbrb" => Some("tabs"),
        "bindings" | "custom" | "keys" => Some("bindings"),
        _ => None,
    }
}

pub fn normalize_key(token: &str) -> Result<String> {
    let trimmed = token.trim();
    ensure!(!trimmed.is_empty(), "Key binding cannot be empty");
    let upper = trimmed.to_ascii_uppercase();
    if upper.len() == 1 && upper.as_bytes()[0].is_ascii_alphanumeric() {
        return Ok(upper);
    }
    if let Some(hex) = upper.strip_prefix("0X") {
        let code = u8::from_str_radix(hex, 16)
            .with_context(|| format!("Invalid hex virtual key code: {trimmed}"))?;
        ensure!(
            code > 0 && code < 255,
            "Virtual key code must be between 0x01 and 0xFE: {trimmed}"
        );
        return Ok(format!("0x{code:02X}"));
    }
    if let Some(rest) = upper.strip_prefix('F')
        && let Ok(n) = rest.parse::<u8>()
        && (1..=12).contains(&n)
    {
        return Ok(format!("F{n}"));
    }
    if let Some(rest) = upper.strip_prefix("NUMPAD").or_else(|| upper.strip_prefix("NUM"))
        && rest.len() == 1
        && rest.as_bytes()[0].is_ascii_digit()
    {
        return Ok(format!("Num{rest}"));
    }
    let named = match upper.as_str() {
        "MOUSE1" | "LMB" => "Mouse1",
        "MOUSE2" | "RMB" => "Mouse2",
        "MOUSE3" | "MMB" => "Mouse3",
        "MOUSE4" | "MB4" | "XBUTTON1" => "Mouse4",
        "MOUSE5" | "MB5" | "XBUTTON2" => "Mouse5",
        "WHEELUP" => "WheelUp",
        "WHEELDOWN" => "WheelDown",
        "BACKSPACE" | "BKSP" => "Backspace",
        "TAB" => "Tab",
        "ENTER" | "RETURN" => "Enter",
        "SHIFT" => "Shift",
        "LSHIFT" => "LShift",
        "RSHIFT" => "RShift",
        "CTRL" | "CONTROL" => "Ctrl",
        "LCTRL" => "LCtrl",
        "RCTRL" => "RCtrl",
        "ALT" => "Alt",
        "LALT" => "LAlt",
        "RALT" => "RAlt",
        "CAPSLOCK" | "CAPS" => "CapsLock",
        "ESC" | "ESCAPE" => "Esc",
        "SPACE" => "Space",
        "PAGEUP" | "PGUP" => "PageUp",
        "PAGEDOWN" | "PGDN" => "PageDown",
        "END" => "End",
        "HOME" => "Home",
        "INSERT" | "INS" => "Insert",
        "DELETE" | "DEL" => "Delete",
        "LEFT" => "Left",
        "UP" => "Up",
        "RIGHT" => "Right",
        "DOWN" => "Down",
        "SEMICOLON" => "Semicolon",
        "EQUALS" | "PLUS" => "Equals",
        "COMMA" => "Comma",
        "MINUS" => "Minus",
        "PERIOD" | "DOT" => "Period",
        "SLASH" => "Slash",
        "GRAVE" | "TILDE" => "Grave",
        "LBRACKET" => "LBracket",
        "BACKSLASH" => "Backslash",
        "RBRACKET" => "RBracket",
        "QUOTE" | "APOSTROPHE" => "Quote",
        _ => bail!("Unsupported key binding: {trimmed}"),
    };
    Ok(named.to_owned())
}

fn canonical_action(name: &str) -> Option<&'static str> {
    ACTION_KEYS
        .iter()
        .copied()
        .find(|candidate| candidate.eq_ignore_ascii_case(name))
}

pub fn parse(text: &str) -> Result<Bindings> {
    let defaults = Bindings::default();
    let mut b = Bindings {
        sensitivity: 0.135,
        native_aim: true,
        aim_sensitivity: 0.0015,
        aim_ads_scale: 1.0,
        vehicle_sens_scale: 1.0,
        first_person_sens_scale: 1.0,
        aim_mode: "hold".to_owned(),
        crouch_mode: "hold".to_owned(),
        invert_y: false,
        menu_mouse: true,
        wasd_menu_nav: defaults.wasd_menu_nav,
        vehicle_shift_confirm: defaults.vehicle_shift_confirm.clone(),
        menu_side_buttons: defaults.menu_side_buttons.clone(),
        show_alt_prompt: defaults.show_alt_prompt,
        hold_threshold_ms: defaults.hold_threshold_ms,
        prompts: defaults.prompts.clone(),
        keyboard_driving: defaults.keyboard_driving,
        vehicle_auto_center: defaults.vehicle_auto_center.clone(),
        native_actions: defaults.native_actions,
        wheel_weapon_switch: defaults.wheel_weapon_switch,
        sprint_mode: "click".to_owned(),
        keys: ACTION_KEYS
            .iter()
            .map(|&k| (k.to_owned(), Vec::new()))
            .collect(),
    };
    let mut seen_actions = std::collections::HashSet::<&'static str>::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let line_no = idx + 1;
        let Some((lhs, rhs)) = line.split_once('=') else {
            bail!("bindings.ini line {line_no}: expected Key = Value");
        };
        let key = lhs.trim();
        let val = rhs.trim();
        if key.eq_ignore_ascii_case("Enabled") {
            let _ = parse_flag(val);
            continue;
        }
        if key.eq_ignore_ascii_case("Sensitivity") {
            let parsed: f32 = val
                .parse()
                .ok()
                .filter(|v: &f32| v.is_finite() && *v > 0.0)
                .with_context(|| format!("bindings.ini line {line_no}: invalid Sensitivity"))?;
            b.sensitivity = parsed;
            continue;
        }
        if key.eq_ignore_ascii_case("AimSensitivity") {
            let parsed: f32 = val
                .parse()
                .ok()
                .filter(|v: &f32| v.is_finite() && *v > 0.0)
                .with_context(|| format!("bindings.ini line {line_no}: invalid AimSensitivity"))?;
            b.aim_sensitivity = parsed;
            continue;
        }
        if key.eq_ignore_ascii_case("AimAdsScale") {
            b.aim_ads_scale = val
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && (0.2..=3.0).contains(v))
                .with_context(|| format!("bindings.ini line {line_no}: invalid AimAdsScale"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("VehicleSensScale") {
            b.vehicle_sens_scale = val
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && (0.2..=3.0).contains(v))
                .with_context(|| format!("bindings.ini line {line_no}: invalid VehicleSensScale"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("FirstPersonSensScale") {
            b.first_person_sens_scale = val
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && (0.2..=3.0).contains(v))
                .with_context(|| format!("bindings.ini line {line_no}: invalid FirstPersonSensScale"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("AimMode") {
            b.aim_mode = normalize_hold_toggle(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid AimMode"))?
                .to_owned();
            continue;
        }
        if key.eq_ignore_ascii_case("CrouchMode") {
            b.crouch_mode = normalize_hold_toggle(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid CrouchMode"))?
                .to_owned();
            continue;
        }
        if key.eq_ignore_ascii_case("NativeAim") {
            b.native_aim = parse_flag(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid NativeAim"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("InvertY") {
            b.invert_y = parse_flag(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid InvertY"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("MenuMouse") {
            b.menu_mouse = parse_flag(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid MenuMouse"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("WasdMenuNav") || key.eq_ignore_ascii_case("wasd_menu_nav") {
            b.wasd_menu_nav = parse_flag(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid WasdMenuNav"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("VehicleShiftConfirm")
            || key.eq_ignore_ascii_case("vehicle_shift_confirm")
        {
            b.vehicle_shift_confirm = normalize_vehicle_shift_confirm(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid VehicleShiftConfirm"))?
                .to_owned();
            continue;
        }
        if key.eq_ignore_ascii_case("MenuSideButtons")
            || key.eq_ignore_ascii_case("menu_side_buttons")
        {
            b.menu_side_buttons = normalize_menu_side_buttons(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid MenuSideButtons"))?
                .to_owned();
            continue;
        }
        if key.eq_ignore_ascii_case("ShowAltPrompt") || key.eq_ignore_ascii_case("show_alt_prompt") {
            b.show_alt_prompt = parse_flag(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid ShowAltPrompt"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("HoldThresholdMs") || key.eq_ignore_ascii_case("hold_threshold_ms") {
            b.hold_threshold_ms = val
                .parse::<u32>()
                .ok()
                .filter(|ms| (150..=700).contains(ms))
                .with_context(|| format!("bindings.ini line {line_no}: invalid HoldThresholdMs"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("Prompts") {
            b.prompts = normalize_prompts(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid Prompts"))?
                .to_owned();
            continue;
        }
        if key.eq_ignore_ascii_case("KeyboardDriving") {
            b.keyboard_driving = parse_flag(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid KeyboardDriving"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("VehicleAutoCenter") {
            b.vehicle_auto_center = normalize_auto_center(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid VehicleAutoCenter"))?
                .to_owned();
            continue;
        }
        if key.eq_ignore_ascii_case("NativeActions") {
            b.native_actions = parse_flag(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid NativeActions"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("WheelWeaponSwitch") {
            b.wheel_weapon_switch = parse_flag(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid WheelWeaponSwitch"))?;
            continue;
        }
        if key.eq_ignore_ascii_case("SprintMode") {
            b.sprint_mode = normalize_sprint_mode(val)
                .with_context(|| format!("bindings.ini line {line_no}: invalid SprintMode"))?
                .to_owned();
            continue;
        }
        let Some(action) = canonical_action(key) else {
            bail!("bindings.ini line {line_no}: unknown binding '{key}'");
        };
        seen_actions.insert(action);
        let entry = b.keys.entry(action.to_owned()).or_default();
        if is_unbound(val) {
            entry.clear();
            continue;
        }
        for part in val.split(',') {
            if is_unbound(part) {
                continue;
            }
            let norm = normalize_key(part)
                .with_context(|| format!("bindings.ini line {line_no}: invalid key"))?;
            if !entry.iter().any(|k| k.eq_ignore_ascii_case(&norm)) {
                entry.push(norm);
            }
        }
    }
    // Backfill newly added native/vehicle/minigame action defaults when reading
    // an older bindings.ini that never specified them.
    for &action in BACKFILL_ACTIONS {
        if !seen_actions.contains(action)
            && let Some(def_keys) = defaults.keys.get(action)
        {
            b.keys.insert(action.to_owned(), def_keys.clone());
        }
    }
    Ok(b)
}

pub fn validate_and_normalize(mut b: Bindings) -> Result<Bindings> {
    ensure!(
        b.sensitivity.is_finite() && b.sensitivity > 0.0 && b.sensitivity <= 5.0,
        "Stick sensitivity must be between 0.005 and 5.0"
    );
    ensure!(
        b.aim_sensitivity.is_finite() && (0.00005..=0.05).contains(&b.aim_sensitivity),
        "1:1 Aim sensitivity must be between 0.00005 and 0.05"
    );
    b.aim_ads_scale = if b.aim_ads_scale.is_finite() { b.aim_ads_scale.clamp(0.2, 3.0) } else { 1.0 };
    b.vehicle_sens_scale = if b.vehicle_sens_scale.is_finite() { b.vehicle_sens_scale.clamp(0.2, 3.0) } else { 1.0 };
    b.first_person_sens_scale = if b.first_person_sens_scale.is_finite() { b.first_person_sens_scale.clamp(0.2, 3.0) } else { 1.0 };
    b.aim_mode = normalize_hold_toggle(&b.aim_mode)
        .context("Aim mode must be hold or toggle")?
        .to_owned();
    b.crouch_mode = normalize_hold_toggle(&b.crouch_mode)
        .context("Crouch mode must be hold or toggle")?
        .to_owned();
    b.sprint_mode = normalize_sprint_mode(&b.sprint_mode)
        .context("Sprint mode must be click, hold, tap, or holda")?
        .to_owned();
    b.prompts = normalize_prompts(&b.prompts)
        .context("Prompts must be auto, keys, xbox, or playstation")?
        .to_owned();
    b.vehicle_shift_confirm = normalize_vehicle_shift_confirm(&b.vehicle_shift_confirm)
        .context("VehicleShiftConfirm must be auto, on, or off")?
        .to_owned();
    b.menu_side_buttons = normalize_menu_side_buttons(&b.menu_side_buttons)
        .context("MenuSideButtons must be confirm, tabs, or bindings")?
        .to_owned();
    b.hold_threshold_ms = b.hold_threshold_ms.clamp(150, 700);
    b.vehicle_auto_center = normalize_auto_center(&b.vehicle_auto_center)
        .context("Vehicle auto-center must be auto, off, or on")?
        .to_owned();

    let mut normalized_keys: BTreeMap<String, Vec<String>> = ACTION_KEYS
        .iter()
        .map(|&k| (k.to_owned(), Vec::new()))
        .collect();
    for (action, list) in b.keys {
        let Some(canon) = canonical_action(&action) else {
            bail!("Unknown keybind action '{action}'");
        };
        let mut out = Vec::new();
        for token in list {
            if is_unbound(&token) {
                continue;
            }
            let norm = normalize_key(&token)?;
            if !out
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&norm))
            {
                out.push(norm);
            }
        }
        normalized_keys.insert(canon.to_owned(), out);
    }
    b.keys = normalized_keys;
    Ok(b)
}

pub fn format_ini(b: &Bindings) -> String {
    let mut out = String::new();
    out.push_str("# Edit while the game is closed, or live via F10 -> Controls.\n");
    out.push_str("# Multiple keys for one button are separated by commas. Mouse1 = left, Mouse2 = right.\n");
    out.push_str("# A-Z, 0-9, named keys (CapsLock, Shift, Ctrl, Alt, Mouse1..5, WheelUp/WheelDown, F1..F12,\n");
    out.push_str("# Num0..Num9, Arrows), or Windows virtual key codes such as 0xA2.\n");
    out.push_str("# Live hotkeys: F5 = on-foot mode, F6 = cursor lock, F7 = first-person, F8 = auto-center, [/] = AimSensitivity\n");
    out.push_str(&format!("Sensitivity = {}\n", b.sensitivity));
    out.push_str(&format!("NativeAim = {}\n", u8::from(b.native_aim)));
    out.push_str(&format!("AimSensitivity = {}\n", b.aim_sensitivity));
    out.push_str(&format!("AimAdsScale = {}\n", b.aim_ads_scale));
    out.push_str(&format!("VehicleSensScale = {}\n", b.vehicle_sens_scale));
    out.push_str(&format!("FirstPersonSensScale = {}\n", b.first_person_sens_scale));
    out.push_str(&format!("AimMode = {}\n", b.aim_mode));
    out.push_str(&format!("CrouchMode = {}\n", b.crouch_mode));
    out.push_str(&format!("InvertY = {}\n", u8::from(b.invert_y)));
    out.push_str(&format!("MenuMouse = {}\n", u8::from(b.menu_mouse)));
    out.push_str(&format!("WasdMenuNav = {}\n", u8::from(b.wasd_menu_nav)));
    out.push_str(&format!("VehicleShiftConfirm = {}\n", b.vehicle_shift_confirm));
    out.push_str(&format!("MenuSideButtons = {}\n", b.menu_side_buttons));
    out.push_str(&format!("ShowAltPrompt = {}\n", u8::from(b.show_alt_prompt)));
    out.push_str(&format!("HoldThresholdMs = {}\n", b.hold_threshold_ms));
    out.push_str(&format!("Prompts = {}\n", b.prompts));
    out.push_str(&format!("KeyboardDriving = {}\n", u8::from(b.keyboard_driving)));
    out.push_str(&format!("VehicleAutoCenter = {}\n", b.vehicle_auto_center));
    out.push_str(&format!("NativeActions = {}\n", u8::from(b.native_actions)));
    out.push_str(&format!("WheelWeaponSwitch = {}\n", u8::from(b.wheel_weapon_switch)));

    let write_action = |out: &mut String, action: &str, write_none: bool| {
        if let Some(list) = b.keys.get(action)
            && !list.is_empty()
        {
            out.push_str(&format!("{action} = {}\n", list.join(", ")));
        } else if write_none {
            out.push_str(&format!("{action} = none\n"));
        }
    };

    for action in [
        "Headlights",
        "QuickThrow",
        "SwitchShoulder",
        "Dive",
        "VehicleAim",
        "Reload",
        "MeleeAttack",
        "VehicleDuck",
        "VehicleHorn",
        "ConvertibleRoof",
        "VehicleMenu",
        "Handbrake",
        "AircraftYawLeft",
        "AircraftYawRight",
        "Focus",
        "RightStickMouse",
    ] {
        write_action(&mut out, action, true);
    }

    for action in ["MoveUp", "MoveDown", "MoveLeft", "MoveRight"] {
        write_action(&mut out, action, false);
    }
    write_action(&mut out, "Sprint", true);
    out.push_str(&format!("SprintMode = {}\n", b.sprint_mode));
    for action in [
        "RT",
        "LT",
        "A",
        "B",
        "X",
        "Y",
        "LB",
        "RB",
        "LS",
        "RS",
        "Menu",
        "View",
        "DpadUp",
        "DpadDown",
        "DpadLeft",
        "DpadRight",
        "LookUp",
        "LookDown",
        "LookLeft",
        "LookRight",
    ] {
        write_action(&mut out, action, false);
    }
    out
}

pub fn load(path: &Path) -> Result<BindingsPayload> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(BindingsPayload {
            path: path.to_owned(),
            exists: true,
            bindings: parse(&text)?,
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BindingsPayload {
            path: path.to_owned(),
            exists: false,
            bindings: Bindings::default(),
        }),
        Err(error) => Err(error).with_context(|| format!("Reading {}", path.display())),
    }
}

pub fn save(path: &Path, bindings: Bindings) -> Result<BindingsPayload> {
    let clean = validate_and_normalize(bindings)?;
    let ini = format_ini(&clean);
    settings::atomic_write(path, ini.as_bytes())?;
    Ok(BindingsPayload {
        path: path.to_owned(),
        exists: true,
        bindings: clean,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_bindings_roundtrip_and_preserve_rockstar_pc_defaults() {
        let def = Bindings::default();
        let text = format_ini(&def);
        assert!(text.contains("Prompts = auto"));
        assert!(text.contains("KeyboardDriving = 1"));
        assert!(text.contains("VehicleAutoCenter = auto"));
        assert!(text.contains("NativeActions = 1"));
        assert!(text.contains("WheelWeaponSwitch = 1"));
        assert!(text.contains("Sprint = none"));
        assert!(text.contains("A = Shift, Enter"));
        let parsed = parse(&text).expect("default ini should parse cleanly");
        assert_eq!(parsed, def);
    }

    #[test]
    fn legacy_bindings_backfill_native_actions_without_clobbering_custom_keys() {
        let legacy = "Sensitivity = 0.12\nMoveUp = W\nA = Enter\nSprint = Shift\nSprintMode = click\n";
        let parsed = parse(legacy).expect("legacy ini should parse");
        assert_eq!(parsed.keys["A"], vec!["Enter"]);
        assert_eq!(parsed.keys["Sprint"], vec!["Shift"]);
        assert_eq!(parsed.sprint_mode, "click");
        assert!(parsed.native_actions);
        assert!(parsed.keyboard_driving);
        assert_eq!(parsed.keys["Headlights"], vec!["H"]);
        assert_eq!(parsed.keys["Reload"], vec!["R"]);
        assert_eq!(parsed.aim_ads_scale, 1.0);
        assert_eq!(parsed.aim_mode, "hold");
        assert_eq!(parsed.crouch_mode, "hold");
        assert_eq!(parsed.keys["Focus"], vec!["CapsLock", "Mouse4"]);
    }

    #[test]
    fn normalizes_named_alpha_and_hex_keys() {
        assert_eq!(normalize_key("w").unwrap(), "W");
        assert_eq!(normalize_key("mouse1").unwrap(), "Mouse1");
        assert_eq!(normalize_key("wheelup").unwrap(), "WheelUp");
        assert_eq!(normalize_key("capslock").unwrap(), "CapsLock");
        assert_eq!(normalize_key("f8").unwrap(), "F8");
        assert_eq!(normalize_key("numpad4").unwrap(), "Num4");
        assert_eq!(normalize_key("0xa2").unwrap(), "0xA2");
        assert!(normalize_key("0x00").is_err());
        assert!(normalize_key("0xFF").is_err());
        assert!(normalize_key("NotAKey").is_err());
    }
}
