#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bindings;
mod config;
mod hardware;
mod mods;
mod optimizer;
mod pcsetup;
mod process;
mod report;
mod runtimes;
mod settings;
mod updater;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result, ensure};
use config::{Config, LaunchOptions, validate_path};
use serde::Serialize;
use settings::Values;
use tauri::{AppHandle, Manager, State, WindowEvent, async_runtime};

#[derive(Clone)]
struct Launcher {
    base: PathBuf,
    operations: Arc<Mutex<()>>,
    settings_io: Arc<Mutex<()>>,
    runner: process::Runner,
}

type Reply<T> = std::result::Result<T, String>;

fn reply<T>(result: Result<T>) -> Reply<T> {
    result.map_err(|error| format!("{error:#}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bootstrap {
    app_version: String,
    system_language: String,
    config: Config,
    config_path: PathBuf,
    default_launch: LaunchOptions,
    definitions: Vec<settings::Definition>,
    presets: Vec<settings::PresetInfo>,
    notice: Option<String>,
    safe_start_pending: bool,
}

#[tauri::command]
fn bootstrap(state: State<'_, Launcher>) -> Bootstrap {
    let (config, notice) = match Config::load(&state.base) {
        Ok(config) => (config, None),
        Err(error) => (Config::initial(&state.base), Some(format!("{error:#}"))),
    };
    Bootstrap {
        app_version: updater::CURRENT_VERSION.to_owned(),
        system_language: config::detect_windows_language().to_owned(),
        config,
        config_path: state.base.join("launcher-config.json"),
        default_launch: LaunchOptions::default(),
        definitions: settings::definitions(),
        presets: settings::presets(),
        notice,
        safe_start_pending: process::safe_start_pending(&state.base),
    }
}

#[tauri::command]
fn safe_start_status(state: State<'_, Launcher>) -> bool {
    process::safe_start_pending(&state.base)
}

#[tauri::command]
fn clear_safe_start(state: State<'_, Launcher>) -> Reply<bool> {
    reply(process::clear_safe_start(&state.base).map_err(anyhow::Error::msg).map(|()| false))
}

#[tauri::command]
fn hardware_info() -> hardware::Hardware {
    hardware::detect()
}

#[tauri::command]
fn vram_preflight() -> Option<hardware::VramPreflight> {
    hardware::query_vram_preflight()
}

#[tauri::command]
fn check_path(key: String, path: PathBuf) -> Reply<String> {
    reply(validate_path(&key, &path).map(|()| {
        if key == "gameDir" {
            config::resolve_game_dir(&path)
                .unwrap_or(path)
                .to_string_lossy()
                .into_owned()
        } else {
            path.to_string_lossy().into_owned()
        }
    }))
}

#[tauri::command]
fn save_config(state: State<'_, Launcher>, config: Config) -> Reply<()> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config.save(&state.base))
}

#[tauri::command]
fn load_settings(state: State<'_, Launcher>, data_dir: PathBuf) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::load(&dir)))
}

#[tauri::command]
fn save_settings(state: State<'_, Launcher>, data_dir: PathBuf, changes: Values) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::save(&dir, &changes)))
}

#[tauri::command]
fn load_visual_tuning(
    state: State<'_, Launcher>,
    data_dir: PathBuf,
) -> Reply<settings::VisualTuningDto> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::load_visual_tuning(&dir)))
}

#[tauri::command]
fn save_visual_tuning(
    state: State<'_, Launcher>,
    data_dir: PathBuf,
    tuning: settings::VisualTuningDto,
) -> Reply<settings::VisualTuningDto> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::save_visual_tuning(&dir, tuning)))
}

#[tauri::command]
fn reset_visual_tuning(
    state: State<'_, Launcher>,
    data_dir: PathBuf,
) -> Reply<settings::VisualTuningDto> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::reset_visual_tuning(&dir)))
}

#[tauri::command]
fn apply_quality_preset(
    state: State<'_, Launcher>,
    data_dir: PathBuf,
    preset: String,
) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| {
        let changes = settings::preset_changes(&preset)?;
        settings::save(&dir, &changes)
    }))
}

#[tauri::command]
fn consume_launcher_sync(
    state: State<'_, Launcher>,
    data_dir: PathBuf,
) -> Reply<Option<settings::LauncherSyncPayload>> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::consume_launcher_sync(&dir)))
}

#[tauri::command]
fn audit_settings_ini(
    state: State<'_, Launcher>,
    data_dir: PathBuf,
    console: String,
    resolution: String,
) -> Reply<settings::SettingsAuditReport> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| {
        settings::audit_settings_ini(&dir, &console, &resolution)
    }))
}

#[tauri::command]
fn sanitize_settings_ini(
    state: State<'_, Launcher>,
    data_dir: PathBuf,
    console: String,
    resolution: String,
) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| {
        settings::sanitize_settings_ini(&dir, &console, &resolution)
    }))
}

#[tauri::command]
fn load_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
) -> Reply<bindings::BindingsPayload> {
    let _lock = state.settings_io.lock().unwrap();
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::load(&target))
}

#[tauri::command]
fn save_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
    bindings: bindings::Bindings,
) -> Reply<bindings::BindingsPayload> {
    let _lock = state.settings_io.lock().unwrap();
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::save(&target, bindings))
}

#[tauri::command]
fn reset_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
) -> Reply<bindings::BindingsPayload> {
    let _lock = state.settings_io.lock().unwrap();
    let target = bindings::resolve_path(&bindings_path, &game_dir, &state.base);
    reply(bindings::save(&target, bindings::Bindings::default()))
}

#[tauri::command]
fn start_process(
    app: AppHandle,
    state: State<'_, Launcher>,
    config: Config,
    kind: process::Kind,
    changes: Values,
) -> Reply<()> {
    let _operation = state
        .operations
        .try_lock()
        .map_err(|_| "Runtime installation is in progress".to_owned())?;
    let _settings = state.settings_io.lock().unwrap();
    reply(state.runner.start(app, &state.base, config, kind, changes))
}

#[tauri::command]
fn stop_process(state: State<'_, Launcher>) -> Reply<()> {
    reply(state.runner.stop())
}

#[tauri::command]
async fn runtime_status(larp_exe: PathBuf) -> Reply<Vec<runtimes::Status>> {
    async_runtime::spawn_blocking(move || {
        let root = process::runtime_dir(&larp_exe).ok();
        runtimes::list(root.as_deref())
    })
    .await
    .map_err(|error| error.to_string())
}

fn runtime_operation(
    state: &Launcher,
    exe: &Path,
    action: impl FnOnce(&Path) -> Result<()>,
) -> Result<Vec<runtimes::Status>> {
    let _operation = state
        .operations
        .try_lock()
        .map_err(|_| anyhow::anyhow!("An installation is already in progress"))?;
    ensure!(
        !state.runner.busy(),
        "Stop the current LARP operation before installing runtimes"
    );
    let root = process::runtime_dir(exe)?;
    action(&root)?;
    Ok(runtimes::list(Some(&root)))
}

#[tauri::command]
async fn install_runtimes(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    id: Option<String>,
) -> Reply<Vec<runtimes::Status>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply(runtime_operation(&state, &larp_exe, |root| {
            runtimes::install(&app, root, id.as_deref())
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn import_runtime(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    id: String,
    files: Vec<PathBuf>,
) -> Reply<Vec<runtimes::Status>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply(runtime_operation(&state, &larp_exe, |root| {
            runtimes::import(&app, root, &id, &files)
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn check_update(larp_exe: Option<PathBuf>) -> Reply<updater::UpdateInfo> {
    async_runtime::spawn_blocking(move || Ok(updater::check(larp_exe.as_deref())))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn install_update(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    target: Option<updater::UpdateTarget>,
) -> Reply<updater::UpdateInfo> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply((|| {
            let _operation = state
                .operations
                .try_lock()
                .map_err(|_| anyhow::anyhow!("Another installation or update is already in progress"))?;
            ensure!(
                !state.runner.busy(),
                "Stop BTA6 before installing an update"
            );
            updater::install_target(&app, &state.base, &larp_exe, target.unwrap_or_default())
        })())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Community links the launcher may open. Only these fixed URLs are accepted.
const COMMUNITY_LINKS: &[(&str, &str)] = &[
    ("bta6-community", "https://github.com/Bizarelli22/Bizarelli-tunga-automoveis-BTA6"),
    ("bta6-releases", "https://github.com/Bizarelli22/Bizarelli-tunga-automoveis-BTA6/releases"),
    ("bta6-livepix", "https://livepix.gg/bizarelli"),
    ("nvidia-driver", "https://www.nvidia.com/en-us/geforce/drivers/"),
    ("amd-driver", "https://www.amd.com/en/support"),
];

/// The folder `vodka.exe` runs from (its runtimes, the MFG ini), or the
/// launcher's own folder when vodka.exe is not chosen yet.
fn runtime_root(state: &Launcher, config: &Config) -> PathBuf {
    process::runtime_dir(&config.paths.larp_exe).unwrap_or_else(|_| state.base.clone())
}

#[tauri::command]
async fn pc_checks(state: State<'_, Launcher>, config: Config, console: String, texture: String) -> Reply<Vec<pcsetup::Check>> {
    let root = runtime_root(&state, &config);
    async_runtime::spawn_blocking(move || pcsetup::run_checks(&config, &root, &console, &texture))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn pc_fix(state: State<'_, Launcher>, config: Config, id: String) -> Reply<String> {
    let root = runtime_root(&state, &config);
    let result = async_runtime::spawn_blocking(move || pcsetup::apply(&id, &config, &root))
        .await
        .map_err(|error| error.to_string())?;
    reply(result)
}

#[tauri::command]
fn find_saves(data_dir: PathBuf, extra: Option<PathBuf>) -> Vec<pcsetup::SaveSource> {
    pcsetup::find_saves(&data_dir, extra.as_deref())
}

#[tauri::command]
fn import_saves(state: State<'_, Launcher>, source: PathBuf, data_dir: PathBuf) -> Reply<String> {
    let _settings = state.settings_io.lock().unwrap();
    reply(pcsetup::import_saves(&source, &data_dir))
}

#[tauri::command]
fn snapshot_saves(state: State<'_, Launcher>, data_dir: PathBuf) -> Reply<String> {
    let _settings = state.settings_io.lock().unwrap();
    reply(pcsetup::snapshot_saves(&data_dir, &state.base.join("backups")))
}

#[tauri::command]
fn list_save_snapshots(state: State<'_, Launcher>) -> Vec<pcsetup::SaveSnapshot> {
    pcsetup::list_save_snapshots(&state.base.join("backups"))
}

#[tauri::command]
fn restore_save_snapshot(state: State<'_, Launcher>, snapshot: PathBuf, data_dir: PathBuf) -> Reply<String> {
    let _settings = state.settings_io.lock().unwrap();
    reply(pcsetup::restore_save_snapshot(&snapshot, &data_dir))
}

#[tauri::command]
fn open_link(name: String) -> Reply<()> {
    reply((|| {
        let url = COMMUNITY_LINKS
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, url)| *url)
            .context("Unknown link")?;
        let explorer = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .context("The Windows folder could not be located")?
            .join("explorer.exe");
        process::command(explorer)
            .arg(url)
            .spawn()
            .context("Opening the link in your browser")?;
        Ok(())
    })())
}

#[tauri::command]
fn open_logs(state: State<'_, Launcher>) -> Reply<()> {
    reply((|| {
        let logs = state.base.join("logs");
        fs::create_dir_all(&logs).context("Creating the logs folder")?;
        let explorer = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .context("The Windows folder could not be located")?
            .join("explorer.exe");
        process::command(explorer)
            .arg(logs)
            .spawn()
            .context("Opening the logs folder")?;
        Ok(())
    })())
}

#[tauri::command]
fn list_mods(state: State<'_, Launcher>, config: Config) -> Vec<mods::ModEntry> {
    let root = runtime_root(&state, &config);
    mods::list(&root, config.launch.ultrawide, &config.paths.shader_replace)
}

#[tauri::command]
fn toggle_mod(state: State<'_, Launcher>, config: Config, id: String) -> Reply<bool> {
    let root = runtime_root(&state, &config);
    reply(mods::toggle(&root, &id))
}

#[tauri::command]
fn load_qol_config(state: State<'_, Launcher>, config: Config) -> mods::QolConfig {
    let root = runtime_root(&state, &config);
    mods::load_qol_config(&root)
}

#[tauri::command]
fn save_qol_config(
    state: State<'_, Launcher>,
    config: Config,
    qol: mods::QolConfig,
) -> Reply<mods::QolConfig> {
    let root = runtime_root(&state, &config);
    reply(mods::save_qol_config(&root, qol))
}

#[tauri::command]
fn open_mods_dir(state: State<'_, Launcher>, config: Config) -> Reply<String> {
    let root = runtime_root(&state, &config);
    reply(mods::ensure_mods_dir(&root).and_then(|dir| {
        let explorer = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .context("The Windows folder could not be located")?
            .join("explorer.exe");
        process::command(explorer)
            .arg(&dir)
            .spawn()
            .context("Opening the mods folder")?;
        Ok(dir.display().to_string())
    }))
}

#[tauri::command]
async fn zip_logs(state: State<'_, Launcher>, config: Config) -> Reply<String> {
    let root = runtime_root(&state, &config);
    let base = state.base.clone();
    let result = async_runtime::spawn_blocking(move || report::zip_logs(&base, &root, &config))
        .await
        .map_err(|error| error.to_string())?;
    reply(result.map(|path| path.display().to_string()))
}

#[tauri::command]
async fn scan_pc_optimizer() -> Reply<optimizer::OptimizePlan> {
    async_runtime::spawn_blocking(optimizer::scan)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn apply_pc_optimizer(actions: Vec<optimizer::OptimizeAction>) -> Reply<optimizer::OptimizeOutcome> {
    async_runtime::spawn_blocking(move || optimizer::apply(&actions))
        .await
        .map_err(|error| error.to_string())
        .and_then(reply)
}

#[tauri::command]
fn restore_pc_optimizer() -> usize {
    optimizer::restore_all()
}

#[tauri::command]
async fn auto_optimize_for_play(close_images: Vec<String>) -> Reply<optimizer::OptimizeOutcome> {
    async_runtime::spawn_blocking(move || optimizer::auto_optimize_for_play(&close_images))
        .await
        .map_err(|error| error.to_string())
        .and_then(reply)
}

#[tauri::command]
async fn warm_cache_prefetch(state: State<'_, Launcher>, config: Config) -> Reply<optimizer::PrefetchReport> {
    let root = runtime_root(&state, &config);
    let exe = config.paths.larp_exe.clone();
    let cache = config.paths.cache_dir.clone();
    let sr = pcsetup::resolve_shader_replace_dir(&config, &root);
    async_runtime::spawn_blocking(move || optimizer::warm_cache_prefetch(&exe, &cache, sr.as_deref()))
        .await
        .map_err(|error| error.to_string())
}

/// The build's identity (`build.rs`), kept in the executable as
/// `VODKA-BUILD-ID:<id>;` for scripts/build-release.ps1 to check.
#[used]
static BUILD_ID: &str = concat!("BTA6-LAUNCHER-BUILD-ID:", env!("VODKA_BUILD_ID"), ";");

/// Returns WebView2 browser arguments that disable Chromium's hardware GPU
/// compositor so `BizasLauncher.exe` holds ~0 MB of dedicated VRAM while open
/// or minimized behind `bta6.exe` (reclaiming ~324 MB on 8 GB GPUs).
/// Opt-out via `BTA6_LAUNCHER_GPU=1`.
#[cfg(any(windows, test))]
fn webview_vram_free_args(gpu_opt_in: Option<&str>) -> Option<&'static str> {
    if gpu_opt_in.is_some_and(|v| {
        let t = v.trim();
        t == "1" || t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("on")
    }) {
        None
    } else {
        Some("--disable-gpu --disable-gpu-compositing")
    }
}

#[cfg(test)]
mod webview_vram_tests {
    use super::webview_vram_free_args;

    #[test]
    fn defaults_to_software_compositor_and_respects_opt_out() {
        assert_eq!(
            webview_vram_free_args(None),
            Some("--disable-gpu --disable-gpu-compositing")
        );
        assert_eq!(
            webview_vram_free_args(Some("0")),
            Some("--disable-gpu --disable-gpu-compositing")
        );
        assert_eq!(webview_vram_free_args(Some("1")), None);
        assert_eq!(webview_vram_free_args(Some("true")), None);
        assert_eq!(webview_vram_free_args(Some("ON")), None);
    }
}

fn main() {
    std::hint::black_box(BUILD_ID);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            updater::cleanup_old_launcher();
            // Always run portable beside BizasLauncher.exe so cache/config/saves stay self-contained.
            let base = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(Path::to_owned))
                .unwrap_or_else(|| app.path().app_config_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let webview_data = base.join("webview");
            fs::create_dir_all(&webview_data)?;
            let cache_dir = Config::load(&base)
                .ok()
                .map(|cfg| cfg.paths.cache_dir)
                .filter(|dir| !dir.as_os_str().is_empty())
                .unwrap_or_else(|| base.join("cache"));
            process::check_version_change(&base, &cache_dir, updater::CURRENT_VERSION);
            app.manage(Launcher {
                base,
                operations: Arc::default(),
                settings_io: Arc::default(),
                runner: process::Runner::default(),
            });
            let window = &app.config().app.windows[0];
            let mut builder = tauri::WebviewWindowBuilder::from_config(app, window)?
                .data_directory(webview_data);
            #[cfg(windows)]
            if let Some(args) =
                webview_vram_free_args(std::env::var("BTA6_LAUNCHER_GPU").ok().as_deref())
            {
                builder = builder.additional_browser_args(args);
            }
            builder.build()?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::CloseRequested { .. }) {
                let _ = optimizer::restore_all();
                let _ = window.state::<Launcher>().runner.stop();
            }
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            safe_start_status,
            clear_safe_start,
            hardware_info,
            vram_preflight,
            check_path,
            save_config,
            load_settings,
            save_settings,
            load_visual_tuning,
            save_visual_tuning,
            reset_visual_tuning,
            apply_quality_preset,
            consume_launcher_sync,
            audit_settings_ini,
            sanitize_settings_ini,
            load_bindings,
            save_bindings,
            reset_bindings,
            start_process,
            stop_process,
            runtime_status,
            install_runtimes,
            import_runtime,
            check_update,
            install_update,
            open_logs,
            zip_logs,
            scan_pc_optimizer,
            apply_pc_optimizer,
            restore_pc_optimizer,
            auto_optimize_for_play,
            warm_cache_prefetch,
            open_link,
            pc_checks,
            pc_fix,
            find_saves,
            import_saves,
            snapshot_saves,
            list_save_snapshots,
            restore_save_snapshot,
            list_mods,
            toggle_mod,
            load_qol_config,
            save_qol_config,
            open_mods_dir,
        ])
        .run(tauri::generate_context!())
        .expect("Biza's Launcher failed to start");
}
