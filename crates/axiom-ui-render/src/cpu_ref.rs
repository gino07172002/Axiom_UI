//! Mathematical CPU Reference Renderer for `DisplayList` (`ADR-007`, `REND-01`..`REND-07`).
//!
//! Serves as the deterministic golden oracle for BOTH:
//! - `ColorProfile::SrgbCompatibility` (matches v0.5 browser Canvas fixtures within +/-1 channel)
//! - `ColorProfile::LinearPremultiplied` (production linear-light premultiplied compositing)
//!
//! Zero widget knowledge: consumes ONLY validated `DisplayList` + `FontSystem` + texture store.

use crate::text::FontSystem;
use axiom_ui_core::{
    linear_to_srgb, srgb_to_linear, Affine2D, BlendMode, Color, ColorProfile, DisplayCmd,
    DisplayList, FillRule, FilterOp, NineSliceCenter, PaintFill, Rect, ResourceHandle, Shape,
    TextAlign, UiError,
};
use indexmap::IndexMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct CpuImage {
    pub width: u32,
    pub height: u32,
    /// Straight RGBA8 sRGB pixels.
    pub rgba: Vec<u8>,
}

impl CpuImage {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            rgba: vec![0u8; (width * height * 4) as usize],
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    pub fn save_png(&self, path: &Path) -> Result<(), UiError> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)
                .map_err(|e| UiError::code("io_error", format!("mkdir {}: {e}", p.display())))?;
        }
        let file = std::fs::File::create(path)
            .map_err(|e| UiError::code("io_error", format!("create {}: {e}", path.display())))?;
        let mut enc = png::Encoder::new(file, self.width, self.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc
            .write_header()
            .map_err(|e| UiError::code("png_error", format!("png header: {e}")))?;
        writer
            .write_image_data(&self.rgba)
            .map_err(|e| UiError::code("png_error", format!("png write: {e}")))?;
        Ok(())
    }

    /// Load a PNG image from disk as straight RGBA8 pixels (`P2.10` real asset loading).
    pub fn load_png(path: &Path) -> Result<Self, UiError> {
        let file = std::fs::File::open(path)
            .map_err(|e| UiError::code("io_error", format!("open {}: {e}", path.display())))?;
        let mut dec = png::Decoder::new(file);
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
        let mut reader = dec
            .read_info()
            .map_err(|e| UiError::code("png_error", format!("png info {}: {e}", path.display())))?;
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).map_err(|e| {
            UiError::code("png_error", format!("png decode {}: {e}", path.display()))
        })?;
        let bytes = &buf[..info.buffer_size()];
        let rgba = match info.color_type {
            png::ColorType::Rgba => bytes.to_vec(),
            png::ColorType::Rgb => {
                let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
                for px in bytes.as_chunks::<3>().0 {
                    out.extend_from_slice(&[px[0], px[1], px[2], 255]);
                }
                out
            }
            png::ColorType::GrayscaleAlpha => {
                let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
                for px in bytes.as_chunks::<2>().0 {
                    out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
                }
                out
            }
            png::ColorType::Grayscale => {
                let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
                for &g in bytes {
                    out.extend_from_slice(&[g, g, g, 255]);
                }
                out
            }
            other => {
                return Err(UiError::code(
                    "png_error",
                    format!("unsupported PNG color type {other:?}"),
                ))
            }
        };
        Ok(Self {
            width: info.width,
            height: info.height,
            rgba,
        })
    }
}

/// Internal premultiplied floating-point buffer in either sRGB or Linear working space.
#[derive(Debug, Clone)]
struct FloatCanvas {
    width: u32,
    height: u32,
    profile: ColorProfile,
    /// Premultiplied `[r, g, b, a]` in working space.
    data: Vec<[f32; 4]>,
}

impl FloatCanvas {
    fn new(width: u32, height: u32, profile: ColorProfile) -> Self {
        Self {
            width,
            height,
            profile,
            data: vec![[0.0; 4]; (width * height) as usize],
        }
    }

    fn to_working(&self, c: Color, coverage: f32) -> [f32; 4] {
        let a = (c.a as f32 / 255.0) * coverage.clamp(0.0, 1.0);
        match self.profile {
            ColorProfile::SrgbCompatibility => {
                let r = c.r as f32 / 255.0;
                let g = c.g as f32 / 255.0;
                let b = c.b as f32 / 255.0;
                [r * a, g * a, b * a, a]
            }
            ColorProfile::LinearPremultiplied => {
                let r = srgb_to_linear(c.r as f32 / 255.0);
                let g = srgb_to_linear(c.g as f32 / 255.0);
                let b = srgb_to_linear(c.b as f32 / 255.0);
                [r * a, g * a, b * a, a]
            }
        }
    }

    fn blend_pixel(&mut self, x: u32, y: u32, src: [f32; 4], mode: BlendMode) {
        if src[3] <= 0.0 || x >= self.width || y >= self.height {
            return;
        }
        let idx = (y * self.width + x) as usize;
        let dst = self.data[idx];
        self.data[idx] = composite_premul(src, dst, mode);
    }

    fn to_rgba8(&self) -> CpuImage {
        let mut out = CpuImage::new(self.width, self.height);
        for (i, px) in self.data.iter().enumerate() {
            let a = px[3].clamp(0.0, 1.0);
            let (r, g, b) = if a > 1e-6 {
                let ur = (px[0] / a).clamp(0.0, 1.0);
                let ug = (px[1] / a).clamp(0.0, 1.0);
                let ub = (px[2] / a).clamp(0.0, 1.0);
                match self.profile {
                    ColorProfile::SrgbCompatibility => (ur, ug, ub),
                    ColorProfile::LinearPremultiplied => {
                        (linear_to_srgb(ur), linear_to_srgb(ug), linear_to_srgb(ub))
                    }
                }
            } else {
                (0.0, 0.0, 0.0)
            };
            let base = i * 4;
            out.rgba[base] = (r * 255.0).round().clamp(0.0, 255.0) as u8;
            out.rgba[base + 1] = (g * 255.0).round().clamp(0.0, 255.0) as u8;
            out.rgba[base + 2] = (b * 255.0).round().clamp(0.0, 255.0) as u8;
            out.rgba[base + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        out
    }
}

/// Porter-Duff / W3C Compositing in premultiplied working space.
pub fn composite_premul(src: [f32; 4], dst: [f32; 4], mode: BlendMode) -> [f32; 4] {
    let sa = src[3].clamp(0.0, 1.0);
    let da = dst[3].clamp(0.0, 1.0);
    match mode {
        BlendMode::SourceOver => {
            let inv = 1.0 - sa;
            [
                src[0] + dst[0] * inv,
                src[1] + dst[1] * inv,
                src[2] + dst[2] * inv,
                sa + da * inv,
            ]
        }
        BlendMode::Lighter => [
            (src[0] + dst[0]).min(1.0),
            (src[1] + dst[1]).min(1.0),
            (src[2] + dst[2]).min(1.0),
            (sa + da).min(1.0),
        ],
        BlendMode::Multiply | BlendMode::Screen => {
            let sr = if sa > 1e-6 { src[0] / sa } else { 0.0 };
            let sg = if sa > 1e-6 { src[1] / sa } else { 0.0 };
            let sb = if sa > 1e-6 { src[2] / sa } else { 0.0 };
            let dr = if da > 1e-6 { dst[0] / da } else { 0.0 };
            let dg = if da > 1e-6 { dst[1] / da } else { 0.0 };
            let db = if da > 1e-6 { dst[2] / da } else { 0.0 };
            let blend_ch = |s: f32, d: f32| match mode {
                BlendMode::Multiply => s * d,
                BlendMode::Screen => s + d - s * d,
                _ => s,
            };
            let br = blend_ch(sr, dr);
            let bg = blend_ch(sg, dg);
            let bb = blend_ch(sb, db);
            // W3C Compositing: Co = sa*(1-da)*Cs + da*(1-sa)*Cd + sa*da*B(Cs, Cd)
            let out_r = src[0] * (1.0 - da) + dst[0] * (1.0 - sa) + sa * da * br;
            let out_g = src[1] * (1.0 - da) + dst[1] * (1.0 - sa) + sa * da * bg;
            let out_b = src[2] * (1.0 - da) + dst[2] * (1.0 - sa) + sa * da * bb;
            let out_a = sa + da * (1.0 - sa);
            [out_r, out_g, out_b, out_a]
        }
    }
}

#[derive(Clone)]
struct ClipEntry {
    inv_world: Affine2D,
    shape: Shape,
    rule: FillRule,
}

pub struct CpuReferenceRenderer<'a> {
    pub fonts: &'a FontSystem,
    pub images: IndexMap<ResourceHandle, CpuImage>,
    pub dpi_scale: f32,
}

impl<'a> CpuReferenceRenderer<'a> {
    pub fn new(fonts: &'a FontSystem) -> Self {
        Self {
            fonts,
            images: IndexMap::new(),
            dpi_scale: 1.0,
        }
    }

    pub fn with_dpi(mut self, dpi_scale: f32) -> Self {
        self.dpi_scale = dpi_scale.max(0.5);
        self
    }

    pub fn register_image(&mut self, handle: ResourceHandle, image: CpuImage) {
        self.images.insert(handle, image);
    }

    /// Render a validated `DisplayList` to a `CpuImage` (`REND-01`..`REND-07`).
    pub fn render(&self, list: &DisplayList) -> Result<CpuImage, UiError> {
        list.validate()?;
        let w = (list.viewport_width * self.dpi_scale).round().max(1.0) as u32;
        let h = (list.viewport_height * self.dpi_scale).round().max(1.0) as u32;
        let mut canvas = FloatCanvas::new(w, h, list.color_profile);
        let root_xform = Affine2D::scale(self.dpi_scale, self.dpi_scale);
        let mut clips = Vec::new();
        self.visit(&mut canvas, &list.commands, root_xform, &mut clips);
        Ok(canvas.to_rgba8())
    }

    fn visit(
        &self,
        canvas: &mut FloatCanvas,
        cmds: &[DisplayCmd],
        world: Affine2D,
        clips: &mut Vec<ClipEntry>,
    ) {
        for cmd in cmds {
            match cmd {
                DisplayCmd::Group { matrix, children } => {
                    self.visit(canvas, children, world.compose(*matrix), clips);
                }
                DisplayCmd::Clip {
                    shape,
                    rule,
                    children,
                } => {
                    if let Some(inv_world) = world.inverse() {
                        clips.push(ClipEntry {
                            inv_world,
                            shape: shape.clone(),
                            rule: *rule,
                        });
                        self.visit(canvas, children, world, clips);
                        clips.pop();
                    }
                }
                DisplayCmd::Layer {
                    bounds: Some(b), ..
                } if !b.is_positive() => {}
                DisplayCmd::Layer {
                    bounds,
                    opacity,
                    blend,
                    mask,
                    filters,
                    children,
                } => {
                    let mut off = FloatCanvas::new(canvas.width, canvas.height, canvas.profile);
                    // Isolated children render with current transform & clip stack
                    self.visit(&mut off, children, world, clips);
                    // Content filters (blur / brightness) & bounded BackdropBlur (`P1.10`)
                    let mut backdrop_blur_px = 0usize;
                    for f in filters {
                        match *f {
                            FilterOp::Blur { radius } if radius > 0.5 => {
                                apply_box_blur(
                                    &mut off,
                                    (radius * self.dpi_scale).round() as usize,
                                );
                            }
                            FilterOp::Brightness { factor } => {
                                for px in &mut off.data {
                                    px[0] = (px[0] * factor).min(px[3]);
                                    px[1] = (px[1] * factor).min(px[3]);
                                    px[2] = (px[2] * factor).min(px[3]);
                                }
                            }
                            FilterOp::BackdropBlur { radius } if radius > 0.5 => {
                                backdrop_blur_px = backdrop_blur_px
                                    .max((radius * self.dpi_scale).round() as usize);
                            }
                            _ => {}
                        }
                    }
                    // Apply BackdropBlur strictly inside the layer's bounds/mask without mutating outside!
                    if backdrop_blur_px > 0 {
                        let mut blurred_bg = canvas.clone();
                        apply_box_blur(&mut blurred_bg, backdrop_blur_px);
                        let inv_opt = world.inverse();
                        let layer_box = bounds.map(|b| world.transform_rect_bounds(b));
                        for y in 0..canvas.height {
                            for x in 0..canvas.width {
                                let in_bounds = layer_box.is_none_or(|r| {
                                    (x as f32) >= r.x
                                        && (x as f32) < r.right()
                                        && (y as f32) >= r.y
                                        && (y as f32) < r.bottom()
                                });
                                if !in_bounds {
                                    continue;
                                }
                                let mask_cov = match (mask, inv_opt) {
                                    (Some(ms), Some(inv)) => shape_coverage(
                                        ms,
                                        FillRule::EvenOdd,
                                        inv,
                                        x as f32,
                                        y as f32,
                                    ),
                                    _ => 1.0,
                                };
                                if mask_cov > 0.0 {
                                    let idx = (y * canvas.width + x) as usize;
                                    let bpx = blurred_bg.data[idx];
                                    let orig = canvas.data[idx];
                                    for c in 0..4 {
                                        canvas.data[idx][c] =
                                            orig[c] * (1.0 - mask_cov) + bpx[c] * mask_cov;
                                    }
                                }
                            }
                        }
                    }
                    // Destination-in alpha mask (clears outside mask, preserves inside)
                    if let Some(mask_shape) = mask {
                        if let Some(inv) = world.inverse() {
                            for y in 0..off.height {
                                for x in 0..off.width {
                                    let cov = shape_coverage(
                                        mask_shape,
                                        FillRule::EvenOdd,
                                        inv,
                                        x as f32,
                                        y as f32,
                                    );
                                    let px = &mut off.data[(y * off.width + x) as usize];
                                    px[0] *= cov;
                                    px[1] *= cov;
                                    px[2] *= cov;
                                    px[3] *= cov;
                                }
                            }
                        }
                    }
                    // Apply group opacity ONCE and composite into parent with blend mode
                    let op = opacity.clamp(0.0, 1.0);
                    for y in 0..off.height {
                        for x in 0..off.width {
                            let mut src = off.data[(y * off.width + x) as usize];
                            if src[3] <= 0.0 {
                                continue;
                            }
                            src[0] *= op;
                            src[1] *= op;
                            src[2] *= op;
                            src[3] *= op;
                            canvas.blend_pixel(x, y, src, *blend);
                        }
                    }
                }
                DisplayCmd::DrawGeometry { shape, .. } | DisplayCmd::DrawMaterial { shape, .. }
                    if shape.is_empty() => {}
                DisplayCmd::DrawArc { r, .. } if *r <= 0.0 => {}
                DisplayCmd::DrawGeometry {
                    shape,
                    fill,
                    stroke,
                    shadow,
                    antialias,
                } => {
                    if let Some(sh) = shadow {
                        if sh.blur > 0.0 && sh.color.a > 0 {
                            let mut sh_buf =
                                FloatCanvas::new(canvas.width, canvas.height, canvas.profile);
                            let sh_xform =
                                world.compose(Affine2D::translate(sh.offset_x, sh.offset_y));
                            self.raster_shape_fill(
                                &mut sh_buf,
                                shape,
                                &PaintFill::Solid(sh.color),
                                sh_xform,
                                clips,
                                *antialias,
                            );
                            apply_box_blur(
                                &mut sh_buf,
                                (sh.blur * self.dpi_scale * 0.5).round().max(1.0) as usize,
                            );
                            for y in 0..canvas.height {
                                for x in 0..canvas.width {
                                    let p = sh_buf.data[(y * canvas.width + x) as usize];
                                    if p[3] > 0.0 {
                                        canvas.blend_pixel(x, y, p, BlendMode::SourceOver);
                                    }
                                }
                            }
                        }
                    }
                    if let Some(f) = fill {
                        self.raster_shape_fill(canvas, shape, f, world, clips, *antialias);
                    }
                    if let Some(st) = stroke {
                        self.raster_shape_stroke(
                            canvas, shape, st.color, st.width, world, clips, *antialias,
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
                    self.raster_arc(
                        canvas,
                        *cx,
                        *cy,
                        *r,
                        *start_deg,
                        *end_deg,
                        stroke.color,
                        stroke.width,
                        world,
                        clips,
                    );
                }
                DisplayCmd::DrawLine {
                    x1,
                    y1,
                    x2,
                    y2,
                    stroke,
                } => {
                    self.raster_path(
                        canvas,
                        &[[*x1, *y1], [*x2, *y2]],
                        stroke.color,
                        stroke.width,
                        world,
                        clips,
                        true,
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
                    self.raster_text(
                        canvas,
                        font_family,
                        text,
                        *x,
                        *y,
                        *size,
                        *weight,
                        *color,
                        *align,
                        *max_width,
                        glyphs,
                        world,
                        clips,
                    );
                }
                DisplayCmd::DrawImage {
                    src_rect, dst_rect, ..
                } if !src_rect.is_positive() || !dst_rect.is_positive() => {}
                DisplayCmd::DrawImage {
                    texture,
                    src_rect,
                    dst_rect,
                    tint,
                    nine_slice,
                } => {
                    if let Some(img) = self.images.get(texture) {
                        if let Some(ns) = nine_slice {
                            self.raster_nine_slice(
                                canvas, img, *src_rect, *dst_rect, *tint, ns, world, clips,
                            );
                        } else {
                            self.raster_image_blit(
                                canvas, img, *src_rect, *dst_rect, *tint, world, clips, true,
                            );
                        }
                    }
                }
                DisplayCmd::DrawExternalSurface {
                    surface,
                    src_rect,
                    dst_rect,
                    ..
                } => {
                    if let Some(img) = self.images.get(surface) {
                        self.raster_image_blit(
                            canvas,
                            img,
                            *src_rect,
                            *dst_rect,
                            Color::WHITE,
                            world,
                            clips,
                            true,
                        );
                    }
                }
                DisplayCmd::DrawMaterial { shape, .. } => {
                    // CPU reference renders diagnostic shader tint for custom GPU materials
                    self.raster_shape_fill(
                        canvas,
                        shape,
                        &PaintFill::Solid(Color::rgba(92, 165, 255, 220)),
                        world,
                        clips,
                        true,
                    );
                }
                DisplayCmd::DrawMesh {
                    vertices,
                    indices,
                    texture,
                } => {
                    let tex = texture.and_then(|h| self.images.get(&h));
                    for tri in indices.as_chunks::<3>().0 {
                        let (v0, v1, v2) = (
                            vertices[tri[0] as usize],
                            vertices[tri[1] as usize],
                            vertices[tri[2] as usize],
                        );
                        let p0 = world.transform_point(v0.pos);
                        let p1 = world.transform_point(v1.pos);
                        let p2 = world.transform_point(v2.pos);
                        let min_x = (p0[0].min(p1[0]).min(p2[0]).floor() as i32).max(0) as u32;
                        let max_x = (p0[0].max(p1[0]).max(p2[0]).ceil() as i32)
                            .min(canvas.width as i32)
                            .max(0) as u32;
                        let min_y = (p0[1].min(p1[1]).min(p2[1]).floor() as i32).max(0) as u32;
                        let max_y = (p0[1].max(p1[1]).max(p2[1]).ceil() as i32)
                            .min(canvas.height as i32)
                            .max(0) as u32;
                        let denom =
                            (p1[1] - p2[1]) * (p0[0] - p2[0]) + (p2[0] - p1[0]) * (p0[1] - p2[1]);
                        if denom.abs() < 1e-6 {
                            continue;
                        }
                        let inv_denom = 1.0 / denom;
                        for py in min_y..max_y {
                            for px in min_x..max_x {
                                let x = px as f32 + 0.5;
                                let y = py as f32 + 0.5;
                                let w0 = ((p1[1] - p2[1]) * (x - p2[0])
                                    + (p2[0] - p1[0]) * (y - p2[1]))
                                    * inv_denom;
                                let w1 = ((p2[1] - p0[1]) * (x - p2[0])
                                    + (p0[0] - p2[0]) * (y - p2[1]))
                                    * inv_denom;
                                let w2 = 1.0 - w0 - w1;
                                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                                    continue;
                                }
                                if !in_clips(clips, x, y) {
                                    continue;
                                }
                                let r = (v0.color.r as f32 * w0
                                    + v1.color.r as f32 * w1
                                    + v2.color.r as f32 * w2)
                                    .clamp(0.0, 255.0);
                                let g = (v0.color.g as f32 * w0
                                    + v1.color.g as f32 * w1
                                    + v2.color.g as f32 * w2)
                                    .clamp(0.0, 255.0);
                                let b = (v0.color.b as f32 * w0
                                    + v1.color.b as f32 * w1
                                    + v2.color.b as f32 * w2)
                                    .clamp(0.0, 255.0);
                                let a = (v0.color.a as f32 * w0
                                    + v1.color.a as f32 * w1
                                    + v2.color.a as f32 * w2)
                                    .clamp(0.0, 255.0);
                                let mut col = Color::rgba(r as u8, g as u8, b as u8, a as u8);
                                if let Some(img) = tex {
                                    let u = (v0.uv[0] * w0 + v1.uv[0] * w1 + v2.uv[0] * w2)
                                        .clamp(0.0, 1.0);
                                    let v = (v0.uv[1] * w0 + v1.uv[1] * w1 + v2.uv[1] * w2)
                                        .clamp(0.0, 1.0);
                                    let tx = ((u * (img.width.saturating_sub(1) as f32)).round()
                                        as u32)
                                        .min(img.width.saturating_sub(1));
                                    let ty = ((v * (img.height.saturating_sub(1) as f32)).round()
                                        as u32)
                                        .min(img.height.saturating_sub(1));
                                    let tp = img.pixel(tx, ty);
                                    col = Color::rgba(
                                        ((col.r as u16 * tp[0] as u16) / 255) as u8,
                                        ((col.g as u16 * tp[1] as u16) / 255) as u8,
                                        ((col.b as u16 * tp[2] as u16) / 255) as u8,
                                        ((col.a as u16 * tp[3] as u16) / 255) as u8,
                                    );
                                }
                                let src = canvas.to_working(col, 1.0);
                                canvas.blend_pixel(px, py, src, BlendMode::SourceOver);
                            }
                        }
                    }
                }
                DisplayCmd::ViewportHole { .. } => {
                    // Transparent hole intentionally leaves swapchain pixels untouched.
                }
            }
        }
    }

    fn raster_shape_fill(
        &self,
        canvas: &mut FloatCanvas,
        shape: &Shape,
        fill: &PaintFill,
        world: Affine2D,
        clips: &[ClipEntry],
        antialias: bool,
    ) {
        let Some(inv) = world.inverse() else {
            return;
        };
        let bounds = world.transform_rect_bounds(shape.bounds());
        let x0 = (bounds.x.floor() as i32).max(0) as u32;
        let y0 = (bounds.y.floor() as i32).max(0) as u32;
        let x1 = (bounds.right().ceil() as i32)
            .min(canvas.width as i32)
            .max(0) as u32;
        let y1 = (bounds.bottom().ceil() as i32)
            .min(canvas.height as i32)
            .max(0) as u32;

        for y in y0..y1 {
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                if !in_clips(clips, px, py) {
                    continue;
                }
                let cov = if antialias {
                    shape_coverage(shape, FillRule::EvenOdd, inv, x as f32, y as f32)
                } else {
                    let lp = inv.transform_point([px, py]);
                    if shape.contains_point(lp[0], lp[1]) {
                        1.0
                    } else {
                        0.0
                    }
                };
                if cov <= 0.0 {
                    continue;
                }
                let color = match fill {
                    PaintFill::Solid(c) => *c,
                    PaintFill::LinearGradient { rect, gradient } => {
                        let lp = inv.transform_point([px, py]);
                        let t = crate::tessellate::project_gradient_t(
                            lp[0],
                            lp[1],
                            *rect,
                            gradient.angle_deg,
                        );
                        gradient.sample(t)
                    }
                };
                let src = canvas.to_working(color, cov);
                canvas.blend_pixel(x, y, src, BlendMode::SourceOver);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn raster_shape_stroke(
        &self,
        canvas: &mut FloatCanvas,
        shape: &Shape,
        color: Color,
        width: f32,
        world: Affine2D,
        clips: &[ClipEntry],
        antialias: bool,
    ) {
        if width <= 0.0 || color.a == 0 {
            return;
        }
        let mut pts = shape.to_polygon_points(48);
        if pts.len() < 2 {
            return;
        }
        pts.push(pts[0]);
        self.raster_path(canvas, &pts, color, width, world, clips, antialias);
    }

    #[allow(clippy::too_many_arguments)]
    fn raster_arc(
        &self,
        canvas: &mut FloatCanvas,
        cx: f32,
        cy: f32,
        r: f32,
        start_deg: f32,
        end_deg: f32,
        color: Color,
        width: f32,
        world: Affine2D,
        clips: &[ClipEntry],
    ) {
        let steps = 40usize;
        let pts: Vec<[f32; 2]> = (0..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                let a = (start_deg + (end_deg - start_deg) * t).to_radians();
                [cx + r * a.cos(), cy + r * a.sin()]
            })
            .collect();
        self.raster_path(canvas, &pts, color, width, world, clips, true);
    }

    /// Stroke the line through `pts`. Every pixel is painted once, also where two segments meet.
    #[allow(clippy::too_many_arguments)]
    fn raster_path(
        &self,
        canvas: &mut FloatCanvas,
        pts: &[[f32; 2]],
        color: Color,
        width: f32,
        world: Affine2D,
        clips: &[ClipEntry],
        antialias: bool,
    ) {
        let pts: Vec<[f32; 2]> = pts.iter().map(|p| world.transform_point(*p)).collect();
        let scale_est = world.determinant().abs().sqrt().max(0.5);
        let half = (width * scale_est * 0.5).max(0.5);
        let size = [canvas.width, canvas.height];
        // Pixels that the line from `a` to `b` can reach along `axis`.
        let reached = |a: [f32; 2], b: [f32; 2], axis: usize| {
            let from = (a[axis].min(b[axis]) - half - 1.0).floor().max(0.0) as u32;
            let to = (a[axis].max(b[axis]) + half + 1.0).ceil() as u32;
            from..to.min(size[axis])
        };
        let corner = |pick: fn(f32, f32) -> f32| {
            let first = pts.first().copied().unwrap_or_default();
            pts.iter()
                .fold(first, |c, p| [pick(c[0], p[0]), pick(c[1], p[1])])
        };
        let (least, most) = (corner(f32::min), corner(f32::max));
        let (columns, rows) = (reached(least, most, 0), reached(least, most, 1));
        let line_len = columns.len();
        let mut coverage = vec![0.0f32; line_len * rows.len()];
        for ends in pts.windows(2) {
            let (a, b) = (ends[0], ends[1]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len2 = dx * dx + dy * dy;
            for y in reached(a, b, 1) {
                for x in reached(a, b, 0) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let t = if len2 > 1e-6 {
                        (((px - a[0]) * dx + (py - a[1]) * dy) / len2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let dist = (px - a[0] - dx * t).hypot(py - a[1] - dy * t);
                    let cov = if antialias {
                        (half + 0.5 - dist).clamp(0.0, 1.0)
                    } else {
                        f32::from(u8::from(dist <= half))
                    };
                    let at = (y - rows.start) as usize * line_len + (x - columns.start) as usize;
                    coverage[at] = coverage[at].max(cov);
                }
            }
        }
        let mut coverage = coverage.into_iter();
        for y in rows {
            for (x, cov) in columns.clone().zip(&mut coverage) {
                if cov > 0.0 && in_clips(clips, x as f32 + 0.5, y as f32 + 0.5) {
                    let src = canvas.to_working(color, cov);
                    canvas.blend_pixel(x, y, src, BlendMode::SourceOver);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn raster_text(
        &self,
        canvas: &mut FloatCanvas,
        font_family: &str,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        weight: u16,
        color: Color,
        align: TextAlign,
        max_width: Option<f32>,
        glyphs: &[axiom_ui_core::GlyphItem],
        world: Affine2D,
        clips: &[ClipEntry],
    ) {
        let scale_est = world.determinant().abs().sqrt().max(0.5);
        let shaped = self.fonts.shape_text_styled_cached(
            text,
            font_family,
            size,
            weight,
            max_width,
            scale_est,
        );
        let anchor = world.transform_point([x, y]);
        let start_x = match align {
            TextAlign::Left => anchor[0],
            TextAlign::Center => anchor[0] - shaped.width * 0.5,
            TextAlign::Right => anchor[0] - shaped.width,
        };
        // Middle baseline matches Canvas `textBaseline = 'middle'` (v0.5 skins)
        let baseline_y = anchor[1] + shaped.ascent * 0.35;

        for (idx, g) in shaped.glyphs.iter().enumerate() {
            let (ox, oy) = glyphs
                .get(idx)
                .map(|gi| (gi.x * scale_est, gi.y * scale_est))
                .unwrap_or((g.x, g.y));
            let gx0 = (start_x + ox + g.raster.offset_x).round() as i32;
            let gy0 = (baseline_y + oy + g.raster.offset_y).round() as i32;
            for ry in 0..g.raster.height {
                let py = gy0 + ry as i32;
                if py < 0 || py >= canvas.height as i32 {
                    continue;
                }
                for rx in 0..g.raster.width {
                    let px = gx0 + rx as i32;
                    if px < 0 || px >= canvas.width as i32 {
                        continue;
                    }
                    let a = g.raster.alpha[(ry * g.raster.width + rx) as usize];
                    if a == 0 {
                        continue;
                    }
                    if !in_clips(clips, px as f32 + 0.5, py as f32 + 0.5) {
                        continue;
                    }
                    let src = canvas.to_working(color, a as f32 / 255.0);
                    canvas.blend_pixel(px as u32, py as u32, src, BlendMode::SourceOver);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn raster_image_blit(
        &self,
        canvas: &mut FloatCanvas,
        img: &CpuImage,
        src_rect: Rect,
        dst_rect: Rect,
        tint: Color,
        world: Affine2D,
        clips: &[ClipEntry],
        allow_normalized_uv: bool,
    ) {
        if !src_rect.is_positive() || !dst_rect.is_positive() {
            return;
        }
        let Some(inv) = world.inverse() else {
            return;
        };
        let bounds = world.transform_rect_bounds(dst_rect);
        let x0 = (bounds.x.floor() as i32).max(0) as u32;
        let y0 = (bounds.y.floor() as i32).max(0) as u32;
        let x1 = (bounds.right().ceil() as i32)
            .min(canvas.width as i32)
            .max(0) as u32;
        let y1 = (bounds.bottom().ceil() as i32)
            .min(canvas.height as i32)
            .max(0) as u32;

        let (src_x, src_y, src_w, src_h) = if allow_normalized_uv
            && src_rect.x >= 0.0
            && src_rect.y >= 0.0
            && src_rect.right() <= 1.0001
            && src_rect.bottom() <= 1.0001
            && img.width > 1
            && img.height > 1
        {
            (
                src_rect.x * img.width as f32,
                src_rect.y * img.height as f32,
                src_rect.w * img.width as f32,
                src_rect.h * img.height as f32,
            )
        } else {
            (src_rect.x, src_rect.y, src_rect.w, src_rect.h)
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                if !in_clips(clips, px, py) {
                    continue;
                }
                let lp = inv.transform_point([px, py]);
                if !dst_rect.contains(lp[0], lp[1]) {
                    continue;
                }
                let u = ((lp[0] - dst_rect.x) / dst_rect.w.max(1e-4)).clamp(0.0, 0.9999);
                let v = ((lp[1] - dst_rect.y) / dst_rect.h.max(1e-4)).clamp(0.0, 0.9999);
                let sx = (src_x + u * src_w)
                    .floor()
                    .clamp(0.0, (img.width - 1) as f32) as u32;
                let sy = (src_y + v * src_h)
                    .floor()
                    .clamp(0.0, (img.height - 1) as f32) as u32;
                let p = img.pixel(sx, sy);
                let tinted = Color::rgba(
                    ((p[0] as u16 * tint.r as u16) / 255) as u8,
                    ((p[1] as u16 * tint.g as u16) / 255) as u8,
                    ((p[2] as u16 * tint.b as u16) / 255) as u8,
                    ((p[3] as u16 * tint.a as u16) / 255) as u8,
                );
                let src = canvas.to_working(tinted, 1.0);
                canvas.blend_pixel(x, y, src, BlendMode::SourceOver);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn raster_nine_slice(
        &self,
        canvas: &mut FloatCanvas,
        img: &CpuImage,
        src: Rect,
        dst: Rect,
        tint: Color,
        ns: &axiom_ui_core::NineSlice,
        world: Affine2D,
        clips: &[ClipEntry],
    ) {
        let [ml, mt, mr, mb] = ns.margins.map(|m| m as f32);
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
                if sr.is_positive() && dr.is_positive() {
                    if row == 1 && col == 1 && ns.center == NineSliceCenter::Tile {
                        let mut ty = dr.y;
                        while ty < dr.bottom() - 0.01 {
                            let th = (dr.bottom() - ty).min(sr.h);
                            let mut tx = dr.x;
                            while tx < dr.right() - 0.01 {
                                let tw = (dr.right() - tx).min(sr.w);
                                self.raster_image_blit(
                                    canvas,
                                    img,
                                    Rect::new(sr.x, sr.y, tw, th),
                                    Rect::new(tx, ty, tw, th),
                                    tint,
                                    world,
                                    clips,
                                    false,
                                );
                                tx += sr.w;
                            }
                            ty += sr.h;
                        }
                    } else {
                        self.raster_image_blit(canvas, img, sr, dr, tint, world, clips, false);
                    }
                }
            }
        }
    }
}

fn in_clips(clips: &[ClipEntry], px: f32, py: f32) -> bool {
    for c in clips {
        let lp = c.inv_world.transform_point([px, py]);
        if !c.shape.contains_point_with_rule(lp[0], lp[1], c.rule) {
            return false;
        }
    }
    true
}

pub(crate) fn shape_coverage(shape: &Shape, rule: FillRule, inv: Affine2D, x: f32, y: f32) -> f32 {
    // 2x2 subpixel supersampling for clean AA edges while keeping interiors exact (1.0)
    const OFFSETS: [(f32, f32); 4] = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
    let mut hits = 0u32;
    for &(ox, oy) in &OFFSETS {
        let lp = inv.transform_point([x + ox, y + oy]);
        if shape.contains_point_with_rule(lp[0], lp[1], rule) {
            hits += 1;
        }
    }
    hits as f32 * 0.25
}

fn apply_box_blur(canvas: &mut FloatCanvas, radius: usize) {
    if radius == 0 || canvas.width == 0 || canvas.height == 0 {
        return;
    }
    let w = canvas.width as usize;
    let h = canvas.height as usize;
    let mut tmp = vec![[0.0f32; 4]; w * h];
    let r = radius as isize;
    let inv = 1.0 / (2 * radius + 1) as f32;

    // Horizontal pass
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.0f32; 4];
            for k in -r..=r {
                let sx = (x as isize + k).clamp(0, w as isize - 1) as usize;
                let p = canvas.data[y * w + sx];
                for c in 0..4 {
                    sum[c] += p[c];
                }
            }
            tmp[y * w + x] = [sum[0] * inv, sum[1] * inv, sum[2] * inv, sum[3] * inv];
        }
    }
    // Vertical pass
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.0f32; 4];
            for k in -r..=r {
                let sy = (y as isize + k).clamp(0, h as isize - 1) as usize;
                let p = tmp[sy * w + x];
                for c in 0..4 {
                    sum[c] += p[c];
                }
            }
            canvas.data[y * w + x] = [sum[0] * inv, sum[1] * inv, sum[2] * inv, sum[3] * inv];
        }
    }
}
