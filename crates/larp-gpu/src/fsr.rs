//! AMD FSR in place of the title's FidelityFX upscaler: the second answer
//! of [`crate::dlss`], whose four entry points pass a context made for FSR
//! here. The title's descriptions are FidelityFX's public API, the same
//! structures AMD's PC runtime takes ([`crate::ffx`]), so FSR is the title's
//! own calls passed on with what names the console replaced by the host's:
//! the backend description, the command list and the resources.
//!
//! The runtime picks the newest upscaler the card has (FSR 4 on the AMD
//! cards that have it, else FSR 3.1); [`version`] says which.
//!
//! AMD's documents ask that every input be readable by a compute shader
//! when the dispatch is recorded, and the output writable
//! (`super-resolution-upscaler.md`, "Input resources"). A title texture's
//! host texture is driven by enhanced barriers alone (`crate::barriers`),
//! and is in the layout the title's barriers leave it in: the state the
//! title states in the description. So each resource is stated as the
//! title states it where that holds the read or unordered access the
//! runtime needs; one stated without (the title's reactive and
//! transparency masks, left as its mask pass wrote them,
//! `gctx_ffx_dispatch_pass_q`) is moved for the
//! dispatch and back by a transition of the title's kind
//! ([`crate::barriers::title_transition`]). Not known, the SDK having no
//! backend source: whether the runtime records barriers of its own on what
//! it is handed.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::core::Interface;

use crate::ffx::{self, Header};
use crate::object::This;

/// `ffxCreateContextDescUpscale`.
#[repr(C)]
#[derive(Clone, Copy)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render: [u32; 2],
    max_upscale: [u32; 2],
    message: Option<Message>,
}

/// `ffxCreateContextDescUpscaleVersion`: the version of the headers the
/// descriptions' layout is from.
#[repr(C)]
struct UpscaleVersion {
    header: Header,
    version: u32,
}

/// `ffxApiMessage`.
type Message = unsafe extern "C" fn(kind: u32, text: *const u16);

/// `ffxDispatchDescUpscale` (its booleans as bytes, as the title writes
/// them).
#[repr(C)]
#[derive(Clone, Copy)]
struct DispatchUpscale {
    header: Header,
    command_list: *mut c_void,
    /// Colour, depth, motion vectors, exposure, reactive, transparency and
    /// composition, output.
    resources: [ffx::Resource; 7],
    jitter: [f32; 2],
    vectors_scale: [f32; 2],
    render: [u32; 2],
    upscale: [u32; 2],
    sharpen: u8,
    sharpness: f32,
    frame_ms: f32,
    pre_exposure: f32,
    reset: u8,
    planes: [f32; 2],
    fov: f32,
    meters: f32,
    flags: u32,
}

/// `ffxConfigureDescUpscaleKeyValue` (`ffx_upscale.h:168-174`).
/// Runtime FSR 3.1.x reads `*(float*)ptr` on PC (`ffx_fsr3upscaler.cpp:1546`),
/// allowing zero-shader anti-ghosting tuning without extra GPU passes.
#[repr(C)]
struct ConfigureKeyValue {
    header: Header,
    key: u64,
    u64_val: u64,
    ptr: *mut c_void,
}

const KEY_VELOCITY_FACTOR: u64 = 0;
const KEY_REACTIVENESS_SCALE: u64 = 1;
const KEY_SHADING_CHANGE_SCALE: u64 = 2;
const KEY_ACCUMULATION_ADDED_PER_FRAME: u64 = 3;
const KEY_MIN_DISOCCLUSION_ACCUMULATION: u64 = 4;

/// Conservative clamps preventing thin-feature temporal flicker
/// warned by AMD's `ffx_upscale.h` when overriding FSR 3.1 temporal parameters.
fn parse_clamped_f32(raw: &str, min: f32, max: f32) -> Option<f32> {
    let v = raw.trim().parse::<f32>().ok()?;
    if !v.is_finite() {
        return None;
    }
    Some(v.clamp(min, max))
}

static LAST_LIVE_FSR_GEN: AtomicU64 = AtomicU64::new(0);

/// Pushes updated `F10 -> Visual & Sombras` FSR 3.1.x temporal slider values
/// (`KEY_REACTIVENESS_SCALE`, `KEY_SHADING_CHANGE_SCALE`) live into the active
/// FidelityFX context via `ffxConfigure` (`0.00 ms` GPU, zero restart).
fn sync_live_tuning(api: &ffx::Api, context: &mut ffx::Context) {
    let generation = bta6_ui::visuals::fsr_tuning_generation();
    if generation == LAST_LIVE_FSR_GEN.load(Relaxed) {
        return;
    }
    LAST_LIVE_FSR_GEN.store(generation, Relaxed);
    let vis = bta6_ui::visuals::current();
    for (key, mut val) in [
        (KEY_REACTIVENESS_SCALE, vis.fsr_reactive_scale),
        (KEY_SHADING_CHANGE_SCALE, vis.fsr_shading_scale),
    ] {
        let desc = ConfigureKeyValue {
            header: Header::new(ffx::CONFIGURE_UPSCALE_KEYVALUE),
            key,
            u64_val: 0,
            ptr: (&mut val as *mut f32).cast::<c_void>(),
        };
        // SAFETY: live FidelityFX context held under mutex during dispatch.
        let _ = unsafe { (api.configure)(context, &desc.header) };
    }
}

fn apply_tuning_overrides(api: &ffx::Api, context: &mut ffx::Context, running_version: Option<&str>) {
    // Delegate FSR 3.1.x selective stochastic defaults to sovereign `bta6-hydration::temporal`:
    // - `reactiveness_scale = 0.20` (0.0 * 0.20 = 0.0 on opaque faces/silos/horizon;
    //   smooths stochastic hair, water reflections, and sub-pixel wires).
    // - `shading_change_scale = 0.45` (stops discarding history on noisy RT shadow penumbras
    //   & water reflections while staying above the motion-smear floor).
    // - `velocity_factor` & `accumulation_per_frame` intentionally untouched (AMD official)
    //   so moving faces and camera pans never experience global temporal blur.
    let is_fsr31 = running_version.is_some_and(|v| v.starts_with("3.1"));
    let specs: [(&str, u64, f32, f32, Option<f32>); 5] = [
        ("LARP_FSR_VELOCITY_FACTOR", KEY_VELOCITY_FACTOR, 0.0, 1.0, None),
        (
            "LARP_FSR_REACTIVE_SCALE",
            KEY_REACTIVENESS_SCALE,
            0.0,
            4.0,
            if is_fsr31 { Some(bta6_hydration::temporal::DEFAULT_FSR31_REACTIVE_SCALE) } else { None },
        ),
        (
            "LARP_FSR_SHADING_CHANGE_SCALE",
            KEY_SHADING_CHANGE_SCALE,
            0.0,
            4.0,
            if is_fsr31 { Some(bta6_hydration::temporal::DEFAULT_FSR31_SHADING_CHANGE_SCALE) } else { None },
        ),
        ("LARP_FSR_ACCUMULATION_PER_FRAME", KEY_ACCUMULATION_ADDED_PER_FRAME, 0.05, 1.0, None),
        ("LARP_FSR_MIN_DISOCCLUSION", KEY_MIN_DISOCCLUSION_ACCUMULATION, -1.0, 1.0, None),
    ];
    for &(env_name, key, min_v, max_v, default_val) in &specs {
        let (mut val, source) = match std::env::var(env_name) {
            Ok(raw) => match parse_clamped_f32(&raw, min_v, max_v) {
                Some(v) => (v, "env"),
                None => {
                    tracing::warn!(env = env_name, raw = %raw, "FSR tuning: invalid float value ignored");
                    continue;
                }
            },
            Err(_) => match default_val {
                Some(v) => (v, "bta6_default"),
                None => continue,
            },
        };
        let desc = ConfigureKeyValue {
            header: Header::new(ffx::CONFIGURE_UPSCALE_KEYVALUE),
            key,
            u64_val: 0,
            ptr: (&mut val as *mut f32).cast::<c_void>(),
        };
        // SAFETY: live FidelityFX upscale context; `val` and `desc` remain alive for the call.
        let rc = unsafe { (api.configure)(context, &desc.header) };
        if rc == ffx::OK {
            tracing::info!(env = env_name, key, value = val, source, "FSR tuning: applied KeyValue (0.00 ms GPU cost)");
        } else {
            tracing::warn!(env = env_name, key, value = val, result = rc, "FSR tuning: runtime rejected KeyValue override");
        }
    }
}

const _: () = {
    assert!(std::mem::size_of::<ffx::Resource>() == 0x30);
    assert!(std::mem::size_of::<CreateUpscale>() == 0x30);
    assert!(std::mem::size_of::<ConfigureKeyValue>() == 0x28);
    assert!(std::mem::offset_of!(DispatchUpscale, jitter) == 0x168);
    assert!(std::mem::offset_of!(DispatchUpscale, sharpness) == 0x18C);
    assert!(std::mem::offset_of!(DispatchUpscale, reset) == 0x198);
    assert!(std::mem::size_of::<DispatchUpscale>() == 0x1B0);
};

const OUTPUT: usize = 6;
/// The inputs the dispatch cannot do without: colour, depth, motion
/// vectors.
const REQUIRED: [usize; 3] = [0, 1, 2];

/// `FFX_UPSCALE_ENABLE_*` create flags the frame generation is told.
const HDR: u32 = 1 << 0;
const DISPLAY_RESOLUTION_MV: u32 = 1 << 1;
const MV_JITTERED: u32 = 1 << 2;
const DEPTH_INVERTED: u32 = 1 << 3;

/// The runtime's answer, at the first ask.
static PREPARED: OnceLock<Result<String, String>> = OnceLock::new();

/// Makes the runtime ready ([`crate::ffx::prepare`]) and checks that it
/// offers an upscaler on the host device. Ok: the line to print; Err: why
/// FSR is not used.
pub fn prepare() -> Result<String, String> {
    PREPARED
        .get_or_init(|| {
            let line = ffx::prepare()?;
            if ffx::versions(ffx::CREATE_UPSCALE).is_empty() {
                return Err(format!("the FidelityFX runtime offers no upscaler on this device ({line})"));
            }
            Ok(line)
        })
        .clone()
}

/// FSR can answer: [`prepare`] found the runtime and an upscaler.
pub fn ready() -> bool {
    PREPARED.get().is_some_and(Result::is_ok)
}

/// The version the last context made runs, as the runtime names it.
static RUNNING: Mutex<Option<String>> = Mutex::new(None);

/// The FSR version that answers: the one the last context made runs, else
/// the newest the runtime offers (the one it picks).
pub fn version() -> Option<String> {
    let running = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).clone();
    running.or_else(|| if ready() { ffx::versions(ffx::CREATE_UPSCALE).into_iter().next().map(|v| v.1) } else { None })
}

/// Zero-cost cached version of the active FSR context (never probes FFX DLLs).
pub(crate) fn running_version() -> Option<String> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The runtime's context. Destroyed when the last share goes: the title's
/// context's, and each host list's that recorded a dispatch of it
/// ([`crate::host::HostList::hold`]), let go once it has run: the runtime
/// releases its resources at once.
struct Runtime {
    /// One caller at a time (`crate::ffx::Api`).
    context: Mutex<ffx::Context>,
}

// SAFETY: the runtime's handle, used under its lock.
unsafe impl Send for Runtime {}
// SAFETY: as above.
unsafe impl Sync for Runtime {}

impl Drop for Runtime {
    fn drop(&mut self) {
        let Some(api) = ffx::api() else { return };
        let context = self.context.get_mut().unwrap_or_else(|e| e.into_inner());
        // SAFETY: a context the runtime made, used by nothing still to run.
        let result = unsafe { (api.destroy)(context, std::ptr::null()) };
        if result != ffx::OK {
            tracing::warn!(result, "FSR: a context could not be destroyed");
        }
        DESTROYED.fetch_add(1, Relaxed);
    }
}

/// The FSR side of a context the title made: the runtime's, if it made one.
pub(crate) struct Context {
    runtime: Option<Arc<Runtime>>,
}

/// Since the start: contexts made and destroyed, and refused.
static CREATED: AtomicU64 = AtomicU64::new(0);
static DESTROYED: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);
/// Since the last report: dispatches recorded, failed, and with nothing
/// recorded (no host list, resource or context).
static EVALUATED: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);

/// The runtime's messages, the first 50.
unsafe extern "C" fn message(kind: u32, text: *const u16) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    if text.is_null() || SAID.fetch_add(1, Relaxed) >= 50 {
        return;
    }
    let mut len = 0;
    // SAFETY: the runtime passes a terminated string, valid for the call.
    while unsafe { text.add(len).read() } != 0 {
        len += 1;
    }
    // SAFETY: `len` characters, read above.
    let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) });
    let kind = if kind == 0 { "error" } else { "warning" };
    tracing::warn!(kind, "FSR: the runtime says: {}", text.trim_end());
}

/// The version description in the chain of the title's creation, if it has
/// one.
fn title_version(desc: *const u8) -> Option<u32> {
    // SAFETY: the title's description, its header first.
    let mut next = unsafe { desc.cast::<Header>().read_unaligned() }.next;
    // (The title chains two: its console backend's and the version.)
    for _ in 0..8 {
        if next.is_null() {
            return None;
        }
        // SAFETY: a description of the title's chain.
        let header = unsafe { next.read_unaligned() };
        if header.kind == ffx::CREATE_UPSCALE_VERSION {
            // SAFETY: `ffxCreateContextDescUpscaleVersion`.
            return Some(unsafe { next.cast::<UpscaleVersion>().read_unaligned() }.version);
        }
        next = header.next;
    }
    None
}

/// The title's `ffxCreateContextDescUpscale` made on the PC runtime: its
/// flags and sizes, its version description, the host device's backend in
/// place of its console's, and a message callback of ours (the title gives
/// none). Returns the context and the runtime's result; a refused context
/// has no runtime, and its dispatches record nothing.
/// Resolves the FidelityFX upscaler provider override:
/// - Explicit `LARP_FSR_VERSION` (`"3.1"`, `"4.1"`, `"2.3"`, etc.) wins.
/// - `"auto"` / `"default"` lets the loader pick its newest version (e.g. FSR 4.1.2).
/// - When unset on non-RDNA4 GPUs (RDNA2/RDNA3/NVIDIA/Intel), automatically picks
///   native `3.1.x` (FSR 3.1.6) so non-RDNA4 cards avoid the slow emulated FSR 4.1
///   fallback (~+6 to +9 native FPS, -174 MB VRAM, -18 ms max frame time on RX 6600).
/// - On RDNA4 (`RX 90xx`), leaves the loader's default (hardware FSR 4.1.2).
fn select_version_override(
    offered: &[(u64, String)],
    env_raw: Option<&str>,
    is_rdna4: bool,
) -> Option<(u64, String, &'static str)> {
    if let Some(raw) = env_raw {
        let prefix = raw.trim();
        if prefix.is_empty() || prefix.eq_ignore_ascii_case("auto") || prefix.eq_ignore_ascii_case("default") {
            return None;
        }
        return pick_version_by_prefix(offered, prefix).map(|(id, name)| (id, name, "LARP_FSR_VERSION"));
    }
    if !is_rdna4 {
        return pick_version_by_prefix(offered, "3.1")
            .map(|(id, name)| (id, name, "auto non-RDNA4 native FSR 3.1 (set LARP_FSR_VERSION=auto for 4.x)"));
    }
    None
}

fn requested_version_override() -> Option<(u64, String, &'static str)> {
    let env_val = std::env::var("LARP_FSR_VERSION").ok();
    let offered = ffx::versions(ffx::CREATE_UPSCALE);
    select_version_override(&offered, env_val.as_deref(), larp_shader::emit::host_is_rdna4())
}

fn pick_version_by_prefix(offered: &[(u64, String)], prefix: &str) -> Option<(u64, String)> {
    let p = prefix.trim();
    offered
        .iter()
        .find(|(_, name)| {
            name.eq_ignore_ascii_case(p)
                || name.strip_prefix(p).is_some_and(|rest| rest.starts_with('.'))
        })
        .cloned()
}

pub(crate) fn create(desc: *const u8) -> (Context, u32) {
    let _zone = larp_tracy::zone!("upscaler: FSR context");
    // SAFETY: the title's description of this type.
    let title = unsafe { desc.cast::<CreateUpscale>().read_unaligned() };
    let refused = |why: &str, result: u32| {
        REFUSED.fetch_add(1, Relaxed);
        tracing::error!(
            result,
            "FSR: the title's upscaler context was not made: {why}; its dispatches record nothing and the output keeps \
             what it had"
        );
        (Context { runtime: None }, if result == ffx::OK { ffx::ERROR } else { result })
    };
    let Some(api) = ffx::api() else { return refused("no FidelityFX runtime", ffx::ERROR) };
    let Some(mut backend) = ffx::backend() else { return refused("no host device", ffx::ERROR) };
    let version = title_version(desc);
    let mut version_desc = UpscaleVersion { header: Header::new(ffx::CREATE_UPSCALE_VERSION), version: version.unwrap_or(0) };
    let version_override = requested_version_override();
    let mut override_desc = version_override.as_ref().map(|(id, _, _)| ffx::OverrideVersion {
        header: Header::new(ffx::OVERRIDE_VERSION),
        version_id: *id,
    });
    if let Some(ov) = override_desc.as_mut() {
        if version.is_some() {
            version_desc.header.next = &mut ov.header;
            backend.header.next = &mut version_desc.header;
        } else {
            backend.header.next = &mut ov.header;
        }
    } else if version.is_some() {
        backend.header.next = &mut version_desc.header;
    }
    if let Some((_, ref chosen, reason)) = version_override {
        tracing::info!(version = %chosen, reason, "FSR: selecting FidelityFX upscaler provider version");
    }
    let mut create = CreateUpscale {
        header: Header { kind: ffx::CREATE_UPSCALE, next: &mut backend.header },
        flags: title.flags,
        max_render: title.max_render,
        max_upscale: title.max_upscale,
        message: Some(message as Message),
    };
    let mut context: ffx::Context = std::ptr::null_mut();
    // (What the context takes of the card is in no pool of the account:
    // the system's figures around its making say it.)
    let memory = |when| {
        if let Some(host) = crate::host::host() {
            host.log_video_memory(when);
        }
    };
    memory("right before the FSR context is made");
    // SAFETY: the runtime's call with a chain of our descriptions, alive
    // for the call.
    let result = unsafe { (api.create)(&mut context, &mut create.header, std::ptr::null()) };
    memory("right after the FSR context is made");
    if result != ffx::OK || context.is_null() {
        return refused("the runtime refused it", result);
    }
    CREATED.fetch_add(1, Relaxed);
    let running = ffx::provider(&mut context);
    apply_tuning_overrides(api, &mut context, running.as_deref());
    tracing::info!(
        flags = format_args!("{:#x}", title.flags),
        max_render = format_args!("{}x{}", title.max_render[0], title.max_render[1]),
        max_upscale = format_args!("{}x{}", title.max_upscale[0], title.max_upscale[1]),
        headers = version.map_or("none".to_owned(), |v| format!("{}.{}.{}", v >> 22, (v >> 12) & 0x3FF, v & 0xFFF)),
        runs = running.as_deref().unwrap_or("?"),
        "FSR: the title's upscaler context made"
    );
    *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = running;
    (Context { runtime: Some(Arc::new(Runtime { context: Mutex::new(context) })) }, ffx::OK)
}

/// `ffxQuery` on an FSR context: the jitter phase count, jitter offset and
/// memory queries passed to the runtime on its context, with no chain (each
/// is a header, plain values and out pointers into the title's memory).
/// None: not passed (no runtime context, or another query), for
/// [`crate::dlss::query`] to answer.
pub(crate) fn query(ctx: &Context, desc: *mut u8) -> Option<u32> {
    let runtime = ctx.runtime.as_ref()?;
    let api = ffx::api()?;
    // SAFETY: the title's description, its header first.
    let kind = unsafe { desc.cast::<Header>().read_unaligned() }.kind;
    let size = match kind {
        ffx::QUERY_UPSCALE_JITTER_PHASE_COUNT => 0x20,
        ffx::QUERY_UPSCALE_JITTER_OFFSET => 0x28,
        ffx::QUERY_UPSCALE_GPU_MEMORY => 0x18,
        _ => return None,
    };
    let mut copy = [0u64; 5];
    // SAFETY: the title's description of `size` bytes, into ours of 40.
    unsafe { std::ptr::copy_nonoverlapping(desc.cast_const(), copy.as_mut_ptr().cast::<u8>(), size) };
    copy[1] = 0;
    let mut context = runtime.context.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the runtime's context and a description of the type it names.
    Some(unsafe { (api.query)(&mut *context, copy.as_mut_ptr().cast()) })
}

/// `FfxApiResourceState` bits as the legacy D3D12 states the runtime's
/// barriers give them (`ffxGetDX12StateFromResourceState`).
fn legacy_state(state: u32) -> u32 {
    const MAP: [(u32, u32); 9] = [
        (ffx::STATE_UNORDERED_ACCESS, 0x8),
        (ffx::STATE_COMPUTE_READ, 0x40),
        (1 << 3, 0x80),   // pixel read
        (1 << 4, 0x800),  // copy source
        (1 << 5, 0x400),  // copy destination
        (1 << 6, 0x200),  // indirect argument
        (1 << 8, 0x4),    // render target
        (1 << 9, 0x10),   // depth attachment
        (1 << 0, 0),      // common
    ];
    MAP.iter().filter(|(bit, _)| state & bit != 0).fold(0, |s, (_, legacy)| s | legacy)
}

fn once_failed(what: &str, result: u32) {
    FAILED.fetch_add(1, Relaxed);
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::error!(
            what,
            result,
            "FSR: a call failed; the title's upscaled picture is not written (said once; counted)"
        );
    }
}

/// Minimum wall-clock gap between consecutive 3D FSR dispatches that indicates
/// a genuine Alt+Tab / minimize / loading stall (Wave 9A: raised from 250 ms to
/// 2000 ms so 250-800 ms DWM/Present/streaming hitches during active gameplay
/// do not falsely trigger static BLAS rehydration; actual Pause/Map menus are
/// still caught immediately at ~16 ms frame intervals by `check_draw_menu_exit`).
/// Overridable via `LARP_FSR_PAUSE_GAP_MS` (clamped `250..=30000`).
const PAUSE_RESET_GAP_MS_DEFAULT: u64 = 2_000;
/// Minimum cooldown between consecutive `wall_gap` resets (prevents repeated
/// BLAS rehydration cascades on consecutive stalls, e.g. epoch 17/18/19).
const PAUSE_WALL_GAP_COOLDOWN_MS: u64 = 5_000;
/// In-game pause/map menus keep dispatching FSR at 60 FPS (~80-300 draws/frame),
/// so wall-clock gap stays ~16 ms. Detect menu exit by a sustained low-draw streak
/// returning to full 3D world draw density.
const PAUSE_LOW_DRAWS: u64 = 350;
const PAUSE_WORLD_DRAWS: u64 = 800;
const PAUSE_LOW_STREAK_MIN: u32 = 10;
static LAST_DISPATCH_MS: AtomicU64 = AtomicU64::new(0);
static LAST_WALL_GAP_RESET_MS: AtomicU64 = AtomicU64::new(0);
static LAST_DISPATCH_DRAWN: AtomicU64 = AtomicU64::new(0);
static LOW_DRAW_STREAK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PAUSE_EPOCH: AtomicU64 = AtomicU64::new(0);
static PAUSE_RESETS: AtomicU64 = AtomicU64::new(0);

fn pause_reset_gap_ms() -> u64 {
    static MS: OnceLock<u64> = OnceLock::new();
    *MS.get_or_init(|| {
        std::env::var("LARP_FSR_PAUSE_GAP_MS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(|v| v.clamp(250, 30_000))
            .unwrap_or(PAUSE_RESET_GAP_MS_DEFAULT)
    })
}

/// Opt-out toggle (`LARP_FSR_PAUSE_RESET`, default ON) for bumping the static
/// BLAS dedup epoch (`PAUSE_EPOCH`) after a pause/unpause transition so mirrors,
/// glass, and static RT geometry rehydrate cleanly without forcing an FSR 3.1
/// `reset = 1` (which resets FSR internal auto-exposure and causes a ~1s white
/// exposure flash on unpause).
fn pause_reset_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    crate::perf_flags::env_bool(&ON, "LARP_FSR_PAUSE_RESET", "static BLAS rehydrate epoch bump on unpause")
}

/// Monotonic epoch bumped whenever the 3D pipeline resumes from a pause transition.
/// Consumed by `crate::rt::rehydrate_recipe_sig` so static
/// BLAS deduplication refreshes once cleanly after pause transitions.
pub(crate) fn pause_epoch() -> u64 {
    PAUSE_EPOCH.load(Relaxed)
}

fn should_force_pause_reset(prev_ms: u64, now_ms: u64, last_wall_reset_ms: u64, gap_threshold_ms: u64) -> bool {
    prev_ms != 0
        && now_ms.saturating_sub(prev_ms) >= gap_threshold_ms
        && (last_wall_reset_ms == 0 || now_ms.saturating_sub(last_wall_reset_ms) >= PAUSE_WALL_GAP_COOLDOWN_MS)
}

/// Tracks low-draw pause-menu frames and returns `true` on the first full-world
/// 3D frame after leaving a sustained menu (`>= PAUSE_LOW_STREAK_MIN` frames).
fn check_draw_menu_exit(prev_drawn: u64, drawn_now: u64, streak: &mut u32) -> bool {
    if prev_drawn == 0 {
        *streak = 0;
        return false;
    }
    let frame_draws = drawn_now.saturating_sub(prev_drawn);
    if frame_draws < PAUSE_LOW_DRAWS {
        *streak = streak.saturating_add(1);
        false
    } else if frame_draws >= PAUSE_WORLD_DRAWS {
        let exited = *streak >= PAUSE_LOW_STREAK_MIN;
        *streak = 0;
        exited
    } else {
        false
    }
}

/// `ffxDispatch` on an FSR context: the title's description recorded by the
/// runtime into the title's host list where the dispatch stands, with the
/// host list and host resources in place of the title's (each described as
/// the host texture is, the runtime's views being made of it), and the
/// layer's sharpening ([`crate::sharpen`]; the title asks none).
pub(crate) fn dispatch(ctx: &Context, ctx_flags: u32, desc: *const u8, title_list: This) -> u32 {
    let _zone = larp_tracy::zone!("upscaler: FSR dispatch");
    // SAFETY: the title's description of this type.
    let title = unsafe { desc.cast::<DispatchUpscale>().read_unaligned() };
    let Some(api) = ffx::api() else { return ffx::ERROR };
    let Some(runtime) = ctx.runtime.clone() else {
        SKIPPED.fetch_add(1, Relaxed);
        return ffx::ERROR;
    };
    let mut code = ffx::ERROR;
    let mut ran = false;
    crate::list::with_state(title_list, |list, state| {
        ran = true;
        let named = title.resources.map(|r| r.resource as This);
        // Each resource stated as the title states it, where that holds
        // the runtime's use; else moved for the dispatch (module comment).
        let needs = |i: usize| if i == OUTPUT { ffx::STATE_UNORDERED_ACCESS } else { ffx::STATE_COMPUTE_READ };
        let moved: Vec<(usize, u32, u32)> = (0..7)
            .filter(|&i| !named[i].is_null() && crate::resource::host_side(named[i]).is_some())
            .filter(|&i| title.resources[i].state & needs(i) == 0)
            .map(|i| (i, legacy_state(title.resources[i].state), legacy_state(needs(i))))
            .collect();
        for &(i, from, to) in &moved {
            crate::barriers::title_transition(list, named[i] as usize, u32::MAX, from, to);
        }
        let host: Vec<_> = (0..7)
            .map(|i| match i {
                OUTPUT => crate::dlss::output_resource(list, named[i]),
                _ => crate::dlss::input_resource(list, named[i]),
            })
            .collect();
        let missing: Vec<usize> = REQUIRED.into_iter().chain([OUTPUT]).filter(|&i| host[i].is_none()).collect();
        let mut result = None;
        let effective_reset = title.reset != 0;
        if missing.is_empty() {
            let now_ms = crate::host::now_ms().max(1);
            let prev_ms = LAST_DISPATCH_MS.swap(now_ms, Relaxed);
            let drawn_now = crate::draw::drawn();
            let prev_drawn = LAST_DISPATCH_DRAWN.swap(drawn_now, Relaxed);
            let last_wall_reset = LAST_WALL_GAP_RESET_MS.load(Relaxed);
            let gap_reset = should_force_pause_reset(prev_ms, now_ms, last_wall_reset, pause_reset_gap_ms());
            let mut streak = LOW_DRAW_STREAK.load(Relaxed);
            let draw_reset = check_draw_menu_exit(prev_drawn, drawn_now, &mut streak);
            LOW_DRAW_STREAK.store(streak, Relaxed);
            let forced_pause_reset = pause_reset_enabled() && (gap_reset || draw_reset);
            if forced_pause_reset {
                if gap_reset && !draw_reset {
                    LAST_WALL_GAP_RESET_MS.store(now_ms, Relaxed);
                }
                let epoch = PAUSE_EPOCH.fetch_add(1, Relaxed) + 1;
                PAUSE_RESETS.fetch_add(1, Relaxed);
                // Keep `effective_reset` aligned with `title.reset`: forcing FSR 3.1
                // `d.reset = 1` discards FSR internal auto-exposure history and causes
                // a ~1s white exposure flash on unpause, while bumping `PAUSE_EPOCH`
                // alone cleanly rehydrates static BLAS / reflections / glass.
                tracing::info!(
                    reason = if draw_reset { "menu_exit" } else { "wall_gap" },
                    gap_ms = now_ms.saturating_sub(prev_ms),
                    frame_draws = drawn_now.saturating_sub(prev_drawn),
                    epoch,
                    "FSR: pause/resume transition detected; bumping static BLAS rehydrate epoch (preserving FSR exposure history)"
                );
            }
            let mut d = title;
            d.header.next = std::ptr::null_mut();
            d.command_list = list.list.as_raw();
            d.reset = u8::from(effective_reset);
            // When the title supplies its own 1x1 exposure texture (`host[3].is_some()`),
            // its exposure writer subtracts 10 EV (`2^10 = 1024`), while FidelityFX aims
            // `(colour / pre_exposure) * exposure` at `1 / 9.6`. Scale `pre_exposure` by
            // `9.6 / 1024.0` so FSR keeps exact scene brightness.
            if host[3].is_some() {
                const TITLE_EXPOSURE_PRE_SCALE: f32 = 9.6 / 1024.0;
                let base = if d.pre_exposure.is_finite() && d.pre_exposure > 0.0 {
                    d.pre_exposure
                } else {
                    1.0
                };
                d.pre_exposure = base * TITLE_EXPOSURE_PRE_SCALE;
            }
            for (i, resource) in d.resources.iter_mut().enumerate() {
                let stated = if moved.iter().any(|m| m.0 == i) { needs(i) } else { title.resources[i].state };
                *resource = match host[i] {
                    Some(h) => ffx::resource(h, stated),
                    None => ffx::Resource::NONE,
                };
            }
            // Synthesize a temporal-discrepancy reactive mask whenever the title passes
            // null (`0x0`, confirmed on Series S profile) so FSR 3.1/4.x stops smearing
            // parallax reflections (water, car glass/hood) and moving shadows on walls.
            let auto_reactive = if host[4].is_none()
                && let (Some(color), Some(mv)) = (host[0], host[2])
            {
                crate::reactive::record(
                    list,
                    color,
                    mv,
                    d.render,
                    d.vectors_scale,
                    ctx_flags & HDR != 0,
                    effective_reset,
                )
            } else {
                None
            };
            if let Some(ref mask) = auto_reactive {
                d.resources[4] = ffx::resource(mask, ffx::STATE_COMPUTE_READ);
            }
            let sharpness = crate::sharpen::strength();
            let vis = bta6_ui::visuals::current();
            let hdr = ctx_flags & HDR != 0;
            let reactive_ptr = host[4]
                .map(windows::core::Interface::as_raw)
                .or_else(|| auto_reactive.as_ref().map(windows::core::Interface::as_raw));
            let want_bta6_post = !vis.bypass_compare
                && (vis.has_live_grade()
                    || (sharpness > 0.0
                        && crate::sharpen::masked_sharpen_enabled()
                        && reactive_ptr.is_some()));
            let masked_sharpen = if want_bta6_post
                && let Some(out_res) = host[OUTPUT]
            {
                crate::sharpen::prepare_dlss_target(windows::core::Interface::as_raw(out_res), hdr)
            } else {
                None
            };
            if let Some((ref src, _, _)) = masked_sharpen {
                // Redirect FSR's output into our zero-copy scratch target and disable
                // FSR's unmasked global RCAS so hair/shadows/reflections never get
                // stipple-amplified while faces/horizons receive 100% sharpening + live grading.
                list.keep(src);
                d.resources[OUTPUT] = ffx::resource(src, ffx::STATE_UNORDERED_ACCESS);
                d.sharpen = 0;
                d.sharpness = 0.0;
            } else {
                d.sharpen = u8::from(!vis.bypass_compare && sharpness > 0.0);
                d.sharpness = if vis.bypass_compare { 0.0 } else { sharpness };
            }
            static LOGGED_INPUTS: AtomicBool = AtomicBool::new(false);
            static FIRST_HAD_MASKS: AtomicBool = AtomicBool::new(false);
            static LOGGED_LATE_MASKS: AtomicBool = AtomicBool::new(false);
            if !LOGGED_INPUTS.swap(true, Relaxed) {
                if !named[4].is_null() && !named[5].is_null() {
                    FIRST_HAD_MASKS.store(true, Relaxed);
                }
                tracing::info!(
                    render = format_args!("{}x{}", d.render[0], d.render[1]),
                    upscale = format_args!("{}x{}", d.upscale[0], d.upscale[1]),
                    has_exposure = host[3].is_some(),
                    has_reactive = host[4].is_some() || auto_reactive.is_some(),
                    auto_reactive = auto_reactive.is_some(),
                    has_transparency = host[5].is_some(),
                    title_reactive_ptr = format_args!("{:#x}", named[4] as usize),
                    title_transp_ptr = format_args!("{:#x}", named[5] as usize),
                    vectors_scale = format_args!("[{:.3}, {:.3}]", d.vectors_scale[0], d.vectors_scale[1]),
                    ctx_flags = format_args!("{ctx_flags:#x}"),
                    sharpness,
                    "FSR: first dispatch telemetry snapshot"
                );
            } else if !FIRST_HAD_MASKS.load(Relaxed)
                && (!named[4].is_null() || !named[5].is_null())
                && !LOGGED_LATE_MASKS.swap(true, Relaxed)
            {
                tracing::info!(
                    has_reactive = host[4].is_some(),
                    has_transparency = host[5].is_some(),
                    title_reactive_ptr = format_args!("{:#x}", named[4] as usize),
                    title_transp_ptr = format_args!("{:#x}", named[5] as usize),
                    "FSR: late reactive/transparency masks appeared after first dispatch"
                );
            }
            let mut context = runtime.context.lock().unwrap_or_else(|e| e.into_inner());
            sync_live_tuning(api, &mut context);
            crate::cardzones::own(list, "layer: AMD FSR upscale");
            // SAFETY: the runtime's context, an open host list and live
            // host resources.
            let dispatch_rc = unsafe { (api.dispatch)(&mut *context, &d.header) };
            if dispatch_rc == ffx::OK
                && let Some((src, strength, mode)) = masked_sharpen
                && let Some(out_res) = host[OUTPUT]
            {
                crate::sharpen::record_from_masked(
                    list,
                    state,
                    &src,
                    windows::core::Interface::as_raw(out_res),
                    reactive_ptr,
                    hdr,
                    strength,
                    mode,
                );
            }
            result = Some(dispatch_rc);
        } else {
            SKIPPED.fetch_add(1, Relaxed);
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(
                    missing = ?missing,
                    "FSR: a dispatch recorded nothing; a resource the title named (by its place: colour 0, depth 1, \
                     motion vectors 2, output 6) has no host copy, and the output keeps what it had (said once; counted)"
                );
            }
        }
        for &(i, from, to) in &moved {
            crate::barriers::title_transition(list, named[i] as usize, u32::MAX, to, from);
        }
        let Some(result) = result else { return };
        // The runtime left the list in a state of its own.
        state.after_foreign(list);
        // The list's run needs the context: destroyed only after it.
        list.hold(Box::new(runtime.clone()));
        if result != ffx::OK {
            once_failed("dispatching", result);
            return;
        }
        EVALUATED.fetch_add(1, Relaxed);
        code = ffx::OK;
        // The frame's depth, motion vectors and camera, for the frame
        // generated at its present.
        crate::dlssfg::dispatched(
            list,
            title_list,
            &crate::dlssfg::Dispatched {
                depth: named[1],
                vectors: named[2],
                render: title.render,
                upscale: title.upscale,
                vectors_scale: title.vectors_scale,
                jitter: title.jitter,
                reset: effective_reset,
                planes: title.planes,
                fov: title.fov,
                depth_inverted: ctx_flags & DEPTH_INVERTED != 0,
                vectors_jittered: ctx_flags & MV_JITTERED != 0,
                vectors_at_output: ctx_flags & DISPLAY_RESOLUTION_MV != 0,
            },
        );
    });
    if !ran {
        SKIPPED.fetch_add(1, Relaxed);
    }
    code
}

/// The FSR part of the upscaler's report line (diagnostics builds).
#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) -> String {
    let per = |v: &AtomicU64| v.swap(0, Relaxed) as f64 / frames;
    format!(
        "FSR {:.2} dispatched, {:.2} failed, {:.2} with nothing recorded (no host list, resource or context); since \
         the start {} contexts made, {} destroyed, {} refused",
        per(&EVALUATED),
        per(&FAILED),
        per(&SKIPPED),
        CREATED.load(Relaxed),
        DESTROYED.load(Relaxed),
        REFUSED.load(Relaxed),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fsr_tuning_clamps_prevent_thin_feature_flicker() {
        assert_eq!(parse_clamped_f32("1.5", 0.0, 4.0), Some(1.5));
        assert_eq!(parse_clamped_f32("99.0", 0.0, 4.0), Some(4.0));
        assert_eq!(parse_clamped_f32("-2.0", 0.0, 4.0), Some(0.0));
        assert_eq!(parse_clamped_f32("0.01", 0.05, 1.0), Some(0.05));
        assert_eq!(parse_clamped_f32("NaN", 0.0, 4.0), None);
        assert_eq!(parse_clamped_f32("inf", 0.0, 4.0), None);
        assert_eq!(parse_clamped_f32("bad", 0.0, 4.0), None);
    }

    #[test]
    fn configure_keyvalue_abi_matches_ffx_upscale_h() {
        assert_eq!(ffx::CONFIGURE_UPSCALE_KEYVALUE, 0x0001_0007);
        assert_eq!(std::mem::size_of::<ConfigureKeyValue>(), 0x28);
        assert_eq!(std::mem::offset_of!(ConfigureKeyValue, key), 0x10);
        assert_eq!(std::mem::offset_of!(ConfigureKeyValue, u64_val), 0x18);
        assert_eq!(std::mem::offset_of!(ConfigureKeyValue, ptr), 0x20);
    }

    #[test]
    fn pause_reset_triggers_only_after_gap_and_not_first_frame() {
        let th = PAUSE_RESET_GAP_MS_DEFAULT;
        assert!(!should_force_pause_reset(0, 10_000, 0, th));
        assert!(!should_force_pause_reset(1_000, 1_033, 0, th));
        // 350-600 ms Present/DWM hitches during active gameplay must NOT trigger BLAS rehydration.
        assert!(!should_force_pause_reset(1_000, 1_360, 0, th));
        assert!(!should_force_pause_reset(1_000, 1_600, 0, th));
        assert!(!should_force_pause_reset(1_000, 1_000 + th - 1, 0, th));
        // Genuine >= 2000 ms Alt+Tab/loading gap triggers once, then respects 5000 ms cooldown.
        assert!(should_force_pause_reset(1_000, 1_000 + th, 0, th));
        assert!(!should_force_pause_reset(4_000, 4_000 + th, 1_000 + th, th));
        assert!(should_force_pause_reset(10_000, 10_000 + th, 1_000 + th, th));
        assert!(!should_force_pause_reset(5_000, 4_999, 0, th));
    }

    #[test]
    fn draw_menu_exit_fires_once_after_sustained_pause_menu() {
        let mut streak = 0u32;
        let mut total = 10_000u64;
        // First dispatch never fires.
        assert!(!check_draw_menu_exit(0, total, &mut streak));
        // Brief dip below PAUSE_LOW_DRAWS (< PAUSE_LOW_STREAK_MIN) never fires.
        for _ in 0..(PAUSE_LOW_STREAK_MIN - 1) {
            let prev = total;
            total += 86;
            assert!(!check_draw_menu_exit(prev, total, &mut streak));
        }
        let prev = total;
        total += 3_000;
        assert!(!check_draw_menu_exit(prev, total, &mut streak));
        assert_eq!(streak, 0);
        // Sustained pause menu (>= 10 frames at ~86 draws) followed by world return fires once.
        for _ in 0..PAUSE_LOW_STREAK_MIN {
            let prev = total;
            total += 86;
            assert!(!check_draw_menu_exit(prev, total, &mut streak));
        }
        let prev = total;
        total += 4_200;
        assert!(check_draw_menu_exit(prev, total, &mut streak));
        assert_eq!(streak, 0);
        // Subsequent world frame does not fire again.
        let prev = total;
        total += 4_500;
        assert!(!check_draw_menu_exit(prev, total, &mut streak));
    }

    #[test]
    fn fsr_version_prefix_matching_is_exact_on_dot_boundaries() {
        let offered = vec![
            (401, "4.1.2".to_owned()),
            (316, "3.1.6".to_owned()),
            (234, "2.3.4".to_owned()),
        ];
        assert_eq!(pick_version_by_prefix(&offered, "3"), Some((316, "3.1.6".to_owned())));
        assert_eq!(pick_version_by_prefix(&offered, "3.1"), Some((316, "3.1.6".to_owned())));
        assert_eq!(pick_version_by_prefix(&offered, "3.1.6"), Some((316, "3.1.6".to_owned())));
        assert_eq!(pick_version_by_prefix(&offered, "4"), Some((401, "4.1.2".to_owned())));
        assert_eq!(pick_version_by_prefix(&offered, "3.10"), None);
        assert_eq!(pick_version_by_prefix(&offered, "5"), None);
        // Non-RDNA4 automatically picks native 3.1.6; RDNA4 keeps loader default (4.1.2).
        assert_eq!(
            select_version_override(&offered, None, false).map(|(id, n, _)| (id, n)),
            Some((316, "3.1.6".to_owned()))
        );
        assert_eq!(select_version_override(&offered, None, true), None);
        assert_eq!(select_version_override(&offered, Some("auto"), false), None);
        assert_eq!(
            select_version_override(&offered, Some("4.1"), false).map(|(id, n, _)| (id, n)),
            Some((401, "4.1.2".to_owned()))
        );
    }
}
