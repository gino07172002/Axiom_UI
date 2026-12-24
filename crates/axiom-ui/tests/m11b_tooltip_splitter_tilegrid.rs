use axiom_ui::{
    build_tooltip_display_list, App, ColorProfile, DisplayCmd, DragDropEvent, FontSystem,
    PointerButton, Rect, TooltipOverlay, TypedValue,
};
use indexmap::IndexMap;
use std::sync::{Arc, Mutex};

fn collect_glyph_texts(cmds: &[DisplayCmd], out: &mut Vec<String>) {
    for c in cmds {
        match c {
            DisplayCmd::DrawGlyphRun { text, .. } => out.push(text.clone()),
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => collect_glyph_texts(children, out),
            _ => {}
        }
    }
}

fn collect_rects(cmds: &[DisplayCmd], out: &mut Vec<Rect>) {
    for c in cmds {
        match c {
            DisplayCmd::DrawGeometry {
                shape: axiom_ui::Shape::Rect { x, y, w, h, .. },
                ..
            } => out.push(Rect::new(*x, *y, *w, *h)),
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => collect_rects(children, out),
            _ => {}
        }
    }
}

fn count_images(cmds: &[DisplayCmd]) -> usize {
    let mut n = 0;
    for c in cmds {
        match c {
            DisplayCmd::DrawImage { .. } => n += 1,
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => n += count_images(children),
            _ => {}
        }
    }
    n
}

/// `A1` (`G-100`, `G-84`):
/// - Long 350+ char tooltip auto-wraps to `tooltip_max_width` (default 360 px) without manual newlines.
/// - Clipped panel session can suppress in-panel draw and hand `TooltipOverlay` to a full-window
///   overlay session so tooltips draw cleanly beyond the panel's bounds.
#[test]
fn m11b_a1_g100_tooltip_auto_wraps_and_exceeds_panel_session() {
    let long_tip = "This profiler timing breakdown measures CPU frame preparation, command encoding, \
                    GPU render-pass timestamps, shadow map generation, post-processing bloom passes, \
                    and UI overlay compositing across the last 120 frames so you can pinpoint exact \
                    per-stage bottlenecks without manually inserting line breaks anywhere in the string.";
    assert!(long_tip.len() > 300);

    let panel_aul = format!(
        r#"
use Studio
Window #root "Profiler":
  Column pad=8:
    Button #btn_info "Frame Scope" w=140 h=28 tooltip="{long_tip}" tooltip_delay_ms=100
"#
    );
    let mut panel = App::new()
        .load_aul(panel_aul)
        .into_headless()
        .expect("panel");
    panel.frame(400.0, 140.0).expect("panel frame");

    let br = panel.layout_rect("btn_info").expect("btn rect");
    panel
        .session
        .pointer_event(
            1,
            "pointermove",
            PointerButton::Left,
            br.x + 20.0,
            br.y + 14.0,
        )
        .expect("hover");
    panel.tick_time(200);

    // 1. In-panel wrapped draw: must wrap into multiple visual lines with bounded width <= 384 px
    let dl_wrapped = panel.frame(400.0, 140.0).expect("frame wrapped");
    dl_wrapped.validate().expect("valid DL");
    let mut texts = Vec::new();
    collect_glyph_texts(&dl_wrapped.commands, &mut texts);
    let tip_lines: Vec<&String> = texts
        .iter()
        .filter(|t| t.as_str() != "Frame Scope" && t.as_str() != "Profiler")
        .collect();
    assert!(
        tip_lines.len() >= 4,
        "A1/G-100: 320-char tooltip must auto-wrap into >= 4 lines, got {:?}",
        tip_lines
    );
    let rejoined = tip_lines
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        rejoined.contains("bottlenecks") && rejoined.contains("string."),
        "A1/G-100: wrapped lines must preserve full tooltip text, got: {rejoined}"
    );

    // 2. Cross-session unclipped overlay: suppress in tiny 400x140 panel, draw on 1280x720 window overlay!
    panel.set_suppress_tooltip_overlay(true);
    let dl_suppressed = panel.frame(400.0, 140.0).expect("frame suppressed");
    let mut sup_texts = Vec::new();
    collect_glyph_texts(&dl_suppressed.commands, &mut sup_texts);
    assert!(
        !sup_texts.iter().any(|t| t.contains("bottlenecks")),
        "A1/G-84: suppressed panel must not paint clipped duplicate tooltip"
    );

    let mut ov: TooltipOverlay = panel
        .active_tooltip_overlay()
        .expect("A1/G-84: panel must expose active TooltipOverlay");
    // Translate from panel local coords (panel sits at window (600, 560)) into full window coords
    ov.pointer_pos[0] += 600.0;
    ov.pointer_pos[1] += 560.0;

    let overlay_aul = r#"
use Studio
Overlay #root:
  Panel #bg pointer_events=none fill
"#;
    let mut host_overlay = App::new()
        .load_aul(overlay_aul)
        .into_headless()
        .expect("overlay");
    host_overlay.set_external_tooltip(Some(ov.clone()));
    let dl_win = host_overlay.frame(1280.0, 720.0).expect("overlay frame");
    dl_win.validate().expect("valid overlay DL");
    let mut win_texts = Vec::new();
    collect_glyph_texts(&dl_win.commands, &mut win_texts);
    assert!(
        win_texts.iter().any(|t| t.contains("bottlenecks")),
        "A1/G-84: full-window overlay session must paint the forwarded wrapped tooltip"
    );

    // 3. Standalone helper `build_tooltip_display_list` also wraps cleanly
    let fonts = FontSystem::with_system_defaults();
    let dl_helper = build_tooltip_display_list(
        &ov.text,
        ov.pointer_pos,
        Rect::new(0.0, 0.0, 1280.0, 720.0),
        "Studio",
        Some(320.0),
        ColorProfile::SrgbCompatibility,
        &fonts,
    );
    dl_helper.validate().expect("valid helper DL");
    let mut helper_rects = Vec::new();
    collect_rects(&dl_helper.commands, &mut helper_rects);
    assert!(
        helper_rects[0].w <= 350.0 && helper_rects[0].h >= 80.0,
        "A1/G-100: helper tooltip box should wrap to <= 350 px wide and >= 80 px tall, got {:?}",
        helper_rects[0]
    );
}

/// `A2` (`G-101`):
/// - `Splitter` in pixel mode (`unit="px"` / `invert=true`) moves each bound column by the exact
///   dragged pixel delta (`60 px`), and column widths stay constant when the window resizes.
/// - `Splitter` in ratio mode divides by its actual parent container width (not hardcoded 1200 px).
#[test]
fn m11b_a2_g101_splitter_pixel_positions_and_actual_container_ratio() {
    let aul = r#"
use Studio
Window #root "AssetsSplit":
  Row #container fill:
    Panel #col1 w=@s.c1 h=100%
    Splitter #sp1 unit="px" min=80 max=500 w=6 h=100% <-> s.c1
    Panel #col2 w=@s.c2 h=100%
    Splitter #sp2 unit="px" min=80 max=500 w=6 h=100% <-> s.c2
    Panel #center fill
    Splitter #sp3 unit="px" invert=true min=80 max=500 w=6 h=100% <-> s.c3
    Panel #col3 w=@s.c3 h=100%
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("s.c1", 200.0)
        .state("s.c2", 180.0)
        .state("s.c3", 220.0)
        .into_headless()
        .expect("build");
    app.frame(1200.0, 600.0).expect("frame 1200");

    // Drag sp1 right by +60 px -> c1 becomes 260 px
    let sp1 = app.layout_rect("sp1").expect("sp1");
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, sp1.x + 3.0, 100.0)
        .expect("down sp1");
    app.session
        .pointer_event(1, "pointermove", PointerButton::Left, sp1.x + 63.0, 100.0)
        .expect("move sp1");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, sp1.x + 63.0, 100.0)
        .expect("up sp1");
    app.frame(1200.0, 600.0).expect("frame after sp1");
    assert!(
        (app.state_f64("s.c1").unwrap() - 260.0).abs() < 0.5,
        "A2/G-101: sp1 dragged +60 px must set c1=260, got {:?}",
        app.state_f64("s.c1")
    );

    // Drag sp2 left by -60 px -> c2 becomes 120 px
    let sp2 = app.layout_rect("sp2").expect("sp2");
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, sp2.x + 3.0, 100.0)
        .expect("down sp2");
    app.session
        .pointer_event(1, "pointermove", PointerButton::Left, sp2.x - 57.0, 100.0)
        .expect("move sp2");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, sp2.x - 57.0, 100.0)
        .expect("up sp2");
    app.frame(1200.0, 600.0).expect("frame after sp2");
    assert!(
        (app.state_f64("s.c2").unwrap() - 120.0).abs() < 0.5,
        "A2/G-101: sp2 dragged -60 px must set c2=120, got {:?}",
        app.state_f64("s.c2")
    );

    // Drag sp3 (invert=true) left by -60 px -> right sidebar c3 widens to 280 px
    let sp3 = app.layout_rect("sp3").expect("sp3");
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, sp3.x + 3.0, 100.0)
        .expect("down sp3");
    app.session
        .pointer_event(1, "pointermove", PointerButton::Left, sp3.x - 57.0, 100.0)
        .expect("move sp3");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, sp3.x - 57.0, 100.0)
        .expect("up sp3");
    app.frame(1200.0, 600.0).expect("frame after sp3");
    assert!(
        (app.state_f64("s.c3").unwrap() - 280.0).abs() < 0.5,
        "A2/G-101: inverted sp3 dragged -60 px must set c3=280, got {:?}",
        app.state_f64("s.c3")
    );

    // Resize window to 1600 px: fixed pixel columns stay 260, 120, 280; center fill grows by +400 px!
    let center_before = app.layout_rect("center").expect("center before").w;
    app.frame(1600.0, 600.0).expect("frame 1600");
    assert!((app.layout_rect("col1").unwrap().w - 260.0).abs() < 1.0);
    assert!((app.layout_rect("col2").unwrap().w - 120.0).abs() < 1.0);
    assert!((app.layout_rect("col3").unwrap().w - 280.0).abs() < 1.0);
    let center_after = app.layout_rect("center").expect("center after").w;
    assert!(
        ((center_after - center_before) - 400.0).abs() < 1.0,
        "A2/G-101: center fill column must absorb +400 px window resize ({center_before} -> {center_after})"
    );

    // Ratio mode inside a 600 px container: dragging to x=300 must write 0.50 (not 300/1200=0.25!)
    let ratio_aul = r#"
use Studio
Window #root "RatioSplit":
  Row #box w=600 h=200:
    Panel #left w=200 h=100%
    Splitter #sp w=6 h=100% <-> s.ratio
    Panel #right fill
"#;
    let mut rapp = App::new()
        .load_aul(ratio_aul)
        .state("s.ratio", 0.33)
        .into_headless()
        .expect("ratio build");
    rapp.frame(600.0, 200.0).expect("ratio frame");
    let sp = rapp.layout_rect("sp").expect("sp");
    rapp.session
        .pointer_event(1, "pointerdown", PointerButton::Left, sp.x + 3.0, 50.0)
        .expect("down");
    rapp.session
        .pointer_event(1, "pointermove", PointerButton::Left, 300.0, 50.0)
        .expect("move");
    rapp.session
        .pointer_event(1, "pointerup", PointerButton::Left, 300.0, 50.0)
        .expect("up");
    assert!(
        (rapp.state_f64("s.ratio").unwrap() - 0.5).abs() < 0.02,
        "A2/G-101: ratio mode in 600 px container at x=300 must write 0.50, got {:?}",
        rapp.state_f64("s.ratio")
    );
}

/// `A3` (`G-102`):
/// - Virtualized `TileGrid` with 600 items renders ONLY visible tiles (`<= 35` images, not 600).
/// - Supports select, double-click activate, right-click context, wheel scroll, and dragging a
///   tile OUTSIDE the panel session (`DropExternal`) + delivering it into another target session!
#[test]
fn m11b_a3_g102_virtualized_tilegrid_600_items_and_drag_out_of_panel() {
    let items: Vec<TypedValue> = (0..600)
        .map(|i| {
            let mut r = IndexMap::new();
            r.insert("id".into(), TypedValue::String(format!("asset_{i:03}")));
            r.insert("label".into(), TypedValue::String(format!("Mesh {i:03}")));
            r.insert("icon_texture".into(), TypedValue::Int(10 + (i % 4) as i64));
            r.insert("badge".into(), TypedValue::String("GLB".into()));
            r.insert("drag_type".into(), TypedValue::String("asset".into()));
            r.insert(
                "drag_payload".into(),
                TypedValue::String(format!("meshes/asset_{i:03}.glb")),
            );
            TypedValue::Record(r)
        })
        .collect();

    let actions: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let actions_cb = Arc::clone(&actions);
    let panel_aul = r#"
use Studio
Window #root "Assets":
  TileGrid #grid @assets.items tile_w=96 tile_h=108 gap=8 <-> assets.selected fill
"#;
    let mut panel = App::new()
        .load_aul(panel_aul)
        .state("assets.items", TypedValue::List(items))
        .state("assets.selected", "")
        .command("*", move |ctx| {
            actions_cb.lock().unwrap().push(format!(
                "{}:{}",
                ctx.action.name,
                ctx.action.args.join(",")
            ));
        })
        .into_headless()
        .expect("build tilegrid");

    // 1. Virtualization: 600 items in 600x400 viewport must emit ONLY visible tiles (<< 600)
    let dl0 = panel.frame(600.0, 400.0).expect("frame 0");
    dl0.validate().expect("valid DL");
    let visible_imgs_0 = count_images(&dl0.commands);
    assert!(
        visible_imgs_0 > 0 && visible_imgs_0 <= 35,
        "A3/G-102: 600-item TileGrid in 600x400 must virtualize (expected <= 35 images, got {visible_imgs_0})"
    );

    // 2. Scroll down -> different tiles render, still O(visible)!
    for _ in 0..5 {
        panel
            .session
            .wheel_event(1, 200.0, 200.0, 0.0, -240.0)
            .expect("wheel");
    }
    let dl_scrolled = panel.frame(600.0, 400.0).expect("frame scrolled");
    let visible_imgs_scrolled = count_images(&dl_scrolled.commands);
    assert!(
        visible_imgs_scrolled > 0 && visible_imgs_scrolled <= 35,
        "A3/G-102: scrolled TileGrid must stay virtualized (got {visible_imgs_scrolled})"
    );
    let mut scrolled_texts = Vec::new();
    collect_glyph_texts(&dl_scrolled.commands, &mut scrolled_texts);
    assert!(
        !scrolled_texts.iter().any(|t| t == "Mesh 000"),
        "A3/G-102: Mesh 000 should be scrolled out of view"
    );

    // Scroll back to top for interaction + drag-out tests
    panel.session.scroll_to(1, "grid", 0.0, 0.0);
    panel.frame(600.0, 400.0).expect("frame top");

    // 3. Single click selects asset_000; double-click activates; right-click emits tile_context!
    panel
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 48.0, 48.0)
        .expect("click1 down");
    panel
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 48.0, 48.0)
        .expect("click1 up");
    assert_eq!(panel.state_str("assets.selected"), Some("asset_000"));

    // Second click quickly -> doubleclick
    panel
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 48.0, 48.0)
        .expect("click2 down");
    panel
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 48.0, 48.0)
        .expect("click2 up");
    assert!(
        actions
            .lock()
            .unwrap()
            .iter()
            .any(|a| a == "tile_activate:asset_000"),
        "A3/G-102: double-click must emit tile_activate:asset_000, got {:?}",
        actions.lock().unwrap()
    );

    // Right-click on tile #1 (x=150, y=48) -> emits tile_context:asset_001
    panel
        .session
        .pointer_event(1, "pointerdown", PointerButton::Right, 150.0, 48.0)
        .expect("rclick down");
    panel
        .session
        .pointer_event(1, "pointerup", PointerButton::Right, 150.0, 48.0)
        .expect("rclick up");
    assert!(
        actions
            .lock()
            .unwrap()
            .iter()
            .any(|a| a == "tile_context:asset_001"),
        "A3/G-102: right-click must emit tile_context:asset_001, got {:?}",
        actions.lock().unwrap()
    );

    // 4. Drag tile #0 OUTSIDE the 600x400 panel session to (750, 200) -> host receives DropExternal!
    panel
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 48.0, 48.0)
        .expect("drag down");
    let move_out = panel
        .session
        .pointer_event(1, "pointermove", PointerButton::Left, 750.0, 200.0)
        .expect("drag outside");
    assert!(
        move_out
            .drag_drop_events
            .iter()
            .any(|e| matches!(e, DragDropEvent::DragStart { payload, .. } if payload.data == "meshes/asset_000.glb")),
        "A3/G-102: dragging tile must emit DragStart with asset payload"
    );
    let up_out = panel
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 750.0, 200.0)
        .expect("drop outside");
    let ext_payload = up_out
        .drag_drop_events
        .iter()
        .find_map(|e| match e {
            DragDropEvent::DropExternal { payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .expect("A3/G-102: releasing tile outside panel viewport must emit DropExternal to host");
    assert_eq!(ext_payload.kind, "asset");
    assert_eq!(ext_payload.data, "meshes/asset_000.glb");

    // 5. Host forwards the external drag payload to a SECOND session (Inspector drop target)!
    let target_drops: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let target_drops_cb = Arc::clone(&target_drops);
    let inspector_aul = r#"
use Studio
Window #root "Inspector":
  Column pad=12:
    Panel #mesh_slot w=220 h=60 drop_accept="asset" bg=#222834 -> assign_mesh
"#;
    let mut inspector = App::new()
        .load_aul(inspector_aul)
        .command("*", move |ctx| {
            target_drops_cb.lock().unwrap().push(format!(
                "{}:{}",
                ctx.action.name,
                ctx.action.args.join(",")
            ));
        })
        .into_headless()
        .expect("build inspector");
    inspector.frame(300.0, 200.0).expect("inspector frame");
    let slot_r = inspector.layout_rect("mesh_slot").expect("slot rect");

    let over_out = inspector.external_drag_over(&ext_payload, slot_r.x + 20.0, slot_r.y + 20.0);
    assert!(
        over_out
            .drag_drop_events
            .iter()
            .any(|e| matches!(e, DragDropEvent::DragOver { accepted: true, target_id: Some(t), .. } if t == "mesh_slot")),
        "A3/G-102: target session external_drag_over must accept matching asset payload"
    );
    let drop_out = inspector.external_drop(ext_payload, slot_r.x + 20.0, slot_r.y + 20.0);
    assert!(
        drop_out
            .drag_drop_events
            .iter()
            .any(|e| matches!(e, DragDropEvent::Drop { target_id, payload, .. } if target_id == "mesh_slot" && payload.data == "meshes/asset_000.glb")),
        "A3/G-102: target session external_drop must deliver Drop event"
    );
    assert!(
        target_drops
            .lock()
            .unwrap()
            .iter()
            .any(|a| a == "drop:mesh_slot,asset,meshes/asset_000.glb"),
        "A3/G-102: target session command handler must receive drop action"
    );
}
