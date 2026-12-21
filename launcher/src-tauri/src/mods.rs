use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::Serialize;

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
