//! Native `wgpu 24` GPU Renderer for Backend-Neutral `DisplayList` IR
//! (`REND-01`..`REND-09`, `ADR-007`, `ADR-0013`, `ADR-0014`).
//!
//! Zero `winit` dependency: accepts `(&wgpu::Device, &wgpu::Queue, wgpu::TextureFormat)` so it
//! embeds directly inside `axiom-runtime::Renderer` (with `LoadOp::Load` & `UiViewport`),
//! inside standalone `winit 0.30` desktop apps, AND inside headless offscreen CI tests.

use crate::cpu_ref::{shape_coverage, CpuImage};
use crate::tessellate::{
    color_to_profile_rgba, tessellate_arc_stroke, tessellate_gradient_fill,
    tessellate_polyline_stroke, tessellate_shape_fill, UiVertex,
};
use crate::text::FontSystem;
use axiom_ui_core::{
    Affine2D, BlendMode, Color, ColorProfile, DisplayCmd, DisplayList, FillRule, FilterOp,
    NineSliceCenter, PaintFill, Rect, ResourceHandle, Shape, TextAlign, UiError,
};
use bytemuck::{Pod, Zeroable};
use indexmap::IndexMap;
use std::collections::HashMap;
use std::time::Instant;
use wgpu::util::DeviceExt;

const ATLAS_SIZE: u32 = 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiViewport {
    pub origin_px: [f32; 2],
    pub size_px: [u32; 2],
    pub logical_size: [f32; 2],
    pub scale_factor: f32,
    pub scissor_px: Option<[u32; 4]>,
}

impl UiViewport {
    pub fn full(width_px: u32, height_px: u32, scale_factor: f32) -> Self {
        let sf = scale_factor.max(0.5);
        Self {
            origin_px: [0.0, 0.0],
            size_px: [width_px.max(1), height_px.max(1)],
            logical_size: [width_px as f32 / sf, height_px as f32 / sf],
            scale_factor: sf,
            scissor_px: None,
        }
    }
}

/// Texture sampling filter for uploaded UI images (`N10`, `M10a`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextureFilter {
    #[default]
    Linear,
    Nearest,
}

#[derive(Debug, Clone, Default)]
pub struct GpuFrameStats {
    pub draw_calls: u32,
    pub triangles: u32,
    pub offscreen_layers: u32,
    pub offscreen_bytes: u64,
    pub offscreen_pool_reuses: u32,
    pub glyph_uploads: u32,
    pub atlas_pages: u32,
    pub cpu_encode_ms: f64,
    pub gpu_time_ms: Option<f64>,
    pub adapter_name: String,
    pub backend: String,
    /// True when the renderer replayed cached GPU vertex/index buffers with zero shaping/tessellation (`B1`, `M10a`).
    pub batch_cache_hit: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GlobalsUniform {
    viewport_px: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct CompositeUniform {
    opacity: f32,
    blend_mode: u32, // 0=SourceOver, 1=Multiply, 2=Screen, 3=Lighter
    use_mask: u32,
    blur_radius: f32,
    brightness: f32,
    tex_w: f32,
    tex_h: f32,
    backdrop_blur_radius: f32,
    layer_uv_bounds: [f32; 4], // [u0, v0, u1, v1]
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct MaterialUniform {
    viewport_px: [f32; 2],
    time_s: f32,
    p0: f32,
    p1: f32,
    p2: f32,
    p3: f32,
    _pad: f32,
}

const GEOMETRY_WGSL: &str = r#"
struct Globals {
    viewport_px: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};
struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let ndc_x = (in.pos.x / globals.viewport_px.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / globals.viewport_px.y) * 2.0;
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_solid(in: VsOut) -> @location(0) vec4<f32> {
    return in.color;
}
"#;

const TEXTURED_WGSL: &str = r#"
struct Globals {
    viewport_px: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var t_tex: texture_2d<f32>;
@group(1) @binding(1) var s_tex: sampler;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};
struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let ndc_x = (in.pos.x / globals.viewport_px.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / globals.viewport_px.y) * 2.0;
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_glyph(in: VsOut) -> @location(0) vec4<f32> {
    let cov = textureSample(t_tex, s_tex, in.uv).r;
    let a = in.color.a * cov;
    return vec4<f32>(in.color.rgb * cov, a);
}

@fragment
fn fs_image(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(t_tex, s_tex, in.uv);
    return texel * in.color;
}

@fragment
fn fs_image_premul(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(t_tex, s_tex, in.uv);
    return vec4<f32>(texel.rgb * texel.a * in.color.rgb, texel.a * in.color.a);
}
"#;

const COMPOSITE_WGSL: &str = r#"
struct Params {
    opacity: f32,
    blend_mode: u32,
    use_mask: u32,
    blur_radius: f32,
    brightness: f32,
    tex_w: f32,
    tex_h: f32,
    backdrop_blur_radius: f32,
    layer_uv_bounds: vec4<f32>,
};
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var t_layer: texture_2d<f32>;
@group(0) @binding(2) var t_mask: texture_2d<f32>;
@group(0) @binding(3) var t_backdrop: texture_2d<f32>;
@group(0) @binding(4) var s_lin: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) idx: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    let p = pos[idx];
    var out: VsOut;
    out.clip_pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn sample_blurred(tex: texture_2d<f32>, uv: vec2<f32>, radius: f32) -> vec4<f32> {
    if (radius <= 0.5) {
        return textureSample(tex, s_lin, uv);
    }
    let dx = radius / max(params.tex_w, 1.0);
    let dy = radius / max(params.tex_h, 1.0);
    var acc = vec4<f32>(0.0);
    for (var oy: i32 = -2; oy <= 2; oy = oy + 1) {
        for (var ox: i32 = -2; ox <= 2; ox = ox + 1) {
            let off = vec2<f32>(f32(ox) * dx * 0.5, f32(oy) * dy * 0.5);
            acc = acc + textureSample(tex, s_lin, clamp(uv + off, vec2<f32>(0.0), vec2<f32>(1.0)));
        }
    }
    return acc / 25.0;
}

@fragment
fn fs_composite(in: VsOut) -> @location(0) vec4<f32> {
    var src = sample_blurred(t_layer, in.uv, params.blur_radius);
    src = vec4<f32>(min(src.rgb * params.brightness, vec3<f32>(src.a)), src.a);

    var mask_cov = 1.0;
    if (params.use_mask != 0u) {
        mask_cov = textureSample(t_mask, s_lin, in.uv).a;
        src = src * mask_cov;
    }
    src = src * params.opacity;

    let in_bounds = in.uv.x >= params.layer_uv_bounds.x
        && in.uv.x <= params.layer_uv_bounds.z
        && in.uv.y >= params.layer_uv_bounds.y
        && in.uv.y <= params.layer_uv_bounds.w;

    let raw_dst = textureSample(t_backdrop, s_lin, in.uv);
    var dst = raw_dst;
    if (params.backdrop_blur_radius > 0.5 && in_bounds) {
        let blurred_dst = sample_blurred(t_backdrop, in.uv, params.backdrop_blur_radius);
        let eff_cov = select(1.0, mask_cov, params.use_mask != 0u);
        dst = mix(raw_dst, blurred_dst, eff_cov);
    }
    let sa = clamp(src.a, 0.0, 1.0);
    let da = clamp(dst.a, 0.0, 1.0);

    // 0 = SourceOver
    if (params.blend_mode == 0u) {
        return src + dst * (1.0 - sa);
    }
    // 3 = Lighter
    if (params.blend_mode == 3u) {
        return min(src + dst, vec4<f32>(1.0));
    }

    let cs = select(vec3<f32>(0.0), src.rgb / sa, sa > 1e-6);
    let cd = select(vec3<f32>(0.0), dst.rgb / da, da > 1e-6);
    var b = cs;
    if (params.blend_mode == 1u) {
        // Multiply
        b = cs * cd;
    } else if (params.blend_mode == 2u) {
        // Screen
        b = cs + cd - cs * cd;
    }
    let out_rgb = src.rgb * (1.0 - da) + dst.rgb * (1.0 - sa) + sa * da * b;
    let out_a = sa + da * (1.0 - sa);
    return vec4<f32>(out_rgb, out_a);
}
"#;

/// Built-in default custom material WGSL (glowing holographic sheen for `REND-08`).
pub const DEFAULT_HOLO_MATERIAL_WGSL: &str = r#"
struct MatUniform {
    viewport_px: vec2<f32>,
    time_s: f32,
    p0: f32,
    p1: f32,
    p2: f32,
    p3: f32,
    _pad: f32,
};
@group(0) @binding(0) var<uniform> mat: MatUniform;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};
struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) pos_px: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let ndc_x = (in.pos.x / mat.viewport_px.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / mat.viewport_px.y) * 2.0;
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.pos_px = in.pos;
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let wave = 0.5 + 0.5 * sin(in.pos_px.x * 0.08 + in.pos_px.y * 0.04 + mat.time_s * 3.0);
    let base = vec3<f32>(0.14, 0.24, 0.36);
    let accent = vec3<f32>(0.92, 0.72, 0.32);
    let mix_t = clamp(mat.p0 * wave, 0.0, 1.0);
    let rgb = mix(base, accent, mix_t);
    return vec4<f32>(rgb, 0.92);
}
"#;

/// Strictly validate custom WGSL UI material source via `naga 24` AND verify renderer ABI
/// (`vs_main` Vertex + `fs_main` Fragment + `@group(0) @binding(0)` uniform) BEFORE creating
/// a GPU pipeline (`REND-08`, `P2.7`).
pub fn validate_wgsl_material(wgsl_src: &str) -> Result<(), UiError> {
    validate_wgsl_material_info(wgsl_src).map(|_| ())
}

fn validate_wgsl_material_info(wgsl_src: &str) -> Result<bool, UiError> {
    let module = naga::front::wgsl::parse_str(wgsl_src)
        .map_err(|e| UiError::code("wgsl_parse_error", format!("WGSL parse failed: {e}")))?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    );
    validator.validate(&module).map_err(|e| {
        UiError::code(
            "wgsl_validation_error",
            format!("WGSL validation failed: {e}"),
        )
    })?;

    let has_vs = module
        .entry_points
        .iter()
        .any(|ep| ep.name == "vs_main" && ep.stage == naga::ShaderStage::Vertex);
    let has_fs = module
        .entry_points
        .iter()
        .any(|ep| ep.name == "fs_main" && ep.stage == naga::ShaderStage::Fragment);
    if !has_vs || !has_fs {
        return Err(UiError::code(
            "material_abi_error",
            "custom WGSL material must define both @vertex fn vs_main and @fragment fn fs_main",
        ));
    }
    let has_uniform0 = module.global_variables.iter().any(|(_, gv)| {
        gv.space == naga::AddressSpace::Uniform
            && gv.binding
                == Some(naga::ResourceBinding {
                    group: 0,
                    binding: 0,
                })
    });
    if !has_uniform0 {
        return Err(UiError::code(
            "material_abi_error",
            "custom WGSL material must bind @group(0) @binding(0) uniform buffer",
        ));
    }
    let mut uses_texture = false;
    // Reject undeclared bind groups beyond group(0) uniform + optional group(1) texture/sampler
    for (_, gv) in module.global_variables.iter() {
        if let Some(b) = &gv.binding {
            if b.group == 1 && (b.binding == 0 || b.binding == 1) {
                uses_texture = true;
            } else if !(b.group == 0 && b.binding == 0) {
                return Err(UiError::code(
                    "material_abi_error",
                    format!(
                        "unsupported binding @group({}) @binding({}) in custom UI material",
                        b.group, b.binding
                    ),
                ));
            }
        }
    }
    Ok(uses_texture)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct AtlasKey {
    font_index: usize,
    glyph_id: u16,
    ch: char,
    px_tenths: u32,
    bold: bool,
}

#[derive(Debug, Clone, Copy)]
struct AtlasRegion {
    page_index: usize,
    uv_min: [f32; 2],
    uv_max: [f32; 2],
    w: f32,
    h: f32,
    offset_x: f32,
    offset_y: f32,
}

struct AtlasPage {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    cursor_x: u32,
    cursor_y: u32,
    row_h: u32,
}

const MAX_ATLAS_PAGES: usize = 16;

/// Multi-page generation-safe glyph atlas (`P1.11`): when a page fills mid-frame, allocates a
/// fresh page instead of overwriting the active texture referenced by unsubmitted draws!
struct GlyphAtlas {
    pages: Vec<AtlasPage>,
    entries: HashMap<AtlasKey, AtlasRegion>,
    uploads_this_frame: u32,
}

impl GlyphAtlas {
    fn create_page(
        device: &wgpu::Device,
        tex_bgl: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> AtlasPage {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("axiom_ui_glyph_atlas_page"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("axiom_ui_glyph_atlas_bg"),
            layout: tex_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        AtlasPage {
            texture,
            bind_group,
            cursor_x: 1,
            cursor_y: 1,
            row_h: 0,
        }
    }

    fn new(
        device: &wgpu::Device,
        tex_bgl: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> Self {
        Self {
            pages: vec![Self::create_page(device, tex_bgl, sampler)],
            entries: HashMap::new(),
            uploads_this_frame: 0,
        }
    }

    fn page_bind_group(&self, page_index: usize) -> &wgpu::BindGroup {
        &self.pages[page_index.min(self.pages.len() - 1)].bind_group
    }

    fn get_or_upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        tex_bgl: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        key: AtlasKey,
        raster: &crate::text::RasterizedGlyph,
    ) -> Option<AtlasRegion> {
        if let Some(&reg) = self.entries.get(&key) {
            return Some(reg);
        }
        if raster.width == 0
            || raster.height == 0
            || raster.width + 2 >= ATLAS_SIZE
            || raster.height + 2 >= ATLAS_SIZE
        {
            return None;
        }
        let pad = 1u32;
        let mut page_index = self.pages.len() - 1;
        {
            let page = &mut self.pages[page_index];
            if page.cursor_x + raster.width + pad >= ATLAS_SIZE {
                page.cursor_x = 1;
                page.cursor_y += page.row_h + pad;
                page.row_h = 0;
            }
            if page.cursor_y + raster.height + pad >= ATLAS_SIZE {
                if self.pages.len() < MAX_ATLAS_PAGES {
                    self.pages.push(Self::create_page(device, tex_bgl, sampler));
                    page_index = self.pages.len() - 1;
                } else {
                    return None;
                }
            }
        }
        let page = &mut self.pages[page_index];
        let x = page.cursor_x;
        let y = page.cursor_y;
        page.cursor_x += raster.width + pad;
        page.row_h = page.row_h.max(raster.height);

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &page.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &raster.alpha,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(raster.width),
                rows_per_image: Some(raster.height),
            },
            wgpu::Extent3d {
                width: raster.width,
                height: raster.height,
                depth_or_array_layers: 1,
            },
        );
        self.uploads_this_frame += 1;

        let inv = 1.0 / ATLAS_SIZE as f32;
        let reg = AtlasRegion {
            page_index,
            uv_min: [x as f32 * inv, y as f32 * inv],
            uv_max: [
                (x + raster.width) as f32 * inv,
                (y + raster.height) as f32 * inv,
            ],
            w: raster.width as f32,
            h: raster.height as f32,
            offset_x: raster.offset_x,
            offset_y: raster.offset_y,
        };
        self.entries.insert(key, reg);
        Some(reg)
    }

    /// Clear cached glyph entries and rewind shelf cursors when fonts hot-reload (`G-54`).
    fn clear_entries(&mut self) {
        self.entries.clear();
        self.pages.truncate(1);
        if let Some(p) = self.pages.first_mut() {
            p.cursor_x = 1;
            p.cursor_y = 1;
            p.row_h = 0;
        }
    }
}

struct RegisteredTexture {
    _texture: Option<wgpu::Texture>,
    bind_group: wgpu::BindGroup,
    width: u32,
    height: u32,
    device_generation: u64,
    is_external: bool,
    #[allow(dead_code)]
    color_profile: ColorProfile,
    min_sync_fence: u64,
}

struct RegisteredMaterial {
    pipeline: wgpu::RenderPipeline,
    uses_texture: bool,
}

struct PooledOffscreen {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
}

/// Standalone windowless `wgpu 24` GPU context for headless CI verification & PNG captures.
pub struct HeadlessGpuContext {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_name: String,
    pub backend: String,
    pub supports_timestamps: bool,
}

impl HeadlessGpuContext {
    pub fn new() -> Result<Self, UiError> {
        pollster::block_on(Self::new_async())
    }

    async fn new_async() -> Result<Self, UiError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .or_else(|| {
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter: true,
                }))
            })
            .ok_or_else(|| UiError::code("gpu_adapter", "no wgpu adapter available"))?;

        let info = adapter.get_info();
        let supports_timestamps = adapter.features().contains(
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
        );
        let req_features = if supports_timestamps {
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS
        } else {
            wgpu::Features::empty()
        };

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("axiom_ui_headless_device"),
                    required_features: req_features,
                    required_limits: wgpu::Limits::default(),
                    memory_hints: wgpu::MemoryHints::default(),
                },
                None,
            )
            .await
            .map_err(|e| UiError::code("gpu_device", format!("request_device failed: {e}")))?;

        Ok(Self {
            device,
            queue,
            adapter_name: info.name,
            backend: format!("{:?}", info.backend),
            supports_timestamps,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CachedDrawKind {
    Solid {
        premul: bool,
    },
    Glyph {
        page_index: usize,
    },
    Image {
        handle: ResourceHandle,
        premul: bool,
    },
}

#[derive(Debug, Clone)]
struct CachedDrawOp {
    kind: CachedDrawKind,
    scissor: [u32; 4],
    index_start: u32,
    index_count: u32,
}

#[derive(Debug, Clone, PartialEq)]
struct CachedBatchMeta {
    viewport: UiViewport,
    profile: ColorProfile,
    textures_version: u64,
    atlas_pages: usize,
    atlas_entries: usize,
    list: DisplayList,
}

/// Native `wgpu 24` GPU UI Renderer supporting solid/gradient/polygon shapes, glyph atlas,
/// images, 9-slice, offscreen layers, alpha masks, blend modes, custom WGSL materials, and ExternalSurfaces.
pub struct AxiomWgpuRenderer {
    target_format: wgpu::TextureFormat,
    #[allow(dead_code)]
    globals_bgl: wgpu::BindGroupLayout,
    tex_bgl: wgpu::BindGroupLayout,
    composite_bgl: wgpu::BindGroupLayout,
    material_bgl: wgpu::BindGroupLayout,
    sampler_linear: wgpu::Sampler,
    sampler_nearest: wgpu::Sampler,
    solid_pipeline: wgpu::RenderPipeline,
    solid_pipeline_premul: wgpu::RenderPipeline,
    glyph_pipeline: wgpu::RenderPipeline,
    image_pipeline: wgpu::RenderPipeline,
    image_pipeline_premul: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    materials: IndexMap<String, RegisteredMaterial>,
    glyph_atlas: GlyphAtlas,
    textures: IndexMap<ResourceHandle, RegisteredTexture>,
    textures_version: u64,
    next_auto_texture_id: u32,
    offscreen_pool: Vec<PooledOffscreen>,
    device_generation: u64,
    dummy_white_tex: wgpu::Texture,
    dummy_white_bg: wgpu::BindGroup,
    // Persistent reusable GPU buffers + retained DisplayList batch cache (`B1`, `G-17`, `G-31`)
    globals_buf: wgpu::Buffer,
    globals_bg: wgpu::BindGroup,
    globals_size_px: [u32; 2],
    batch_vb: Option<wgpu::Buffer>,
    batch_vb_cap: u64,
    batch_ib: Option<wgpu::Buffer>,
    batch_ib_cap: u64,
    scratch_verts: Vec<UiVertex>,
    scratch_indices: Vec<u32>,
    cached_ops: Vec<CachedDrawOp>,
    cached_batch_meta: Option<CachedBatchMeta>,
    last_font_generation: u64,
    pub last_stats: GpuFrameStats,
}

impl AxiomWgpuRenderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        let globals_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("axiom_ui_globals_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("axiom_ui_tex_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let composite_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("axiom_ui_composite_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let material_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("axiom_ui_material_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let sampler_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("axiom_ui_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let sampler_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("axiom_ui_sampler_nearest"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<UiVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 8,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 16,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };

        let geom_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("axiom_ui_geom_wgsl"),
            source: wgpu::ShaderSource::Wgsl(GEOMETRY_WGSL.into()),
        });
        let tex_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("axiom_ui_tex_wgsl"),
            source: wgpu::ShaderSource::Wgsl(TEXTURED_WGSL.into()),
        });
        let comp_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("axiom_ui_comp_wgsl"),
            source: wgpu::ShaderSource::Wgsl(COMPOSITE_WGSL.into()),
        });

        let solid_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("axiom_ui_solid_pl"),
            bind_group_layouts: &[&globals_bgl],
            push_constant_ranges: &[],
        });
        let tex_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("axiom_ui_tex_pl"),
            bind_group_layouts: &[&globals_bgl, &tex_bgl],
            push_constant_ranges: &[],
        });
        let comp_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("axiom_ui_comp_pl"),
            bind_group_layouts: &[&composite_bgl],
            push_constant_ranges: &[],
        });

        let solid_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("axiom_ui_solid_pipeline"),
            layout: Some(&solid_layout),
            vertex: wgpu::VertexState {
                module: &geom_sm,
                entry_point: Some("vs_main"),
                buffers: std::slice::from_ref(&vertex_layout),
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &geom_sm,
                entry_point: Some("fs_solid"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let solid_pipeline_premul =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("axiom_ui_solid_pipeline_premul"),
                layout: Some(&solid_layout),
                vertex: wgpu::VertexState {
                    module: &geom_sm,
                    entry_point: Some("vs_main"),
                    buffers: std::slice::from_ref(&vertex_layout),
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &geom_sm,
                    entry_point: Some("fs_solid"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        let glyph_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("axiom_ui_glyph_pipeline"),
            layout: Some(&tex_layout),
            vertex: wgpu::VertexState {
                module: &tex_sm,
                entry_point: Some("vs_main"),
                buffers: std::slice::from_ref(&vertex_layout),
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &tex_sm,
                entry_point: Some("fs_glyph"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let image_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("axiom_ui_image_pipeline"),
            layout: Some(&tex_layout),
            vertex: wgpu::VertexState {
                module: &tex_sm,
                entry_point: Some("vs_main"),
                buffers: std::slice::from_ref(&vertex_layout),
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &tex_sm,
                entry_point: Some("fs_image"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let image_pipeline_premul =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("axiom_ui_image_pipeline_premul"),
                layout: Some(&tex_layout),
                vertex: wgpu::VertexState {
                    module: &tex_sm,
                    entry_point: Some("vs_main"),
                    buffers: &[vertex_layout],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &tex_sm,
                    entry_point: Some("fs_image_premul"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("axiom_ui_composite_pipeline"),
            layout: Some(&comp_layout),
            vertex: wgpu::VertexState {
                module: &comp_sm,
                entry_point: Some("vs_fullscreen"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &comp_sm,
                entry_point: Some("fs_composite"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: None, // composite shader already blends with backdrop_tex!
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let glyph_atlas = GlyphAtlas::new(device, &tex_bgl, &sampler_linear);

        // Fixed Rgba8Unorm 1x1 white fallback works with ANY render target format including HDR Rgba16Float (`G-19`, `B7`).
        let dummy_white_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("axiom_ui_dummy_white"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &dummy_white_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );

        let dummy_white_view = dummy_white_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let dummy_white_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("axiom_ui_dummy_white_bg"),
            layout: &tex_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&dummy_white_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler_linear),
                },
            ],
        });

        let globals_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("axiom_ui_globals_persistent"),
            contents: bytemuck::bytes_of(&GlobalsUniform {
                viewport_px: [1.0, 1.0],
                _pad: [0.0, 0.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("axiom_ui_globals_bg_persistent"),
            layout: &globals_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buf.as_entire_binding(),
            }],
        });

        let mut this = Self {
            target_format,
            globals_bgl,
            tex_bgl,
            composite_bgl,
            material_bgl,
            sampler_linear,
            sampler_nearest,
            solid_pipeline,
            solid_pipeline_premul,
            glyph_pipeline,
            image_pipeline,
            image_pipeline_premul,
            composite_pipeline,
            materials: IndexMap::new(),
            glyph_atlas,
            textures: IndexMap::new(),
            textures_version: 1,
            next_auto_texture_id: 1_000_000,
            offscreen_pool: Vec::new(),
            device_generation: 1,
            dummy_white_tex,
            dummy_white_bg,
            globals_buf,
            globals_bg,
            globals_size_px: [1, 1],
            batch_vb: None,
            batch_vb_cap: 0,
            batch_ib: None,
            batch_ib_cap: 0,
            scratch_verts: Vec::with_capacity(2048),
            scratch_indices: Vec::with_capacity(4096),
            cached_ops: Vec::with_capacity(64),
            cached_batch_meta: None,
            last_font_generation: 0,
            last_stats: GpuFrameStats::default(),
        };
        let _ = this.register_wgsl_material(device, "holo_sheen", DEFAULT_HOLO_MATERIAL_WGSL);
        this
    }

    pub fn device_generation(&self) -> u64 {
        self.device_generation
    }

    /// Notify renderer of GPU device loss/recreation (`P2.8`): increments `device_generation`
    /// and clears pooled offscreen targets and cached GPU batches so stale handles fail preflight explicitly until rebound.
    pub fn on_device_recreated(&mut self) {
        self.device_generation += 1;
        self.offscreen_pool.clear();
        self.cached_batch_meta = None;
        self.cached_ops.clear();
        self.batch_vb = None;
        self.batch_vb_cap = 0;
        self.batch_ib = None;
        self.batch_ib_cap = 0;
    }

    /// Clear cached retained DisplayList GPU batches (next render rebuilds persistent buffers).
    pub fn invalidate_cache(&mut self) {
        self.cached_batch_meta = None;
        self.cached_ops.clear();
    }

    /// Pre-warm glyph atlas & persistent vertex/index GPU buffers ahead of frame 0 (`B4`, `G-4`, `G-13`).
    pub fn warm_up(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        fonts: &FontSystem,
        preload_chars: Option<&str>,
        dpi_scale: f32,
    ) {
        let chars = preload_chars.unwrap_or(
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789 .,:/-+%()[]{}!?'\"·",
        );
        let scale = dpi_scale.clamp(0.5, 4.0);
        for &logical_size in &[12.0f32, 14.0, 16.0, 18.0] {
            for &weight in &[400u16, 600] {
                let shaped =
                    fonts.shape_text_styled(chars, "sans", logical_size, weight, None, scale);
                let px_tenths = ((logical_size * scale) * 10.0).round().max(10.0) as u32;
                let bold = weight >= 650;
                for g in &shaped.glyphs {
                    let key = AtlasKey {
                        font_index: g.font_index,
                        glyph_id: g.glyph_id,
                        ch: g.ch,
                        px_tenths,
                        bold,
                    };
                    let _ = self.glyph_atlas.get_or_upload(
                        device,
                        queue,
                        &self.tex_bgl,
                        &self.sampler_linear,
                        key,
                        &g.raster,
                    );
                }
            }
        }
        // Pre-allocate modest persistent vertex & index buffers so frame 0 does zero buffer creation.
        self.ensure_batch_buffers(
            device,
            (2048 * std::mem::size_of::<UiVertex>()) as u64,
            (4096 * std::mem::size_of::<u32>()) as u64,
        );
    }

    /// Allocate a unique generation-checked `ResourceHandle` for host-managed images (`G-37`).
    pub fn allocate_texture_handle(&mut self) -> ResourceHandle {
        let id = self.next_auto_texture_id;
        self.next_auto_texture_id = self.next_auto_texture_id.wrapping_add(1).max(1_000_000);
        ResourceHandle::new(id, (self.device_generation as u32).max(1))
    }

    pub fn atlas_page_count(&self) -> usize {
        self.glyph_atlas.pages.len()
    }

    pub fn offscreen_pool_len(&self) -> usize {
        self.offscreen_pool.len()
    }

    /// Validate custom WGSL via `naga 24` and compile a custom UI material pipeline (`REND-08`).
    pub fn register_wgsl_material(
        &mut self,
        device: &wgpu::Device,
        material_id: impl Into<String>,
        wgsl_src: &str,
    ) -> Result<(), UiError> {
        let uses_texture = validate_wgsl_material_info(wgsl_src)?;
        let id = material_id.into();
        let sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(&id),
            source: wgpu::ShaderSource::Wgsl(wgsl_src.into()),
        });
        let bgls: Vec<&wgpu::BindGroupLayout> = if uses_texture {
            vec![&self.material_bgl, &self.tex_bgl]
        } else {
            vec![&self.material_bgl]
        };
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("axiom_ui_mat_pl"),
            bind_group_layouts: &bgls,
            push_constant_ranges: &[],
        });
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<UiVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 8,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 16,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(&id),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &sm,
                entry_point: Some("vs_main"),
                buffers: &[vertex_layout],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sm,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        self.materials.insert(
            id,
            RegisteredMaterial {
                pipeline,
                uses_texture,
            },
        );
        Ok(())
    }

    /// Upload an RGBA8 image into GPU memory under a generation-checked `ResourceHandle`.
    pub fn upload_rgba_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        handle: ResourceHandle,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) {
        self.upload_rgba_texture_filtered(
            device,
            queue,
            handle,
            width,
            height,
            rgba,
            TextureFilter::Linear,
        );
    }

    /// Upload an RGBA8 image with explicit `TextureFilter` (`Linear` or `Nearest`, `N10`).
    #[allow(clippy::too_many_arguments)]
    pub fn upload_rgba_texture_filtered(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        handle: ResourceHandle,
        width: u32,
        height: u32,
        rgba: &[u8],
        filter: TextureFilter,
    ) {
        let format = if self.target_format.is_srgb() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("axiom_ui_image"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = match filter {
            TextureFilter::Linear => &self.sampler_linear,
            TextureFilter::Nearest => &self.sampler_nearest,
        };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("axiom_ui_image_bg"),
            layout: &self.tex_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        self.textures.insert(
            handle,
            RegisteredTexture {
                _texture: Some(texture),
                bind_group,
                width,
                height,
                device_generation: self.device_generation,
                is_external: false,
                color_profile: if self.target_format.is_srgb() {
                    ColorProfile::LinearPremultiplied
                } else {
                    ColorProfile::SrgbCompatibility
                },
                min_sync_fence: 0,
            },
        );
        self.textures_version = self.textures_version.wrapping_add(1);
    }

    /// Auto-allocate a `ResourceHandle` and upload straight or premultiplied RGBA8 pixels (`G-37`, `N10`).
    #[allow(clippy::too_many_arguments)]
    pub fn upload_rgba_auto(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba: &[u8],
        premultiplied_input: bool,
        filter: TextureFilter,
    ) -> ResourceHandle {
        let handle = self.allocate_texture_handle();
        if premultiplied_input {
            let mut straight = Vec::with_capacity(rgba.len());
            for px in rgba.as_chunks::<4>().0 {
                let a = px[3];
                if a == 0 || a == 255 {
                    straight.extend_from_slice(px);
                } else {
                    let inv = 255.0 / a as f32;
                    straight.push(((px[0] as f32 * inv).round().clamp(0.0, 255.0)) as u8);
                    straight.push(((px[1] as f32 * inv).round().clamp(0.0, 255.0)) as u8);
                    straight.push(((px[2] as f32 * inv).round().clamp(0.0, 255.0)) as u8);
                    straight.push(a);
                }
            }
            self.upload_rgba_texture_filtered(
                device, queue, handle, width, height, &straight, filter,
            );
        } else {
            self.upload_rgba_texture_filtered(device, queue, handle, width, height, rgba, filter);
        }
        handle
    }

    /// Bind an externally owned `wgpu::TextureView` (e.g., 3D scene RenderTexture — `REND-09`).
    pub fn bind_external_surface(
        &mut self,
        device: &wgpu::Device,
        handle: ResourceHandle,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        self.bind_external_surface_ex(
            device,
            handle,
            view,
            width,
            height,
            ColorProfile::SrgbCompatibility,
            0,
        );
    }

    /// Bind an external surface with explicit color profile and producer fence ordering (`P2.8`).
    #[allow(clippy::too_many_arguments)]
    pub fn bind_external_surface_ex(
        &mut self,
        device: &wgpu::Device,
        handle: ResourceHandle,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        color_profile: ColorProfile,
        min_sync_fence: u64,
    ) {
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("axiom_ui_ext_surface_bg"),
            layout: &self.tex_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler_linear),
                },
            ],
        });
        self.textures.insert(
            handle,
            RegisteredTexture {
                _texture: None,
                bind_group,
                width,
                height,
                device_generation: self.device_generation,
                is_external: true,
                color_profile,
                min_sync_fence,
            },
        );
        self.textures_version = self.textures_version.wrapping_add(1);
    }

    pub fn release_texture(&mut self, handle: ResourceHandle) {
        if self.textures.shift_remove(&handle).is_some() {
            self.textures_version = self.textures_version.wrapping_add(1);
        }
    }

    /// Preflight-validate all texture handles, external surfaces, device generations, sync fences,
    /// `src_rect` bounds, 9-slice margins, and registered materials before encoding GPU passes (`P1.9`, `P2.8`).
    pub fn preflight_display_list(&self, list: &DisplayList) -> Result<(), UiError> {
        self.preflight_cmds(&list.commands)
    }

    fn preflight_cmds(&self, cmds: &[DisplayCmd]) -> Result<(), UiError> {
        for cmd in cmds {
            match cmd {
                DisplayCmd::Group { children, .. }
                | DisplayCmd::Clip { children, .. }
                | DisplayCmd::Layer { children, .. } => {
                    self.preflight_cmds(children)?;
                }
                DisplayCmd::DrawImage {
                    texture,
                    src_rect,
                    nine_slice,
                    ..
                } => {
                    let tex = self.textures.get(texture).ok_or_else(|| {
                        UiError::code(
                            "unregistered_texture",
                            format!(
                                "texture handle ({}, gen {}) is not registered",
                                texture.id, texture.generation
                            ),
                        )
                    })?;
                    if tex.device_generation != self.device_generation {
                        return Err(UiError::code(
                            "stale_device_resource",
                            format!(
                                "texture ({}, gen {}) belongs to stale device generation {} (current {})",
                                texture.id, texture.generation, tex.device_generation, self.device_generation
                            ),
                        ));
                    }
                    if src_rect.x < -1e-3
                        || src_rect.y < -1e-3
                        || src_rect.right() > tex.width as f32 + 1e-2
                        || src_rect.bottom() > tex.height as f32 + 1e-2
                    {
                        return Err(UiError::code(
                            "invalid_src_rect",
                            format!(
                                "src_rect {:?} exceeds texture bounds {}x{}",
                                src_rect, tex.width, tex.height
                            ),
                        ));
                    }
                    // Oversized nine-slice margins (ml + mr > src_rect.w or mt + mb > src_rect.h)
                    // are scaled down proportionally during tessellation (`G-52`, matching CSS/egui)
                    // rather than rejecting the entire DisplayList.
                    let _ = nine_slice;
                }
                DisplayCmd::DrawMesh {
                    texture: Some(tex_handle),
                    ..
                } => {
                    let tex = self.textures.get(tex_handle).ok_or_else(|| {
                        UiError::code(
                            "unregistered_texture",
                            format!(
                                "mesh texture handle ({}, gen {}) is not registered",
                                tex_handle.id, tex_handle.generation
                            ),
                        )
                    })?;
                    if tex.device_generation != self.device_generation {
                        return Err(UiError::code(
                            "stale_device_resource",
                            format!(
                                "mesh texture ({}, gen {}) belongs to stale device generation {} (current {})",
                                tex_handle.id, tex_handle.generation, tex.device_generation, self.device_generation
                            ),
                        ));
                    }
                }
                DisplayCmd::DrawExternalSurface {
                    surface,
                    src_rect,
                    sync_fence,
                    ..
                } => {
                    let tex = self.textures.get(surface).ok_or_else(|| {
                        UiError::code(
                            "unregistered_external_surface",
                            format!(
                                "external surface ({}, gen {}) is not registered",
                                surface.id, surface.generation
                            ),
                        )
                    })?;
                    if !tex.is_external {
                        return Err(UiError::code(
                            "not_external_surface",
                            format!(
                                "resource ({}, gen {}) was uploaded as a static image, not bound as an external surface",
                                surface.id, surface.generation
                            ),
                        ));
                    }
                    if tex.device_generation != self.device_generation {
                        return Err(UiError::code(
                            "stale_device_resource",
                            format!(
                                "external surface ({}, gen {}) belongs to stale device generation {} (current {})",
                                surface.id, surface.generation, tex.device_generation, self.device_generation
                            ),
                        ));
                    }
                    if tex.min_sync_fence > 0 && *sync_fence < tex.min_sync_fence {
                        return Err(UiError::code(
                            "stale_sync_fence",
                            format!(
                                "external surface fence {} is older than required producer fence {}",
                                sync_fence, tex.min_sync_fence
                            ),
                        ));
                    }
                    if src_rect.x < -1e-3
                        || src_rect.y < -1e-3
                        || src_rect.right() > tex.width as f32 + 1e-2
                        || src_rect.bottom() > tex.height as f32 + 1e-2
                    {
                        return Err(UiError::code(
                            "invalid_src_rect",
                            format!(
                                "external src_rect {:?} exceeds surface bounds {}x{}",
                                src_rect, tex.width, tex.height
                            ),
                        ));
                    }
                }
                DisplayCmd::DrawMaterial {
                    material_id,
                    textures,
                    ..
                } => {
                    if !self.materials.contains_key(material_id) {
                        return Err(UiError::code(
                            "unregistered_material",
                            format!("custom WGSL material '{material_id}' is not registered"),
                        ));
                    }
                    for handle in textures {
                        let tex = self.textures.get(handle).ok_or_else(|| {
                            UiError::code(
                                "unregistered_texture",
                                format!(
                                    "material texture ({}, gen {}) is not registered",
                                    handle.id, handle.generation
                                ),
                            )
                        })?;
                        if tex.device_generation != self.device_generation {
                            return Err(UiError::code(
                                "stale_device_resource",
                                format!(
                                    "material texture ({}, gen {}) belongs to stale device generation",
                                    handle.id, handle.generation
                                ),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn acquire_offscreen(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        label: &'static str,
        stats: &mut GpuFrameStats,
    ) -> wgpu::Texture {
        let w = width.max(1);
        let h = height.max(1);
        if let Some(pos) = self
            .offscreen_pool
            .iter()
            .position(|p| p.width == w && p.height == h)
        {
            let pooled = self.offscreen_pool.swap_remove(pos);
            stats.offscreen_pool_reuses += 1;
            return pooled.texture;
        }
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        stats.offscreen_bytes += (w as u64) * (h as u64) * 4;
        tex
    }

    fn release_offscreen(&mut self, width: u32, height: u32, texture: wgpu::Texture) {
        if self.offscreen_pool.len() < 16 {
            self.offscreen_pool.push(PooledOffscreen {
                width: width.max(1),
                height: height.max(1),
                texture,
            });
        }
    }

    fn ensure_globals(&mut self, queue: &wgpu::Queue, size_px: [u32; 2]) {
        let w = size_px[0].max(1);
        let h = size_px[1].max(1);
        if self.globals_size_px != [w, h] {
            let uniform = GlobalsUniform {
                viewport_px: [w as f32, h as f32],
                _pad: [0.0, 0.0],
            };
            queue.write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&uniform));
            self.globals_size_px = [w, h];
        }
    }

    fn ensure_batch_buffers(&mut self, device: &wgpu::Device, need_vb: u64, need_ib: u64) {
        let req_vb = need_vb.max(256).next_power_of_two();
        if self.batch_vb.is_none() || self.batch_vb_cap < need_vb {
            self.batch_vb = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("axiom_ui_persistent_vb"),
                size: req_vb,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.batch_vb_cap = req_vb;
        }
        let req_ib = need_ib.max(256).next_power_of_two();
        if self.batch_ib.is_none() || self.batch_ib_cap < need_ib {
            self.batch_ib = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("axiom_ui_persistent_ib"),
                size: req_ib,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.batch_ib_cap = req_ib;
        }
    }

    /// Encode a validated `DisplayList` directly into the host's `&mut wgpu::CommandEncoder`
    /// and `&wgpu::TextureView` with ZERO internal `queue.submit` calls (`B1`, `B3`, `G-1`, `G-17`, `G-31`).
    ///
    /// Pass `backdrop_texture: Some(tex)` when the `DisplayList` uses `Layer` blend/backdrop effects
    /// that must read back from the destination texture; simple HUDs and pure-opacity layers work
    /// with `backdrop_texture: None`.
    #[allow(clippy::too_many_arguments)]
    pub fn encode_to_view<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        backdrop_texture: Option<&wgpu::Texture>,
        viewport: UiViewport,
        list: &DisplayList,
        fonts: &FontSystem,
        clear_color: Option<Color>,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'a>>,
    ) -> Result<GpuFrameStats, UiError> {
        list.validate()?;
        self.preflight_display_list(list)?;
        let t0 = Instant::now();
        self.glyph_atlas.uploads_this_frame = 0;

        // Automatically flush GPU glyph atlas & batch cache when fonts are replaced/removed (`G-54`)
        let font_gen = fonts.font_generation();
        if self.last_font_generation != font_gen {
            if self.last_font_generation != 0 {
                self.glyph_atlas.clear_entries();
                self.invalidate_cache();
            }
            self.last_font_generation = font_gen;
        }

        let effective_profile = if self.target_format.is_srgb() {
            ColorProfile::LinearPremultiplied
        } else {
            list.color_profile
        };

        let mut stats = GpuFrameStats {
            draw_calls: 0,
            triangles: 0,
            offscreen_layers: 0,
            offscreen_bytes: 0,
            offscreen_pool_reuses: 0,
            glyph_uploads: 0,
            atlas_pages: self.glyph_atlas.pages.len() as u32,
            cpu_encode_ms: 0.0,
            gpu_time_ms: None,
            adapter_name: self.last_stats.adapter_name.clone(),
            backend: self.last_stats.backend.clone(),
            batch_cache_hit: false,
        };

        let root_xform = Affine2D::translate(viewport.origin_px[0], viewport.origin_px[1]).compose(
            Affine2D::scale(viewport.scale_factor, viewport.scale_factor),
        );
        let base_scissor =
            viewport
                .scissor_px
                .unwrap_or([0, 0, viewport.size_px[0], viewport.size_px[1]]);

        self.ensure_globals(queue, viewport.size_px);

        // Fast retained single-pass path: zero per-frame buffer creation, and when the DisplayList
        // is unchanged, ZERO shaping, ZERO tessellation, and ZERO vertex uploads (`B1`, `G-17`, `G-31`).
        if can_use_fast_batch(&list.commands, root_xform) {
            let cache_hit = self.cached_batch_meta.as_ref().is_some_and(|m| {
                m.viewport == viewport
                    && m.profile == effective_profile
                    && m.textures_version == self.textures_version
                    && m.atlas_pages == self.glyph_atlas.pages.len()
                    && m.atlas_entries == self.glyph_atlas.entries.len()
                    && m.list == *list
            });
            if !cache_hit {
                self.build_fast_batch(
                    device,
                    queue,
                    viewport.size_px,
                    &list.commands,
                    effective_profile,
                    root_xform,
                    base_scissor,
                    fonts,
                );
                self.cached_batch_meta = Some(CachedBatchMeta {
                    viewport,
                    profile: effective_profile,
                    textures_version: self.textures_version,
                    atlas_pages: self.glyph_atlas.pages.len(),
                    atlas_entries: self.glyph_atlas.entries.len(),
                    list: list.clone(),
                });
            } else {
                stats.batch_cache_hit = true;
            }
            self.replay_fast_batch(
                encoder,
                target_view,
                effective_profile,
                clear_color,
                timestamp_writes,
                &mut stats,
            );
        } else {
            if let Some(cc) = clear_color {
                let cf = match effective_profile {
                    ColorProfile::SrgbCompatibility => cc.to_srgb_f32(),
                    ColorProfile::LinearPremultiplied => cc.to_linear_f32(),
                };
                let _rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("axiom_ui_clear"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: cf[0] as f64,
                                g: cf[1] as f64,
                                b: cf[2] as f64,
                                a: cf[3] as f64,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
            }
            self.render_cmds_into(
                device,
                queue,
                encoder,
                target_view,
                backdrop_texture,
                viewport.size_px,
                &list.commands,
                effective_profile,
                root_xform,
                base_scissor,
                fonts,
                &mut stats,
            )?;
            let _ = timestamp_writes;
        }

        stats.glyph_uploads = self.glyph_atlas.uploads_this_frame;
        stats.atlas_pages = self.glyph_atlas.pages.len() as u32;
        stats.cpu_encode_ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.last_stats = stats.clone();
        Ok(stats)
    }

    #[allow(clippy::too_many_arguments)]
    fn build_fast_batch(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size_px: [u32; 2],
        cmds: &[DisplayCmd],
        profile: ColorProfile,
        world: Affine2D,
        scissor: [u32; 4],
        fonts: &FontSystem,
    ) {
        self.scratch_verts.clear();
        self.scratch_indices.clear();
        self.cached_ops.clear();
        self.collect_fast_batch_cmds(device, queue, size_px, cmds, profile, world, scissor, fonts);

        if !self.scratch_verts.is_empty() && !self.scratch_indices.is_empty() {
            let need_vb = (self.scratch_verts.len() * std::mem::size_of::<UiVertex>()) as u64;
            let need_ib = (self.scratch_indices.len() * std::mem::size_of::<u32>()) as u64;
            self.ensure_batch_buffers(device, need_vb, need_ib);
            if let Some(ref vb) = self.batch_vb {
                queue.write_buffer(vb, 0, bytemuck::cast_slice(&self.scratch_verts));
            }
            if let Some(ref ib) = self.batch_ib {
                queue.write_buffer(ib, 0, bytemuck::cast_slice(&self.scratch_indices));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_fast_batch_cmds(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size_px: [u32; 2],
        cmds: &[DisplayCmd],
        profile: ColorProfile,
        world: Affine2D,
        scissor: [u32; 4],
        fonts: &FontSystem,
    ) {
        if scissor[2] == 0 || scissor[3] == 0 {
            return;
        }
        let use_premul = profile == ColorProfile::LinearPremultiplied;
        let record_range =
            |ops: &mut Vec<CachedDrawOp>, kind: CachedDrawKind, start: u32, end: u32| {
                let count = end.saturating_sub(start);
                if count == 0 {
                    return;
                }
                if let Some(last) = ops.last_mut() {
                    if last.kind == kind
                        && last.scissor == scissor
                        && last.index_start + last.index_count == start
                    {
                        last.index_count += count;
                        return;
                    }
                }
                ops.push(CachedDrawOp {
                    kind,
                    scissor,
                    index_start: start,
                    index_count: count,
                });
            };

        for cmd in cmds {
            match cmd {
                DisplayCmd::Group { matrix, children } => {
                    let next_world = world.compose(*matrix);
                    self.collect_fast_batch_cmds(
                        device, queue, size_px, children, profile, next_world, scissor, fonts,
                    );
                }
                DisplayCmd::Clip {
                    shape, children, ..
                } => {
                    let bounds = world.transform_rect_bounds(shape.bounds());
                    let next_sc = intersect_scissor(scissor, bounds, size_px);
                    self.collect_fast_batch_cmds(
                        device, queue, size_px, children, profile, world, next_sc, fonts,
                    );
                }
                DisplayCmd::DrawGeometry {
                    shape,
                    fill,
                    stroke,
                    shadow,
                    ..
                } => {
                    let idx_start = self.scratch_indices.len() as u32;
                    if let Some(sh) = shadow {
                        if sh.blur > 0.0 && sh.color.a > 0 {
                            let rings = 3usize;
                            for r in (1..=rings).rev() {
                                let frac = r as f32 / rings as f32;
                                let expand = sh.blur * 0.45 * frac;
                                let alpha = ((sh.color.a as f32) * (0.28 / rings as f32))
                                    .round()
                                    .clamp(1.0, 255.0)
                                    as u8;
                                let sh_col = Color::rgba(sh.color.r, sh.color.g, sh.color.b, alpha);
                                let sh_shape = expand_shape_for_shadow(shape, expand);
                                let sh_xform =
                                    world.compose(Affine2D::translate(sh.offset_x, sh.offset_y));
                                tessellate_shape_fill(
                                    &sh_shape,
                                    sh_xform,
                                    sh_col,
                                    profile,
                                    &mut self.scratch_verts,
                                    &mut self.scratch_indices,
                                );
                            }
                        }
                    }
                    if let Some(f) = fill {
                        match f {
                            PaintFill::Solid(c) => tessellate_shape_fill(
                                shape,
                                world,
                                *c,
                                profile,
                                &mut self.scratch_verts,
                                &mut self.scratch_indices,
                            ),
                            PaintFill::LinearGradient { rect, gradient } => {
                                tessellate_gradient_fill(
                                    shape,
                                    *rect,
                                    gradient,
                                    world,
                                    profile,
                                    &mut self.scratch_verts,
                                    &mut self.scratch_indices,
                                );
                            }
                        }
                    }
                    if let Some(st) = stroke {
                        let pts = shape.to_polygon_points(48);
                        tessellate_polyline_stroke(
                            &pts,
                            true,
                            st.width,
                            world,
                            st.color,
                            profile,
                            &mut self.scratch_verts,
                            &mut self.scratch_indices,
                        );
                    }
                    let idx_end = self.scratch_indices.len() as u32;
                    record_range(
                        &mut self.cached_ops,
                        CachedDrawKind::Solid { premul: use_premul },
                        idx_start,
                        idx_end,
                    );
                }
                DisplayCmd::DrawArc {
                    cx,
                    cy,
                    r,
                    start_deg,
                    end_deg,
                    stroke,
                } => {
                    let idx_start = self.scratch_indices.len() as u32;
                    tessellate_arc_stroke(
                        *cx,
                        *cy,
                        *r,
                        *start_deg,
                        *end_deg,
                        stroke.width,
                        world,
                        stroke.color,
                        profile,
                        &mut self.scratch_verts,
                        &mut self.scratch_indices,
                    );
                    let idx_end = self.scratch_indices.len() as u32;
                    record_range(
                        &mut self.cached_ops,
                        CachedDrawKind::Solid { premul: use_premul },
                        idx_start,
                        idx_end,
                    );
                }
                DisplayCmd::DrawLine {
                    x1,
                    y1,
                    x2,
                    y2,
                    stroke,
                } => {
                    let idx_start = self.scratch_indices.len() as u32;
                    tessellate_polyline_stroke(
                        &[[*x1, *y1], [*x2, *y2]],
                        false,
                        stroke.width,
                        world,
                        stroke.color,
                        profile,
                        &mut self.scratch_verts,
                        &mut self.scratch_indices,
                    );
                    let idx_end = self.scratch_indices.len() as u32;
                    record_range(
                        &mut self.cached_ops,
                        CachedDrawKind::Solid { premul: use_premul },
                        idx_start,
                        idx_end,
                    );
                }
                DisplayCmd::DrawGlyphRun {
                    font_family,
                    text,
                    x,
                    y,
                    size,
                    weight,
                    color,
                    align,
                    max_width,
                    glyphs,
                } => {
                    let scale_est = world.determinant().abs().sqrt().max(0.5);
                    let shaped = fonts.shape_text_styled_cached(
                        text,
                        font_family,
                        *size,
                        *weight,
                        *max_width,
                        scale_est,
                    );
                    let anchor = world.transform_point([*x, *y]);
                    let start_x = match align {
                        TextAlign::Left => anchor[0],
                        TextAlign::Center => anchor[0] - shaped.width * 0.5,
                        TextAlign::Right => anchor[0] - shaped.width,
                    };
                    let baseline_y = anchor[1] + shaped.ascent * 0.35;
                    let mut rgba = color_to_profile_rgba(*color, profile);
                    if profile == ColorProfile::SrgbCompatibility {
                        rgba = [
                            rgba[0] * rgba[3],
                            rgba[1] * rgba[3],
                            rgba[2] * rgba[3],
                            rgba[3],
                        ];
                    }
                    let px_tenths = ((*size * scale_est) * 10.0).round().max(10.0) as u32;
                    let bold = *weight >= 650;

                    for (idx, g) in shaped.glyphs.iter().enumerate() {
                        let key = AtlasKey {
                            font_index: g.font_index,
                            glyph_id: g.glyph_id,
                            ch: g.ch,
                            px_tenths,
                            bold,
                        };
                        if let Some(reg) = self.glyph_atlas.get_or_upload(
                            device,
                            queue,
                            &self.tex_bgl,
                            &self.sampler_linear,
                            key,
                            &g.raster,
                        ) {
                            let idx_start = self.scratch_indices.len() as u32;
                            let (ox, oy) = glyphs
                                .get(idx)
                                .map(|gi| (gi.x * scale_est, gi.y * scale_est))
                                .unwrap_or((g.x, g.y));
                            let gx = (start_x + ox + reg.offset_x).round();
                            let gy = (baseline_y + oy + reg.offset_y).round();
                            let base = self.scratch_verts.len() as u32;
                            self.scratch_verts.push(UiVertex {
                                pos: [gx, gy],
                                uv: [reg.uv_min[0], reg.uv_min[1]],
                                color: rgba,
                            });
                            self.scratch_verts.push(UiVertex {
                                pos: [gx + reg.w, gy],
                                uv: [reg.uv_max[0], reg.uv_min[1]],
                                color: rgba,
                            });
                            self.scratch_verts.push(UiVertex {
                                pos: [gx + reg.w, gy + reg.h],
                                uv: [reg.uv_max[0], reg.uv_max[1]],
                                color: rgba,
                            });
                            self.scratch_verts.push(UiVertex {
                                pos: [gx, gy + reg.h],
                                uv: [reg.uv_min[0], reg.uv_max[1]],
                                color: rgba,
                            });
                            self.scratch_indices.extend_from_slice(&[
                                base,
                                base + 1,
                                base + 2,
                                base,
                                base + 2,
                                base + 3,
                            ]);
                            let idx_end = self.scratch_indices.len() as u32;
                            record_range(
                                &mut self.cached_ops,
                                CachedDrawKind::Glyph {
                                    page_index: reg.page_index,
                                },
                                idx_start,
                                idx_end,
                            );
                        }
                    }
                }
                DisplayCmd::DrawImage {
                    texture,
                    src_rect,
                    dst_rect,
                    tint,
                    nine_slice,
                } => {
                    if let Some(tex) = self.textures.get(texture) {
                        let tw = tex.width.max(1) as f32;
                        let th = tex.height.max(1) as f32;
                        let idx_start = self.scratch_indices.len() as u32;
                        append_textured_quad_or_9slice_verts(
                            tw,
                            th,
                            *src_rect,
                            *dst_rect,
                            *tint,
                            nine_slice.as_ref(),
                            world,
                            profile,
                            &mut self.scratch_verts,
                            &mut self.scratch_indices,
                        );
                        let idx_end = self.scratch_indices.len() as u32;
                        record_range(
                            &mut self.cached_ops,
                            CachedDrawKind::Image {
                                handle: *texture,
                                premul: profile == ColorProfile::LinearPremultiplied,
                            },
                            idx_start,
                            idx_end,
                        );
                    }
                }
                DisplayCmd::DrawExternalSurface {
                    surface,
                    src_rect,
                    dst_rect,
                    color_profile,
                    ..
                } => {
                    if let Some(tex) = self.textures.get(surface) {
                        let tw = tex.width.max(1) as f32;
                        let th = tex.height.max(1) as f32;
                        let ext_profile = if self.target_format.is_srgb() {
                            ColorProfile::LinearPremultiplied
                        } else {
                            *color_profile
                        };
                        let idx_start = self.scratch_indices.len() as u32;
                        append_textured_quad_or_9slice_verts(
                            tw,
                            th,
                            *src_rect,
                            *dst_rect,
                            Color::WHITE,
                            None,
                            world,
                            ext_profile,
                            &mut self.scratch_verts,
                            &mut self.scratch_indices,
                        );
                        let idx_end = self.scratch_indices.len() as u32;
                        record_range(
                            &mut self.cached_ops,
                            CachedDrawKind::Image {
                                handle: *surface,
                                premul: ext_profile == ColorProfile::LinearPremultiplied,
                            },
                            idx_start,
                            idx_end,
                        );
                    }
                }
                DisplayCmd::DrawMesh {
                    vertices,
                    indices,
                    texture,
                } => {
                    if !indices.is_empty() && !vertices.is_empty() {
                        let base = self.scratch_verts.len() as u32;
                        let idx_start = self.scratch_indices.len() as u32;
                        for v in vertices {
                            let p = world.transform_point(v.pos);
                            self.scratch_verts.push(UiVertex {
                                pos: p,
                                uv: v.uv,
                                color: color_to_profile_rgba(v.color, profile),
                            });
                        }
                        for &i in indices {
                            self.scratch_indices.push(base + i);
                        }
                        let idx_end = self.scratch_indices.len() as u32;
                        if let Some(tex_handle) = texture {
                            if self.textures.contains_key(tex_handle) {
                                record_range(
                                    &mut self.cached_ops,
                                    CachedDrawKind::Image {
                                        handle: *tex_handle,
                                        premul: profile == ColorProfile::LinearPremultiplied,
                                    },
                                    idx_start,
                                    idx_end,
                                );
                            }
                        } else {
                            record_range(
                                &mut self.cached_ops,
                                CachedDrawKind::Solid { premul: use_premul },
                                idx_start,
                                idx_end,
                            );
                        }
                    }
                }
                DisplayCmd::Layer { .. }
                | DisplayCmd::DrawMaterial { .. }
                | DisplayCmd::ViewportHole { .. } => {}
            }
        }
    }

    fn replay_fast_batch<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        profile: ColorProfile,
        clear_color: Option<Color>,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'a>>,
        stats: &mut GpuFrameStats,
    ) {
        let load = if let Some(cc) = clear_color {
            let cf = match profile {
                ColorProfile::SrgbCompatibility => cc.to_srgb_f32(),
                ColorProfile::LinearPremultiplied => cc.to_linear_f32(),
            };
            wgpu::LoadOp::Clear(wgpu::Color {
                r: cf[0] as f64,
                g: cf[1] as f64,
                b: cf[2] as f64,
                a: cf[3] as f64,
            })
        } else {
            wgpu::LoadOp::Load
        };
        if self.cached_ops.is_empty() && clear_color.is_none() {
            return;
        }
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("axiom_ui_batched_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes,
            occlusion_query_set: None,
        });
        let (Some(ref vb), Some(ref ib)) = (&self.batch_vb, &self.batch_ib) else {
            return;
        };
        rp.set_bind_group(0, &self.globals_bg, &[]);
        rp.set_vertex_buffer(0, vb.slice(..));
        rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);

        for op in &self.cached_ops {
            if op.scissor[2] == 0 || op.scissor[3] == 0 || op.index_count == 0 {
                continue;
            }
            rp.set_scissor_rect(op.scissor[0], op.scissor[1], op.scissor[2], op.scissor[3]);
            match op.kind {
                CachedDrawKind::Solid { premul } => {
                    rp.set_pipeline(if premul {
                        &self.solid_pipeline_premul
                    } else {
                        &self.solid_pipeline
                    });
                }
                CachedDrawKind::Glyph { page_index } => {
                    rp.set_pipeline(&self.glyph_pipeline);
                    rp.set_bind_group(1, self.glyph_atlas.page_bind_group(page_index), &[]);
                }
                CachedDrawKind::Image { handle, premul } => {
                    let Some(tex) = self.textures.get(&handle) else {
                        continue;
                    };
                    rp.set_pipeline(if premul {
                        &self.image_pipeline_premul
                    } else {
                        &self.image_pipeline
                    });
                    rp.set_bind_group(1, &tex.bind_group, &[]);
                }
            }
            rp.draw_indexed(op.index_start..(op.index_start + op.index_count), 0, 0..1);
            stats.draw_calls += 1;
            stats.triangles += op.index_count / 3;
        }
    }

    /// Render a validated `DisplayList` into an existing `wgpu::Texture` (supports `LoadOp::Load`
    /// for swapchain compositing over Axiom's 3D world or `LoadOp::Clear` for standalone surfaces).
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_texture: &wgpu::Texture,
        viewport: UiViewport,
        list: &DisplayList,
        fonts: &FontSystem,
        clear_color: Option<Color>,
    ) -> Result<GpuFrameStats, UiError> {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("axiom_ui_encoder"),
        });
        let target_view = target_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let stats = self.encode_to_view(
            device,
            queue,
            &mut encoder,
            &target_view,
            Some(target_texture),
            viewport,
            list,
            fonts,
            clear_color,
            None,
        )?;
        queue.submit(std::iter::once(encoder.finish()));
        Ok(stats)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_cmds_into(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_tex: Option<&wgpu::Texture>,
        size_px: [u32; 2],
        cmds: &[DisplayCmd],
        profile: ColorProfile,
        world: Affine2D,
        scissor: [u32; 4],
        fonts: &FontSystem,
        stats: &mut GpuFrameStats,
    ) -> Result<(), UiError> {
        self.ensure_globals(queue, size_px);

        let mut solid_verts: Vec<UiVertex> = Vec::new();
        let mut solid_indices: Vec<u32> = Vec::new();
        let mut glyph_verts: Vec<UiVertex> = Vec::new();
        let mut glyph_indices: Vec<u32> = Vec::new();
        let mut current_glyph_page: usize = 0;
        let use_premul = profile == ColorProfile::LinearPremultiplied;

        let flush_batches = |solid_v: &mut Vec<UiVertex>,
                             solid_i: &mut Vec<u32>,
                             glyph_v: &mut Vec<UiVertex>,
                             glyph_i: &mut Vec<u32>,
                             encoder: &mut wgpu::CommandEncoder,
                             stats: &mut GpuFrameStats,
                             solid_pipe: &wgpu::RenderPipeline,
                             glyph_pipe: &wgpu::RenderPipeline,
                             globals_bg: &wgpu::BindGroup,
                             atlas_bg: &wgpu::BindGroup| {
            if solid_i.is_empty() && glyph_i.is_empty() {
                return;
            }
            if scissor[2] == 0 || scissor[3] == 0 {
                solid_v.clear();
                solid_i.clear();
                glyph_v.clear();
                glyph_i.clear();
                return;
            }
            if !solid_i.is_empty() {
                let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("axiom_ui_solid_vb"),
                    contents: bytemuck::cast_slice(solid_v),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("axiom_ui_solid_ib"),
                    contents: bytemuck::cast_slice(solid_i),
                    usage: wgpu::BufferUsages::INDEX,
                });
                let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("axiom_ui_solid_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                rp.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
                rp.set_pipeline(solid_pipe);
                rp.set_bind_group(0, globals_bg, &[]);
                rp.set_vertex_buffer(0, vb.slice(..));
                rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                rp.draw_indexed(0..solid_i.len() as u32, 0, 0..1);
                stats.draw_calls += 1;
                stats.triangles += (solid_i.len() / 3) as u32;
                solid_v.clear();
                solid_i.clear();
            }
            if !glyph_i.is_empty() {
                let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("axiom_ui_glyph_vb"),
                    contents: bytemuck::cast_slice(glyph_v),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("axiom_ui_glyph_ib"),
                    contents: bytemuck::cast_slice(glyph_i),
                    usage: wgpu::BufferUsages::INDEX,
                });
                let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("axiom_ui_glyph_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                rp.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
                rp.set_pipeline(glyph_pipe);
                rp.set_bind_group(0, globals_bg, &[]);
                rp.set_bind_group(1, atlas_bg, &[]);
                rp.set_vertex_buffer(0, vb.slice(..));
                rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                rp.draw_indexed(0..glyph_i.len() as u32, 0, 0..1);
                stats.draw_calls += 1;
                stats.triangles += (glyph_i.len() / 3) as u32;
                glyph_v.clear();
                glyph_i.clear();
            }
        };

        for cmd in cmds {
            let active_solid_pipe = if use_premul {
                &self.solid_pipeline_premul
            } else {
                &self.solid_pipeline
            };
            match cmd {
                DisplayCmd::Group { matrix, children } => {
                    flush_batches(
                        &mut solid_verts,
                        &mut solid_indices,
                        &mut glyph_verts,
                        &mut glyph_indices,
                        encoder,
                        stats,
                        active_solid_pipe,
                        &self.glyph_pipeline,
                        &self.globals_bg,
                        self.glyph_atlas.page_bind_group(current_glyph_page),
                    );
                    self.render_cmds_into(
                        device,
                        queue,
                        encoder,
                        target_view,
                        target_tex,
                        size_px,
                        children,
                        profile,
                        world.compose(*matrix),
                        scissor,
                        fonts,
                        stats,
                    )?;
                }
                DisplayCmd::Clip {
                    shape,
                    rule,
                    children,
                } => {
                    flush_batches(
                        &mut solid_verts,
                        &mut solid_indices,
                        &mut glyph_verts,
                        &mut glyph_indices,
                        encoder,
                        stats,
                        active_solid_pipe,
                        &self.glyph_pipeline,
                        &self.globals_bg,
                        self.glyph_atlas.page_bind_group(current_glyph_page),
                    );
                    if let Shape::Rect { x, y, w, h, radius } = *shape {
                        if radius <= 0.01 && world.0[1].abs() < 1e-5 && world.0[2].abs() < 1e-5 {
                            let bounds = world.transform_rect_bounds(Rect::new(x, y, w, h));
                            let next_sc = intersect_scissor(scissor, bounds, size_px);
                            self.render_cmds_into(
                                device,
                                queue,
                                encoder,
                                target_view,
                                target_tex,
                                size_px,
                                children,
                                profile,
                                world,
                                next_sc,
                                fonts,
                                stats,
                            )?;
                            continue;
                        }
                    }
                    // General non-rectangular / rotated / EvenOdd clip via masked offscreen layer pass
                    self.render_offscreen_layer(
                        device,
                        queue,
                        encoder,
                        target_view,
                        target_tex,
                        size_px,
                        None,
                        1.0,
                        BlendMode::SourceOver,
                        Some(shape),
                        *rule,
                        &[],
                        children,
                        profile,
                        world,
                        scissor,
                        fonts,
                        stats,
                    )?;
                }
                DisplayCmd::Layer {
                    bounds,
                    opacity,
                    blend,
                    mask,
                    filters,
                    children,
                } => {
                    flush_batches(
                        &mut solid_verts,
                        &mut solid_indices,
                        &mut glyph_verts,
                        &mut glyph_indices,
                        encoder,
                        stats,
                        active_solid_pipe,
                        &self.glyph_pipeline,
                        &self.globals_bg,
                        self.glyph_atlas.page_bind_group(current_glyph_page),
                    );
                    self.render_offscreen_layer(
                        device,
                        queue,
                        encoder,
                        target_view,
                        target_tex,
                        size_px,
                        *bounds,
                        *opacity,
                        *blend,
                        mask.as_ref(),
                        FillRule::EvenOdd,
                        filters,
                        children,
                        profile,
                        world,
                        scissor,
                        fonts,
                        stats,
                    )?;
                }
                DisplayCmd::DrawGeometry {
                    shape,
                    fill,
                    stroke,
                    shadow,
                    ..
                } => {
                    // Flush pending glyphs first to strictly preserve paint order!
                    if !glyph_indices.is_empty() {
                        flush_batches(
                            &mut solid_verts,
                            &mut solid_indices,
                            &mut glyph_verts,
                            &mut glyph_indices,
                            encoder,
                            stats,
                            active_solid_pipe,
                            &self.glyph_pipeline,
                            &self.globals_bg,
                            self.glyph_atlas.page_bind_group(current_glyph_page),
                        );
                    }
                    // Soft multi-ring shadow approximation on GPU (does not expand hit geometry)
                    if let Some(sh) = shadow {
                        if sh.blur > 0.0 && sh.color.a > 0 {
                            let rings = 3usize;
                            for r in (1..=rings).rev() {
                                let frac = r as f32 / rings as f32;
                                let expand = sh.blur * 0.45 * frac;
                                let alpha = ((sh.color.a as f32) * (0.28 / rings as f32))
                                    .round()
                                    .clamp(1.0, 255.0)
                                    as u8;
                                let sh_col = Color::rgba(sh.color.r, sh.color.g, sh.color.b, alpha);
                                let sh_shape = expand_shape_for_shadow(shape, expand);
                                let sh_xform =
                                    world.compose(Affine2D::translate(sh.offset_x, sh.offset_y));
                                tessellate_shape_fill(
                                    &sh_shape,
                                    sh_xform,
                                    sh_col,
                                    profile,
                                    &mut solid_verts,
                                    &mut solid_indices,
                                );
                            }
                        }
                    }
                    if let Some(f) = fill {
                        match f {
                            PaintFill::Solid(c) => {
                                tessellate_shape_fill(
                                    shape,
                                    world,
                                    *c,
                                    profile,
                                    &mut solid_verts,
                                    &mut solid_indices,
                                );
                            }
                            PaintFill::LinearGradient { rect, gradient } => {
                                tessellate_gradient_fill(
                                    shape,
                                    *rect,
                                    gradient,
                                    world,
                                    profile,
                                    &mut solid_verts,
                                    &mut solid_indices,
                                );
                            }
                        }
                    }
                    if let Some(st) = stroke {
                        let pts = shape.to_polygon_points(48);
                        tessellate_polyline_stroke(
                            &pts,
                            true,
                            st.width,
                            world,
                            st.color,
                            profile,
                            &mut solid_verts,
                            &mut solid_indices,
                        );
                    }
                }
                DisplayCmd::DrawArc {
                    cx,
                    cy,
                    r,
                    start_deg,
                    end_deg,
                    stroke,
                } => {
                    if !glyph_indices.is_empty() {
                        flush_batches(
                            &mut solid_verts,
                            &mut solid_indices,
                            &mut glyph_verts,
                            &mut glyph_indices,
                            encoder,
                            stats,
                            active_solid_pipe,
                            &self.glyph_pipeline,
                            &self.globals_bg,
                            self.glyph_atlas.page_bind_group(current_glyph_page),
                        );
                    }
                    tessellate_arc_stroke(
                        *cx,
                        *cy,
                        *r,
                        *start_deg,
                        *end_deg,
                        stroke.width,
                        world,
                        stroke.color,
                        profile,
                        &mut solid_verts,
                        &mut solid_indices,
                    );
                }
                DisplayCmd::DrawLine {
                    x1,
                    y1,
                    x2,
                    y2,
                    stroke,
                } => {
                    if !glyph_indices.is_empty() {
                        flush_batches(
                            &mut solid_verts,
                            &mut solid_indices,
                            &mut glyph_verts,
                            &mut glyph_indices,
                            encoder,
                            stats,
                            active_solid_pipe,
                            &self.glyph_pipeline,
                            &self.globals_bg,
                            self.glyph_atlas.page_bind_group(current_glyph_page),
                        );
                    }
                    tessellate_polyline_stroke(
                        &[[*x1, *y1], [*x2, *y2]],
                        false,
                        stroke.width,
                        world,
                        stroke.color,
                        profile,
                        &mut solid_verts,
                        &mut solid_indices,
                    );
                }
                DisplayCmd::DrawGlyphRun {
                    font_family,
                    text,
                    x,
                    y,
                    size,
                    weight,
                    color,
                    align,
                    max_width,
                    glyphs,
                } => {
                    if !solid_indices.is_empty() {
                        flush_batches(
                            &mut solid_verts,
                            &mut solid_indices,
                            &mut glyph_verts,
                            &mut glyph_indices,
                            encoder,
                            stats,
                            active_solid_pipe,
                            &self.glyph_pipeline,
                            &self.globals_bg,
                            self.glyph_atlas.page_bind_group(current_glyph_page),
                        );
                    }
                    let scale_est = world.determinant().abs().sqrt().max(0.5);
                    let shaped = fonts.shape_text_styled_cached(
                        text,
                        font_family,
                        *size,
                        *weight,
                        *max_width,
                        scale_est,
                    );
                    let anchor = world.transform_point([*x, *y]);
                    let start_x = match align {
                        TextAlign::Left => anchor[0],
                        TextAlign::Center => anchor[0] - shaped.width * 0.5,
                        TextAlign::Right => anchor[0] - shaped.width,
                    };
                    let baseline_y = anchor[1] + shaped.ascent * 0.35;
                    let mut rgba = color_to_profile_rgba(*color, profile);
                    if profile == ColorProfile::SrgbCompatibility {
                        // fs_glyph writes premultiplied coverage into PREMULTIPLIED_ALPHA_BLENDING
                        rgba = [
                            rgba[0] * rgba[3],
                            rgba[1] * rgba[3],
                            rgba[2] * rgba[3],
                            rgba[3],
                        ];
                    }
                    let px_tenths = ((*size * scale_est) * 10.0).round().max(10.0) as u32;
                    let bold = *weight >= 650;

                    for (idx, g) in shaped.glyphs.iter().enumerate() {
                        let key = AtlasKey {
                            font_index: g.font_index,
                            glyph_id: g.glyph_id,
                            ch: g.ch,
                            px_tenths,
                            bold,
                        };
                        if let Some(reg) = self.glyph_atlas.get_or_upload(
                            device,
                            queue,
                            &self.tex_bgl,
                            &self.sampler_linear,
                            key,
                            &g.raster,
                        ) {
                            if reg.page_index != current_glyph_page {
                                if !glyph_indices.is_empty() {
                                    let active_sp = if use_premul {
                                        &self.solid_pipeline_premul
                                    } else {
                                        &self.solid_pipeline
                                    };
                                    flush_batches(
                                        &mut solid_verts,
                                        &mut solid_indices,
                                        &mut glyph_verts,
                                        &mut glyph_indices,
                                        encoder,
                                        stats,
                                        active_sp,
                                        &self.glyph_pipeline,
                                        &self.globals_bg,
                                        self.glyph_atlas.page_bind_group(current_glyph_page),
                                    );
                                }
                                current_glyph_page = reg.page_index;
                            }
                            let (ox, oy) = glyphs
                                .get(idx)
                                .map(|gi| (gi.x * scale_est, gi.y * scale_est))
                                .unwrap_or((g.x, g.y));
                            let gx = (start_x + ox + reg.offset_x).round();
                            let gy = (baseline_y + oy + reg.offset_y).round();
                            let base = glyph_verts.len() as u32;
                            glyph_verts.push(UiVertex {
                                pos: [gx, gy],
                                uv: [reg.uv_min[0], reg.uv_min[1]],
                                color: rgba,
                            });
                            glyph_verts.push(UiVertex {
                                pos: [gx + reg.w, gy],
                                uv: [reg.uv_max[0], reg.uv_min[1]],
                                color: rgba,
                            });
                            glyph_verts.push(UiVertex {
                                pos: [gx + reg.w, gy + reg.h],
                                uv: [reg.uv_max[0], reg.uv_max[1]],
                                color: rgba,
                            });
                            glyph_verts.push(UiVertex {
                                pos: [gx, gy + reg.h],
                                uv: [reg.uv_min[0], reg.uv_max[1]],
                                color: rgba,
                            });
                            glyph_indices.extend_from_slice(&[
                                base,
                                base + 1,
                                base + 2,
                                base,
                                base + 2,
                                base + 3,
                            ]);
                        }
                    }
                }
                DisplayCmd::DrawImage {
                    texture,
                    src_rect,
                    dst_rect,
                    tint,
                    nine_slice,
                } => {
                    flush_batches(
                        &mut solid_verts,
                        &mut solid_indices,
                        &mut glyph_verts,
                        &mut glyph_indices,
                        encoder,
                        stats,
                        active_solid_pipe,
                        &self.glyph_pipeline,
                        &self.globals_bg,
                        self.glyph_atlas.page_bind_group(current_glyph_page),
                    );
                    self.draw_textured_quad_or_9slice(
                        device,
                        encoder,
                        target_view,
                        &self.globals_bg,
                        *texture,
                        *src_rect,
                        *dst_rect,
                        *tint,
                        nine_slice.as_ref(),
                        world,
                        scissor,
                        profile,
                        stats,
                    );
                }
                DisplayCmd::DrawExternalSurface {
                    surface,
                    src_rect,
                    dst_rect,
                    color_profile,
                    ..
                } => {
                    flush_batches(
                        &mut solid_verts,
                        &mut solid_indices,
                        &mut glyph_verts,
                        &mut glyph_indices,
                        encoder,
                        stats,
                        active_solid_pipe,
                        &self.glyph_pipeline,
                        &self.globals_bg,
                        self.glyph_atlas.page_bind_group(current_glyph_page),
                    );
                    let ext_profile = if self.target_format.is_srgb() {
                        ColorProfile::LinearPremultiplied
                    } else {
                        *color_profile
                    };
                    self.draw_textured_quad_or_9slice(
                        device,
                        encoder,
                        target_view,
                        &self.globals_bg,
                        *surface,
                        *src_rect,
                        *dst_rect,
                        Color::WHITE,
                        None,
                        world,
                        scissor,
                        ext_profile,
                        stats,
                    );
                }
                DisplayCmd::DrawMaterial {
                    shape,
                    material_id,
                    uniforms,
                    textures,
                } => {
                    flush_batches(
                        &mut solid_verts,
                        &mut solid_indices,
                        &mut glyph_verts,
                        &mut glyph_indices,
                        encoder,
                        stats,
                        active_solid_pipe,
                        &self.glyph_pipeline,
                        &self.globals_bg,
                        self.glyph_atlas.page_bind_group(current_glyph_page),
                    );
                    if let Some(mat) = self.materials.get(material_id) {
                        let mut mv = Vec::new();
                        let mut mi = Vec::new();
                        tessellate_shape_fill(
                            shape,
                            world,
                            Color::WHITE,
                            profile,
                            &mut mv,
                            &mut mi,
                        );
                        if !mi.is_empty() && scissor[2] > 0 && scissor[3] > 0 {
                            let mu = MaterialUniform {
                                viewport_px: [size_px[0] as f32, size_px[1] as f32],
                                time_s: *uniforms.get("time").unwrap_or(&0.0),
                                p0: *uniforms.get("intensity").unwrap_or(&0.8),
                                p1: *uniforms.get("p1").unwrap_or(&0.0),
                                p2: *uniforms.get("p2").unwrap_or(&0.0),
                                p3: *uniforms.get("p3").unwrap_or(&0.0),
                                _pad: 0.0,
                            };
                            let mub =
                                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                    label: Some("axiom_ui_mat_ub"),
                                    contents: bytemuck::bytes_of(&mu),
                                    usage: wgpu::BufferUsages::UNIFORM,
                                });
                            let mbg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("axiom_ui_mat_bg"),
                                layout: &self.material_bgl,
                                entries: &[wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: mub.as_entire_binding(),
                                }],
                            });
                            let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("axiom_ui_mat_vb"),
                                contents: bytemuck::cast_slice(&mv),
                                usage: wgpu::BufferUsages::VERTEX,
                            });
                            let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("axiom_ui_mat_ib"),
                                contents: bytemuck::cast_slice(&mi),
                                usage: wgpu::BufferUsages::INDEX,
                            });
                            let tex_bg = textures
                                .first()
                                .and_then(|h| self.textures.get(h))
                                .map(|t| &t.bind_group)
                                .unwrap_or(&self.dummy_white_bg);
                            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("axiom_ui_mat_pass"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: target_view,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Load,
                                        store: wgpu::StoreOp::Store,
                                    },
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                            });
                            rp.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
                            rp.set_pipeline(&mat.pipeline);
                            rp.set_bind_group(0, &mbg, &[]);
                            if mat.uses_texture {
                                rp.set_bind_group(1, tex_bg, &[]);
                            }
                            rp.set_vertex_buffer(0, vb.slice(..));
                            rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                            rp.draw_indexed(0..mi.len() as u32, 0, 0..1);
                            stats.draw_calls += 1;
                            stats.triangles += (mi.len() / 3) as u32;
                        }
                    }
                }
                DisplayCmd::DrawMesh {
                    vertices,
                    indices,
                    texture,
                } => {
                    if !indices.is_empty() && !vertices.is_empty() {
                        if let Some(tex_handle) = texture {
                            flush_batches(
                                &mut solid_verts,
                                &mut solid_indices,
                                &mut glyph_verts,
                                &mut glyph_indices,
                                encoder,
                                stats,
                                active_solid_pipe,
                                &self.glyph_pipeline,
                                &self.globals_bg,
                                self.glyph_atlas.page_bind_group(current_glyph_page),
                            );
                            if let Some(tex) = self.textures.get(tex_handle) {
                                if scissor[2] > 0 && scissor[3] > 0 {
                                    let mv: Vec<UiVertex> = vertices
                                        .iter()
                                        .map(|v| UiVertex {
                                            pos: world.transform_point(v.pos),
                                            uv: v.uv,
                                            color: color_to_profile_rgba(v.color, profile),
                                        })
                                        .collect();
                                    let vb = device.create_buffer_init(
                                        &wgpu::util::BufferInitDescriptor {
                                            label: Some("axiom_ui_mesh_vb"),
                                            contents: bytemuck::cast_slice(&mv),
                                            usage: wgpu::BufferUsages::VERTEX,
                                        },
                                    );
                                    let ib = device.create_buffer_init(
                                        &wgpu::util::BufferInitDescriptor {
                                            label: Some("axiom_ui_mesh_ib"),
                                            contents: bytemuck::cast_slice(indices),
                                            usage: wgpu::BufferUsages::INDEX,
                                        },
                                    );
                                    let pipe = if profile == ColorProfile::LinearPremultiplied {
                                        &self.image_pipeline_premul
                                    } else {
                                        &self.image_pipeline
                                    };
                                    let mut rp =
                                        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                            label: Some("axiom_ui_mesh_tex_pass"),
                                            color_attachments: &[Some(
                                                wgpu::RenderPassColorAttachment {
                                                    view: target_view,
                                                    resolve_target: None,
                                                    ops: wgpu::Operations {
                                                        load: wgpu::LoadOp::Load,
                                                        store: wgpu::StoreOp::Store,
                                                    },
                                                },
                                            )],
                                            depth_stencil_attachment: None,
                                            timestamp_writes: None,
                                            occlusion_query_set: None,
                                        });
                                    rp.set_scissor_rect(
                                        scissor[0], scissor[1], scissor[2], scissor[3],
                                    );
                                    rp.set_pipeline(pipe);
                                    rp.set_bind_group(0, &self.globals_bg, &[]);
                                    rp.set_bind_group(1, &tex.bind_group, &[]);
                                    rp.set_vertex_buffer(0, vb.slice(..));
                                    rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                                    rp.draw_indexed(0..indices.len() as u32, 0, 0..1);
                                    stats.draw_calls += 1;
                                    stats.triangles += (indices.len() / 3) as u32;
                                }
                            }
                        } else {
                            if !glyph_indices.is_empty() {
                                flush_batches(
                                    &mut solid_verts,
                                    &mut solid_indices,
                                    &mut glyph_verts,
                                    &mut glyph_indices,
                                    encoder,
                                    stats,
                                    active_solid_pipe,
                                    &self.glyph_pipeline,
                                    &self.globals_bg,
                                    self.glyph_atlas.page_bind_group(current_glyph_page),
                                );
                            }
                            let base = solid_verts.len() as u32;
                            for v in vertices {
                                solid_verts.push(UiVertex {
                                    pos: world.transform_point(v.pos),
                                    uv: v.uv,
                                    color: color_to_profile_rgba(v.color, profile),
                                });
                            }
                            for &i in indices {
                                solid_indices.push(base + i);
                            }
                        }
                    }
                }
                DisplayCmd::ViewportHole { .. } => {
                    // Transparent swapchain hole: intentionally no draw ops!
                }
            }
        }

        let final_solid_pipe = if use_premul {
            &self.solid_pipeline_premul
        } else {
            &self.solid_pipeline
        };
        flush_batches(
            &mut solid_verts,
            &mut solid_indices,
            &mut glyph_verts,
            &mut glyph_indices,
            encoder,
            stats,
            final_solid_pipe,
            &self.glyph_pipeline,
            &self.globals_bg,
            self.glyph_atlas.page_bind_group(current_glyph_page),
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn render_offscreen_layer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        parent_view: &wgpu::TextureView,
        parent_tex: Option<&wgpu::Texture>,
        size_px: [u32; 2],
        bounds: Option<Rect>,
        opacity: f32,
        blend: BlendMode,
        mask: Option<&Shape>,
        mask_fill_rule: FillRule,
        filters: &[FilterOp],
        children: &[DisplayCmd],
        profile: ColorProfile,
        world: Affine2D,
        scissor: [u32; 4],
        fonts: &FontSystem,
        stats: &mut GpuFrameStats,
    ) -> Result<(), UiError> {
        let w = size_px[0].max(1);
        let h = size_px[1].max(1);
        let layer_tex = self.acquire_offscreen(device, w, h, "axiom_ui_layer_offscreen", stats);
        stats.offscreen_layers += 1;

        // Clear layer_tex to transparent (0,0,0,0)
        let layer_view = layer_tex.create_view(&wgpu::TextureViewDescriptor::default());
        {
            let _rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("axiom_ui_layer_clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &layer_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
        }

        // Render isolated children into `layer_tex`
        self.render_cmds_into(
            device,
            queue,
            encoder,
            &layer_view,
            Some(&layer_tex),
            size_px,
            children,
            profile,
            world,
            scissor,
            fonts,
            stats,
        )?;

        // Pure-opacity SourceOver Layer fast composite: never requires backdrop `COPY_SRC`
        // texture copy and never clips translated/sliding children to unshifted layout bounds (`B3`, `A5`, `G-63`).
        if blend == BlendMode::SourceOver && mask.is_none() && filters.is_empty() {
            if scissor[2] > 0 && scissor[3] > 0 {
                let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("axiom_ui_layer_direct_bg"),
                    layout: &self.tex_bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&layer_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.sampler_linear),
                        },
                    ],
                });
                let a = opacity.clamp(0.0, 1.0);
                let col = [a, a, a, a];
                let wf = w as f32;
                let hf = h as f32;
                let verts = [
                    UiVertex {
                        pos: [0.0, 0.0],
                        uv: [0.0, 0.0],
                        color: col,
                    },
                    UiVertex {
                        pos: [wf, 0.0],
                        uv: [1.0, 0.0],
                        color: col,
                    },
                    UiVertex {
                        pos: [wf, hf],
                        uv: [1.0, 1.0],
                        color: col,
                    },
                    UiVertex {
                        pos: [0.0, hf],
                        uv: [0.0, 1.0],
                        color: col,
                    },
                ];
                let indices: [u32; 6] = [0, 1, 2, 0, 2, 3];
                let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("axiom_ui_layer_direct_vb"),
                    contents: bytemuck::cast_slice(&verts),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("axiom_ui_layer_direct_ib"),
                    contents: bytemuck::cast_slice(&indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("axiom_ui_layer_direct_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: parent_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                rp.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
                rp.set_pipeline(&self.image_pipeline_premul);
                rp.set_bind_group(0, &self.globals_bg, &[]);
                rp.set_bind_group(1, &bg, &[]);
                rp.set_vertex_buffer(0, vb.slice(..));
                rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                rp.draw_indexed(0..6, 0, 0..1);
                stats.draw_calls += 1;
                stats.triangles += 2;
            }
            self.release_offscreen(w, h, layer_tex);
            return Ok(());
        }

        let Some(parent_tex) = parent_tex else {
            self.release_offscreen(w, h, layer_tex);
            return Err(UiError::code(
                "backdrop_texture_required",
                "Layer with blend/mask/filters requires backdrop_texture: Some(tex) in encode_to_view",
            ));
        };
        let backdrop_tex = self.acquire_offscreen(device, w, h, "axiom_ui_backdrop_copy", stats);

        // Optional alpha mask pass (exact CPU coverage for Polygon/EvenOdd to guarantee winding parity)
        let mask_tex_opt = if let Some(mask_shape) = mask {
            let mtex = self.acquire_offscreen(device, w, h, "axiom_ui_mask_offscreen", stats);
            let needs_exact_winding =
                matches!(mask_shape, Shape::Polygon { .. }) || mask_fill_rule == FillRule::EvenOdd;
            if needs_exact_winding {
                let mut mask_rgba = vec![0u8; (w * h * 4) as usize];
                if let Some(inv) = world.inverse() {
                    let sb = world.transform_rect_bounds(mask_shape.bounds());
                    let x0 = (sb.x.floor() as i32 - 1).clamp(0, w as i32) as u32;
                    let y0 = (sb.y.floor() as i32 - 1).clamp(0, h as i32) as u32;
                    let x1 = (sb.right().ceil() as i32 + 1).clamp(0, w as i32) as u32;
                    let y1 = (sb.bottom().ceil() as i32 + 1).clamp(0, h as i32) as u32;
                    for py in y0..y1 {
                        for px in x0..x1 {
                            let cov = shape_coverage(
                                mask_shape,
                                mask_fill_rule,
                                inv,
                                px as f32,
                                py as f32,
                            );
                            if cov > 0.0 {
                                let a = (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
                                let off = ((py * w + px) * 4) as usize;
                                mask_rgba[off] = a;
                                mask_rgba[off + 1] = a;
                                mask_rgba[off + 2] = a;
                                mask_rgba[off + 3] = a;
                            }
                        }
                    }
                }
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &mtex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &mask_rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(w * 4),
                        rows_per_image: Some(h),
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
            } else {
                let mv = mtex.create_view(&wgpu::TextureViewDescriptor::default());
                {
                    let _rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("axiom_ui_mask_clear"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &mv,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                }
                let mask_cmd = DisplayCmd::DrawGeometry {
                    shape: mask_shape.clone(),
                    fill: Some(PaintFill::Solid(Color::WHITE)),
                    stroke: None,
                    shadow: None,
                    antialias: true,
                };
                self.render_cmds_into(
                    device,
                    queue,
                    encoder,
                    &mv,
                    Some(&mtex),
                    size_px,
                    &[mask_cmd],
                    profile,
                    world,
                    scissor,
                    fonts,
                    stats,
                )?;
            }
            Some(mtex)
        } else {
            None
        };

        // Snapshot current parent_tex into backdrop_tex so composite shader performs exact W3C blend
        encoder.copy_texture_to_texture(
            parent_tex.as_image_copy(),
            backdrop_tex.as_image_copy(),
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );

        let mut blur_radius = 0.0f32;
        let mut backdrop_blur_radius = 0.0f32;
        let mut brightness = 1.0f32;
        for f in filters {
            match *f {
                FilterOp::Blur { radius } => {
                    blur_radius = blur_radius.max(radius);
                }
                FilterOp::BackdropBlur { radius } => {
                    backdrop_blur_radius = backdrop_blur_radius.max(radius);
                }
                FilterOp::Brightness { factor } => {
                    brightness *= factor;
                }
            }
        }

        let effective_bounds = bounds
            .map(|b| world.transform_rect_bounds(b))
            .or_else(|| mask.map(|m| world.transform_rect_bounds(m.bounds())));
        let layer_uv_bounds = if let Some(b) = effective_bounds {
            [
                (b.x / w as f32).clamp(0.0, 1.0),
                (b.y / h as f32).clamp(0.0, 1.0),
                (b.right() / w as f32).clamp(0.0, 1.0),
                (b.bottom() / h as f32).clamp(0.0, 1.0),
            ]
        } else {
            [0.0, 0.0, 1.0, 1.0]
        };

        let blend_code = match blend {
            BlendMode::SourceOver => 0u32,
            BlendMode::Multiply => 1u32,
            BlendMode::Screen => 2u32,
            BlendMode::Lighter => 3u32,
        };
        let params = CompositeUniform {
            opacity: opacity.clamp(0.0, 1.0),
            blend_mode: blend_code,
            use_mask: u32::from(mask_tex_opt.is_some()),
            blur_radius,
            brightness,
            tex_w: w as f32,
            tex_h: h as f32,
            backdrop_blur_radius,
            layer_uv_bounds,
        };
        let params_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("axiom_ui_comp_params"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });

        let mask_view = mask_tex_opt
            .as_ref()
            .unwrap_or(&self.dummy_white_tex)
            .create_view(&wgpu::TextureViewDescriptor::default());
        let backdrop_view = backdrop_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let comp_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("axiom_ui_comp_bg"),
            layout: &self.composite_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&layer_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&mask_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&backdrop_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.sampler_linear),
                },
            ],
        });

        let comp_scissor = if let Some(b) = effective_bounds {
            let pad = blur_radius.ceil().max(0.0);
            let padded = Rect::new(b.x - pad, b.y - pad, b.w + pad * 2.0, b.h + pad * 2.0);
            intersect_scissor(scissor, padded, size_px)
        } else {
            scissor
        };

        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("axiom_ui_composite_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: parent_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if comp_scissor[2] > 0 && comp_scissor[3] > 0 {
                rp.set_scissor_rect(
                    comp_scissor[0],
                    comp_scissor[1],
                    comp_scissor[2],
                    comp_scissor[3],
                );
                rp.set_pipeline(&self.composite_pipeline);
                rp.set_bind_group(0, &comp_bg, &[]);
                rp.draw(0..3, 0..1);
                stats.draw_calls += 1;
                stats.triangles += 1;
            }
        }

        // Return pooled offscreen textures for reuse by subsequent layers / frames (`P1.10`)
        self.release_offscreen(w, h, layer_tex);
        self.release_offscreen(w, h, backdrop_tex);
        if let Some(mtex) = mask_tex_opt {
            self.release_offscreen(w, h, mtex);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_textured_quad_or_9slice(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        globals_bg: &wgpu::BindGroup,
        handle: ResourceHandle,
        src: Rect,
        dst: Rect,
        tint: Color,
        nine_slice: Option<&axiom_ui_core::NineSlice>,
        world: Affine2D,
        scissor: [u32; 4],
        profile: ColorProfile,
        stats: &mut GpuFrameStats,
    ) {
        let Some(tex) = self.textures.get(&handle) else {
            return;
        };
        if scissor[2] == 0 || scissor[3] == 0 {
            return;
        }
        let tw = tex.width.max(1) as f32;
        let th = tex.height.max(1) as f32;
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        append_textured_quad_or_9slice_verts(
            tw,
            th,
            src,
            dst,
            tint,
            nine_slice,
            world,
            profile,
            &mut verts,
            &mut indices,
        );
        if indices.is_empty() {
            return;
        }
        let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("axiom_ui_img_vb"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("axiom_ui_img_ib"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("axiom_ui_img_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        rp.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
        if profile == ColorProfile::LinearPremultiplied {
            rp.set_pipeline(&self.image_pipeline_premul);
        } else {
            rp.set_pipeline(&self.image_pipeline);
        }
        rp.set_bind_group(0, globals_bg, &[]);
        rp.set_bind_group(1, &tex.bind_group, &[]);
        rp.set_vertex_buffer(0, vb.slice(..));
        rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        rp.draw_indexed(0..indices.len() as u32, 0, 0..1);
        stats.draw_calls += 1;
        stats.triangles += (indices.len() / 3) as u32;
    }

    /// Render a `DisplayList` offscreen on the native GPU and read back RGBA8 pixels (for CI + screenshots!).
    pub fn render_offscreen_readback(
        &mut self,
        ctx: &HeadlessGpuContext,
        list: &DisplayList,
        fonts: &FontSystem,
        dpi_scale: f32,
        clear_color: Option<Color>,
    ) -> Result<(CpuImage, GpuFrameStats), UiError> {
        let w = (list.viewport_width * dpi_scale).round().max(1.0) as u32;
        let h = (list.viewport_height * dpi_scale).round().max(1.0) as u32;
        let target = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("axiom_ui_offscreen_target"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        self.last_stats.adapter_name = ctx.adapter_name.clone();
        self.last_stats.backend = ctx.backend.clone();
        let viewport = UiViewport::full(w, h, dpi_scale);
        let stats = self.render_to_texture(
            &ctx.device,
            &ctx.queue,
            &target,
            viewport,
            list,
            fonts,
            clear_color,
        )?;

        let img = readback_texture_rgba8(&ctx.device, &ctx.queue, &target, w, h)?;
        Ok((img, stats))
    }
}

/// Read back an `Rgba8Unorm` / `Rgba8UnormSrgb` GPU texture into CPU RGBA8 bytes (256-byte row alignment).
pub fn readback_texture_rgba8(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<CpuImage, UiError> {
    let unpadded_bpr = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;
    let buf_size = (padded_bpr * height) as u64;

    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("axiom_ui_readback"),
        size: buf_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("axiom_ui_readback_enc"),
    });
    enc.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bpr),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(std::iter::once(enc.finish()));

    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv()
        .map_err(|e| UiError::code("gpu_readback", format!("readback channel error: {e}")))?
        .map_err(|e| UiError::code("gpu_readback", format!("map_async failed: {e}")))?;

    let data = slice.get_mapped_range();
    let mut img = CpuImage::new(width, height);
    for y in 0..height {
        let src_start = (y * padded_bpr) as usize;
        let dst_start = (y * unpadded_bpr) as usize;
        img.rgba[dst_start..dst_start + unpadded_bpr as usize]
            .copy_from_slice(&data[src_start..src_start + unpadded_bpr as usize]);
    }
    drop(data);
    readback.unmap();
    Ok(img)
}

fn can_use_fast_batch(cmds: &[DisplayCmd], world: Affine2D) -> bool {
    for cmd in cmds {
        match cmd {
            DisplayCmd::Group { matrix, children } => {
                if !can_use_fast_batch(children, world.compose(*matrix)) {
                    return false;
                }
            }
            DisplayCmd::Clip {
                shape, children, ..
            } => {
                let axis_rect = matches!(shape, Shape::Rect { radius, .. } if *radius <= 0.01)
                    && world.0[1].abs() < 1e-5
                    && world.0[2].abs() < 1e-5;
                if !axis_rect || !can_use_fast_batch(children, world) {
                    return false;
                }
            }
            DisplayCmd::Layer { .. } | DisplayCmd::DrawMaterial { .. } => return false,
            _ => {}
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn append_textured_quad_or_9slice_verts(
    tw: f32,
    th: f32,
    src: Rect,
    dst: Rect,
    tint: Color,
    nine_slice: Option<&axiom_ui_core::NineSlice>,
    world: Affine2D,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    let rgba = color_to_profile_rgba(tint, profile);
    let mut push_quad = |sr: Rect, dr: Rect| {
        if !sr.is_positive() || !dr.is_positive() {
            return;
        }
        // Normalized `[0.0, 1.0]` UV rect `(u0, v0, uw, vh)` when inside `[0, 1] × [0, 1]`,
        // or texel rect `(px, py, pw, ph)` when coordinates exceed `1.0` (`G-79`).
        let (u0, v0, u1, v1) = if nine_slice.is_none()
            && sr.x >= 0.0
            && sr.y >= 0.0
            && sr.right() <= 1.0001
            && sr.bottom() <= 1.0001
            && tw > 1.0
            && th > 1.0
        {
            (sr.x, sr.y, sr.right(), sr.bottom())
        } else {
            (sr.x / tw, sr.y / th, sr.right() / tw, sr.bottom() / th)
        };
        let base = verts.len() as u32;
        let p0 = world.transform_point([dr.x, dr.y]);
        let p1 = world.transform_point([dr.right(), dr.y]);
        let p2 = world.transform_point([dr.right(), dr.bottom()]);
        let p3 = world.transform_point([dr.x, dr.bottom()]);
        verts.push(UiVertex {
            pos: p0,
            uv: [u0, v0],
            color: rgba,
        });
        verts.push(UiVertex {
            pos: p1,
            uv: [u1, v0],
            color: rgba,
        });
        verts.push(UiVertex {
            pos: p2,
            uv: [u1, v1],
            color: rgba,
        });
        verts.push(UiVertex {
            pos: p3,
            uv: [u0, v1],
            color: rgba,
        });
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };

    if let Some(ns) = nine_slice {
        let [raw_ml, raw_mt, raw_mr, raw_mb] = ns.margins.map(|m| m as f32);
        // Proportionally clamp margins to fit `src` when oversized (`G-52`), preserving a 1px center band
        // when `src` is >= 2px so the interior stretches cleanly without leaving an empty hole.
        let max_h_sum = if src.w >= 2.0 {
            src.w - 1.0
        } else {
            src.w * 0.5
        };
        let max_v_sum = if src.h >= 2.0 {
            src.h - 1.0
        } else {
            src.h * 0.5
        };
        let src_sx = if raw_ml + raw_mr > max_h_sum && (raw_ml + raw_mr) > 1e-4 {
            max_h_sum / (raw_ml + raw_mr)
        } else {
            1.0
        };
        let src_sy = if raw_mt + raw_mb > max_v_sum && (raw_mt + raw_mb) > 1e-4 {
            max_v_sum / (raw_mt + raw_mb)
        } else {
            1.0
        };
        let ml = raw_ml * src_sx;
        let mr = raw_mr * src_sx;
        let mt = raw_mt * src_sy;
        let mb = raw_mb * src_sy;
        let sx = [src.x, src.x + ml, src.right() - mr, src.right()];
        let sy = [src.y, src.y + mt, src.bottom() - mb, src.bottom()];
        let scale_x = if ml + mr > dst.w {
            dst.w / (ml + mr).max(1e-4)
        } else {
            1.0
        };
        let scale_y = if mt + mb > dst.h {
            dst.h / (mt + mb).max(1e-4)
        } else {
            1.0
        };
        let dx = [
            dst.x,
            dst.x + ml * scale_x,
            dst.right() - mr * scale_x,
            dst.right(),
        ];
        let dy = [
            dst.y,
            dst.y + mt * scale_y,
            dst.bottom() - mb * scale_y,
            dst.bottom(),
        ];
        for row in 0..3 {
            for col in 0..3 {
                if row == 1 && col == 1 && ns.center == NineSliceCenter::Hidden {
                    continue;
                }
                let sr = Rect::new(
                    sx[col],
                    sy[row],
                    (sx[col + 1] - sx[col]).max(0.0),
                    (sy[row + 1] - sy[row]).max(0.0),
                );
                let dr = Rect::new(
                    dx[col],
                    dy[row],
                    (dx[col + 1] - dx[col]).max(0.0),
                    (dy[row + 1] - dy[row]).max(0.0),
                );
                if row == 1 && col == 1 && ns.center == NineSliceCenter::Tile && sr.is_positive() {
                    let mut ty = dr.y;
                    let mut rows_drawn = 0usize;
                    while ty < dr.bottom() - 0.01 && rows_drawn < 256 {
                        let tile_h = (dr.bottom() - ty).min(sr.h);
                        let mut tx = dr.x;
                        let mut cols_drawn = 0usize;
                        while tx < dr.right() - 0.01 && cols_drawn < 256 {
                            let tile_w = (dr.right() - tx).min(sr.w);
                            push_quad(
                                Rect::new(sr.x, sr.y, tile_w, tile_h),
                                Rect::new(tx, ty, tile_w, tile_h),
                            );
                            tx += sr.w;
                            cols_drawn += 1;
                        }
                        ty += sr.h;
                        rows_drawn += 1;
                    }
                } else {
                    push_quad(sr, dr);
                }
            }
        }
    } else {
        push_quad(src, dst);
    }
}

fn intersect_scissor(cur: [u32; 4], r: Rect, size_px: [u32; 2]) -> [u32; 4] {
    let x0 = (r.x.floor() as i32).max(cur[0] as i32).max(0) as u32;
    let y0 = (r.y.floor() as i32).max(cur[1] as i32).max(0) as u32;
    let x1 = (r.right().ceil() as i32)
        .min((cur[0] + cur[2]) as i32)
        .min(size_px[0] as i32)
        .max(x0 as i32) as u32;
    let y1 = (r.bottom().ceil() as i32)
        .min((cur[1] + cur[3]) as i32)
        .min(size_px[1] as i32)
        .max(y0 as i32) as u32;
    [x0, y0, x1 - x0, y1 - y0]
}

fn expand_shape_for_shadow(shape: &Shape, expand: f32) -> Shape {
    match shape {
        Shape::Rect { x, y, w, h, radius } => Shape::Rect {
            x: x - expand,
            y: y - expand,
            w: w + expand * 2.0,
            h: h + expand * 2.0,
            radius: radius + expand * 0.5,
        },
        Shape::Circle { x, y, r } => Shape::Circle {
            x: *x,
            y: *y,
            r: r + expand,
        },
        Shape::Polygon { points } => {
            if points.is_empty() {
                return shape.clone();
            }
            let cx = points.iter().map(|p| p[0]).sum::<f32>() / points.len() as f32;
            let cy = points.iter().map(|p| p[1]).sum::<f32>() / points.len() as f32;
            let expanded = points
                .iter()
                .map(|p| {
                    let dx = p[0] - cx;
                    let dy = p[1] - cy;
                    let len = dx.hypot(dy).max(1e-4);
                    [p[0] + dx / len * expand, p[1] + dy / len * expand]
                })
                .collect();
            Shape::Polygon { points: expanded }
        }
        Shape::Sector {
            cx,
            cy,
            outer_r,
            inner_r,
            start_deg,
            end_deg,
        } => Shape::Sector {
            cx: *cx,
            cy: *cy,
            outer_r: outer_r + expand,
            inner_r: (*inner_r - expand).max(0.0),
            start_deg: *start_deg,
            end_deg: *end_deg,
        },
    }
}
