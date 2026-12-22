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

    // Save composite PNG strip only when AXIOM_UI_UPDATE_GOLDENS is explicitly set (`P3.1`)
    if std::env::var_os("AXIOM_UI_UPDATE_GOLDENS").is_some() {
        let strip = stitch_horizontal(
            &[&gpu_ga, &gpu_nc, &gpu_mk, &gpu_mul, &gpu_grad],
            8,
            Color::rgb(17, 22, 30),
        );
        strip
            .save_png(&evidence_m3_dir().join("m3_render_fixtures_gpu.png"))
            .unwrap();
    }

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
    if std::env::var_os("AXIOM_UI_UPDATE_GOLDENS").is_some() {
        let refs: Vec<&CpuImage> = skin_imgs.iter().collect();
        let gallery = stitch_grid(&refs, 3, 16, Color::rgb(17, 22, 30));
        gallery
            .save_png(&evidence_m3_dir().join("m3_five_skins_gpu.png"))
            .unwrap();
    }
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
        // Verify BOTH Latin sub-band AND CJK sub-band independently contain rendered glyph pixels (`P1.11`)
        let latin_px = count_bright_pixels(
            &img,
            (16.0 * dpi) as u32,
            (10.0 * dpi) as u32,
            (140.0 * dpi) as u32,
            (42.0 * dpi) as u32,
        );
        let cjk_px = count_bright_pixels(
            &img,
            (145.0 * dpi) as u32,
            (10.0 * dpi) as u32,
            (360.0 * dpi) as u32,
            (42.0 * dpi) as u32,
        );
        assert!(
            latin_px > 10 && cjk_px > 10,
            "DPI {dpi} should render crisp Latin ({latin_px}px) AND CJK ({cjk_px}px) glyphs"
        );
        dpi_imgs.push(img);
    }

    if std::env::var_os("AXIOM_UI_UPDATE_GOLDENS").is_some() {
        dpi_imgs[2]
            .save_png(&evidence_m3_dir().join("m3_text_dpi200_cjk_gpu.png"))
            .unwrap();
    }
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

#[test]
fn codex_batch4_renderer_preflight_srgb_layers_atlas_gradients_tiles_and_external() {
    use axiom_ui_core::{
        FillRule, FilterOp, GradientStop, LinearGradient, NineSlice, NineSliceCenter,
    };
    use axiom_ui_render::validate_wgsl_material;
    let err_code = |e: axiom_ui_core::UiError| e.diagnostics[0].code.clone();

    let gpu_ctx = HeadlessGpuContext::new().expect("wgpu adapter");
    let fonts = FontSystem::with_system_defaults();

    // -------------------------------------------------------------------------
    // P1.9: Preflight validation rejects unregistered textures, bad src_rect,
    //       oversized 9-slice margins, and unregistered materials BEFORE encode.
    // -------------------------------------------------------------------------
    let mut gpu = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    let mut bad_tex_dl = DisplayList::new(64.0, 64.0, ColorProfile::SrgbCompatibility);
    bad_tex_dl.push(DisplayCmd::DrawImage {
        texture: ResourceHandle::new(999, 1),
        src_rect: Rect::new(0.0, 0.0, 16.0, 16.0),
        dst_rect: Rect::new(0.0, 0.0, 16.0, 16.0),
        tint: Color::WHITE,
        nine_slice: None,
    });
    assert_eq!(
        err_code(
            gpu.render_offscreen_readback(&gpu_ctx, &bad_tex_dl, &fonts, 1.0, None)
                .unwrap_err()
        ),
        "unregistered_texture"
    );

    let tex_h = ResourceHandle::new(50, 1);
    let small_rgba = vec![255u8; 8 * 8 * 4];
    gpu.upload_rgba_texture(&gpu_ctx.device, &gpu_ctx.queue, tex_h, 8, 8, &small_rgba);

    let mut bad_src_dl = DisplayList::new(64.0, 64.0, ColorProfile::SrgbCompatibility);
    bad_src_dl.push(DisplayCmd::DrawImage {
        texture: tex_h,
        src_rect: Rect::new(0.0, 0.0, 16.0, 8.0), // exceeds 8x8!
        dst_rect: Rect::new(0.0, 0.0, 16.0, 8.0),
        tint: Color::WHITE,
        nine_slice: None,
    });
    assert_eq!(
        err_code(
            gpu.render_offscreen_readback(&gpu_ctx, &bad_src_dl, &fonts, 1.0, None)
                .unwrap_err()
        ),
        "invalid_src_rect"
    );

    // G-52 (M10b): Oversized nine-slice margins proportionally clamp to fit `src_rect` rather than
    // rejecting the entire DisplayList (matching CSS border-image & egui).
    let mut clamped_ns_dl = DisplayList::new(64.0, 64.0, ColorProfile::SrgbCompatibility);
    clamped_ns_dl.push(DisplayCmd::DrawImage {
        texture: tex_h,
        src_rect: Rect::new(0.0, 0.0, 8.0, 8.0),
        dst_rect: Rect::new(0.0, 0.0, 32.0, 32.0),
        tint: Color::WHITE,
        nine_slice: Some(NineSlice {
            margins: [5, 2, 5, 2], // 5 + 5 = 10 > 8 -> proportionally clamped cleanly
            center: NineSliceCenter::Stretch,
        }),
    });
    let (_clamped_img, clamped_stats) = gpu
        .render_offscreen_readback(&gpu_ctx, &clamped_ns_dl, &fonts, 1.0, None)
        .expect("oversized nine-slice margins must clamp proportionally instead of failing preflight (G-52)");
    assert!(clamped_stats.draw_calls >= 1);

    let mut bad_mat_dl = DisplayList::new(64.0, 64.0, ColorProfile::SrgbCompatibility);
    bad_mat_dl.push(DisplayCmd::DrawMaterial {
        shape: Shape::rect(0.0, 0.0, 32.0, 32.0),
        material_id: "does_not_exist".into(),
        uniforms: Default::default(),
        textures: vec![],
    });
    assert_eq!(
        err_code(
            gpu.render_offscreen_readback(&gpu_ctx, &bad_mat_dl, &fonts, 1.0, None)
                .unwrap_err()
        ),
        "unregistered_material"
    );

    // P1.9: Compatibility DisplayList rendered onto an sRGB platform target (`Rgba8UnormSrgb`)
    // uses explicit LinearPremultiplied conversion (50% red over blue -> linear (0.5, 0, 0.5)
    // -> sRGB ~(187, 0, 187), NOT straight-alpha corruption!).
    let mut gpu_srgb_swapchain = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    );
    let mut srgb_dl = DisplayList::new(64.0, 64.0, ColorProfile::SrgbCompatibility);
    srgb_dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, 64.0, 64.0),
        fill: Some(PaintFill::Solid(Color::rgba(0, 0, 255, 255))),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    srgb_dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, 64.0, 64.0),
        fill: Some(PaintFill::Solid(Color::rgba(255, 0, 0, 128))),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    let (srgb_img, _) = gpu_srgb_swapchain
        .render_offscreen_readback(&gpu_ctx, &srgb_dl, &fonts, 1.0, None)
        .unwrap();
    let mid = srgb_img.pixel(32, 32);
    assert!(
        (mid[0] as i32 - 187).abs() <= 8
            && mid[1] <= 3
            && (mid[2] as i32 - 187).abs() <= 8
            && mid[3] == 255,
        "Rgba8UnormSrgb swapchain target must blend in linear premultiplied space, got {:?}",
        mid
    );

    // -------------------------------------------------------------------------
    // P1.10: Bounded BackdropBlur over checkerboard with empty layer content,
    //        FillRule::EvenOdd clip parity, and offscreen texture pool reuse!
    // -------------------------------------------------------------------------
    let mut blur_dl = DisplayList::new(80.0, 80.0, ColorProfile::SrgbCompatibility);
    for gy in 0..20 {
        for gx in 0..20 {
            let col = if (gx + gy) % 2 == 0 {
                Color::WHITE
            } else {
                Color::BLACK
            };
            blur_dl.push(DisplayCmd::DrawGeometry {
                shape: Shape::rect(gx as f32 * 4.0, gy as f32 * 4.0, 4.0, 4.0),
                fill: Some(PaintFill::Solid(col)),
                stroke: None,
                shadow: None,
                antialias: false,
            });
        }
    }
    blur_dl.push(DisplayCmd::Layer {
        bounds: Some(Rect::new(20.0, 20.0, 40.0, 40.0)),
        opacity: 1.0,
        blend: BlendMode::SourceOver,
        mask: None,
        filters: vec![FilterOp::BackdropBlur { radius: 6.0 }],
        children: vec![], // EMPTY layer content!
    });

    let cpu = CpuReferenceRenderer::new(&fonts);
    let cpu_blur = cpu.render(&blur_dl).unwrap();
    let (gpu_blur_f1, stats_f1) = gpu
        .render_offscreen_readback(&gpu_ctx, &blur_dl, &fonts, 1.0, None)
        .unwrap();
    let (_gpu_blur_f2, stats_f2) = gpu
        .render_offscreen_readback(&gpu_ctx, &blur_dl, &fonts, 1.0, None)
        .unwrap();

    // Frame 2 reuses pooled offscreen textures with zero new allocations!
    assert!(
        stats_f1.offscreen_bytes > 0
            && stats_f2.offscreen_pool_reuses >= 2
            && stats_f2.offscreen_bytes == 0,
        "offscreen pool must reuse targets across frames: f1={:?}, f2={:?}",
        stats_f1,
        stats_f2
    );

    for (label, img) in [("CPU", &cpu_blur), ("GPU", &gpu_blur_f1)] {
        // Inside BackdropBlur bounds (40, 40): checkerboard blurred to mid-gray!
        let inside = img.pixel(40, 40);
        assert!(
            inside[0] > 60 && inside[0] < 200,
            "{label} BackdropBlur interior must blur checkerboard, got {:?}",
            inside
        );
        // Outside BackdropBlur bounds: crisp black (6,2) and crisp white (2,2)!
        let out_w = img.pixel(2, 2);
        let out_b = img.pixel(6, 2);
        assert!(
            out_w[0] >= 250 && out_b[0] <= 5,
            "{label} BackdropBlur must NOT mutate pixels outside bounds: white={:?}, black={:?}",
            out_w,
            out_b
        );
    }

    // FillRule::EvenOdd 5-point star clip: center pentagon must be HOLLOW on both CPU and GPU!
    let mut star_pts = Vec::new();
    for k in 0..5 {
        let angle =
            -std::f32::consts::FRAC_PI_2 + (k as f32) * 2.0 * 2.0 * std::f32::consts::PI / 5.0;
        star_pts.push([40.0 + 34.0 * angle.cos(), 40.0 + 34.0 * angle.sin()]);
    }
    let mut eo_dl = DisplayList::new(80.0, 80.0, ColorProfile::SrgbCompatibility);
    eo_dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, 80.0, 80.0),
        fill: Some(PaintFill::Solid(Color::BLACK)),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    eo_dl.push(DisplayCmd::Clip {
        shape: Shape::Polygon { points: star_pts },
        rule: FillRule::EvenOdd,
        children: vec![DisplayCmd::DrawGeometry {
            shape: Shape::rect(0.0, 0.0, 80.0, 80.0),
            fill: Some(PaintFill::Solid(Color::rgba(255, 60, 60, 255))),
            stroke: None,
            shadow: None,
            antialias: false,
        }],
    });
    let cpu_eo = cpu.render(&eo_dl).unwrap();
    let (gpu_eo, _) = gpu
        .render_offscreen_readback(&gpu_ctx, &eo_dl, &fonts, 1.0, None)
        .unwrap();
    for (label, img) in [("CPU", &cpu_eo), ("GPU", &gpu_eo)] {
        let center = img.pixel(40, 40);
        let tip = img.pixel(40, 12);
        assert!(
            center[0] < 10 && tip[0] > 200,
            "{label} EvenOdd star must leave center hollow ({:?}) and fill outer tip ({:?})",
            center,
            tip
        );
    }

    // -------------------------------------------------------------------------
    // P2.7: Rotated linear gradients, NineSliceCenter::Tile, and Material ABI
    // -------------------------------------------------------------------------
    let make_grad = |angle_deg: f32| {
        let mut dl = DisplayList::new(80.0, 80.0, ColorProfile::SrgbCompatibility);
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rect(0.0, 0.0, 80.0, 80.0),
            fill: Some(PaintFill::LinearGradient {
                rect: Rect::new(0.0, 0.0, 80.0, 80.0),
                gradient: LinearGradient {
                    angle_deg,
                    stops: vec![
                        GradientStop {
                            offset: 0.0,
                            color: Color::rgba(255, 0, 0, 255),
                        },
                        GradientStop {
                            offset: 1.0,
                            color: Color::rgba(0, 0, 255, 255),
                        },
                    ],
                },
            }),
            stroke: None,
            shadow: None,
            antialias: false,
        });
        dl
    };
    let grad90 = make_grad(90.0);
    let cpu_g90 = cpu.render(&grad90).unwrap();
    let (gpu_g90, _) = gpu
        .render_offscreen_readback(&gpu_ctx, &grad90, &fonts, 1.0, None)
        .unwrap();
    for (label, img) in [("CPU", &cpu_g90), ("GPU", &gpu_g90)] {
        // 90° vertical: top is red, bottom is blue!
        let top = img.pixel(40, 4);
        let bot = img.pixel(40, 75);
        assert!(
            top[0] > 200 && top[2] < 40 && bot[2] > 200 && bot[0] < 40,
            "{label} 90-deg gradient must run top-red to bottom-blue: top={:?}, bot={:?}",
            top,
            bot
        );
    }

    // NineSliceCenter::Tile vs Stretch
    let mut tile_tex = CpuImage::new(16, 16);
    for y in 0..16u32 {
        for x in 0..16u32 {
            let border = !(4..12).contains(&x) || !(4..12).contains(&y);
            let px = if border {
                [80, 80, 80, 255]
            } else if x < 8 {
                [255, 255, 255, 255]
            } else {
                [0, 0, 0, 255]
            };
            let off = ((y * 16 + x) * 4) as usize;
            tile_tex.rgba[off..off + 4].copy_from_slice(&px);
        }
    }
    let tile_h = ResourceHandle::new(51, 1);
    gpu.upload_rgba_texture(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        tile_h,
        16,
        16,
        &tile_tex.rgba,
    );
    let mut cpu_img_renderer = CpuReferenceRenderer::new(&fonts);
    cpu_img_renderer.register_image(tile_h, tile_tex);

    let make_ns_dl = |center: NineSliceCenter| {
        let mut dl = DisplayList::new(40.0, 24.0, ColorProfile::SrgbCompatibility);
        dl.push(DisplayCmd::DrawImage {
            texture: tile_h,
            src_rect: Rect::new(0.0, 0.0, 16.0, 16.0),
            dst_rect: Rect::new(0.0, 0.0, 40.0, 24.0),
            tint: Color::WHITE,
            nine_slice: Some(NineSlice {
                margins: [4, 4, 4, 4],
                center,
            }),
        });
        dl
    };
    let cpu_tile = cpu_img_renderer
        .render(&make_ns_dl(NineSliceCenter::Tile))
        .unwrap();
    let cpu_stretch = cpu_img_renderer
        .render(&make_ns_dl(NineSliceCenter::Stretch))
        .unwrap();
    let (gpu_tile, _) = gpu
        .render_offscreen_readback(
            &gpu_ctx,
            &make_ns_dl(NineSliceCenter::Tile),
            &fonts,
            1.0,
            None,
        )
        .unwrap();
    let (gpu_stretch, _) = gpu
        .render_offscreen_readback(
            &gpu_ctx,
            &make_ns_dl(NineSliceCenter::Stretch),
            &fonts,
            1.0,
            None,
        )
        .unwrap();
    // In center (x=4..36, width=32 = 4 tiles of 8px each): tile repeats white(4..8), black(8..12), white(12..16)!
    // Stretch has white across 4..20, so at x=10, tile is dark and stretch is bright!
    for (label, tiled, stretched) in [
        ("CPU", &cpu_tile, &cpu_stretch),
        ("GPU", &gpu_tile, &gpu_stretch),
    ] {
        assert!(
            tiled.pixel(10, 12)[0] < 40 && stretched.pixel(10, 12)[0] > 200,
            "{label} NineSliceCenter::Tile must repeat (x=10 tiled={:?}, stretch={:?})",
            tiled.pixel(10, 12),
            stretched.pixel(10, 12)
        );
    }

    // Material ABI validation: valid WGSL missing fs_main rejected!
    let bad_abi_wgsl = r#"
        @vertex fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
            return vec4<f32>(0.0, 0.0, 0.0, 1.0);
        }
    "#;
    assert_eq!(
        err_code(validate_wgsl_material(bad_abi_wgsl).unwrap_err()),
        "material_abi_error"
    );

    // -------------------------------------------------------------------------
    // P1.11: Bold weight + max_width wrapping + single-frame multi-page atlas rollover
    // -------------------------------------------------------------------------
    let shaped_reg =
        fonts.shape_text_styled("Axiom UI Framework", "sans-serif", 18.0, 400, None, 1.0);
    let shaped_bold =
        fonts.shape_text_styled("Axiom UI Framework", "sans-serif", 18.0, 700, None, 1.0);
    let shaped_wrap = fonts.shape_text_styled(
        "Axiom UI Framework wraps onto multiple lines cleanly",
        "sans-serif",
        18.0,
        400,
        Some(90.0),
        1.0,
    );
    assert!(shaped_bold.width > shaped_reg.width);
    assert!(shaped_wrap.height > shaped_reg.height * 1.8);

    // Force >1 atlas page within ONE single frame (1024x1024 page holds ~64 glyphs at 130px -> 95 distinct glyphs rolls to page 2!)
    let mut big_glyph_dl = DisplayList::new(256.0, 256.0, ColorProfile::SrgbCompatibility);
    let mut lots_of_chars = String::new();
    for cp in 0x4E00u32..0x4E60u32 {
        if let Some(c) = char::from_u32(cp) {
            lots_of_chars.push(c);
        }
    }
    for cp in b'!'..=b'~' {
        lots_of_chars.push(cp as char);
    }
    big_glyph_dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: "A".into(),
        x: 10.0,
        y: 80.0,
        size: 130.0,
        weight: 400,
        color: Color::WHITE,
        align: TextAlign::Left,
        max_width: None,
        glyphs: vec![],
    });
    big_glyph_dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: lots_of_chars,
        x: 10.0,
        y: 220.0,
        size: 130.0,
        weight: 700,
        color: Color::rgba(255, 220, 80, 255),
        align: TextAlign::Left,
        max_width: None,
        glyphs: vec![],
    });
    let (atlas_img, atlas_stats) = gpu
        .render_offscreen_readback(&gpu_ctx, &big_glyph_dl, &fonts, 1.0, Some(Color::BLACK))
        .unwrap();
    assert!(
        atlas_stats.atlas_pages >= 2,
        "130px batch must roll over onto a 2nd atlas page without overwriting page 0, got {} pages",
        atlas_stats.atlas_pages
    );
    // Early glyph 'A' from page 0 must STILL be visible and uncorrupted!
    assert!(
        count_bright_pixels(&atlas_img, 0, 0, 140, 140) > 200,
        "early page-0 glyph must survive single-frame multi-page rollover"
    );

    // -------------------------------------------------------------------------
    // P2.8: External surface sync fence + device recreation stale-handle rejection & recovery
    // -------------------------------------------------------------------------
    let ext_tex = gpu_ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ext_test_tex"),
        size: wgpu::Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut green_rgba = vec![0u8; 16 * 16 * 4];
    for px in green_rgba.as_chunks_mut::<4>().0 {
        *px = [20, 220, 40, 255];
    }
    gpu_ctx.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &ext_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &green_rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(16 * 4),
            rows_per_image: Some(16),
        },
        wgpu::Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
    );
    let ext_h = ResourceHandle::new(77, 1);
    gpu.bind_external_surface_ex(
        &gpu_ctx.device,
        ext_h,
        &ext_tex.create_view(&Default::default()),
        16,
        16,
        ColorProfile::SrgbCompatibility,
        5,
    );
    let make_ext_dl = |fence: u64| {
        let mut dl = DisplayList::new(32.0, 32.0, ColorProfile::SrgbCompatibility);
        dl.push(DisplayCmd::DrawExternalSurface {
            surface: ext_h,
            src_rect: Rect::new(0.0, 0.0, 16.0, 16.0),
            dst_rect: Rect::new(0.0, 0.0, 32.0, 32.0),
            color_profile: ColorProfile::SrgbCompatibility,
            sync_fence: fence,
        });
        dl
    };
    assert_eq!(
        err_code(
            gpu.render_offscreen_readback(&gpu_ctx, &make_ext_dl(4), &fonts, 1.0, None)
                .unwrap_err()
        ),
        "stale_sync_fence"
    );
    let (ext_img, _) = gpu
        .render_offscreen_readback(&gpu_ctx, &make_ext_dl(5), &fonts, 1.0, None)
        .unwrap();
    assert!(ext_img.pixel(16, 16)[1] > 200 && ext_img.pixel(16, 16)[0] < 40);

    // Simulate device loss/recreation: old handle must fail preflight until rebound!
    gpu.on_device_recreated();
    assert_eq!(
        err_code(
            gpu.render_offscreen_readback(&gpu_ctx, &make_ext_dl(6), &fonts, 1.0, None)
                .unwrap_err()
        ),
        "stale_device_resource"
    );
    gpu.bind_external_surface_ex(
        &gpu_ctx.device,
        ext_h,
        &ext_tex.create_view(&Default::default()),
        16,
        16,
        ColorProfile::SrgbCompatibility,
        6,
    );
    let (ext_recovered, _) = gpu
        .render_offscreen_readback(&gpu_ctx, &make_ext_dl(6), &fonts, 1.0, None)
        .unwrap();
    assert!(ext_recovered.pixel(16, 16)[1] > 200);
}
