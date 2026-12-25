//! Pure-Rust 2D Geometry Tessellator for GPU triangles (rects, rounded rects, circles,
//! ear-clipped concave/convex polygons, stroked paths, arcs, lines).

use axiom_ui_core::{
    Affine2D, Color, ColorProfile, DropShadow, LinearGradient, PaintFill, Shape, StrokeStyle,
};
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct UiVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

pub fn color_to_profile_rgba(c: Color, profile: ColorProfile) -> [f32; 4] {
    match profile {
        ColorProfile::SrgbCompatibility => c.to_srgb_f32(),
        ColorProfile::LinearPremultiplied => {
            let lin = c.to_linear_f32();
            [lin[0] * lin[3], lin[1] * lin[3], lin[2] * lin[3], lin[3]]
        }
    }
}

/// Shared linear-gradient projection honoring `angle_deg` (`0°` = +X left->right, `45°` = TL->BR,
/// `90°` = +Y top->bottom, `180°` = right->left) used identically on CPU and GPU (`P2.7`).
pub fn project_gradient_t(px: f32, py: f32, rect: axiom_ui_core::Rect, angle_deg: f32) -> f32 {
    let rad = angle_deg.to_radians();
    let ux = rad.cos();
    let uy = rad.sin();
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let half_span = (rect.w * 0.5 * ux.abs() + rect.h * 0.5 * uy.abs()).max(1e-4);
    let proj = (px - cx) * ux + (py - cy) * uy;
    (proj / (2.0 * half_span) + 0.5).clamp(0.0, 1.0)
}

/// Triangulate any simple polygon (convex or concave) via ear clipping.
pub fn ear_clip_polygon(pts: &[[f32; 2]]) -> Vec<[usize; 3]> {
    let n = pts.len();
    if n < 3 {
        return Vec::new();
    }
    if n == 3 {
        return vec![[0, 1, 2]];
    }
    // Signed area to ensure consistent winding (CCW in Y-down screen coords = negative shoelace)
    let mut area = 0.0f32;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        area += a[0] * b[1] - b[0] * a[1];
    }
    let mut indices: Vec<usize> = if area >= 0.0 {
        (0..n).collect()
    } else {
        (0..n).rev().collect()
    };

    let mut tris = Vec::with_capacity(n - 2);
    let mut guard = 0usize;
    while indices.len() > 3 && guard < n * n + 16 {
        guard += 1;
        let m = indices.len();
        let mut ear_found = false;
        for i in 0..m {
            let i_prev = indices[(i + m - 1) % m];
            let i_cur = indices[i];
            let i_next = indices[(i + 1) % m];
            let a = pts[i_prev];
            let b = pts[i_cur];
            let c = pts[i_next];
            if cross2(a, b, c) <= 1e-6 {
                continue;
            }
            let mut contains_other = false;
            for &other in &indices {
                if other == i_prev || other == i_cur || other == i_next {
                    continue;
                }
                if point_in_tri(pts[other], a, b, c) {
                    contains_other = true;
                    break;
                }
            }
            if !contains_other {
                tris.push([i_prev, i_cur, i_next]);
                indices.remove(i);
                ear_found = true;
                break;
            }
        }
        if !ear_found {
            // Degenerate/collinear fallback: fan remaining vertices
            for k in 1..indices.len() - 1 {
                tris.push([indices[0], indices[k], indices[k + 1]]);
            }
            return tris;
        }
    }
    if indices.len() == 3 {
        tris.push([indices[0], indices[1], indices[2]]);
    }
    tris
}

fn cross2(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn point_in_tri(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let d1 = cross2(a, b, p);
    let d2 = cross2(b, c, p);
    let d3 = cross2(c, a, p);
    let has_neg = (d1 < -1e-6) || (d2 < -1e-6) || (d3 < -1e-6);
    let has_pos = (d1 > 1e-6) || (d2 > 1e-6) || (d3 > 1e-6);
    !(has_neg && has_pos)
}

/// Push filled shape triangles into vertex/index buffers.
pub fn tessellate_shape_fill(
    shape: &Shape,
    transform: Affine2D,
    color: Color,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    let rgba = color_to_profile_rgba(color, profile);
    let pts = shape.to_polygon_points(48);
    if pts.len() < 3 {
        return;
    }
    let base = verts.len() as u32;
    for p in &pts {
        let tp = transform.transform_point(*p);
        verts.push(UiVertex {
            pos: tp,
            uv: [0.0, 0.0],
            color: rgba,
        });
    }
    for [a, b, c] in ear_clip_polygon(&pts) {
        indices.push(base + a as u32);
        indices.push(base + b as u32);
        indices.push(base + c as u32);
    }
}

/// Push a multi-stop linear gradient rect/shape with vertex-interpolated colors across subdivided strips.
pub fn tessellate_gradient_fill(
    shape: &Shape,
    rect: axiom_ui_core::Rect,
    grad: &LinearGradient,
    transform: Affine2D,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    let sample_at = |px: f32, py: f32| -> [f32; 4] {
        let t = project_gradient_t(px, py, rect, grad.angle_deg);
        color_to_profile_rgba(grad.sample(t), profile)
    };

    // Subdivide grid inside rect if rect shape for accurate multi-stop interpolation
    if let Shape::Rect { x, y, w, h, radius } = *shape {
        if radius <= 0.01 {
            let steps = 16usize;
            let base = verts.len() as u32;
            for iy in 0..=steps {
                let fy = iy as f32 / steps as f32;
                let py = y + h * fy;
                for ix in 0..=steps {
                    let fx = ix as f32 / steps as f32;
                    let px = x + w * fx;
                    let tp = transform.transform_point([px, py]);
                    verts.push(UiVertex {
                        pos: tp,
                        uv: [fx, fy],
                        color: sample_at(px, py),
                    });
                }
            }
            let row = (steps + 1) as u32;
            for iy in 0..steps as u32 {
                for ix in 0..steps as u32 {
                    let i0 = base + iy * row + ix;
                    let i1 = i0 + 1;
                    let i2 = i0 + row;
                    let i3 = i2 + 1;
                    indices.extend_from_slice(&[i0, i1, i3, i0, i3, i2]);
                }
            }
            return;
        }
    }

    let pts = shape.to_polygon_points(48);
    if pts.len() < 3 {
        return;
    }
    let base = verts.len() as u32;
    for p in &pts {
        let tp = transform.transform_point(*p);
        verts.push(UiVertex {
            pos: tp,
            uv: [0.0, 0.0],
            color: sample_at(p[0], p[1]),
        });
    }
    for [a, b, c] in ear_clip_polygon(&pts) {
        indices.push(base + a as u32);
        indices.push(base + b as u32);
        indices.push(base + c as u32);
    }
}

/// Stroke width in device pixels: scaled like the geometry and never thinner than one pixel, as in
/// the CPU reference renderer.
fn device_stroke_width(width: f32, transform: Affine2D) -> f32 {
    (width * transform.determinant().abs().sqrt()).max(1.0)
}

/// Push a stroked polyline (closed or open) as triangle quads without antialiasing.
#[allow(clippy::too_many_arguments)]
pub fn tessellate_polyline_stroke(
    pts: &[[f32; 2]],
    closed: bool,
    width: f32,
    transform: Affine2D,
    color: Color,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    if pts.len() < 2 || width <= 0.0 {
        return;
    }
    let rgba = color_to_profile_rgba(color, profile);
    let half = device_stroke_width(width, transform) * 0.5;
    let seg_count = if closed { pts.len() } else { pts.len() - 1 };

    for i in 0..seg_count {
        let a = transform.transform_point(pts[i]);
        let b = transform.transform_point(pts[(i + 1) % pts.len()]);
        push_segment_quad(a, b, half, rgba, verts, indices);
    }
}

/// One straight segment in device pixels as a hard-edged quad.
fn push_segment_quad(
    a: [f32; 2],
    b: [f32; 2],
    half: f32,
    rgba: [f32; 4],
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len = dx.hypot(dy);
    if len < 1e-5 {
        return;
    }
    let nx = -dy / len * half;
    let ny = dx / len * half;
    let base = verts.len() as u32;
    verts.push(UiVertex {
        pos: [a[0] + nx, a[1] + ny],
        uv: [0.0, 0.0],
        color: rgba,
    });
    verts.push(UiVertex {
        pos: [b[0] + nx, b[1] + ny],
        uv: [1.0, 0.0],
        color: rgba,
    });
    verts.push(UiVertex {
        pos: [b[0] - nx, b[1] - ny],
        uv: [1.0, 1.0],
        color: rgba,
    });
    verts.push(UiVertex {
        pos: [a[0] - nx, a[1] - ny],
        uv: [0.0, 1.0],
        color: rgba,
    });
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

#[allow(clippy::too_many_arguments)]
pub fn tessellate_arc_stroke(
    cx: f32,
    cy: f32,
    r: f32,
    start_deg: f32,
    end_deg: f32,
    width: f32,
    transform: Affine2D,
    color: Color,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    let steps = 40usize;
    let pts: Vec<[f32; 2]> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = (start_deg + (end_deg - start_deg) * t).to_radians();
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect();
    tessellate_polyline_stroke(
        &pts, false, width, transform, color, profile, verts, indices,
    );
}

// ---------------------------------------------------------------------------------------------
// Antialiased geometry (`G-120`): every slanted or curved edge gets a one pixel wide band that fades
// from the colour to transparent, half inside and half outside of the exact edge. Horizontal and
// vertical edges of rects and lines stay on whole pixels, exactly as without antialiasing.
// ---------------------------------------------------------------------------------------------

/// Half of the width of the fading band, in device pixels.
const HALF_BAND: f32 = 0.5;
/// How far a corner may reach out, as a multiple of the offset of its edges.
const MITER_LIMIT: f32 = 4.0;

fn is_axis_aligned(transform: Affine2D) -> bool {
    transform.0[1].abs() < 1e-5 && transform.0[2].abs() < 1e-5
}

fn faded(rgba: [f32; 4], alpha: f32, profile: ColorProfile) -> [f32; 4] {
    match profile {
        ColorProfile::SrgbCompatibility => [rgba[0], rgba[1], rgba[2], rgba[3] * alpha],
        ColorProfile::LinearPremultiplied => rgba.map(|c| c * alpha),
    }
}

/// Drop points on top of their neighbour (and a closing point on top of the first one).
fn drop_repeated_points(pts: &mut Vec<[f32; 2]>, closed: bool) {
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3;
    pts.dedup_by(|b, a| near(*a, *b));
    while closed && pts.len() > 1 && near(pts[0], pts[pts.len() - 1]) {
        pts.pop();
    }
}

/// Unit normal of the segment `a -> b` (its left side in screen coordinates).
fn normal(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy).max(1e-6);
    [dy / len, -dx / len]
}

/// Where a point between two edges moves when both edges move outwards by one pixel.
fn miter(n0: [f32; 2], n1: [f32; 2]) -> [f32; 2] {
    let sum = [n0[0] + n1[0], n0[1] + n1[1]];
    let len = sum[0].hypot(sum[1]);
    if len < 1e-3 {
        return n0;
    }
    let m = [sum[0] / len, sum[1] / len];
    let reach = (1.0 / (m[0] * n0[0] + m[1] * n0[1]).max(1e-3)).min(MITER_LIMIT);
    [m[0] * reach, m[1] * reach]
}

/// First pixel whose centre is not left of (above) `edge`: where a hard edge starts to cover.
fn snap(edge: f32) -> f32 {
    (edge - 0.5).ceil()
}

/// A rect with round corners in device pixels, with its straight sides on whole pixels. `grow` is
/// the distance of the outline from the rect's edge band (half the stroke width, 0 for a fill).
fn snapped_round_rect(shape: &Shape, transform: Affine2D, grow: f32) -> Option<Shape> {
    let Shape::Rect { x, y, w, h, radius } = *shape else {
        return None;
    };
    if !is_axis_aligned(transform) {
        return None;
    }
    let r = transform.transform_rect_bounds(axiom_ui_core::Rect::new(x, y, w, h));
    let (left, top) = (snap(r.x - grow) + grow, snap(r.y - grow) + grow);
    let (right, bottom) = (
        snap(r.right() - grow) + grow,
        snap(r.bottom() - grow) + grow,
    );
    Some(Shape::Rect {
        x: left,
        y: top,
        w: (right - left).max(0.0),
        h: (bottom - top).max(0.0),
        radius: radius * transform.determinant().abs().sqrt(),
    })
}

/// Fill a closed outline given in device pixels; `color_at` gets the outline's own points.
fn fill_outline_aa(
    mut pts: Vec<[f32; 2]>,
    profile: ColorProfile,
    color_at: impl Fn([f32; 2]) -> [f32; 4],
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    drop_repeated_points(&mut pts, true);
    let n = pts.len();
    if n < 3 {
        return;
    }
    let mut area = 0.0f32;
    let mut around = 0.0f32;
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        area += (a[0] - pts[0][0]) * (b[1] - pts[0][1]) - (b[0] - pts[0][0]) * (a[1] - pts[0][1]);
        around += (a[0] - b[0]).hypot(a[1] - b[1]);
    }
    let outwards = if area >= 0.0 { 1.0 } else { -1.0 };
    let area = area.abs() * 0.5;
    if area < 1e-4 {
        return;
    }
    // Something thinner than a pixel has no solid inside: fade it by the part it covers.
    let inset = (area / around).min(HALF_BAND);
    let strength = 4.0 * inset / (2.0 * inset + 1.0);

    let base = verts.len() as u32;
    for i in 0..n {
        let p = pts[i];
        let m = miter(normal(pts[(i + n - 1) % n], p), normal(p, pts[(i + 1) % n]));
        let m = [m[0] * outwards, m[1] * outwards];
        let rgba = color_at(p);
        verts.push(UiVertex {
            pos: [p[0] - m[0] * inset, p[1] - m[1] * inset],
            uv: [0.0, 0.0],
            color: faded(rgba, strength, profile),
        });
        verts.push(UiVertex {
            pos: [p[0] + m[0] * HALF_BAND, p[1] + m[1] * HALF_BAND],
            uv: [0.0, 0.0],
            color: faded(rgba, 0.0, profile),
        });
    }
    for [a, b, c] in ear_clip_polygon(&pts) {
        indices.extend_from_slice(&[
            base + 2 * a as u32,
            base + 2 * b as u32,
            base + 2 * c as u32,
        ]);
    }
    for i in 0..n as u32 {
        let j = (i + 1) % n as u32;
        let (i0, i1) = (base + 2 * i, base + 2 * j);
        indices.extend_from_slice(&[i0, i0 + 1, i1 + 1, i0, i1 + 1, i1]);
    }
}

/// Stroke a path given in device pixels. Open ends are round, so that lines drawn one after the
/// other join without a gap.
fn stroke_path_aa(
    mut pts: Vec<[f32; 2]>,
    closed: bool,
    half: f32,
    profile: ColorProfile,
    color_at: impl Fn([f32; 2]) -> [f32; 4],
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    drop_repeated_points(&mut pts, closed);
    let n = pts.len();
    if n < 2 {
        return;
    }
    let closed = closed && n > 2;
    let solid = (half - HALF_BAND).max(0.0);
    let reach = half + HALF_BAND;
    let vertex = |p: [f32; 2], d: [f32; 2], by: f32| {
        let pos = [p[0] + d[0] * by, p[1] + d[1] * by];
        let alpha = if by.abs() > solid { 0.0 } else { 1.0 };
        UiVertex {
            pos,
            uv: [0.0, 0.0],
            color: faded(color_at(pos), alpha, profile),
        }
    };

    let base = verts.len() as u32;
    for i in 0..n {
        let before = (i > 0 || closed).then(|| normal(pts[(i + n - 1) % n], pts[i]));
        let after = (i + 1 < n || closed).then(|| normal(pts[i], pts[(i + 1) % n]));
        let d = match (before, after) {
            (Some(a), Some(b)) => miter(a, b),
            (Some(d), None) | (None, Some(d)) => d,
            (None, None) => return,
        };
        verts.push(vertex(pts[i], d, reach));
        verts.push(vertex(pts[i], d, solid));
        verts.push(vertex(pts[i], d, -solid));
        verts.push(vertex(pts[i], d, -reach));
    }
    let segments = if closed { n } else { n - 1 };
    for i in 0..segments {
        let a = base + 4 * i as u32;
        let b = base + 4 * ((i + 1) % n) as u32;
        for k in 0..3 {
            if k == 1 && solid <= 0.0 {
                continue;
            }
            indices.extend_from_slice(&[a + k, a + k + 1, b + k + 1, a + k, b + k + 1, b + k]);
        }
    }
    if closed {
        return;
    }
    // Round ends.
    let steps = ((reach * 1.5).ceil() as usize).clamp(3, 16);
    for (at, from) in [
        (pts[0], normal(pts[1], pts[0])),
        (pts[n - 1], normal(pts[n - 2], pts[n - 1])),
    ] {
        let middle = verts.len() as u32;
        verts.push(vertex(at, [0.0, 0.0], 0.0));
        for k in 0..=steps {
            let (s, c) = (std::f32::consts::PI * k as f32 / steps as f32).sin_cos();
            let d = [from[0] * c - from[1] * s, from[0] * s + from[1] * c];
            verts.push(vertex(at, d, solid));
            verts.push(vertex(at, d, reach));
        }
        for k in 0..steps as u32 {
            let (i0, i1) = (middle + 1 + 2 * k, middle + 3 + 2 * k);
            if solid > 0.0 {
                indices.extend_from_slice(&[middle, i0, i1]);
            }
            indices.extend_from_slice(&[i0, i0 + 1, i1 + 1, i0, i1 + 1, i1]);
        }
    }
}

fn device_points(shape: &Shape, transform: Affine2D) -> Vec<[f32; 2]> {
    let mut pts = shape.to_polygon_points(48);
    for p in &mut pts {
        *p = transform.transform_point(*p);
    }
    pts
}

/// Antialiased [`tessellate_shape_fill`].
pub fn tessellate_shape_fill_aa(
    shape: &Shape,
    transform: Affine2D,
    color: Color,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    let rgba = color_to_profile_rgba(color, profile);
    fill_shape_aa(
        shape,
        transform,
        profile,
        |_| rgba,
        verts,
        indices,
        |v, i| tessellate_shape_fill(shape, transform, color, profile, v, i),
    );
}

/// Antialiased [`tessellate_gradient_fill`].
pub fn tessellate_gradient_fill_aa(
    shape: &Shape,
    rect: axiom_ui_core::Rect,
    grad: &LinearGradient,
    transform: Affine2D,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    let Some(inverse) = transform.inverse() else {
        return;
    };
    let color_at = |p: [f32; 2]| {
        let p = inverse.transform_point(p);
        let t = project_gradient_t(p[0], p[1], rect, grad.angle_deg);
        color_to_profile_rgba(grad.sample(t), profile)
    };
    fill_shape_aa(
        shape,
        transform,
        profile,
        color_at,
        verts,
        indices,
        |v, i| tessellate_gradient_fill(shape, rect, grad, transform, profile, v, i),
    );
}

fn fill_shape_aa(
    shape: &Shape,
    transform: Affine2D,
    profile: ColorProfile,
    color_at: impl Fn([f32; 2]) -> [f32; 4],
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
    hard: impl FnOnce(&mut Vec<UiVertex>, &mut Vec<u32>),
) {
    if shape.is_empty() {
        return;
    }
    match *shape {
        Shape::Rect { radius, .. } if radius <= 0.01 && is_axis_aligned(transform) => {
            hard(verts, indices);
        }
        // A whole turn has no straight ends: a disc, or a ring drawn as one thick circle.
        Shape::Sector {
            cx,
            cy,
            outer_r,
            inner_r,
            start_deg,
            end_deg,
        } if (end_deg - start_deg).abs() >= 359.99 => {
            if inner_r <= 0.01 {
                let pts = device_points(&Shape::circle(cx, cy, outer_r), transform);
                fill_outline_aa(pts, profile, color_at, verts, indices);
            } else {
                let middle = Shape::circle(cx, cy, (outer_r + inner_r) * 0.5);
                let half = device_stroke_width(outer_r - inner_r, transform) * 0.5;
                let pts = device_points(&middle, transform);
                stroke_path_aa(pts, true, half, profile, color_at, verts, indices);
            }
        }
        _ => {
            let pts = match snapped_round_rect(shape, transform, 0.0) {
                Some(r) if r.is_empty() => return,
                Some(r) => r.to_polygon_points(48),
                None => device_points(shape, transform),
            };
            fill_outline_aa(pts, profile, color_at, verts, indices);
        }
    }
}

/// Antialiased outline of a shape.
pub fn tessellate_shape_stroke_aa(
    shape: &Shape,
    width: f32,
    transform: Affine2D,
    color: Color,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    if width <= 0.0 || shape.is_empty() {
        return;
    }
    if matches!(*shape, Shape::Rect { radius, .. } if radius <= 0.01) && is_axis_aligned(transform)
    {
        let pts = shape.to_polygon_points(48);
        tessellate_polyline_stroke(&pts, true, width, transform, color, profile, verts, indices);
        return;
    }
    let mut half = device_stroke_width(width, transform) * 0.5;
    let whole = (half * 2.0).round() * 0.5;
    let pts = match snapped_round_rect(shape, transform, whole) {
        Some(r) => {
            half = whole;
            r.to_polygon_points(48)
        }
        None => device_points(shape, transform),
    };
    let rgba = color_to_profile_rgba(color, profile);
    stroke_path_aa(pts, true, half, profile, |_| rgba, verts, indices);
}

/// Antialiased straight line. Horizontal and vertical lines keep their hard edges.
#[allow(clippy::too_many_arguments)]
pub fn tessellate_line_aa(
    a: [f32; 2],
    b: [f32; 2],
    width: f32,
    transform: Affine2D,
    color: Color,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    if width <= 0.0 {
        return;
    }
    let rgba = color_to_profile_rgba(color, profile);
    let half = device_stroke_width(width, transform) * 0.5;
    let a = transform.transform_point(a);
    let b = transform.transform_point(b);
    if (a[0] - b[0]).abs() < 1e-3 || (a[1] - b[1]).abs() < 1e-3 {
        push_segment_quad(a, b, half, rgba, verts, indices);
    } else {
        stroke_path_aa(vec![a, b], false, half, profile, |_| rgba, verts, indices);
    }
}

/// Antialiased [`tessellate_arc_stroke`]; a whole turn is a closed ring.
#[allow(clippy::too_many_arguments)]
pub fn tessellate_arc_stroke_aa(
    cx: f32,
    cy: f32,
    r: f32,
    start_deg: f32,
    end_deg: f32,
    width: f32,
    transform: Affine2D,
    color: Color,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    if width <= 0.0 || r <= 0.0 {
        return;
    }
    let whole_turn = (end_deg - start_deg).abs() >= 359.99;
    let steps = 40usize;
    let pts = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = (start_deg + (end_deg - start_deg) * t).to_radians();
            transform.transform_point([cx + r * a.cos(), cy + r * a.sin()])
        })
        .collect();
    let half = device_stroke_width(width, transform) * 0.5;
    let rgba = color_to_profile_rgba(color, profile);
    stroke_path_aa(pts, whole_turn, half, profile, |_| rgba, verts, indices);
}

/// Everything of one `DisplayCmd::DrawGeometry`: shadow, fill and outline, in paint order.
#[allow(clippy::too_many_arguments)]
pub fn tessellate_geometry(
    shape: &Shape,
    fill: Option<&PaintFill>,
    stroke: Option<&StrokeStyle>,
    shadow: Option<&DropShadow>,
    antialias: bool,
    transform: Affine2D,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    if shape.is_empty() {
        return;
    }
    let mut solid = |shape: &Shape, transform: Affine2D, color: Color| {
        if antialias {
            tessellate_shape_fill_aa(shape, transform, color, profile, verts, indices);
        } else {
            tessellate_shape_fill(shape, transform, color, profile, verts, indices);
        }
    };
    // Soft multi-ring shadow approximation (does not expand hit geometry)
    if let Some(sh) = shadow {
        if sh.blur > 0.0 && sh.color.a > 0 {
            let rings = 3usize;
            for r in (1..=rings).rev() {
                let frac = r as f32 / rings as f32;
                let expand = sh.blur * 0.45 * frac;
                let alpha = ((sh.color.a as f32) * (0.28 / rings as f32))
                    .round()
                    .clamp(1.0, 255.0) as u8;
                let color = Color::rgba(sh.color.r, sh.color.g, sh.color.b, alpha);
                let at = transform.compose(Affine2D::translate(sh.offset_x, sh.offset_y));
                solid(&expand_shape_for_shadow(shape, expand), at, color);
            }
        }
    }
    match fill {
        Some(PaintFill::Solid(color)) => solid(shape, transform, *color),
        Some(PaintFill::LinearGradient { rect, gradient }) if antialias => {
            tessellate_gradient_fill_aa(shape, *rect, gradient, transform, profile, verts, indices);
        }
        Some(PaintFill::LinearGradient { rect, gradient }) => {
            tessellate_gradient_fill(shape, *rect, gradient, transform, profile, verts, indices);
        }
        None => {}
    }
    if let Some(st) = stroke {
        if antialias {
            tessellate_shape_stroke_aa(
                shape, st.width, transform, st.color, profile, verts, indices,
            );
        } else {
            let pts = shape.to_polygon_points(48);
            tessellate_polyline_stroke(
                &pts, true, st.width, transform, st.color, profile, verts, indices,
            );
        }
    }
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
