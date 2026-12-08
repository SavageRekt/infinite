//! The display planes of a present, drawn into the window's back buffer.
//!
//! Each plane covers the whole screen when its aspect matches the target;
//! otherwise it is centred at its own aspect (so a 16:9 HUD stays 16:9
//! centred on ultrawide monitors, with optional blurred/faded menu sides
//! and letterbox extension).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

const SOURCE: &str = r#"
Texture2D<float4> plane : register(t0);
Texture2D<float4> scene : register(t1);
SamplerState stretch : register(s0);
cbuffer Place : register(b0) {
    float4 place;
    uint sides;
};
struct Corner {
    float4 at : SV_Position;
    float2 uv : TEXCOORD0;
};
Corner corner(uint i : SV_VertexID) {
    Corner c;
    c.uv = float2(float(i & 1), float(i >> 1)) * 2.0;
    c.at = float4(c.uv.x * 2.0 - 1.0, 1.0 - c.uv.y * 2.0, 0.0, 1.0);
    return c;
}
// Wine's builtin d3dcompiler_47 lacks SM4 `isfinite()`; range check handles NaN, +/-Inf, and < 0.
float4 clean(float4 v) { return (v >= 0.0 && v <= 3.402823e38) ? v : 0.0; }
float4 at_plane(float2 uv) {
    float2 f = (uv - place.xy) / (place.zw - place.xy);
    if (any(f < 0.0) || any(f > 1.0)) return 0.0;
    return clean(plane.SampleLevel(stretch, f, 0));
}
float3 at_scene(float2 uv) { return clean(scene.SampleLevel(stretch, uv, 0)).rgb; }
bool opaque_black(float4 o) { return o.a > 0.98 && max(o.r, max(o.g, o.b)) < 0.02; }
bool black_row(float y) {
    [unroll]
    for (uint i = 0; i < 5; ++i) {
        float x = lerp(place.x, place.z, (i + 0.5) / 5.0);
        if (!opaque_black(at_plane(float2(x, y)))) return false;
    }
    return true;
}
bool inset_x() { return place.x > 0.002; }
bool inset_y() { return place.y > 0.002; }
bool menu_open() {
    float covered = 0;
    float w = place.z - place.x;
    float h = place.w - place.y;
    [unroll]
    for (uint i = 0; i < 6; ++i) {
        float t = 0.2 + 0.12 * i;
        float y = lerp(place.y, place.w, t);
        float x = lerp(place.x, place.z, t);
        covered += at_plane(float2(place.x + 0.004 * w, y)).a + at_plane(float2(place.z - 0.004 * w, y)).a
            + at_plane(float2(x, place.y + 0.004 * h)).a + at_plane(float2(x, place.w - 0.004 * h)).a;
    }
    return covered >= 24 * 0.9;
}
bool letterbox() {
    float h = place.w - place.y;
    return black_row(place.y + 0.004 * h) && black_row(place.w - 0.004 * h) && !black_row(lerp(place.y, place.w, 0.5));
}
float3 menu_background(float2 uv) {
    uint width, height;
    scene.GetDimensions(width, height);
    float aspect = float(width) / max(float(height), 1.0);
    float3 sum = 0;
    [loop]
    for (uint i = 0; i < 64; ++i) {
        float r = 0.015 * sqrt((i + 0.5) / 64.0);
        float a = i * 2.39996323;
        sum += at_scene(clamp(uv + float2(cos(a), sin(a) * aspect) * r, 0.0005, 0.9995));
    }
    return sum / 64.0 * 0.4;
}
float edge_distance(float2 uv) {
    if (inset_x()) return min(uv.x - place.x, place.z - uv.x);
    uint width, height;
    scene.GetDimensions(width, height);
    return min(uv.y - place.y, place.w - uv.y) * float(height) / max(float(width), 1.0);
}
float4 texel(Corner c) : SV_Target {
    float4 o = at_plane(c.uv);
    static const float FADE = 0.0075;
    [branch]
    if (sides != 0 && (inset_x() || inset_y())) {
        float d = edge_distance(c.uv);
        [branch]
        if (d < FADE && menu_open()) {
            float3 under = o.rgb + at_scene(c.uv) * (1.0 - saturate(o.a));
            return float4(lerp(menu_background(c.uv), under, smoothstep(0.0, FADE, d)), 1.0);
        }
        [branch]
        if (d < 0 && letterbox() && (inset_y() || black_row(c.uv.y))) return float4(0, 0, 0, 1);
    }
    return o;
}
"#;

const VIEWS: u32 = 128;

fn menu_sides() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_MENU_SIDES").map_or(true, |v| v.trim() != "0"))
}

/// Where a plane of `plane` pixels goes in a target of `size`: all of it,
/// unless its shape differs from the target's by more than 1%; then centred
/// at its own shape.
fn place(plane: [u64; 2], size: [u32; 2]) -> [f32; 4] {
    let (pw, ph) = (plane[0] as f64, plane[1] as f64);
    let (w, h) = (f64::from(size[0]), f64::from(size[1]));
    if pw <= 0.0 || ph <= 0.0 || w <= 0.0 || h <= 0.0 {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let ratio = (pw / ph) / (w / h);
    if (ratio - 1.0).abs() <= 0.01 {
        [0.0, 0.0, 1.0, 1.0]
    } else if ratio < 1.0 {
        let x = ((1.0 - ratio) / 2.0) as f32;
        [x, 0.0, 1.0 - x, 1.0]
    } else {
        let y = ((1.0 - 1.0 / ratio) / 2.0) as f32;
        [0.0, y, 1.0, 1.0 - y]
    }
}

struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    root: ID3D12RootSignature,
    made: Mutex<Vec<(i32, bool, Option<ID3D12PipelineState>)>>,
}

unsafe impl Send for Pass {}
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
            NumDescriptors: 2,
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
                    Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 5 },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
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
        unsafe {
            let mut blob = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
            let blob = blob.expect("serialized root signature");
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
                next: AtomicU32::new(0),
                views,
                root,
                made: Mutex::new(Vec::new()),
            })
        }
    }

    fn pipeline(&self, device: &ID3D12Device, format: DXGI_FORMAT, blend: bool) -> Option<ID3D12PipelineState> {
        let mut made = self.made.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, _, p)) = made.iter().find(|&&(f, b, _)| f == format.0 && b == blend) {
            return p.clone();
        }
        let p = match self.build(device, format, blend) {
            Ok(p) => Some(p),
            Err(e) => {
                tracing::warn!(format = format.0, blend, error = %e, "present planes: pipeline refused");
                None
            }
        };
        made.push((format.0, blend, p.clone()));
        p
    }

    fn build(&self, device: &ID3D12Device, format: DXGI_FORMAT, blend: bool) -> windows::core::Result<ID3D12PipelineState> {
        use windows::core::s;
        let vs = crate::host::compile(SOURCE, s!("corner"), s!("vs_5_1"))?;
        let ps = crate::host::compile(SOURCE, s!("texel"), s!("ps_5_1"))?;
        let mut target = D3D12_RENDER_TARGET_BLEND_DESC {
            RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
            ..Default::default()
        };
        if blend {
            target.BlendEnable = true.into();
            target.SrcBlend = D3D12_BLEND_ONE;
            target.DestBlend = D3D12_BLEND_INV_SRC_ALPHA;
            target.BlendOp = D3D12_BLEND_OP_ADD;
            target.SrcBlendAlpha = D3D12_BLEND_ONE;
            target.DestBlendAlpha = D3D12_BLEND_INV_SRC_ALPHA;
            target.BlendOpAlpha = D3D12_BLEND_OP_ADD;
        }
        let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(self.root.clone())),
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vs.as_ptr().cast(), BytecodeLength: vs.len() },
            PS: D3D12_SHADER_BYTECODE { pShaderBytecode: ps.as_ptr().cast(), BytecodeLength: ps.len() },
            BlendState: D3D12_BLEND_DESC {
                AlphaToCoverageEnable: false.into(),
                IndependentBlendEnable: false.into(),
                RenderTarget: [target; 8],
            },
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC {
                FillMode: D3D12_FILL_MODE_SOLID,
                CullMode: D3D12_CULL_MODE_NONE,
                ..Default::default()
            },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        desc.RTVFormats[0] = format;
        unsafe {
            let _root = std::mem::ManuallyDrop::take(&mut desc.pRootSignature);
            device.CreateGraphicsPipelineState(&desc)
        }
    }
}

/// Whether a plane of `plane` pixels is centred in a target of `size`
/// rather than covering it ([`place`]).
pub(crate) fn centred(plane: [u32; 2], size: [u32; 2]) -> bool {
    place([u64::from(plane[0]), u64::from(plane[1])], size) != [0.0, 0.0, 1.0, 1.0]
}

/// Records into `list`, a list of the layer's own, the draw of `plane`
/// over `back`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
    plane: &ID3D12Resource,
    viewed: DXGI_FORMAT,
    blend: bool,
    under: Option<(&ID3D12Resource, DXGI_FORMAT)>,
) -> bool {
    let Some(pass) = pass(&host.device) else { return false };
    let Some(pipeline) = pass.pipeline(&host.device, format, blend) else { return false };
    let slot = (pass.next.fetch_add(1, Ordering::Relaxed) % (VIEWS / 2)) * 2;
    let view = |format: DXGI_FORMAT| D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() },
        },
    };
    let cpu = |i: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((slot + i) * pass.step) as usize };
    let gpu = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) };
    let desc = unsafe { plane.GetDesc() };
    let at = place([desc.Width, u64::from(desc.Height)], size);
    let sides = under.is_some() && blend && at != [0.0, 0.0, 1.0, 1.0] && menu_sides();
    let mut constants = [0u32; 5];
    for (c, v) in constants.iter_mut().zip(at) {
        *c = v.to_bits();
    }
    constants[4] = u32::from(sides);
    let (below, below_viewed) = under.unwrap_or((plane, viewed));
    let target = host.rtv(0, Some(back), None);
    unsafe {
        host.device.CreateShaderResourceView(plane, Some(&view(viewed)), cpu(0));
        crate::shows::wrote(cpu(0), Some(plane), "as a pass's view of a plane");
        host.device.CreateShaderResourceView(below, Some(&view(below_viewed)), cpu(1));
        crate::shows::wrote(cpu(1), Some(below), "as a pass's view of the picture under a plane");
        list.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        list.SetGraphicsRootSignature(&pass.root);
        list.SetPipelineState(&pipeline);
        list.SetGraphicsRootDescriptorTable(0, gpu);
        list.SetGraphicsRoot32BitConstants(1, constants.len() as u32, constants.as_ptr().cast(), 0);
        list.OMSetRenderTargets(1, Some(&target), false, None);
        list.RSSetViewports(&[D3D12_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: size[0] as f32,
            Height: size[1] as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }]);
        list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: size[0] as i32, bottom: size[1] as i32 }]);
        list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        list.DrawInstanced(3, 1, 0, 0);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::place;

    #[test]
    fn a_16_9_interface_is_centred_in_21_9() {
        let [x0, y0, x1, y1] = place([3840, 2160], [3440, 1440]);
        assert_eq!((y0, y1), (0.0, 1.0));
        assert!((x0 - 440.0 / 3440.0).abs() < 1e-6 && (x1 - 3000.0 / 3440.0).abs() < 1e-6);
    }

    #[test]
    fn a_plane_of_the_window_shape_covers_it() {
        assert_eq!(place([3840, 2160], [2560, 1440]), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(place([3440, 1440], [3440, 1440]), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(place([1920, 1080], [1366, 768]), [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn a_16_9_interface_is_letterboxed_in_16_10() {
        let [x0, y0, x1, y1] = place([3840, 2160], [1920, 1200]);
        assert_eq!((x0, x1), (0.0, 1.0));
        assert!((y0 - 60.0 / 1200.0).abs() < 1e-6 && (y1 - 1140.0 / 1200.0).abs() < 1e-6);
    }
}
