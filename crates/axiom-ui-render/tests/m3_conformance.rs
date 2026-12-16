//! M3 Conformance Suite: HIT-01, LAY-01, REND-01..REND-07
//!
//! Runs BOTH the mathematical CPU Reference Renderer AND the native `wgpu 24` GPU Renderer
//! on real hardware (or fallback adapter), cross-checking every pixel oracle and saving
//! native GPU screenshots to `docs/evidence/m3/`.

use axiom_ui_core::{
    compute_layout, hit_test, parse_and_validate_display_json, parse_skins_json, Affine2D,
    AlignItems, Anchor, BlendMode, Color, ColorProfile, DisplayCmd, DisplayList, GradientStop,
    HitNode, JustifyContent, LayoutNode, LayoutRegistry, Length, LinearGradient, PaintFill, Rect,
    ResourceHandle, Shape, SkinnedControlPair, StrokeStyle, TextAlign,
};
use axiom_ui_render::{
    AxiomWgpuRenderer, CpuImage, CpuReferenceRenderer, FontSystem, HeadlessGpuContext,
};
use std::path::PathBuf;

fn evidence_m3_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/evidence/m3")
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/axiom-ui/fixtures")
}

fn expect_rgba_tol(actual: [u8; 4], expected: [u8; 4], tol: i32, label: &str) {
    for i in 0..4 {
        let diff = (actual[i] as i32 - expected[i] as i32).abs();
        assert!(
            diff <= tol,
            "{label}: channel {i} actual={actual:?} expected={expected:?} (diff={diff} > tol={tol})"
        );
    }
}

fn fixture_group_alpha(profile: ColorProfile) -> DisplayList {
    let mut dl = DisplayList::new(96.0, 72.0, profile);
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, 96.0, 72.0),
        fill: Some(PaintFill::Solid(Color::WHITE)),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    dl.push(DisplayCmd::Layer {
        bounds: None,
        opacity: 0.5,
        blend: BlendMode::SourceOver,
        mask: None,
        filters: vec![],
        children: vec![
            DisplayCmd::DrawGeometry {
                shape: Shape::rect(8.0, 8.0, 48.0, 48.0),
                fill: Some(PaintFill::Solid(Color::rgb(255, 0, 0))),
                stroke: None,
                shadow: None,
                antialias: false,
            },
            DisplayCmd::DrawGeometry {
                shape: Shape::rect(32.0, 16.0, 48.0, 48.0),
                fill: Some(PaintFill::Solid(Color::rgb(255, 0, 0))),
                stroke: None,
                shadow: None,
                antialias: false,
            },
        ],
    });
    dl
}

fn fixture_nested_clip(profile: ColorProfile) -> DisplayList {
    let mut dl = DisplayList::new(96.0, 72.0, profile);
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, 96.0, 72.0),
        fill: Some(PaintFill::Solid(Color::WHITE)),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    dl.push(DisplayCmd::Clip {
        shape: Shape::rect(10.0, 10.0, 50.0, 50.0),
        rule: Default::default(),
        children: vec![DisplayCmd::Group {
            matrix: Affine2D::translate(20.0, 20.0),
            children: vec![DisplayCmd::Clip {
                shape: Shape::rect(0.0, 0.0, 30.0, 30.0),
                rule: Default::default(),
                children: vec![DisplayCmd::DrawGeometry {
                    shape: Shape::rect(-20.0, -20.0, 80.0, 80.0),
                    fill: Some(PaintFill::Solid(Color::rgb(0, 128, 255))),
                    stroke: None,
                    shadow: None,
                    antialias: false,
                }],
            }],
        }],
    });
    dl
}

fn fixture_mask(profile: ColorProfile) -> DisplayList {
    let mut dl = DisplayList::new(96.0, 72.0, profile);
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, 96.0, 72.0),
        fill: Some(PaintFill::Solid(Color::parse("#172536").unwrap())),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    dl.push(DisplayCmd::Layer {
        bounds: None,
        opacity: 1.0,
        blend: BlendMode::SourceOver,
        mask: Some(Shape::circle(48.0, 36.0, 26.0)),
        filters: vec![],
        children: vec![DisplayCmd::DrawGeometry {
            shape: Shape::rect(0.0, 0.0, 96.0, 72.0),
            fill: Some(PaintFill::Solid(Color::parse("#f3bb55").unwrap())),
            stroke: None,
            shadow: None,
            antialias: false,
        }],
    });
    dl
}

fn fixture_multiply(profile: ColorProfile) -> DisplayList {
    let mut dl = DisplayList::new(96.0, 72.0, profile);
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, 96.0, 72.0),
        fill: Some(PaintFill::Solid(Color::rgb(255, 128, 128))),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    dl.push(DisplayCmd::Layer {
        bounds: None,
        opacity: 1.0,
        blend: BlendMode::Multiply,
        mask: None,
        filters: vec![],
        children: vec![DisplayCmd::DrawGeometry {
            shape: Shape::rect(20.0, 12.0, 56.0, 48.0),
            fill: Some(PaintFill::Solid(Color::rgb(128, 255, 255))),
            stroke: None,
            shadow: None,
            antialias: false,
        }],
    });
    dl
}

fn fixture_gradient(profile: ColorProfile) -> DisplayList {
    let mut dl = DisplayList::new(96.0, 72.0, profile);
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, 96.0, 72.0),
        fill: Some(PaintFill::LinearGradient {
            rect: Rect::new(0.0, 0.0, 96.0, 72.0),
            gradient: LinearGradient {
                angle_deg: 45.0,
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: Color::parse("#152339").unwrap(),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Color::parse("#d6bd72").unwrap(),
                    },
                ],
            },
        }),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    dl
}

#[test]
fn hit01_affine_inverse_singular_nested_clips_and_polygon_cutout() {
    // Matrix inverse round-trip across rotation & zoom
    let m = Affine2D::trs(100.0, 40.0, 1.7, 0.3).compose(Affine2D::trs(20.0, 30.0, 0.5, -0.2));
    let p = [8.0f32, 9.0f32];
    let back = m.inverse().unwrap().transform_point(m.transform_point(p));
    assert!((back[0] - 8.0).hypot(back[1] - 9.0) < 1e-4);

    // Singular matrix is never hittable
    let singular = HitNode::new("root").with_children(vec![HitNode::new("bad")
        .with_matrix(Affine2D::scale(0.0, 1.0))
        .with_shape(Shape::rect(0.0, 0.0, 100.0, 100.0))]);
    assert_eq!(hit_test(&singular, [5.0, 5.0]), None);

    // Topmost nonrectangular triangle falls through cutout to lower sibling
    let cutout = HitNode::new("root").with_children(vec![
        HitNode::new("base").with_shape(Shape::rect(0.0, 0.0, 100.0, 100.0)),
        HitNode::new("top").with_shape(Shape::polygon(vec![
            [0.0, 0.0],
            [100.0, 0.0],
            [0.0, 100.0],
        ])),
    ]);
    assert_eq!(hit_test(&cutout, [10.0, 10.0]).as_deref(), Some("top"));
    assert_eq!(hit_test(&cutout, [90.0, 90.0]).as_deref(), Some("base"));

    // Nested clip rejects otherwise hittable object
    let clipped = HitNode::new("root")
        .with_clip(Shape::rect(0.0, 0.0, 40.0, 40.0))
        .with_children(vec![HitNode::new("x")
            .with_matrix(Affine2D::translate(20.0, 20.0))
            .with_shape(Shape::rect(0.0, 0.0, 60.0, 60.0))]);
    assert_eq!(hit_test(&clipped, [30.0, 30.0]).as_deref(), Some("x"));
    assert_eq!(hit_test(&clipped, [50.0, 50.0]), None);

    // Transformed hit uses inverse world coordinates
    let xf = Affine2D::trs(90.0, 40.0, 2.0, 0.4);
    let xformed = HitNode::new("root").with_matrix(xf).with_children(vec![
        HitNode::new("x").with_shape(Shape::rect(0.0, 0.0, 20.0, 20.0))
    ]);
    assert_eq!(
        hit_test(&xformed, xf.transform_point([10.0, 10.0])).as_deref(),
        Some("x")
    );
}

#[test]
fn lay01_flex_grid_anchor_intrinsic_text_and_cycle_diagnostics() {
    let fonts = FontSystem::with_system_defaults();
    let reg = LayoutRegistry::new();

    // 1. Flex row with fixed + grow + percent + gap + min/max
    let mut left = LayoutNode::leaf("left", 200.0, 100.0);
    left.style.height = Length::Auto;
    let mut mid = LayoutNode::new("mid", "block");
    mid.style.flex_grow = 1.0;
    mid.style.min_width = 100.0;
    let mut right = LayoutNode::new("right", "block");
    right.style.width = Length::Percent(25.0);
    let mut row = LayoutNode::new("row", "flex_row");
    row.style.gap = 10.0;
    row.style.align = AlignItems::Stretch;
    row.style.justify = JustifyContent::Start;
    row.children = vec![left, mid, right];

    let out = compute_layout(&row, Rect::new(0.0, 0.0, 1000.0, 400.0), &reg, &fonts).unwrap();
    assert_eq!(out.rects["left"], Rect::new(0.0, 0.0, 200.0, 400.0));
    assert_eq!(out.rects["right"], Rect::new(750.0, 0.0, 250.0, 400.0));
    // mid = 1000 - 200 - 250 - 2*10 = 530
    assert_eq!(out.rects["mid"], Rect::new(210.0, 0.0, 530.0, 400.0));

    // 2. Grid with [2fr, 1fr] + gap=12
    let mut grid = LayoutNode::new("grid", "grid");
    grid.style.grid_cols = vec![Length::Fr(2.0), Length::Fr(1.0)];
    grid.style.gap = 12.0;
    grid.children = vec![
        LayoutNode::leaf("g0", 50.0, 180.0),
        LayoutNode::leaf("g1", 50.0, 180.0),
    ];
    let gout = compute_layout(&grid, Rect::new(0.0, 0.0, 912.0, 300.0), &reg, &fonts).unwrap();
    assert!((gout.rects["g0"].w - 600.0).abs() < 0.5);
    assert!((gout.rects["g1"].w - 300.0).abs() < 0.5);
    assert!((gout.rects["g1"].x - 612.0).abs() < 0.5);

    // 3. Stack with bottom-right anchor
    let mut hint = LayoutNode::leaf("hint", 180.0, 24.0);
    hint.style.anchor = Some(Anchor::BottomRight);
    hint.style.offset_x = -12.0;
    hint.style.offset_y = -8.0;
    let mut stack = LayoutNode::new("stack", "stack");
    stack.children = vec![hint];
    let sout = compute_layout(&stack, Rect::new(0.0, 0.0, 800.0, 600.0), &reg, &fonts).unwrap();
    assert_eq!(sout.rects["hint"], Rect::new(608.0, 568.0, 180.0, 24.0));

    // 4. Intrinsic text measurement via real FontSystem
    let mut txt = LayoutNode::new("txt", "block");
    txt.text = Some(("Axiom UI Framework 測試".into(), "sans-serif".into(), 14.0));
    let mut col = LayoutNode::new("col", "flex_column");
    col.style.align = AlignItems::Start;
    col.children = vec![txt];
    let tout = compute_layout(&col, Rect::new(0.0, 0.0, 600.0, 200.0), &reg, &fonts).unwrap();
    assert!(tout.rects["txt"].w > 80.0 && tout.rects["txt"].h >= 16.0);

    // 5. Directed constraint cycle fails with explicit diagnostic
    let mut a = LayoutNode::leaf("a", 50.0, 50.0);
    a.style.constraint_deps.push("b".into());
    let mut b = LayoutNode::leaf("b", 50.0, 50.0);
    b.style.constraint_deps.push("a".into());
    let mut cyclic = LayoutNode::new("root", "flex_row");
    cyclic.children = vec![a, b];
    let err = compute_layout(&cyclic, Rect::new(0.0, 0.0, 200.0, 200.0), &reg, &fonts).unwrap_err();
    assert_eq!(err.diagnostics[0].code, "layout_cycle");
}

#[test]
fn rend01_display_list_validation_rejects_malformed_inputs() {
    // Opacity > 1
    let mut bad_op = DisplayList::new(100.0, 100.0, ColorProfile::SrgbCompatibility);
    bad_op.push(DisplayCmd::Layer {
        bounds: None,
        opacity: 2.0,
        blend: BlendMode::SourceOver,
        mask: None,
        filters: vec![],
        children: vec![],
    });
    assert!(bad_op.validate().is_err());

    // Nonfinite matrix
    let mut bad_mat = DisplayList::new(100.0, 100.0, ColorProfile::SrgbCompatibility);
    bad_mat.push(DisplayCmd::Group {
        matrix: Affine2D([f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]),
        children: vec![],
    });
    assert!(bad_mat.validate().is_err());

    // Negative clip rect
    let mut bad_clip = DisplayList::new(100.0, 100.0, ColorProfile::SrgbCompatibility);
    bad_clip.push(DisplayCmd::Clip {
        shape: Shape::rect(0.0, 0.0, -1.0, 10.0),
        rule: Default::default(),
        children: vec![],
    });
    assert!(bad_clip.validate().is_err());

    // Invalid resource handle (0, 0)
    let mut bad_img = DisplayList::new(100.0, 100.0, ColorProfile::SrgbCompatibility);
    bad_img.push(DisplayCmd::DrawImage {
        texture: ResourceHandle::new(0, 0),
        src_rect: Rect::new(0.0, 0.0, 10.0, 10.0),
        dst_rect: Rect::new(0.0, 0.0, 10.0, 10.0),
        tint: Color::WHITE,
        nine_slice: None,
    });
    assert!(bad_img.validate().is_err());

    // Unknown op in JSON display list (`{"op":"widget"}`)
    let bad_json = serde_json::json!({
        "schema_version": 1,
        "viewport_width": 96.0,
        "viewport_height": 72.0,
        "color_profile": "srgb_compatibility",
        "commands": [{"op": "widget"}]
    });
    assert!(parse_and_validate_display_json(&bad_json).is_err());
}

#[test]
fn rend02_to_rend06_cpu_reference_and_native_wgpu_gpu_fixtures() {
    let fonts = FontSystem::with_system_defaults();
    let cpu = CpuReferenceRenderer::new(&fonts);

    let gpu_ctx = HeadlessGpuContext::new().expect("wgpu adapter must be available");
    let mut gpu_srgb = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    let mut gpu_linear = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    );

    // --- REND-02: groupAlpha (sRGB compatibility + separate linear golden oracle) ---
    let ga_srgb = fixture_group_alpha(ColorProfile::SrgbCompatibility);
    let cpu_ga = cpu.render(&ga_srgb).unwrap();
    let (gpu_ga, _) = gpu_srgb
        .render_offscreen_readback(&gpu_ctx, &ga_srgb, &fonts, 1.0, None)
        .unwrap();
    for (tag, img) in [
        ("CPU sRGB groupAlpha", &cpu_ga),
        ("GPU sRGB groupAlpha", &gpu_ga),
    ] {
        expect_rgba_tol(
            img.pixel(15, 15),
            [255, 127, 127, 255],
            1,
            &format!("{tag} single"),
        );
        expect_rgba_tol(
            img.pixel(40, 30),
            [255, 127, 127, 255],
            1,
            &format!("{tag} overlap"),
        );
        expect_rgba_tol(
            img.pixel(90, 65),
            [255, 255, 255, 255],
            1,
            &format!("{tag} bg"),
        );
    }

    let ga_lin = fixture_group_alpha(ColorProfile::LinearPremultiplied);
    let cpu_ga_lin = cpu.render(&ga_lin).unwrap();
    let (gpu_ga_lin, _) = gpu_linear
        .render_offscreen_readback(&gpu_ctx, &ga_lin, &fonts, 1.0, None)
        .unwrap();
    // Linear 0.5 red over white: linear [1.0, 0.5, 0.5] -> sRGB encode ~ [255, 188, 188]
    for (tag, img) in [
        ("CPU Linear groupAlpha", &cpu_ga_lin),
        ("GPU Linear groupAlpha", &gpu_ga_lin),
    ] {
        expect_rgba_tol(
            img.pixel(15, 15),
            [255, 188, 188, 255],
            1,
            &format!("{tag} single"),
        );
        expect_rgba_tol(
            img.pixel(40, 30),
            [255, 188, 188, 255],
            1,
            &format!("{tag} overlap"),
        );
        assert_eq!(
            img.pixel(15, 15),
            img.pixel(40, 30),
            "{tag} overlap == single"
        );
    }

    // --- REND-03: nestedClip + Group transform ---
    let nc = fixture_nested_clip(ColorProfile::SrgbCompatibility);
    let cpu_nc = cpu.render(&nc).unwrap();
    let (gpu_nc, _) = gpu_srgb
        .render_offscreen_readback(&gpu_ctx, &nc, &fonts, 1.0, None)
        .unwrap();
    for (tag, img) in [("CPU nestedClip", &cpu_nc), ("GPU nestedClip", &gpu_nc)] {
        expect_rgba_tol(
            img.pixel(25, 25),
            [0, 128, 255, 255],
            1,
            &format!("{tag} inside"),
        );
        expect_rgba_tol(
            img.pixel(15, 15),
            [255, 255, 255, 255],
            1,
            &format!("{tag} out1"),
        );
        expect_rgba_tol(
            img.pixel(55, 55),
            [255, 255, 255, 255],
            1,
            &format!("{tag} out2"),
        );
    }

    // --- REND-04: layer alpha mask ---
    let mk = fixture_mask(ColorProfile::SrgbCompatibility);
    let cpu_mk = cpu.render(&mk).unwrap();
    let (gpu_mk, _) = gpu_srgb
        .render_offscreen_readback(&gpu_ctx, &mk, &fonts, 1.0, None)
        .unwrap();
    for (tag, img) in [("CPU mask", &cpu_mk), ("GPU mask", &gpu_mk)] {
        expect_rgba_tol(
            img.pixel(48, 36),
            [243, 187, 85, 255],
            1,
            &format!("{tag} inside"),
        );
        expect_rgba_tol(
            img.pixel(5, 5),
            [23, 37, 54, 255],
            1,
            &format!("{tag} corner"),
        );
        expect_rgba_tol(
            img.pixel(48, 5),
            [23, 37, 54, 255],
            1,
            &format!("{tag} top"),
        );
    }

    // --- REND-05: multiply blend ---
    let mul = fixture_multiply(ColorProfile::SrgbCompatibility);
    let cpu_mul = cpu.render(&mul).unwrap();
    let (gpu_mul, _) = gpu_srgb
        .render_offscreen_readback(&gpu_ctx, &mul, &fonts, 1.0, None)
        .unwrap();
    for (tag, img) in [("CPU multiply", &cpu_mul), ("GPU multiply", &gpu_mul)] {
        expect_rgba_tol(
            img.pixel(48, 36),
            [128, 128, 128, 255],
            1,
            &format!("{tag} inside"),
        );
        expect_rgba_tol(
            img.pixel(5, 5),
            [255, 128, 128, 255],
            1,
            &format!("{tag} outside"),
        );
    }

    // --- REND-06: linear gradient ---
    let grad = fixture_gradient(ColorProfile::SrgbCompatibility);
    let cpu_grad = cpu.render(&grad).unwrap();
    let (gpu_grad, _) = gpu_srgb
        .render_offscreen_readback(&gpu_ctx, &grad, &fonts, 1.0, None)
        .unwrap();
    for (tag, img) in [("CPU gradient", &cpu_grad), ("GPU gradient", &gpu_grad)] {
        let a = img.pixel(1, 1);
        let mid = img.pixel(48, 36);
        let b = img.pixel(94, 70);
        assert!(a[0] < 30 && b[0] > 200, "{tag}: endpoints {a:?} .. {b:?}");
        assert!(
            mid[0] > a[0] && mid[0] < b[0],
            "{tag}: midpoint {mid:?} not monotonic"
        );
    }

    // Save composite PNG strip of all 5 native GPU fixtures + 5 native GPU skins to docs/evidence/m3/
    let strip = stitch_horizontal(
        &[&gpu_ga, &gpu_nc, &gpu_mk, &gpu_mul, &gpu_grad],
        8,
        Color::rgb(17, 22, 30),
    );
    strip
        .save_png(&evidence_m3_dir().join("m3_render_fixtures_gpu.png"))
        .unwrap();

    // Render all 5 declarative skins (Classic, Studio, Modern, Arcane, Graphic) natively on wgpu 24!
    let skins_src = std::fs::read_to_string(fixtures_dir().join("v05/skins.json")).unwrap();
    let skins = parse_skins_json(&skins_src).unwrap();
    let mut skin_imgs = Vec::new();
    for name in ["Classic", "Studio", "Modern", "Arcane", "Graphic"] {
        let mut pair = SkinnedControlPair::new(skins.clone(), name).unwrap();
        // Set varied realistic interaction state before capture
        pair.activate();
        let dl = pair.display_list(ColorProfile::SrgbCompatibility).unwrap();
        let (img, stats) = gpu_srgb
            .render_offscreen_readback(&gpu_ctx, &dl, &fonts, 2.0, Some(Color::rgb(17, 22, 30)))
            .unwrap();
        assert!(stats.draw_calls > 0 && stats.triangles > 0);
        skin_imgs.push(img);
    }
    let refs: Vec<&CpuImage> = skin_imgs.iter().collect();
    let gallery = stitch_grid(&refs, 3, 16, Color::rgb(17, 22, 30));
    gallery
        .save_png(&evidence_m3_dir().join("m3_five_skins_gpu.png"))
        .unwrap();
}

#[test]
fn rend07_native_text_cjk_bidi_graphemes_and_dpi_scaling() {
    let fonts = FontSystem::with_system_defaults();
    let gpu_ctx = HeadlessGpuContext::new().expect("wgpu adapter");
    let mut gpu = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8Unorm,
    );

    // Grapheme clusters: combining accent + ZWJ family emoji + CJK = 3 graphemes (not 10 codepoints!)
    let cluster_sample = "e\u{0301}\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}中";
    assert_eq!(FontSystem::grapheme_count(cluster_sample), 3);
    assert_eq!(FontSystem::grapheme_boundaries(cluster_sample).len(), 4);

    // Bidi RTL reordering reverses Hebrew run while keeping surrounding LTR intact
    let bidi = FontSystem::reorder_bidi_visual("UI שלום OK");
    assert_eq!(bidi, "UI םולש OK");

    // Render Latin + CJK + Japanese + Monospace + basic Button/Slider/Input at 100%, 150%, 200% DPI
    let build_slice = || {
        let mut dl = DisplayList::new(480.0, 180.0, ColorProfile::SrgbCompatibility);
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rect(0.0, 0.0, 480.0, 180.0),
            fill: Some(PaintFill::Solid(Color::parse("#23252a").unwrap())),
            stroke: None,
            shadow: None,
            antialias: false,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: "Axiom UI 原生字體渲染 · 日本語テスト".into(),
            x: 16.0,
            y: 26.0,
            size: 15.0,
            weight: 600,
            color: Color::parse("#e8eaef").unwrap(),
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "monospace".into(),
            text: "rev=42  gpu=wgpu24  dpi=100%..200%  patch=atomic".into(),
            x: 16.0,
            y: 54.0,
            size: 12.0,
            weight: 400,
            color: Color::parse("#8ea8c9").unwrap(),
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        // Button
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(16.0, 76.0, 124.0, 30.0, 3.0),
            fill: Some(PaintFill::Solid(Color::parse("#3769a8").unwrap())),
            stroke: Some(StrokeStyle {
                color: Color::parse("#68a3eb").unwrap(),
                width: 1.0,
            }),
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: "套用設定 Apply".into(),
            x: 78.0,
            y: 91.0,
            size: 13.0,
            weight: 600,
            color: Color::WHITE,
            align: TextAlign::Center,
            max_width: None,
            glyphs: vec![],
        });
        // Input box
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(152.0, 76.0, 312.0, 30.0, 2.0),
            fill: Some(PaintFill::Solid(Color::parse("#17191d").unwrap())),
            stroke: Some(StrokeStyle {
                color: Color::parse("#4c525d").unwrap(),
                width: 1.0,
            }),
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: "Search scene / 搜尋節點...".into(),
            x: 162.0,
            y: 91.0,
            size: 13.0,
            weight: 400,
            color: Color::parse("#cfd4dc").unwrap(),
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        // Slider
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(16.0, 134.0, 448.0, 6.0, 3.0),
            fill: Some(PaintFill::Solid(Color::parse("#17191d").unwrap())),
            stroke: None,
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(16.0, 134.0, 280.0, 6.0, 3.0),
            fill: Some(PaintFill::Solid(Color::parse("#5591cf").unwrap())),
            stroke: None,
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::circle(296.0, 137.0, 8.0),
            fill: Some(PaintFill::Solid(Color::parse("#e5eaf2").unwrap())),
            stroke: Some(StrokeStyle {
                color: Color::parse("#5591cf").unwrap(),
                width: 2.0,
            }),
            shadow: None,
            antialias: true,
        });
        dl
    };

    let dl = build_slice();
    let mut dpi_imgs = Vec::new();
    for dpi in [1.0f32, 1.5, 2.0] {
        let (img, _stats) = gpu
            .render_offscreen_readback(&gpu_ctx, &dl, &fonts, dpi, None)
            .unwrap();
        assert_eq!(img.width, (480.0 * dpi) as u32);
        assert_eq!(img.height, (180.0 * dpi) as u32);
        // Verify non-background bright text pixels actually rendered inside title band (Latin + CJK)
        let bright_text_px = count_bright_pixels(
            &img,
            (16.0 * dpi) as u32,
            (10.0 * dpi) as u32,
            (360.0 * dpi) as u32,
            (42.0 * dpi) as u32,
        );
        assert!(
            bright_text_px > 20,
            "DPI {dpi} should render crisp Latin+CJK glyphs (bright_px={bright_text_px})"
        );
        dpi_imgs.push(img);
    }

    dpi_imgs[2]
        .save_png(&evidence_m3_dir().join("m3_text_dpi200_cjk_gpu.png"))
        .unwrap();
}

fn count_bright_pixels(img: &CpuImage, x0: u32, y0: u32, x1: u32, y1: u32) -> usize {
    let mut cnt = 0;
    for y in y0..y1.min(img.height) {
        for x in x0..x1.min(img.width) {
            let p = img.pixel(x, y);
            if p[0] > 140 || p[1] > 140 || p[2] > 140 {
                cnt += 1;
            }
        }
    }
    cnt
}

fn stitch_horizontal(imgs: &[&CpuImage], gap: u32, bg: Color) -> CpuImage {
    let total_w: u32 = imgs.iter().map(|i| i.width).sum::<u32>() + gap * (imgs.len() as u32 + 1);
    let max_h: u32 = imgs.iter().map(|i| i.height).max().unwrap_or(1) + gap * 2;
    let mut out = CpuImage::new(total_w, max_h);
    fill_bg(&mut out, bg);
    let mut cx = gap;
    for img in imgs {
        blit(&mut out, img, cx, gap);
        cx += img.width + gap;
    }
    out
}

fn stitch_grid(imgs: &[&CpuImage], cols: usize, gap: u32, bg: Color) -> CpuImage {
    let cell_w = imgs.iter().map(|i| i.width).max().unwrap_or(1);
    let cell_h = imgs.iter().map(|i| i.height).max().unwrap_or(1);
    let rows = imgs.len().div_ceil(cols);
    let w = cols as u32 * cell_w + (cols as u32 + 1) * gap;
    let h = rows as u32 * cell_h + (rows as u32 + 1) * gap;
    let mut out = CpuImage::new(w, h);
    fill_bg(&mut out, bg);
    for (idx, img) in imgs.iter().enumerate() {
        let r = (idx / cols) as u32;
        let c = (idx % cols) as u32;
        blit(
            &mut out,
            img,
            gap + c * (cell_w + gap),
            gap + r * (cell_h + gap),
        );
    }
    out
}

fn fill_bg(out: &mut CpuImage, bg: Color) {
    for px in out.rgba.as_chunks_mut::<4>().0 {
        px[0] = bg.r;
        px[1] = bg.g;
        px[2] = bg.b;
        px[3] = bg.a;
    }
}

fn blit(dst: &mut CpuImage, src: &CpuImage, ox: u32, oy: u32) {
    for y in 0..src.height {
        if oy + y >= dst.height {
            break;
        }
        for x in 0..src.width {
            if ox + x >= dst.width {
                break;
            }
            let si = ((y * src.width + x) * 4) as usize;
            let di = (((oy + y) * dst.width + (ox + x)) * 4) as usize;
            dst.rgba[di..di + 4].copy_from_slice(&src.rgba[si..si + 4]);
        }
    }
}
