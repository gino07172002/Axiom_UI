//! Pure-Rust 2D Geometry Tessellator for GPU triangles (rects, rounded rects, circles,
//! ear-clipped concave/convex polygons, stroked paths, arcs, lines).

use axiom_ui_core::{Affine2D, Color, ColorProfile, LinearGradient, Shape};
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

/// Push a stroked polyline (closed or open) as triangle quads.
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
    let half = width * 0.5;
    let seg_count = if closed { pts.len() } else { pts.len() - 1 };

    for i in 0..seg_count {
        let a = transform.transform_point(pts[i]);
        let b = transform.transform_point(pts[(i + 1) % pts.len()]);
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        if len < 1e-5 {
            continue;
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
