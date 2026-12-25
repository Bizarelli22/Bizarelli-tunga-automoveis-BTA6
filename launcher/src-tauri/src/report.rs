//! "Zip Logs for a Report" (after ReVIve's button of that name, GPL-3.0): the
//! files a bug report asks for, in one zip on the Desktop. Nothing is uploaded;
//! the Windows user name in paths is replaced by `<user>`.

use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::{Context, Result};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use crate::{config::Config, process, settings};

/// The most of a file's end that goes into the zip.
const TAIL_BYTES: u64 = 8 << 20;

/// What the PowerShell probe prints: `key=value` lines.
const PROBE: &str = "$ErrorActionPreference='SilentlyContinue';\
$g=Get-CimInstance Win32_VideoController;\
foreach($v in $g){'gpu='+$v.Name+' (driver '+$v.DriverVersion+', '+$v.DriverDate.ToString('yyyy-MM-dd')+')'};\
$c=Get-CimInstance Win32_Processor|Select-Object -First 1;'cpu='+$c.Name.Trim();\
$m=Get-CimInstance Win32_ComputerSystem;'ram='+[math]::Round($m.TotalPhysicalMemory/1GB,1)+' GB';\
$o=Get-CimInstance Win32_OperatingSystem;'windows='+$o.Caption+' '+$o.Version+' ('+$o.OSArchitecture+')';\
'desktop='+[Environment]::GetFolderPath('Desktop')";

/// Writes the zip and returns its path.
pub fn zip_logs(base: &Path, root: &Path, config: &Config) -> Result<PathBuf> {
    let probe = process::command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", PROBE])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    let desktop = probe
        .lines()
        .find_map(|line| line.trim().strip_prefix("desktop="))
        .map(PathBuf::from)
        .filter(|dir| dir.is_dir())
        .or_else(|| std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Desktop")))
        .filter(|dir| dir.is_dir())
        .context("The Desktop folder could not be located")?;

    let mut specs = format!(
        "Biza's Launcher {} (build {})\n",
        env!("CARGO_PKG_VERSION"),
        env!("VODKA_BUILD_ID")
    );
    for line in probe.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("desktop=")) {
        if let Some((key, value)) = line.split_once('=') {
            specs.push_str(&format!("{key}: {value}\n"));
        }
    }
    let exe = &config.paths.larp_exe;
    specs.push_str(&format!("bta6.exe: {}\n", exe.display()));

    let logs = base.join("logs");
    let data = crate::config::data_dir(&config.paths.data_dir).ok();
    let title = data.as_ref().map(|dir| dir.join("7952987A"));
    let launcher_log_path = logs.join("launcher.log");

    // Append DXGI live VRAM budget, RAM headroom, and latest session hitch/stability summary.
    let opt_snap = crate::optimizer::scan();
    specs.push_str(&format!(
        "ram_free_mb: {} / {}\n",
        opt_snap.free_ram_mb, opt_snap.total_ram_mb
    ));
    specs.push_str(&format!(
        "dxgi_vram_dedicated_mb: {}\ndxgi_vram_budget_mb: {}\nvram_pressure: {}\n",
        opt_snap.vram_dedicated_mb, opt_snap.vram_budget_mb, opt_snap.vram_pressure
    ));
    if let Some(log_text) = read_tail(&launcher_log_path) {
        specs.push_str(&summarize_launcher_log(&log_text));
    }

    let mut files: Vec<(&str, PathBuf)> = vec![("launcher.log", launcher_log_path)];
    let boot_dirs = [Some(logs.clone()), Some(root.to_owned()), title.clone(), data.clone()];
    if let Some(boot) = newest_boot_err(boot_dirs.iter().flatten()) {
        files.push(("boot.err", boot));
    }
    if let Some(title) = &title {
        files.push(("crashes.log", title.join("crashes.log")));
    }
    if let Some(data) = &data {
        files.push(("settings.ini", settings::path(data)));
    }

    let user = std::env::var("USERNAME").unwrap_or_default();
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let diag_dir = logs.join("diagnostics");
    let target = if fs::create_dir_all(&diag_dir).is_ok() {
        diag_dir.join(format!("bta6-diagnostics-{stamp}.zip"))
    } else {
        desktop.join(format!("bta6-diagnostics-{stamp}.zip"))
    };
    let mut zip = ZipWriter::new(
        fs::File::create(&target)
            .with_context(|| format!("Creating diagnostic zip at {}", target.display()))?,
    );
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut included = Vec::new();
    for (name, path) in files {
        let Some(text) = read_tail(&path) else {
            continue;
        };
        // The newest boot-*.err keeps its own name.
        let name = if name == "boot.err" {
            path.file_name().map_or(name.to_owned(), |n| n.to_string_lossy().into_owned())
        } else {
            name.to_owned()
        };
        zip.start_file(name.as_str(), options)?;
        zip.write_all(redact(&text, &user).as_bytes())?;
        included.push(name);
    }
    specs.push_str(&format!("included: {}\n", included.join(", ")));
    zip.start_file("specs.txt", options)?;
    zip.write_all(redact(&specs, &user).as_bytes())?;
    zip.finish()?;
    Ok(target)
}

fn newest_boot_err<'a>(dirs: impl Iterator<Item = &'a PathBuf>) -> Option<PathBuf> {
    dirs.filter_map(|dir| fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            name.starts_with("boot-") && name.ends_with(".err")
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
}

/// The file's text (its last [`TAIL_BYTES`] when larger); `None` when absent.
fn read_tail(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len > TAIL_BYTES {
        file.seek(SeekFrom::Start(len - TAIL_BYTES)).ok()?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// `text` with the user's folder name in `Users\<name>` paths (either slash,
/// any case) replaced by `<user>`.
fn redact(text: &str, user: &str) -> String {
    if user.is_empty() {
        return text.to_owned();
    }
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let needles: Vec<String> = ['\\', '/']
        .iter()
        .flat_map(|s| ['\\', '/'].map(|e| format!("users{s}{}{e}", user.to_ascii_lowercase())))
        .collect();
    while at < text.len() {
        let hit = needles
            .iter()
            .filter_map(|needle| lower[at..].find(needle.as_str()).map(|i| (at + i, needle.len())))
            .min();
        let Some((start, len)) = hit else {
            break;
        };
        // "Users" and the slash after it are kept as written.
        let name_start = start + "users".len() + 1;
        let name_end = start + len - 1;
        out.push_str(&text[at..name_start]);
        out.push_str("<user>");
        at = name_end;
    }
    out.push_str(&text[at..]);
    out
}

/// Extracts a concise hitch, VRAM, and stability summary from `launcher.log`
/// so maintainers can triage reports immediately from `specs.txt`.
fn summarize_launcher_log(text: &str) -> String {
    let mut errors = 0usize;
    let mut dev_removed = 0usize;
    let mut hitches = 0usize;
    let mut mesh_refused = 0usize;
    let mut wall_gaps = 0usize;
    let mut last_cardmem: Option<&str> = None;
    let mut last_borderless: Option<&str> = None;

    for line in text.lines() {
        if line.contains("DXGI_ERROR_DEVICE_REMOVED") || line.contains("DXGI_ERROR_DEVICE_HUNG") {
            dev_removed += 1;
        }
        if line.contains(" ERROR ") || line.starts_with("ERROR ") {
            errors += 1;
        }
        if line.contains("frame hitch") || line.contains("HITCH_") {
            hitches += 1;
        }
        if line.contains("mesh pipeline refused") || line.contains("0x80070057") {
            mesh_refused += 1;
        }
        if line.contains("wall_gap") {
            wall_gaps += 1;
        }
        if line.contains("card memory summary") {
            last_cardmem = Some(line.trim());
        }
        if line.contains("borderless layout applied") {
            last_borderless = Some(line.trim());
        }
    }
    let mut out = format!(
        "\n[Diagnostics Summary]\nlog_errors: {errors}\ndevice_removed: {dev_removed}\nhitch_lines: {hitches}\nmesh_refused: {mesh_refused}\nwall_gaps: {wall_gaps}\n"
    );
    if let Some(b) = last_borderless {
        out.push_str(&format!("display_layout: {b}\n"));
    }
    if let Some(c) = last_cardmem {
        out.push_str(&format!("last_cardmem: {c}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_log_summary_counts_key_health_signals() {
        let log = "INFO borderless layout applied style=WS_POPUP\n\
                   INFO frame hitch total_ms=80\n\
                   WARN wall_gap detected\n\
                   ERROR DXGI_ERROR_DEVICE_HUNG\n\
                   INFO card memory summary pools=AliasPool 666\n";
        let sum = summarize_launcher_log(log);
        assert!(sum.contains("log_errors: 1"));
        assert!(sum.contains("device_removed: 1"));
        assert!(sum.contains("hitch_lines: 1"));
        assert!(sum.contains("wall_gaps: 1"));
        assert!(sum.contains("AliasPool 666"));
    }

    #[test]
    fn the_user_name_in_paths_is_redacted() {
        let text = r"C:\Users\Alice\AppData\x C:/users/alice/Desktop AliceWare Users\Alicex\y";
        assert_eq!(
            redact(text, "Alice"),
            r"C:\Users\<user>\AppData\x C:/users/<user>/Desktop AliceWare Users\Alicex\y"
        );
        assert_eq!(redact("C:\\Users\\Bob\\", ""), "C:\\Users\\Bob\\");
    }
}
