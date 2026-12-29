//! Transparent, opt-in PC Optimizer for Biza's Launcher (Wave 9F).
//!
//! Never touches critical Windows system processes, never force-kills user
//! applications (`WM_CLOSE` only when explicitly requested by the user),
//! defaults to reversible Windows EcoQoS (`PROCESS_POWER_THROTTLING_EXECUTION_SPEED`)
//! + `BELOW_NORMAL_PRIORITY_CLASS`, and supports 1-click restoration on game exit.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Instant,
};

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Inviolable Windows system & BTA6 core processes: NEVER listed, throttled, or closed.
const PROTECTED_PROCESSES: &[&str] = &[
    "system",
    "idle",
    "registry",
    "memory compression",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "svchost.exe",
    "dwm.exe",
    "explorer.exe",
    "taskhostw.exe",
    "sihost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "runtimebroker.exe",
    "fontdrvhost.exe",
    "audiodg.exe",
    "ctfmon.exe",
    "conhost.exe",
    "dllhost.exe",
    "msmpeng.exe",
    "nissrv.exe",
    "securityhealthservice.exe",
    "securityhealthsystray.exe",
    "wudfhost.exe",
    "spoolsv.exe",
    "bta6.exe",
    "vodka.exe",
    "bizaslauncher.exe",
];

struct KnownApp {
    image: &'static str,
    name: &'static str,
    category: &'static str,
    reason: &'static str,
    /// Only DirectComposition/overlay apps default-selected (with gentle EcoQoS).
    default_selected: bool,
}

const KNOWN_APPS: &[KnownApp] = &[
    KnownApp {
        image: "whatsapp.exe",
        name: "WhatsApp Desktop",
        category: "compositor",
        reason: "WebView2 / DirectComposition layers can consume VRAM and block MPO Independent Flip.",
        default_selected: true,
    },
    KnownApp {
        image: "whatsapp.root.exe",
        name: "WhatsApp Desktop",
        category: "compositor",
        reason: "WebView2 / DirectComposition layers can consume VRAM and block MPO Independent Flip.",
        default_selected: true,
    },
    KnownApp {
        image: "wallpaper32.exe",
        name: "Wallpaper Engine (32-bit)",
        category: "compositor",
        reason: "Live 3D/video wallpaper competes for GPU shaders and VRAM.",
        default_selected: true,
    },
    KnownApp {
        image: "wallpaper64.exe",
        name: "Wallpaper Engine (64-bit)",
        category: "compositor",
        reason: "Live 3D/video wallpaper competes for GPU shaders and VRAM.",
        default_selected: true,
    },
    KnownApp {
        image: "lively.exe",
        name: "Lively Wallpaper",
        category: "compositor",
        reason: "Live wallpaper renderer uses GPU composition layers and VRAM.",
        default_selected: true,
    },
    KnownApp {
        image: "overwolf.exe",
        name: "Overwolf",
        category: "overlay",
        reason: "Background overlay hooks can add frame-time hitches.",
        default_selected: true,
    },
    KnownApp {
        image: "medal.exe",
        name: "Medal.tv",
        category: "overlay",
        reason: "Background clip recorder uses GPU encode and VRAM buffers.",
        default_selected: true,
    },
    KnownApp {
        image: "crosshairx.exe",
        name: "Crosshair X",
        category: "overlay",
        reason: "Topmost overlay window forces DWM composition instead of Independent Flip.",
        default_selected: true,
    },
    KnownApp {
        image: "chrome.exe",
        name: "Google Chrome",
        category: "browser",
        reason: "Hardware-accelerated browser tabs hold GPU VRAM and system RAM.",
        default_selected: false,
    },
    KnownApp {
        image: "msedge.exe",
        name: "Microsoft Edge",
        category: "browser",
        reason: "Hardware-accelerated browser tabs hold GPU VRAM and system RAM.",
        default_selected: false,
    },
    KnownApp {
        image: "opera.exe",
        name: "Opera / Opera GX",
        category: "browser",
        reason: "Hardware-accelerated browser tabs hold GPU VRAM and system RAM.",
        default_selected: false,
    },
    KnownApp {
        image: "firefox.exe",
        name: "Mozilla Firefox",
        category: "browser",
        reason: "GPU-composited tabs hold VRAM and system RAM.",
        default_selected: false,
    },
    KnownApp {
        image: "brave.exe",
        name: "Brave Browser",
        category: "browser",
        reason: "Hardware-accelerated browser tabs hold GPU VRAM and system RAM.",
        default_selected: false,
    },
    KnownApp {
        image: "discord.exe",
        name: "Discord",
        category: "background",
        reason: "Electron GPU process and hardware overlay use background VRAM.",
        default_selected: false,
    },
    KnownApp {
        image: "spotify.exe",
        name: "Spotify",
        category: "background",
        reason: "CEF hardware acceleration holds GPU memory while minimized.",
        default_selected: false,
    },
    KnownApp {
        image: "steamwebhelper.exe",
        name: "Steam Web Helper",
        category: "background",
        reason: "Embedded browser processes hold background RAM and VRAM.",
        default_selected: false,
    },
];

pub fn is_protected(image: &str) -> bool {
    let lower = image.trim().to_ascii_lowercase();
    PROTECTED_PROCESSES.contains(&lower.as_str())
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizeCandidate {
    pub image: String,
    pub name: String,
    pub category: String,
    pub reason: String,
    pub process_count: usize,
    pub memory_mb: u64,
    pub default_selected: bool,
    pub default_mode: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizePlan {
    pub free_ram_mb: u64,
    pub total_ram_mb: u64,
    pub vram_dedicated_mb: u64,
    pub vram_budget_mb: u64,
    pub vram_pressure: bool,
    pub standby_recommended: bool,
    pub throttled_count: usize,
    pub candidates: Vec<OptimizeCandidate>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizeAction {
    pub image: String,
    /// `"ecoqos"` (reversible background throttle) or `"close"` (graceful `WM_CLOSE`).
    pub mode: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizeOutcome {
    pub throttled_pids: usize,
    pub closed_windows: usize,
    pub skipped_protected: usize,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrefetchReport {
    pub files_touched: usize,
    pub bytes_warmed: u64,
    pub elapsed_ms: u64,
    pub skipped_reason: Option<String>,
}

static THROTTLED_PIDS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Queries memory, DXGI local VRAM budget, and running background candidates.
pub fn scan() -> OptimizePlan {
    let (free_ram_mb, total_ram_mb, vram_dedicated_mb, vram_budget_mb) = query_memory_snapshot();
    let vram_pressure = vram_dedicated_mb >= 4096
        && vram_budget_mb > 0
        && (vram_budget_mb as f64) < (vram_dedicated_mb as f64 * 0.76);
    let standby_recommended = free_ram_mb > 0 && free_ram_mb < 4096;

    let running = enumerate_processes();
    let mut grouped: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    for proc in running {
        if is_protected(&proc.image) {
            continue;
        }
        let entry = grouped.entry(proc.image).or_insert((0, 0));
        entry.0 += 1;
        entry.1 = entry.1.saturating_add(proc.memory_mb);
    }

    let mut candidates = Vec::new();
    for app in KNOWN_APPS {
        if is_protected(app.image) {
            continue;
        }
        if let Some(&(count, mem_mb)) = grouped.get(app.image) {
            candidates.push(OptimizeCandidate {
                image: app.image.to_owned(),
                name: app.name.to_owned(),
                category: app.category.to_owned(),
                reason: app.reason.to_owned(),
                process_count: count,
                memory_mb: mem_mb,
                default_selected: app.default_selected,
                default_mode: "ecoqos".to_owned(),
            });
        }
    }
    candidates.sort_by(|a, b| {
        b.default_selected
            .cmp(&a.default_selected)
            .then_with(|| b.memory_mb.cmp(&a.memory_mb))
    });

    let throttled_count = THROTTLED_PIDS.lock().map_or(0, |v| v.len());
    OptimizePlan {
        free_ram_mb,
        total_ram_mb,
        vram_dedicated_mb,
        vram_budget_mb,
        vram_pressure,
        standby_recommended,
        throttled_count,
        candidates,
    }
}

/// Applies the user-selected optimization actions (`ecoqos` or graceful `WM_CLOSE`).
pub fn apply(actions: &[OptimizeAction]) -> Result<OptimizeOutcome> {
    let running = enumerate_processes();
    let mut throttled_pids = 0usize;
    let mut closed_windows = 0usize;
    let mut skipped_protected = 0usize;
    let mut newly_throttled = Vec::new();

    for action in actions {
        let img = action.image.trim().to_ascii_lowercase();
        if img.is_empty() || is_protected(&img) {
            skipped_protected += 1;
            continue;
        }
        let pids: Vec<u32> = running
            .iter()
            .filter(|p| p.image == img)
            .map(|p| p.pid)
            .collect();
        if pids.is_empty() {
            continue;
        }
        if action.mode.eq_ignore_ascii_case("close") {
            closed_windows += graceful_close_pids(&pids);
        } else {
            for pid in pids {
                if set_process_ecoqos(pid, true) {
                    throttled_pids += 1;
                    newly_throttled.push(pid);
                }
            }
        }
    }

    if !newly_throttled.is_empty()
        && let Ok(mut guard) = THROTTLED_PIDS.lock()
    {
        let existing: HashSet<u32> = guard.iter().copied().collect();
        for pid in newly_throttled {
            if !existing.contains(&pid) {
                guard.push(pid);
            }
        }
    }

    let summary = format!(
        "EcoQoS aplicado em {throttled_pids} processo(s); WM_CLOSE enviado para {closed_windows} janela(s)."
    );
    Ok(OptimizeOutcome {
        throttled_pids,
        closed_windows,
        skipped_protected,
        summary,
    })
}

/// Automatically optimizes detected background apps right before Play:
/// - Any user-opted image in `close_images` (strictly non-protected) receives graceful `WM_CLOSE`.
/// - All running compositor/overlay apps (`default_selected == true`) not in `close_images`
///   receive reversible EcoQoS + `BELOW_NORMAL` priority (auto-restored when BTA6 exits).
pub fn auto_optimize_for_play(close_images: &[String]) -> Result<OptimizeOutcome> {
    let close_set: HashSet<String> = close_images
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && !is_protected(s))
        .collect();
    let running: HashSet<String> = enumerate_processes()
        .into_iter()
        .filter(|p| !is_protected(&p.image))
        .map(|p| p.image)
        .collect();

    let mut actions = Vec::new();
    for img in &close_set {
        if running.contains(img) {
            actions.push(OptimizeAction {
                image: img.clone(),
                mode: "close".into(),
            });
        }
    }
    for app in KNOWN_APPS {
        if app.default_selected
            && !is_protected(app.image)
            && !close_set.contains(app.image)
            && running.contains(app.image)
        {
            actions.push(OptimizeAction {
                image: app.image.to_owned(),
                mode: "ecoqos".into(),
            });
        }
    }
    if actions.is_empty() {
        return Ok(OptimizeOutcome {
            throttled_pids: 0,
            closed_windows: 0,
            skipped_protected: 0,
            summary: "Ambiente limpo: nenhum aplicativo concorrente precisou ser ajustado.".into(),
        });
    }
    apply(&actions)
}

/// Sequentially reads hot BTA6 files (executable, shader-replace DXILs, dstorage indices,
/// pipeline lists/blobs) through a single reused 256 KiB buffer at `THREAD_PRIORITY_IDLE`.
///
/// This warms the Windows **Standby Page Cache** without inflating private RAM or VRAM:
/// the OS can reclaim those pages instantaneously if any other process needs RAM, while
/// `bta6.exe` hits hot page-cache reads in nanoseconds when the user clicks Play.
pub fn warm_cache_prefetch(
    larp_exe: &Path,
    cache_dir: &Path,
    shader_replace: Option<&Path>,
) -> PrefetchReport {
    let start = Instant::now();
    let (free_ram_mb, _, _, _) = query_memory_snapshot();
    if free_ram_mb > 0 && free_ram_mb < 3072 {
        return PrefetchReport {
            files_touched: 0,
            bytes_warmed: 0,
            elapsed_ms: start.elapsed().as_millis() as u64,
            skipped_reason: Some(format!(
                "RAM livre baixa ({:.1} GiB < 3 GiB) — pré-aquecimento adiado.",
                free_ram_mb as f64 / 1024.0
            )),
        };
    }
    let byte_budget: u64 = if free_ram_mb > 0 && free_ram_mb < 6144 {
        96 * 1024 * 1024
    } else {
        256 * 1024 * 1024
    };

    let _idle_guard = IdleThreadPriorityGuard::enter();

    let mut targets: Vec<PathBuf> = Vec::new();
    if larp_exe.is_file() {
        targets.push(larp_exe.to_owned());
    }
    if let Some(sr) = shader_replace
        && sr.is_dir()
    {
        collect_files_with_ext(sr, &["dxil", "cso"], 256, &mut targets);
    }
    if cache_dir.is_dir() {
        let pipes = cache_dir.join("pipelines");
        for hot in ["created-pipelines.bin", "drawn-pipelines.txt", "pipeline-cache.bin"] {
            let p = pipes.join(hot);
            if p.is_file() {
                targets.push(p);
            }
        }
        let dstorage = cache_dir.join("dstorage");
        if dstorage.is_dir() {
            collect_files_with_ext(&dstorage, &["idx", "index", "bin"], 64, &mut targets);
        }
        let blobs = pipes.join("blobs");
        if blobs.is_dir() {
            collect_newest_files(&blobs, 192, &mut targets);
        }
    }

    let mut buf = vec![0u8; 256 * 1024];
    let mut files_touched = 0usize;
    let mut bytes_warmed = 0u64;
    for path in targets {
        if bytes_warmed >= byte_budget {
            break;
        }
        let Ok(mut file) = fs::File::open(&path) else {
            continue;
        };
        let mut read_any = false;
        while bytes_warmed < byte_budget {
            let rem = (byte_budget - bytes_warmed).min(buf.len() as u64) as usize;
            match file.read(&mut buf[..rem]) {
                Ok(0) => break,
                Ok(n) => {
                    read_any = true;
                    bytes_warmed += n as u64;
                }
                Err(_) => break,
            }
        }
        if read_any {
            files_touched += 1;
        }
    }

    PrefetchReport {
        files_touched,
        bytes_warmed,
        elapsed_ms: start.elapsed().as_millis() as u64,
        skipped_reason: None,
    }
}

fn collect_files_with_ext(dir: &Path, exts: &[&str], max_files: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut count = 0usize;
    for entry in entries.flatten() {
        if count >= max_files {
            break;
        }
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| exts.iter().any(|want| e.eq_ignore_ascii_case(want)))
        {
            out.push(path);
            count += 1;
        }
    }
}

fn collect_newest_files(dir: &Path, max_files: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut items: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            let mtime = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            items.push((mtime, p));
        } else if p.is_dir() {
            // Pipeline blobs are sharded one level deep as `blobs/<2-hex>/<hash>`.
            if let Ok(sub_entries) = fs::read_dir(&p) {
                for sub in sub_entries.flatten() {
                    let sp = sub.path();
                    if sp.is_file() {
                        let mtime = sub
                            .metadata()
                            .and_then(|m| m.modified())
                            .unwrap_or(std::time::UNIX_EPOCH);
                        items.push((mtime, sp));
                    }
                }
            }
        }
    }
    items.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, p) in items.into_iter().take(max_files) {
        out.push(p);
    }
}

struct IdleThreadPriorityGuard {
    #[cfg(windows)]
    prev: i32,
}

impl IdleThreadPriorityGuard {
    #[cfg(windows)]
    fn enter() -> Self {
        use windows::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_IDLE,
        };
        unsafe {
            let thread = GetCurrentThread();
            let prev = GetThreadPriority(thread);
            let _ = SetThreadPriority(thread, THREAD_PRIORITY_IDLE);
            Self { prev }
        }
    }

    #[cfg(not(windows))]
    fn enter() -> Self {
        Self {}
    }
}

impl Drop for IdleThreadPriorityGuard {
    #[cfg(windows)]
    fn drop(&mut self) {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY,
        };
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(self.prev));
        }
    }

    #[cfg(not(windows))]
    fn drop(&mut self) {}
}

/// Restores normal priority & clears EcoQoS on every process throttled in this session.
pub fn restore_all() -> usize {
    let pids = match THROTTLED_PIDS.lock() {
        Ok(mut guard) => std::mem::take(&mut *guard),
        Err(_) => return 0,
    };
    let mut restored = 0usize;
    for pid in pids {
        if set_process_ecoqos(pid, false) {
            restored += 1;
        }
    }
    restored
}

struct RunningProc {
    pid: u32,
    image: String,
    memory_mb: u64,
}

#[cfg(windows)]
fn query_memory_snapshot() -> (u64, u64, u64, u64) {
    use windows::{
        Win32::{
            Graphics::Dxgi::{
                CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
                DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter1, IDXGIAdapter3, IDXGIFactory1,
                IDXGIFactory6,
            },
            System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        },
        core::Interface,
    };
    let mut free_ram_mb = 0;
    let mut total_ram_mb = 0;
    let mut vram_dedicated_mb = 0;
    let mut vram_budget_mb = 0;
    unsafe {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut mem).is_ok() {
            free_ram_mb = mem.ullAvailPhys >> 20;
            total_ram_mb = mem.ullTotalPhys >> 20;
        }
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let preferred = factory.cast::<IDXGIFactory6>().ok();
            let mut i = 0u32;
            while let Ok(adapter) = preferred
                .as_ref()
                .map_or_else(
                    || factory.EnumAdapters1(i),
                    |f| {
                        f.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                            i,
                            DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                        )
                    },
                )
            {
                i += 1;
                if let Ok(desc) = adapter.GetDesc1()
                    && desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0
                    && (desc.DedicatedVideoMemory > 0
                        || matches!(desc.VendorId, 0x10de | 0x1002 | 0x8086))
                {
                    vram_dedicated_mb = (desc.DedicatedVideoMemory as u64) >> 20;
                    if let Ok(a3) = adapter.cast::<IDXGIAdapter3>() {
                        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                        if a3
                            .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
                            .is_ok()
                        {
                            vram_budget_mb = info.Budget >> 20;
                        }
                    }
                    break;
                }
            }
        }
    }
    (free_ram_mb, total_ram_mb, vram_dedicated_mb, vram_budget_mb)
}

#[cfg(not(windows))]
fn query_memory_snapshot() -> (u64, u64, u64, u64) {
    (8192, 16384, 8192, 7400)
}

#[cfg(windows)]
fn enumerate_processes() -> Vec<RunningProc> {
    let out = crate::process::command("tasklist.exe")
        .args(["/FO", "CSV", "/NH"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    parse_tasklist_csv(&out)
}

#[cfg(not(windows))]
fn enumerate_processes() -> Vec<RunningProc> {
    Vec::new()
}

fn parse_tasklist_csv(csv: &str) -> Vec<RunningProc> {
    let mut out = Vec::new();
    for line in csv.lines() {
        let fields: Vec<&str> = line
            .trim()
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .map(|s| s.split("\",\"").collect())
            .unwrap_or_default();
        if fields.len() < 5 {
            continue;
        }
        let image = fields[0].trim().to_ascii_lowercase();
        let Ok(pid) = fields[1].trim().parse::<u32>() else {
            continue;
        };
        let digits: String = fields[4].chars().filter(char::is_ascii_digit).collect();
        let kb = digits.parse::<u64>().unwrap_or(0);
        out.push(RunningProc {
            pid,
            image,
            memory_mb: kb / 1024,
        });
    }
    out
}

#[cfg(windows)]
fn set_process_ecoqos(pid: u32, enable: bool) -> bool {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, OpenProcess,
            PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            PROCESS_POWER_THROTTLING_STATE, PROCESS_SET_INFORMATION, ProcessPowerThrottling,
            SetPriorityClass, SetProcessInformation,
        },
    };
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) else {
            return false;
        };
        let mut state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if enable {
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };
        let ok_throttle = SetProcessInformation(
            handle,
            ProcessPowerThrottling,
            (&mut state as *mut PROCESS_POWER_THROTTLING_STATE).cast(),
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
        .is_ok();
        let prio = if enable {
            BELOW_NORMAL_PRIORITY_CLASS
        } else {
            NORMAL_PRIORITY_CLASS
        };
        let ok_prio = SetPriorityClass(handle, prio).is_ok();
        let _ = CloseHandle(handle);
        ok_throttle || ok_prio
    }
}

#[cfg(not(windows))]
fn set_process_ecoqos(_pid: u32, _enable: bool) -> bool {
    false
}

#[cfg(windows)]
pub fn graceful_close_pids(pids: &[u32]) -> usize {
    use windows::Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
        },
    };
    use windows::core::BOOL;

    struct Ctx {
        targets: HashSet<u32>,
        closed: usize,
    }
    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let ctx = &mut *(lparam.0 as *mut Ctx);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if ctx.targets.contains(&pid)
                && IsWindowVisible(hwnd).as_bool()
                && PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok()
            {
                ctx.closed += 1;
            }
            BOOL(1)
        }
    }
    let mut ctx = Ctx {
        targets: pids.iter().copied().collect(),
        closed: 0,
    };
    unsafe {
        let _ = EnumWindows(Some(callback), LPARAM((&mut ctx as *mut Ctx) as isize));
    }
    ctx.closed
}

#[cfg(not(windows))]
pub fn graceful_close_pids(_pids: &[u32]) -> usize {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_windows_and_bta6_processes_are_inviolable() {
        for critical in [
            "dwm.exe",
            "DWM.EXE",
            "explorer.exe",
            "csrss.exe",
            "svchost.exe",
            "lsass.exe",
            "bta6.exe",
            "vodka.exe",
            "BizasLauncher.exe",
        ] {
            assert!(is_protected(critical), "{critical} must be protected");
        }
        assert!(!is_protected("whatsapp.exe"));
        assert!(!is_protected("chrome.exe"));
        assert!(!is_protected("wallpaper64.exe"));
    }

    #[test]
    fn tasklist_csv_parses_multilocale_memory_numbers() {
        let sample = "\"WhatsApp.Root.exe\",\"1234\",\"Console\",\"1\",\"477.400 K\"\n\
                      \"opera.exe\",\"5678\",\"Console\",\"1\",\"691,900 K\"\n\
                      \"dwm.exe\",\"999\",\"Console\",\"1\",\"4.787.600 K\"\n";
        let procs = parse_tasklist_csv(sample);
        assert_eq!(procs.len(), 3);
        assert_eq!(procs[0].image, "whatsapp.root.exe");
        assert_eq!(procs[0].pid, 1234);
        assert_eq!(procs[0].memory_mb, 477400 / 1024);
        assert_eq!(procs[1].memory_mb, 691900 / 1024);
    }

    #[test]
    fn apply_refuses_protected_processes() {
        let out = apply(&[
            OptimizeAction {
                image: "dwm.exe".into(),
                mode: "close".into(),
            },
            OptimizeAction {
                image: "explorer.exe".into(),
                mode: "ecoqos".into(),
            },
        ])
        .unwrap();
        assert_eq!(out.throttled_pids, 0);
        assert_eq!(out.closed_windows, 0);
        assert_eq!(out.skipped_protected, 2);
    }

    #[test]
    fn warm_cache_prefetch_reads_hot_files_without_errors() {
        let temp = tempfile::tempdir().unwrap();
        let exe = temp.path().join("bta6.exe");
        let cache = temp.path().join("cache");
        let blobs = cache.join("pipelines").join("blobs");
        let sr = temp.path().join("shader-replace");
        fs::create_dir_all(&blobs).unwrap();
        fs::create_dir_all(&sr).unwrap();
        fs::write(&exe, vec![0xAAu8; 4096]).unwrap();
        fs::write(sr.join("a.dxil"), vec![0xBBu8; 2048]).unwrap();
        fs::write(cache.join("pipelines").join("created-pipelines.bin"), vec![0xCCu8; 1024]).unwrap();
        fs::write(blobs.join("blob0.bin"), vec![0xDDu8; 512]).unwrap();

        let rep = warm_cache_prefetch(&exe, &cache, Some(&sr));
        if rep.skipped_reason.is_none() {
            assert_eq!(rep.files_touched, 4);
            assert_eq!(rep.bytes_warmed, 4096 + 2048 + 1024 + 512);
        }
    }

    #[test]
    fn auto_optimize_for_play_never_targets_protected_processes() {
        let out = auto_optimize_for_play(&["dwm.exe".into(), "explorer.exe".into(), "bta6.exe".into()]).unwrap();
        assert_eq!(out.closed_windows, 0);
    }
}
