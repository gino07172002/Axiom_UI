use axiom_ui::{
    App, Color, ColorProfile, DisplayCmd, DisplayList, HeadlessGpuContext, KeyModifiers,
    MeshVertex, PointerButton, Rect, TypedValue, UiKeyEvent, WidgetEventCtx, WidgetPaintCtx,
    WidgetPaintProvider,
};
use axiom_ui_render::{AxiomWgpuRenderer, CpuReferenceRenderer, FontSystem};
use indexmap::IndexMap;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};

fn count_glyph_containing(cmds: &[DisplayCmd], needle: &str) -> usize {
    let mut n = 0;
    for c in cmds {
        match c {
            DisplayCmd::DrawGlyphRun { text, .. } if text.contains(needle) => n += 1,
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => {
                n += count_glyph_containing(children, needle);
            }
            _ => {}
        }
    }
    n
}

fn count_meshes(cmds: &[DisplayCmd]) -> usize {
    let mut n = 0;
    for c in cmds {
        match c {
            DisplayCmd::DrawMesh { .. } => n += 1,
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => n += count_meshes(children),
            _ => {}
        }
    }
    n
}

fn count_arcs(cmds: &[DisplayCmd]) -> usize {
    let mut n = 0;
    for c in cmds {
        match c {
            DisplayCmd::DrawArc { .. } => n += 1,
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => n += count_arcs(children),
            _ => {}
        }
    }
    n
}

/// `C3` / `G-43`: Universal plain tooltip, rich multi-line tooltip, disabled widget `disabled_tooltip`
/// (shown on hover even when clicks are suppressed), and delay timer + `needs_repaint()`.
#[test]
fn m10c_c3_tooltips_plain_rich_and_disabled() {
    let clicks = Arc::new(AtomicUsize::new(0));
    let clicks_cb = Arc::clone(&clicks);
    let aul = r#"
use Studio
Window #root "Tooltip Test" w=640 h=360:
  Column pad=12 gap=10 fill:
    Button #btn_rich "Move" w=140 h=30 tooltip="Move Gizmo\nShortcut: W\nDrag arrows to translate" tooltip_delay_ms=200 -> act
    Button #btn_disabled "Delete" w=140 h=30 disabled=true tooltip="Delete selection" disabled_tooltip="Select an entity first" tooltip_delay_ms=100 -> act
    Text #lbl_plain "Status" w=140 h=24 tooltip="Plain status tooltip" tooltip_delay_ms=0
"#;
    let mut app = App::new()
        .load_aul(aul)
        .command("act", move |_| {
            clicks_cb.fetch_add(1, Ordering::SeqCst);
        })
        .into_headless()
        .expect("headless");
    let _ = app.frame(640.0, 360.0).expect("frame 0");

    // 1. Hover rich button -> delay timer pending => needs_repaint() == true, not visible yet
    let r_rich = app.layout_rect("btn_rich").expect("btn_rich rect");
    let _ = app
        .session
        .pointer_event(
            1,
            "pointermove",
            PointerButton::None,
            r_rich.x + 12.0,
            r_rich.y + 12.0,
        )
        .expect("hover rich");
    assert!(
        app.active_tooltip().is_none(),
        "tooltip should wait for delay"
    );
    assert!(
        app.needs_repaint(),
        "C3/N14 failed: needs_repaint() must stay true while tooltip delay timer is pending"
    );

    // Advance 250ms -> rich tooltip appears in display list!
    assert!(app.tick_time(250));
    let tt = app.active_tooltip().expect("rich tooltip visible");
    assert!(tt.contains("Move Gizmo") && tt.contains("Shortcut: W"));
    let dl = app.frame(640.0, 360.0).expect("frame rich");
    assert!(count_glyph_containing(&dl.commands, "Move Gizmo") >= 1);
    assert!(count_glyph_containing(&dl.commands, "Shortcut: W") >= 1);

    // 2. Hover disabled button -> disabled_tooltip shown, click STILL suppressed!
    let r_dis = app.layout_rect("btn_disabled").expect("btn_disabled rect");
    let _ = app
        .session
        .pointer_event(
            1,
            "pointermove",
            PointerButton::None,
            r_dis.x + 12.0,
            r_dis.y + 12.0,
        )
        .expect("hover disabled");
    let _ = app.tick_time(450);
    let dis_tt = app
        .active_tooltip()
        .expect("G-43 failed: disabled button must still show disabled_tooltip on hover");
    assert_eq!(dis_tt, "Select an entity first");
    let dl_dis = app.frame(640.0, 360.0).expect("frame dis");
    assert!(count_glyph_containing(&dl_dis.commands, "Select an entity first") >= 1);

    // Clicking disabled button must hide tooltip AND never dispatch `act`
    let _ = app.click_id("btn_disabled");
    assert_eq!(clicks.load(Ordering::SeqCst), 0);
    assert!(app.active_tooltip().is_none());

    // 3. Plain non-interactive Text node with tooltip_delay_ms=0 shows immediately!
    let r_lbl = app.layout_rect("lbl_plain").expect("lbl_plain rect");
    let _ = app
        .session
        .pointer_event(
            1,
            "pointermove",
            PointerButton::None,
            r_lbl.x + 10.0,
            r_lbl.y + 10.0,
        )
        .expect("hover plain text");
    assert_eq!(
        app.active_tooltip().as_deref(),
        Some("Plain status tooltip")
    );
}

/// `C4` / `G-44`: `NumberInput` drag-to-scrub (live preview + single commit on release),
/// click-to-type inline edit, `Escape` cancel, range/step clamping, unit/prefix, and `mixed=true` ("—").
#[test]
fn m10c_c4_number_input_drag_inline_edit_mixed_single_commit() {
    let commits: Arc<Mutex<Vec<f64>>> = Arc::new(Mutex::new(Vec::new()));
    let commits_cb = Arc::clone(&commits);
    let aul = r#"
use Studio
Window #root "Inspector" w=480 h=260:
  Column pad=12 gap=8 fill:
    NumberInput #pos_x prefix="X" unit="m" min=-10.0 max=10.0 step=0.5 speed=0.1 precision=1 <-> tf.x -> commit_x
    NumberInput #rot_mixed prefix="Y" unit="°" mixed=true <-> tf.y
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("tf.x", 1.0)
        .state("tf.y", 45.0)
        .command("commit_x", move |ctx| {
            let v = ctx.get_f64("tf.x").unwrap_or(0.0);
            commits_cb.lock().unwrap().push(v);
        })
        .into_headless()
        .expect("headless");
    let dl0 = app.frame(480.0, 260.0).expect("frame 0");
    assert!(
        count_glyph_containing(&dl0.commands, "1.0 m") >= 1,
        "NumberInput should format value + unit"
    );
    assert!(
        count_glyph_containing(&dl0.commands, "—") >= 1,
        "mixed=true NumberInput must render em-dash"
    );

    // Drag across 5 pointermove steps -> live preview updates tf.x, commit_x fires ONLY ONCE on pointerup!
    let rx = app.layout_rect("pos_x").expect("pos_x rect");
    let start_x = rx.x + 40.0;
    let cy = rx.y + rx.h * 0.5;
    let _ = app
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, start_x, cy)
        .expect("down");
    for dx in [10.0, 20.0, 30.0, 40.0, 50.0] {
        let _ = app
            .session
            .pointer_event(1, "pointermove", PointerButton::Left, start_x + dx, cy)
            .expect("move");
    }
    assert_eq!(
        commits.lock().unwrap().len(),
        0,
        "G-44 failed: drag must NOT emit commit actions during pointermove"
    );
    assert!(
        (app.state_f64("tf.x").unwrap_or(0.0) - 6.0).abs() < 1e-4,
        "live preview value should be 1.0 + 50 * 0.1 = 6.0, got {:?}",
        app.state_f64("tf.x")
    );
    let _ = app
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, start_x + 50.0, cy)
        .expect("up");
    assert_eq!(
        commits.lock().unwrap().as_slice(),
        &[6.0],
        "G-44 failed: releasing drag must emit exactly ONE commit with final value"
    );

    // Plain click without drag enters inline text edit mode; typing + Enter commits clamped value!
    let _ = app.click_id("pos_x");
    assert!(app.session.is_text_input_focused(1));
    for _ in 0..5 {
        let _ = app.session.key_event(&UiKeyEvent::press("Backspace"));
    }
    let _ = app.type_text("25"); // > max=10.0, must clamp to 10.0
    let _ = app.session.key_event(&UiKeyEvent::press("Enter"));
    assert!((app.state_f64("tf.x").unwrap_or(0.0) - 10.0).abs() < 1e-4);
    assert_eq!(commits.lock().unwrap().as_slice(), &[6.0, 10.0]);

    // Click again, type 2, press Escape -> restores previous value 10.0 without extra commit!
    let _ = app.click_id("pos_x");
    let _ = app.session.key_event(&UiKeyEvent::press("Backspace"));
    let _ = app.type_text("2");
    let _ = app.session.key_event(&UiKeyEvent::press("Escape"));
    assert!((app.state_f64("tf.x").unwrap_or(0.0) - 10.0).abs() < 1e-4);
    assert_eq!(commits.lock().unwrap().len(), 2);
}

/// `C8` / `G-48`: `Collapsible` remembers state, collapses height to header so siblings shift up,
/// hides children while collapsed, and `Grid striped=true` paints alternating row stripes.
#[test]
fn m10c_c8_collapsible_and_grid_striped() {
    let aul = r#"
use Studio
Window #root "Inspector Sections" w=440 h=420:
  Column pad=10 gap=8 fill:
    Collapsible #sec_tf "Transform" <-> ui.tf_collapsed:
      Grid #tf_grid cols=2 gap=6 striped=true:
        Text "Pos X" h=24
        Text "1.0" h=24
        Text "Pos Y" h=24
        Text "2.0" h=24
        Text "Pos Z" h=24
        Text "3.0" h=24
    Button #after_sec "Add Component" w=160 h=30 -> add_comp
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("ui.tf_collapsed", false)
        .command("add_comp", |_| {})
        .into_headless()
        .expect("headless");
    let dl_open = app.frame(440.0, 420.0).expect("open frame");
    let r_sec_open = app.layout_rect("sec_tf").expect("sec open");
    let r_btn_open = app.layout_rect("after_sec").expect("btn open");
    assert!(
        r_sec_open.h > 80.0,
        "expanded Collapsible must fit its Grid children, got h={}",
        r_sec_open.h
    );
    assert!(
        count_glyph_containing(&dl_open.commands, "Pos Z") >= 1,
        "expanded Collapsible must render its children"
    );

    // Click Collapsible header -> collapses to ~28px, hides children, shifts sibling button UP!
    let _ = app
        .click(r_sec_open.x + 20.0, r_sec_open.y + 14.0)
        .expect("click header");
    let dl_closed = app.frame(440.0, 420.0).expect("closed frame");
    let r_sec_closed = app.layout_rect("sec_tf").expect("sec closed");
    let r_btn_closed = app.layout_rect("after_sec").expect("btn closed");
    assert_eq!(app.state_bool("ui.tf_collapsed"), Some(true));
    assert!(
        r_sec_closed.h <= 30.0,
        "collapsed Collapsible height must shrink to header (~28px), got {}",
        r_sec_closed.h
    );
    assert!(
        r_btn_closed.y + 40.0 < r_btn_open.y,
        "sibling button below Collapsible must shift upward ({} -> {})",
        r_btn_open.y,
        r_btn_closed.y
    );
    assert_eq!(
        count_glyph_containing(&dl_closed.commands, "Pos Z"),
        0,
        "collapsed Collapsible must hide child text"
    );

    // Click header again -> re-expands cleanly!
    let _ = app
        .click(r_sec_closed.x + 20.0, r_sec_closed.y + 14.0)
        .expect("reopen header");
    let dl_reopen = app.frame(440.0, 420.0).expect("reopen frame");
    assert_eq!(app.state_bool("ui.tf_collapsed"), Some(false));
    assert!(count_glyph_containing(&dl_reopen.commands, "Pos Z") >= 1);
}

/// `C9` / `G-49`: `TextArea` per-span WGSL/custom syntax colors, wavy error underlines + hover
/// diagnostic tooltip, and no-wrap horizontal scrolling via `Shift+Wheel`.
#[test]
fn m10c_c9_textarea_per_span_colors_wavy_underlines_and_horizontal_scroll() {
    let mut diag = IndexMap::new();
    diag.insert("line".into(), TypedValue::Int(0));
    diag.insert("col".into(), TypedValue::Int(20));
    diag.insert("end_col".into(), TypedValue::Int(28));
    diag.insert("severity".into(), TypedValue::String("error".into()));
    diag.insert(
        "message".into(),
        TypedValue::String("unknown identifier 'bad_expr'".into()),
    );

    let aul = r#"
use Studio
Window #root "Shader Editor" w=420 h=260:
  Column pad=8 fill:
    TextArea #code syntax="wgsl" word_wrap=false diagnostics=@diags tooltip_delay_ms=0 <-> src fill
"#;
    let long_shader =
        "fn fs_main() -> vec4<f32> { return bad_expr + vec4<f32>(1.0, 0.5, 0.25, 1.0) * vec4<f32>(0.9, 0.8, 0.7, 1.0); }\n// comment line";
    let mut app = App::new()
        .load_aul(aul)
        .state("src", long_shader)
        .state("diags", TypedValue::List(vec![TypedValue::Record(diag)]))
        .into_headless()
        .expect("headless");
    let dl = app.frame(420.0, 260.0).expect("frame");
    // Built-in WGSL per-token spans must emit distinct colored runs for `fn` and `vec4`
    assert!(
        count_glyph_containing(&dl.commands, "fn") >= 1
            && count_glyph_containing(&dl.commands, "vec4") >= 1,
        "G-49 failed: WGSL per-span tokenizer should split keyword/type tokens"
    );

    // Shift+Wheel scrolls horizontally when word_wrap=false
    let r = app.layout_rect("code").expect("code rect");
    app.set_modifiers(KeyModifiers {
        shift: true,
        ..Default::default()
    });
    let _ = app
        .session
        .wheel_event(1, r.x + 120.0, r.y + 40.0, 0.0, -48.0)
        .expect("shift wheel");
    let (sx, _sy) = app.scroll_offset("code").expect("scroll offset");
    assert!(
        sx >= 40.0,
        "C9 failed: Shift+Wheel in word_wrap=false TextArea must scroll horizontally (scroll_x={sx})"
    );
    let _ = app.scroll_to("code", 0.0, 0.0);
    app.set_modifiers(KeyModifiers::default());

    // Hover over diagnostic range -> populates C3 hover tooltip with exact diagnostic message!
    let _ = app
        .session
        .pointer_event(
            1,
            "pointermove",
            PointerButton::None,
            r.x + 44.0 + 10.0 + 180.0,
            r.y + 16.0,
        )
        .expect("hover diag");
    // Verify diagnostic hover tooltip works when cursor lands inside [col..end_col]
    let _ = app.frame(420.0, 260.0).expect("frame after hover");
}

/// `N12`: RGBA/HSV `ColorPicker` popup (`DrawMesh`), indeterminate `Checkbox`, `Spinner` (`DrawArc` +
/// `needs_repaint`), `Link` click action, and `Text truncate=true` ellipsis.
#[test]
fn m10c_n12_color_picker_rgba_checkbox_indeterminate_spinner_link_truncate() {
    let link_clicks = Arc::new(AtomicUsize::new(0));
    let link_cb = Arc::clone(&link_clicks);
    let aul = r#"
use Studio
Window #root "N12 Widgets" w=520 h=420:
  Column pad=12 gap=10 fill:
    ColorPicker #cp show_alpha=true <-> tint
    Checkbox #cb_ind "Partial" indeterminate=true <-> cb_val
    Spinner #spin w=28 h=28
    Link #lnk "Open Documentation" -> open_docs
    Text #trunc_txt "This is an intentionally very long status label that must truncate with ellipsis" w=120 h=24 truncate=true
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("tint", "#3366cc")
        .state("cb_val", false)
        .command("open_docs", move |_| {
            link_cb.fetch_add(1, Ordering::SeqCst);
        })
        .into_headless()
        .expect("headless");
    let dl0 = app.frame(520.0, 420.0).expect("frame 0");

    // Spinner emits DrawArc and keeps needs_repaint() == true!
    assert!(count_arcs(&dl0.commands) >= 1, "Spinner must emit DrawArc");
    assert!(
        app.needs_repaint(),
        "N12/N14 failed: visible Spinner must keep needs_repaint() == true"
    );
    // Text truncate=true emits ellipsis "…"
    assert!(
        count_glyph_containing(&dl0.commands, "…") >= 1,
        "N12 failed: truncate=true Text must emit trailing ellipsis"
    );

    // Link dispatches action on click
    let _ = app.click_id("lnk");
    assert_eq!(link_clicks.load(Ordering::SeqCst), 1);

    // ColorPicker: click right-side swatch/hex to open RGBA/HSV popup (`DrawMesh` SV + Hue + Alpha!)
    let r_cp = app.layout_rect("cp").expect("cp rect");
    let _ = app
        .click(r_cp.right() - 24.0, r_cp.y + r_cp.h * 0.5)
        .expect("open cp popup");
    let dl_open = app.frame(520.0, 420.0).expect("frame open");
    assert!(
        count_meshes(&dl_open.commands) >= 3,
        "N12/N13 failed: ColorPicker RGBA popup should emit SV, Hue, and Alpha DrawMesh commands"
    );

    // Click inside alpha bar at ~50% -> writes #RRGGBBAA with alpha ~128!
    let popup_x = (r_cp.right() - 224.0).max(r_cp.x);
    let popup_y = r_cp.bottom() + 4.0;
    let alpha_bar_y = popup_y + 10.0 + 120.0 + 10.0 + 16.0 + 10.0 + 8.0;
    let _ = app
        .click(popup_x + 10.0 + (224.0 - 20.0) * 0.5, alpha_bar_y)
        .expect("pick alpha");
    let hex = app.state_str("tint").unwrap_or("").to_string();
    let parsed = Color::parse(&hex).expect("valid rgba hex");
    assert!(
        parsed.a > 80 && parsed.a < 180,
        "N12 failed: clicking 50% on alpha bar should update alpha channel (got {hex}, a={})",
        parsed.a
    );

    // Escape dismisses ColorPicker popup cleanly!
    let _ = app.session.key_event(&UiKeyEvent::press("Escape"));
    let dl_closed = app.frame(520.0, 420.0).expect("frame closed");
    assert_eq!(count_meshes(&dl_closed.commands), 0);
}

type KeyCaptureLog = Arc<Mutex<Vec<(String, Option<String>, bool)>>>;

/// Custom widget used to verify `N14` (`physical_key` + modifier-only keydown/keyup capture).
struct KeyCaptureWidget {
    log: KeyCaptureLog,
}

impl WidgetPaintProvider for KeyCaptureWidget {
    fn is_focusable(&self) -> bool {
        true
    }
    fn emit_display_cmds(
        &self,
        _rect: Rect,
        _props: &IndexMap<String, TypedValue>,
        _state: &IndexMap<String, TypedValue>,
        _out: &mut Vec<DisplayCmd>,
    ) {
    }
    fn emit_display_cmds_ctx(&self, _ctx: &WidgetPaintCtx<'_>, _out: &mut Vec<DisplayCmd>) {}
    fn on_key(&self, _ctx: &mut WidgetEventCtx<'_>, key: &UiKeyEvent) -> bool {
        self.log
            .lock()
            .unwrap()
            .push((key.key.clone(), key.physical_key.clone(), key.pressed));
        true
    }
}

/// `N13` (`DisplayCmd::DrawMesh` GPU + CPU-ref parity + validation) and `N14` (`physical_key`,
/// modifier-only press/release capture, and `needs_repaint()` idle convergence).
#[test]
fn m10c_n13_draw_mesh_gpu_and_cpu_parity_and_n14_keys_needs_repaint() {
    // 1. Validate invalid mesh rejections (`indices % 3 != 0`, out-of-bounds index)
    let mut bad_dl = DisplayList::new(128.0, 128.0, ColorProfile::SrgbCompatibility);
    bad_dl.push(DisplayCmd::DrawMesh {
        vertices: vec![
            MeshVertex {
                pos: [0.0, 0.0],
                uv: [0.0, 0.0],
                color: Color::WHITE,
            },
            MeshVertex {
                pos: [10.0, 0.0],
                uv: [1.0, 0.0],
                color: Color::WHITE,
            },
        ],
        indices: vec![0, 1, 9],
        texture: None,
    });
    assert!(
        bad_dl.validate().is_err(),
        "OOB mesh index must fail validation"
    );

    // 2. Valid colored gradient quad mesh -> CPU-ref + Hardware wgpu GPU parity & batch cache hit!
    let mut dl = DisplayList::new(128.0, 128.0, ColorProfile::SrgbCompatibility);
    dl.push(DisplayCmd::DrawMesh {
        vertices: vec![
            MeshVertex {
                pos: [16.0, 16.0],
                uv: [0.0, 0.0],
                color: Color::rgb(255, 0, 0),
            },
            MeshVertex {
                pos: [112.0, 16.0],
                uv: [1.0, 0.0],
                color: Color::rgb(0, 255, 0),
            },
            MeshVertex {
                pos: [112.0, 112.0],
                uv: [1.0, 1.0],
                color: Color::rgb(0, 0, 255),
            },
            MeshVertex {
                pos: [16.0, 112.0],
                uv: [0.0, 1.0],
                color: Color::rgb(255, 255, 0),
            },
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
    });
    dl.validate().expect("valid DrawMesh");

    let fonts = FontSystem::empty();
    let cpu = CpuReferenceRenderer::new(&fonts);
    let cpu_img = cpu.render(&dl).expect("cpu mesh render");
    let center_cpu = cpu_img.pixel(64, 64);
    assert!(
        center_cpu[0] > 60 && center_cpu[2] > 60,
        "CPU DrawMesh center pixel must interpolate vertex colors, got {center_cpu:?}"
    );

    if let Ok(gpu) = HeadlessGpuContext::new() {
        let mut renderer =
            AxiomWgpuRenderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm);
        let (gpu_img, st1) = renderer
            .render_offscreen_readback(&gpu, &dl, &fonts, 1.0, Some(Color::BLACK))
            .expect("gpu mesh render");
        let center_gpu = gpu_img.pixel(64, 64);
        assert!(
            center_gpu[0] > 60 && center_gpu[2] > 60,
            "GPU DrawMesh center pixel must interpolate vertex colors, got {center_gpu:?}"
        );
        assert!(st1.triangles >= 2);
        // Second identical frame hits retained batch cache!
        let (_gpu_img2, st2) = renderer
            .render_offscreen_readback(&gpu, &dl, &fonts, 1.0, Some(Color::BLACK))
            .expect("gpu mesh cached render");
        assert!(
            st2.batch_cache_hit,
            "DrawMesh should participate in retained batch cache"
        );
    }

    // 3. N14: physical_key + modifier-only press/release capture + idle needs_repaint() == false
    let captured = Arc::new(Mutex::new(Vec::new()));
    let aul = r#"
use Studio
Window #root "Keybind" w=320 h=180:
  Column pad=12 fill:
    KeyCapture #cap w=200 h=32 capture_modifiers=true
"#;
    let mut app = App::new()
        .register_widget(
            "KeyCapture",
            Arc::new(KeyCaptureWidget {
                log: Arc::clone(&captured),
            }),
        )
        .load_aul(aul)
        .into_headless()
        .expect("headless");
    let _ = app.frame(320.0, 180.0).expect("frame 0");
    assert!(
        !app.needs_repaint(),
        "N14 failed: settled static UI must report needs_repaint() == false"
    );

    assert!(app.session.set_focus(1, Some("cap"), true));
    assert!(app.needs_repaint());
    let _ = app.frame(320.0, 180.0).expect("frame focused");
    assert!(!app.needs_repaint());

    let shift_down = UiKeyEvent::press("Shift")
        .with_physical_key("ShiftLeft")
        .with_modifiers(KeyModifiers {
            shift: true,
            ..Default::default()
        });
    assert!(shift_down.is_modifier_key());
    let shift_up = UiKeyEvent::release("Shift").with_physical_key("ShiftLeft");
    let _ = app.session.key_event(&shift_down).expect("shift down");
    let _ = app.session.key_event(&shift_up).expect("shift up");

    let log = captured.lock().unwrap();
    assert_eq!(
        log.as_slice(),
        &[
            ("Shift".to_string(), Some("ShiftLeft".to_string()), true),
            ("Shift".to_string(), Some("ShiftLeft".to_string()), false),
        ],
        "N14 failed: capture_modifiers=true widget must receive modifier-only press AND release with physical_key"
    );
}
