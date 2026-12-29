//! The display planes of a present, drawn into the window's back buffer.
//!
//! The title hands the display one or two planes with each present
//! (`frame_end`): its back buffer, and, where its video settings ask for a
//! user interface of its own size (its Series S preset does), a second
//! back buffer that its HUD phase draws the whole interface into: start
//! screen, menus, map, HUD (`pass_rphase_hud_postfx_q`; with one plane it
//! draws the interface into a target of its own and lays that over its
//! back buffer itself). Each plane covers the whole screen (the placement
//! it passes is the constant 0, 0, 1, 1) whatever its size, and the
//! console's display lays them over each other.
//!
//! The window's back buffer has the first plane's resolution. Later planes
//! are sampled over the full buffer and blended in the order the title
//! gives them, so a 4K interface scales to a 1080p scene. The interface is
//! premultiplied by its alpha when drawn into its cleared target, so the
//! composition uses blend factors one and one minus source alpha.
//!
//! Not read in the title: the blend its own one-plane path uses for the
//! same picture, and the order under an HDR output mode, where `frame_end`
//! gives the interface first (the layer reports no such mode).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

const SOURCE: &str = r#"
Texture2D<float4> plane : register(t0);
SamplerState stretch : register(s0);
cbuffer Params : register(b0) {
    float paper_white_nits;
    uint flags;
    float opacity;
    float zoom;
};
struct Corner {
    float4 at : SV_Position;
    float2 uv : TEXCOORD0;
};
Corner corner(uint i : SV_VertexID) {
    Corner c;
    float2 uv = float2(float(i & 1), float(i >> 1)) * 2.0;
    c.at = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    float z = max(zoom, 1.0);
    c.uv = (uv - 0.5) / z + 0.5;
    return c;
}
float3 linear_to_pq(float3 nits) {
    float3 y = saturate(nits / 10000.0);
    float3 p = pow(y, 0.1593017578125);
    return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), 78.84375);
}
float4 texel(Corner c) : SV_Target {
    float4 col = plane.Sample(stretch, c.uv);
    // flags & 2: SDR UI plane over HDR10 PQ back buffer (un-premultiply before sRGB->PQ, then re-premultiply)
    if ((flags & 2u) != 0u) {
        float alpha = saturate(col.a);
        float3 straight = col.rgb / max(alpha, 1e-4);
        float3 lin709 = pow(saturate(straight), 2.2);
        float3 lin2020 = float3(
            0.6274039 * lin709.r + 0.3292830 * lin709.g + 0.0433131 * lin709.b,
            0.0690973 * lin709.r + 0.9195404 * lin709.g + 0.0113623 * lin709.b,
            0.0163914 * lin709.r + 0.0880133 * lin709.g + 0.8955953 * lin709.b
        );
        col.rgb = linear_to_pq(lin2020 * paper_white_nits) * alpha;
        col.a = alpha;
    }
    if ((flags & 4u) != 0u) {
        // Loading-deck opaque crossfade: premultiply RGB by opacity and write opacity to alpha.
        float a = saturate(opacity);
        col = float4(col.rgb * a, a);
    }
    return col;
}
"#;

/// Views of planes, in a heap of ours used as a ring: a view lasts until
/// its list has run, and a present records one for each plane it draws.
const VIEWS: u32 = 64;

/// What the planes are drawn with: the heap of their views, the root
/// signature, and a pipeline for each back buffer format, blending or not
/// (`None`: the host refused).
struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    root: ID3D12RootSignature,
    made: Mutex<Vec<(i32, bool, Option<ID3D12PipelineState>)>>,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| match Pass::new(device) {
        Ok(pass) => Some(pass),
        Err(e) => {
            tracing::warn!(error = %e, "present planes: nothing to draw them with, only the first is shown, if it has the window's size");
            None
        }
    })
    .as_ref()
}

impl Pass {
    fn new(device: &ID3D12Device) -> windows::core::Result<Pass> {
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let range = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND,
        };
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &range },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        ShaderRegister: 0,
                        RegisterSpace: 0,
                        Num32BitValues: 4,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
            MaxLOD: f32::MAX,
            ShaderRegister: 0,
            RegisterSpace: 0,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        // SAFETY: the description points at the live parameter, range and
        // sampler; the blob's bytes are used before it is dropped; plain
        // heap creation and queries.
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
            let blob = blob.ok_or_else(windows::core::Error::empty)?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            Ok(Pass {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                next: AtomicU32::new(0),
                root,
                made: Mutex::default(),
            })
        }
    }

    /// The pipeline that draws into a target of `format`, blending over it
    /// (`blend`) or not.
    fn pipeline(&self, device: &ID3D12Device, format: DXGI_FORMAT, blend: bool) -> Option<ID3D12PipelineState> {
        let mut made = self.made.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, _, pipeline)) = made.iter().find(|m| (m.0, m.1) == (format.0, blend)) {
            return pipeline.clone();
        }
        let pipeline = match self.make(device, format, blend) {
            Ok(pipeline) => Some(pipeline),
            Err(e) => {
                tracing::warn!(error = %e, format = format.0, blend, "present planes: no pipeline to draw one, it is not shown");
                None
            }
        };
        made.push((format.0, blend, pipeline.clone()));
        pipeline
    }

    fn make(&self, device: &ID3D12Device, format: DXGI_FORMAT, blend: bool) -> windows::core::Result<ID3D12PipelineState> {
        use windows::core::s;
        let vs = crate::host::compile(SOURCE, s!("corner"), s!("vs_5_1"))?;
        let ps = crate::host::compile(SOURCE, s!("texel"), s!("ps_5_1"))?;
        let code = |bytes: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() };
        let mut blending = D3D12_BLEND_DESC::default();
        blending.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: blend.into(),
            SrcBlend: D3D12_BLEND_ONE,
            DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D12_BLEND_OP_ADD,
            SrcBlendAlpha: D3D12_BLEND_ONE,
            DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D12_BLEND_OP_ADD,
            LogicOp: D3D12_LOGIC_OP_NOOP,
            RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
            ..Default::default()
        };
        let mut targets = [DXGI_FORMAT_UNKNOWN; 8];
        targets[0] = format;
        // SAFETY: the description points at live data through the call.
        unsafe {
            let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&self.root),
                VS: code(&vs[..]),
                PS: code(&ps[..]),
                BlendState: blending,
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                RTVFormats: targets,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            device.CreateGraphicsPipelineState(&desc)
        }
    }
}

/// Records into `list`, a list of the layer's own, the draw of `plane`
/// over all of `back`: `back` a render target of `size` and `format`,
/// `plane` readable by pixel shaders and viewed as `viewed`; blended over
/// what `back` holds (`blend`) or in place of it. The draw sets the list's
/// descriptor heap, root signature, pipeline, target, viewport, scissor
/// and topology and puts none of them back. False if nothing was drawn.
pub(crate) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
    plane: &ID3D12Resource,
    viewed: DXGI_FORMAT,
    blend: bool,
) -> bool {
    record_in(host, list, back, size, format, plane, viewed, blend, None)
}

/// The part of a back buffer of `back` a picture of `picture` is drawn in:
/// all of it where their shapes agree (within 1%), else the largest part
/// of the picture's shape at its centre (bars at the sides or at the top
/// and bottom). None: all of it.
/// Adapted from larp-amd (`planes::aspect_viewport_for`, GPL-3.0).
pub(crate) fn fit_viewport(back: [u32; 2], picture: [u32; 2]) -> Option<D3D12_VIEWPORT> {
    if back.contains(&0) || picture.contains(&0) {
        return None;
    }
    let back_ar = back[0] as f32 / back[1] as f32;
    let picture_ar = picture[0] as f32 / picture[1] as f32;
    if (picture_ar - back_ar).abs() / back_ar < 0.01 {
        return None;
    }
    let (bw, bh) = (back[0] as f32, back[1] as f32);
    let (x, y, w, h) = if picture_ar > back_ar {
        let h = bw / picture_ar;
        (0.0, (bh - h) * 0.5, bw, h)
    } else {
        let w = bh * picture_ar;
        ((bw - w) * 0.5, 0.0, w, bh)
    };
    Some(D3D12_VIEWPORT { TopLeftX: x, TopLeftY: y, Width: w, Height: h, MinDepth: 0.0, MaxDepth: 1.0 })
}

/// As [`record`], drawn in `viewport` of `back` (None: all of it).
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_in(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
    plane: &ID3D12Resource,
    viewed: DXGI_FORMAT,
    blend: bool,
    viewport: Option<D3D12_VIEWPORT>,
) -> bool {
    let target = host.rtv(0, Some(back), None);
    record_to(host, list, target, size, format, plane, viewed, blend, viewport)
}

/// As [`record_in`], with the caller's render target view and viewport. The AMD
/// present callback uses its own view and the viewport of the prepared frame.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_to(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    target: D3D12_CPU_DESCRIPTOR_HANDLE,
    size: [u32; 2],
    format: DXGI_FORMAT,
    plane: &ID3D12Resource,
    viewed: DXGI_FORMAT,
    blend: bool,
    viewport: Option<D3D12_VIEWPORT>,
) -> bool {
    record_styled(host, list, target, size, format, plane, viewed, blend, viewport, 1.0, 1.0, false)
}

/// Core full-screen plane draw with optional opacity crossfade and subtle zoom.
#[allow(clippy::too_many_arguments)]
fn record_styled(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    target: D3D12_CPU_DESCRIPTOR_HANDLE,
    size: [u32; 2],
    format: DXGI_FORMAT,
    plane: &ID3D12Resource,
    viewed: DXGI_FORMAT,
    blend: bool,
    viewport: Option<D3D12_VIEWPORT>,
    opacity: f32,
    zoom: f32,
    fade_mode: bool,
) -> bool {
    let Some(pass) = pass(&host.device) else { return false };
    let Some(pipeline) = pass.pipeline(&host.device, format, blend) else { return false };
    let slot = pass.next.fetch_add(1, Ordering::Relaxed) % VIEWS;
    let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: viewed,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() },
        },
    };
    let cpu = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + (slot * pass.step) as usize };
    let gpu = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) };
    // SAFETY: an open list; a slot of our heap; live resources and objects
    // (the pass's own live as long as the process).
    unsafe {
        host.device.CreateShaderResourceView(plane, Some(&view), cpu);
        crate::shows::wrote(cpu, Some(plane), "as a pass's view of a plane");
        list.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        list.SetGraphicsRootSignature(&pass.root);
        list.SetPipelineState(&pipeline);
        list.SetGraphicsRootDescriptorTable(0, gpu);
        let hdr = crate::hdr::hdr_active();
        let mut flags: u32 = if hdr && blend && !fade_mode { 2 } else if hdr { 1 } else { 0 };
        if fade_mode {
            flags |= 4;
        }
        let constants = [
            crate::hdr::paper_white().to_bits(),
            flags,
            opacity.to_bits(),
            zoom.to_bits(),
        ];
        list.SetGraphicsRoot32BitConstants(1, constants.len() as u32, constants.as_ptr().cast(), 0);
        list.OMSetRenderTargets(1, Some(&target), false, None);
        list.RSSetViewports(&[viewport.unwrap_or(D3D12_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: size[0] as f32,
            Height: size[1] as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        })]);
        list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: size[0] as i32, bottom: size[1] as i32 }]);
        list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
        list.DrawInstanced(3, 1, 0, 0);
    }
    true
}

// ---------------------------------------------------------------------------
// T-LOAD-RING-SHUFFLE: Anti-black-loading-gap ring deck with Fisher-Yates
// shuffle, smoothstep crossfade and subtle Ken Burns zoom.
// Releases 100% of temporary GPU textures the exact frame the 3D world starts.
// Opt-out via `LARP_LOADING_SHUFFLE=0`.
// ---------------------------------------------------------------------------

const MAX_LOADING_SLIDES: usize = 12;
const MIN_CAPTURE_GAP: Duration = Duration::from_millis(2500);
const LOW_DRAW_TRIGGER_FRAMES: u32 = 18;
// 2D loading-transition UI frames can briefly reach ~50 draws before the 3D
// world (3,000+ draws/frame) and LARP_RT_HOLD_FRAMES even start; 250 separates
// genuine 3D world entry from UI transitions cleanly.
const WORLD_DRAW_THRESHOLD: u64 = 250;
const MAX_RT_SETTLE_FRAMES: u32 = 110;
/// Post-hold RTGI / denoiser warm-up frames covered by the veil once
/// `LARP_RT_HOLD_FRAMES` expires so the player never sees initial rainbow/coloured
/// denoiser convergence blotches when the character first appears (~1.0 s).
const RT_CONVERGE_FRAMES: u32 = 36;
const SLIDE_HOLD_SECS: f32 = 5.5;
const SLIDE_FADE_SECS: f32 = 0.85;
const SLIDE_MAX_ZOOM: f32 = 1.035;

static LOADING_WORLD_ENTERED: AtomicBool = AtomicBool::new(false);
static IN_LOADING_SCREEN: AtomicBool = AtomicBool::new(false);
static LOADING_DRAWN_PREV: AtomicU64 = AtomicU64::new(0);
static RT_REARM_SETTLE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static RT_REARM_CONVERGE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// True while the title is inside the low-draw save-loading gap before entering
/// the 3D world (`1` relaxed atomic load). Lets `pipeline::make` safely raise
/// worker concurrency during loading and drop back to `in_world_worker_cap`
/// the exact frame the 3D world begins.
pub(crate) fn in_loading_screen() -> bool {
    IN_LOADING_SCREEN.load(Ordering::Relaxed)
}

/// True once the 3D world has settled past the initial loading/RT veil (`1` relaxed atomic load).
pub(crate) fn world_entered() -> bool {
    LOADING_WORLD_ENTERED.load(Ordering::Relaxed)
}

/// Keeps the loading slide over the brief initial `LARP_RT_HOLD_FRAMES` settling
/// window (~1–2 s on AMD) so the player never sees initial RT-off lighting blotches.
/// Opt-out via `LARP_LOADING_SETTLE_RT=0`.
fn loading_settle_rt_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !matches!(
            std::env::var("LARP_LOADING_SETTLE_RT").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false" | "no" | "OFF" | "FALSE" | "NO")
        )
    })
}

/// Anti-black-loading-gap ring deck is ON by default (capturing up to 12 real
/// artworks and retiring 100% on frame 1 of the 3D world). Opt-out via
/// `LARP_LOADING_SHUFFLE=0`.
fn loading_shuffle_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !matches!(
            std::env::var("LARP_LOADING_SHUFFLE").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false" | "no" | "OFF" | "FALSE" | "NO")
        )
    })
}

/// Pure O(1) double-buffered Fisher-Yates shuffle scheduler:
/// guarantees no consecutive duplicate and seamless crossfade handoff
/// (`next` preview at step `k` equals `current` at step `k + 1`).
struct ShuffleOrder {
    order: Vec<usize>,
    next_order: Vec<usize>,
    cycle: usize,
    rng: u64,
}

impl ShuffleOrder {
    fn new(seed: u64) -> Self {
        Self {
            order: Vec::new(),
            next_order: Vec::new(),
            cycle: 0,
            rng: if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed },
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn make_cycle(&mut self, count: usize, avoid_first: Option<usize>) -> Vec<usize> {
        let mut v: Vec<usize> = (0..count).collect();
        for i in (1..count).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            v.swap(i, j);
        }
        if count >= 2
            && let Some(avoid) = avoid_first
            && v[0] == avoid
        {
            let swap_idx = 1 + ((self.next_u64() as usize) % (count - 1));
            v.swap(0, swap_idx);
        }
        v
    }

    fn reshuffle(&mut self, count: usize, avoid_first: Option<usize>) {
        self.order = self.make_cycle(count, avoid_first);
        let last = self.order.last().copied();
        self.next_order = self.make_cycle(count, last);
        self.cycle = 0;
    }

    fn pair(&mut self, count: usize, step: usize) -> (usize, usize) {
        if count <= 1 {
            return (0, 0);
        }
        if self.order.len() != count || self.next_order.len() != count {
            self.reshuffle(count, None);
        }
        let target_cycle = step / count;
        if target_cycle > self.cycle {
            let advance = (target_cycle - self.cycle).min(8);
            for _ in 0..advance {
                self.order = std::mem::take(&mut self.next_order);
                let last = self.order.last().copied();
                self.next_order = self.make_cycle(count, last);
            }
            self.cycle = target_cycle;
        }
        let pos = step % count;
        let a = self.order[pos];
        let b = if pos + 1 < count { self.order[pos + 1] } else { self.next_order[0] };
        (a, b)
    }
}

fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn slide_phase(elapsed_s: f32) -> (usize, f32, f32, f32) {
    let step = (elapsed_s / SLIDE_HOLD_SECS).floor().max(0.0) as usize;
    let local = (elapsed_s - step as f32 * SLIDE_HOLD_SECS).clamp(0.0, SLIDE_HOLD_SECS);
    let fade_start = SLIDE_HOLD_SECS - SLIDE_FADE_SECS;
    let fade_alpha = if local >= fade_start {
        smoothstep((local - fade_start) / SLIDE_FADE_SECS)
    } else {
        0.0
    };
    let zoom_a = 1.0 + (SLIDE_MAX_ZOOM - 1.0) * (local / SLIDE_HOLD_SECS);
    let zoom_b = 1.0 + (SLIDE_MAX_ZOOM - 1.0) * ((local - fade_start).max(0.0) / SLIDE_HOLD_SECS);
    (step, fade_alpha, zoom_a, zoom_b)
}

struct LoadingDeck {
    size: [u32; 2],
    format: i32,
    slides: Vec<(ID3D12Resource, DXGI_FORMAT)>,
    custom_loaded: bool,
    using_custom: bool,
    write_pos: usize,
    last_capture: Option<Instant>,
    low_draw_streak: u32,
    active_since: Option<Instant>,
    shuffle: ShuffleOrder,
    logged_active: bool,
    rt_settle_frames: u32,
    rt_converge_frames: u32,
}

/// Pure gate deciding whether the loading veil stays over initial 3D world frames:
/// holds through `LARP_RT_HOLD_FRAMES` plus `RT_CONVERGE_FRAMES` of live ray tracing
/// so RTGI and XeSS/FSR temporal denoisers converge cleanly before reveal.
fn should_hold_rt_veil(rt_hold_active: bool, rt_settle_frames: u32, rt_converge_frames: u32) -> bool {
    if rt_settle_frames >= MAX_RT_SETTLE_FRAMES {
        return false;
    }
    rt_hold_active || (rt_settle_frames > 0 && rt_converge_frames < RT_CONVERGE_FRAMES)
}

/// Pure step function for the zero-VRAM re-armable RT convergence veil after
/// `LOADING_WORLD_ENTERED` is already latched (e.g., when a save-game world load
/// re-triggers `rt::rearm()` seconds after the initial 3D entry).
fn step_rearm_veil(rt_hold_active: bool, settle: &mut u32, converge: &mut u32) -> bool {
    if rt_hold_active {
        if *settle < MAX_RT_SETTLE_FRAMES {
            *settle += 1;
            *converge = 0;
            return true;
        }
        return false;
    }
    if *settle > 0 && *converge < RT_CONVERGE_FRAMES && *settle < MAX_RT_SETTLE_FRAMES {
        *settle += 1;
        *converge += 1;
        return true;
    }
    *settle = 0;
    *converge = 0;
    false
}

impl LoadingDeck {
    fn new() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0xCAFE_BABE_1337_0001, |d| d.as_nanos() as u64);
        Self {
            size: [0, 0],
            format: 0,
            slides: Vec::new(),
            custom_loaded: false,
            using_custom: false,
            write_pos: 0,
            last_capture: None,
            low_draw_streak: 0,
            active_since: None,
            shuffle: ShuffleOrder::new(seed),
            logged_active: false,
            rt_settle_frames: 0,
            rt_converge_frames: 0,
        }
    }

    fn release_all(&mut self) -> usize {
        let n = self.slides.len();
        for (tex, _) in self.slides.drain(..) {
            crate::host::retire(tex);
        }
        self.write_pos = 0;
        self.last_capture = None;
        self.low_draw_streak = 0;
        self.active_since = None;
        self.logged_active = false;
        self.using_custom = false;
        self.rt_settle_frames = 0;
        self.rt_converge_frames = 0;
        n
    }

    /// Parses an uncompressed 24-bit or 32-bit Windows BMP file into top-down RGBA8 pixels.
    fn decode_bmp_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
        if bytes.len() < 54 || &bytes[0..2] != b"BM" {
            return None;
        }
        let data_off = u32::from_le_bytes(bytes[10..14].try_into().ok()?) as usize;
        let dib_size = u32::from_le_bytes(bytes[14..18].try_into().ok()?) as usize;
        if dib_size < 40 || data_off >= bytes.len() {
            return None;
        }
        let w = i32::from_le_bytes(bytes[18..22].try_into().ok()?);
        let h_raw = i32::from_le_bytes(bytes[22..26].try_into().ok()?);
        let bpp = u16::from_le_bytes(bytes[28..30].try_into().ok()?);
        let compression = u32::from_le_bytes(bytes[30..34].try_into().ok()?);
        if w <= 0 || h_raw == 0 || (bpp != 24 && bpp != 32) || (compression != 0 && compression != 3) {
            return None;
        }
        let width = w as u32;
        let height = h_raw.unsigned_abs();
        let top_down = h_raw < 0;
        let bytes_per_px = (bpp / 8) as usize;
        let src_stride = (width as usize * bytes_per_px).next_multiple_of(4);
        if data_off.checked_add(src_stride.checked_mul(height as usize)?)? > bytes.len() {
            return None;
        }
        let mut rgba = vec![0u8; width as usize * height as usize * 4];
        for y in 0..height as usize {
            let src_y = if top_down { y } else { height as usize - 1 - y };
            let src_row = &bytes[data_off + src_y * src_stride..data_off + (src_y + 1) * src_stride];
            let dst_row = &mut rgba[y * width as usize * 4..(y + 1) * width as usize * 4];
            for x in 0..width as usize {
                let s = x * bytes_per_px;
                let d = x * 4;
                dst_row[d] = src_row[s + 2];
                dst_row[d + 1] = src_row[s + 1];
                dst_row[d + 2] = src_row[s];
                dst_row[d + 3] = 255;
            }
        }
        Some((width, height, rgba))
    }

    /// Loads custom BTA6 loading artworks (`<exe_dir>\assets\loading\*.bmp`) directly onto the GPU.
    /// When present, prevents capturing menus/save-selector frames during the loading gap.
    fn try_load_custom(
        &mut self,
        host: &crate::host::Host,
        list: &ID3D12GraphicsCommandList,
    ) {
        if self.custom_loaded {
            return;
        }
        self.custom_loaded = true;
        let Ok(exe) = std::env::current_exe() else { return };
        let Some(dir) = exe.parent().map(|p| p.join("assets").join("loading")) else { return };
        let Ok(entries) = std::fs::read_dir(&dir) else { return };
        let mut files: Vec<std::path::PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("bmp"))
            })
            .collect();
        files.sort();
        for path in files.into_iter().take(MAX_LOADING_SLIDES) {
            let Ok(raw) = std::fs::read(&path) else { continue };
            let Some((w, h, rgba)) = Self::decode_bmp_rgba(&raw) else { continue };
            let Some(tex) = Self::make_slide(&host.device, [w, h], DXGI_FORMAT_R8G8B8A8_UNORM) else {
                continue;
            };
            let row_bytes = u64::from(w) * 4;
            let pitch = row_bytes.next_multiple_of(u64::from(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT));
            let Some((staging, dst_ptr)) = host.upload_buffer(crate::hostmem::Pool::Upload, pitch * u64::from(h)) else {
                crate::host::retire(tex);
                continue;
            };
            // SAFETY: `dst_ptr` has `pitch * h` writable bytes; `rgba` has `w * 4 * h` bytes.
            unsafe {
                for y in 0..h as usize {
                    std::ptr::copy_nonoverlapping(
                        rgba.as_ptr().add(y * row_bytes as usize),
                        dst_ptr.add(y * pitch as usize),
                        row_bytes as usize,
                    );
                }
                let dst = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&tex),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                let src = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&staging),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: 0,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                                Width: w,
                                Height: h,
                                Depth: 1,
                                RowPitch: pitch as u32,
                            },
                        },
                    },
                };
                list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
                list.ResourceBarrier(&[crate::host::transition(
                    &tex,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                )]);
            }
            crate::host::retire(staging);
            self.slides.push((tex, DXGI_FORMAT_R8G8B8A8_UNORM));
        }
        if !self.slides.is_empty() {
            self.using_custom = true;
            tracing::info!(
                slides = self.slides.len(),
                dir = %dir.display(),
                "loading shuffle: loaded custom BTA6 Sao Goncalo loading artworks (save-selector capture disabled)"
            );
        }
    }

    fn make_slide(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> Option<ID3D12Resource> {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_NONE,
            ..Default::default()
        };
        let mut tex: Option<ID3D12Resource> = None;
        // SAFETY: plain committed 2D texture on the live host device.
        unsafe {
            device
                .CreateCommittedResource(
                    &heap,
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    None,
                    &mut tex,
                )
                .ok()?;
        }
        tex
    }
}

static LOADING_DECK: OnceLock<Mutex<LoadingDeck>> = OnceLock::new();

/// Runs at the end of swap-chain composition (before debug overlay) while the
/// 3D world has not yet entered:
/// 1. Passively snapshots up to [`MAX_LOADING_SLIDES`] real loading artworks
///    into temporary GPU textures during the carousel (`4..=40` draws/frame).
/// 2. If the title drops to `<= 2` draws/frame (black loading gap) after
///    capturing `>= 2` slides, renders a Fisher-Yates randomized crossfade of
///    those slides with subtle zoom until draws resume.
/// 3. The exact frame the 3D world begins (`>= 50` draws/frame), latches
///    permanently off (`1` relaxed atomic load in gameplay) and retires all
///    temporary slide textures (`0 B` overhead in gameplay).
pub(crate) fn loading_present(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
    state: &mut D3D12_RESOURCE_STATES,
) {
    if !loading_shuffle_enabled() {
        return;
    }
    if LOADING_WORLD_ENTERED.load(Ordering::Relaxed) {
        // Fast path during steady gameplay: 2 relaxed atomic loads (~0.5 ns), 0 B VRAM.
        // If `rt::rearm()` triggers a subsequent `LARP_RT_HOLD_FRAMES` window on save/world
        // load (e.g., Lucia spawn after initial menu/world load), hold a clean zero-VRAM
        // dark veil through the RT hold + denoiser convergence tail so zero rainbow blotches appear.
        let rt_hold = crate::rt::hold_active();
        let prev_settle = RT_REARM_SETTLE.load(Ordering::Relaxed);
        if !rt_hold && prev_settle == 0 {
            return;
        }
        if loading_settle_rt_enabled() {
            let mut settle = prev_settle;
            let mut converge = RT_REARM_CONVERGE.load(Ordering::Relaxed);
            let was_active = settle > 0;
            let hold = step_rearm_veil(rt_hold, &mut settle, &mut converge);
            RT_REARM_SETTLE.store(settle, Ordering::Relaxed);
            RT_REARM_CONVERGE.store(converge, Ordering::Relaxed);
            if hold {
                if !was_active {
                    tracing::info!(
                        converge_tail = RT_CONVERGE_FRAMES,
                        "loading shuffle: re-armed zero-VRAM RT convergence veil on world reload (LARP_LOADING_SETTLE_RT)"
                    );
                }
                // SAFETY: `list` is open; `back` is live in `*state`.
                unsafe {
                    if *state != D3D12_RESOURCE_STATE_RENDER_TARGET {
                        list.ResourceBarrier(&[crate::host::transition(
                            back,
                            *state,
                            D3D12_RESOURCE_STATE_RENDER_TARGET,
                        )]);
                        *state = D3D12_RESOURCE_STATE_RENDER_TARGET;
                    }
                    let target = host.rtv(0, Some(back), None);
                    list.ClearRenderTargetView(target, &[0.015, 0.015, 0.02, 1.0], None);
                }
            } else if was_active {
                tracing::info!(
                    rt_settle_frames = prev_settle,
                    "loading shuffle: re-armed RT convergence veil released; world lighting converged"
                );
            }
        }
        return;
    }
    let drawn_now = crate::draw::drawn();
    let frame_draws = drawn_now.saturating_sub(LOADING_DRAWN_PREV.swap(drawn_now, Ordering::Relaxed));

    if frame_draws >= WORLD_DRAW_THRESHOLD {
        // Drop loading pipeline concurrency immediately so gameplay owns the CPU.
        if IN_LOADING_SCREEN.swap(false, Ordering::Release) {
            tracing::info!(
                frame_draws,
                "loading boost: 3D world draws started; returning pipeline workers to in-world cap"
            );
        }

        // RT-Hold + Denoiser Convergence Veil: while AMD's initial LARP_RT_HOLD_FRAMES
        // window is holding back RT (~1-2 s) AND for RT_CONVERGE_FRAMES right after RT
        // turns on (~0.65 s), keep presenting the loading slide over the settling 3D
        // frames so the player never sees initial rainbow/coloured denoiser convergence
        // blotches when the world first reveals (0 B extra VRAM/RAM in gameplay).
        let rt_hold = crate::rt::hold_active();
        if loading_settle_rt_enabled()
            && let Some(m) = LOADING_DECK.get()
        {
            let mut deck = m.lock().unwrap_or_else(|e| e.into_inner());
            if !deck.slides.is_empty()
                && should_hold_rt_veil(rt_hold, deck.rt_settle_frames, deck.rt_converge_frames)
            {
                deck.rt_settle_frames += 1;
                if !rt_hold {
                    deck.rt_converge_frames += 1;
                }
                if deck.rt_settle_frames == 1 {
                    tracing::info!(
                        frame_draws,
                        slides = deck.slides.len(),
                        converge_tail = RT_CONVERGE_FRAMES,
                        "loading shuffle: holding veil over initial RT-hold + denoiser convergence frames (LARP_LOADING_SETTLE_RT)"
                    );
                }
                let n = deck.slides.len();
                let now = Instant::now();
                let started = *deck.active_since.get_or_insert(now);
                let elapsed_s = now.duration_since(started).as_secs_f32();
                let (step, fade_alpha, zoom_a, zoom_b) = slide_phase(elapsed_s);
                let (idx_a, idx_b) = deck.shuffle.pair(n, step);
                let (tex_a, fmt_a) = deck.slides[idx_a].clone();
                let (tex_b, fmt_b) = deck.slides[idx_b].clone();
                drop(deck);

                // SAFETY: `list` is open; `back` is live in `*state`; `tex_a`/`tex_b` are in PIXEL_SHADER_RESOURCE.
                unsafe {
                    if *state != D3D12_RESOURCE_STATE_RENDER_TARGET {
                        list.ResourceBarrier(&[crate::host::transition(
                            back,
                            *state,
                            D3D12_RESOURCE_STATE_RENDER_TARGET,
                        )]);
                        *state = D3D12_RESOURCE_STATE_RENDER_TARGET;
                    }
                }
                let target = host.rtv(0, Some(back), None);
                record_styled(host, list, target, size, format, &tex_a, fmt_a, false, None, 1.0, zoom_a, false);
                if fade_alpha > 0.002 && idx_b != idx_a {
                    record_styled(host, list, target, size, format, &tex_b, fmt_b, true, None, fade_alpha, zoom_b, true);
                }
                return;
            }
        }

        LOADING_WORLD_ENTERED.store(true, Ordering::Release);
        if let Some(m) = LOADING_DECK.get() {
            let mut deck = m.lock().unwrap_or_else(|e| e.into_inner());
            let settled = deck.rt_settle_frames;
            let released = deck.release_all();
            if released > 0 || settled > 0 {
                tracing::info!(
                    slides_released = released,
                    rt_settle_frames = settled,
                    frame_draws,
                    "loading shuffle: 3D world settled; retired all temporary slide textures (0 B in gameplay)"
                );
            }
        }
        return;
    }
    if crate::pipeline::holding_input() || size[0] < 64 || size[1] < 64 {
        return;
    }

    let deck_mutex = LOADING_DECK.get_or_init(|| Mutex::new(LoadingDeck::new()));
    let mut deck = deck_mutex.lock().unwrap_or_else(|e| e.into_inner());
    deck.try_load_custom(host, list);
    if !deck.using_custom && (deck.size, deck.format) != (size, format.0) {
        deck.release_all();
        deck.size = size;
        deck.format = format.0;
    }

    let now = Instant::now();
    // Phase 1: Passive slide capture during active carousel (skipped when custom BTA6 artworks exist).
    if (4..=40).contains(&frame_draws) {
        IN_LOADING_SCREEN.store(false, Ordering::Release);
        deck.low_draw_streak = 0;
        deck.active_since = None;
        deck.logged_active = false;
        if deck.using_custom {
            return;
        }
        let ready_to_cap = deck.last_capture.is_none_or(|t| now.duration_since(t) >= MIN_CAPTURE_GAP);
        if ready_to_cap {
            if let Some(tex) = LoadingDeck::make_slide(&host.device, size, format) {
                // SAFETY: `list` is open; `back` is live in `*state`; `tex` starts in COPY_DEST.
                unsafe {
                    if *state != D3D12_RESOURCE_STATE_COPY_SOURCE {
                        list.ResourceBarrier(&[crate::host::transition(
                            back,
                            *state,
                            D3D12_RESOURCE_STATE_COPY_SOURCE,
                        )]);
                        *state = D3D12_RESOURCE_STATE_COPY_SOURCE;
                    }
                    list.CopyResource(&tex, back);
                    list.ResourceBarrier(&[crate::host::transition(
                        &tex,
                        D3D12_RESOURCE_STATE_COPY_DEST,
                        D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                    )]);
                }
                if deck.slides.len() < MAX_LOADING_SLIDES {
                    deck.slides.push((tex, format));
                } else {
                    let slot = deck.write_pos % MAX_LOADING_SLIDES;
                    let (old, _) = std::mem::replace(&mut deck.slides[slot], (tex, format));
                    crate::host::retire(old);
                    deck.write_pos = deck.write_pos.wrapping_add(1);
                }
                deck.last_capture = Some(now);
                tracing::debug!(
                    slides = deck.slides.len(),
                    frame_draws,
                    "loading shuffle: captured slide artwork into temporary ring deck"
                );
            }
        }
        return;
    }

    // Phase 2: Black loading gap detection (<= 2 draws/frame) -> Fisher-Yates crossfade + loading pipeline boost.
    if frame_draws <= 2 {
        deck.low_draw_streak = deck.low_draw_streak.saturating_add(1);
        if deck.low_draw_streak >= LOW_DRAW_TRIGGER_FRAMES
            && !IN_LOADING_SCREEN.swap(true, Ordering::AcqRel)
        {
            tracing::info!(
                low_draw_streak = deck.low_draw_streak,
                "loading boost: entered save-loading gap; waking pipeline workers"
            );
            crate::pipeline::wake_workers();
        }
        let min_slides = if deck.using_custom { 1 } else { 2 };
        if deck.slides.len() >= min_slides && deck.low_draw_streak >= LOW_DRAW_TRIGGER_FRAMES {
            let n = deck.slides.len();
            let started = *deck.active_since.get_or_insert(now);
            if !deck.logged_active {
                deck.logged_active = true;
                let avoid = n.saturating_sub(1);
                deck.shuffle.reshuffle(n, Some(avoid));
                tracing::info!(
                    slides = n,
                    custom = deck.using_custom,
                    "loading shuffle: active over low-draw loading gap (Fisher-Yates + crossfade)"
                );
            }
            let elapsed_s = now.duration_since(started).as_secs_f32();
            let (step, fade_alpha, zoom_a, zoom_b) = slide_phase(elapsed_s);
            let (idx_a, idx_b) = deck.shuffle.pair(n, step);
            let (tex_a, fmt_a) = deck.slides[idx_a].clone();
            let (tex_b, fmt_b) = deck.slides[idx_b].clone();
            drop(deck);

            // SAFETY: `list` is open; `back` is live in `*state`; `tex_a`/`tex_b` are in PIXEL_SHADER_RESOURCE.
            unsafe {
                if *state != D3D12_RESOURCE_STATE_RENDER_TARGET {
                    list.ResourceBarrier(&[crate::host::transition(
                        back,
                        *state,
                        D3D12_RESOURCE_STATE_RENDER_TARGET,
                    )]);
                    *state = D3D12_RESOURCE_STATE_RENDER_TARGET;
                }
            }
            let target = host.rtv(0, Some(back), None);
            record_styled(host, list, target, size, format, &tex_a, fmt_a, false, None, 1.0, zoom_a, false);
            if fade_alpha > 0.002 && idx_b != idx_a {
                record_styled(host, list, target, size, format, &tex_b, fmt_b, true, None, fade_alpha, zoom_b, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SLIDE_HOLD_SECS, SLIDE_MAX_ZOOM, ShuffleOrder, fit_viewport, slide_phase};

    #[test]
    fn a_picture_of_the_back_buffers_shape_fills_it_and_others_are_barred() {
        assert!(fit_viewport([3840, 2160], [2560, 1440]).is_none());
        assert!(fit_viewport([2560, 1440], [2560, 1440]).is_none());
        // 16:9 in 16:10: bars at the top and bottom.
        let vp = fit_viewport([1920, 1200], [2560, 1440]).unwrap();
        assert_eq!(vp.TopLeftX, 0.0);
        assert!((vp.Height - 1080.0).abs() < 0.5 && (vp.TopLeftY - 60.0).abs() < 0.5);
        // 16:9 in 21:9: bars at the sides.
        let vp = fit_viewport([3440, 1440], [2560, 1440]).unwrap();
        assert_eq!(vp.TopLeftY, 0.0);
        assert!((vp.Width - 2560.0).abs() < 0.5 && (vp.TopLeftX - 440.0).abs() < 0.5);
        assert!(fit_viewport([0, 1440], [2560, 1440]).is_none());
    }

    #[test]
    fn loading_shuffle_never_repeats_back_to_back_and_visits_all_slides() {
        let mut s = ShuffleOrder::new(0x1234_5678_9ABC_DEF0);
        let count = 4;
        let mut prev_a = None;
        let mut prev_b = None;
        let mut seen = [false; 4];
        for step in 0..32 {
            let (a, b) = s.pair(count, step);
            assert!(a < count && b < count);
            assert_ne!(a, b, "crossfade target must differ from current slide at step {step}");
            if let Some(p) = prev_a {
                assert_ne!(a, p, "slide repeated consecutively at step {step}");
            }
            if let Some(expected_a) = prev_b {
                assert_eq!(a, expected_a, "seamless crossfade handoff broken at step {step}");
            }
            seen[a] = true;
            prev_a = Some(a);
            prev_b = Some(b);
        }
        assert!(seen.iter().all(|&v| v), "every captured slide must appear in rotation");
    }

    #[test]
    fn loading_slide_phase_ramps_zoom_and_crossfades_cleanly() {
        let (s0, a0, z0, _) = slide_phase(0.0);
        assert_eq!(s0, 0);
        assert_eq!(a0, 0.0);
        assert!((z0 - 1.0).abs() < 1e-5);
        let (s1, a1, z1, _) = slide_phase(SLIDE_HOLD_SECS - 0.1);
        assert_eq!(s1, 0);
        assert!(a1 > 0.5 && a1 < 1.0);
        assert!(z1 > 1.0 && z1 <= SLIDE_MAX_ZOOM);
        let (s2, a2, _, _) = slide_phase(SLIDE_HOLD_SECS + 0.1);
        assert_eq!(s2, 1);
        assert_eq!(a2, 0.0);
    }

    #[test]
    fn rt_veil_holds_through_rt_hold_plus_denoiser_convergence_tail() {
        use super::{MAX_RT_SETTLE_FRAMES, RT_CONVERGE_FRAMES, should_hold_rt_veil, step_rearm_veil};
        // Non-AMD (no RT hold ever triggered): never delays reveal.
        assert!(!should_hold_rt_veil(false, 0, 0));
        // AMD during LARP_RT_HOLD_FRAMES (frames 0..60).
        assert!(should_hold_rt_veil(true, 0, 0));
        assert!(should_hold_rt_veil(true, 59, 0));
        // Right after RT hold expires: keep veil for RT_CONVERGE_FRAMES live RT frames.
        assert!(should_hold_rt_veil(false, 60, 0));
        assert!(should_hold_rt_veil(false, 60 + RT_CONVERGE_FRAMES - 1, RT_CONVERGE_FRAMES - 1));
        assert!(!should_hold_rt_veil(false, 60 + RT_CONVERGE_FRAMES, RT_CONVERGE_FRAMES));
        // Hard safety cap always releases the veil.
        assert!(!should_hold_rt_veil(true, MAX_RT_SETTLE_FRAMES, 0));

        // Re-armable zero-VRAM veil for subsequent save loads (e.g., Lucia spawn).
        let (mut settle, mut converge) = (0u32, 0u32);
        assert!(!step_rearm_veil(false, &mut settle, &mut converge));
        for _ in 0..60 {
            assert!(step_rearm_veil(true, &mut settle, &mut converge));
        }
        assert_eq!(settle, 60);
        assert_eq!(converge, 0);
        for _ in 0..RT_CONVERGE_FRAMES {
            assert!(step_rearm_veil(false, &mut settle, &mut converge));
        }
        assert!(!step_rearm_veil(false, &mut settle, &mut converge));
        assert_eq!(settle, 0);
        assert_eq!(converge, 0);
    }
}
