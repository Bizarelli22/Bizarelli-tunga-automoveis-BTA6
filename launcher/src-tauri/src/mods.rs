use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModEntry {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub description: String,
    pub enabled: bool,
    pub path: String,
    pub builtin: bool,
}

pub fn mods_dir(root: &Path) -> PathBuf {
    root.join("mods")
}

/// Lists built-in BTA6 enhancement modules (`ultrawide`, `shader-replace`) plus
/// any user-installed mods inside `<runtime_root>/mods/`.
pub fn list(root: &Path, ultrawide_enabled: bool, shader_replace: &Path) -> Vec<ModEntry> {
    let mut out = Vec::new();

    let uw_dir = root.join("ultrawide");
    out.push(ModEntry {
        id: "builtin:ultrawide".into(),
        name: "Ultrawide / 1:1 Native Resolution".into(),
        kind: "Built-in".into(),
        description: if uw_dir.is_dir() {
            "Exact 1:1 output for 1366x768, 21:9 and custom aspect ratios.".into()
        } else {
            "Built-in native aspect/resolution toggle (ultrawide/ folder optional).".into()
        },
        enabled: ultrawide_enabled,
        path: uw_dir.display().to_string(),
        builtin: true,
    });

    let sr_dir = if !shader_replace.as_os_str().is_empty() {
        shader_replace.to_path_buf()
    } else {
        root.join("shader-replace")
    };
    let sr_count = fs::read_dir(&sr_dir)
        .ok()
        .map(|it| it.flatten().count())
        .unwrap_or(0);
    out.push(ModEntry {
        id: "builtin:shader-replace".into(),
        name: format!("Shader Overrides ({sr_count} files)"),
        kind: "Shaders".into(),
        description: "Local shader-replace/ overrides loaded alongside bta6.exe.".into(),
        enabled: sr_dir.is_dir() && sr_count > 0,
        path: sr_dir.display().to_string(),
        builtin: true,
    });

    let dir = mods_dir(root);
    if let Ok(entries) = fs::read_dir(&dir) {
        let mut items: Vec<ModEntry> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let raw_name = entry.file_name().to_string_lossy().into_owned();
                if raw_name.starts_with('.') {
                    return None;
                }
                let (name, enabled) = if let Some(stripped) = raw_name.strip_suffix(".disabled") {
                    (stripped.to_owned(), false)
                } else {
                    (raw_name.clone(), true)
                };
                let kind = if path.is_dir() {
                    "Mod Pack".into()
                } else {
                    path.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_ascii_uppercase())
                        .unwrap_or_else(|| "File".into())
                };
                let desc = read_mod_description(&path)
                    .or_else(|| {
                        let stem = name.strip_suffix(".asi").or_else(|| name.strip_suffix(".dll"))?;
                        read_mod_description(&dir.join(stem))
                    })
                    .unwrap_or_else(|| format!("Custom mod in mods/{raw_name}"));
                Some(ModEntry {
                    id: format!("user:{raw_name}"),
                    name,
                    kind,
                    description: desc,
                    enabled,
                    path: path.display().to_string(),
                    builtin: false,
                })
            })
            .collect();
        items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out.extend(items);
    }

    out
}

fn read_mod_description(path: &Path) -> Option<String> {
    if !path.is_dir() {
        return None;
    }
    for candidate in ["mod.toml", "manifest.json", "README.txt", "README.md"] {
        let f = path.join(candidate);
        if let Ok(text) = fs::read_to_string(&f) {
            for line in text.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("description")
                    && let Some((_, val)) = rest.split_once('=')
                {
                    let clean = val.trim().trim_matches('"').trim_matches('\'');
                    if !clean.is_empty() {
                        return Some(clean.to_owned());
                    }
                }
            }
            if let Some(first) = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')) {
                return Some(first.chars().take(120).collect());
            }
        }
    }
    None
}

/// Safely toggles a user mod inside `<runtime_root>/mods/` by adding or
/// removing a `.disabled` suffix (never deletes user files).
pub fn toggle(root: &Path, id: &str) -> Result<bool> {
    let raw_name = id
        .strip_prefix("user:")
        .context("Built-in modules are toggled via Settings")?;
    ensure!(
        !raw_name.contains('/') && !raw_name.contains('\\') && !raw_name.contains(".."),
        "Invalid mod identifier"
    );
    let dir = mods_dir(root);
    let current = dir.join(raw_name);
    ensure!(current.exists(), "Mod entry not found: {}", current.display());
    let (target_name, new_enabled) = if let Some(stripped) = raw_name.strip_suffix(".disabled") {
        (stripped.to_owned(), true)
    } else {
        (format!("{raw_name}.disabled"), false)
    };
    let target = dir.join(&target_name);
    ensure!(
        !target.exists(),
        "Cannot toggle mod because {} already exists",
        target.display()
    );
    fs::rename(&current, &target)
        .with_context(|| format!("Renaming {} to {}", current.display(), target.display()))?;
    Ok(new_enabled)
}

pub fn ensure_mods_dir(root: &Path) -> Result<PathBuf> {
    let dir = mods_dir(root);
    fs::create_dir_all(&dir).with_context(|| format!("Creating {}", dir.display()))?;
    Ok(dir)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QolConfig {
    pub installed: bool,
    pub enabled: bool,
    pub show_notifications: bool,
    pub hold_threshold_ms: u32,
    pub double_tap_ms: u32,
    pub phone_auto_pilot: bool,
    pub auto_pilot_style: String,
    pub auto_pilot_speed_kmh: u32,
    pub auto_pilot_wander_fallback: bool,
    pub auto_pilot_key: String,
    pub auto_pilot_trigger: String,
    pub cruise_control: bool,
    pub cruise_key: String,
    pub door_lock_enabled: bool,
    pub door_lock_key: String,
    pub windows_enabled: bool,
    pub windows_key: String,
    pub keep_engine_on_exit: bool,
    pub exit_vehicle_key: String,
    pub indicators_enabled: bool,
    pub indicator_left_key: String,
    pub indicator_right_key: String,
    pub hazard_key: String,
    pub walk_toggle_enabled: bool,
    pub walk_key: String,
    pub protect_vehicle: bool,
}

impl Default for QolConfig {
    fn default() -> Self {
        Self {
            installed: false,
            enabled: true,
            show_notifications: true,
            hold_threshold_ms: 280,
            double_tap_ms: 280,
            phone_auto_pilot: true,
            auto_pilot_style: "normal".to_owned(),
            auto_pilot_speed_kmh: 90,
            auto_pilot_wander_fallback: true,
            auto_pilot_key: "B".to_owned(),
            auto_pilot_trigger: "tap".to_owned(),
            cruise_control: true,
            cruise_key: "K".to_owned(),
            door_lock_enabled: true,
            door_lock_key: "G".to_owned(),
            windows_enabled: true,
            windows_key: "N".to_owned(),
            keep_engine_on_exit: true,
            exit_vehicle_key: "F".to_owned(),
            indicators_enabled: true,
            indicator_left_key: "Comma".to_owned(),
            indicator_right_key: "Period".to_owned(),
            hazard_key: "Slash".to_owned(),
            walk_toggle_enabled: false,
            walk_key: "none".to_owned(),
            protect_vehicle: true,
        }
    }
}

fn qol_ini_path(root: &Path) -> PathBuf {
    mods_dir(root).join("BTA6_QoL").join("settings.ini")
}

fn parse_qol_bool(v: &str) -> bool {
    matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes")
}

pub fn load_qol_config(root: &Path) -> QolConfig {
    let dir = mods_dir(root);
    let installed = dir.join("BTA6_QoL.asi").is_file() || dir.join("BTA6_QoL.asi.disabled").is_file();
    let mut c = QolConfig { installed, ..QolConfig::default() };
    let Ok(text) = fs::read_to_string(qol_ini_path(root)) else {
        return c;
    };
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim().to_ascii_lowercase().as_str() {
            "enabled" => c.enabled = parse_qol_bool(v),
            "shownotifications" => c.show_notifications = parse_qol_bool(v),
            "holdthresholdms" => if let Ok(n) = v.parse::<u32>() { c.hold_threshold_ms = n.clamp(150, 700); },
            "doubletapms" => if let Ok(n) = v.parse::<u32>() { c.double_tap_ms = n.clamp(150, 600); },
            "phoneautopilot" => c.phone_auto_pilot = parse_qol_bool(v),
            "autopilotstyle" => c.auto_pilot_style = match v.to_ascii_lowercase().as_str() {
                "fast" => "fast",
                "cautious" => "cautious",
                _ => "normal",
            }.to_owned(),
            "autopilotspeedkmh" => if let Ok(n) = v.parse::<u32>() { c.auto_pilot_speed_kmh = n.clamp(25, 220); },
            "autopilotwanderfallback" => c.auto_pilot_wander_fallback = parse_qol_bool(v),
            "autopilotkey" => c.auto_pilot_key = v.to_owned(),
            "autopilottrigger" => c.auto_pilot_trigger = match v.to_ascii_lowercase().as_str() {
                "hold" => "hold",
                "double_tap" | "doubletap" | "2xtap" => "double_tap",
                _ => "tap",
            }.to_owned(),
            "cruisecontrol" => c.cruise_control = parse_qol_bool(v),
            "cruisekey" => c.cruise_key = v.to_owned(),
            "doorlockenabled" => c.door_lock_enabled = parse_qol_bool(v),
            "doorlockkey" => c.door_lock_key = v.to_owned(),
            "windowsenabled" => c.windows_enabled = parse_qol_bool(v),
            "windowskey" => c.windows_key = v.to_owned(),
            "keepengineonexit" => c.keep_engine_on_exit = parse_qol_bool(v),
            "exitvehiclekey" => c.exit_vehicle_key = v.to_owned(),
            "indicatorsenabled" => c.indicators_enabled = parse_qol_bool(v),
            "indicatorleftkey" => c.indicator_left_key = v.to_owned(),
            "indicatorrightkey" => c.indicator_right_key = v.to_owned(),
            "hazardkey" => c.hazard_key = v.to_owned(),
            "walktoggleenabled" => c.walk_toggle_enabled = parse_qol_bool(v),
            "walkkey" => c.walk_key = v.to_owned(),
            "protectvehicle" => c.protect_vehicle = parse_qol_bool(v),
            _ => {}
        }
    }
    c
}

pub fn save_qol_config(root: &Path, mut c: QolConfig) -> Result<QolConfig> {
    c.hold_threshold_ms = c.hold_threshold_ms.clamp(150, 700);
    c.double_tap_ms = c.double_tap_ms.clamp(150, 600);
    c.auto_pilot_speed_kmh = c.auto_pilot_speed_kmh.clamp(25, 220);
    let path = qol_ini_path(root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("Creating {}", parent.display()))?;
    }
    let text = format!(
        "# BTA6 Quality of Life Pack (hot-reloaded live every ~500 ms)\n\
         Enabled = {}\n\
         ShowNotifications = {}\n\
         HoldThresholdMs = {}\n\
         DoubleTapMs = {}\n\
         PhoneAutoPilot = {}\n\
         AutoPilotStyle = {}\n\
         AutoPilotSpeedKmh = {}\n\
         AutoPilotWanderFallback = {}\n\
         AutoPilotKey = {}\n\
         AutoPilotTrigger = {}\n\
         CruiseControl = {}\n\
         CruiseKey = {}\n\
         DoorLockEnabled = {}\n\
         DoorLockKey = {}\n\
         WindowsEnabled = {}\n\
         WindowsKey = {}\n\
         KeepEngineOnExit = {}\n\
         ExitVehicleKey = {}\n\
         IndicatorsEnabled = {}\n\
         IndicatorLeftKey = {}\n\
         IndicatorRightKey = {}\n\
         HazardKey = {}\n\
         WalkToggleEnabled = {}\n\
         WalkKey = {}\n\
         ProtectVehicle = {}\n",
        u8::from(c.enabled),
        u8::from(c.show_notifications),
        c.hold_threshold_ms,
        c.double_tap_ms,
        u8::from(c.phone_auto_pilot),
        c.auto_pilot_style,
        c.auto_pilot_speed_kmh,
        u8::from(c.auto_pilot_wander_fallback),
        c.auto_pilot_key,
        c.auto_pilot_trigger,
        u8::from(c.cruise_control),
        c.cruise_key,
        u8::from(c.door_lock_enabled),
        c.door_lock_key,
        u8::from(c.windows_enabled),
        c.windows_key,
        u8::from(c.keep_engine_on_exit),
        c.exit_vehicle_key,
        u8::from(c.indicators_enabled),
        c.indicator_left_key,
        c.indicator_right_key,
        c.hazard_key,
        u8::from(c.walk_toggle_enabled),
        c.walk_key,
        u8::from(c.protect_vehicle),
    );
    let tmp = path.with_extension("ini.new");
    fs::write(&tmp, text).with_context(|| format!("Writing {}", tmp.display()))?;
    fs::rename(&tmp, &path).with_context(|| format!("Replacing {}", path.display()))?;
    let dir = mods_dir(root);
    c.installed = dir.join("BTA6_QoL.asi").is_file() || dir.join("BTA6_QoL.asi.disabled").is_file();
    Ok(c)
}
