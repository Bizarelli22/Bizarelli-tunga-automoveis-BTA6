//! Hardware D3D12 alpha-blended composition for BTA6 São Gonçalo Neon overlays
//! (`LARP_OVERLAY_BLEND`, default ON; opt-out `0`/`off` falls back to opaque copy).
//!
//! Renders pre-multiplied RGBA8 overlay panels over the swap-chain back buffer
//! with a single clipped fullscreen triangle (`SrcBlend = ONE`,
//! `DestBlend = INV_SRC_ALPHA`), supporting SDR (`RGBA8`/`BGRA8`), HDR10 PQ
//! (`R10G10B10A2_UNORM`), and linear FP16 (`R16G16B16A16_FLOAT`).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

const SLOTS: u32 = 64;

const SOURCE: &str = r#"
Texture2D<float4> panel : register(t0);
cbuffer Params : register(b0) {
    int2 origin;
    float paper_white_nits;
    uint linear_output;
};
float4 corner(uint i : SV_VertexID) : SV_Position {
    return float4((i & 1) * 4.0 - 1.0, 1.0 - (i >> 1) * 4.0, 0.0, 1.0);
}
float3 linear_to_pq(float3 nits) {
    float3 y = saturate(nits / 10000.0);
    float3 p = pow(y, 0.1593017578125);
    return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), 78.84375);
}
float4 texel(float4 at : SV_Position) : SV_Target {
    float4 col = panel.Load(int3(int2(at.xy) - origin, 0));
    float a = col.a;
    if (a <= 0.0) {
        return float4(0.0, 0.0, 0.0, 0.0);
    }
    float3 straight = saturate(col.rgb);
    if (paper_white_nits > 0.0) {
        float3 lin709 = pow(straight, 2.2);
        float3 lin2020 = float3(
            0.6274039 * lin709.r + 0.3292830 * lin709.g + 0.0433131 * lin709.b,
            0.0690973 * lin709.r + 0.9195404 * lin709.g + 0.0113623 * lin709.b,
            0.0163914 * lin709.r + 0.0880133 * lin709.g + 0.8955953 * lin709.b
        );
        return float4(linear_to_pq(lin2020 * paper_white_nits) * a, a);
    } else if (linear_output != 0) {
        float3 linear709 = (straight <= 0.04045) ? straight / 12.92 : pow((straight + 0.055) / 1.055, 2.4);
        return float4(linear709 * a, a);
    }
    return float4(straight * a, a);
}
"#;

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    crate::perf_flags::env_bool(
        &ON,
        "LARP_OVERLAY_BLEND",
        "hardware D3D12 translucent alpha-blending for BTA6 overlays",
    )
}

pub(super) struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    root: ID3D12RootSignature,
    made: Mutex<Vec<(i32, Option<ID3D12PipelineState>)>>,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

pub(super) fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    if !enabled() {
        return None;
    }
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| match Pass::new(device) {
        Ok(p) => Some(p),
        Err(e) => {
            tracing::warn!(error = %e, "overlay: could not create translucent blend pass; using opaque copy");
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
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: 1,
                        pDescriptorRanges: &range,
                    },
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
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
        ];
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            ..Default::default()
        };
        // SAFETY: live descriptors and device.
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
            let blob = blob.ok_or_else(windows::core::Error::empty)?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: SLOTS,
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
                made: Mutex::default(),
            })
        }
    }

    pub(super) fn pipeline(&self, device: &ID3D12Device, format: DXGI_FORMAT) -> Option<ID3D12PipelineState> {
        let mut made = self.made.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, p)) = made.iter().find(|m| m.0 == format.0) {
            return p.clone();
        }
        let p = match self.make(device, format) {
            Ok(pso) => Some(pso),
            Err(e) => {
                tracing::warn!(error = %e, format = format.0, "overlay: could not create blend PSO");
                None
            }
        };
        made.push((format.0, p.clone()));
        p
    }

    fn make(&self, device: &ID3D12Device, format: DXGI_FORMAT) -> windows::core::Result<ID3D12PipelineState> {
        use windows::core::s;
        let vs = crate::host::compile(SOURCE, s!("corner"), s!("vs_5_1"))?;
        let ps = crate::host::compile(SOURCE, s!("texel"), s!("ps_5_1"))?;
        let code = |bytes: &[u8]| D3D12_SHADER_BYTECODE {
            pShaderBytecode: bytes.as_ptr().cast(),
            BytecodeLength: bytes.len(),
        };
        let mut blending = D3D12_BLEND_DESC::default();
        blending.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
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
        // SAFETY: live bytecode and root signature.
        unsafe {
            device.CreateGraphicsPipelineState(&D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&self.root),
                VS: code(&vs),
                PS: code(&ps),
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
            })
        }
    }

    pub(super) fn begin(
        &self,
        list: &ID3D12GraphicsCommandList,
        target: D3D12_CPU_DESCRIPTOR_HANDLE,
        pipeline: &ID3D12PipelineState,
    ) {
        // SAFETY: open present list with `back` in RENDER_TARGET.
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetGraphicsRootSignature(&self.root);
            list.SetPipelineState(pipeline);
            list.OMSetRenderTargets(1, Some(&target), false, None);
            list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
        }
    }

    pub(super) fn draw_panel(
        &self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        texture: &ID3D12Resource,
        offset: [u32; 2],
        size: (u32, u32),
        format: DXGI_FORMAT,
        paper_white: f32,
    ) {
        let slot = self.next.fetch_add(1, Ordering::Relaxed) % SLOTS;
        let cpu = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.cpu + (slot * self.step) as usize };
        let gpu = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: self.gpu + u64::from(slot * self.step) };
        let [x, y] = offset;
        let (w, h) = size;
        let constants = [x, y, paper_white.to_bits(), u32::from(format == DXGI_FORMAT_R16G16B16A16_FLOAT)];
        // SAFETY: live device, texture in PIXEL_SHADER_RESOURCE, open list.
        unsafe {
            device.CreateShaderResourceView(texture, None, cpu);
            crate::shows::wrote(cpu, Some(texture), "as BTA6 translucent overlay panel");
            list.SetGraphicsRootDescriptorTable(0, gpu);
            list.SetGraphicsRoot32BitConstants(1, constants.len() as u32, constants.as_ptr().cast(), 0);
            list.RSSetViewports(&[D3D12_VIEWPORT {
                TopLeftX: x as f32,
                TopLeftY: y as f32,
                Width: w as f32,
                Height: h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]);
            list.RSSetScissorRects(&[RECT {
                left: x as i32,
                top: y as i32,
                right: (x + w) as i32,
                bottom: (y + h) as i32,
            }]);
            list.DrawInstanced(3, 1, 0, 0);
        }
    }
}

/// Allocates a small `R8G8B8A8_UNORM` DEFAULT texture in `COPY_DEST` for a
/// translucent panel upload.
pub(super) fn make_panel_texture(device: &ID3D12Device, width: u32, height: u32) -> Option<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Alignment: 0,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: D3D12_RESOURCE_FLAG_NONE,
    };
    let mut resource: Option<ID3D12Resource> = None;
    // SAFETY: plain DEFAULT 2D texture.
    let res = unsafe {
        device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
            None,
            &mut resource,
        )
    };
    if let Err(e) = res {
        tracing::warn!(error = %e, width, height, "overlay: could not make panel texture");
        return None;
    }
    let tex = resource?;
    crate::hostmem::committed(crate::hostmem::Pool::Textures, &heap, &tex);
    Some(tex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_blend_shaders_compile_cleanly() {
        use windows::core::s;
        let vs = crate::host::compile(SOURCE, s!("corner"), s!("vs_5_1")).expect("blend VS compile");
        let ps = crate::host::compile(SOURCE, s!("texel"), s!("ps_5_1")).expect("blend PS compile");
        assert!(vs.len() > 32 && ps.len() > 64);
    }
}
