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
    gradient_position([px, py], rect, angle_deg).clamp(0.0, 1.0)
}

/// [`project_gradient_t`] without its limits: below 0 or above 1 outside of the gradient's rect.
fn gradient_position(p: [f32; 2], rect: axiom_ui_core::Rect, angle_deg: f32) -> f32 {
    let rad = angle_deg.to_radians();
    let ux = rad.cos();
    let uy = rad.sin();
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let half_span = (rect.w * 0.5 * ux.abs() + rect.h * 0.5 * uy.abs()).max(1e-4);
    let proj = (p[0] - cx) * ux + (p[1] - cy) * uy;
    proj / (2.0 * half_span) + 0.5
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
    if let Some(ring) = closed_ring(shape, transform) {
        fill_ring(&ring, false, rgba, profile, verts, indices);
        return;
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
            color: rgba,
        });
    }
    for [a, b, c] in ear_clip_polygon(&pts) {
        indices.push(base + a as u32);
        indices.push(base + b as u32);
        indices.push(base + c as u32);
    }
}

/// Push a shape filled with a multi-stop linear gradient, without antialiasing.
pub fn tessellate_gradient_fill(
    shape: &Shape,
    rect: axiom_ui_core::Rect,
    grad: &LinearGradient,
    transform: Affine2D,
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    let (mut v, mut i) = (Vec::new(), Vec::new());
    tessellate_shape_fill(shape, transform, Color::WHITE, profile, &mut v, &mut i);
    paint_gradient((&v, &i), rect, grad, transform, profile, verts, indices);
}

/// Push the white triangles of `white` (in device pixels) in the colours of a gradient. They are cut
/// where the colours do not run straight on, so that every stop is seen wherever the corners of the
/// shape are.
fn paint_gradient(
    white: (&[UiVertex], &[u32]),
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
    // Stops are mixed in sRGB: in a linear target only short pieces come out straight.
    let steps = match profile {
        ColorProfile::SrgbCompatibility => 1,
        ColorProfile::LinearPremultiplied => 16,
    };
    let mut cuts: Vec<f32> = (0..=steps)
        .map(|i| i as f32 / steps as f32)
        .chain(grad.stops.iter().map(|s| s.offset))
        .collect();
    cuts.sort_by(f32::total_cmp);
    // What is closer is thinner than the 1/256 pixel a GPU places corners by, up to 3900 pixels.
    cuts.dedup_by(|b, a| *b - *a < 1e-6);
    cuts.push(f32::INFINITY);

    // Corners of a piece: position in device pixels, coverage, position along the gradient.
    type Corner = ([f32; 2], f32, f32);
    let mut piece: Vec<Corner> = Vec::with_capacity(8);
    let mut before: Vec<Corner> = Vec::with_capacity(8);
    let mut after: Vec<Corner> = Vec::with_capacity(8);
    for triangle in white.1.as_chunks::<3>().0 {
        piece.clear();
        piece.extend(triangle.iter().map(|&i| {
            let v = &white.0[i as usize];
            let t = gradient_position(inverse.transform_point(v.pos), rect, grad.angle_deg);
            (v.pos, v.color[3], t)
        }));
        let mut start = f32::NEG_INFINITY;
        for &cut in &cuts {
            before.clear();
            after.clear();
            for (k, &a) in piece.iter().enumerate() {
                let b = piece[(k + 1) % piece.len()];
                if a.2 <= cut {
                    before.push(a);
                }
                if a.2 >= cut {
                    after.push(a);
                }
                if (a.2 < cut && b.2 > cut) || (a.2 > cut && b.2 < cut) {
                    // From the same end for both triangles of an edge, so that no gap opens.
                    let (lo, hi) = if a.2 < b.2 { (a, b) } else { (b, a) };
                    let f = (cut - lo.2) / (hi.2 - lo.2);
                    let mix = |x: f32, y: f32| x + (y - x) * f;
                    let pos = [mix(lo.0[0], hi.0[0]), mix(lo.0[1], hi.0[1])];
                    let middle = (pos, mix(lo.1, hi.1), cut);
                    before.push(middle);
                    after.push(middle);
                }
            }
            if before.len() >= 3 {
                let base = verts.len() as u32;
                // Inside of the piece, for the right side of two stops at one offset.
                let inside = ((cut - start) * 0.02).clamp(2.5e-7, 1e-4);
                verts.extend(before.iter().map(|&(pos, coverage, t)| {
                    let color = grad.sample(t.clamp(start + inside, cut - inside));
                    UiVertex {
                        pos,
                        uv: [0.0, 0.0],
                        color: faded(color_to_profile_rgba(color, profile), coverage, profile),
                    }
                }));
                for k in 2..before.len() as u32 {
                    indices.extend_from_slice(&[base, base + k - 1, base + k]);
                }
            }
            if after.len() < 3 {
                break;
            }
            std::mem::swap(&mut piece, &mut after);
            start = cut;
        }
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

/// Whether horizontal and vertical edges stay so (a quarter turn swaps them).
fn is_axis_aligned(transform: Affine2D) -> bool {
    let [a, b, c, d, ..] = transform.0;
    b.abs() < 1e-5 && c.abs() < 1e-5 || a.abs() < 1e-5 && d.abs() < 1e-5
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

/// Outline of a rect with round corners in device pixels, with its straight sides on whole pixels.
/// `grow` is how far its painted edge lies outside of the outline (half the width of a stroke, 0 for
/// a fill).
fn snapped_round_rect(shape: &Shape, transform: Affine2D, grow: f32) -> Option<Vec<[f32; 2]>> {
    let Shape::Rect { x, y, w, h, .. } = *shape else {
        return None;
    };
    if !is_axis_aligned(transform) {
        return None;
    }
    let r = transform.transform_rect_bounds(axiom_ui_core::Rect::new(x, y, w, h));
    let place = |v: f32, from: f32, to: f32| {
        let (start, end) = (snap(from - grow) + grow, snap(to - grow) + grow);
        start + (v - from) * (end - start).max(0.0) / (to - from).max(1e-6)
    };
    let mut pts = device_points(shape, transform);
    for p in &mut pts {
        *p = [place(p[0], r.x, r.right()), place(p[1], r.y, r.bottom())];
    }
    Some(pts)
}

/// Whether opposite sides of a simple outline come closer to each other than `width` somewhere.
/// Always false for a convex one, which is only that thin at its corners.
fn has_thinner_part(pts: &[[f32; 2]], outwards: f32, width: f32) -> bool {
    let n = pts.len();
    let turn = |i: usize| cross2(pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]) * outwards;
    if (0..n).all(|i| turn(i) >= -1e-4) {
        return false;
    }
    let outside = |i: usize| normal(pts[i], pts[(i + 1) % n]).map(|v| v * outwards);
    (0..n).any(|i| {
        let (p, n0, n1) = (pts[i], outside((i + n - 1) % n), outside(i));
        (0..n).filter(|&j| j != i && (j + 1) % n != i).any(|j| {
            let (a, b, facing) = (pts[j], pts[(j + 1) % n], outside(j));
            let ab = [b[0] - a[0], b[1] - a[1]];
            let along = ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1])
                / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-12);
            let along = along.clamp(0.0, 1.0);
            let to = [a[0] + ab[0] * along - p[0], a[1] + ab[1] * along - p[1]];
            to[0].hypot(to[1]) < width
                && [n0, n1].iter().any(|side| {
                    side[0] * facing[0] + side[1] * facing[1] < -0.5
                        && side[0] * to[0] + side[1] * to[1] < 0.0
                })
        })
    })
}

/// Fill a closed outline given in device pixels.
fn fill_outline_aa(
    mut pts: Vec<[f32; 2]>,
    rgba: [f32; 4],
    profile: ColorProfile,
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
    // Something thinner than a pixel has no solid inside: fade it by the part it covers.
    let inset = (area / around).min(HALF_BAND);
    if area < 1e-4 || has_thinner_part(&pts, outwards, inset * 1.9) {
        // Lobes of an outline that crosses itself can cancel out: those have no outside to fade to.
        // The two sides of a part much thinner than the rest would change places.
        let double_area = |t: &[usize; 3]| cross2(pts[t[0]], pts[t[1]], pts[t[2]]).abs();
        let triangles = ear_clip_polygon(&pts);
        if triangles.iter().map(double_area).sum::<f32>() > 1e-2 {
            let base = verts.len() as u32;
            verts.extend(pts.iter().map(|&pos| UiVertex {
                pos,
                uv: [0.0, 0.0],
                color: rgba,
            }));
            indices.extend(triangles.iter().flatten().map(|&i| base + i as u32));
        }
        return;
    }
    let strength = 4.0 * inset / (2.0 * inset + 1.0);

    let base = verts.len() as u32;
    for i in 0..n {
        let p = pts[i];
        let m = miter(normal(pts[(i + n - 1) % n], p), normal(p, pts[(i + 1) % n]));
        let m = [m[0] * outwards, m[1] * outwards];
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

/// Stroke a path given in device pixels, with edges that fade over `band` to both sides (0 for hard
/// ones). Open ends are round, so that lines drawn one after the other join without a gap.
#[allow(clippy::too_many_arguments)]
fn stroke_path(
    mut pts: Vec<[f32; 2]>,
    closed: bool,
    half: f32,
    band: f32,
    rgba: [f32; 4],
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    drop_repeated_points(&mut pts, closed);
    let n = pts.len();
    if n < 2 {
        return;
    }
    let closed = closed && n > 2;
    let solid = (half - band).max(0.0);
    let reach = half + band;
    let vertex = |p: [f32; 2], d: [f32; 2], by: f32| {
        let pos = [p[0] + d[0] * by, p[1] + d[1] * by];
        let alpha = if by.abs() > solid { 0.0 } else { 1.0 };
        UiVertex {
            pos,
            uv: [0.0, 0.0],
            color: faded(rgba, alpha, profile),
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
            let empty = if k == 1 { solid <= 0.0 } else { band <= 0.0 };
            if empty {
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

/// Degrees from which on an arc is a closed circle.
const WHOLE_TURN: f32 = 359.99;

/// Outer and inner circle of a ring without ends, point by point, and its centre, in device pixels.
struct ClosedRing {
    outer: Vec<[f32; 2]>,
    inner: Vec<[f32; 2]>,
    centre: [f32; 2],
}

fn closed_ring(shape: &Shape, transform: Affine2D) -> Option<ClosedRing> {
    let Shape::Sector {
        cx,
        cy,
        outer_r,
        inner_r,
        start_deg,
        end_deg,
    } = *shape
    else {
        return None;
    };
    let circle = |r| device_points(&Shape::circle(cx, cy, r), transform);
    ((end_deg - start_deg).abs() >= WHOLE_TURN && inner_r > 0.01).then(|| ClosedRing {
        outer: circle(outer_r),
        inner: circle(inner_r),
        centre: transform.transform_point([cx, cy]),
    })
}

/// Fill the space between the two circles of a ring, with fading edges if `antialias`.
fn fill_ring(
    ring: &ClosedRing,
    antialias: bool,
    rgba: [f32; 4],
    profile: ColorProfile,
    verts: &mut Vec<UiVertex>,
    indices: &mut Vec<u32>,
) {
    let n = ring.outer.len();
    // Away from the centre, one pixel from the edge that goes through point `i`.
    let outwards = |pts: &[[f32; 2]], i: usize| {
        let p = pts[i];
        let m = miter(normal(pts[(i + n - 1) % n], p), normal(p, pts[(i + 1) % n]));
        let away = m[0] * (p[0] - ring.centre[0]) + m[1] * (p[1] - ring.centre[1]);
        if away < 0.0 {
            [-m[0], -m[1]]
        } else {
            m
        }
    };
    let base = verts.len() as u32;
    let mut push = |p: [f32; 2], d: [f32; 2], by: f32, alpha: f32| {
        verts.push(UiVertex {
            pos: [p[0] + d[0] * by, p[1] + d[1] * by],
            uv: [0.0, 0.0],
            color: faded(rgba, alpha, profile),
        });
    };
    for i in 0..n {
        let (o, q) = (ring.outer[i], ring.inner[i]);
        if !antialias {
            push(o, [0.0; 2], 0.0, 1.0);
            push(q, [0.0; 2], 0.0, 1.0);
            continue;
        }
        let (from_o, from_q) = (outwards(&ring.outer, i), outwards(&ring.inner, i));
        // Thinner than a pixel: no solid inside, as in `fill_outline_aa`.
        let thick = (o[0] - q[0]) * from_o[0] + (o[1] - q[1]) * from_o[1];
        let inset = (thick * 0.5).clamp(0.0, HALF_BAND);
        let strength = 4.0 * inset / (2.0 * inset + 1.0);
        let hole = (q[0] - ring.centre[0]).hypot(q[1] - ring.centre[1]);
        push(o, from_o, HALF_BAND, 0.0);
        push(o, from_o, -inset, strength);
        push(q, from_q, inset, strength);
        push(q, from_q, -HALF_BAND.min(hole), 0.0);
    }
    let across = if antialias { 4 } else { 2 };
    for i in 0..n as u32 {
        let (a, b) = (base + across * i, base + across * ((i + 1) % n as u32));
        for k in 0..across - 1 {
            indices.extend_from_slice(&[a + k, a + k + 1, b + k + 1, a + k, b + k + 1, b + k]);
        }
    }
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
    let (mut v, mut i) = (Vec::new(), Vec::new());
    tessellate_shape_fill_aa(shape, transform, Color::WHITE, profile, &mut v, &mut i);
    paint_gradient((&v, &i), rect, grad, transform, profile, verts, indices);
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
    if shape.is_empty() {
        return;
    }
    let rgba = color_to_profile_rgba(color, profile);
    match *shape {
        Shape::Rect { radius, .. } if radius <= 0.01 && is_axis_aligned(transform) => {
            tessellate_shape_fill(shape, transform, color, profile, verts, indices);
        }
        // A whole turn has no straight ends.
        Shape::Sector {
            cx,
            cy,
            outer_r,
            start_deg,
            end_deg,
            ..
        } if (end_deg - start_deg).abs() >= WHOLE_TURN => {
            if let Some(ring) = closed_ring(shape, transform) {
                fill_ring(&ring, true, rgba, profile, verts, indices);
            } else {
                let pts = device_points(&Shape::circle(cx, cy, outer_r), transform);
                fill_outline_aa(pts, rgba, profile, verts, indices);
            }
        }
        _ => {
            let pts = snapped_round_rect(shape, transform, 0.0)
                .unwrap_or_else(|| device_points(shape, transform));
            fill_outline_aa(pts, rgba, profile, verts, indices);
        }
    }
}

/// Outline of a shape without antialiasing, in triangles that do not overlap.
#[allow(clippy::too_many_arguments)]
fn tessellate_shape_stroke(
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
    let half = device_stroke_width(width, transform) * 0.5;
    let rgba = color_to_profile_rgba(color, profile);
    let Shape::Rect { x, y, w, h, radius } = *shape else {
        let pts = device_points(shape, transform);
        stroke_path(pts, true, half, 0.0, rgba, profile, verts, indices);
        return;
    };
    if radius > 0.01 || !is_axis_aligned(transform) {
        let pts = device_points(shape, transform);
        stroke_path(pts, true, half, 0.0, rgba, profile, verts, indices);
        return;
    }
    // Four bars from corner to corner; the upright ones leave out what the others cover.
    let r = transform.transform_rect_bounds(axiom_ui_core::Rect::new(x, y, w, h));
    let (x0, x1, y0, y1) = (r.x, r.right(), r.y, r.bottom());
    let (below_top, above_bottom) = (y0 + half, (y1 - half).max(y0 + half));
    let mut bar = |x0: f32, x1: f32, y0: f32, y1: f32| {
        if x1 > x0 && y1 > y0 {
            let base = verts.len() as u32;
            verts.extend(
                [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|pos| UiVertex {
                    pos,
                    uv: [0.0, 0.0],
                    color: rgba,
                }),
            );
            indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
        }
    };
    bar(x0, x1, y0 - half, below_top);
    bar(x0, x1, above_bottom, y1 + half);
    bar(x0 - half, x0, y0, y1);
    bar(x1, x1 + half, y0, y1);
    let (left, right) = ((x0 + half).min(x1), (x1 - half).max((x0 + half).min(x1)));
    bar(x0, left, below_top, above_bottom);
    bar(right, x1, below_top, above_bottom);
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
        tessellate_shape_stroke(shape, width, transform, color, profile, verts, indices);
        return;
    }
    let mut half = device_stroke_width(width, transform) * 0.5;
    let whole = (half * 2.0).round() * 0.5;
    let pts = match snapped_round_rect(shape, transform, whole) {
        Some(pts) => {
            half = whole;
            pts
        }
        None => device_points(shape, transform),
    };
    let rgba = color_to_profile_rgba(color, profile);
    stroke_path(pts, true, half, HALF_BAND, rgba, profile, verts, indices);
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
        stroke_path(
            vec![a, b],
            false,
            half,
            HALF_BAND,
            rgba,
            profile,
            verts,
            indices,
        );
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
    let whole_turn = (end_deg - start_deg).abs() >= WHOLE_TURN;
    // More than one turn is the same ring.
    let end_deg = end_deg.clamp(start_deg - 360.0, start_deg + 360.0);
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
    stroke_path(
        pts, whole_turn, half, HALF_BAND, rgba, profile, verts, indices,
    );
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
            tessellate_shape_stroke(
                shape, st.width, transform, st.color, profile, verts, indices,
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
