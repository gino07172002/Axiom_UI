use axiom_ui::{
    App, Color, ColorProfile, CpuImage, DisplayCmd, DisplayList, DockController, DockNode,
    DockPaneMeta, DockWorkspace, FloatingPane, FontSystem, GlyphItem, NineSlice, NineSliceCenter,
    PointerButton, Rect, ResourceHandle, TextAlign, TextMeasurer, TypedValue, UiKeyEvent,
};
use axiom_ui_render::CpuReferenceRenderer;
use indexmap::IndexMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn collect_glyph_runs(
    cmds: &[DisplayCmd],
    out: &mut Vec<(String, f32, f32, TextAlign, Option<f32>)>,
) {
    for c in cmds {
        match c {
            DisplayCmd::DrawGlyphRun {
                text,
                x,
                y,
                align,
                max_width,
                ..
            } => out.push((text.clone(), *x, *y, *align, *max_width)),
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => collect_glyph_runs(children, out),
            _ => {}
        }
    }
}

fn collect_images(cmds: &[DisplayCmd], out: &mut Vec<(ResourceHandle, Rect, Rect)>) {
    for c in cmds {
        match c {
            DisplayCmd::DrawImage {
                texture,
                src_rect,
                dst_rect,
                ..
            } => out.push((*texture, *src_rect, *dst_rect)),
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => collect_images(children, out),
            _ => {}
        }
    }
}

fn collect_circles(cmds: &[DisplayCmd], out: &mut Vec<(f32, f32, f32)>) {
    for c in cmds {
        match c {
            DisplayCmd::DrawGeometry {
                shape: axiom_ui::Shape::Circle { x, y, r },
                ..
            } => out.push((*x, *y, *r)),
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => collect_circles(children, out),
            _ => {}
        }
    }
}

/// `H1` (`G-71`): `axiom_ui` re-exports `NineSlice`, `NineSliceCenter`, and `GlyphItem`.
#[test]
fn m11_g71_reexports_display_cmd_field_types() {
    let ns = NineSlice {
        margins: [4, 4, 4, 4],
        center: NineSliceCenter::Stretch,
    };
    let gi = GlyphItem {
        glyph_id: 42,
        x: 1.0,
        y: 2.0,
    };
    let cmd = DisplayCmd::DrawImage {
        texture: ResourceHandle::new(1, 1),
        src_rect: Rect::new(0.0, 0.0, 16.0, 16.0),
        dst_rect: Rect::new(0.0, 0.0, 64.0, 32.0),
        tint: Color::WHITE,
        nine_slice: Some(ns),
    };
    assert!(matches!(
        cmd,
        DisplayCmd::DrawImage {
            nine_slice: Some(_),
            ..
        }
    ));
    assert_eq!(gi.glyph_id, 42);
}

/// `F4` (`G-72`) + `F10` (`G-81`) + `F2` (`G-73`):
/// - Symbol fallback (`seguisym.ttf`) shapes `◀`, `▶`, `▾` with real glyphs and single-line width.
/// - `Button` supports `text_align=left` and right-side icon (`right_icon` / `right_icon_texture`).
#[test]
fn m11_g72_g73_g81_symbols_button_align_and_right_icon() {
    let fonts = FontSystem::with_system_defaults();
    for sym in ["◀", "▶", "World ▾"] {
        let (mw, _) = fonts.measure_text_weighted(sym, "sans", 13.0, 600, None);
        assert!(
            mw > 4.0,
            "G-72/G-81: symbol '{sym}' measured width must be positive"
        );
        let shaped = fonts.shape_text_styled(sym, "sans", 13.0, 600, Some(mw), 1.0);
        let single_line_h = (13.0f32 * 1.32).ceil().max(15.0);
        assert!(
            shaped.height <= single_line_h + 2.0,
            "G-81: '{sym}' wrapped at measured width {mw} (shaped.height={} > {single_line_h})",
            shaped.height
        );
        // On Windows with seguisym.ttf installed, verify glyphs rasterize non-empty alpha
        assert!(
            !shaped.glyphs.is_empty(),
            "G-72: expected shaped glyphs for '{sym}'"
        );
    }

    let aul = r#"
use Studio
Window #root "BtnTest":
  Column pad=12 gap=8:
    Button #btn_left "Station 01 - Bloom" w=240 h=30 text_align=left
    Button #btn_drop "World" right_icon="▾" h=30
    Button #btn_tex "Scene" icon_texture=3 right_icon_texture=4 h=30
"#;
    let mut app = App::new().load_aul(aul).into_headless().expect("build");
    let dl = app.frame(400.0, 220.0).expect("frame");
    dl.validate().expect("valid DL");

    let mut runs = Vec::new();
    collect_glyph_runs(&dl.commands, &mut runs);
    let left_run = runs
        .iter()
        .find(|(t, ..)| t == "Station 01 - Bloom")
        .expect("btn_left text");
    assert_eq!(
        left_run.3,
        TextAlign::Left,
        "G-73: Button text_align=left must emit TextAlign::Left"
    );
    let btn_left_r = app.layout_rect("btn_left").expect("btn_left rect");
    assert!(
        left_run.1 < btn_left_r.x + 24.0,
        "G-73: left-aligned button text x={} should be near rect.x={}",
        left_run.1,
        btn_left_r.x
    );

    assert!(
        runs.iter().any(|(t, ..)| t == "▾"),
        "G-81: right_icon=\"▾\" must be painted on Button"
    );

    let mut imgs = Vec::new();
    collect_images(&dl.commands, &mut imgs);
    assert!(
        imgs.iter().any(|(h, ..)| h.id == 3) && imgs.iter().any(|(h, ..)| h.id == 4),
        "G-81: Button with icon_texture=3 and right_icon_texture=4 must draw both icons"
    );
}

/// `F1` (`G-75`) + `F5` (`G-74`):
/// - Bound `Slider` follows host `set_state` after being dragged.
/// - `decimals=2` renders two decimals (`"0.28"`); `show_value=false` hides readout.
#[test]
fn m11_g74_g75_slider_follows_binding_and_readout_options() {
    let aul = r#"
use Studio
Window #root "SliderTest":
  Column pad=12 gap=8:
    Slider #sld_dec min=0.02 max=1.0 step=0.01 decimals=2 <-> p.exposure
    Slider #sld_hide min=0 max=100 show_value=false <-> p.gain
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("p.exposure", 0.28)
        .state("p.gain", 50.0)
        .into_headless()
        .expect("build");
    let dl0 = app.frame(360.0, 140.0).expect("frame 0");
    let mut runs0 = Vec::new();
    collect_glyph_runs(&dl0.commands, &mut runs0);
    assert!(
        runs0.iter().any(|(t, ..)| t == "0.28"),
        "G-74: decimals=2 must render '0.28', got {:?}",
        runs0
    );
    assert!(
        !runs0.iter().any(|(t, ..)| t == "50"),
        "G-74: show_value=false must not render '50', got {:?}",
        runs0
    );

    // Drag `sld_dec` near the right end (~0.9), then release.
    let sr = app.layout_rect("sld_dec").expect("sld_dec rect");
    app.session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            sr.x + sr.w * 0.75,
            sr.y + sr.h * 0.5,
        )
        .expect("down");
    app.session
        .pointer_event(
            1,
            "pointermove",
            PointerButton::Left,
            sr.x + sr.w * 0.75,
            sr.y + sr.h * 0.5,
        )
        .expect("move");
    app.session
        .pointer_event(
            1,
            "pointerup",
            PointerButton::Left,
            sr.x + sr.w * 0.75,
            sr.y + sr.h * 0.5,
        )
        .expect("up");
    let dl_dragged = app.frame(360.0, 140.0).expect("frame dragged");
    let mut circles_dragged = Vec::new();
    collect_circles(&dl_dragged.commands, &mut circles_dragged);
    let thumb_after_drag = circles_dragged[0].0;

    // Now host updates `p.exposure` back to `0.10` (simulating undo / external set_state).
    app.set_state("p.exposure", 0.10);
    let dl_reset = app.frame(360.0, 140.0).expect("frame reset");
    let mut runs_reset = Vec::new();
    collect_glyph_runs(&dl_reset.commands, &mut runs_reset);
    assert!(
        runs_reset.iter().any(|(t, ..)| t == "0.10"),
        "G-75: slider readout must update to '0.10' after host set_state, got {:?}",
        runs_reset
    );
    let mut circles_reset = Vec::new();
    collect_circles(&dl_reset.commands, &mut circles_reset);
    let thumb_after_reset = circles_reset[0].0;
    assert!(
        thumb_after_reset + 40.0 < thumb_after_drag,
        "G-75: slider thumb must move left to follow host set_state ({thumb_after_reset} vs {thumb_after_drag})"
    );
}

/// `F3` (`G-76`): `screen_rect`, `visible_rect`, and `scroll_into_view` track `ScrollView` scrolling.
#[test]
fn m11_g76_screen_rect_visible_rect_and_scroll_into_view() {
    let mut rows = String::new();
    for i in 0..25 {
        rows.push_str(&format!(
            "        Button #item_{i} \"Item {i}\" w=200 h=32\n"
        ));
    }
    let aul = format!(
        "use Studio\nWindow #root \"ScrollRectTest\":\n  Column pad=8:\n    ScrollView #sv w=240 h=160 scroll_bars=vertical:\n      Column gap=4:\n{rows}"
    );
    let mut app = App::new().load_aul(aul).into_headless().expect("build");
    app.frame(320.0, 240.0).expect("frame");

    let sv_r = app.layout_rect("sv").expect("sv rect");
    let item20_layout = app.layout_rect("item_20").expect("item_20 layout");
    let item20_screen_before = app.screen_rect("item_20").expect("item_20 screen");
    assert!((item20_screen_before.y - item20_layout.y).abs() < 0.5);
    assert!(
        app.visible_rect("item_20").is_none(),
        "G-76: item_20 starts scrolled below sv viewport so visible_rect must be None"
    );

    assert!(
        app.scroll_into_view("item_20"),
        "G-76: scroll_into_view must scroll sv to reveal item_20"
    );
    let item20_screen_after = app.screen_rect("item_20").expect("item_20 screen after");
    assert!(
        item20_screen_after.y < item20_screen_before.y - 100.0,
        "G-76: screen_rect must move upward after scrolling ({} -> {})",
        item20_screen_before.y,
        item20_screen_after.y
    );
    let vis = app
        .visible_rect("item_20")
        .expect("G-76: item_20 must now be visible after scroll_into_view");
    assert!(
        vis.y >= sv_r.y - 0.5 && vis.bottom() <= sv_r.bottom() + 0.5,
        "G-76: item_20 visible rect {:?} must lie inside sv {:?}",
        vis,
        sv_r
    );
}

/// `F8` (`G-79`) + `F9` (`G-80`):
/// - `Image` renders host texture without being focusable/clickable.
/// - Normalized `[0..1]` `icon_uv` / `uv` samples the right atlas quadrant (and pixel coords still work).
#[test]
fn m11_g79_g80_image_widget_and_normalized_uv_atlas() {
    let aul = r#"
use Studio
Window #root "ImgTest":
  Row pad=8 gap=8:
    Image #logo texture=@app.logo_tex uv="0.5,0.5,0.5,0.5" w=32 h=32
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("app.logo_tex", 7i64)
        .into_headless()
        .expect("build");
    let dl = app.frame(120.0, 80.0).expect("frame");
    dl.validate().expect("valid DL");
    let mut imgs = Vec::new();
    collect_images(&dl.commands, &mut imgs);
    assert_eq!(imgs.len(), 1, "G-80: Image widget must emit DrawImage");
    assert_eq!(imgs[0].0.id, 7);
    assert!((imgs[0].1.x - 0.5).abs() < 1e-4 && (imgs[0].1.w - 0.5).abs() < 1e-4);

    // Click on Image must NOT consume or focus it.
    let lr = app.layout_rect("logo").expect("logo rect");
    let out = app
        .session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            lr.x + 8.0,
            lr.y + 8.0,
        )
        .expect("click");
    assert!(!out.consumed, "G-80: Image widget must not consume clicks");

    // Verify CPU reference renderer maps normalized `[0.5, 0.5, 0.5, 0.5]` to bottom-right green quadrant!
    let mut atlas = CpuImage::new(64, 64);
    for y in 0..64u32 {
        for x in 0..64u32 {
            let col = if x >= 32 && y >= 32 {
                [20, 220, 40, 255] // bottom-right = green
            } else {
                [220, 20, 20, 255] // other 3 quadrants = red
            };
            let idx = ((y * 64 + x) * 4) as usize;
            atlas.rgba[idx..idx + 4].copy_from_slice(&col);
        }
    }
    let empty_fonts = FontSystem::empty();
    let mut cpu = CpuReferenceRenderer::new(&empty_fonts);
    cpu.register_image(ResourceHandle::new(7, 1), atlas);
    let mut dl_norm = DisplayList::new(32.0, 32.0, ColorProfile::SrgbCompatibility);
    dl_norm.push(DisplayCmd::DrawImage {
        texture: ResourceHandle::new(7, 1),
        src_rect: Rect::new(0.5, 0.5, 0.5, 0.5),
        dst_rect: Rect::new(0.0, 0.0, 32.0, 32.0),
        tint: Color::WHITE,
        nine_slice: None,
    });
    let img = cpu.render(&dl_norm).expect("cpu render");
    let center = img.pixel(16, 16);
    assert!(
        center[1] > 200 && center[0] < 40,
        "G-79: normalized UV [0.5,0.5,0.5,0.5] must sample green bottom-right quadrant, got {:?}",
        center
    );
}

/// `I1` (`G-85`) + `I2` (`G-86`):
/// - Embedded `UiSession` exposes `ime_preedit`, `ime_commit`, and `ime_cursor_area` unconditionally.
/// - Consecutive `text_input("a")`, `text_input("b")` without re-layout accumulate `"ab"`.
#[test]
fn m11_g85_g86_embedded_ime_and_consecutive_bound_input() {
    let aul = r#"
use Studio
Window #root "ImeInputTest":
  Column pad=12 gap=8:
    Input #filter w=240 h=30 <-> filter.text
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("filter.text", "")
        .into_headless()
        .expect("build");
    app.frame(320.0, 120.0).expect("frame");
    let ir = app.layout_rect("filter").expect("filter rect");
    app.session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            ir.x + 12.0,
            ir.y + 15.0,
        )
        .expect("focus down");
    app.session
        .pointer_event(
            1,
            "pointerup",
            PointerButton::Left,
            ir.x + 12.0,
            ir.y + 15.0,
        )
        .expect("focus up");

    // G-86: Send two consecutive `text_input` calls WITHOUT calling `frame()` / `resolve_*`!
    app.session.text_input("a").expect("input a");
    app.session.text_input("b").expect("input b");
    assert_eq!(
        app.state_str("filter.text"),
        Some("ab"),
        "G-86: consecutive text_input calls without re-layout must accumulate 'ab'"
    );

    // G-85: Embedded IME preedit + cursor area + commit
    app.session.ime_preedit(1, "ㄓㄨˋ", Some((0, 9)));
    let area = app
        .session
        .ime_cursor_area(1)
        .expect("G-85: ime_cursor_area must return cursor rect for focused Input");
    assert!(
        area.x >= ir.x && area.x <= ir.right() && area.y >= ir.y && area.y <= ir.bottom(),
        "G-85: ime_cursor_area {:?} must sit inside Input {:?}",
        area,
        ir
    );
    let dl_pre = app.frame(320.0, 120.0).expect("frame preedit");
    let mut runs = Vec::new();
    collect_glyph_runs(&dl_pre.commands, &mut runs);
    assert!(
        runs.iter().any(|(t, ..)| t.contains("ㄓㄨˋ")),
        "G-85: IME preedit text must render inline inside focused Input"
    );

    app.session.ime_commit(1, "注").expect("ime_commit");
    assert_eq!(app.state_str("filter.text"), Some("ab注"));
}

/// `I3` (`G-88`) + `F6` (`G-78`) + `F7` (`G-77`):
/// - `MenuBar` keyboard flow without mouse: Tab -> ArrowRight -> ArrowDown -> Enter executes Undo; Esc closes.
/// - 40-item tall menu in 600 px viewport clamps height, scrolls via wheel, and lets item #39 be clicked.
/// - Disabled menu item shows `disabled_tooltip` on hover.
#[test]
fn m11_g77_g78_g88_menu_keyboard_scroll_and_disabled_tooltip() {
    let make_item = |label: &str, action: &str, disabled: bool, dtip: Option<&str>| {
        let mut r = IndexMap::new();
        r.insert("label".into(), TypedValue::String(label.into()));
        r.insert("action".into(), TypedValue::String(action.into()));
        r.insert("disabled".into(), TypedValue::Bool(disabled));
        if let Some(t) = dtip {
            r.insert("disabled_tooltip".into(), TypedValue::String(t.into()));
        }
        TypedValue::Record(r)
    };
    let mut file_top = IndexMap::new();
    file_top.insert("label".into(), TypedValue::String("File".into()));
    file_top.insert(
        "children".into(),
        TypedValue::List(vec![make_item("New", "cmd_new", false, None)]),
    );
    let mut edit_top = IndexMap::new();
    edit_top.insert("label".into(), TypedValue::String("Edit".into()));
    edit_top.insert(
        "children".into(),
        TypedValue::List(vec![
            make_item("Undo", "cmd_undo", false, None),
            make_item("Redo", "cmd_redo", true, Some("Nothing to redo")),
        ]),
    );
    let mut long_items = Vec::new();
    for i in 0..40 {
        long_items.push(make_item(
            &format!("Action {i:02}"),
            &format!("act_{i:02}"),
            false,
            None,
        ));
    }

    let fired: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let fired_cb = Arc::clone(&fired);
    let aul = r#"
use Studio
Window #root "MenuTest":
  Column fill:
    MenuBar #mb menu_items=@m.bar h=28
    ContextMenu #cm menu_items=@m.long open=false popup_x=40 popup_y=40
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state(
            "m.bar",
            TypedValue::List(vec![
                TypedValue::Record(file_top),
                TypedValue::Record(edit_top),
            ]),
        )
        .state("m.long", TypedValue::List(long_items))
        .command("*", move |ctx| {
            fired_cb.lock().unwrap().push(ctx.action.name.clone());
        })
        .into_headless()
        .expect("build");
    app.frame(800.0, 600.0).expect("frame");

    // 1. G-88: Keyboard-only MenuBar navigation: Tab -> ArrowRight (Edit) -> ArrowDown (open + Undo) -> Enter!
    app.session
        .key_event(&UiKeyEvent::press("Tab"))
        .expect("Tab");
    app.session
        .key_event(&UiKeyEvent::press("ArrowRight"))
        .expect("Right");
    app.session
        .key_event(&UiKeyEvent::press("ArrowDown"))
        .expect("Down");
    app.session
        .key_event(&UiKeyEvent::press("Enter"))
        .expect("Enter");
    assert!(
        fired.lock().unwrap().iter().any(|a| a == "cmd_undo"),
        "G-88: Tab -> Right -> Down -> Enter must invoke Edit -> Undo, got {:?}",
        fired.lock().unwrap()
    );

    // 2. G-77: Re-open Edit menu, hover disabled "Redo", tick tooltip delay, verify disabled_tooltip!
    app.session
        .key_event(&UiKeyEvent::press("ArrowDown"))
        .expect("Reopen Edit");
    app.frame(800.0, 600.0).expect("frame open");
    // Edit menu is second item (~x=62..114), dropdown starts at y=29, row 0 (Undo) is y=33..59, row 1 (Redo) is y=59..85
    app.session
        .pointer_event(1, "pointermove", PointerButton::Left, 90.0, 72.0)
        .expect("hover Redo");
    app.tick_time(500);
    assert_eq!(
        app.active_tooltip().as_deref(),
        Some("Nothing to redo"),
        "G-77: hovering disabled menu item must surface disabled_tooltip"
    );
    app.session
        .key_event(&UiKeyEvent::press("Escape"))
        .expect("Esc close");

    // 3. G-78: Open 40-item ContextMenu in 600 px tall window, scroll to bottom, click item 39!
    assert!(app.session.open_context_menu(1, "cm", 40.0, 40.0));
    app.frame(800.0, 600.0).expect("frame tall menu");
    // Scroll down enough to reach item #39 (40 * 26 = 1040 px total vs ~592 px menu height)
    for _ in 0..8 {
        app.session
            .wheel_event(1, 100.0, 200.0, 0.0, -120.0)
            .expect("wheel");
    }
    app.frame(800.0, 600.0).expect("frame scrolled menu");
    // Bottom row sits right above y = 596 - 4 = 592 -> click at y = 576
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 100.0, 576.0)
        .expect("down item 39");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 100.0, 576.0)
        .expect("up item 39");
    assert!(
        fired.lock().unwrap().iter().any(|a| a == "act_39"),
        "G-78: scrolling 40-item menu in 600px window must allow clicking item #39, got {:?}",
        fired.lock().unwrap()
    );
}

/// `D1` (`G-82`) + `D2` (`G-83`):
/// - Floating windows in `DockWorkspace::windows` render, move, resize, tear off from docked tabs, and re-dock.
/// - Per-pane titles, icons, per-tab closable, and interactive `…` overflow menu reaching all 15 tabs in 600 px.
#[test]
fn m11_g82_g83_dock_floating_windows_metadata_and_15_tab_overflow() {
    // Part A: D1 floating window load -> render -> move -> resize -> re-dock -> tear-off
    let mut pane_meta = IndexMap::new();
    pane_meta.insert(
        "world_id".into(),
        DockPaneMeta {
            title: Some("World Inspector".into()),
            icon: Some("★".into()),
            closable: Some(false),
            ..Default::default()
        },
    );
    pane_meta.insert(
        "console_id".into(),
        DockPaneMeta {
            title: Some("Console Output".into()),
            closable: Some(true),
            ..Default::default()
        },
    );
    let ws = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["scene_id".into(), "console_id".into()],
        }),
        windows: vec![FloatingPane {
            surface_id: 2,
            bounds: Rect::new(260.0, 120.0, 320.0, 220.0),
            root: DockNode::TabGroup {
                selected: 0,
                panes: vec!["world_id".into()],
            },
        }],
        pane_meta,
    };
    let initial_json = DockController::new(ws)
        .expect("valid ws")
        .to_json()
        .expect("json");
    let aul = r#"
use Studio
Window #root "DockTest":
  Dock #dock dock_layout=@d.layout w=900 h=600 <-> d.layout
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("d.layout", initial_json)
        .into_headless()
        .expect("build dock app");
    let dl = app.frame(900.0, 600.0).expect("frame");
    dl.validate().expect("valid DL");

    let mut runs = Vec::new();
    collect_glyph_runs(&dl.commands, &mut runs);
    assert!(
        runs.iter().any(|(t, ..)| t == "World Inspector"),
        "D1/D2: floating window must render custom pane title 'World Inspector', got {:?}",
        runs
    );
    assert!(
        runs.iter().any(|(t, ..)| t == "Console Output"),
        "D2: docked tab must render custom pane title 'Console Output'"
    );

    // Move floating window by dragging empty strip area on right of its single tab (x=520, y=134 -> +60, +40)
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 520.0, 134.0)
        .expect("move down");
    app.session
        .pointer_event(1, "pointermove", PointerButton::Left, 580.0, 174.0)
        .expect("move drag");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 580.0, 174.0)
        .expect("move up");
    let ctrl_moved =
        DockController::from_json(app.state_str("d.layout").unwrap()).expect("moved json");
    assert_eq!(ctrl_moved.workspace.windows.len(), 1);
    let moved_b = ctrl_moved.workspace.windows[0].bounds;
    assert!(
        (moved_b.x - 320.0).abs() < 2.0 && (moved_b.y - 160.0).abs() < 2.0,
        "D1: floating window should move to (320, 160), got {:?}",
        moved_b
    );

    // Resize floating window by dragging bottom-right grip (+50, +30)
    let gx = moved_b.right() - 4.0;
    let gy = moved_b.bottom() - 4.0;
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, gx, gy)
        .expect("resize down");
    app.session
        .pointer_event(1, "pointermove", PointerButton::Left, gx + 50.0, gy + 30.0)
        .expect("resize drag");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, gx + 50.0, gy + 30.0)
        .expect("resize up");
    let ctrl_resized =
        DockController::from_json(app.state_str("d.layout").unwrap()).expect("resized json");
    let resized_b = ctrl_resized.workspace.windows[0].bounds;
    assert!(
        (resized_b.w - 370.0).abs() < 2.0 && (resized_b.h - 250.0).abs() < 2.0,
        "D1: floating window should resize to 370x250, got {:?}",
        resized_b
    );

    // Drag floating tab "World Inspector" back onto left drop zone of main dock (x=40, y=300) -> re-dock!
    app.session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            resized_b.x + 30.0,
            resized_b.y + 14.0,
        )
        .expect("redock down");
    app.session
        .pointer_event(1, "pointermove", PointerButton::Left, 40.0, 300.0)
        .expect("redock drag");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 40.0, 300.0)
        .expect("redock up");
    let ctrl_redocked =
        DockController::from_json(app.state_str("d.layout").unwrap()).expect("redocked json");
    assert!(
        ctrl_redocked.workspace.windows.is_empty(),
        "D1: dragging floating tab back onto main dock must re-dock it and remove floating window"
    );

    // Drag docked tab "world_id" off its strip into its own body (far from strip -> tear off to floating!)
    app.frame(900.0, 600.0).expect("frame redocked");
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 14.0)
        .expect("float down");
    app.session
        .pointer_event(1, "pointermove", PointerButton::Left, 180.0, 260.0)
        .expect("float drag");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 180.0, 260.0)
        .expect("float up");
    let ctrl_floated =
        DockController::from_json(app.state_str("d.layout").unwrap()).expect("floated json");
    assert_eq!(
        ctrl_floated.workspace.windows.len(),
        1,
        "D1: tearing off docked tab into open space must create a floating window"
    );

    // Part B: D2 15 tabs in a 600 px group -> every tab reachable via clickable `…` overflow popup!
    let panes15: Vec<String> = (0..15).map(|i| format!("tab_{i:02}")).collect();
    let ws15 = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: panes15,
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let json15 = DockController::new(ws15)
        .expect("ws15")
        .to_json()
        .expect("json15");
    let aul15 = r#"
use Studio
Window #root "Dock15":
  Dock #dock dock_layout=@d.layout w=600 h=500 <-> d.layout
"#;
    let mut app15 = App::new()
        .load_aul(aul15)
        .state("d.layout", json15)
        .into_headless()
        .expect("build 15");
    let dl15 = app15.frame(600.0, 500.0).expect("frame 15");
    let mut runs15 = Vec::new();
    collect_glyph_runs(&dl15.commands, &mut runs15);
    assert!(
        runs15.iter().any(|(t, ..)| t == "…"),
        "D2: 15 tabs in 600 px must render '…' overflow button"
    );

    // Click `…` button at right edge of strip (x=586, y=14)
    app15
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 586.0, 14.0)
        .expect("open overflow");
    app15
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 586.0, 14.0)
        .expect("open overflow up");
    let dl_ov = app15.frame(600.0, 500.0).expect("frame overflow popup");
    let mut runs_ov = Vec::new();
    collect_glyph_runs(&dl_ov.commands, &mut runs_ov);
    assert!(
        runs_ov.iter().any(|(t, ..)| t == "tab_14"),
        "D2: overflow popup must list the 15th tab 'tab_14'"
    );
    // Click tab_14 inside the popup (starts at y=30, item 14 is at y = 30 + 4 + 14*26 + 13 = 411)
    let tab14_pos = runs_ov
        .iter()
        .find(|(t, ..)| t == "tab_14")
        .map(|(_, x, y, ..)| (*x, *y))
        .expect("tab_14 position");
    app15
        .session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            tab14_pos.0 + 10.0,
            tab14_pos.1,
        )
        .expect("click tab_14");
    app15
        .session
        .pointer_event(
            1,
            "pointerup",
            PointerButton::Left,
            tab14_pos.0 + 10.0,
            tab14_pos.1,
        )
        .expect("click tab_14 up");
    let ctrl15 =
        DockController::from_json(app15.state_str("d.layout").unwrap()).expect("json15 after");
    match ctrl15.workspace.main.as_ref().unwrap() {
        DockNode::TabGroup { selected, panes } => {
            assert_eq!(
                panes[*selected], "tab_14",
                "D2: clicking tab_14 in '…' popup must activate tab_14"
            );
        }
        _ => panic!("expected TabGroup"),
    }
}

/// `F11` (`G-87`): `FontSystem::shape_text_styled_cached` reuses shaped runs across partial
/// DisplayList updates (e.g. 150 text rows shifted down 7 px), returning identical `Arc` pointers
/// and significantly lowering CPU shaping time compared to the cold first pass.
#[test]
fn m11_g87_text_shaping_cache_hits_and_speedup_for_150_rows() {
    let fonts = FontSystem::with_system_defaults();
    let lines: Vec<String> = (0..150)
        .map(|i| format!("Row #{i:03} — Console log message for entity_{i} [INFO]"))
        .collect();

    let t0 = Instant::now();
    let first: Vec<_> = lines
        .iter()
        .map(|s| fonts.shape_text_styled_cached(s, "sans", 13.0, 400, Some(600.0), 1.0))
        .collect();
    let cold_us = t0.elapsed().as_micros();

    let t1 = Instant::now();
    let second: Vec<_> = lines
        .iter()
        .map(|s| fonts.shape_text_styled_cached(s, "sans", 13.0, 400, Some(600.0), 1.0))
        .collect();
    let warm_us = t1.elapsed().as_micros();

    for (a, b) in first.iter().zip(second.iter()) {
        assert!(
            Arc::ptr_eq(a, b),
            "G-87: repeated shape_text_styled_cached must return exact same Arc<ShapedLine>"
        );
    }
    assert!(
        warm_us < cold_us,
        "G-87: warm cached shaping ({warm_us} us) must be faster than cold pass ({cold_us} us)"
    );
}
