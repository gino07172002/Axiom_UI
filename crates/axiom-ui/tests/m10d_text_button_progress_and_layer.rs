use axiom_ui::{
    Affine2D, App, BlendMode, Color, ColorProfile, DisplayCmd, DisplayList, FontSystem,
    HeadlessGpuContext, PaintFill, Rect, Shape, TextMeasurer, UiViewport,
};
use axiom_ui_render::AxiomWgpuRenderer;
use std::sync::Arc;

fn find_glyph_runs(cmds: &[DisplayCmd], out: &mut Vec<(String, f32, u16, Option<f32>)>) {
    for c in cmds {
        match c {
            DisplayCmd::DrawGlyphRun {
                text,
                x,
                weight,
                max_width,
                ..
            } => out.push((text.clone(), *x, *weight, *max_width)),
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => find_glyph_runs(children, out),
            _ => {}
        }
    }
}

fn has_solid_color_fill(cmds: &[DisplayCmd], target: Color) -> bool {
    for c in cmds {
        match c {
            DisplayCmd::DrawGeometry {
                fill: Some(PaintFill::Solid(col)),
                ..
            } if *col == target => return true,
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. }
                if has_solid_color_fill(children, target) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// `G-64` (E1b): Auto-width `Text` inside `Stack` and `Row` includes horizontal padding during
/// layout measurement so it stays on 1 line, and `pad=0` sits flush against `rect.x`.
#[test]
fn m10d_g64_auto_width_text_never_wraps_and_pad_zero_flush_left() {
    let fonts = Arc::new(FontSystem::with_system_defaults());
    let aul = r#"
use Studio
Overlay #root:
  Column pad=10 gap=8:
    Stack:
      Text #hp_lbl "HP 100/100" font=14 weight=700
    Row gap=8:
      Text #row_lbl "Status Ready" font=13 weight=600
      Text #flush_lbl "FlushLeft" font=13 pad=0
"#;
    let mut app = App::new()
        .fonts(Arc::clone(&fonts))
        .load_aul(aul)
        .into_headless()
        .expect("headless");
    let dl = app.frame(640.0, 240.0).expect("frame");
    let mut runs = Vec::new();
    find_glyph_runs(&dl.commands, &mut runs);

    let r_hp = app.layout_rect("hp_lbl").expect("hp rect");
    let (_, _, hp_w_weight, hp_max_w) = runs
        .iter()
        .find(|(t, _, _, _)| t == "HP 100/100")
        .expect("hp glyph run");
    let (shaped_hp_w, _) =
        fonts.measure_text_weighted("HP 100/100", "sans", 14.0, *hp_w_weight, None);
    assert!(
        hp_max_w.unwrap_or(0.0) + 0.5 >= shaped_hp_w,
        "G-64 failed: painted max_width {:?} < shaped width {shaped_hp_w} (rect.w={})",
        hp_max_w,
        r_hp.w
    );
    let shaped = fonts.shape_text_styled("HP 100/100", "sans", 14.0, *hp_w_weight, *hp_max_w, 1.0);
    let single_h = (14.0f32 * 1.32).ceil().max(16.0);
    assert!(
        shaped.height <= single_h + 2.0,
        "G-64 failed: auto-width Text wrapped to 2 lines (height={} > {single_h})",
        shaped.height
    );

    // `pad=0` Text must sit flush at rect.x (0px left inset)
    let r_flush = app.layout_rect("flush_lbl").expect("flush rect");
    let (_, flush_x, _, flush_mw) = runs
        .iter()
        .find(|(t, _, _, _)| t == "FlushLeft")
        .expect("flush glyph run");
    assert!(
        (*flush_x - r_flush.x).abs() < 0.01,
        "G-64 failed: pad=0 Text must sit flush at rect.x ({} != {})",
        flush_x,
        r_flush.x
    );
    assert!((flush_mw.unwrap_or(0.0) - r_flush.w).abs() < 0.5);
}

/// `G-65`: `Button` preferred width uses real `TextMeasurer` widths instead of inflated char estimates.
#[test]
fn m10d_g65_button_uses_real_font_measurement_not_inflated_estimate() {
    let fonts = Arc::new(FontSystem::with_system_defaults());
    let aul = r#"
use Studio
Overlay #root:
  Row pad=10 gap=8:
    Button #btn_ok "OK" -> act
    Button #btn_atk "attack [MouseLeft]" -> act
"#;
    let mut app = App::new()
        .fonts(Arc::clone(&fonts))
        .load_aul(aul)
        .command("act", |_| {})
        .into_headless()
        .expect("headless");
    let _ = app.frame(640.0, 120.0).expect("frame");
    let r_ok = app.layout_rect("btn_ok").expect("ok rect");
    let r_atk = app.layout_rect("btn_atk").expect("atk rect");
    assert!(
        r_ok.w < 64.0,
        "G-65 failed: short 'OK' button should size tightly instead of 76px floor (got w={})",
        r_ok.w
    );
    let old_atk_est = "attack [MouseLeft]".chars().count() as f32 * 13.0 * 0.62 + 28.0;
    assert!(
        r_atk.w < old_atk_est,
        "G-65 failed: 'attack [MouseLeft]' button ({}) should be tighter than old char estimate ({old_atk_est})",
        r_atk.w
    );
}

/// `G-66`: `Progress` supports solid `color`/`bar_color` fill (instead of forced gradient) AND
/// optional built-in `text` label rendering.
#[test]
fn m10d_g66_progress_solid_color_and_centered_text_label() {
    let aul = r#"
use Studio
Overlay #root:
  Column pad=10 gap=8:
    Progress #hp value=65 max=100 w=220 h=22 color=#dc2626 text="HP 65/100"
    Progress #stamina value=40 max=100 w=220 h=22 bar_color=#22c55e text="ST 40/100"
"#;
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    let dl = app.frame(400.0, 120.0).expect("frame");
    assert!(
        has_solid_color_fill(&dl.commands, Color::rgb(220, 38, 38)),
        "G-66 failed: Progress with color=#dc2626 must emit PaintFill::Solid"
    );
    assert!(
        has_solid_color_fill(&dl.commands, Color::rgb(34, 197, 94)),
        "G-66 failed: Progress with bar_color=#22c55e must emit PaintFill::Solid"
    );
    let mut runs = Vec::new();
    find_glyph_runs(&dl.commands, &mut runs);
    assert!(
        runs.iter().any(|(t, _, _, _)| t == "HP 65/100")
            && runs.iter().any(|(t, _, _, _)| t == "ST 40/100"),
        "G-66 failed: Progress text label must be rendered"
    );
}

/// `G-63`: `render_to_texture` on a target WITHOUT `TextureUsages::COPY_SRC` renders a pure-opacity
/// sliding `DisplayCmd::Layer` cleanly without wgpu validation panic or layout-rect clipping.
#[test]
fn m10d_g63_render_to_texture_opacity_layer_without_copy_src() {
    let Ok(gpu) = HeadlessGpuContext::new() else {
        return;
    };
    let fonts = FontSystem::empty();
    let mut renderer =
        AxiomWgpuRenderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm);
    // Intentionally omit `COPY_SRC` on target texture!
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("g63_no_copy_src"),
        size: wgpu::Extent3d {
            width: 128,
            height: 128,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let mut dl = DisplayList::new(128.0, 128.0, ColorProfile::SrgbCompatibility);
    dl.push(DisplayCmd::Layer {
        bounds: Some(Rect::new(10.0, 10.0, 32.0, 32.0)),
        opacity: 0.5,
        blend: BlendMode::SourceOver,
        mask: None,
        filters: Vec::new(),
        children: vec![DisplayCmd::Group {
            matrix: Affine2D::translate(50.0, 0.0),
            children: vec![DisplayCmd::DrawGeometry {
                shape: Shape::rect(10.0, 10.0, 32.0, 32.0),
                fill: Some(PaintFill::Solid(Color::rgb(240, 80, 80))),
                stroke: None,
                shadow: None,
                antialias: true,
            }],
        }],
    });
    let stats = renderer
        .render_to_texture(
            &gpu.device,
            &gpu.queue,
            &target,
            UiViewport::full(128, 128, 1.0),
            &dl,
            &fonts,
            Some(Color::BLACK),
        )
        .expect("G-63 failed: pure-opacity Layer must not require COPY_SRC on target texture");
    assert!(stats.offscreen_layers >= 1);
}
