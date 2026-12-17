//! M8.3 / M8.5 AUL-Driven Showcase Verification Tests.
//!
//! Proves that all 4 flagship showcases (`Studio Editor`, `File Explorer`, `Responsive Dashboard`,
//! and `AAA Game UI`) are authored purely in `.aul` + standard widgets (ZERO hand-assembled
//! `DisplayList`s for UI layout/text/controls!), respond interactively to real coordinate clicks,
//! typing, wheel scroll, sorting, and shortcuts, and render cleanly on hardware `wgpu 24`.

use axiom_ui::{App, HeadlessApp};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

const ASTRAL_PERK_WGSL: &str = r#"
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
    let sheen = 0.5 + 0.5 * sin(in.pos_px.x * 0.035 + in.pos_px.y * 0.025 + mat.time_s * 2.2);
    let base = vec3<f32>(0.11, 0.09, 0.22);
    let violet = vec3<f32>(0.34, 0.22, 0.56);
    let gold = vec3<f32>(0.76, 0.58, 0.26);
    let mid = mix(base, violet, sheen * 0.55);
    let rgb = mix(mid, gold, pow(sheen, 4.0) * clamp(mat.p0, 0.0, 0.45));
    return vec4<f32>(rgb, 0.96);
}
"#;

fn evidence_m8_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs")
        .join("evidence")
        .join("m8")
}

fn maybe_save_gpu(app: &mut HeadlessApp, w: f32, h: f32, dpi: f32, filename: &str) {
    let (img, stats) = app.render_gpu(w, h, dpi).expect("hardware wgpu render");
    assert_eq!(img.width, (w * dpi) as u32);
    assert_eq!(img.height, (h * dpi) as u32);
    assert!(stats.draw_calls > 0 && stats.triangles > 80);
    if std::env::var_os("AXIOM_UI_UPDATE_GOLDENS").is_some() {
        let dir = evidence_m8_dir();
        std::fs::create_dir_all(&dir).unwrap();
        img.save_png(&dir.join(filename)).unwrap();
    }
}

/// Raytrace a clean lit 3D Editor scene (sky dome, perspective world grid, PBR metallic sphere,
/// architectural pedestal, ground shadow, and RGB 3D translate gizmo) to prove real transparent
/// `ViewportHole` (`LoadOp::Load`) compositing (`M8.5`).
fn synthesize_studio_3d_scene_rgba(w: u32, h: u32, vp_rect_px: [f32; 4]) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    let [vx, vy, vw, vh] = vp_rect_px;
    let cam = [0.0f32, 2.3, 5.8];
    let light_dir = {
        let l = [0.58f32, 0.72, 0.38];
        let len = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        [l[0] / len, l[1] / len, l[2] / len]
    };
    let sphere_c = [0.0f32, 1.05, 0.0];
    let sphere_r = 1.02f32;

    for py in 0..h {
        for px in 0..w {
            let i = ((py * w + px) * 4) as usize;
            // Outside viewport hole just fill studio canvas tone
            if (px as f32) < vx - 2.0
                || (px as f32) > vx + vw + 2.0
                || (py as f32) < vy - 2.0
                || (py as f32) > vy + vh + 2.0
            {
                out[i] = 16;
                out[i + 1] = 19;
                out[i + 2] = 25;
                out[i + 3] = 255;
                continue;
            }
            let u = ((px as f32 - vx) / vw.max(1.0)) * 2.0 - 1.0;
            let v = 1.0 - ((py as f32 - vy) / vh.max(1.0)) * 2.0;
            let aspect = vw / vh.max(1.0);
            // Camera looking slightly down toward origin (0, 0.9, 0)
            let raw_dx = u * aspect * 0.58;
            let raw_dy = v * 0.58 - 0.24;
            let raw_dz = -1.0f32;
            let rlen = (raw_dx * raw_dx + raw_dy * raw_dy + raw_dz * raw_dz).sqrt();
            let dir = [raw_dx / rlen, raw_dy / rlen, raw_dz / rlen];

            // Atmospheric studio sky gradient
            let sky_t = ((dir[1] + 0.15) * 1.4).clamp(0.0, 1.0);
            let mut rgb = [
                18.0 + (1.0 - sky_t) * 20.0 + sky_t * 24.0,
                24.0 + (1.0 - sky_t) * 28.0 + sky_t * 42.0,
                36.0 + (1.0 - sky_t) * 44.0 + sky_t * 72.0,
            ];
            // Subtle warm sun halo in upper-right sky
            let sun_dot =
                (dir[0] * light_dir[0] + dir[1] * light_dir[1] + dir[2] * light_dir[2]).max(0.0);
            let sun_glow = sun_dot.powf(18.0) * 95.0;
            rgb[0] += sun_glow * 1.05;
            rgb[1] += sun_glow * 0.95;
            rgb[2] += sun_glow * 0.78;

            // Ground plane intersection (y = 0)
            let mut hit_t = f32::INFINITY;
            if dir[1] < -0.002 {
                let t = -cam[1] / dir[1];
                if t > 0.0 && t < 50.0 {
                    hit_t = t;
                    let gx = cam[0] + dir[0] * t;
                    let gz = cam[2] + dir[2] * t;
                    let fade = (-t * 0.055).exp().clamp(0.0, 1.0);
                    // Anti-aliased world grid
                    let fx = (gx - gx.round()).abs();
                    let fz = (gz - gz.round()).abs();
                    let major_x = (gx * 0.25 - (gx * 0.25).round()).abs();
                    let major_z = (gz * 0.25 - (gz * 0.25).round()).abs();
                    let line_w = (0.018 + t * 0.0022).min(0.08);
                    let minor = if fx < line_w || fz < line_w { 1.0 } else { 0.0 };
                    let major = if major_x < line_w * 0.45 || major_z < line_w * 0.45 {
                        1.0
                    } else {
                        0.0
                    };

                    // Soft ambient occlusion shadow under sphere
                    let sd = (gx * gx + gz * gz).sqrt();
                    let shadow =
                        (1.0 - (1.0 - (sd / 1.55).min(1.0)).powf(1.8) * 0.65).clamp(0.25, 1.0);

                    let mut floor = [25.0 * shadow, 30.0 * shadow, 40.0 * shadow];
                    floor[0] += minor * 18.0 + major * 20.0;
                    floor[1] += minor * 23.0 + major * 26.0;
                    floor[2] += minor * 32.0 + major * 36.0;

                    // Crisp X (red) and Z (blue) world axes with perspective-scaled thickness
                    let axis_w = (0.012 + t * 0.0024).min(0.055);
                    if gz.abs() < axis_w && gx.abs() < 14.0 {
                        floor = [214.0, 74.0, 82.0];
                    } else if gx.abs() < axis_w && gz.abs() < 14.0 {
                        floor = [72.0, 146.0, 232.0];
                    }
                    for c in 0..3 {
                        rgb[c] = rgb[c] * (1.0 - fade) + floor[c] * fade;
                    }
                }
            }

            // PBR Metallic-Anodized Hero Sphere (center at origin)
            let oc = [
                cam[0] - sphere_c[0],
                cam[1] - sphere_c[1],
                cam[2] - sphere_c[2],
            ];
            let b = oc[0] * dir[0] + oc[1] * dir[1] + oc[2] * dir[2];
            let c_term = oc[0] * oc[0] + oc[1] * oc[1] + oc[2] * oc[2] - sphere_r * sphere_r;
            let disc = b * b - c_term;
            if disc > 0.0 {
                let t = -b - disc.sqrt();
                if t > 0.0 && t < hit_t {
                    hit_t = t;
                    let hp = [
                        cam[0] + dir[0] * t,
                        cam[1] + dir[1] * t,
                        cam[2] + dir[2] * t,
                    ];
                    let n = [
                        (hp[0] - sphere_c[0]) / sphere_r,
                        (hp[1] - sphere_c[1]) / sphere_r,
                        (hp[2] - sphere_c[2]) / sphere_r,
                    ];
                    let ndl =
                        (n[0] * light_dir[0] + n[1] * light_dir[1] + n[2] * light_dir[2]).max(0.0);
                    let view = [-dir[0], -dir[1], -dir[2]];
                    let hvec = [
                        light_dir[0] + view[0],
                        light_dir[1] + view[1],
                        light_dir[2] + view[2],
                    ];
                    let hlen = (hvec[0] * hvec[0] + hvec[1] * hvec[1] + hvec[2] * hvec[2])
                        .sqrt()
                        .max(1e-4);
                    let ndh = ((n[0] * hvec[0] + n[1] * hvec[1] + n[2] * hvec[2]) / hlen).max(0.0);
                    let spec = ndh.powf(48.0) * 185.0;
                    let fresnel = (1.0
                        - (n[0] * view[0] + n[1] * view[1] + n[2] * view[2]).max(0.0))
                    .powf(3.0);
                    // Subtle latitude/longitude tech seam bands on the metallic sphere
                    let band = if (n[1] * 6.0).sin().abs() < 0.06 {
                        1.15
                    } else {
                        1.0
                    };
                    let bounce = (-n[1]).max(0.0) * 24.0;
                    rgb = [
                        (28.0 + ndl * 96.0 + fresnel * 62.0 + spec + bounce * 0.4) * band,
                        (44.0 + ndl * 136.0 + fresnel * 96.0 + spec + bounce * 0.6) * band,
                        (68.0 + ndl * 188.0 + fresnel * 145.0 + spec + bounce) * band,
                    ];
                }
            }

            // Secondary lit pedestal box to the left-back for scene depth
            let bx0 = -2.6f32;
            let bx1 = -1.3f32;
            let by0 = 0.0f32;
            let by1 = 1.65f32;
            let bz0 = -2.2f32;
            let bz1 = -0.9f32;
            let mut tmin = 0.0f32;
            let mut tmax = hit_t;
            let mut hit_axis = 0usize;
            let mut hit_sign = 1.0f32;
            let bounds = [(bx0, bx1), (by0, by1), (bz0, bz1)];
            let mut box_hit = true;
            for ax in 0..3 {
                if dir[ax].abs() < 1e-5 {
                    if cam[ax] < bounds[ax].0 || cam[ax] > bounds[ax].1 {
                        box_hit = false;
                        break;
                    }
                } else {
                    let inv = 1.0 / dir[ax];
                    let mut t0 = (bounds[ax].0 - cam[ax]) * inv;
                    let mut t1 = (bounds[ax].1 - cam[ax]) * inv;
                    let mut sgn = -1.0f32;
                    if t0 > t1 {
                        std::mem::swap(&mut t0, &mut t1);
                        sgn = 1.0;
                    }
                    if t0 > tmin {
                        tmin = t0;
                        hit_axis = ax;
                        hit_sign = sgn;
                    }
                    tmax = tmax.min(t1);
                    if tmin >= tmax {
                        box_hit = false;
                        break;
                    }
                }
            }
            if box_hit && tmin > 0.0 && tmin < hit_t {
                let mut n = [0.0f32; 3];
                n[hit_axis] = hit_sign;
                let ndl =
                    (n[0] * light_dir[0] + n[1] * light_dir[1] + n[2] * light_dir[2]).max(0.0);
                rgb = [38.0 + ndl * 78.0, 44.0 + ndl * 88.0, 58.0 + ndl * 104.0];
            }

            // Crisp 2D-projected RGB 3D Transform Gizmo overlaid on origin!
            let gx_c = vx + vw * 0.5;
            let gy_c = vy + vh * 0.53;
            let dx_g = px as f32 - gx_c;
            let dy_g = py as f32 - gy_c;
            // Y-axis (green up)
            if dx_g.abs() < 2.2 && dy_g < 0.0 && dy_g > -76.0 {
                rgb = [68.0, 224.0, 128.0];
            }
            // X-axis (red right-down)
            if (dy_g - dx_g * 0.22).abs() < 2.2 && dx_g > 0.0 && dx_g < 74.0 {
                rgb = [238.0, 78.0, 86.0];
            }
            // Z-axis (blue left-down)
            if (dy_g + dx_g * 0.35).abs() < 2.2 && dx_g < 0.0 && dx_g > -62.0 {
                rgb = [82.0, 158.0, 246.0];
            }
            // Center gizmo handle
            if dx_g * dx_g + dy_g * dy_g < 36.0 {
                rgb = [242.0, 206.0, 88.0];
            }

            out[i] = rgb[0].clamp(0.0, 255.0) as u8;
            out[i + 1] = rgb[1].clamp(0.0, 255.0) as u8;
            out[i + 2] = rgb[2].clamp(0.0, 255.0) as u8;
            out[i + 3] = 255;
        }
    }
    out
}

/// Render a high-detail 512x512 sculpted 3D AAA weapon turntable (`Starfall Halberd`)
/// with twin beveled crescent blades, glowing cyan-violet astral core, gold collars,
/// volumetric studio lighting, and concentric arcane pedestal rings (`M8.5`).
fn synthesize_weapon_3d_preview_rgba(w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let nx = (x as f32 / w as f32) * 2.0 - 1.0;
            let ny = (y as f32 / h as f32) * 2.0 - 1.0;

            // Rich volumetric deep-indigo studio backdrop + arcane vignette
            let rad = (nx * nx + (ny + 0.08) * (ny + 0.08)).sqrt();
            let halo = (1.0 - (rad * 1.15).min(1.0)).powf(2.0);
            let mut r = 14.0 + halo * 52.0;
            let mut g = 12.0 + halo * 38.0;
            let mut b = 28.0 + halo * 94.0;

            // Concentric perspective arcane turntable floor rings (bottom ellipse)
            let fy = (ny - 0.56) * 3.8;
            let fr = (nx * nx + fy * fy).sqrt();
            if ny > 0.34 {
                let floor_glow = (1.0 - (fr * 1.1).min(1.0)).powf(2.2);
                r += floor_glow * 36.0;
                g += floor_glow * 28.0;
                b += floor_glow * 64.0;
                let ring1 = (1.0 - ((fr - 0.62).abs() / 0.032).min(1.0)).powf(2.0);
                let ring2 = (1.0 - ((fr - 0.42).abs() / 0.024).min(1.0)).powf(2.0);
                r += ring1 * 185.0 + ring2 * 90.0;
                g += ring1 * 140.0 + ring2 * 135.0;
                b += ring1 * 55.0 + ring2 * 210.0;
            }

            // Orthonormal 45-deg rotation: blade points heroically to upper-right, haft to lower-left
            let wx = (nx + ny) * std::f32::consts::FRAC_1_SQRT_2;
            let wy = (nx - ny) * std::f32::consts::FRAC_1_SQRT_2;

            // 1. Braided dark-steel polearm haft (`|wx| < 0.030`, `wy in -0.76..0.72`)
            if wx.abs() < 0.032 && (-0.76..0.72).contains(&wy) {
                let cyl = (1.0 - (wx / 0.032).powi(2)).max(0.0).sqrt();
                let wrap = 0.85 + 0.15 * ((wy * 44.0 + wx * 28.0).sin());
                // Gold ornamental collars
                let is_collar = (wy - 0.16).abs() < 0.035
                    || (wy + 0.32).abs() < 0.032
                    || (wy + 0.68).abs() < 0.04;
                if is_collar {
                    r = (145.0 + cyl * 105.0) * wrap;
                    g = (108.0 + cyl * 88.0) * wrap;
                    b = (38.0 + cyl * 34.0) * wrap;
                } else {
                    r = (36.0 + cyl * 54.0) * wrap;
                    g = (40.0 + cyl * 62.0) * wrap;
                    b = (58.0 + cyl * 84.0) * wrap;
                }
            }

            // 2. Sculpted Spear Tip (`wy in 0.28..0.82`)
            let tip_t = (wy - 0.28) / 0.54;
            if (0.0..=1.0).contains(&tip_t) {
                let half_w = (1.0 - tip_t).powf(1.25) * 0.085;
                if wx.abs() < half_w {
                    let bevel = 1.0 - (wx.abs() / half_w.max(1e-4));
                    let side_lit = if wx > 0.0 { 1.18 } else { 0.84 };
                    r = (132.0 + bevel * 96.0) * side_lit;
                    g = (154.0 + bevel * 98.0) * side_lit;
                    b = (196.0 + bevel * 62.0) * side_lit;
                    // Glowing cyan energy fuller down the center spine
                    if wx.abs() < half_w * 0.28 && tip_t < 0.72 {
                        r = 128.0;
                        g = 236.0;
                        b = 255.0;
                    }
                }
            }

            // 3. Swept Crescent Halberd Axe Blade (`wx > 0`, `wy in 0.14..0.56`)
            let bx = wx - 0.02;
            let by = wy - 0.36;
            let outer_r = ((bx + 0.18).powi(2) + (by * 1.15).powi(2)).sqrt();
            let inner_r = ((bx - 0.09).powi(2) + (by * 1.45).powi(2)).sqrt();
            if bx > 0.0 && outer_r < 0.44 && outer_r > 0.23 && inner_r > 0.12 && by.abs() < 0.25 {
                let edge_dist = (0.44 - outer_r).max(0.0);
                let edge_glow = (1.0 - (edge_dist / 0.045).min(1.0)).powf(1.8);
                let metallic = 0.65 + 0.35 * ((by * 7.0 + bx * 4.0).cos());
                r = 112.0 * metallic + edge_glow * 142.0;
                g = 126.0 * metallic + edge_glow * 132.0;
                b = 172.0 * metallic + edge_glow * 96.0;
            }

            // 4. Counter-hook Fin (`wx < 0`, `wy in 0.22..0.46`)
            let hx = -wx - 0.02;
            let hy = wy - 0.35;
            if hx > 0.0
                && hx < 0.16
                && (hy + hx * 0.55).abs() < (0.065 * (1.0 - hx / 0.18)).max(0.0)
            {
                r = 186.0;
                g = 144.0;
                b = 62.0;
            }

            // 5. Radiant Astral Core Crystal embedded at halberd junction (`wx=0, wy=0.33`)
            let cd = (wx * wx + (wy - 0.33).powi(2)).sqrt();
            let crystal_glow = (1.0 - (cd / 0.24).min(1.0)).powf(2.6);
            r += crystal_glow * 108.0;
            g += crystal_glow * 156.0;
            b += crystal_glow * 245.0;
            if cd < 0.046 {
                let core = 1.0 - cd / 0.046;
                r = 165.0 + core * 90.0;
                g = 228.0 + core * 27.0;
                b = 255.0;
            }

            // Subtle floating starlight motes
            let hash = ((x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263)) >> 19) & 1023;
            if hash == 7 && rad < 0.85 {
                r = 248.0;
                g = 228.0;
                b = 175.0;
            }

            let i = ((y * w + x) * 4) as usize;
            out[i] = r.clamp(0.0, 255.0) as u8;
            out[i + 1] = g.clamp(0.0, 255.0) as u8;
            out[i + 2] = b.clamp(0.0, 255.0) as u8;
            out[i + 3] = 255;
        }
    }
    out
}

#[test]
fn m83_studio_editor_aul_driven_interactive_and_gpu() {
    let mut app = App::new()
        .load_aul(include_str!("../examples/aul/studio_editor.aul"))
        .state("editor.menu", "")
        .state("editor.play_label", "Play")
        .state("editor.playing", false)
        .state("editor.gizmo", "Translate")
        .state("editor.show_grid", true)
        .state("editor.wireframe", false)
        .state("editor.mode_badge", "EDIT")
        .state("editor.left_tab", "Hierarchy")
        .state("editor.center_tab", "Scene 3D")
        .state("editor.bottom_tab", "Console")
        .state("editor.right_tab", "Inspector")
        .state("editor.filter", "")
        .state("editor.selected_entity", "MainCamera")
        .state("editor.selected_log", "")
        .state("editor.selected_prop", "")
        .state("editor.exposure", 1.2)
        .state("editor.sky_tint", "#4286d6")
        .state("system.fps", "60 FPS")
        .state("system.dpi", "150%")
        .state(
            "editor.hierarchy",
            vec![
                "0:dir:WorldRoot".to_string(),
                "1:cam:MainCamera".to_string(),
                "1:light:SunDirectional".to_string(),
                "1:light:SkyIBLProbe".to_string(),
                "1:dir:Environment".to_string(),
                "2:item:MetallicSphere".to_string(),
                "2:item:ObsidianMonolith".to_string(),
                "2:item:WorldGridFloor".to_string(),
                "2:item:VolumetricFog".to_string(),
                "1:dir:Gameplay".to_string(),
                "2:item:PlayerSpawn".to_string(),
                "2:item:AudioListener".to_string(),
            ],
        )
        .state(
            "editor.console_rows",
            vec![
                "INFO|Render|wgpu 24 hardware pipeline ready (MSAA + PBR)".to_string(),
                "INFO|AUL|Compiled studio_editor.aul (44 lines, 0 warnings)".to_string(),
                "OK|Viewport|Transparent ViewportHole aligned to 3D swapchain".to_string(),
            ],
        )
        .state(
            "editor.inspector_rows",
            vec![
                "Entity|MainCamera|str".to_string(),
                "Pos X|0.00|float".to_string(),
                "Pos Y|2.30|float".to_string(),
                "Pos Z|5.80|float".to_string(),
                "FOV|60.0 deg|float".to_string(),
                "HDR Bloom|true|bool".to_string(),
                "Sky Tint|#4286d6|color".to_string(),
            ],
        )
        .state(
            "editor.status_bar",
            "Ready · AUL Studio Editor · Transparent ViewportHole over 3D scene",
        )
        .command("toggle_play", |ctx| {
            let playing = !ctx.get_bool("editor.playing").unwrap_or(false);
            ctx.set("editor.playing", playing);
            ctx.set("editor.play_label", if playing { "Stop" } else { "Play" });
            ctx.set(
                "editor.mode_badge",
                if playing { "PLAYING" } else { "EDIT" },
            );
        })
        .command("step_frame", |ctx| {
            ctx.set(
                "editor.status_bar",
                "Stepped 1 fixed simulation tick (16.67 ms)",
            );
        })
        .command("build_scene", |ctx| {
            ctx.set(
                "editor.status_bar",
                "Build succeeded · 0 errors, 0 warnings",
            );
        })
        .command("apply_lighting", |ctx| {
            let exp = ctx.get_f64("editor.exposure").unwrap_or(1.2);
            ctx.set("editor.status_bar", format!("Applied exposure={exp:.1}"));
        })
        .into_headless()
        .unwrap();

    let dl = app.frame(1200.0, 740.0).unwrap();
    // Must emit a real ViewportHole command from AUL `viewport_hole=true`!
    let vp_rect = app.layout_rect("scene_viewport").unwrap();
    assert!(dl.commands.iter().any(
        |c| matches!(c, axiom_ui::DisplayCmd::ViewportHole { id, .. } if id == "scene_viewport")
    ));

    // Interactive clicks prove real functionality
    app.click_id("btn_play").unwrap();
    assert_eq!(app.state_str("editor.mode_badge"), Some("PLAYING"));
    app.click_id("tog_wire").unwrap();
    assert_eq!(app.state_bool("editor.wireframe"), Some(true));
    app.click_id("btn_apply").unwrap();
    assert!(app
        .state_str("editor.status_bar")
        .unwrap()
        .contains("exposure=1.2"));

    // Render Studio UI transparently (LoadOp::Load) over the real 3D PBR backdrop!
    let dpi = 1.5f32;
    let phys_w = (1200.0 * dpi) as u32;
    let phys_h = (740.0 * dpi) as u32;
    let backdrop = synthesize_studio_3d_scene_rgba(
        phys_w,
        phys_h,
        [
            vp_rect.x * dpi,
            vp_rect.y * dpi,
            vp_rect.w * dpi,
            vp_rect.h * dpi,
        ],
    );
    let (img, stats) = app
        .render_gpu_over_backdrop(1200.0, 740.0, dpi, &backdrop)
        .expect("studio LoadOp::Load render");
    assert!(stats.draw_calls > 0 && stats.triangles > 80);
    // Verify the center of the ViewportHole actually displays the lit 3D sphere (not black)!
    let cx = ((vp_rect.x + vp_rect.w * 0.5) * dpi) as u32;
    let cy = ((vp_rect.y + vp_rect.h * 0.5) * dpi) as u32;
    let p = img.pixel(cx, cy);
    assert!(
        p[0] as u16 + p[1] as u16 + p[2] as u16 > 120,
        "ViewportHole center should show lit 3D scene, got {:?}",
        p
    );
    if std::env::var_os("AXIOM_UI_UPDATE_GOLDENS").is_some() {
        let dir = evidence_m8_dir();
        std::fs::create_dir_all(&dir).unwrap();
        img.save_png(&dir.join("m8_aul_studio_editor.png")).unwrap();
    }
}

#[test]
fn m83_file_explorer_aul_driven_100k_rows_and_gpu() {
    let mut files = Vec::with_capacity(100_000);
    files.push("Cargo.toml|TOML|2.4 KB|Today 10:12".to_string());
    files.push("main.aul|AUL|1.8 KB|Today 10:15".to_string());
    files.push("renderer.rs|Rust|48.6 KB|Today 09:42".to_string());
    for i in 3..100_000 {
        files.push(format!(
            "module_{i:05}.rs|Rust|{} KB|2026-12-17",
            (i % 64) + 1
        ));
    }
    let files_model = Rc::new(RefCell::new(files.clone()));
    let fm_rename = Rc::clone(&files_model);

    let mut app = App::new()
        .load_aul(include_str!("../examples/aul/file_explorer.aul"))
        .state("explorer.menu", "")
        .state("explorer.query", "")
        .state("explorer.filter", "All Files")
        .state("explorer.root_dir", "D:/Axiom_UI")
        .state("explorer.current_folder", "axiom-ui")
        .state("explorer.breadcrumb", "D:/Axiom_UI/crates/axiom-ui")
        .state("explorer.count_label", "100,000 items")
        .state("explorer.selected_file", "main.aul")
        .state("explorer.show_context", false)
        .state("explorer.show_rename", false)
        .state("explorer.context_action", "")
        .state("explorer.rename_draft", "main.aul")
        .state(
            "explorer.folders",
            vec![
                "0:dir:Axiom_UI".to_string(),
                "1:dir:crates".to_string(),
                "2:dir:axiom-ui".to_string(),
                "2:dir:axiom-ui-core".to_string(),
                "2:dir:axiom-ui-render".to_string(),
                "2:dir:axiom-ui-widgets".to_string(),
                "1:dir:docs".to_string(),
            ],
        )
        .state("explorer.files", files)
        .state(
            "explorer.status_bar",
            "100,000 virtualized rows · O(visible) GPU draw",
        )
        .command("nav_up", |ctx| {
            ctx.set("explorer.current_folder", "crates");
            ctx.set("explorer.breadcrumb", "D:/Axiom_UI/crates");
        })
        .command("new_folder", |ctx| {
            ctx.set("explorer.status_bar", "Created folder 'untitled'");
        })
        .command("select_folder", |ctx| {
            let folder = ctx
                .get_str("explorer.current_folder")
                .unwrap_or("axiom-ui")
                .to_string();
            let bc = match folder.as_str() {
                "Axiom_UI" => "D:/Axiom_UI".to_string(),
                "crates" | "docs" => format!("D:/Axiom_UI/{folder}"),
                other => format!("D:/Axiom_UI/crates/{other}"),
            };
            ctx.set("explorer.breadcrumb", bc);
        })
        .command("open_rename", |ctx| {
            let cur = ctx
                .get_str("explorer.selected_file")
                .unwrap_or("")
                .to_string();
            ctx.set("explorer.rename_draft", cur);
            ctx.set("explorer.show_rename", true);
        })
        .command("cancel_rename", |ctx| {
            ctx.set("explorer.show_rename", false);
        })
        .command("commit_rename", move |ctx| {
            let old = ctx
                .get_str("explorer.selected_file")
                .unwrap_or("")
                .to_string();
            let next = ctx
                .get_str("explorer.rename_draft")
                .unwrap_or("")
                .to_string();
            if !next.is_empty() {
                let mut rows = fm_rename.borrow_mut();
                if let Some(row) = rows.iter_mut().find(|r| r.starts_with(&format!("{old}|"))) {
                    *row = row.replacen(&old, &next, 1);
                }
                let updated = rows.clone();
                drop(rows);
                ctx.set("explorer.files", updated);
                ctx.set("explorer.selected_file", next.clone());
                ctx.set(
                    "explorer.status_bar",
                    format!("Renamed '{old}' -> '{next}'"),
                );
            }
            ctx.set("explorer.show_rename", false);
        })
        .into_headless()
        .unwrap();

    let dl = app.frame(1120.0, 680.0).unwrap();
    // 100,000 rows MUST still emit a tiny virtualized DisplayList (< 200 commands)!
    assert!(dl.commands.len() < 200);

    // Open Rename Dialog, append `_v2`, commit -> BOTH selected_file AND table row update!
    app.click_id("btn_rename").unwrap();
    assert_eq!(app.state_bool("explorer.show_rename"), Some(true));
    app.click_id("rename_input").unwrap();
    app.type_text("_v2").unwrap();
    app.click_id("btn_commit_rename").unwrap();
    assert_eq!(app.state_bool("explorer.show_rename"), Some(false));
    assert_eq!(app.state_str("explorer.selected_file"), Some("main.aul_v2"));
    assert!(files_model
        .borrow()
        .iter()
        .any(|r| r.starts_with("main.aul_v2|")));

    maybe_save_gpu(&mut app, 1120.0, 680.0, 1.5, "m8_aul_file_explorer.png");

    // M8.5 Perf Proof: sort 100,000 rows ONCE via header click, then measure 10 cached scroll frames!
    let tbl_r = app.layout_rect("file_table").unwrap();
    app.click(tbl_r.x + 40.0, tbl_r.y + 14.0).unwrap(); // triggers 1x sort & caches permutation
    let t0 = std::time::Instant::now();
    for _ in 0..10 {
        app.wheel(tbl_r.x + 80.0, tbl_r.y + 120.0, 0.0, -32.0)
            .unwrap();
        let dl_sorted = app.frame(1120.0, 680.0).unwrap();
        assert!(dl_sorted.commands.len() < 200);
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / 10.0;
    assert!(
        avg_ms < 50.0,
        "cached sorted 100k-row TableView scroll must stay fast (got {avg_ms:.2}ms/frame in debug)"
    );
}

#[test]
fn m83_responsive_dashboard_aul_driven_and_gpu() {
    let mut app = App::new()
        .load_aul(include_str!("../examples/aul/responsive_dashboard.aul"))
        .state("dash.live_stream", true)
        .state("dash.range", "Last 24h")
        .state("dash.filter", "")
        .state("dash.kpi_rps", "48,920 /s")
        .state("dash.kpi_p99", "11.4 ms")
        .state("dash.kpi_agents", "1,284")
        .state("dash.kpi_gpu", "68%")
        .state("dash.gpu_pct", 68.0)
        .state("dash.sla_pct", 94.0)
        .state("dash.ram_pct", 71.0)
        .state(
            "dash.rps_series",
            vec![
                31.2f32, 35.8, 34.0, 39.4, 42.1, 40.6, 44.8, 47.2, 45.9, 49.6, 51.0, 48.9,
            ],
        )
        .state(
            "dash.service_rows",
            vec![
                "gateway-edge|ap-east|6.2 ms|0.01%|Healthy".to_string(),
                "telemetry-ingest|us-west|9.8 ms|0.02%|Healthy".to_string(),
                "ai-planner-gpu|eu-central|14.1 ms|0.00%|Healthy".to_string(),
                "checkpoint-store|ap-east|4.9 ms|0.00%|Healthy".to_string(),
                "shader-pipeline|us-east|7.4 ms|0.01%|Healthy".to_string(),
                "asset-streaming|eu-west|11.2 ms|0.03%|Warn".to_string(),
            ],
        )
        .state("dash.selected_service", "gateway-edge")
        .state(
            "dash.status_line",
            "5 Healthy · 1 Warn · AUL-driven Chart (k/s + SLA limit) & seamless Donut gauges",
        )
        .state("system.fps", "60 FPS")
        .command("nav_overview", |ctx| {
            ctx.set("dash.status_line", "View: Overview")
        })
        .command("nav_clusters", |ctx| {
            ctx.set("dash.status_line", "View: Compute Nodes")
        })
        .command("nav_alerts", |ctx| {
            ctx.set("dash.status_line", "View: Alert Rules")
        })
        .command("export_csv", |ctx| {
            ctx.set("dash.status_line", "Exported telemetry snapshot")
        })
        .command("refresh_metrics", |ctx| {
            ctx.set("dash.kpi_rps", "52,410 /s");
            ctx.set("dash.gpu_pct", 74.0);
            ctx.set("dash.kpi_gpu", "74%");
            ctx.set(
                "dash.rps_series",
                vec![
                    31.2f32, 35.8, 34.0, 39.4, 42.1, 40.6, 44.8, 47.2, 45.9, 49.6, 51.0, 52.4,
                ],
            );
        })
        .into_headless()
        .unwrap();

    // Verify layout cleanly adapts across narrow (768) and desktop (1200) widths with zero overflow!
    for w in [768.0f32, 1200.0] {
        app.frame(w, 660.0).unwrap();
        let chart_r = app.layout_rect("rps_chart").unwrap();
        let tbl_r = app.layout_rect("svc_table").unwrap();
        assert!(chart_r.w > 120.0 && chart_r.right() <= w + 1.0);
        assert!(tbl_r.right() <= w + 1.0);
    }

    app.click_id("btn_refresh").unwrap();
    assert_eq!(app.state_str("dash.kpi_rps"), Some("52,410 /s"));
    assert_eq!(app.state_f64("dash.gpu_pct"), Some(74.0));

    maybe_save_gpu(
        &mut app,
        1200.0,
        660.0,
        1.5,
        "m8_aul_responsive_dashboard.png",
    );
}

#[test]
fn m83_aaa_game_ui_aul_driven_mask_shader_polygon_radial_and_gpu() {
    let preview_rgba = synthesize_weapon_3d_preview_rgba(512, 512);
    let mut app = App::new()
        .load_aul(include_str!("../examples/aul/aaa_game_ui.aul"))
        .register_material("astral_perk", ASTRAL_PERK_WGSL)
        .external_surface_rgba(1, 512, 512, preview_rgba)
        .state("game.character_subtitle", "Lv. 64 Astral Vanguard · Citadel Sector")
        .state("game.category", "Weapons")
        .state("game.gold_text", "24,850 G")
        .state(
            "game.weapon_names",
            vec![
                "Starfall Halberd +9".to_string(),
                "Voidweaver Railblade".to_string(),
                "Solaris Twinfang".to_string(),
                "Aether Prism Staff".to_string(),
                "Chronoegis Buckler".to_string(),
            ],
        )
        .state("game.selected_weapon", "Starfall Halberd +9")
        .state("game.holo_perk", "ASTRAL PERK: +32% Crit & Shield Break")
        .state("game.stat_atk", 88.0)
        .state("game.stat_arc", 74.0)
        .state("game.stat_mob", 62.0)
        .state("game.tier_label", "MYTHIC TIER V")
        .state("game.equipped_summary", "Equipped: Starfall Halberd +9")
        .state("game.last_action", "Ready for combat")
        .state("game.status_line", "Arcane Theme · WGSL astral_perk · 512px Weapon Turntable · Hub Radial Wheel · Slanted Polygon Hit")
        .command("equip_selected", |ctx| {
            let w = ctx.get_str("game.selected_weapon").unwrap_or("").to_string();
            ctx.set("game.equipped_summary", format!("Equipped: {w}"));
            ctx.set("game.last_action", format!("Equipped {w}!"));
        })
        .command("upgrade_selected", |ctx| {
            let atk = (ctx.get_f64("game.stat_atk").unwrap_or(88.0) + 4.0).min(100.0);
            ctx.set("game.stat_atk", atk);
            ctx.set("game.last_action", format!("Forged weapon! ATK={atk:.0}"));
        })
        .command("cast_nova", |ctx| {
            ctx.set("game.last_action", "Bound skill: Astral Nova");
        })
        .command("cast_dash", |ctx| ctx.set("game.last_action", "Bound skill: Phase Dash"))
        .command("cast_aegis", |ctx| ctx.set("game.last_action", "Bound skill: Star Aegis"))
        .command("cast_lance", |ctx| ctx.set("game.last_action", "Bound skill: Solar Lance"))
        .command("cast_pulse", |ctx| ctx.set("game.last_action", "Bound skill: Gravity Pulse"))
        .command("cast_rift", |ctx| ctx.set("game.last_action", "Bound skill: Astral Rift"))
        .into_headless()
        .unwrap();

    app.frame(1200.0, 720.0).unwrap();

    // Verify slanted hit_polygon on `#equip_btn`: top-left corner cutout MISSES, center HITS!
    let er = app.layout_rect("equip_btn").unwrap();
    app.click(er.x + 2.0, er.y + 4.0).unwrap();
    assert_eq!(app.state_str("game.last_action"), Some("Ready for combat"));
    app.click(er.x + er.w * 0.5, er.y + er.h * 0.5).unwrap();
    assert_eq!(
        app.state_str("game.last_action"),
        Some("Equipped Starfall Halberd +9!")
    );

    // Click Forging button & radial skill wheel button
    app.click_id("upgrade_btn").unwrap();
    assert_eq!(app.state_f64("game.stat_atk"), Some(92.0));
    app.click_id("sk_nova").unwrap();
    assert_eq!(
        app.state_str("game.last_action"),
        Some("Bound skill: Astral Nova")
    );

    maybe_save_gpu(&mut app, 1200.0, 720.0, 1.5, "m8_aul_aaa_game_ui.png");
}
