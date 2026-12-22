//! `axiom-ui-render`: Backend-neutral Display List Lowering, Native Font System,
//! CPU sRGB/Linear Reference Renderer, and Native `wgpu 24` GPU Renderer.

pub mod cpu_ref;
pub mod tessellate;
pub mod text;
pub mod wgpu_renderer;

pub use axiom_ui_core::SCHEMA_VERSION;
pub use cpu_ref::{composite_premul, CpuImage, CpuReferenceRenderer};
pub use text::{FontSystem, PositionedGlyph, RasterizedGlyph, ShapedLine};
pub use wgpu;
pub use wgpu_renderer::{
    readback_texture_rgba8, validate_wgsl_material, AxiomWgpuRenderer, GpuFrameStats,
    HeadlessGpuContext, TextureFilter, UiViewport, DEFAULT_HOLO_MATERIAL_WGSL,
};
