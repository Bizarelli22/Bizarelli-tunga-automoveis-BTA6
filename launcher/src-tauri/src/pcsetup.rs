//! PC Setup: checks of the PC that the usual crashes and slowdowns come from
//! (pagefile, NVIDIA shader heap profile, GPU choice, hardware scheduling,
//! driver, game files, remappers and overlays, RAM and disk), each with its
//! fix where one can be applied from here, and the import of saves from a
//! upstream install.
//!
//! The graphics preset by VRAM is decided here ([`recommended_preset`]) but
//! applied by the frontend, which owns the launcher config and settings.ini.

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::{config::Config, process::command};

include!(concat!(env!("OUT_DIR"), "/shipped_shaders.rs"));

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Ok,
    Warn,
    Bad,
    Info,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: &'static str,
    pub title: &'static str,
    pub status: Status,
    pub detail: String,
    /// Label of the button that fixes it, when it can be fixed from here.
    pub fix: Option<&'static str>,
    /// The fix asks for administrator rights (one UAC prompt).
    pub admin: bool,
    /// The fix takes effect after a restart of Windows.
    pub reboot: bool,
}

impl Check {
    fn new(id: &'static str, title: &'static str, status: Status, detail: impl Into<String>) -> Self {
        Self { id, title, status, detail: detail.into(), fix: None, admin: false, reboot: false }
    }
    fn fix(mut self, label: &'static str, admin: bool, reboot: bool) -> Self {
        if self.status != Status::Ok {
            self.fix = Some(label);
            self.admin = admin;
            self.reboot = reboot;
        }
        self
    }
}

/// Recommended console profile and texture detail for a card with
/// `vram_gb` GB: Series S up to 10 GB, textures two levels down up to 6 GB,
/// Series X from 11 GB (its draw distance, shadows and GI; as ReVIve picks it)
/// (suggested, never forced: the Setup tab applies it on request).
pub fn recommended_preset(vram_gb: f64) -> Option<(&'static str, &'static str)> {
    if vram_gb <= 0.0 {
        None
    } else if vram_gb < 7.0 {
        Some(("series-s", "2 levels down"))
    } else if vram_gb < 11.0 {
        Some(("series-s", "default"))
    } else {
        Some(("series-x", "default"))
    }
}

// ---------------------------------------------------------------------------
// Small Windows readers, through the tools every Windows has (reg, tasklist).
// ---------------------------------------------------------------------------

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = command(program).args(args).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The data of value `name` under `key` as `reg query` prints it.
fn reg_value(key: &str, name: &str) -> Option<String> {
    let text = run("reg.exe", &["query", key, "/v", name])?;
    parse_reg_value(&text, name)
}

fn parse_reg_value(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.trim();
        let rest = line.strip_prefix(name)?;
        let rest = rest.trim_start();
        let (_kind, data) = rest.split_once(char::is_whitespace)?;
        Some(data.trim().to_owned())
    })
}

fn dword(data: &str) -> Option<u32> {
    u32::from_str_radix(data.trim().trim_start_matches("0x"), 16).ok()
}

/// Lower-case image names of the running processes.
fn processes() -> Vec<String> {
    run("tasklist.exe", &["/FO", "CSV", "/NH"])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().strip_prefix('"')?.split('"').next().map(str::to_ascii_lowercase))
        .collect()
}

/// Runs `script` in an elevated PowerShell (one UAC prompt) and waits for it.
fn elevated_powershell(script: &str) -> Result<()> {
    let inner = script.replace('\'', "''");
    let outer = format!(
        "$p = Start-Process powershell.exe -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ArgumentList '-NoProfile','-NonInteractive','-Command','{inner}'; exit $p.ExitCode"
    );
    let status = command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &outer])
        .status()
        .context("Starting PowerShell")?;
    if !status.success() {
        bail!("The change was not made (administrator approval canceled or failed).");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Hardware facts
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct Facts {
    gpu: String,
    vendor: u32,
    vram_gb: f64,
    /// NVIDIA's driver version (e.g. 572.16), from the user-mode driver version.
    nvidia_driver: Option<(u32, u32)>,
    /// Hardware (non-software) adapters.
    adapters: usize,
    ram_gb: f64,
    /// Current OS DXGI local VRAM budget (GB) on the primary adapter.
    vram_budget_gb: f64,
}

#[cfg(windows)]
fn facts() -> Facts {
    use windows::Win32::{
        Graphics::Dxgi::{
            CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
            DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter1, IDXGIAdapter3,
            IDXGIDevice, IDXGIFactory1, IDXGIFactory6,
        },
        System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    };
    use windows::core::Interface;
    let mut facts = Facts::default();
    // SAFETY: plain DXGI queries; the descriptors are filled by DXGI.
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut adapters: Vec<IDXGIAdapter1> = Vec::new();
            if let Ok(f6) = factory.cast::<IDXGIFactory6>() {
                let mut i = 0;
                while let Ok(a) = f6.EnumAdapterByGpuPreference::<IDXGIAdapter1>(i, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE) {
                    adapters.push(a);
                    i += 1;
                }
            } else {
                let mut i = 0;
                while let Ok(a) = factory.EnumAdapters1(i) {
                    adapters.push(a);
                    i += 1;
                }
            }
            let hardware: Vec<_> = adapters
                .into_iter()
                .filter_map(|a| a.GetDesc1().ok().map(|d| (a, d)))
                .filter(|(_, d)| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
                // Real GPUs only: virtual display adapters (Parsec, remote
                // desktop) have no video memory and are no choice for a game.
                .filter(|(_, d)| d.DedicatedVideoMemory > 0 || matches!(d.VendorId, 0x10de | 0x1002 | 0x8086))
                .collect();
            facts.adapters = hardware.len();
            if let Some((adapter, desc)) = hardware.first() {
                facts.gpu = String::from_utf16_lossy(&desc.Description).trim_end_matches('\0').to_owned();
                facts.vendor = desc.VendorId;
                facts.vram_gb = desc.DedicatedVideoMemory as f64 / (1u64 << 30) as f64;
                if let Ok(a3) = adapter.cast::<IDXGIAdapter3>() {
                    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                    if a3.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info).is_ok() {
                        facts.vram_budget_gb = info.Budget as f64 / (1u64 << 30) as f64;
                    }
                }
                if desc.VendorId == 0x10de {
                    if let Ok(umd) = adapter.CheckInterfaceSupport(&IDXGIDevice::IID) {
                        facts.nvidia_driver = Some(nvidia_version(umd as u64));
                    }
                }
            }
        }
        let mut memory = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut memory).is_ok() {
            facts.ram_gb = memory.ullTotalPhys as f64 / (1u64 << 30) as f64;
        }
    }
    facts
}

#[cfg(not(windows))]
fn facts() -> Facts {
    Facts::default()
}

/// NVIDIA's version from the user-mode driver version `a.b.c.d` (e.g.
/// 32.0.15.7216 → 572.16): the last digit of `c` and the four of `d`.
fn nvidia_version(umd: u64) -> (u32, u32) {
    let c = ((umd >> 16) & 0xffff) as u32;
    let d = (umd & 0xffff) as u32;
    let joined = (c % 10) * 10000 + d;
    (joined / 100, joined % 100)
}

/// The oldest NVIDIA driver the Setup tab is happy with.
const MIN_NVIDIA_DRIVER: (u32, u32) = (572, 16);

// ---------------------------------------------------------------------------
// Checks
// ---------------------------------------------------------------------------

const MEMORY_KEY: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
const GRAPHICS_KEY: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
const GPU_PREFS_KEY: &str = r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences";

/// How the pagefile is set, from the `PagingFiles` value.
#[derive(Debug, PartialEq)]
enum Pagefile {
    None,
    /// System managed (on some drive, or on all of them).
    Managed,
    /// Fixed sizes: the largest maximum in MB.
    Custom(u64),
}

fn parse_pagefile(data: &str) -> Pagefile {
    let entries: Vec<&str> = data.split("\\0").map(str::trim).filter(|e| !e.is_empty()).collect();
    if entries.is_empty() {
        return Pagefile::None;
    }
    let mut largest = 0;
    for entry in entries {
        let parts: Vec<&str> = entry.split_whitespace().collect();
        let sizes: Vec<u64> = parts.iter().skip(1).filter_map(|p| p.parse().ok()).collect();
        if entry.starts_with('?') || sizes.is_empty() || sizes.iter().all(|&s| s == 0) {
            return Pagefile::Managed;
        }
        largest = largest.max(*sizes.last().unwrap_or(&0));
    }
    Pagefile::Custom(largest)
}

fn extract_drive(entry: &str) -> Option<String> {
    let trimmed = entry.trim().trim_start_matches(r"\??\");
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some(format!("{}:", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

/// Drives that have a system-managed pagefile according to `PagingFiles` (and
/// `ExistingPageFiles` when `PagingFiles` uses `?:\pagefile.sys`), falling back
/// to `sys_drive` when no explicit drive letter is present (#236).
fn managed_pagefile_drives(paging_files: &str, existing: Option<&str>, sys_drive: &str) -> Vec<String> {
    let mut drives = Vec::new();
    let mut saw_auto = false;
    for entry in paging_files.split("\\0").map(str::trim).filter(|e| !e.is_empty()) {
        let parts: Vec<&str> = entry.split_whitespace().collect();
        let sizes: Vec<u64> = parts.iter().skip(1).filter_map(|p| p.parse().ok()).collect();
        let is_managed = entry.starts_with('?') || sizes.is_empty() || sizes.iter().all(|&s| s == 0);
        if !is_managed {
            continue;
        }
        if entry.starts_with('?') {
            saw_auto = true;
        } else if let Some(d) = extract_drive(entry)
            && !drives.contains(&d)
        {
            drives.push(d);
        }
    }
    if saw_auto
        && let Some(existing) = existing
    {
        for entry in existing.split("\\0").map(str::trim).filter(|e| !e.is_empty()) {
            if let Some(d) = extract_drive(entry)
                && !drives.contains(&d)
            {
                drives.push(d);
            }
        }
    }
    if drives.is_empty() {
        drives.push(extract_drive(sys_drive).unwrap_or_else(|| "C:".to_owned()));
    }
    drives
}

fn check_pagefile(facts: &Facts) -> Check {
    let title = "Windows pagefile";
    let raw = reg_value(MEMORY_KEY, "PagingFiles");
    let state = raw.as_deref().map(parse_pagefile);
    let ram_mb = (facts.ram_gb.max(0.0) * 1024.0) as u64;
    let min_commit_mb: u64 = 36 * 1024;
    let wanted_mb = min_commit_mb.saturating_sub(ram_mb).max(16 * 1024);
    let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    match state {
        Some(Pagefile::Managed) => {
            let existing = reg_value(MEMORY_KEY, "ExistingPageFiles");
            let drives = managed_pagefile_drives(raw.as_deref().unwrap_or(""), existing.as_deref(), &sys_drive);
            let best = drives
                .iter()
                .filter_map(|d| free_gb(Path::new(&format!("{d}\\"))).map(|free| (d.as_str(), free)))
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((drive, free)) = best
                && free < 20.0
            {
                Check::new(
                    "pagefile",
                    title,
                    Status::Warn,
                    format!(
                        "System managed, but only {free:.1} GB free on {drive} — Windows needs ~20 GB free to grow the pagefile or the game can crash with os error 1455."
                    ),
                )
            } else {
                Check::new("pagefile", title, Status::Ok, "System managed: Windows grows it when the game needs more memory.")
            }
        }
        Some(Pagefile::Custom(mb)) if mb >= wanted_mb => {
            Check::new("pagefile", title, Status::Ok, format!("Custom, up to {} GB.", mb / 1024))
        }
        Some(Pagefile::Custom(mb)) => Check::new(
            "pagefile",
            title,
            Status::Bad,
            format!(
                "Custom and small (up to {} GB; commit limit ~{} GB). The game and shader compiler can crash with os error 1455 / 0xC0000409 when commit runs out.",
                mb / 1024,
                (ram_mb + mb) / 1024
            ),
        )
        .fix("Set to System Managed", true, true),
        Some(Pagefile::None) => Check::new("pagefile", title, Status::Bad, "Turned off. The game needs one: crashes with os error 1455 are likely.")
            .fix("Set to System Managed", true, true),
        None => Check::new("pagefile", title, Status::Info, "Could not be read."),
    }
}

/// Detects GPUs that lack hardware DirectX 12 Mesh Shaders / DXR 1.1
/// (e.g. AMD GCN / Polaris RX 400-500 / Vega / RDNA 1 RX 5000, NVIDIA Maxwell/Pascal GTX 900/1000).
pub fn is_legacy_non_mesh_gpu(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    // Modern cards that definitely have Mesh Shaders (keep false even if substrings appear)
    if lower.contains("rtx")
        || lower.contains("rx 6")
        || lower.contains("rx 7")
        || lower.contains("rx 8")
        || lower.contains("rx 9")
        || lower.contains("arc a")
        || lower.contains("arc b")
        || lower.contains("gtx 16")
    {
        return false;
    }
    const LEGACY_TOKENS: &[&str] = &[
        "rx 460", "rx 470", "rx 480", "rx 550", "rx 560", "rx 570", "rx 580", "rx 590",
        "rx 5300", "rx 5500", "rx 5600", "rx 5700",
        "radeon vii", "vega ", "rx vega", "r9 ", "r7 ", "hd 7", "hd 8",
        "gtx 10", "gtx 9", "gtx 7", "gt 10", "gt 7", "mx1", "mx2", "mx3", "mx4", "mx5",
    ];
    LEGACY_TOKENS.iter().any(|tok| lower.contains(tok))
}

fn check_gpu(facts: &Facts) -> Check {
    let title = "Graphics card";
    if facts.gpu.is_empty() {
        return Check::new("gpu", title, Status::Info, "Could not be read.");
    }
    let vram = format!("{} · {:.0} GB VRAM", facts.gpu, facts.vram_gb);
    if is_legacy_non_mesh_gpu(&facts.gpu) {
        return Check::new(
            "gpu",
            title,
            Status::Bad,
            format!(
                "{vram}. Esta GPU não possui Mesh Shaders DX12 nem Ray Tracing (DXR 1.1) por hardware — exigidos pelo port nativo (mínimo: RX 6000 / RTX 2000 / Intel Arc). A emulação de Mesh Shaders via Compute Shader está planejada como modo experimental em uma futura atualização."
            ),
        );
    }
    match facts.vendor {
        0x1002 => Check::new("gpu", title, Status::Ok, format!("{vram}. AMD Radeon supported natively by BTA6 (RDNA 2/3/4).")),
        0x10de => Check::new("gpu", title, Status::Ok, format!("{vram}. NVIDIA RTX supported natively by BTA6 (DLSS + DXR).")),
        _ => Check::new("gpu", title, Status::Info, format!("{vram}. DirectX 12 SM 6.6 + DXR GPU detected.")),
    }
}

fn check_driver(facts: &Facts) -> Option<Check> {
    let (major, minor) = facts.nvidia_driver?;
    let title = "NVIDIA driver";
    let detail = format!("Version {major}.{minor:02}.");
    Some(if (major, minor) >= MIN_NVIDIA_DRIVER {
        Check::new("driver", title, Status::Ok, detail)
    } else {
        Check::new(
            "driver",
            title,
            Status::Warn,
            format!("{detail} Older than {}.{:02}: update for DLSS 4 / Frame Generation and fewer driver resets.", MIN_NVIDIA_DRIVER.0, MIN_NVIDIA_DRIVER.1),
        )
        .fix("Get the latest driver", false, false)
    })
}

fn check_preset(facts: &Facts, console: &str, texture: &str) -> Option<Check> {
    let (want_console, want_texture) = recommended_preset(facts.vram_gb)?;
    let title = "Settings for your VRAM";
    let ok = console == want_console && (want_texture == "default" || texture == want_texture);
    let wanted = if want_console == "series-x" {
        "Series X (its draw distance, shadows and lighting; the clearest picture)".to_owned()
    } else if want_texture == "default" {
        "Series S".to_owned()
    } else {
        "Series S and Texture Detail −2 levels (fixes textures staying black or blurry on 6 GB cards)".to_owned()
    };
    Some(if ok {
        Check::new("preset", title, Status::Ok, format!("Matches the recommendation for {:.0} GB: {wanted}.", facts.vram_gb))
    } else {
        Check::new("preset", title, Status::Warn, format!("Recommended for {:.0} GB: {wanted}.", facts.vram_gb))
            .fix("Apply recommended", false, false)
    })
}

fn check_nvprofile(facts: &Facts, exe: &Path, root: &Path) -> Option<Check> {
    if facts.vendor != 0x10de || !exe.is_file() {
        return None;
    }
    let title = "NVIDIA shader cache profile";
    let code = command(exe).current_dir(root).arg("nvprofile").status().ok()?.code();
    Some(match code {
        Some(0) => Check::new("nvprofile", title, Status::Ok, "The driver's shader heap is raised for bta6.exe (fewer 0x887A0005 device resets)."),
        Some(2) => Check::new("nvprofile", title, Status::Warn, "The driver's shader heap is at its default 512 MB: 8 GB cards can hit 0x887A0005 device resets.")
            .fix("Apply NVIDIA profile", true, false),
        _ => Check::new("nvprofile", title, Status::Info, "Could not be checked."),
    })
}

fn gpu_pref_value(exe: &Path) -> Option<String> {
    reg_value(GPU_PREFS_KEY, &exe.to_string_lossy())
}

fn check_gpu_preference(facts: &Facts, exe: &Path) -> Option<Check> {
    if facts.adapters < 2 || !exe.is_file() {
        return None;
    }
    let title = "GPU used by bta6.exe";
    Some(if gpu_pref_value(exe).is_some_and(|v| v.contains("GpuPreference=2")) {
        Check::new("gpupref", title, Status::Ok, "Set to High performance.")
    } else {
        Check::new(
            "gpupref",
            title,
            Status::Warn,
            "This PC has more than one GPU. Windows may run the game on the integrated one (very slow, or 0xC0000409 crashes).",
        )
        .fix("Use High performance GPU", false, false)
    })
}

fn check_hags(facts: &Facts) -> Option<Check> {
    if facts.vendor != 0x10de {
        return None;
    }
    let title = "Hardware-accelerated GPU scheduling";
    let mode = reg_value(GRAPHICS_KEY, "HwSchMode").and_then(|d| dword(&d));
    Some(match mode {
        Some(2) => Check::new("hags", title, Status::Ok, "On (needed for DLSS Frame Generation)."),
        _ => Check::new("hags", title, Status::Warn, "Off: DLSS Frame Generation cannot run without it.").fix("Turn on", true, true),
    })
}

/// Files of the game dump whose absence the title asserts on.
const GAME_FILES: &[(&str, &str)] = &[
    ("appdata0.rpf", "appdata0.rpf next to game_scarlett_master.exe"),
    (r"data\ttdb\graphics\ttdb_graphics.ttpf", r"data\ttdb\graphics\ttdb_graphics.ttpf"),
];

fn check_game_files(game_dir: &Path) -> Check {
    let title = "Game files";
    if game_dir.as_os_str().is_empty() {
        return Check::new("gamefiles", title, Status::Info, "Choose the game folder in Settings → Game & Paths first.");
    }
    let missing: Vec<&str> = GAME_FILES.iter().filter(|(p, _)| !game_dir.join(p).is_file()).map(|(_, l)| *l).collect();
    if missing.is_empty() {
        Check::new("gamefiles", title, Status::Ok, "The files the game checks at start are there.")
    } else {
        Check::new("gamefiles", title, Status::Bad, format!("Missing: {}. Re-copy your game dump.", missing.join(", ")))
    }
}

/// Summary of files inside `shader-replace/` compared against VODKA's own shipped list.
#[derive(Debug, Default)]
pub struct ShaderPackAudit {
    pub vodka_files: usize,
    pub foreign_files: Vec<PathBuf>,
    pub foreign_dxil: usize,
    pub has_victory_marker: bool,
    pub is_source_tree: bool,
}

/// Resolves the active `shader-replace` directory the same way `process.rs` does.
pub fn resolve_shader_replace_dir(config: &Config, root: &Path) -> Option<PathBuf> {
    if !config.paths.shader_replace.as_os_str().is_empty() {
        return config.paths.shader_replace.is_dir().then(|| config.paths.shader_replace.clone());
    }
    let dir = root.join("shader-replace");
    dir.is_dir().then_some(dir)
}

/// Audits `dir` for foreign shader-pack files (e.g. Victory/ReVictory or upstream packs
/// mixed into VODKA's `shader-replace/`).
pub fn audit_shader_replace(dir: &Path) -> ShaderPackAudit {
    let mut audit = ShaderPackAudit::default();
    let Ok(entries) = fs::read_dir(dir) else {
        return audit;
    };
    let files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    // Dev checkouts pointing directly at `shaders/replace` contain `.hlsl` sources.
    if files.iter().any(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("hlsl"))) {
        audit.is_source_tree = true;
        audit.vodka_files = files.len();
        return audit;
    }
    if SHIPPED_SHADERS.is_empty() {
        // Clean-room BTA6 builds ship a curated local shader-replace/ without an upstream
        // hash list; only flag the legacy Victory marker if present.
        for path in &files {
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(".shader-pack-version"))
            {
                audit.has_victory_marker = true;
                audit.foreign_files.push(path.clone());
            } else {
                audit.vodka_files += 1;
            }
        }
        return audit;
    }
    for path in files {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if SHIPPED_SHADERS.binary_search(&lower.as_str()).is_ok() {
            audit.vodka_files += 1;
        } else {
            if lower == ".shader-pack-version" {
                audit.has_victory_marker = true;
            }
            if lower.ends_with(".dxil") {
                audit.foreign_dxil += 1;
            }
            audit.foreign_files.push(path);
        }
    }
    audit.foreign_files.sort();
    audit
}

fn check_shader_replace(config: &Config, root: &Path) -> Check {
    let title = "Shader overrides (optional)";
    let Some(dir) = resolve_shader_replace_dir(config, root) else {
        return Check::new(
            "shaders",
            title,
            Status::Info,
            "Optional: no local shader-replace/ folder configured.",
        );
    };
    if SHIPPED_SHADERS.is_empty() {
        let count = fs::read_dir(&dir).ok().map(|it| it.flatten().count()).unwrap_or(0);
        if dir.join(".shader-pack-version").is_file() {
            return Check::new(
                "shaders",
                title,
                Status::Warn,
                format!("Detected legacy .shader-pack-version marker inside shader-replace/ ({count} files). Verify compatibility if you see missing pipelines."),
            );
        }
        return Check::new(
            "shaders",
            title,
            Status::Ok,
            format!("Local shader-replace/ overrides active ({count} files)."),
        );
    }
    let audit = audit_shader_replace(&dir);
    if !audit.foreign_files.is_empty() {
        let n = audit.foreign_files.len();
        return Check::new(
            "shaders",
            title,
            Status::Warn,
            format!("Found {n} extra file(s) in shader-replace/."),
        );
    }
    Check::new(
        "shaders",
        title,
        Status::Ok,
        format!("Clean ({} shader override files).", audit.vodka_files),
    )
}

/// Programs that remap controllers (and can swap or double buttons) and
/// overlays that hook the game's presentation.
const REMAPPERS: &[(&str, &str)] = &[
    ("ds4windows.exe", "DS4Windows"),
    ("dsx.exe", "DSX"),
    ("rewasd.exe", "reWASD"),
    ("rewasdengine.exe", "reWASD"),
    ("x360ce.exe", "x360ce"),
    ("joytokey.exe", "JoyToKey"),
    ("antimicrox.exe", "AntiMicroX"),
];
const OVERLAYS: &[(&str, &str)] = &[("rtss.exe", "RivaTuner Statistics Server"), ("msiafterburner.exe", "MSI Afterburner")];
const COMPOSITOR_APPS: &[(&str, &str)] = &[
    ("whatsapp.root.exe", "WhatsApp Desktop (WebView2)"),
    ("whatsapp.exe", "WhatsApp Desktop"),
    ("wallpaper32.exe", "Wallpaper Engine"),
    ("wallpaper64.exe", "Wallpaper Engine"),
    ("lively.exe", "Lively Wallpaper"),
    ("overwolf.exe", "Overwolf"),
    ("medal.exe", "Medal"),
    ("medalencoder.exe", "Medal"),
    ("crosshairx.exe", "Crosshair X"),
];

fn running(list: &[(&str, &'static str)], procs: &[String]) -> Vec<&'static str> {
    let mut found: Vec<&'static str> = list.iter().filter(|(exe, _)| procs.iter().any(|p| p == exe)).map(|(_, n)| *n).collect();
    found.dedup();
    found
}

fn check_controllers(procs: &[String]) -> Check {
    let title = "Controller remappers";
    let found = running(REMAPPERS, procs);
    if found.is_empty() {
        Check::new(
            "remappers",
            title,
            Status::Ok,
            "None running. If buttons still feel swapped, turn off Steam Input for BTA6 (when added to Steam) and the controller's own remap app (e.g. SCUF).",
        )
    } else {
        Check::new(
            "remappers",
            title,
            Status::Warn,
            format!(
                "{} running: it can swap triggers and bumpers or send each button twice. Close it while playing (BTA6 reads Xbox, PlayStation and most pads directly).",
                found.join(", ")
            ),
        )
    }
}

fn check_overlays(procs: &[String]) -> Option<Check> {
    let found = running(OVERLAYS, procs);
    (!found.is_empty()).then(|| {
        Check::new(
            "overlays",
            "Overlays",
            Status::Warn,
            format!("{} running: its overlay can crash Frame Generation or cost frames. Close it if you have problems.", found.join(", ")),
        )
    })
}

fn check_compositor_apps(procs: &[String]) -> Option<Check> {
    let found = running(COMPOSITOR_APPS, procs);
    (!found.is_empty()).then(|| {
        Check::new(
            "compositor-apps",
            "GPU / DWM background apps",
            Status::Warn,
            format!(
                "{} running: WebView2/DirectComposition apps can hold 500 MB–2+ GB of VRAM and force Windows DWM Composed Flip, dropping FPS and causing stutters. Close before playing.",
                found.join(", ")
            ),
        )
    })
}

fn check_vram_pressure(facts: &Facts) -> Option<Check> {
    if facts.vram_gb < 4.0 || facts.vram_budget_gb <= 0.0 {
        return None;
    }
    let ratio = facts.vram_budget_gb / facts.vram_gb;
    // Healthy Windows DXGI local budget is typically ~85-92% of dedicated VRAM.
    // Below 76% indicates heavy background GPU consumers or a DWM VRAM leak.
    (ratio < 0.76).then(|| {
        Check::new(
            "vram-pressure",
            "Background VRAM pressure",
            Status::Warn,
            format!(
                "Only {:.1} GB of {:.1} GB VRAM is currently budgeted by Windows (DWM/browsers/WhatsApp/Discord may be holding GPU memory). Close GPU-accelerated background apps before playing.",
                facts.vram_budget_gb, facts.vram_gb
            ),
        )
    })
}

#[cfg(windows)]
fn free_gb(path: &Path) -> Option<f64> {
    let drive = path.components().next()?.as_os_str().to_string_lossy().into_owned();
    let text = run("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", &format!("(Get-PSDrive '{}').Free", drive.trim_end_matches(':'))])?;
    text.trim().parse::<f64>().ok().map(|b| b / (1u64 << 30) as f64)
}

#[cfg(not(windows))]
fn free_gb(_path: &Path) -> Option<f64> {
    None
}

fn check_memory(facts: &Facts, cache_dir: &Path) -> Check {
    let title = "Memory and disk";
    let mut notes = Vec::new();
    let mut status = Status::Ok;
    if facts.ram_gb > 0.0 {
        if facts.ram_gb < 15.0 {
            status = Status::Warn;
            notes.push(format!("{:.0} GB RAM: 16 GB or more is needed; keep the pagefile System Managed and close other apps.", facts.ram_gb));
        } else {
            notes.push(format!("{:.0} GB RAM.", facts.ram_gb));
        }
    }
    if let Some(free) = (!cache_dir.as_os_str().is_empty()).then(|| free_gb(cache_dir)).flatten() {
        if free < 20.0 {
            status = Status::Warn;
            notes.push(format!("Only {free:.0} GB free on the shader cache drive: keep at least 20 GB free."));
        } else {
            notes.push(format!("{free:.0} GB free on the shader cache drive."));
        }
    }
    Check::new("memory", title, status, notes.join(" "))
}

/// Conflicting legacy recomp binaries or stray proxy DLLs inside the game root
/// (never touches the 208 GB game base or user saves).
const LEGACY_RECOMP_FILES: &[&str] = &[
    "vodka.exe",
    "larp.exe",
    "tequila.exe",
    "kelvaroq.exe",
    "victory.exe",
    "darner.exe",
    "d3d12.dll",
    "dxgi.dll",
    "winmm.dll",
];

const HIJACK_ENV_VARS: &[&str] = &[
    "LARP_SHADER_REPLACE",
    "LARP_GAME_DIR",
    "KELVAROQ_INDIRECT_GUARD",
    "VODKA_SHADER_REPLACE",
];

fn find_legacy_conflicts(game_dir: &Path) -> (Vec<PathBuf>, Vec<&'static str>) {
    let mut files = Vec::new();
    if !game_dir.as_os_str().is_empty() && game_dir.is_dir() {
        for name in LEGACY_RECOMP_FILES {
            let p = game_dir.join(name);
            if p.is_file() {
                files.push(p);
            }
        }
    }
    let mut vars = Vec::new();
    for key in HIJACK_ENV_VARS {
        if reg_value("HKCU\\Environment", key).is_some() {
            vars.push(*key);
        }
    }
    (files, vars)
}

fn quarantined_files(game_dir: &Path) -> Vec<PathBuf> {
    if game_dir.as_os_str().is_empty() {
        return Vec::new();
    }
    let backup = game_dir.join("_bta6_quarantine_backup");
    let Ok(entries) = fs::read_dir(&backup) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() || p.is_dir())
        .collect()
}

#[cfg(windows)]
fn open_folder_in_explorer(dir: &Path) -> Result<()> {
    let explorer = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .context("The Windows folder could not be located")?
        .join("explorer.exe");
    command(explorer)
        .arg(dir)
        .spawn()
        .with_context(|| format!("Opening {}", dir.display()))?;
    Ok(())
}

#[cfg(not(windows))]
fn open_folder_in_explorer(_dir: &Path) -> Result<()> {
    Ok(())
}

fn check_legacy_recomp(game_dir: &Path) -> Check {
    let (files, vars) = find_legacy_conflicts(game_dir);
    if files.is_empty() && vars.is_empty() {
        let kept = quarantined_files(game_dir);
        if !kept.is_empty() {
            return Check::new(
                "legacy-recomp-open",
                "Previous recomp / proxy conflicts",
                Status::Ok,
                format!(
                    "No active conflicts. {} isolated item(s) saved in _bta6_quarantine_backup — open the folder to keep or delete them optionally.",
                    kept.len()
                ),
            )
            .fix("Open quarantine folder", false, false);
        }
        return Check::new(
            "legacy-recomp",
            "Previous recomp / proxy conflicts",
            Status::Ok,
            "No conflicting legacy recomp binaries, proxy DLLs, or hijacking environment variables found.",
        );
    }
    let mut parts = Vec::new();
    if !files.is_empty() {
        let names: Vec<String> = files
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        parts.push(format!("Leftover file(s) in game folder: {}", names.join(", ")));
    }
    if !vars.is_empty() {
        parts.push(format!("Conflicting Windows user env var(s): {}", vars.join(", ")));
    }
    parts.push("Quarantining moves them safely to _bta6_quarantine_backup and opens the folder so you choose whether to keep or delete them.".into());
    Check::new("legacy-recomp", "Previous recomp / proxy conflicts", Status::Warn, parts.join(" "))
        .fix("Quarantine & open folder", false, false)
}

/// Every check, for the launcher's config and the settings it read.
pub fn run_checks(config: &Config, root: &Path, console: &str, texture: &str) -> Vec<Check> {
    let facts = facts();
    let procs = processes();
    let exe = &config.paths.larp_exe;
    let mut checks = vec![check_gpu(&facts)];
    checks.extend(check_driver(&facts));
    checks.extend(check_preset(&facts, console, texture));
    checks.push(check_pagefile(&facts));
    checks.extend(check_nvprofile(&facts, exe, root));
    checks.extend(check_gpu_preference(&facts, exe));
    checks.extend(check_hags(&facts));
    checks.push(check_game_files(&config.paths.game_dir));
    checks.push(check_legacy_recomp(&config.paths.game_dir));
    checks.push(check_shader_replace(config, root));
    checks.push(check_controllers(&procs));
    checks.extend(check_overlays(&procs));
    checks.extend(check_compositor_apps(&procs));
    checks.extend(check_vram_pressure(&facts));
    checks.push(check_memory(&facts, &config.paths.cache_dir));
    checks
}

/// Applies the system fix of check `id` (the preset is the frontend's).
pub fn apply(id: &str, config: &Config, root: &Path) -> Result<String> {
    let exe = &config.paths.larp_exe;
    match id {
        "pagefile" => {
            let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
            elevated_powershell(&format!(
                "Set-ItemProperty -Path 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Memory Management' -Name PagingFiles -Type MultiString -Value '{drive}\\pagefile.sys 0 0'"
            ))?;
            Ok("Pagefile set to System Managed. Restart Windows to apply it.".into())
        }
        "hags" => {
            elevated_powershell(
                "Set-ItemProperty -Path 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers' -Name HwSchMode -Type DWord -Value 2",
            )?;
            Ok("Hardware-accelerated GPU scheduling turned on. Restart Windows to apply it.".into())
        }
        "nvprofile" => {
            if crate::process::run_nvprofile_elevated(exe, root) {
                Ok("NVIDIA shader cache profile applied.".into())
            } else {
                bail!("The NVIDIA profile was not applied (administrator approval canceled or failed).")
            }
        }
        "gpupref" => {
            let status = command("reg.exe")
                .args(["add", GPU_PREFS_KEY, "/v", &exe.to_string_lossy(), "/t", "REG_SZ", "/d", "GpuPreference=2;", "/f"])
                .status()?;
            if !status.success() {
                bail!("Windows refused the GPU preference.");
            }
            Ok("bta6.exe now runs on the High performance GPU.".into())
        }
        "legacy-recomp-open" => {
            let backup = config.paths.game_dir.join("_bta6_quarantine_backup");
            if !backup.is_dir() {
                bail!("Quarantine folder does not exist yet.");
            }
            open_folder_in_explorer(&backup)?;
            Ok(format!("Opened quarantine folder: {}", backup.display()))
        }
        "legacy-recomp" => {
            let (files, vars) = find_legacy_conflicts(&config.paths.game_dir);
            let mut moved = 0usize;
            let backup = config.paths.game_dir.join("_bta6_quarantine_backup");
            if !files.is_empty() {
                fs::create_dir_all(&backup)
                    .with_context(|| format!("Creating quarantine folder {}", backup.display()))?;
                for src in &files {
                    if let Some(name) = src.file_name() {
                        let dst = backup.join(name);
                        let _ = fs::remove_file(&dst);
                        fs::rename(src, &dst)
                            .with_context(|| format!("Moving {} to quarantine", src.display()))?;
                        moved += 1;
                    }
                }
            }
            let mut cleared = 0usize;
            for key in &vars {
                let status = command("reg.exe")
                    .args(["delete", "HKCU\\Environment", "/v", key, "/f"])
                    .status();
                if status.is_ok_and(|s| s.success()) {
                    cleared += 1;
                }
            }
            #[cfg(not(test))]
            if moved > 0 {
                let _ = open_folder_in_explorer(&backup);
            }
            Ok(format!(
                "Safely moved {moved} legacy file(s) into {} and cleared {cleared} env var(s). You can review, keep, or delete them there.",
                backup.display()
            ))
        }
        "shaders" => {
            let dir = resolve_shader_replace_dir(config, root)
                .context("Could not find the shader-replace folder to clean.")?;
            let audit = audit_shader_replace(&dir);
            let mut removed = 0usize;
            for file in &audit.foreign_files {
                fs::remove_file(file)
                    .with_context(|| format!("Removing foreign shader file {}", file.display()))?;
                removed += 1;
            }
            if removed == 0 {
                Ok("shader-replace is already clean.".into())
            } else {
                Ok(format!(
                    "Removed {removed} foreign file(s) from shader-replace. Run Prepare Shaders once if needed."
                ))
            }
        }
        other => bail!("Nothing to apply for {other}"),
    }
}

// ---------------------------------------------------------------------------
// Saves from upstream
// ---------------------------------------------------------------------------

const TITLE: &str = "7952987A";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSource {
    /// The `data` folder holding `7952987A\saves`.
    pub data_dir: PathBuf,
    pub label: String,
    /// Story save slots (`SARC*`).
    pub slots: usize,
    /// Newest save, seconds since 1970.
    pub newest: u64,
    /// True when the user explicitly pointed at BTA6's own currently active `dataDir`.
    pub already_active: bool,
}

fn walk_save_slots(dir: &Path, depth: usize, sarc_slots: &mut usize, fallback_slots: &mut usize, newest: &mut u64) {
    if depth > 5 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_uppercase();
        let path = entry.path();
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());

        if name.starts_with("SARC") {
            *sarc_slots += 1;
            *newest = (*newest).max(mtime);
            continue;
        }
        if name.starts_with("SGTA") || name == "CONTAINERS.INDEX" {
            *fallback_slots += 1;
            *newest = (*newest).max(mtime);
        }
        if path.is_dir() {
            walk_save_slots(&path, depth + 1, sarc_slots, fallback_slots, newest);
        }
    }
}

fn story_slots(saves: &Path) -> (usize, u64) {
    let mut sarc_slots = 0usize;
    let mut fallback_slots = 0usize;
    let mut newest = 0u64;
    walk_save_slots(saves, 0, &mut sarc_slots, &mut fallback_slots, &mut newest);
    if sarc_slots > 0 {
        (sarc_slots, newest)
    } else {
        (fallback_slots, newest)
    }
}

/// Resolves any user-selected folder inside or above `<data>\7952987A\saves`
/// (e.g., `<root>`, `<root>\data`, `<root>\bta6_v2_data`, `<data>\7952987A`,
/// `<data>\7952987A\saves`, or a nested profile directory) back to its `<data>` root.
fn resolve_extra_save_roots(extra: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    roots.push(extra.to_owned());
    roots.push(extra.join("data"));
    roots.push(extra.join("bta6_v2_data"));
    roots.push(extra.join("runtime").join("bta6_v2_data"));

    let mut cur = Some(extra);
    let mut depth = 0usize;
    while let Some(path) = cur {
        if depth > 5 {
            break;
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name.eq_ignore_ascii_case(TITLE)
                && let Some(parent) = path.parent()
            {
                roots.push(parent.to_owned());
            } else if name.eq_ignore_ascii_case("saves")
                && let Some(title_dir) = path.parent()
                && title_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(TITLE))
                && let Some(data_dir) = title_dir.parent()
            {
                roots.push(data_dir.to_owned());
            }
        }
        cur = path.parent();
        depth += 1;
    }
    roots
}

/// Scans known data folders (`%LOCALAPPDATA%\larp\data`, vodka/bta6/revictory/americas/gta
/// directories under `%LOCALAPPDATA%`) plus `extra` (resolving `<root>`, `data\`, `7952987A\`,
/// `saves\`, or profile sub-folders). When `extra` points at BTA6's own active `current`
/// folder, returns it flagged with `already_active = true` so the UI explains clearly instead
/// of reporting "No saves found".
pub fn find_saves(current: &Path, extra: Option<&Path>) -> Vec<SaveSource> {
    let mut candidates: Vec<(PathBuf, String, bool)> = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        candidates.push((local.join("larp").join("data"), "External Runtime (AppData)".into(), false));
        for entry in fs::read_dir(&local).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !(name.contains("larp")
                || name.contains("americas")
                || name.contains("gta")
                || name.contains("vodka")
                || name.contains("bta6")
                || name.contains("revictory"))
            {
                continue;
            }
            let display = entry.file_name().to_string_lossy().into_owned();
            candidates.push((entry.path().join("data"), display.clone(), false));
            for sub in fs::read_dir(entry.path()).into_iter().flatten().flatten() {
                candidates.push((sub.path().join("data"), display.clone(), false));
                for deeper in fs::read_dir(sub.path()).into_iter().flatten().flatten() {
                    candidates.push((deeper.path().join("data"), display.clone(), false));
                }
            }
        }
    }
    if let Some(extra) = extra {
        let label = "Chosen folder".to_owned();
        for root in resolve_extra_save_roots(extra) {
            candidates.push((root, label.clone(), true));
        }
    }
    let current_canon = fs::canonicalize(current).unwrap_or_else(|_| current.to_owned());
    let mut found: Vec<SaveSource> = Vec::new();
    for (dir, label, from_extra) in candidates {
        let saves = dir.join(TITLE).join("saves");
        if !saves.is_dir() {
            continue;
        }
        let canonical = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        let is_current = canonical == current_canon;
        if is_current && !from_extra {
            continue;
        }
        if found
            .iter()
            .any(|f| fs::canonicalize(&f.data_dir).ok().as_ref() == Some(&canonical))
        {
            continue;
        }
        let (slots, newest) = story_slots(&saves);
        if slots > 0 {
            found.push(SaveSource {
                data_dir: dir,
                label: if is_current {
                    "Current BTA6 saves (already active)".into()
                } else {
                    label
                },
                slots,
                newest,
                already_active: is_current,
            });
        }
    }
    found.sort_by(|a, b| a.already_active.cmp(&b.already_active).then_with(|| b.newest.cmp(&a.newest)));
    found
}

fn copy_tree(from: &Path, to: &Path) -> Result<u64> {
    fs::create_dir_all(to)?;
    let mut copied = 0;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copied += copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
            copied += 1;
        }
    }
    Ok(copied)
}

/// A versioned local backup snapshot of BTA6 saves stored on `F:`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSnapshot {
    pub name: String,
    pub path: String,
    pub files: usize,
    pub modified_unix: u64,
}

/// Creates a timestamped backup snapshot of `<data_dir>/7952987A/saves` under
/// `<backups_root>/saves/save-<unix_ts>`, leaving live saves untouched.
pub fn snapshot_saves(data_dir: &Path, backups_root: &Path) -> Result<String> {
    let from = data_dir.join(TITLE).join("saves");
    if !from.is_dir() {
        bail!("Nenhum save encontrado em {}", from.display());
    }
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let dest = backups_root.join("saves").join(format!("save-{stamp}"));
    let copied = copy_tree(&from, &dest).context("Criando snapshot de saves")?;
    Ok(format!("Snapshot salvo ({copied} arquivos) em {}", dest.display()))
}

/// Lists existing save snapshots under `<backups_root>/saves/`, newest first.
pub fn list_save_snapshots(backups_root: &Path) -> Vec<SaveSnapshot> {
    let root = backups_root.join("saves");
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let files = count_files(&path);
        let modified_unix = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        out.push(SaveSnapshot {
            name,
            path: path.display().to_string(),
            files,
            modified_unix,
        });
    }
    out.sort_by(|a, b| b.modified_unix.cmp(&a.modified_unix).then_with(|| b.name.cmp(&a.name)));
    out
}

/// Restores a snapshot directory into `<data_dir>/7952987A/saves`, safely
/// archiving the current live saves to `saves-pre-restore-<unix_ts>` first.
pub fn restore_save_snapshot(snapshot: &Path, data_dir: &Path) -> Result<String> {
    if !snapshot.is_dir() {
        bail!("Snapshot não encontrado em {}", snapshot.display());
    }
    let title = data_dir.join(TITLE);
    fs::create_dir_all(&title)?;
    let to = title.join("saves");
    let mut note = String::new();
    if to.exists() {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let backup = title.join(format!("saves-pre-restore-{stamp}"));
        fs::rename(&to, &backup).with_context(|| format!("Arquivando {}", to.display()))?;
        note = format!(" Saves anteriores preservados em {}.", backup.display());
    }
    let copied = copy_tree(snapshot, &to).context("Restaurando snapshot de saves")?;
    Ok(format!("Snapshot restaurado ({copied} arquivos).{note}"))
}

fn count_files(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut n = 0;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            n += count_files(&p);
        } else {
            n += 1;
        }
    }
    n
}

/// Copies the saves of `source` (a `data` folder) into VODKA's `data_dir`,
/// after moving VODKA's own saves to `saves-backup-<time>` beside them.
pub fn import_saves(source: &Path, data_dir: &Path) -> Result<String> {
    let from = source.join(TITLE).join("saves");
    if !from.is_dir() {
        bail!("No saves in {}", source.display());
    }
    let title = data_dir.join(TITLE);
    fs::create_dir_all(&title)?;
    let to = title.join("saves");
    let mut note = String::new();
    if to.exists() {
        let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let backup = title.join(format!("saves-backup-{stamp}"));
        fs::rename(&to, &backup).with_context(|| format!("Backing up {}", to.display()))?;
        note = format!(" Your previous BTA6 saves were kept in {}.", backup.display());
    }
    let copied = copy_tree(&from, &to).context("Copying the saves")?;
    Ok(format!("Imported {copied} save files.{note}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_snapshot_and_restore_roundtrip_preserves_previous_saves() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let backups = tmp.path().join("backups");
        let saves = data.join(TITLE).join("saves");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("slot1.sav"), b"v1-progress").unwrap();

        let msg = snapshot_saves(&data, &backups).unwrap();
        assert!(msg.contains("1 arquivos"));
        let snaps = list_save_snapshots(&backups);
        assert_eq!(snaps.len(), 1);
        assert_eq!(snaps[0].files, 1);

        // Mutate live save, then restore snapshot.
        fs::write(saves.join("slot1.sav"), b"corrupted").unwrap();
        let restored = restore_save_snapshot(Path::new(&snaps[0].path), &data).unwrap();
        assert!(restored.contains("1 arquivos"));
        assert_eq!(fs::read(saves.join("slot1.sav")).unwrap(), b"v1-progress");
    }

    #[test]
    fn presets_follow_vram() {
        assert_eq!(recommended_preset(5.9), Some(("series-s", "2 levels down")));
        assert_eq!(recommended_preset(8.0), Some(("series-s", "default")));
        assert_eq!(recommended_preset(10.0), Some(("series-s", "default")));
        assert_eq!(recommended_preset(12.0), Some(("series-x", "default")));
        assert_eq!(recommended_preset(0.0), None);
    }

    #[test]
    fn pagefile_values_are_read() {
        assert_eq!(parse_pagefile(r"?:\pagefile.sys"), Pagefile::Managed);
        assert_eq!(parse_pagefile(r"C:\pagefile.sys 0 0"), Pagefile::Managed);
        assert_eq!(parse_pagefile(r"C:\pagefile.sys 16 4096"), Pagefile::Custom(4096));
        assert_eq!(parse_pagefile(r"C:\pagefile.sys 1024 2048\0D:\pagefile.sys 8192 32768"), Pagefile::Custom(32768));
        assert_eq!(parse_pagefile(""), Pagefile::None);
        // Issue #236: configured non-C: managed pagefile drive is respected instead of assuming C:.
        assert_eq!(managed_pagefile_drives(r"g:\pagefile.sys 0 0", None, "C:"), vec!["G:"]);
        assert_eq!(
            managed_pagefile_drives(r"C:\pagefile.sys 1024 2048\0G:\pagefile.sys 0 0", None, "C:"),
            vec!["G:"]
        );
        assert_eq!(
            managed_pagefile_drives(r"?:\pagefile.sys", Some(r"\??\G:\pagefile.sys"), "C:"),
            vec!["G:"]
        );
        assert_eq!(managed_pagefile_drives(r"?:\pagefile.sys", None, "C:"), vec!["C:"]);
    }

    #[test]
    fn reg_query_output_is_parsed() {
        let text = "\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\...\\GraphicsDrivers\r\n    HwSchMode    REG_DWORD    0x2\r\n\r\n";
        assert_eq!(parse_reg_value(text, "HwSchMode").as_deref(), Some("0x2"));
        assert_eq!(dword("0x2"), Some(2));
        let text = "    F:\\Games\\vodka.exe    REG_SZ    GpuPreference=2;\r\n";
        assert_eq!(parse_reg_value(text, "F:\\Games\\vodka.exe").as_deref(), Some("GpuPreference=2;"));
    }

    #[test]
    fn nvidia_versions_come_from_the_umd_version() {
        // 32.0.15.7216
        let umd = (32u64 << 48) | (15 << 16) | 7216;
        assert_eq!(nvidia_version(umd), (572, 16));
        // 32.0.16.2147 → 621.47
        assert_eq!(nvidia_version((32u64 << 48) | (16 << 16) | 2147), (621, 47));
    }

    #[test]
    fn saves_import_keeps_a_backup() {
        let temp = tempfile::tempdir().unwrap();
        let larp = temp.path().join("larp").join("data");
        let slot = larp.join(TITLE).join("saves").join("0009000000000001").join("t").join("SARC0001~x").join("v1");
        fs::create_dir_all(&slot).unwrap();
        fs::write(slot.join("0"), b"save").unwrap();
        let vodka = temp.path().join("vodka");
        let own = vodka.join(TITLE).join("saves").join("old");
        fs::create_dir_all(&own).unwrap();

        let found = find_saves(&vodka, Some(&larp));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].slots, 1);
        assert!(!found[0].already_active);

        // Selecting directly `7952987A`, `saves`, or profile dir must still resolve to `larp`.
        for nested in [
            larp.join(TITLE),
            larp.join(TITLE).join("saves"),
            larp.join(TITLE).join("saves").join("0009000000000001"),
        ] {
            let resolved = find_saves(&vodka, Some(&nested));
            assert_eq!(resolved.len(), 1, "nested path failed: {}", nested.display());
            assert_eq!(resolved[0].slots, 1);
        }

        // Selecting the already active BTA6 data dir flags `already_active` instead of returning empty.
        let own_slot = vodka.join(TITLE).join("saves").join("0009000000000002").join("t").join("SARC0002~x");
        fs::create_dir_all(&own_slot).unwrap();
        let active = find_saves(&vodka, Some(&vodka.join(TITLE).join("saves")));
        assert!(active.iter().any(|s| s.already_active && s.slots == 1));

        let message = import_saves(&larp, &vodka).unwrap();
        assert!(message.contains("Imported 1"), "{message}");
        assert!(vodka.join(TITLE).join("saves").join("0009000000000001").is_dir());
        let backups = fs::read_dir(vodka.join(TITLE)).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("saves-backup-")).count();
        assert_eq!(backups, 1);
    }

    #[test]
    fn shader_replace_audit_flags_and_removes_foreign_packs() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("shader-replace");
        fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::default();
        cfg.paths.shader_replace = dir.clone();
        if SHIPPED_SHADERS.is_empty() {
            // Clean-room build without upstream shader-pack.sha256: local shaders stay accepted.
            fs::write(dir.join("local.compute.dxil"), b"bta6").unwrap();
            let clean = check_shader_replace(&cfg, temp.path());
            assert_eq!(clean.status, Status::Ok);
            return;
        }
        let shipped = SHIPPED_SHADERS[0];
        fs::write(dir.join(shipped), b"bta6").unwrap();

        let clean = check_shader_replace(&cfg, temp.path());
        assert_eq!(clean.status, Status::Ok);
        assert!(clean.fix.is_none());

        fs::write(dir.join(".shader-pack-version"), b"1").unwrap();
        fs::write(dir.join("a53a7977fe762268.compute.dxil"), b"foreign").unwrap();
        let dirty = check_shader_replace(&cfg, temp.path());
        assert_eq!(dirty.status, Status::Bad);
        assert_eq!(dirty.fix, Some("Remove foreign shaders"));

        let msg = apply("shaders", &cfg, temp.path()).unwrap();
        assert!(msg.contains("Removed 2"), "{msg}");
        assert!(dir.join(shipped).is_file(), "shipped file must remain");
        assert!(!dir.join(".shader-pack-version").exists());
        assert!(!dir.join("a53a7977fe762268.compute.dxil").exists());

        let after = check_shader_replace(&cfg, temp.path());
        assert_eq!(after.status, Status::Ok);
    }

    #[test]
    fn legacy_recomp_quarantine_moves_conflicting_files_without_touching_game_base() {
        let temp = tempfile::tempdir().unwrap();
        let game_dir = temp.path();
        fs::write(game_dir.join("game_scarlett_master.exe"), b"base").unwrap();
        fs::write(game_dir.join("vodka.exe"), b"old-recomp").unwrap();
        fs::write(game_dir.join("d3d12.dll"), b"stray-proxy").unwrap();

        let (found_files, _) = find_legacy_conflicts(game_dir);
        assert_eq!(found_files.len(), 2);

        let mut cfg = Config::default();
        cfg.paths.game_dir = game_dir.to_path_buf();
        let msg = apply("legacy-recomp", &cfg, temp.path()).unwrap();
        assert!(msg.contains("2"), "{msg}");
        assert!(game_dir.join("game_scarlett_master.exe").is_file(), "game base must remain untouched");
        assert!(!game_dir.join("vodka.exe").exists());
        assert!(!game_dir.join("d3d12.dll").exists());
        assert!(game_dir.join("_bta6_quarantine_backup").join("vodka.exe").is_file());
        assert!(game_dir.join("_bta6_quarantine_backup").join("d3d12.dll").is_file());
    }

    #[test]
    fn compositor_apps_and_vram_pressure_flag_dwm_and_whatsapp_overhead() {
        let procs = vec!["explorer.exe".into(), "whatsapp.root.exe".into(), "wallpaper64.exe".into()];
        let comp = check_compositor_apps(&procs).expect("should detect WhatsApp and Wallpaper Engine");
        assert_eq!(comp.status, Status::Warn);
        assert!(comp.detail.contains("WhatsApp Desktop"));
        assert!(comp.detail.contains("Wallpaper Engine"));
        assert!(check_compositor_apps(&["explorer.exe".into()]).is_none());

        let healthy = Facts { vram_gb: 8.0, vram_budget_gb: 7.2, ..Default::default() };
        assert!(check_vram_pressure(&healthy).is_none());
        let squeezed = Facts { vram_gb: 8.0, vram_budget_gb: 5.8, ..Default::default() };
        let warn = check_vram_pressure(&squeezed).expect("should warn below 76% DXGI budget");
        assert_eq!(warn.status, Status::Warn);
        assert!(warn.detail.contains("5.8 GB"));
    }

    #[test]
    fn legacy_non_mesh_gpus_are_flagged_honestly() {
        for legacy in [
            "Radeon RX 580 Series",
            "AMD Radeon RX 5700 XT",
            "AMD Radeon RX Vega 64",
            "NVIDIA GeForce GTX 1080 Ti",
            "NVIDIA GeForce GTX 970",
        ] {
            assert!(is_legacy_non_mesh_gpu(legacy), "{legacy} should be flagged legacy");
            let check = check_gpu(&Facts { gpu: legacy.into(), vendor: 0x1002, vram_gb: 8.0, ..Default::default() });
            assert_eq!(check.status, Status::Bad, "{legacy} check must be Status::Bad");
        }
        for modern in [
            "AMD Radeon RX 6600",
            "AMD Radeon RX 7800 XT",
            "NVIDIA GeForce RTX 3060",
            "NVIDIA GeForce RTX 4090",
            "Intel(R) Arc(TM) A770 Graphics",
        ] {
            assert!(!is_legacy_non_mesh_gpu(modern), "{modern} should be supported");
        }
    }

    #[test]
    fn recursive_story_slots_finds_shallow_and_sgta_save_layouts() {
        let temp = tempfile::tempdir().unwrap();
        // 1-level direct SARC inside saves/
        let shallow = temp.path().join("shallow");
        let s1 = shallow.join(TITLE).join("saves").join("SARC0001");
        fs::create_dir_all(&s1).unwrap();
        let (slots, _) = story_slots(&shallow.join(TITLE).join("saves"));
        assert_eq!(slots, 1);

        // Fallback SGTA / containers.index layout from alternate builds
        let alt = temp.path().join("alt");
        let s2 = alt.join(TITLE).join("saves").join("profile");
        fs::create_dir_all(&s2).unwrap();
        fs::write(s2.join("SGTA50000"), b"save").unwrap();
        let (slots_alt, _) = story_slots(&alt.join(TITLE).join("saves"));
        assert_eq!(slots_alt, 1);
    }
}
