//! Backend-neutral Display List IR & Strict Validator (`ADR-007`, `REND-01`, `SPECIFICATION.md` §9.1).
//!
//! Renderers consume ONLY `DisplayList`; they have zero knowledge of AUL, widgets, or host state.
//! Tree-structured scopes (`Group`, `Clip`, `Layer`) guarantee balanced push/pop by construction.

use crate::types::{Affine2D, Color, ColorProfile, FillRule, LinearGradient, Rect, Shape, UiError};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

pub const DISPLAY_LIST_VERSION: u32 = 1;
pub const MAX_DISPLAY_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BlendMode {
    #[default]
    SourceOver,
    Multiply,
    Screen,
    Lighter,
}

impl BlendMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "source-over" | "normal" => Ok(Self::SourceOver),
            "multiply" => Ok(Self::Multiply),
            "screen" => Ok(Self::Screen),
            "lighter" | "add" => Ok(Self::Lighter),
            other => Err(format!("unknown blend mode '{other}'")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PaintFill {
    Solid(Color),
    LinearGradient {
        rect: Rect,
        gradient: LinearGradient,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrokeStyle {
    pub color: Color,
    pub width: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DropShadow {
    pub blur: f32,
    pub color: Color,
    pub offset_x: f32,
    pub offset_y: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FilterOp {
    Blur { radius: f32 },
    BackdropBlur { radius: f32 },
    Brightness { factor: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ResourceHandle {
    pub id: u32,
    pub generation: u32,
}

impl ResourceHandle {
    pub const fn new(id: u32, generation: u32) -> Self {
        Self { id, generation }
    }

    pub fn is_valid(self) -> bool {
        self.id > 0 && self.generation > 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NineSliceCenter {
    #[default]
    Stretch,
    Tile,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NineSlice {
    /// `[left, top, right, bottom]` in source texels.
    pub margins: [u16; 4],
    #[serde(default)]
    pub center: NineSliceCenter,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlyphItem {
    pub glyph_id: u32,
    pub x: f32,
    pub y: f32,
}

/// Vertex for arbitrary indexed 2D triangle meshes (`DisplayCmd::DrawMesh`, `N13`, `M10c`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MeshVertex {
    pub pos: [f32; 2],
    #[serde(default)]
    pub uv: [f32; 2],
    pub color: Color,
}

/// Tree-structured backend-neutral Display Command (`SPECIFICATION.md` §9.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DisplayCmd {
    Group {
        matrix: Affine2D,
        children: Vec<DisplayCmd>,
    },
    Clip {
        shape: Shape,
        #[serde(default)]
        rule: FillRule,
        children: Vec<DisplayCmd>,
    },
    /// Isolated compositing layer: children -> content filters -> mask -> opacity -> blend into parent.
    Layer {
        #[serde(skip_serializing_if = "Option::is_none")]
        bounds: Option<Rect>,
        opacity: f32,
        #[serde(default)]
        blend: BlendMode,
        #[serde(skip_serializing_if = "Option::is_none")]
        mask: Option<Shape>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        filters: Vec<FilterOp>,
        children: Vec<DisplayCmd>,
    },
    DrawGeometry {
        shape: Shape,
        #[serde(skip_serializing_if = "Option::is_none")]
        fill: Option<PaintFill>,
        #[serde(skip_serializing_if = "Option::is_none")]
        stroke: Option<StrokeStyle>,
        #[serde(skip_serializing_if = "Option::is_none")]
        shadow: Option<DropShadow>,
        #[serde(default = "default_true")]
        antialias: bool,
    },
    DrawArc {
        cx: f32,
        cy: f32,
        r: f32,
        start_deg: f32,
        end_deg: f32,
        stroke: StrokeStyle,
    },
    DrawLine {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke: StrokeStyle,
    },
    /// Shaped or resolved text run (renderers shape via font atlas; never know widget names).
    DrawGlyphRun {
        font_family: String,
        text: String,
        x: f32,
        y: f32,
        size: f32,
        weight: u16,
        color: Color,
        #[serde(default)]
        align: TextAlign,
        #[serde(skip_serializing_if = "Option::is_none")]
        max_width: Option<f32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        glyphs: Vec<GlyphItem>,
    },
    DrawImage {
        texture: ResourceHandle,
        src_rect: Rect,
        dst_rect: Rect,
        #[serde(default = "default_white")]
        tint: Color,
        #[serde(skip_serializing_if = "Option::is_none")]
        nine_slice: Option<NineSlice>,
    },
    /// Custom `naga`-validated WGSL UI material (`REND-08`).
    DrawMaterial {
        shape: Shape,
        material_id: String,
        uniforms: IndexMap<String, f32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        textures: Vec<ResourceHandle>,
    },
    /// External `RenderTexture` / 3D camera surface (`REND-09`).
    DrawExternalSurface {
        surface: ResourceHandle,
        src_rect: Rect,
        dst_rect: Rect,
        #[serde(default)]
        color_profile: ColorProfile,
        sync_fence: u64,
    },
    /// Arbitrary indexed 2D colored or textured triangle mesh (HSV color pickers, gauges, charts, custom vector art — `N13`, `M10c`).
    DrawMesh {
        vertices: Vec<MeshVertex>,
        indices: Vec<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        texture: Option<ResourceHandle>,
    },
    /// Transparent hole reserved for swapchain 3D views (Editor Scene/Game/CameraPreview, ADR-0014).
    ViewportHole { id: String, rect: Rect },
}

fn default_true() -> bool {
    true
}

fn default_white() -> Color {
    Color::WHITE
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayList {
    pub schema_version: u32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub color_profile: ColorProfile,
    pub commands: Vec<DisplayCmd>,
}

impl DisplayList {
    pub fn new(width: f32, height: f32, color_profile: ColorProfile) -> Self {
        Self {
            schema_version: DISPLAY_LIST_VERSION,
            viewport_width: width,
            viewport_height: height,
            color_profile,
            commands: Vec::new(),
        }
    }

    pub fn push(&mut self, cmd: DisplayCmd) {
        self.commands.push(cmd);
    }

    pub fn validate(&self) -> Result<(), UiError> {
        validate_display_list(self)
    }

    pub fn count_commands(&self) -> usize {
        count_cmds(&self.commands)
    }
}

fn count_cmds(cmds: &[DisplayCmd]) -> usize {
    cmds.iter()
        .map(|c| match c {
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => 1 + count_cmds(children),
            _ => 1,
        })
        .sum()
}

/// Strictly validate a `DisplayList` before lowering (`REND-01`).
pub fn validate_display_list(list: &DisplayList) -> Result<(), UiError> {
    if list.schema_version != DISPLAY_LIST_VERSION {
        return Err(UiError::code(
            "display_version",
            format!("unsupported display list version {}", list.schema_version),
        ));
    }
    if !list.viewport_width.is_finite()
        || !list.viewport_height.is_finite()
        || list.viewport_width <= 0.0
        || list.viewport_height <= 0.0
    {
        return Err(UiError::code(
            "invalid_viewport",
            "viewport dimensions must be positive finite",
        ));
    }
    validate_cmds(&list.commands, 0)
}

/// Validate a raw JSON display list payload (e.g. from external fixtures or AI tests) rejecting unknown ops (`REND-01`).
pub fn parse_and_validate_display_json(json: &serde_json::Value) -> Result<DisplayList, UiError> {
    let list: DisplayList = serde_json::from_value(json.clone()).map_err(|e| {
        UiError::code(
            "invalid_display_cmd",
            format!("malformed display list: {e}"),
        )
    })?;
    validate_display_list(&list)?;
    Ok(list)
}

fn validate_cmds(cmds: &[DisplayCmd], depth: usize) -> Result<(), UiError> {
    if depth >= MAX_DISPLAY_DEPTH {
        return Err(UiError::code(
            "display_depth",
            format!("display list nesting exceeded max depth {MAX_DISPLAY_DEPTH}"),
        ));
    }
    for cmd in cmds {
        match cmd {
            DisplayCmd::Group { matrix, children } => {
                if !matrix.is_finite() {
                    return Err(UiError::code("invalid_matrix", "nonfinite group matrix"));
                }
                validate_cmds(children, depth + 1)?;
            }
            DisplayCmd::Clip {
                shape, children, ..
            } => {
                shape
                    .validate()
                    .map_err(|e| UiError::code("invalid_clip", e))?;
                validate_cmds(children, depth + 1)?;
            }
            DisplayCmd::Layer {
                bounds,
                opacity,
                mask,
                filters,
                children,
                ..
            } => {
                if !opacity.is_finite() || !(0.0..=1.0).contains(opacity) {
                    return Err(UiError::code(
                        "invalid_opacity",
                        format!("layer opacity {opacity} must be in [0, 1]"),
                    ));
                }
                if let Some(b) = bounds {
                    if !b.is_positive() {
                        return Err(UiError::code(
                            "invalid_bounds",
                            "layer bounds must be positive",
                        ));
                    }
                }
                if let Some(m) = mask {
                    m.validate().map_err(|e| UiError::code("invalid_mask", e))?;
                }
                for f in filters {
                    match *f {
                        FilterOp::Blur { radius } | FilterOp::BackdropBlur { radius } => {
                            if !radius.is_finite() || radius < 0.0 {
                                return Err(UiError::code(
                                    "invalid_filter",
                                    "blur radius must be >= 0",
                                ));
                            }
                        }
                        FilterOp::Brightness { factor } => {
                            if !factor.is_finite() || factor < 0.0 {
                                return Err(UiError::code(
                                    "invalid_filter",
                                    "brightness factor must be >= 0",
                                ));
                            }
                        }
                    }
                }
                validate_cmds(children, depth + 1)?;
            }
            DisplayCmd::DrawGeometry {
                shape,
                fill,
                stroke,
                shadow,
                ..
            } => {
                shape
                    .validate()
                    .map_err(|e| UiError::code("invalid_shape", e))?;
                if let Some(PaintFill::LinearGradient { rect, gradient }) = fill {
                    if !rect.is_positive() {
                        return Err(UiError::code(
                            "invalid_gradient",
                            "gradient rect must be positive",
                        ));
                    }
                    gradient
                        .validate()
                        .map_err(|e| UiError::code("invalid_gradient", e))?;
                }
                if let Some(st) = stroke {
                    if !st.width.is_finite() || st.width < 0.0 {
                        return Err(UiError::code("invalid_stroke", "stroke width must be >= 0"));
                    }
                }
                if let Some(sh) = shadow {
                    if !sh.blur.is_finite()
                        || sh.blur < 0.0
                        || !sh.offset_x.is_finite()
                        || !sh.offset_y.is_finite()
                    {
                        return Err(UiError::code(
                            "invalid_shadow",
                            "invalid drop shadow parameters",
                        ));
                    }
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
                if ![cx, cy, r, start_deg, end_deg, &stroke.width]
                    .iter()
                    .all(|v| v.is_finite())
                    || *r <= 0.0
                    || stroke.width < 0.0
                {
                    return Err(UiError::code("invalid_arc", "invalid arc parameters"));
                }
            }
            DisplayCmd::DrawLine {
                x1,
                y1,
                x2,
                y2,
                stroke,
            } => {
                if ![x1, y1, x2, y2, &stroke.width]
                    .iter()
                    .all(|v| v.is_finite())
                    || stroke.width < 0.0
                {
                    return Err(UiError::code("invalid_line", "invalid line parameters"));
                }
            }
            DisplayCmd::DrawGlyphRun {
                x,
                y,
                size,
                max_width,
                ..
            } => {
                if !x.is_finite() || !y.is_finite() || !size.is_finite() || *size <= 0.0 {
                    return Err(UiError::code("invalid_text", "invalid glyph run metrics"));
                }
                if let Some(mw) = max_width {
                    if !mw.is_finite() || *mw <= 0.0 {
                        return Err(UiError::code(
                            "invalid_text",
                            "max_width must be positive finite",
                        ));
                    }
                }
            }
            DisplayCmd::DrawImage {
                texture,
                src_rect,
                dst_rect,
                ..
            } => {
                if !texture.is_valid() {
                    return Err(UiError::code("invalid_resource", "invalid texture handle"));
                }
                if !src_rect.is_positive() || !dst_rect.is_positive() {
                    return Err(UiError::code(
                        "invalid_rect",
                        "image src/dst rects must be positive",
                    ));
                }
            }
            DisplayCmd::DrawMaterial {
                shape,
                material_id,
                uniforms,
                textures,
            } => {
                shape
                    .validate()
                    .map_err(|e| UiError::code("invalid_shape", e))?;
                if material_id.is_empty() {
                    return Err(UiError::code("invalid_material", "empty material_id"));
                }
                for (k, v) in uniforms {
                    if !v.is_finite() {
                        return Err(UiError::code(
                            "nonfinite",
                            format!("nonfinite material uniform '{k}'"),
                        ));
                    }
                }
                for t in textures {
                    if !t.is_valid() {
                        return Err(UiError::code(
                            "invalid_resource",
                            "invalid material texture handle",
                        ));
                    }
                }
            }
            DisplayCmd::DrawExternalSurface {
                surface,
                src_rect,
                dst_rect,
                ..
            } => {
                if !surface.is_valid() {
                    return Err(UiError::code(
                        "invalid_resource",
                        "invalid external surface handle",
                    ));
                }
                if !src_rect.is_positive() || !dst_rect.is_positive() {
                    return Err(UiError::code(
                        "invalid_rect",
                        "external surface src/dst rects must be positive",
                    ));
                }
            }
            DisplayCmd::DrawMesh {
                vertices,
                indices,
                texture,
            } => {
                if indices.len() % 3 != 0 {
                    return Err(UiError::code(
                        "invalid_mesh",
                        format!("mesh index count {} is not a multiple of 3", indices.len()),
                    ));
                }
                for (vi, v) in vertices.iter().enumerate() {
                    if !v.pos[0].is_finite()
                        || !v.pos[1].is_finite()
                        || !v.uv[0].is_finite()
                        || !v.uv[1].is_finite()
                    {
                        return Err(UiError::code(
                            "nonfinite",
                            format!("mesh vertex {vi} has nonfinite pos/uv"),
                        ));
                    }
                }
                let vlen = vertices.len() as u32;
                for &idx in indices {
                    if idx >= vlen {
                        return Err(UiError::code(
                            "invalid_mesh",
                            format!("mesh index {idx} out of bounds for {vlen} vertices"),
                        ));
                    }
                }
                if let Some(tex) = texture {
                    if !tex.is_valid() {
                        return Err(UiError::code(
                            "invalid_resource",
                            "invalid mesh texture handle",
                        ));
                    }
                }
            }
            DisplayCmd::ViewportHole { id, rect } => {
                if id.is_empty() || !rect.is_valid() {
                    return Err(UiError::code(
                        "invalid_viewport_hole",
                        "invalid viewport hole",
                    ));
                }
            }
        }
    }
    Ok(())
}
