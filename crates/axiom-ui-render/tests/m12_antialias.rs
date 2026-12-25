//! `G-120` / `G-94`: antialiased geometry on the GPU, and geometry without any extent.

use axiom_ui_core::{
    Affine2D, BlendMode, Color, ColorProfile, DisplayCmd, DisplayList, FillRule, FilterOp,
    GradientStop, LinearGradient, NineSlice, NineSliceCenter, PaintFill, Rect, ResourceHandle,
    Shape, StrokeStyle,
};
use axiom_ui_render::{
    AxiomWgpuRenderer, CpuImage, CpuReferenceRenderer, FontSystem, HeadlessGpuContext,
};

const BG: Color = Color::rgb(0, 0, 0);

struct Bench {
    gpu: HeadlessGpuContext,
    renderer: AxiomWgpuRenderer,
    fonts: FontSystem,
}

impl Bench {
    fn new() -> Self {
        let gpu = HeadlessGpuContext::new().expect("wgpu adapter");
        let renderer = AxiomWgpuRenderer::new(
            &gpu.device,
            &gpu.queue,
            axiom_ui_render::wgpu::TextureFormat::Rgba8Unorm,
        );
        Self {
            gpu,
            renderer,
            fonts: FontSystem::with_system_defaults(),
        }
    }

    fn list(cmds: Vec<DisplayCmd>, profile: ColorProfile) -> DisplayList {
        let mut dl = DisplayList::new(64.0, 64.0, profile);
        dl.commands = cmds;
        dl
    }

    fn draw(&mut self, cmds: Vec<DisplayCmd>, dpi: f32) -> CpuImage {
        let dl = Self::list(cmds, ColorProfile::SrgbCompatibility);
        self.renderer
            .render_offscreen_readback(&self.gpu, &dl, &self.fonts, dpi, Some(BG))
            .expect("gpu")
            .0
    }
}

/// Red channel of every pixel, `[y][x]`.
fn reds(img: &CpuImage) -> Vec<Vec<u8>> {
    (0..img.height)
        .map(|y| (0..img.width).map(|x| img.pixel(x, y)[0]).collect())
        .collect()
}

fn between(img: &CpuImage) -> usize {
    reds(img)
        .iter()
        .flatten()
        .filter(|v| (20..=235).contains(*v))
        .count()
}

/// Covered area in pixels.
fn area(img: &CpuImage) -> f32 {
    reds(img).iter().flatten().map(|v| *v as f32 / 255.0).sum()
}

fn fill(shape: Shape, antialias: bool) -> DisplayCmd {
    DisplayCmd::DrawGeometry {
        shape,
        fill: Some(PaintFill::Solid(Color::WHITE)),
        stroke: None,
        shadow: None,
        antialias,
    }
}

fn stroke(shape: Shape, width: f32, antialias: bool) -> DisplayCmd {
    DisplayCmd::DrawGeometry {
        shape,
        fill: None,
        stroke: Some(StrokeStyle {
            color: Color::WHITE,
            width,
        }),
        shadow: None,
        antialias,
    }
}

fn line(a: [f32; 2], b: [f32; 2], width: f32) -> DisplayCmd {
    DisplayCmd::DrawLine {
        x1: a[0],
        y1: a[1],
        x2: b[0],
        y2: b[1],
        stroke: StrokeStyle {
            color: Color::WHITE,
            width,
        },
    }
}

fn arc(start_deg: f32, end_deg: f32, width: f32) -> DisplayCmd {
    DisplayCmd::DrawArc {
        cx: 32.0,
        cy: 32.0,
        r: 20.0,
        start_deg,
        end_deg,
        stroke: StrokeStyle {
            color: Color::WHITE,
            width,
        },
    }
}

fn sector(inner_r: f32, start_deg: f32, end_deg: f32) -> Shape {
    Shape::Sector {
        cx: 32.0,
        cy: 32.0,
        outer_r: 24.0,
        inner_r,
        start_deg,
        end_deg,
    }
}

fn triangle() -> Shape {
    Shape::polygon(vec![[10.0, 12.0], [52.0, 20.0], [22.0, 50.0]])
}

#[test]
fn pictures_read_back_on_several_threads_are_not_blank() {
    let threads: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(|| {
                let mut b = Bench::new();
                for i in 0..100 {
                    let shape = Shape::rect(5.0 + (i % 7) as f32, 5.0, 40.0, 40.0);
                    let img = b.draw(vec![fill(shape, true)], 1.0);
                    assert_eq!(img.pixel(25, 25), [255; 4], "{i}");
                }
            })
        })
        .collect();
    for t in threads {
        t.join().expect("no blank picture");
    }
}

#[test]
fn slanted_and_curved_edges_are_smooth_and_as_large_as_they_should_be() {
    let mut b = Bench::new();
    let pi = std::f32::consts::PI;
    let slant = line([8.0, 20.0], [48.0, 43.1], 1.5);
    // (what, minimum of pixels in between, exact area)
    let cases = [
        ("line 30°", slant, 40, 46.2 * 1.5 + pi * 0.5625),
        ("polygon", fill(triangle(), true), 40, 750.0),
        (
            "disc",
            fill(Shape::circle(32.0, 32.0, 12.0), true),
            30,
            pi * 144.0,
        ),
        (
            "round rect",
            fill(Shape::rounded_rect(10.0, 10.0, 40.0, 30.0, 8.0), true),
            12,
            1200.0 - 64.0 * (4.0 - pi),
        ),
        (
            "circle outline",
            stroke(Shape::circle(32.0, 32.0, 12.0), 2.0, true),
            40,
            pi * 24.0 * 2.0,
        ),
        ("arc", arc(-90.0, 45.0, 3.0), 30, pi * (15.0 * 3.0 + 2.25)),
        ("ring arc", arc(0.0, 360.0, 3.0), 60, pi * 120.0),
        (
            "whole sector",
            fill(sector(0.0, 0.0, 360.0), true),
            50,
            pi * 576.0,
        ),
        (
            "donut",
            fill(sector(14.0, 0.0, 360.0), true),
            90,
            pi * 380.0,
        ),
        (
            "half a donut",
            fill(sector(14.0, 20.0, 200.0), true),
            50,
            pi * 190.0,
        ),
    ];
    for (what, cmd, edge, exact) in cases {
        let img = b.draw(vec![cmd], 1.0);
        let (n, a) = (between(&img), area(&img));
        assert!(n >= edge, "{what}: {n} pixels between the two colours");
        assert!(
            (a - exact).abs() < 0.02 * exact + 1.0,
            "{what}: covers {a}, exact {exact}"
        );
    }
}

/// The difference from the CPU reference is a matter of rounding, not of place or size.
#[test]
fn the_gpu_draws_what_the_reference_draws() {
    let mut b = Bench::new();
    let cmds = vec![
        line([8.0, 20.0], [48.0, 43.1], 2.5),
        fill(triangle(), true),
        stroke(Shape::circle(40.0, 44.0, 12.0), 2.0, true),
        arc(100.0, 250.0, 4.0),
    ];
    for profile in [
        ColorProfile::SrgbCompatibility,
        ColorProfile::LinearPremultiplied,
    ] {
        for cmd in &cmds {
            let dl = Bench::list(vec![cmd.clone()], profile);
            let cpu = CpuReferenceRenderer::new(&b.fonts)
                .render(&dl)
                .expect("cpu");
            let gpu = b
                .renderer
                .render_offscreen_readback(&b.gpu, &dl, &b.fonts, 1.0, None)
                .expect("gpu")
                .0;
            let mut far = 0;
            for y in 0..64 {
                for x in 0..64 {
                    let (c, g) = (cpu.pixel(x, y)[3] as i32, gpu.pixel(x, y)[3] as i32);
                    far += usize::from((c - g).abs() > 80);
                }
            }
            assert!(far <= 6, "{profile:?} {cmd:?}: {far} pixels far off");
        }
    }
}

#[test]
fn straight_edges_stay_on_whole_pixels() {
    let mut b = Bench::new();
    for cmd in [
        fill(Shape::rect(10.3, 10.6, 30.0, 20.0), true),
        stroke(Shape::rect(10.0, 10.0, 30.0, 20.0), 1.0, true),
        line([5.0, 10.0], [50.0, 10.0], 1.0),
        line([10.4, 5.0], [10.4, 50.0], 1.5),
    ] {
        let img = b.draw(vec![cmd.clone()], 1.0);
        assert_eq!(between(&img), 0, "{cmd:?}");
        assert!(area(&img) > 20.0);
    }
    // Only the corners of a round rect are smooth, wherever it is and however thick its outline.
    for at in [10.0, 10.3, 10.5, 10.7] {
        for width in [0.0, 1.0, 1.5, 2.0] {
            let shape = Shape::rounded_rect(at, at, 40.0, 30.0, 8.0);
            let cmd = if width == 0.0 {
                fill(shape, true)
            } else {
                stroke(shape, width, true)
            };
            let img = b.draw(vec![cmd], 1.0);
            let r = reds(&img);
            let row = &r[25];
            let column: Vec<u8> = r.iter().map(|row| row[30]).collect();
            for (what, line) in [("row", row), ("column", &column)] {
                assert!(
                    line.iter().all(|v| *v < 3 || *v > 252),
                    "{what} at {at}, width {width}: {line:?}"
                );
                assert!(line.iter().any(|v| *v > 252), "{what} at {at}, {width}");
            }
            assert!(between(&img) >= 8, "corners at {at}, width {width}");
        }
    }
}

/// The straight sides are where the hard-edged ones are.
#[test]
fn an_arc_of_more_than_one_turn_is_a_ring_and_a_bow_tie_is_seen() {
    let mut b = Bench::new();
    for (from, to) in [(0.0, 450.0), (90.0, -400.0)] {
        let ring = reds(&b.draw(vec![arc(from, to, 3.0)], 1.0));
        let inside = ring[22..42].iter().flat_map(|row| &row[22..42]);
        assert_eq!(inside.max(), Some(&0), "{from}..{to}");
        let whole = area(&b.draw(vec![arc(0.0, 360.0, 3.0)], 1.0));
        let drawn = area(&b.draw(vec![arc(from, to, 3.0)], 1.0));
        assert!((whole - drawn).abs() < 4.0, "{whole} {drawn}");
    }
    // The reference draws two turns with as many corners as one.
    let reference = |end| {
        let dl = Bench::list(vec![arc(0.0, end, 3.0)], ColorProfile::SrgbCompatibility);
        let cpu = CpuReferenceRenderer::new(&b.fonts).render(&dl);
        reds(&cpu.expect("cpu"))
    };
    assert!(reference(360.0) == reference(720.0));
    let bow_tie = vec![[10.0, 10.0], [50.0, 50.0], [10.0, 50.0], [50.0, 10.0]];
    let drawn = area(&b.draw(vec![fill(Shape::polygon(bow_tie), true)], 1.0));
    assert!(drawn > 700.0, "{drawn}");
    // As good as nothing stays nothing.
    let flat = vec![[10.0, 10.0], [50.0, 50.0], [30.0, 30.0]];
    let drawn = area(&b.draw(vec![fill(Shape::polygon(flat), true)], 1.0));
    assert_eq!(drawn, 0.0);
}

#[test]
fn a_round_rect_keeps_its_place() {
    let mut b = Bench::new();
    for at in [10.0, 10.3, 10.5, 10.7] {
        let shape = Shape::rounded_rect(at, at, 40.0, 30.0, 8.0);
        for (smooth, hard) in [
            (fill(shape.clone(), true), fill(shape.clone(), false)),
            (
                stroke(shape.clone(), 1.0, true),
                stroke(shape.clone(), 1.0, false),
            ),
        ] {
            let smooth = reds(&b.draw(vec![smooth], 1.0));
            let hard = reds(&b.draw(vec![hard], 1.0));
            assert_eq!(smooth[25], hard[25], "{at}");
            let column = |r: &[Vec<u8>]| r.iter().map(|row| row[30]).collect::<Vec<_>>();
            assert_eq!(column(&smooth), column(&hard), "{at}");
        }
    }
}

#[test]
fn without_antialias_there_are_two_colours() {
    let mut b = Bench::new();
    for cmd in [
        fill(triangle(), false),
        stroke(triangle(), 2.0, false),
        fill(Shape::circle(32.0, 32.0, 12.0), false),
    ] {
        let img = b.draw(vec![cmd.clone()], 1.0);
        assert_eq!(between(&img), 0, "{cmd:?}");
        assert!(area(&img) > 100.0);
        let dl = Bench::list(vec![cmd.clone()], ColorProfile::SrgbCompatibility);
        let cpu = CpuReferenceRenderer::new(&b.fonts)
            .render(&dl)
            .expect("cpu");
        for y in 0..64 {
            for x in 0..64 {
                assert!(matches!(cpu.pixel(x, y)[3], 0 | 255), "cpu {cmd:?}");
            }
        }
    }
}

#[test]
fn a_translucent_outline_has_no_beads_and_a_gradient_fades_to_its_own_colour() {
    let mut b = Bench::new();
    let circle = Shape::circle(32.0, 32.0, 20.0);
    let rect = Shape::rect(12.0, 12.0, 40.0, 40.0);
    let low = Shape::rect(12.0, 12.0, 40.0, 3.0);
    let mut cases = Vec::new();
    for shape in [circle, rect, low, triangle()] {
        for antialias in [true, false] {
            for (x, y) in [(0.0, 0.0), (0.7, 0.5)] {
                let mut cmd = stroke(shape.clone(), 6.0, antialias);
                if let DisplayCmd::DrawGeometry {
                    stroke: Some(st), ..
                } = &mut cmd
                {
                    st.color = Color::rgba(255, 255, 255, 128);
                }
                cases.push(DisplayCmd::Group {
                    matrix: Affine2D::translate(x, y),
                    children: vec![cmd],
                });
            }
        }
    }
    for cmd in cases {
        let img = b.draw(vec![cmd.clone()], 1.0);
        let dl = Bench::list(vec![cmd.clone()], ColorProfile::SrgbCompatibility);
        let cpu = CpuReferenceRenderer::new(&b.fonts)
            .render(&dl)
            .expect("cpu");
        // The reference starts from a transparent picture: its alpha is what it blended.
        let cpu_top = (0..64 * 64).map(|i| cpu.pixel(i % 64, i / 64)[3]).max();
        let top = reds(&img).into_iter().flatten().max();
        for top in [top, cpu_top] {
            assert!(
                top.is_some_and(|t| (126..=130).contains(&t)),
                "{top:?} {cmd:?}"
            );
        }
    }

    let img = b.draw(
        vec![DisplayCmd::DrawGeometry {
            shape: Shape::circle(32.0, 32.0, 20.0),
            fill: Some(PaintFill::LinearGradient {
                rect: Rect::new(12.0, 12.0, 40.0, 40.0),
                gradient: LinearGradient {
                    angle_deg: 0.0,
                    stops: vec![
                        GradientStop {
                            offset: 0.0,
                            color: Color::rgb(255, 0, 0),
                        },
                        GradientStop {
                            offset: 1.0,
                            color: Color::rgb(255, 0, 0),
                        },
                    ],
                },
            }),
            stroke: None,
            shadow: None,
            antialias: true,
        }],
        1.0,
    );
    assert!(between(&img) > 40);
    for y in 0..64 {
        for x in 0..64 {
            let p = img.pixel(x, y);
            assert_eq!((p[1], p[2]), (0, 0));
        }
    }
}

/// Every colour of a gradient is where the reference has it, however the shape is turned or scaled.
#[test]
fn turned_and_scaled_shapes_look_like_the_reference() {
    let mut b = Bench::new();
    let stop = |offset, r, g| GradientStop {
        offset,
        color: Color::rgb(r, g, 0),
    };
    let gradient = |rect, angle_deg| PaintFill::LinearGradient {
        rect,
        gradient: LinearGradient {
            angle_deg,
            // With a hard change of colour at 0.8.
            stops: vec![
                stop(0.0, 255, 0),
                stop(0.5, 0, 255),
                stop(0.8, 255, 0),
                stop(0.8, 0, 255),
                stop(1.0, 0, 255),
            ],
        },
    };
    let turned = Affine2D::translate(32.0, 32.0)
        .compose(Affine2D::trs(0.0, 0.0, 1.0, 15.0_f32.to_radians()))
        .compose(Affine2D::translate(-32.0, -32.0));
    let area = Rect::new(14.0, 14.0, 36.0, 36.0);
    let low = Rect::new(2.0, 10.0, 15.0, 40.0);
    let cases = [
        ("turned", turned, Shape::rect(14.0, 14.0, 36.0, 36.0), area),
        (
            "circle",
            Affine2D::IDENTITY,
            Shape::circle(32.0, 32.0, 18.0),
            area,
        ),
        (
            "round",
            Affine2D::IDENTITY,
            Shape::rounded_rect(14.0, 14.0, 36.0, 36.0, 8.0),
            area,
        ),
        ("ring", turned, sector(10.0, 0.0, 360.0), area),
        (
            "stretched ring",
            Affine2D::scale(2.0, 0.5),
            Shape::Sector {
                cx: 16.0,
                cy: 64.0,
                outer_r: 14.0,
                inner_r: 6.0,
                start_deg: 0.0,
                end_deg: 360.0,
            },
            Rect::new(2.0, 50.0, 28.0, 28.0),
        ),
        (
            "stretched",
            Affine2D::scale(4.0, 1.0),
            Shape::rounded_rect(2.0, 10.0, 12.0, 40.0, 6.0),
            low,
        ),
    ];
    for profile in [
        ColorProfile::SrgbCompatibility,
        ColorProfile::LinearPremultiplied,
    ] {
        for (what, transform, shape, rect) in &cases {
            for antialias in [true, false] {
                // An 8 bit target blends in sRGB here, the reference blends linearly.
                if profile == ColorProfile::LinearPremultiplied && antialias {
                    continue;
                }
                for angle in [0.0, 60.0] {
                    let cmd = DisplayCmd::Group {
                        matrix: *transform,
                        children: vec![DisplayCmd::DrawGeometry {
                            shape: shape.clone(),
                            fill: Some(gradient(*rect, angle)),
                            stroke: None,
                            shadow: None,
                            antialias,
                        }],
                    };
                    let mut ground = fill(Shape::rect(0.0, 0.0, 64.0, 64.0), false);
                    if let DisplayCmd::DrawGeometry { fill, .. } = &mut ground {
                        *fill = Some(PaintFill::Solid(BG));
                    }
                    let dl = Bench::list(vec![ground, cmd], profile);
                    let cpu = CpuReferenceRenderer::new(&b.fonts)
                        .render(&dl)
                        .expect("cpu");
                    let gpu = b
                        .renderer
                        .render_offscreen_readback(&b.gpu, &dl, &b.fonts, 1.0, None)
                        .expect("gpu")
                        .0;
                    let mut far = 0;
                    for y in 0..64 {
                        for x in 0..64 {
                            let (c, g) = (cpu.pixel(x, y), gpu.pixel(x, y));
                            far += usize::from((0..4).any(|i| c[i].abs_diff(g[i]) > 80));
                        }
                    }
                    println!("{profile:?} {what} {antialias} {angle}: {far}");
                    assert!(far <= 6, "{profile:?} {what} {antialias} {angle}: {far}");
                }
            }
        }
    }
}

#[test]
fn a_narrow_highlight_in_a_gradient_is_seen() {
    let mut b = Bench::new();
    let stop = |offset, r| GradientStop {
        offset,
        color: Color::rgb(r, 0, 0),
    };
    let cmd = DisplayCmd::DrawGeometry {
        shape: Shape::rect(-1218.5, 0.0, 2501.0, 64.0),
        fill: Some(PaintFill::LinearGradient {
            rect: Rect::new(-1218.5, 0.0, 2501.0, 64.0),
            gradient: LinearGradient {
                angle_deg: 0.0,
                stops: vec![
                    stop(0.0, 0),
                    stop(0.4996, 0),
                    stop(0.5, 255),
                    stop(0.5004, 0),
                    stop(1.0, 0),
                ],
            },
        }),
        stroke: None,
        shadow: None,
        antialias: true,
    };
    let img = b.draw(vec![cmd], 1.0);
    let row = &reds(&img)[30];
    assert!(row.iter().any(|v| *v > 120), "{row:?}");

    // Far thinner than a pixel, on the centre of one.
    let cmd = DisplayCmd::DrawGeometry {
        shape: Shape::rect(-1217.5, 0.0, 2500.0, 64.0),
        fill: Some(PaintFill::LinearGradient {
            rect: Rect::new(-1217.5, 0.0, 2500.0, 64.0),
            gradient: LinearGradient {
                angle_deg: 0.0,
                stops: vec![
                    stop(0.0, 0),
                    stop(0.499996, 0),
                    stop(0.5, 255),
                    stop(0.500004, 0),
                    stop(1.0, 0),
                ],
            },
        }),
        stroke: None,
        shadow: None,
        antialias: true,
    };
    let dl = Bench::list(vec![cmd.clone()], ColorProfile::SrgbCompatibility);
    let cpu = CpuReferenceRenderer::new(&b.fonts)
        .render(&dl)
        .expect("cpu");
    let gpu = b.draw(vec![cmd], 1.0);
    assert_eq!((cpu.pixel(32, 30)[0], cpu.pixel(33, 30)[0]), (255, 0));
    assert!(gpu.pixel(32, 30)[0] > 120, "{:?}", gpu.pixel(32, 30));
    assert_eq!(gpu.pixel(33, 30)[0], 0);
}

#[test]
fn a_quarter_turn_keeps_straight_edges_hard() {
    let mut b = Bench::new();
    for degrees in [90.0_f32, 180.0, 270.0] {
        let turned = Affine2D::translate(32.0, 32.25).compose(Affine2D::trs(
            0.0,
            0.0,
            1.0,
            degrees.to_radians(),
        ));
        for shape in [
            Shape::rect(-20.0, -10.0, 40.0, 20.0),
            Shape::rounded_rect(-20.0, -10.0, 40.0, 20.0, 6.0),
        ] {
            let square = matches!(shape, Shape::Rect { radius, .. } if radius == 0.0);
            for cmd in [fill(shape.clone(), true), stroke(shape.clone(), 2.0, true)] {
                let img = b.draw(
                    vec![DisplayCmd::Group {
                        matrix: turned,
                        children: vec![cmd],
                    }],
                    1.0,
                );
                // Along the middle of all four sides.
                let r = reds(&img);
                let soft = (0..64)
                    .flat_map(|i| [r[i][32], r[32][i]])
                    .filter(|v| (20..=235).contains(v))
                    .count();
                assert_eq!(soft, 0, "{degrees} {shape:?}");
                assert!(!square || between(&img) == 0, "{degrees} {shape:?}");
            }
        }
    }
}

#[test]
fn a_stroke_is_as_wide_as_its_geometry_is_scaled() {
    let mut b = Bench::new();
    for (dpi, rows) in [(1.0, 2.0), (1.5, 3.0), (2.0, 4.0)] {
        let img = b.draw(vec![line([10.0, 20.0], [20.0, 20.0], 2.0)], dpi);
        assert!((area(&img) - rows * 10.0 * dpi).abs() < 0.5, "{dpi}");
    }
    // Nothing gets thinner than a pixel.
    let img = b.draw(vec![line([10.0, 20.0], [30.0, 31.5], 0.2)], 1.0);
    assert!((area(&img) - 24.0).abs() < 1.5, "{}", area(&img));
}

#[test]
fn tiny_shapes_cover_about_what_they_should() {
    let mut b = Bench::new();
    for (shape, exact) in [
        (Shape::circle(20.4, 20.4, 0.8), 2.01),
        (Shape::circle(20.4, 20.4, 2.0), 12.57),
        (
            Shape::polygon(vec![[10.0, 10.0], [50.0, 30.0], [49.8, 30.4], [9.8, 10.4]]),
            20.0,
        ),
    ] {
        let a = area(&b.draw(vec![fill(shape.clone(), true)], 1.0));
        assert!((a - exact).abs() < 0.25 * exact, "{shape:?}: {a}");
    }
}

#[test]
fn geometry_without_extent_is_valid_and_draws_nothing() {
    let mut b = Bench::new();
    let inside = || vec![fill(Shape::rect(0.0, 0.0, 64.0, 64.0), true)];
    let mut cmds = Vec::new();
    for shape in [
        Shape::rect(10.5, 10.5, 0.0, 20.0),
        Shape::rounded_rect(10.5, 10.5, 20.0, 0.0, 4.0),
        // On the centre of a pixel.
        Shape::circle(20.5, 20.5, 0.0),
        // Where no pixel number reaches.
        Shape::rect(3.0e9, 3.0e9, 0.0, 0.0),
        Shape::rounded_rect(-3.0e9, 5.0, 0.0, 20.0, 4.0),
        Shape::circle(3.0e9, -3.0e9, 0.0),
        Shape::rect(500.0, 500.0, 20.0, 0.0),
    ] {
        for antialias in [true, false] {
            cmds.push(fill(shape.clone(), antialias));
            cmds.push(stroke(shape.clone(), 2.0, antialias));
        }
        cmds.push(DisplayCmd::Layer {
            bounds: None,
            opacity: 0.5,
            blend: BlendMode::SourceOver,
            mask: Some(shape.clone()),
            filters: Vec::new(),
            children: inside(),
        });
        cmds.push(DisplayCmd::Layer {
            bounds: Some(shape.bounds()),
            opacity: 0.5,
            blend: BlendMode::SourceOver,
            mask: None,
            filters: Vec::new(),
            children: vec![fill(shape.clone(), true)],
        });
        for filters in [Vec::new(), vec![FilterOp::Brightness { factor: 1.0 }]] {
            cmds.push(DisplayCmd::Layer {
                bounds: Some(shape.bounds()),
                opacity: 1.0,
                blend: BlendMode::SourceOver,
                mask: None,
                filters,
                children: inside(),
            });
        }
        // A clip in a clip, and one around a layer.
        cmds.push(DisplayCmd::Clip {
            shape: shape.clone(),
            rule: FillRule::NonZero,
            children: vec![
                DisplayCmd::Clip {
                    shape: Shape::circle(20.0, 20.0, 10.0),
                    rule: FillRule::NonZero,
                    children: inside(),
                },
                DisplayCmd::Layer {
                    bounds: None,
                    opacity: 0.5,
                    blend: BlendMode::SourceOver,
                    mask: None,
                    filters: Vec::new(),
                    children: inside(),
                },
            ],
        });
        cmds.push(DisplayCmd::Clip {
            shape,
            rule: FillRule::EvenOdd,
            children: inside(),
        });
    }
    cmds.push(DisplayCmd::Group {
        matrix: Affine2D::trs(20.0, 20.0, 1.0, 0.4),
        children: vec![DisplayCmd::Clip {
            shape: Shape::rect(0.0, 0.0, 0.0, 9.0),
            rule: FillRule::EvenOdd,
            children: inside(),
        }],
    });
    for cmd in cmds {
        let img = b.draw(vec![cmd.clone()], 1.0);
        assert_eq!(area(&img), 0.0, "gpu {cmd:?}");
        let dl = Bench::list(vec![cmd.clone()], ColorProfile::SrgbCompatibility);
        let cpu = CpuReferenceRenderer::new(&b.fonts)
            .render(&dl)
            .expect("cpu");
        assert!(cpu.rgba.iter().all(|v| *v == 0), "cpu {cmd:?}");
    }
    // The margins of a nine-slice do not make up for a source without any width.
    let texture = ResourceHandle::new(7, 1);
    let mut cpu = CpuReferenceRenderer::new(&b.fonts);
    let mut white = CpuImage::new(32, 32);
    white.rgba.fill(255);
    cpu.register_image(texture, white);
    let image = |w| DisplayCmd::DrawImage {
        texture,
        src_rect: Rect::new(16.0, 0.0, w, 32.0),
        dst_rect: Rect::new(4.0, 4.0, 40.0, 40.0),
        tint: Color::WHITE,
        nine_slice: Some(NineSlice {
            margins: [8, 8, 8, 8],
            center: NineSliceCenter::Stretch,
        }),
    };
    for (w, drawn) in [(16.0, true), (0.0, false)] {
        let dl = Bench::list(vec![image(w)], ColorProfile::SrgbCompatibility);
        let img = cpu.render(&dl).expect("cpu");
        assert_eq!(img.rgba.iter().any(|v| *v != 0), drawn, "{w}");
    }
    for bad in [-1.0, f32::NAN] {
        let dl = Bench::list(
            vec![fill(Shape::rect(0.0, 0.0, bad, 5.0), true)],
            ColorProfile::SrgbCompatibility,
        );
        assert!(dl.validate().is_err(), "{bad}");
    }
}

#[test]
fn what_is_not_drawn_needs_no_texture() {
    let missing = ResourceHandle::new(999, 1);
    let image = |dst_rect| DisplayCmd::DrawImage {
        texture: missing,
        src_rect: Rect::new(0.0, 0.0, 16.0, 16.0),
        dst_rect,
        tint: Color::WHITE,
        nine_slice: None,
    };
    let seen = Rect::new(0.0, 0.0, 16.0, 16.0);
    let cmds = vec![
        image(Rect::new(4.0, 4.0, 0.0, 16.0)),
        DisplayCmd::DrawExternalSurface {
            surface: missing,
            src_rect: seen,
            dst_rect: Rect::new(4.0, 4.0, 16.0, 0.0),
            color_profile: ColorProfile::SrgbCompatibility,
            sync_fence: 0,
        },
        DisplayCmd::DrawMaterial {
            shape: Shape::rect(4.0, 4.0, 0.0, 16.0),
            material_id: "loading".into(),
            uniforms: Default::default(),
            textures: vec![missing],
        },
        DisplayCmd::DrawMesh {
            vertices: vec![],
            indices: vec![],
            texture: Some(missing),
        },
        DisplayCmd::Clip {
            shape: Shape::rect(4.0, 4.0, 0.0, 16.0),
            rule: FillRule::EvenOdd,
            children: vec![image(seen)],
        },
        DisplayCmd::Layer {
            bounds: Some(Rect::new(4.0, 4.0, 0.0, 16.0)),
            opacity: 1.0,
            blend: BlendMode::SourceOver,
            mask: None,
            filters: vec![],
            children: vec![image(seen)],
        },
        DisplayCmd::DrawGeometry {
            shape: Shape::rect(20.0, 20.0, 10.0, 10.0),
            fill: Some(PaintFill::Solid(Color::WHITE)),
            stroke: None,
            shadow: None,
            antialias: true,
        },
    ];
    let mut bench = Bench::new();
    assert_eq!(bench.draw(cmds, 1.0).pixel(25, 25)[0], 255);
    let list = Bench::list(vec![image(seen)], ColorProfile::SrgbCompatibility);
    assert!(bench.renderer.preflight_display_list(&list).is_err());
}

#[test]
fn a_thin_part_of_an_outline_does_not_get_wider() {
    let mut bench = Bench::new();
    // Two blocks joined by a strip that covers the centre of no pixel.
    let blocks = vec![
        [0.0, 0.0],
        [10.0, 0.0],
        [10.0, 9.8],
        [20.0, 9.8],
        [20.0, 0.0],
        [30.0, 0.0],
        [30.0, 20.0],
        [20.0, 20.0],
        [20.0, 9.95],
        [10.0, 9.95],
        [10.0, 20.0],
        [0.0, 20.0],
    ];
    for reversed in [false, true] {
        let mut pts = blocks.clone();
        if reversed {
            pts.reverse();
        }
        let img = bench.draw(vec![fill(Shape::polygon(pts), true)], 1.0);
        let reds = reds(&img);
        assert_eq!((reds[9][15], reds[10][15]), (0, 0));
        assert_eq!((reds[9][5], reds[9][25]), (255, 255));
    }
    // A notch is outside: the sides around it stay smooth.
    let notched = vec![
        [2.0, 2.0],
        [40.0, 5.0],
        [40.0, 40.0],
        [20.3, 40.0],
        [20.2, 20.0],
        [20.1, 40.0],
        [2.0, 40.0],
    ];
    let img = bench.draw(vec![fill(Shape::polygon(notched), true)], 1.0);
    assert!(between(&img) > 30, "{}", between(&img));
}
