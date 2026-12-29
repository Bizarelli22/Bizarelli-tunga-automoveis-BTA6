use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[allow(dead_code)]
#[path = "../../../crates/larp-game/src/settings.rs"]
mod title;
#[allow(dead_code)]
#[path = "../../../crates/bta6-ui/src/visuals.rs"]
pub mod visuals;
pub use title::{Page, PresetId, SETTINGS};

pub type Values = BTreeMap<String, String>;
pub const DEFAULT: &str = "default";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpactInfo {
    cpu: &'static str,
    gpu: &'static str,
    vram: &'static str,
    ram: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetInfo {
    id: &'static str,
    label: &'static str,
    description: &'static str,
    values: Values,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Definition {
    key: &'static str,
    label: &'static str,
    description: &'static str,
    choices: Vec<&'static str>,
    default_detail: Option<&'static str>,
    advanced: bool,
    launch_only: bool,
    when: &'static str,
    impact: ImpactInfo,
}

pub fn definitions() -> Vec<Definition> {
    SETTINGS
        .iter()
        .filter(|def| !def.ini_only())
        .map(|def| {
            let imp = def.impact();
            Definition {
                key: def.key,
                label: def.label,
                description: def.about,
                choices: def.choices.iter().map(|choice| choice.text).collect(),
                default_detail: def.target.layer_default(),
                advanced: def.page == Page::Untested,
                launch_only: def.at_launch(),
                when: def.when.as_str(),
                impact: ImpactInfo {
                    cpu: imp.cpu.as_str(),
                    gpu: imp.gpu.as_str(),
                    vram: imp.vram.as_str(),
                    ram: imp.ram.as_str(),
                },
            }
        })
        .collect()
}

pub fn presets() -> Vec<PresetInfo> {
    PresetId::ALL
        .iter()
        .map(|&p| PresetInfo {
            id: p.id(),
            label: p.label(),
            description: p.description(),
            values: p
                .entries()
                .iter()
                .map(|&(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        })
        .collect()
}

/// Builds the change map for a canonical quality preset (`low`, `medium`,
/// `high`, `ultra`) or `"default"` (resets every preset-managed key to
/// `default` while keeping resolution, upscaler, and frame-rate intact).
pub fn preset_changes(preset_id: &str) -> Result<Values> {
    if preset_id.trim().eq_ignore_ascii_case(DEFAULT) {
        return Ok(PresetId::Low
            .entries()
            .iter()
            .map(|&(k, _)| (k.to_owned(), DEFAULT.to_owned()))
            .collect());
    }
    let preset = PresetId::parse(preset_id)
        .with_context(|| format!("Unknown quality preset `{preset_id}`"))?;
    Ok(preset
        .entries()
        .iter()
        .map(|&(k, v)| (k.to_owned(), v.to_owned()))
        .collect())
}

fn entry(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with([';', '#', '[']) {
        return None;
    }
    let (key, value) = line.split_once('=')?;
    Some((key.trim(), value.split([';', '#']).next()?.trim()))
}

fn parse_value(def: &title::Setting, value: &str) -> Option<&'static str> {
    if value.eq_ignore_ascii_case(DEFAULT) {
        return Some(DEFAULT);
    }
    def.choices
        .iter()
        .find(|choice| choice.text.eq_ignore_ascii_case(value))
        .or_else(|| {
            let number = value.parse::<f64>().ok()?;
            def.choices
                .iter()
                .find(|choice| (choice.value - number).abs() < 1e-4)
        })
        .map(|choice| choice.text)
}

fn parse(text: &str) -> Values {
    let mut values = Values::new();
    for (key, value) in text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(entry)
    {
        if let Some(def) = SETTINGS
            .iter()
            .find(|def| !def.at_launch() && !def.ini_only() && def.key == key)
            && let Some(value) = parse_value(def, value)
        {
            if value == DEFAULT {
                values.remove(key);
            } else {
                values.insert(key.into(), value.into());
            }
        }
    }
    values
}

pub fn read_optional(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error).with_context(|| format!("Reading {}", path.display())),
    }
}

pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .context("Destination has no parent directory")?;
    fs::create_dir_all(parent).with_context(|| format!("Creating {}", parent.display()))?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    file.persist(path)
        .with_context(|| format!("Replacing {}", path.display()))?;
    Ok(())
}

pub fn path(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join("7952987A").join("settings.ini")
}

/// Shared `visual_tuning.ini` path read/written by both `bta6.exe` (`F10 -> Visual & Sombras`)
/// and `BizasLauncher.exe` via the single `bta6-ui::visuals` SSoT module.
pub fn visual_tuning_path(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join("7952987A").join("visual_tuning.ini")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualTuningDto {
    pub mask_falloff: f32,
    pub stipple_damp: f32,
    pub fsr_reactive_scale: f32,
    pub fsr_shading_scale: f32,
    pub exposure_ev: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub shadow_lift: f32,
}

impl From<visuals::VisualTuning> for VisualTuningDto {
    fn from(v: visuals::VisualTuning) -> Self {
        let v = v.clamped();
        Self {
            mask_falloff: v.mask_falloff,
            stipple_damp: v.stipple_damp,
            fsr_reactive_scale: v.fsr_reactive_scale,
            fsr_shading_scale: v.fsr_shading_scale,
            exposure_ev: v.exposure_ev,
            contrast: v.contrast,
            saturation: v.saturation,
            shadow_lift: v.shadow_lift,
        }
    }
}

impl From<VisualTuningDto> for visuals::VisualTuning {
    fn from(d: VisualTuningDto) -> Self {
        Self {
            mask_falloff: d.mask_falloff,
            stipple_damp: d.stipple_damp,
            fsr_reactive_scale: d.fsr_reactive_scale,
            fsr_shading_scale: d.fsr_shading_scale,
            exposure_ev: d.exposure_ev,
            contrast: d.contrast,
            saturation: d.saturation,
            shadow_lift: d.shadow_lift,
            bypass_compare: false,
        }
        .clamped()
    }
}

pub fn load_visual_tuning(data_dir: &Path) -> Result<VisualTuningDto> {
    let text = read_optional(&visual_tuning_path(data_dir))?;
    Ok(VisualTuningDto::from(visuals::parse_ini(&text)))
}

pub fn save_visual_tuning(data_dir: &Path, dto: VisualTuningDto) -> Result<VisualTuningDto> {
    let clamped = visuals::VisualTuning::from(dto);
    let body = visuals::format_ini(&clamped);
    atomic_write(&visual_tuning_path(data_dir), body.as_bytes())?;
    Ok(VisualTuningDto::from(clamped))
}

pub fn reset_visual_tuning(data_dir: &Path) -> Result<VisualTuningDto> {
    save_visual_tuning(data_dir, VisualTuningDto::from(visuals::VisualTuning::default()))
}

pub fn load(data_dir: &Path) -> Result<Values> {
    Ok(parse(&read_optional(&path(data_dir))?))
}

fn comment_only(line: &str) -> Option<String> {
    let (_, value) = line.split_once('=')?;
    let i = value.find([';', '#'])?;
    let leading = &line[..line.len() - line.trim_start().len()];
    Some(format!("{leading}{}", &value[i..]))
}

fn rewrite(text: &str, changes: &Values) -> Result<String> {
    let defs: HashMap<_, _> = SETTINGS.iter().filter(|def| !def.ini_only()).map(|def| (def.key, def)).collect();
    for (key, value) in changes {
        let def = defs
            .get(key.as_str())
            .with_context(|| format!("Unknown setting {key}"))?;
        ensure!(!def.at_launch(), "{key} is a launch setting");
        ensure!(
            value == DEFAULT || def.choices.iter().any(|choice| choice.text == value),
            "Invalid value for {}",
            def.label
        );
    }

    let (bom, source) = text
        .strip_prefix('\u{feff}')
        .map_or(("", text), |source| ("\u{feff}", source));
    let newline = if source.contains("\r\n") || source.is_empty() {
        "\r\n"
    } else {
        "\n"
    };
    let lines: Vec<_> = source.lines().collect();
    let last: HashMap<_, _> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| entry(line).map(|(key, _)| (key, i)))
        .collect();
    let mut explicit_defaults = HashSet::new();
    for (key, value) in lines.iter().filter_map(|line| entry(line)) {
        if let Some(def) = defs.get(key)
            && let Some(value) = parse_value(def, value)
        {
            if value == DEFAULT {
                explicit_defaults.insert(key);
            } else {
                explicit_defaults.remove(key);
            }
        }
    }
    let mut written = HashSet::new();
    let mut out = Vec::with_capacity(lines.len() + changes.len());
    for (i, line) in lines.into_iter().enumerate() {
        let Some((key, value)) = entry(line) else {
            out.push(line.to_owned());
            continue;
        };
        let Some(def) = defs.get(key) else {
            out.push(line.to_owned());
            continue;
        };

        if let Some(new) = changes.get(key) {
            if new != DEFAULT && last.get(key) == Some(&i) {
                let (prefix, value) = line.split_once('=').unwrap();
                let after_indent = value.trim_start();
                let whitespace = &value[..value.len() - after_indent.len()];
                let suffix = after_indent.find([';', '#']).map_or("", |pos| {
                    let start = after_indent[..pos].trim_end().len();
                    &after_indent[start..]
                });
                let suffix = if suffix.starts_with([';', '#']) {
                    format!(" {suffix}")
                } else {
                    suffix.to_owned()
                };
                out.push(format!("{prefix}={whitespace}{new}{suffix}"));
                written.insert(key);
            } else if let Some(comment) = comment_only(line) {
                out.push(comment);
            }
        } else if def.at_launch()
            || explicit_defaults.contains(key)
            || value.eq_ignore_ascii_case(DEFAULT)
        {
            if let Some(comment) = comment_only(line) {
                out.push(comment);
            }
        } else {
            out.push(line.to_owned());
        }
    }

    for (page, section) in [(Page::Picture, "picture"), (Page::Untested, "untested")] {
        let additions: Vec<_> = SETTINGS
            .iter()
            .filter_map(|def| {
                let value = changes.get(def.key)?;
                (def.page == page && value != DEFAULT && !written.contains(def.key))
                    .then(|| format!("{} = {value}", def.key))
            })
            .collect();
        if additions.is_empty() {
            continue;
        }
        let header = format!("[{section}]");
        if let Some(start) = out
            .iter()
            .rposition(|line| line.trim().eq_ignore_ascii_case(&header))
        {
            let end = out[start + 1..]
                .iter()
                .position(|line| line.trim_start().starts_with('['))
                .map_or(out.len(), |next| start + 1 + next);
            let after = (start + 1..end)
                .rev()
                .find(|i| entry(&out[*i]).is_some())
                .unwrap_or(start);
            out.splice(after + 1..after + 1, additions);
        } else {
            if out.last().is_some_and(|line| !line.is_empty()) {
                out.push(String::new());
            }
            out.push(header);
            out.extend(additions);
        }
    }

    if out.is_empty() {
        return Ok(bom.to_owned());
    }
    Ok(format!("{bom}{}{newline}", out.join(newline)))
}

pub fn save(data_dir: &Path, changes: &Values) -> Result<Values> {
    let path = path(data_dir);
    let before = read_optional(&path)?;
    let after = rewrite(&before, changes)?;
    if before != after || !path.exists() {
        atomic_write(&path, after.as_bytes())?;
    }
    Ok(parse(&after))
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherSyncPayload {
    pub resolution: Option<String>,
    pub restart_required: bool,
    pub restart_keys: Vec<String>,
}

/// Consumes `7952987A/launcher-sync.json` written by the in-game F10 menu on
/// Apply, returning its payload and removing the sidecar atomically.
pub fn consume_launcher_sync(data_dir: &Path) -> Result<Option<LauncherSyncPayload>> {
    let sync_path = data_dir.join("7952987A").join("launcher-sync.json");
    let text = match fs::read_to_string(&sync_path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("Reading {}", sync_path.display())),
    };
    let parsed: LauncherSyncPayload = serde_json::from_str(&text)
        .with_context(|| format!("Parsing {}", sync_path.display()))?;
    let _ = fs::remove_file(&sync_path);
    Ok(Some(parsed))
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsAuditReport {
    pub duplicate_keys: Vec<String>,
    pub risky_issues: Vec<String>,
    pub fixable: bool,
}

/// Read-only audit of `settings.ini` against duplicate keys and known crash/bleed
/// traps for the active console profile and resolution (delegated to the shared
/// sovereign `bta6-calibration` Single Source of Truth).
pub fn audit_settings_ini(
    data_dir: &Path,
    console: &str,
    resolution: &str,
) -> Result<SettingsAuditReport> {
    let text = read_optional(&path(data_dir))?;
    let mut seen = HashSet::new();
    let mut duplicate_keys = Vec::new();
    for (key, _) in text.trim_start_matches('\u{feff}').lines().filter_map(entry) {
        let low = key.to_ascii_lowercase();
        if !seen.insert(low.clone()) && !duplicate_keys.contains(&low) {
            duplicate_keys.push(low);
        }
    }
    let vals = parse(&text);
    let outcome = bta6_calibration::audit::evaluate_settings(&vals, console, resolution);
    let fixable = !duplicate_keys.is_empty() || !outcome.risky_issues.is_empty();
    Ok(SettingsAuditReport {
        duplicate_keys,
        risky_issues: outcome.risky_issues,
        fixable,
    })
}

/// Backs up `settings.ini` to `settings.ini.bak`, deduplicates all keys, and caps
/// known crash/double-bias overrides safely in one atomic write.
pub fn sanitize_settings_ini(
    data_dir: &Path,
    console: &str,
    resolution: &str,
) -> Result<Values> {
    let ini = path(data_dir);
    let before = read_optional(&ini)?;
    if !before.is_empty() {
        atomic_write(&ini.with_extension("ini.bak"), before.as_bytes())?;
    }
    let vals = parse(&before);
    let mut fixes = bta6_calibration::audit::evaluate_settings(&vals, console, resolution)
        .recommended_fixes;
    // Rewriting deduplicates every key present in `fixes` plus all duplicate lines
    // via a canonical pass over parsed keys.
    for (k, v) in &vals {
        fixes.entry(k.clone()).or_insert_with(|| v.clone());
    }
    save(data_dir, &fixes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_and_sanitize_remove_duplicates_and_crash_traps_and_consume_sync() {
        let temp = tempfile::tempdir().unwrap();
        let ini = path(temp.path());
        fs::create_dir_all(ini.parent().unwrap()).unwrap();
        fs::write(
            &ini,
            "[picture]\nframe_rate = 30\nframe_rate = 60\n[untested]\nrt_local_shadows = ultra\nlocal_shadow_quality = ultra\nshadow_alpha_shadow_quality = ultra\nbvh_quality = medium\nmanual_mip_bias = -0.5\n",
        )
        .unwrap();

        let report = audit_settings_ini(temp.path(), "series-s", "3840x2160").unwrap();
        assert_eq!(report.duplicate_keys, vec!["frame_rate".to_owned()]);
        assert!(report.risky_issues.len() >= 6, "{:?}", report.risky_issues);
        assert!(report.fixable);

        let cleaned = sanitize_settings_ini(temp.path(), "series-s", "3840x2160").unwrap();
        assert_eq!(cleaned.get("rt_local_shadows").map(String::as_str), Some("medium"));
        assert_eq!(cleaned.get("local_shadow_quality").map(String::as_str), Some("high"));
        assert_eq!(cleaned.get("shadow_alpha_shadow_quality").map(String::as_str), Some("high"));
        assert_eq!(cleaned.get("bvh_quality").map(String::as_str), Some("low"));
        assert!(!cleaned.contains_key("manual_mip_bias"));
        assert!(ini.with_extension("ini.bak").is_file());
        let after = audit_settings_ini(temp.path(), "series-x", "3840x2160").unwrap();
        assert!(after.duplicate_keys.is_empty());
        assert!(after.risky_issues.is_empty());

        // launcher-sync.json roundtrip & atomic consume.
        let sync_file = temp.path().join("7952987A").join("launcher-sync.json");
        fs::write(
            &sync_file,
            r#"{"resolution":"2560x1440","restartRequired":true,"restartKeys":["resolution","vignette"]}"#,
        )
        .unwrap();
        let payload = consume_launcher_sync(temp.path()).unwrap().unwrap();
        assert_eq!(payload.resolution.as_deref(), Some("2560x1440"));
        assert!(payload.restart_required);
        assert_eq!(payload.restart_keys.len(), 2);
        assert!(!sync_file.exists());
    }

    #[test]
    fn noops_are_excluded_from_launcher_definitions_and_presets_round_trip() {
        let defs = definitions();
        for key in ["desired_fps", "graphics_quality_preset", "texture_quality", "sharpen_intensity"] {
            assert!(defs.iter().all(|d| d.key != key), "NO-OP {key} leaked to launcher");
        }
        // Legacy ini with NO-OP entries stays preserved on unrelated edits.
        let legacy = "[untested]\ndesired_fps = 60\ntexture_quality = high\n";
        let edited = rewrite(legacy, &Values::from([("motion_blur".into(), "off".into())])).unwrap();
        assert!(edited.contains("desired_fps = 60"));
        assert!(edited.contains("texture_quality = high"));

        // Every canonical preset saves and reloads cleanly via settings::save.
        let temp = tempfile::tempdir().unwrap();
        let all_presets = presets();
        assert_eq!(all_presets.len(), 4);
        for id in ["low", "medium", "high", "ultra"] {
            let changes = preset_changes(id).unwrap();
            let saved = save(temp.path(), &changes).unwrap();
            for (k, v) in &changes {
                assert_eq!(saved.get(k), Some(v), "preset {id} mismatch on {k}");
            }
        }
        let reset = save(temp.path(), &preset_changes("default").unwrap()).unwrap();
        assert!(reset.is_empty(), "default preset must clear all preset-managed overrides");
    }

    #[test]
    fn ini_only_warp_is_preserved_but_unavailable_to_the_launcher() {
        let text = "[picture]\nframe_warp = on ; local experiment\n";
        assert!(definitions().iter().all(|d| d.key != "frame_warp"));
        assert!(!parse(text).contains_key("frame_warp"));
        let changes = Values::from([("reflex".into(), "on".into())]);
        assert!(rewrite(text, &changes).unwrap().contains("frame_warp = on ; local experiment"));
        assert!(rewrite(text, &Values::from([("frame_warp".into(), "on".into())])).is_err());
    }

    #[test]
    fn upscaler_mode_native_loads_by_text_and_number() {
        for line in ["upscaler_mode = native\r\n", "upscaler_mode = 1.0\r\n"] {
            let temp = tempfile::tempdir().unwrap();
            let text = format!("[picture]\r\n{line}");
            atomic_write(&path(temp.path()), text.as_bytes()).unwrap();
            assert_eq!(load(temp.path()).unwrap()["upscaler_mode"], "native", "{line}");
        }
    }

    #[test]
    fn round_trip_preserves_comments_sections_and_f10_edits() {
        let temp = tempfile::tempdir().unwrap();
        let original = concat!(
            "\u{feff}; header\r\n[picture]\r\n",
            "frame_rate = 40 ; cap\r\n",
            "frame_rate = 60 # active\r\n",
            "resolution = 1280x720 ; launch only\r\n",
            "taa = default ; existing note\r\n",
            "upscaler_mode = 0.5\r\n",
            "newer_key = setting\r\n",
            "[untested]\r\n",
            "water_quality = high\r\n",
        );
        atomic_write(&path(temp.path()), original.as_bytes()).unwrap();
        assert_eq!(load(temp.path()).unwrap()["upscaler_mode"], "performance");
        let edits = Values::from([
            ("frame_rate".into(), "30".into()),
            ("motion_blur".into(), "off".into()),
            ("vehicle_hd_count".into(), "4".into()),
        ]);
        let loaded = save(temp.path(), &edits).unwrap();
        let updated = fs::read_to_string(path(temp.path())).unwrap();
        assert!(updated.starts_with("\u{feff}; header\r\n[picture]"));
        for comment in ["; cap", "# active", "; launch only", "; existing note"] {
            assert!(updated.contains(comment));
        }
        assert!(updated.contains("newer_key = setting"));
        assert_eq!(loaded["water_quality"], "high");
        assert_eq!(loaded["frame_rate"], "30");
        assert_eq!(loaded, load(temp.path()).unwrap());
        assert!(!updated.contains("resolution ="));
        assert!(!updated.contains(" = default"));
        assert_eq!(rewrite(&updated, &edits).unwrap(), updated);
    }

    #[test]
    fn removing_a_default_override_does_not_reactivate_a_duplicate() {
        let text = "taa = 1\ntaa = default\n";
        let cleaned = rewrite(text, &Values::new()).unwrap();
        assert!(parse(&cleaned).is_empty());
    }

    #[test]
    fn screen_effect_toggles_round_trip_through_settings_ini() {
        let temp = tempfile::tempdir().unwrap();
        let edits = Values::from([
            ("depth_of_field".into(), "off".into()),
            ("vignette".into(), "off".into()),
            ("aim_vignette".into(), "off".into()),
            ("dark_edges".into(), "off".into()),
            ("heat_haze".into(), "off".into()),
        ]);
        let loaded = save(temp.path(), &edits).unwrap();
        for key in ["depth_of_field", "vignette", "aim_vignette", "dark_edges", "heat_haze"] {
            assert_eq!(loaded.get(key).map(String::as_str), Some("off"), "{key}");
        }
        assert!(rewrite("", &Values::from([("resolution".into(), "1920x1080".into())])).is_err());
    }

    #[test]
    fn visual_tuning_round_trips_and_clamps_via_bta6_ui_ssot() {
        let temp = tempfile::tempdir().unwrap();
        let def = load_visual_tuning(temp.path()).unwrap();
        assert!((def.mask_falloff - 2.85).abs() < 1e-4);
        assert!((def.fsr_reactive_scale - 0.55).abs() < 1e-4);
        assert!((def.fsr_shading_scale - 1.00).abs() < 1e-4);

        let saved = save_visual_tuning(
            temp.path(),
            VisualTuningDto {
                mask_falloff: 9.0, // clamped to 4.0
                stipple_damp: 0.72,
                fsr_reactive_scale: 0.28,
                fsr_shading_scale: 0.50,
                exposure_ev: -0.15,
                contrast: 1.05,
                saturation: 1.10,
                shadow_lift: 0.04,
            },
        )
        .unwrap();
        assert!((saved.mask_falloff - 4.0).abs() < 1e-4);
        assert!(visual_tuning_path(temp.path()).is_file());
        let reloaded = load_visual_tuning(temp.path()).unwrap();
        assert_eq!(reloaded, saved);

        let reset = reset_visual_tuning(temp.path()).unwrap();
        assert_eq!(reset, def);
    }
}
