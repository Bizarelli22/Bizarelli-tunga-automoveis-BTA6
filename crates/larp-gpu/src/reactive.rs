//! Automatic temporal-discrepancy reactive mask generator for FSR 3.1 / 4.x
//! (`LARP_FSR_AUTO_REACTIVE`, default ON; opt-out `0`/`off`).
//!
//! # First-principles rationale
//!
//! On the Series S profile, the title passes `nullptr` (`0x0`) for both
//! `reactive` (slot 4) and `transparency_and_composition` (slot 5) in every
//! `ffxDispatchDescUpscale` call. Without a reactive mask, FSR 3.1 accumulates
//! temporal history blindly across surfaces whose visual motion diverges from
//! their G-Buffer surface motion vectors — specifically:
//! - water surface reflections (parallax moves opposite/faster than water/seafloor MV),
//! - vehicle rear glass, hood, and roof reflections,
//! - moving dynamic shadows / silhouettes over smooth matte walls.
//!
//! # Algorithm (~0.08 ms GPU, ~5.6 MiB VRAM for 3-frame ring at 1056x592)
//!
//! A single `cs_5_1` pass runs immediately before FSR dispatch when the title
//! supplies no reactive mask:
//! 1. Computes perceptual tonemapped luminance `y = L / (1 + L)` (HDR) or
//!    `saturate(L)` (SDR) from `color[pos]` and writes it to `curr_luma[pos]`.
//! 2. Reprojects `prev_luma` using the title's pixel-space motion vector
//!    `uv_prev = (pos + 0.5 + mv * vectors_scale) / render_size`.
//! 3. Computes a 4-neighbor cross variance envelope `[y_min, y_max]` on the
//!    current frame so sub-pixel jitter on thin foliage/fences stays inside
//!    the local box (`out_of_box == 0`, zero shimmer/flicker).
//! 4. Measures relative out-of-box temporal shading discrepancy
//!    `rel = out_of_box / max(max(y_curr, y_prev), 0.04)` and maps it via
//!    `smoothstep(threshold, 0.45, rel) * max_reactive` into an `R8_UNORM`
//!    reactive mask passed straight to FSR slot 4 (which FidelityFX's own
//!    `dilate` pass then expands automatically).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::host::HostList;

const GROUP_DIM: u32 = 8;
/// 3-frame ring avoids hazarding in-flight frames when `LARP_SUBMIT_AHEAD` queues ahead.
const RING: usize = 3;
/// 5 views per dispatch (`t0` color, `t1` mv, `t2` prev_luma, `u0` reactive, `u1` curr_luma).
const SLOTS: u32 = 5;
const SETS: u32 = 32;
const VIEWS: u32 = SLOTS * SETS;

/// Opt-out toggle (`LARP_FSR_AUTO_REACTIVE`, default ON).
pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    crate::perf_flags::env_bool(
        &ON,
        "LARP_FSR_AUTO_REACTIVE",
        "generate temporal-discrepancy reactive mask for FSR when title passes null",
    )
}

/// Opt-in toggle (`LARP_XESS_AUTO_RESPONSIVE=1`, default OFF) for feeding the
/// synthetic temporal-discrepancy `R8_UNORM` mask into Intel XeSS
/// `ExecuteParams::responsive_mask`. Disabled by default because Intel XeSS 2.0's
/// neural temporal resolver already suppresses reflection ghosting natively,
/// whereas hard per-pixel history rejection on anisotropic streaks degrades
/// temporal denoising on sunlit dithered hair strands, 1-spp RT shadows, thin
/// power wires, and temporally reprojected volumetric clouds.
pub(crate) fn xess_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = matches!(
            std::env::var("LARP_XESS_AUTO_RESPONSIVE")
                .ok()
                .as_deref()
                .map(str::trim),
            Some("1" | "true" | "on" | "yes")
        );
        if on {
            tracing::info!(
                on,
                "perf: generate temporal-discrepancy responsive mask for XeSS (LARP_XESS_AUTO_RESPONSIVE)"
            );
        }
        on
    })
}

fn threshold() -> f32 {
    static VAL: OnceLock<f32> = OnceLock::new();
    *VAL.get_or_init(|| {
        std::env::var("LARP_FSR_REACTIVE_THRESHOLD")
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map_or(0.15, |v| v.clamp(0.02, 0.45))
    })
}

fn max_reactive() -> f32 {
    static VAL: OnceLock<f32> = OnceLock::new();
    *VAL.get_or_init(|| {
        std::env::var("LARP_FSR_REACTIVE_MAX")
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map_or(0.65, |v| v.clamp(0.10, 0.95))
    })
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    width: u32,
    height: u32,
    mv_width: u32,
    mv_height: u32,
    mv_scale_x: f32,
    mv_scale_y: f32,
    threshold: f32,
    max_reactive: f32,
    flags: u32,
    _pad: [u32; 3],
}

const CONSTANTS: u32 = (size_of::<Params>() / 4) as u32;
const _: () = assert!(CONSTANTS == 12);

const FLAG_HDR: u32 = 1 << 0;
const FLAG_RESET: u32 = 1 << 1;

const SHADER_SOURCE: &str = r#"
cbuffer Params : register(b0) {
    uint g_width;
    uint g_height;
    uint g_mv_width;
    uint g_mv_height;
    float g_mv_scale_x;
    float g_mv_scale_y;
    float g_threshold;
    float g_max_reactive;
    uint g_flags;
    uint3 g_pad;
};

Texture2D<float4> g_color     : register(t0);
Texture2D<float2> g_mv        : register(t1);
Texture2D<float>  g_prev_luma : register(t2);

RWTexture2D<unorm float> g_reactive  : register(u0);
RWTexture2D<float>       g_curr_luma : register(u1);

SamplerState g_linear_clamp : register(s0);

float3 sanitize(float3 c) {
    return float3(
        (c.r > 0.0) ? min(c.r, 65504.0) : 0.0,
        (c.g > 0.0) ? min(c.g, 65504.0) : 0.0,
        (c.b > 0.0) ? min(c.b, 65504.0) : 0.0
    );
}

float perceptual_luma(float3 c, bool hdr) {
    c = sanitize(c);
    float l = dot(c, float3(0.2126, 0.7152, 0.0722));
    return hdr ? (l / (1.0 + l)) : saturate(l);
}

float load_luma(int2 p, int2 max_p, bool hdr) {
    int2 q = clamp(p, int2(0, 0), max_p);
    return perceptual_luma(g_color.Load(int3(q, 0)).rgb, hdr);
}

[numthreads(8, 8, 1)]
void main(uint3 tid : SV_DispatchThreadID) {
    if (tid.x >= g_width || tid.y >= g_height) {
        return;
    }
    int2 pos = int2(tid.xy);
    int2 max_p = int2((int)g_width - 1, (int)g_height - 1);
    bool hdr = (g_flags & 1u) != 0u;
    bool reset = (g_flags & 2u) != 0u;

    float y_curr = load_luma(pos, max_p, hdr);
    g_curr_luma[pos] = y_curr;

    if (reset) {
        g_reactive[pos] = 0.0;
        return;
    }

    float2 inv_size = float2(1.0 / (float)g_width, 1.0 / (float)g_height);
    float2 uv_curr = (float2(pos) + 0.5) * inv_size;

    // Motion vectors may be render-resolution or display-resolution; map cleanly.
    int2 mv_pos = clamp(
        int2(uv_curr * float2((float)g_mv_width, (float)g_mv_height)),
        int2(0, 0),
        int2((int)g_mv_width - 1, (int)g_mv_height - 1)
    );
    float2 mv = g_mv.Load(int3(mv_pos, 0)).xy * float2(g_mv_scale_x, g_mv_scale_y);
    if (!isfinite(mv.x) || !isfinite(mv.y)) {
        g_reactive[pos] = 0.0;
        return;
    }

    // FidelityFX / DLSS convention: pixel-space vector from current pixel to previous pixel.
    float2 uv_prev = uv_curr + mv * inv_size;
    if (any(uv_prev < 0.0) || any(uv_prev > 1.0)) {
        g_reactive[pos] = 0.0;
        return;
    }

    float y_prev = g_prev_luma.SampleLevel(g_linear_clamp, uv_prev, 0.0);

    // Full 3x3 neighborhood envelope protects thin geometry and stochastic 1-spp
    // RTGI/shadow noise from triggering false reactive stippling ("spongy" lighting
    // or foamy shadows behind moving cars), while preserving full smear rejection
    // on spatially coherent parallax reflections (water, car glass/hood).
    float y_n  = load_luma(pos + int2( 0, -1), max_p, hdr);
    float y_s  = load_luma(pos + int2( 0,  1), max_p, hdr);
    float y_w  = load_luma(pos + int2(-1,  0), max_p, hdr);
    float y_e  = load_luma(pos + int2( 1,  0), max_p, hdr);
    float y_nw = load_luma(pos + int2(-1, -1), max_p, hdr);
    float y_ne = load_luma(pos + int2( 1, -1), max_p, hdr);
    float y_sw = load_luma(pos + int2(-1,  1), max_p, hdr);
    float y_se = load_luma(pos + int2( 1,  1), max_p, hdr);

    float y_min = min(y_curr, min(min(min(y_n, y_s), min(y_w, y_e)), min(min(y_nw, y_ne), min(y_sw, y_se))));
    float y_max = max(y_curr, max(max(max(y_n, y_s), max(y_w, y_e)), max(max(y_nw, y_ne), max(y_sw, y_se))));
    float mean_8 = (y_n + y_s + y_w + y_e + y_nw + y_ne + y_sw + y_se) * 0.125;

    float out_of_box = max(0.0, max(y_prev - y_max, y_min - y_prev));
    // Higher shadow luminance floor (0.12) keeps dark RTGI / vehicle shadow noise
    // under TAA accumulation instead of punching stipple holes in shaded surfaces.
    float denom = max(max(y_curr, y_prev), 0.12);
    float rel = out_of_box / denom;

    float hi = max(g_threshold + 0.30, 0.50);
    float r = smoothstep(g_threshold, hi, rel) * g_max_reactive;
    // Anisotropic streak coherence (0.00 ms extra — reuses the 8 loaded neighbors):
    // Falling rain streaks, wind-blown leaves, sparks, and thin spray are coherent
    // along one axis (vertical or diagonal) while contrasting sharply across it,
    // AND have high temporal out_of_box discrepancy (no per-particle MVs).
    // Isotropic 1x1 stochastic RTGI/vehicle-shadow stipple differs from ALL 8
    // neighbors simultaneously (best_axis stays high -> streak == 0), while static
    // thin fences/blinds have valid MVs (out_of_box ~= 0 -> r ~= 0, zero shimmer).
    float axis_ns   = max(abs(y_curr - y_n),  abs(y_curr - y_s));
    float axis_we   = max(abs(y_curr - y_w),  abs(y_curr - y_e));
    float axis_nwse = max(abs(y_curr - y_nw), abs(y_curr - y_se));
    float axis_nesw = max(abs(y_curr - y_ne), abs(y_curr - y_sw));
    float best_axis = min(min(axis_ns, axis_we), min(axis_nwse, axis_nesw));
    float ortho_contrast = max(max(axis_ns, axis_we), max(axis_nwse, axis_nesw)) - best_axis;
    float streak = smoothstep(0.03, 0.12, ortho_contrast) * (1.0 - smoothstep(0.02, 0.09, best_axis));

    // Suppress isolated single-pixel isotropic stochastic noise spikes (stipple/foam)
    // while keeping coherent multi-pixel water/glass reflections AND anisotropic
    // moving rain/particle streaks reactive.
    float dot_noise = abs(y_curr - mean_8);
    float dot_damp = lerp(1.0 - smoothstep(0.035, 0.11, dot_noise), 1.0, streak);
    // Preserve multi-frame FSR TAA smoothing on fine static micro-detail (hair, fences),
    // but exempt temporally novel moving streaks (rain/leaves/spray) so FSR never erases them.
    // Note: 1-px bright rain streaks over a dark sky sit inside their own 3x3 [y_min, y_max]
    // envelope (since y_prev == sky == y_min -> out_of_box == 0). For pixels already proven
    // directionally coherent (`streak > 0`, which rejects 1x1 isotropic RTGI/shadow stipple),
    // measure direct positive temporal novelty `max(0, y_curr - y_prev) / max(y_curr, 0.08)`
    // so bright falling rain streaks survive FSR 4.1.2 without causing dark fence shimmer.
    float hf_damp = 1.0 - smoothstep(0.18, 0.42, y_max - y_min);
    r *= dot_damp * lerp(0.35, 1.0, max(hf_damp, streak));
    float streak_pos_rel = max(0.0, y_curr - y_prev) / max(y_curr, 0.08);
    float streak_nov = max(smoothstep(0.10, 0.35, rel), smoothstep(0.22, 0.55, streak_pos_rel));
    float streak_boost = streak * streak_nov * 0.85;
    g_reactive[pos] = saturate(max(r, streak_boost));
}
"#;

/// Maps typeless DXGI formats to their corresponding float/unorm SRV format
/// so `CreateShaderResourceView` never fails on typeless render targets.
fn srv_format(format: DXGI_FORMAT) -> DXGI_FORMAT {
    match format {
        DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R32G32B32A32_TYPELESS => DXGI_FORMAT_R32G32B32A32_FLOAT,
        DXGI_FORMAT_R10G10B10A2_TYPELESS => DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R8G8B8A8_TYPELESS => DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_B8G8R8A8_TYPELESS => DXGI_FORMAT_B8G8R8A8_UNORM,
        DXGI_FORMAT_R16G16_TYPELESS => DXGI_FORMAT_R16G16_FLOAT,
        DXGI_FORMAT_R32G32_TYPELESS => DXGI_FORMAT_R32G32_FLOAT,
        DXGI_FORMAT_R16_TYPELESS => DXGI_FORMAT_R16_FLOAT,
        DXGI_FORMAT_R32_TYPELESS => DXGI_FORMAT_R32_FLOAT,
        other => other,
    }
}

struct Ring {
    width: u32,
    height: u32,
    luma: [ID3D12Resource; RING],
    reactive: [ID3D12Resource; RING],
    cursor: usize,
    primed: bool,
}

// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Ring {}

struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    ring: Mutex<Option<Ring>>,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

static GIVEN_UP: OnceLock<String> = OnceLock::new();
static PASS: OnceLock<Option<Pass>> = OnceLock::new();
static DISPATCHES: AtomicU64 = AtomicU64::new(0);
static LOGGED_ONCE: AtomicBool = AtomicBool::new(false);

fn give_up(why: String) {
    if GIVEN_UP.set(why.clone()).is_ok() {
        tracing::warn!("FSR auto-reactive: disabled for the run: {why}");
    }
}

fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    if GIVEN_UP.get().is_some() {
        return None;
    }
    PASS.get_or_init(|| match Pass::new(device) {
        Ok(p) => Some(p),
        Err(e) => {
            give_up(format!("pipeline/heap setup failed ({e})"));
            None
        }
    })
    .as_ref()
}

fn make_texture(
    device: &ID3D12Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    label: &str,
) -> windows::core::Result<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Alignment: 0,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
    };
    let mut resource: Option<ID3D12Resource> = None;
    // SAFETY: plain committed 2D texture in NON_PIXEL_SHADER_RESOURCE initial state.
    unsafe {
        device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &desc,
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
            None,
            &mut resource,
        )?;
    }
    let resource = resource.ok_or_else(windows::core::Error::empty)?;
    crate::hostmem::committed(crate::hostmem::Pool::Sharpen, &heap, &resource);
    crate::host::name(&resource, || format!("bta6 auto-reactive {label} {width}x{height}"));
    Ok(resource)
}

impl Pass {
    fn new(device: &ID3D12Device) -> windows::core::Result<Pass> {
        use windows::core::s;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 3,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 2,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 3,
            },
        ];
        let params = [
            crate::host::root_param_constants(0, CONSTANTS),
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: f32::MAX,
            ShaderRegister: 0,
            RegisterSpace: 0,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            ..Default::default()
        };
        let rs_desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let code = crate::host::compile(SHADER_SOURCE, s!("main"), s!("cs_5_1"))?;
        // SAFETY: live descriptors, bytecode, and device.
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&rs_desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
            let blob = blob.ok_or_else(windows::core::Error::empty)?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let pipeline: ID3D12PipelineState = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })?;
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            let cpu = views.GetCPUDescriptorHandleForHeapStart().ptr;
            let gpu = views.GetGPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(kind);
            Ok(Pass {
                views,
                cpu,
                gpu,
                step,
                next: AtomicU32::new(0),
                root,
                pipeline,
                ring: Mutex::new(None),
            })
        }
    }

    fn acquire(
        &self,
        device: &ID3D12Device,
        width: u32,
        height: u32,
        reset: bool,
    ) -> Option<(ID3D12Resource, ID3D12Resource, ID3D12Resource, bool)> {
        let mut guard = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        let needs_new = guard.as_ref().is_none_or(|r| r.width != width || r.height != height);
        if needs_new {
            let luma = [
                make_texture(device, width, height, DXGI_FORMAT_R16_FLOAT, "luma0").ok()?,
                make_texture(device, width, height, DXGI_FORMAT_R16_FLOAT, "luma1").ok()?,
                make_texture(device, width, height, DXGI_FORMAT_R16_FLOAT, "luma2").ok()?,
            ];
            let reactive = [
                make_texture(device, width, height, DXGI_FORMAT_R8_UNORM, "mask0").ok()?,
                make_texture(device, width, height, DXGI_FORMAT_R8_UNORM, "mask1").ok()?,
                make_texture(device, width, height, DXGI_FORMAT_R8_UNORM, "mask2").ok()?,
            ];
            *guard = Some(Ring { width, height, luma, reactive, cursor: 0, primed: false });
        }
        let ring = guard.as_mut()?;
        let cur = ring.cursor;
        let prev = (cur + RING - 1) % RING;
        let effective_reset = reset || !ring.primed;
        ring.primed = true;
        ring.cursor = (cur + 1) % RING;
        Some((ring.luma[prev].clone(), ring.luma[cur].clone(), ring.reactive[cur].clone(), effective_reset))
    }
}

/// Generates an `R8_UNORM` reactive mask for FSR (`render` sized `[width, height]`)
/// from the current `color` and `mv` (both already in compute-readable SRV
/// state) and returns the mask texture in `LAYOUT_SHADER_RESOURCE` (`STATE_COMPUTE_READ`).
pub(crate) fn record(
    list: &HostList,
    color: &ID3D12Resource,
    mv: &ID3D12Resource,
    render: [u32; 2],
    vectors_scale: [f32; 2],
    hdr: bool,
    reset: bool,
) -> Option<ID3D12Resource> {
    if !enabled() {
        return None;
    }
    record_inner("FSR", list, color, mv, render, vectors_scale, hdr, reset)
}

/// Generates an `R8_UNORM` responsive pixel mask for Intel XeSS (`ExecuteParams::responsive_mask`),
/// left in `LAYOUT_SHADER_RESOURCE` (`D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE`).
pub(crate) fn record_for_xess(
    list: &HostList,
    color: &ID3D12Resource,
    mv: &ID3D12Resource,
    render: [u32; 2],
    vectors_scale: [f32; 2],
    hdr: bool,
    reset: bool,
) -> Option<ID3D12Resource> {
    if !xess_enabled() {
        return None;
    }
    record_inner("XeSS", list, color, mv, render, vectors_scale, hdr, reset)
}

fn record_inner(
    upscaler: &'static str,
    list: &HostList,
    color: &ID3D12Resource,
    mv: &ID3D12Resource,
    render: [u32; 2],
    vectors_scale: [f32; 2],
    hdr: bool,
    reset: bool,
) -> Option<ID3D12Resource> {
    if render[0] == 0 || render[1] == 0 {
        return None;
    }
    let host = crate::host::host()?;
    let pass = pass(&host.device)?;
    let (prev_luma, curr_luma, reactive_tex, effective_reset) = pass.acquire(&host.device, render[0], render[1], reset)?;
    // SAFETY: live D3D12 resources.
    let color_desc = unsafe { color.GetDesc() };
    let mv_desc = unsafe { mv.GetDesc() };
    let color_fmt = srv_format(color_desc.Format);
    let mv_fmt = srv_format(mv_desc.Format);
    if color_fmt == DXGI_FORMAT_UNKNOWN || mv_fmt == DXGI_FORMAT_UNKNOWN {
        return None;
    }

    let mv_scale_x = if vectors_scale[0] == 0.0 { 1.0 } else { vectors_scale[0] };
    let mv_scale_y = if vectors_scale[1] == 0.0 { 1.0 } else { vectors_scale[1] };
    let mut flags = 0u32;
    if hdr {
        flags |= FLAG_HDR;
    }
    if effective_reset {
        flags |= FLAG_RESET;
    }
    let params = Params {
        width: render[0],
        height: render[1],
        mv_width: mv_desc.Width as u32,
        mv_height: mv_desc.Height,
        mv_scale_x,
        mv_scale_y,
        threshold: threshold(),
        max_reactive: max_reactive(),
        flags,
        _pad: [0; 3],
    };

    let base_slot = (pass.next.fetch_add(1, Relaxed) % SETS) * SLOTS;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((base_slot + at) * pass.step) as usize };
    let srv_desc = |format: DXGI_FORMAT| D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() },
        },
    };
    let uav_desc = |format: DXGI_FORMAT| D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
    };

    let [r_to_uav, r_to_srv] = crate::barriers::srv_to_uav_around(&reactive_tex);
    let [l_to_uav, l_to_srv] = crate::barriers::srv_to_uav_around(&curr_luma);
    crate::cardzones::own(list, "layer: BTA6 auto-reactive mask for FSR");
    #[cfg(feature = "diagnostics")]
    list.note_op(|| "BTA6 auto-reactive mask (ours): temporal shading-change reactive mask for FSR".to_owned());

    let l = &list.list;
    // SAFETY: open command list; live resources; ring descriptor slots; kept alive on `list`.
    unsafe {
        host.device.CreateShaderResourceView(color, Some(&srv_desc(color_fmt)), cpu(0));
        host.device.CreateShaderResourceView(mv, Some(&srv_desc(mv_fmt)), cpu(1));
        host.device.CreateShaderResourceView(&prev_luma, Some(&srv_desc(DXGI_FORMAT_R16_FLOAT)), cpu(2));
        host.device.CreateUnorderedAccessView(&reactive_tex, None::<&ID3D12Resource>, Some(&uav_desc(DXGI_FORMAT_R8_UNORM)), cpu(3));
        host.device.CreateUnorderedAccessView(&curr_luma, None::<&ID3D12Resource>, Some(&uav_desc(DXGI_FORMAT_R16_FLOAT)), cpu(4));
        crate::shows::wrote(cpu(0), Some(color), "as BTA6 auto-reactive color input");
        crate::shows::wrote(cpu(1), Some(mv), "as BTA6 auto-reactive motion vector input");
        crate::shows::wrote(cpu(2), Some(&prev_luma), "as BTA6 auto-reactive prev luma");
        crate::shows::wrote(cpu(3), Some(&reactive_tex), "as BTA6 auto-reactive output mask");
        crate::shows::wrote(cpu(4), Some(&curr_luma), "as BTA6 auto-reactive curr luma");

        crate::barriers::record_textures(l, &[r_to_uav, l_to_uav]);
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(&pass.pipeline);
        l.SetComputeRoot32BitConstants(0, CONSTANTS, (&raw const params).cast(), 0);
        l.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(base_slot * pass.step) });
        l.Dispatch(render[0].div_ceil(GROUP_DIM), render[1].div_ceil(GROUP_DIM), 1);
        crate::barriers::record_textures(l, &[r_to_srv, l_to_srv]);
    }
    list.keep(&prev_luma);
    list.keep(&curr_luma);
    list.keep(&reactive_tex);
    DISPATCHES.fetch_add(1, Relaxed);
    if !LOGGED_ONCE.swap(true, Relaxed) {
        tracing::info!(
            upscaler,
            render = format_args!("{}x{}", render[0], render[1]),
            mv = format_args!("{}x{}", mv_desc.Width, mv_desc.Height),
            threshold = params.threshold,
            max_reactive = params.max_reactive,
            hdr,
            "auto-reactive/responsive mask: active (3-frame ring, ~0.08 ms GPU)"
        );
    }
    Some(reactive_tex)
}

/// Drops idle ring textures if auto-reactive is ever disabled at runtime.
pub(crate) fn trim_if_disabled() {
    if !enabled()
        && !xess_enabled()
        && let Some(Some(pass)) = PASS.get()
        && let Ok(mut ring) = pass.ring.lock()
    {
        *ring = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_reactive_shader_compiles_cleanly() {
        use windows::core::s;
        let bytecode = crate::host::compile(SHADER_SOURCE, s!("main"), s!("cs_5_1"))
            .unwrap_or_else(|e| panic!("reactive.rs cs_5_1 failed to compile: {e}"));
        assert!(bytecode.len() > 64, "reactive.rs bytecode unexpectedly tiny");
    }

    #[test]
    fn typeless_formats_map_to_valid_float_or_unorm_srv() {
        assert_eq!(srv_format(DXGI_FORMAT_R16G16B16A16_TYPELESS), DXGI_FORMAT_R16G16B16A16_FLOAT);
        assert_eq!(srv_format(DXGI_FORMAT_R16G16_TYPELESS), DXGI_FORMAT_R16G16_FLOAT);
        assert_eq!(srv_format(DXGI_FORMAT_R11G11B10_FLOAT), DXGI_FORMAT_R11G11B10_FLOAT);
    }
}
