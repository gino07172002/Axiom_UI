//! Comprehensive regression suite covering all 18 Codex review findings (M11c: 4 P1, 12 P2, 2 P3).

use axiom_ui::{
    App, Color, ColorProfile, CpuImage, DisplayCmd, DisplayList, DragDropEvent, DragPayload,
    KeyModifiers, NineSlice, NineSliceCenter, PointerButton, Rect, ResourceHandle, TypedValue,
    UiKeyEvent, WidgetEventCtx, WidgetPaintProvider,
};
use axiom_ui_render::{CpuReferenceRenderer, FontSystem};
use axiom_ui_widgets::{DockController, DockNode, DockWorkspace, FloatingPane};
use indexmap::IndexMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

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

fn collect_draw_images(cmds: &[DisplayCmd], out: &mut Vec<(ResourceHandle, Rect, Rect)>) {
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
            | DisplayCmd::Layer { children, .. } => collect_draw_images(children, out),
            _ => {}
        }
    }
}

fn count_selected_tile_fills(cmds: &[DisplayCmd]) -> usize {
    let mut n = 0usize;
    for c in cmds {
        match c {
            DisplayCmd::DrawGeometry {
                fill: Some(axiom_ui::PaintFill::Solid(col)),
                stroke: Some(st),
                ..
            } if col.a == 75 && (st.width - 1.5).abs() < 0.05 => n += 1,
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => n += count_selected_tile_fills(children),
            _ => {}
        }
    }
    n
}

fn find_glyph_index(cmds: &[DisplayCmd], needle: &str) -> Option<usize> {
    let mut texts = Vec::new();
    collect_glyph_texts(cmds, &mut texts);
    texts.iter().position(|t| t.contains(needle))
}

fn make_tile(id: &str, label: &str) -> TypedValue {
    let mut m = IndexMap::new();
    m.insert("id".into(), TypedValue::String(id.into()));
    m.insert("label".into(), TypedValue::String(label.into()));
    m.insert("drag_type".into(), TypedValue::String("asset".into()));
    m.insert(
        "drag_payload".into(),
        TypedValue::String(format!("assets/{id}")),
    );
    TypedValue::Record(m)
}

#[test]
fn p1_1_reactive_layout_invalidation_preserved_after_set_state() {
    let aul = r#"
use Studio
Window #root "LayoutSync":
  Row w=600 h=200:
    Panel #p w=@s.width h=100 bg=#243040
    Panel #q fill h=100 bg=#304050
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("s.width", 120.0)
        .into_headless()
        .expect("headless");
    app.frame(600.0, 200.0).expect("frame 1");
    let r1 = app.layout_rect("p").expect("p rect");
    assert!((r1.w - 120.0).abs() < 1.0, "expected 120, got {r1:?}");

    // Updating width at an UNCHANGED viewport must still trigger layout recomputation!
    app.set_state("s.width", 300.0);
    app.frame(600.0, 200.0).expect("frame 2");
    let r2 = app.layout_rect("p").expect("p rect 2");
    assert!(
        (r2.w - 300.0).abs() < 1.0,
        "P1-1: expected width 300 after set_state at unchanged viewport, got {r2:?}"
    );
}

#[test]
fn p1_2_floating_dock_contents_and_hits_follow_z_order() {
    let mut ws = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["main_pane".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    ws.windows.push(FloatingPane {
        surface_id: 2,
        bounds: Rect::new(40.0, 40.0, 260.0, 180.0),
        root: DockNode::TabGroup {
            selected: 0,
            panes: vec!["float_a".into()],
        },
    });
    ws.windows.push(FloatingPane {
        surface_id: 3,
        bounds: Rect::new(100.0, 70.0, 260.0, 180.0),
        root: DockNode::TabGroup {
            selected: 0,
            panes: vec!["float_b".into()],
        },
    });
    let dock_json = serde_json::to_string(&ws).expect("dock json");

    let aul = r#"
use Studio
Window #root "DockZOrder":
  Dock #dock dock_layout=@d.layout w=640 h=400:
    Panel #main_pane bg=#182028:
      Button #btn_main "MAIN_PANE_BTN" w=160 h=40
    Panel #float_a bg=#22303c:
      Button #btn_a "FLOAT_A_BTN" w=160 h=40
    Panel #float_b bg=#30223c:
      Button #btn_b "FLOAT_B_BTN" w=160 h=40
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("d.layout", dock_json)
        .into_headless()
        .expect("headless");
    let dl1 = app.frame(640.0, 400.0).expect("frame 1");

    let idx_main = find_glyph_index(&dl1.commands, "MAIN_PANE_BTN").expect("main btn");
    let idx_a = find_glyph_index(&dl1.commands, "FLOAT_A_BTN").expect("float a btn");
    let idx_b = find_glyph_index(&dl1.commands, "FLOAT_B_BTN").expect("float b btn");
    assert!(
        idx_main < idx_a && idx_a < idx_b,
        "P1-2: paint order must be main ({idx_main}) < float_a ({idx_a}) < float_b ({idx_b})"
    );

    // Hit test in the overlap region of float_a and float_b must hit float_b (topmost)
    let hit_b = app.session.hit_test(1, 160.0, 115.0).expect("hit overlap");
    assert!(
        hit_b.author_id == "btn_b" || hit_b.author_id == "float_b" || hit_b.author_id == "dock",
        "expected float_b subtree on top, got {hit_b:?}"
    );
    assert_ne!(hit_b.author_id, "btn_a");
    assert_ne!(hit_b.author_id, "main_pane");

    // Clicking on float_a's exposed title strip (x=60, y=50) brings float_a to front!
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 60.0, 50.0)
        .expect("down");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 60.0, 50.0)
        .expect("up");
    let dl2 = app.frame(640.0, 400.0).expect("frame 2");
    let idx_a2 = find_glyph_index(&dl2.commands, "FLOAT_A_BTN").expect("float a btn 2");
    let idx_b2 = find_glyph_index(&dl2.commands, "FLOAT_B_BTN").expect("float b btn 2");
    assert!(
        idx_b2 < idx_a2,
        "P1-2: after bringing float_a to front, paint order must be float_b ({idx_b2}) < float_a ({idx_a2})"
    );
}

#[test]
fn p1_3_one_way_dock_layout_retains_local_edits() {
    let ws = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["tab_one".into(), "tab_two".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let initial_json = serde_json::to_string(&ws).expect("json");
    let aul = r#"
use Studio
Window #root "OneWayDock":
  Dock #dock dock_layout=@d.layout w=500 h=300:
    Panel #tab_one:
      Text "ONE_CONTENT"
    Panel #tab_two:
      Text "TWO_CONTENT"
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("d.layout", initial_json)
        .into_headless()
        .expect("headless");
    let dl1 = app.frame(500.0, 300.0).expect("frame 1");
    assert!(find_glyph_index(&dl1.commands, "ONE_CONTENT").is_some());
    assert!(find_glyph_index(&dl1.commands, "TWO_CONTENT").is_none());

    // Click second tab ("tab_two") label in the tab strip (away from its close `x` button)
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 105.0, 14.0)
        .expect("down");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 105.0, 14.0)
        .expect("up");
    let dl2 = app.frame(500.0, 300.0).expect("frame 2");
    assert!(
        find_glyph_index(&dl2.commands, "TWO_CONTENT").is_some(),
        "P1-3: local tab switch must be retained on next frame when dock_layout is one-way"
    );
    assert!(find_glyph_index(&dl2.commands, "ONE_CONTENT").is_none());

    // Next frame with unchanged @d.layout must STILL retain local edit
    app.session.engine.mark_dirty_paint();
    let dl3 = app.frame(500.0, 300.0).expect("frame 3");
    assert!(
        find_glyph_index(&dl3.commands, "TWO_CONTENT").is_some(),
        "P1-3: local edit must survive repeated frames"
    );
}

#[test]
fn p1_4_dock_pane_to_main_root_rejects_non_empty_main_and_non_floating() {
    let mut ctrl = DockController::new(DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["main_a".into(), "main_b".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    })
    .expect("ctrl");
    let main_before = ctrl.workspace.main.clone();
    // Main is populated -> must reject floating pane AND keep all main panes!
    ctrl.float_pane("main_b", 2, Rect::new(50.0, 50.0, 300.0, 200.0))
        .expect("float pane");
    let res = ctrl.dock_pane_to_main_root("main_b");
    assert!(
        res.is_err(),
        "P1-4: dock_pane_to_main_root must fail when main workspace is populated"
    );
    assert!(ctrl.workspace.main.is_some());
    assert_eq!(ctrl.workspace.pane_count(), 2);
    assert!(main_before.is_some());

    // Empty main -> must succeed for floating pane, and reject non-floating
    let ws_empty = DockWorkspace {
        v: 1,
        main: None,
        windows: vec![FloatingPane {
            surface_id: 2,
            bounds: Rect::new(20.0, 20.0, 300.0, 200.0),
            root: DockNode::TabGroup {
                selected: 0,
                panes: vec!["solo".into()],
            },
        }],
        pane_meta: IndexMap::new(),
    };
    let mut ctrl2 = DockController::new(ws_empty).expect("ctrl2");
    ctrl2
        .dock_pane_to_main_root("solo")
        .expect("re-dock into empty main");
    assert!(ctrl2.workspace.main.is_some());
    assert!(ctrl2.workspace.windows.is_empty());
}

#[test]
fn p2_5_context_menu_keyboard_routing_and_focus_restore() {
    let menu_invoked = Arc::new(Mutex::new(Vec::<String>::new()));
    let log = Arc::clone(&menu_invoked);
    let aul = r#"
use Studio
Window #root "CtxMenuKeys":
  Column w=400 h=300:
    TileGrid #grid @assets <-> sel context_menu="ctx" w=360 h=220 tile_w=80 tile_h=80
    ContextMenu #ctx open=false options="Rename|Delete|Duplicate" -> on_ctx
"#;
    let items = TypedValue::List(vec![make_tile("a0", "A0"), make_tile("a1", "A1")]);
    let mut app = App::new()
        .load_aul(aul)
        .state("assets", items)
        .state("sel", "")
        .command("on_ctx", move |ctx| {
            log.lock().unwrap().push(ctx.action.name.clone());
        })
        .into_headless()
        .expect("headless");
    app.frame(400.0, 300.0).expect("frame 1");

    // Right-click tile 0 to open context menu
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Right, 40.0, 40.0)
        .expect("rdown");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Right, 40.0, 40.0)
        .expect("rup");
    assert_eq!(app.session.state_str("sel"), Some("a0"));

    // Press ArrowDown + ArrowDown + Enter -> must navigate ContextMenu (NOT TileGrid!)
    let down = UiKeyEvent {
        key: "ArrowDown".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let enter = UiKeyEvent {
        key: "Enter".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let o1 = app.session.key_event(&down).expect("down 1");
    assert!(o1.consumed);
    let o2 = app.session.key_event(&down).expect("down 2");
    assert!(o2.consumed);
    // TileGrid selection must still be a0!
    assert_eq!(
        app.session.state_str("sel"),
        Some("a0"),
        "P2-5: ArrowDown while ContextMenu is open must not move TileGrid selection"
    );
    let o3 = app.session.key_event(&enter).expect("enter");
    assert!(o3.consumed);
    assert!(
        o3.emitted_actions
            .iter()
            .any(|a| a.name == "context:delete"),
        "P2-5: Enter must invoke highlighted ContextMenu item, got {:?}",
        o3.emitted_actions
    );
    // Focus restored to grid!
    assert_eq!(app.session.focused_id(1), Some("grid"));
}

#[test]
fn p2_6_dock_clears_stale_float_preview_when_returning_to_tab_strip() {
    let ws = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["pane_a".into(), "pane_b".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let aul = r#"
use Studio
Window #root "DockPreview":
  Dock #dock <-> d.layout w=500 h=300:
    Panel #pane_a:
      Text "A"
    Panel #pane_b:
      Text "B"
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("d.layout", serde_json::to_string(&ws).unwrap())
        .into_headless()
        .expect("headless");
    app.frame(500.0, 300.0).expect("frame 1");

    // Grab tab pane_a at (30, 14), drag far down to establish float preview, then drag BACK to (30, 14) and release!
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 30.0, 14.0)
        .expect("down");
    app.session
        .pointer_event(1, "pointermove", PointerButton::Left, 80.0, 160.0)
        .expect("move out");
    app.session
        .pointer_event(1, "pointermove", PointerButton::Left, 30.0, 14.0)
        .expect("move back");
    let up = app
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 30.0, 14.0)
        .expect("up");
    assert!(
        !up.emitted_actions.iter().any(|a| a.name == "dock_float"),
        "P2-6: returning pointer to original tab strip must clear float preview and not float pane"
    );
    let final_ctrl = DockController::from_json(app.session.state_str("d.layout").unwrap()).unwrap();
    assert!(final_ctrl.workspace.windows.is_empty());
}

#[test]
fn p2_7_and_8_tilegrid_authoritative_selection_and_no_release_activation() {
    let activations = Arc::new(Mutex::new(0usize));
    let act_cnt = Arc::clone(&activations);
    let aul = r#"
use Studio
Window #root "TileSel":
  TileGrid #grid @assets <-> sel multi_select=true w=400 h=260 tile_w=80 tile_h=80 -> open_asset
"#;
    let items = TypedValue::List(vec![
        make_tile("t0", "T0"),
        make_tile("t1", "T1"),
        make_tile("t2", "T2"),
    ]);
    let mut app = App::new()
        .load_aul(aul)
        .state("assets", items)
        .state("sel", "")
        .command("open_asset", move |_| {
            *act_cnt.lock().unwrap() += 1;
        })
        .into_headless()
        .expect("headless");
    app.frame(400.0, 260.0).expect("frame 1");

    // Single click on tile 0 -> selects ONLY tile 0, does NOT trigger -> open_asset!
    app.session.tick_time(1, 10);
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 40.0)
        .expect("down 0");
    app.session.tick_time(1, 20);
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 40.0, 40.0)
        .expect("up 0");
    assert_eq!(
        *activations.lock().unwrap(),
        0,
        "P2-8: single click must not activate"
    );

    // Click in empty grid space -> must NOT trigger -> open_asset!
    app.session.tick_time(1, 1000);
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 360.0, 220.0)
        .expect("down empty");
    app.session.tick_time(1, 1010);
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 360.0, 220.0)
        .expect("up empty");
    assert_eq!(
        *activations.lock().unwrap(),
        0,
        "P2-8: empty space click must not activate"
    );

    // ArrowRight -> moves selection from t0 to t1; ONLY 1 tile must be highlighted!
    app.session
        .key_event(&UiKeyEvent {
            key: "ArrowRight".into(),
            text: None,
            physical_key: None,
            modifiers: KeyModifiers::default(),
            pressed: true,
            repeat: false,
        })
        .expect("right");
    let dl_arrow = app.frame(400.0, 260.0).expect("frame arrow");
    assert_eq!(app.session.state_str("sel"), Some("t1"));
    assert_eq!(
        count_selected_tile_fills(&dl_arrow.commands),
        1,
        "P2-7: arrow navigation must highlight only the newly selected tile"
    );

    // Ctrl-click t1 (already selected) -> deselects t1, 0 tiles highlighted!
    app.session.engine.set_modifiers(KeyModifiers {
        ctrl: true,
        ..KeyModifiers::default()
    });
    app.session.tick_time(1, 2000);
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 128.0, 40.0)
        .expect("ctrl down t1");
    app.session.tick_time(1, 2010);
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 128.0, 40.0)
        .expect("ctrl up t1");
    app.session.engine.set_modifiers(KeyModifiers::default());
    let dl_desel = app.frame(400.0, 260.0).expect("frame desel");
    assert_eq!(
        count_selected_tile_fills(&dl_desel.commands),
        0,
        "P2-7: Ctrl-clicking the only selected tile must leave 0 tiles highlighted"
    );

    // Double-click t0 -> activates ONCE (not 3 times)!
    app.session.tick_time(1, 3000);
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 40.0)
        .expect("dbl1 down");
    app.session.tick_time(1, 3010);
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 40.0, 40.0)
        .expect("dbl1 up");
    app.session.tick_time(1, 3100);
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 40.0)
        .expect("dbl2 down");
    app.session.tick_time(1, 3110);
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 40.0, 40.0)
        .expect("dbl2 up");
    assert_eq!(
        *activations.lock().unwrap(),
        1,
        "P2-8: double-click must fire -> action exactly once"
    );
}

#[test]
fn p2_9_tilegrid_hit_testing_accounts_for_ancestor_scroll() {
    let aul = r#"
use Studio
Window #root "ScrolledGrid":
  ScrollView #sv w=360 h=200:
    Column w=340:
      Panel #spacer w=340 h=140 bg=#20242c
      TileGrid #grid @assets <-> sel w=340 h=200 tile_w=80 tile_h=80
"#;
    let items = TypedValue::List(vec![make_tile("g0", "G0"), make_tile("g1", "G1")]);
    let mut app = App::new()
        .load_aul(aul)
        .state("assets", items)
        .state("sel", "")
        .into_headless()
        .expect("headless");
    app.frame(360.0, 200.0).expect("frame 1");

    // Scroll outer ScrollView down by 100px so TileGrid moves from y=140 to screen y=40!
    assert!(app.session.engine.scroll_to("sv", 0.0, 100.0));
    app.frame(360.0, 200.0).expect("frame scrolled");

    // Click tile 0 at its visible scrolled screen position (x=40, y=70)
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 70.0)
        .expect("click scrolled tile");
    assert_eq!(
        app.session.state_str("sel"),
        Some("g0"),
        "P2-9: clicking a TileGrid inside a scrolled ScrollView must hit the visible tile"
    );
}

#[test]
fn p2_10_and_11_take_active_drag_clears_source_and_transparent_drop_target_works() {
    let src_aul = r#"
use Studio
Window #src "Src":
  TileGrid #grid @assets w=240 h=200 tile_w=80 tile_h=80
"#;
    let dst_aul = r#"
use Studio
Window #dst "Dst":
  Panel #slot w=180 h=120 drop_accept="asset"
"#;
    let mut src = App::new()
        .load_aul(src_aul)
        .state("assets", TypedValue::List(vec![make_tile("hero", "Hero")]))
        .into_headless()
        .expect("src headless");
    let mut dst = App::new()
        .load_aul(dst_aul)
        .into_headless()
        .expect("dst headless");
    src.frame(240.0, 200.0).expect("src frame");
    dst.frame(180.0, 120.0).expect("dst frame");

    src.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 40.0)
        .expect("down");
    src.session
        .pointer_event(1, "pointermove", PointerButton::Left, 120.0, 40.0)
        .expect("drag");
    assert!(!src.session.engine.pressed.is_empty());

    // Hand off drag: source pointer press & capture must be released!
    let drag = src.session.take_active_drag(1).expect("active drag");
    assert!(
        src.session.engine.pressed.is_empty(),
        "P2-10: take_active_drag must clear pressed widgets in source session"
    );
    assert!(
        src.session.engine.instances.capture_owner(1, 1).is_none(),
        "P2-10: take_active_drag must release pointer capture in source session"
    );

    // Drop onto transparent drop_accept="asset" panel (no bg/border/action)!
    let over = dst.session.external_drag_over(1, &drag.payload, 60.0, 60.0);
    assert!(
        over.consumed,
        "P2-11: transparent panel with drop_accept must participate in query hit-testing"
    );
    let drop_out = dst.session.external_drop(1, drag.payload, 60.0, 60.0);
    assert!(
        drop_out
            .drag_drop_events
            .iter()
            .any(|e| matches!(e, DragDropEvent::Drop { target_id, .. } if target_id == "slot")),
        "P2-11: expected Drop on transparent #slot, got {:?}",
        drop_out.drag_drop_events
    );
}

#[test]
fn p2_12_image_fit_contain_and_cover_use_texel_aspect_ratio() {
    let aul = r#"
use Studio
Window #root "ImgFit":
  Row w=300 h=100:
    Image #img_contain texture=7 fit="contain" w=100 h=100
    Image #img_cover texture=7 fit="cover" w=100 h=100
"#;
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    // Register non-square 200x100 (2:1) texture dimensions
    app.set_texture_size(7, 200, 100);
    let dl = app.frame(300.0, 100.0).expect("frame");
    let mut imgs = Vec::new();
    collect_draw_images(&dl.commands, &mut imgs);
    assert_eq!(imgs.len(), 2);

    // 1. contain: 2:1 image inside 100x100 box -> dst 100x50 centered at y=25, full UV
    let (_, src_c, dst_c) = imgs[0];
    assert!(
        (dst_c.w - 100.0).abs() < 0.5 && (dst_c.h - 50.0).abs() < 0.5,
        "got {dst_c:?}"
    );
    assert!((dst_c.y - 25.0).abs() < 0.5, "got {dst_c:?}");
    assert!((src_c.w - 1.0).abs() < 1e-3 && (src_c.h - 1.0).abs() < 1e-3);

    // 2. cover: 2:1 image inside 100x100 box -> dst 100x100, cropped UV x=0.25, w=0.5
    let (_, src_v, dst_v) = imgs[1];
    assert!(
        (dst_v.w - 100.0).abs() < 0.5 && (dst_v.h - 100.0).abs() < 0.5,
        "got {dst_v:?}"
    );
    assert!(
        (src_v.x - 0.25).abs() < 1e-3
            && (src_v.w - 0.5).abs() < 1e-3
            && (src_v.h - 1.0).abs() < 1e-3,
        "P2-12: cover must crop normalized UV horizontally for 2:1 texture, got {src_v:?}"
    );
}

#[test]
fn p2_13_cpu_nine_slice_1px_margin_keeps_texel_coords() {
    // 4x4 texture where ONLY texel (0,0) is pure red (255,0,0,255) and all other texels are pure blue (0,0,255,255).
    let mut rgba = vec![0u8; 4 * 4 * 4];
    for y in 0..4 {
        for x in 0..4 {
            let idx = (y * 4 + x) * 4;
            if x == 0 && y == 0 {
                rgba[idx..idx + 4].copy_from_slice(&[255, 0, 0, 255]);
            } else {
                rgba[idx..idx + 4].copy_from_slice(&[0, 0, 255, 255]);
            }
        }
    }
    let tex = CpuImage {
        width: 4,
        height: 4,
        rgba,
    };
    let fonts = FontSystem::empty();
    let mut r = CpuReferenceRenderer::new(&fonts);
    let h = ResourceHandle::new(1, 1);
    r.register_image(h, tex);

    let mut dl = DisplayList::new(10.0, 10.0, ColorProfile::SrgbCompatibility);
    dl.push(DisplayCmd::DrawImage {
        texture: h,
        src_rect: Rect::new(0.0, 0.0, 4.0, 4.0),
        dst_rect: Rect::new(0.0, 0.0, 10.0, 10.0),
        tint: Color::WHITE,
        nine_slice: Some(NineSlice {
            margins: [1, 1, 1, 1],
            center: NineSliceCenter::Stretch,
        }),
    });
    let out = r.render(&dl).expect("cpu render");
    let tl = out.pixel(0, 0);
    assert_eq!(
        tl,
        [255, 0, 0, 255],
        "P2-13: 1px top-left nine-slice corner must sample texel (0,0) red, not expand (0,0,1,1) to whole texture"
    );
}

#[test]
fn p2_14_visible_rect_excludes_hidden_nodes_and_inactive_dock_tabs() {
    let ws = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["active_tab".into(), "inactive_tab".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let aul = r#"
use Studio
Window #root "VisRect":
  Column w=500 h=400:
    Panel #hidden_box visible=false w=200 h=60:
      Button #hidden_btn "Nope" w=80 h=28
    Dock #dock dock_layout=@d.layout w=500 h=300:
      Panel #active_tab:
        Button #btn_active "Yes" w=80 h=28
      Panel #inactive_tab:
        Button #btn_inactive "HiddenTab" w=80 h=28
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("d.layout", serde_json::to_string(&ws).unwrap())
        .into_headless()
        .expect("headless");
    app.frame(500.0, 400.0).expect("frame");

    assert!(app.session.visible_rect("btn_active").is_some());
    assert!(
        app.session.visible_rect("btn_inactive").is_none(),
        "P2-14: inactive Dock tab child must return None from visible_rect"
    );
    assert!(
        app.session.visible_rect("hidden_btn").is_none(),
        "P2-14: child of visible=false container must return None from visible_rect"
    );
}

#[test]
fn p2_15_wheel_scrolls_menu_panel_under_pointer() {
    // Build a tall parent menu (12 items) whose first item has a tall submenu (12 items) inside a short 180px viewport
    let mut sub_items = Vec::new();
    for i in 0..12 {
        let mut rec = IndexMap::new();
        rec.insert("label".into(), TypedValue::String(format!("Sub {i}")));
        sub_items.push(TypedValue::Record(rec));
    }
    let mut root_items = Vec::new();
    let mut parent0 = IndexMap::new();
    parent0.insert("label".into(), TypedValue::String("Parent 0".into()));
    parent0.insert("children".into(), TypedValue::List(sub_items));
    root_items.push(TypedValue::Record(parent0));
    for i in 1..12 {
        let mut rec = IndexMap::new();
        rec.insert("label".into(), TypedValue::String(format!("Item {i}")));
        root_items.push(TypedValue::Record(rec));
    }

    let aul = r#"
use Studio
Window #root "MenuWheel":
  ContextMenu #ctx open=false menu_items=@m.items
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("m.items", TypedValue::List(root_items))
        .into_headless()
        .expect("headless");
    app.frame(500.0, 180.0).expect("frame 1");
    assert!(app.session.engine.open_context_menu("ctx", 10.0, 10.0));
    app.frame(500.0, 180.0).expect("frame 2");

    // Hover item 0 in parent menu to open the tall submenu!
    app.session
        .pointer_event(1, "pointermove", PointerButton::None, 40.0, 22.0)
        .expect("hover parent 0");
    app.frame(500.0, 180.0).expect("frame 3");

    // Wheel over the PARENT panel (x=40, y=80) -> must scroll depth 0, NOT submenu depth 1!
    app.session
        .wheel_event(1, 40.0, 80.0, 0.0, -40.0)
        .expect("wheel parent");
    let ctx_id = app.session.engine.instance_id_by_author("ctx").unwrap();
    let scrolls_str = app
        .session
        .engine
        .instances
        .state(&ctx_id)
        .and_then(|s| s.get("menu_scrolls"))
        .and_then(TypedValue::as_str)
        .unwrap_or("")
        .to_string();
    let parts: Vec<f32> = scrolls_str
        .split(',')
        .filter_map(|p| p.parse::<f32>().ok())
        .collect();
    assert!(
        parts.first().copied().unwrap_or(0.0) > 10.0 && parts.get(1).copied().unwrap_or(0.0) < 0.5,
        "P2-15: wheel over parent menu must scroll parent (depth 0), not submenu (depth 1); got '{scrolls_str}'"
    );
}

#[test]
fn p2_16_set_state_does_not_clone_large_list_into_resolved_props() {
    let aul = r#"
use Studio
Window #root "ListSync":
  TileGrid #grid items=@assets w=300 h=200
"#;
    let initial: Vec<TypedValue> = (0..50).map(|i| make_tile(&format!("a{i}"), "A")).collect();
    let mut app = App::new()
        .load_aul(aul)
        .state("assets", TypedValue::List(initial))
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame 1");

    let updated: Vec<TypedValue> = (0..200).map(|i| make_tile(&format!("b{i}"), "B")).collect();
    app.set_state("assets", TypedValue::List(updated));
    let grid_id = app.session.engine.instance_id_by_author("grid").unwrap();
    let cloned_into_resolved = app
        .session
        .engine
        .resolved_props
        .get(&grid_id)
        .and_then(|m| m.get("items"))
        .is_some();
    assert!(
        !cloned_into_resolved,
        "P2-16: set_state with TypedValue::List must not bypass borrowed-list fast path by cloning into resolved_props"
    );
}

#[test]
fn p3_17_slider_honors_decimals_zero() {
    let aul = r#"
use Studio
Window #root "SliderDec":
  Slider #s <-> v min=0 max=10 decimals=0 w=220 h=28
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("v", 1.4)
        .into_headless()
        .expect("headless");
    let dl = app.frame(300.0, 80.0).expect("frame");
    let mut texts = Vec::new();
    collect_glyph_texts(&dl.commands, &mut texts);
    assert!(
        texts.iter().any(|t| t == "1"),
        "P3-17: Slider decimals=0 with value 1.4 must format as '1', got {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t == "1.4"),
        "P3-17: Slider decimals=0 must not show fractional readout '1.4'"
    );
}

#[test]
fn p3_18_secondary_surface_inherits_tooltip_suppression() {
    let aul = r#"
use Studio
Window #root "SecTooltip":
  Button #btn "Hover" tooltip="Secondary surface tip" tooltip_delay_ms=0 w=120 h=32
"#;
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    // Configure suppression BEFORE surface 2 has ever been created!
    app.session.set_suppress_tooltip_overlay(true);

    app.surface_frame(2, 200.0, 100.0).expect("surf 2 frame 1");
    app.session
        .pointer_event(2, "pointermove", PointerButton::None, 40.0, 16.0)
        .expect("hover surf 2");
    let dl2 = app.surface_frame(2, 200.0, 100.0).expect("surf 2 frame 2");
    assert!(
        app.session.active_tooltip_overlay(2).is_some(),
        "P3-18: surface 2 must still expose active_tooltip_overlay"
    );
    let mut texts = Vec::new();
    collect_glyph_texts(&dl2.commands, &mut texts);
    assert!(
        !texts.iter().any(|t| t.contains("Secondary surface tip")),
        "P3-18: newly created surface 2 must inherit suppress_tooltip_overlay=true, got {texts:?}"
    );
    let _ = DragPayload {
        kind: String::new(),
        data: String::new(),
        label: String::new(),
    };
}

#[test]
fn sol62_hidden_menu_ignored_and_no_prior_focus_cleared_on_close() {
    let aul = r#"
use Studio
Window #root "HiddenMenuAndFocus":
  Column w=400 h=300:
    Panel #hidden_wrap visible=false w=100 h=40:
      ContextMenu #hidden_ctx open=true options="Bad1|Bad2" -> hidden_act
    Button #btn "FocusMe" w=100 h=30 -> btn_act
    ContextMenu #vis_ctx open=false options="Ok1|Ok2" -> vis_act
"#;
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(400.0, 300.0).expect("frame 1");

    // Focus btn, press Enter -> hidden_ctx (inside visible=false) must NOT intercept!
    app.session.set_focus(1, Some("btn"), true);
    let enter = UiKeyEvent {
        key: "Enter".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let o = app.session.key_event(&enter).expect("enter on btn");
    assert!(
        o.emitted_actions.iter().any(|a| a.name == "btn_act"),
        "hidden menu must not intercept Enter from focused button, got {:?}",
        o.emitted_actions
    );

    // Clear focus completely, open vis_ctx programmatically, then Escape -> focus must return to None!
    app.session.set_focus(1, None, false);
    assert_eq!(app.session.focused_id(1), None);
    assert!(app.session.engine.open_context_menu("vis_ctx", 20.0, 20.0));
    assert_eq!(app.session.focused_id(1), Some("vis_ctx"));
    let esc = UiKeyEvent {
        key: "Escape".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    app.session.key_event(&esc).expect("escape");
    assert_eq!(
        app.session.focused_id(1),
        None,
        "closing a menu opened with no prior focus must clear focus back to None"
    );
    let after = app.session.key_event(&enter).expect("enter after close");
    assert!(
        after.emitted_actions.is_empty(),
        "closed menu must not fire fallback action on subsequent Enter, got {:?}",
        after.emitted_actions
    );
}

#[test]
fn sol62_scrolled_menubar_overlay_aligned_with_input() {
    let mut file_children = Vec::new();
    for (lbl, act) in [
        ("New", "act_new"),
        ("Open", "act_open"),
        ("Save", "act_save"),
    ] {
        let mut r = IndexMap::new();
        r.insert("label".into(), TypedValue::String(lbl.into()));
        r.insert("action".into(), TypedValue::String(act.into()));
        file_children.push(TypedValue::Record(r));
    }
    let mut file_top = IndexMap::new();
    file_top.insert("label".into(), TypedValue::String("File".into()));
    file_top.insert("children".into(), TypedValue::List(file_children));

    let aul = r#"
use Studio
Window #root "ScrolledMenuBar":
  ScrollView #sv w=360 h=220:
    Column w=340:
      Panel #spacer w=340 h=120 bg=#20242c
      MenuBar #mb menu_items=@m.bar w=340 h=28
      Panel #tail w=340 h=260 bg=#181c22
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state(
            "m.bar",
            TypedValue::List(vec![TypedValue::Record(file_top)]),
        )
        .into_headless()
        .expect("headless");
    app.frame(360.0, 220.0).expect("frame 1");

    // Scroll ScrollView down 100px so MenuBar moves from y=120 to screen y=20..48!
    assert!(app.session.engine.scroll_to("sv", 0.0, 100.0));
    app.frame(360.0, 220.0).expect("frame scrolled");

    // Click "File" at screen (24, 34) to open dropdown right below screen y=48
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 24.0, 34.0)
        .expect("open menu");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 24.0, 34.0)
        .expect("open menu up");
    app.frame(360.0, 220.0).expect("frame open");

    // Click 2nd dropdown item ("Open") at its scrolled screen position: y = 49 + 4 + 26 + 13 = 92!
    let d = app
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 92.0)
        .expect("click open down");
    let u = app
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 40.0, 92.0)
        .expect("click open up");
    assert!(
        d.emitted_actions.iter().any(|a| a.name == "act_open")
            || u.emitted_actions.iter().any(|a| a.name == "act_open"),
        "scrolled MenuBar dropdown overlay must align with input geometry and invoke act_open; down={:?} up={:?}",
        d.emitted_actions,
        u.emitted_actions
    );
}

#[test]
fn sol62_tilegrid_external_selection_and_dock_a_b_a_restore_and_wide_cover() {
    // 1. TileGrid external selection change A -> B must update keyboard cursor immediately
    let aul_grid = r#"
use Studio
Window #root "GridExt":
  TileGrid #grid @assets <-> sel w=360 h=200 tile_w=80 tile_h=80
"#;
    let mut app = App::new()
        .load_aul(aul_grid)
        .state(
            "assets",
            TypedValue::List(vec![
                make_tile("a", "A"),
                make_tile("b", "B"),
                make_tile("c", "C"),
            ]),
        )
        .state("sel", "a")
        .into_headless()
        .expect("headless");
    app.frame(360.0, 200.0).expect("frame 1");
    // Click tile A (sets focused_tile_id = "a")
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 40.0)
        .expect("click a");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 40.0, 40.0)
        .expect("up a");
    // Host externally sets selection to B!
    app.set_state("sel", "b");
    let enter = UiKeyEvent {
        key: "Enter".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let act = app.session.key_event(&enter).expect("enter");
    assert!(
        act.emitted_actions
            .iter()
            .any(|a| a.name == "tile_activate" && a.args == vec!["b"]),
        "Enter after external selection change to 'b' must activate 'b', got {:?}",
        act.emitted_actions
    );

    // 2. Dock A -> local edit A' -> external B -> external restore A must NOT resurrect A'!
    let ws_a = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["p1".into(), "p2".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let ws_b = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 1,
            panes: vec!["p1".into(), "p2".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let js_a = serde_json::to_string(&ws_a).unwrap();
    let js_b = serde_json::to_string(&ws_b).unwrap();
    let aul_dock = r#"
use Studio
Window #root "DockABA":
  Dock #dock dock_layout=@d.layout w=500 h=300:
    Panel #p1:
      Text "P1_BODY"
    Panel #p2:
      Text "P2_BODY"
"#;
    let mut dapp = App::new()
        .load_aul(aul_dock)
        .state("d.layout", js_a.clone())
        .into_headless()
        .expect("dock headless");
    dapp.frame(500.0, 300.0).expect("f1 A");
    // Locally select p2 (A -> A')
    dapp.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 80.0, 14.0)
        .expect("down p2");
    dapp.session
        .pointer_event(1, "pointerup", PointerButton::Left, 80.0, 14.0)
        .expect("up p2");
    let dl_ap = dapp.frame(500.0, 300.0).expect("f2 A'");
    assert!(find_glyph_index(&dl_ap.commands, "P2_BODY").is_some());
    // Host supplies B
    dapp.set_state("d.layout", js_b);
    dapp.frame(500.0, 300.0).expect("f3 B");
    // Host restores A -> must show P1_BODY (original A), NOT resurrected A' (P2_BODY)!
    dapp.set_state("d.layout", js_a);
    let dl_a_restored = dapp.frame(500.0, 300.0).expect("f4 A restored");
    assert!(
        find_glyph_index(&dl_a_restored.commands, "P1_BODY").is_some(),
        "restoring external Dock layout A after B must not resurrect stale local edit A'"
    );

    // 3. Extreme aspect ratio 2048x64 (32:1) cover into 100x100 must crop exact 1/32 width (0.03125), not clamp at 20:1!
    let aul_img = r#"
use Studio
Window #root "WideCover":
  Image #img texture=9 fit="cover" w=100 h=100
"#;
    let mut iapp = App::new().load_aul(aul_img).into_headless().expect("img");
    iapp.set_texture_size(9, 2048, 64);
    let dl_img = iapp.frame(100.0, 100.0).expect("img frame");
    let mut imgs = Vec::new();
    collect_draw_images(&dl_img.commands, &mut imgs);
    assert_eq!(imgs.len(), 1);
    let (_, src_v, _) = imgs[0];
    let expected_w = 64.0 / 2048.0; // 0.03125
    assert!(
        (src_v.w - expected_w).abs() < 1e-4,
        "2048x64 cover into square must crop width={expected_w}, got {src_v:?}"
    );
}

#[test]
fn sol62_multi_pointer_pressed_preserved_on_drag_handoff() {
    let aul = r#"
use Studio
Window #root "MultiPtr":
  Panel #parent bg=#202834 w=300 h=220 hit:
    TileGrid #grid @assets w=200 h=160 tile_w=80 tile_h=80
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("assets", TypedValue::List(vec![make_tile("x0", "X0")]))
        .into_headless()
        .expect("headless");
    app.frame(300.0, 220.0).expect("frame");

    // Pointer 2 holds down #parent at (250, 180)
    app.session
        .engine
        .pointer_event_ex(1, 2, "pointerdown", PointerButton::Left, 250.0, 180.0, 5)
        .expect("ptr2 down");
    let parent_id = app.session.engine.instance_id_by_author("parent").unwrap();
    assert!(app.session.engine.pressed.contains(&parent_id));

    // Pointer 1 starts drag from child #grid
    app.session
        .engine
        .pointer_event_ex(1, 1, "pointerdown", PointerButton::Left, 40.0, 40.0, 10)
        .expect("ptr1 down");
    app.session
        .engine
        .pointer_event_ex(1, 1, "pointermove", PointerButton::Left, 120.0, 40.0, 20)
        .expect("ptr1 drag");

    // Handing off pointer 1's drag must NOT clear pointer 2's pressed state on #parent!
    let _drag = app.session.take_active_drag(1).expect("drag");
    assert!(
        app.session.engine.pressed.contains(&parent_id),
        "take_active_drag must preserve pressed state owned by another active pointer"
    );
}

#[test]
fn sol62_round2_dock_echo_tilegrid_oneway_disabled_hidden_menu_cover_texels_and_release() {
    // 1. Dock one-way A -> local edit A' -> host publishes A' -> host restores A must show A!
    let ws_a = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["p1".into(), "p2".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let ws_ap = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 1,
            panes: vec!["p1".into(), "p2".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let js_a = serde_json::to_string(&ws_a).unwrap();
    let js_ap = serde_json::to_string(&ws_ap).unwrap();
    let aul_dock = r#"
use Studio
Window #root "DockEcho":
  Dock #dock dock_layout=@d.layout w=500 h=300:
    Panel #p1:
      Text "P1_ECHO"
    Panel #p2:
      Text "P2_ECHO"
"#;
    let mut dapp = App::new()
        .load_aul(aul_dock)
        .state("d.layout", js_a.clone())
        .into_headless()
        .expect("dock");
    dapp.frame(500.0, 300.0).expect("f1");
    // Local edit A -> A' (click p2 tab)
    dapp.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 80.0, 14.0)
        .expect("down");
    dapp.session
        .pointer_event(1, "pointerup", PointerButton::Left, 80.0, 14.0)
        .expect("up");
    dapp.frame(500.0, 300.0).expect("f2");
    // Host publishes A' (exact match of local edit!), then restores A
    dapp.set_state("d.layout", js_ap);
    dapp.frame(500.0, 300.0).expect("f3");
    dapp.set_state("d.layout", js_a);
    let dl_restored = dapp.frame(500.0, 300.0).expect("f4");
    assert!(
        find_glyph_index(&dl_restored.commands, "P1_ECHO").is_some(),
        "restoring A after host published matching A' must adopt A"
    );

    // 2. TileGrid one-way value=@sel retains local click across frames until host updates @sel
    let aul_grid = r#"
use Studio
Window #root "GridOneWay":
  TileGrid #grid @assets value=@sel w=360 h=200 tile_w=80 tile_h=80
"#;
    let mut gapp = App::new()
        .load_aul(aul_grid)
        .state(
            "assets",
            TypedValue::List(vec![make_tile("a", "A"), make_tile("b", "B")]),
        )
        .state("sel", "a")
        .into_headless()
        .expect("grid");
    gapp.frame(360.0, 200.0).expect("g1");
    // Click tile b at x=128, y=40
    gapp.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 128.0, 40.0)
        .expect("click b");
    gapp.session
        .pointer_event(1, "pointerup", PointerButton::Left, 128.0, 40.0)
        .expect("up b");
    gapp.frame(360.0, 200.0).expect("g2");
    let enter = UiKeyEvent {
        key: "Enter".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let act = gapp.session.key_event(&enter).expect("enter b");
    assert!(
        act.emitted_actions
            .iter()
            .any(|a| a.name == "tile_activate" && a.args == vec!["b"]),
        "one-way TileGrid value=@sel must retain local selection 'b', got {:?}",
        act.emitted_actions
    );

    // 3. Disabled open ContextMenu must NOT block focused Button from receiving Enter,
    //    and open_context_menu on a hidden menu must refuse to focus it.
    let aul_dis = r#"
use Studio
Window #root "DisMenu":
  Column w=300 h=200:
    Button #ok "OK" w=80 h=30 -> ok_act
    ContextMenu #dis_ctx open=true disabled=true options="X|Y"
    Panel #hid visible=false w=80 h=30:
      ContextMenu #hid_ctx open=false options="H1|H2" -> hid_act
"#;
    let mut mapp = App::new().load_aul(aul_dis).into_headless().expect("mapp");
    mapp.frame(300.0, 200.0).expect("m1");
    mapp.session.set_focus(1, Some("ok"), true);
    assert!(
        !mapp.session.engine.open_context_menu("hid_ctx", 10.0, 10.0),
        "open_context_menu must refuse hidden context menu"
    );
    assert_eq!(mapp.session.focused_id(1), Some("ok"));
    let out = mapp.session.key_event(&enter).expect("enter ok");
    assert!(
        out.emitted_actions.iter().any(|a| a.name == "ok_act"),
        "disabled open menu must not block focused button Enter, got {:?}",
        out.emitted_actions
    );

    // 4. Texel src_rect (0,0,1.5,1.0) cropped to cover 1:4 box must NOT silently switch to normalized UV!
    let aul_tex = r#"
use Studio
Window #root "TexCover":
  Image #img texture=11 uv="0,0,1.5,1" fit="cover" w=25 h=100
"#;
    let mut tapp = App::new().load_aul(aul_tex).into_headless().expect("tapp");
    tapp.set_texture_size(11, 100, 100);
    let dl_tex = tapp.frame(25.0, 100.0).expect("tex frame");
    let mut imgs = Vec::new();
    collect_draw_images(&dl_tex.commands, &mut imgs);
    assert_eq!(imgs.len(), 1);
    let (_, src_t, _) = imgs[0];
    // Original texel crop: x=0.625, w=0.25 out of 100px -> normalized x=0.00625, w=0.0025!
    assert!(
        (src_t.x - 0.00625).abs() < 1e-4 && (src_t.w - 0.0025).abs() < 1e-4,
        "texel crop shrinking into [0,1] must preserve texel units via normalization, got {src_t:?}"
    );

    // 5. release_texture removes texture_sizes entry
    tapp.session.release_texture(ResourceHandle::new(11, 1));
    assert!(
        !tapp.session.engine.texture_sizes().contains_key(&11),
        "release_texture must clear cached texture size metadata"
    );
}

#[test]
fn sol62_round2_floating_window_drag_inside_scrollview_and_nested_overlay_focus() {
    // 1. FloatingWindow dragged inside a scrolled ScrollView must NOT jump by scroll offset!
    let aul_fw = r#"
use Studio
Window #root "ScrolledFW":
  ScrollView #sv w=400 h=240:
    Panel #canvas w=380 h=500 bg=#141820:
      FloatingWindow #fw "Tool" x=20 y=160 w=180 h=100:
        Text "Body"
"#;
    let mut app = App::new().load_aul(aul_fw).into_headless().expect("fw");
    app.frame(400.0, 240.0).expect("f1");
    assert!(app.session.engine.scroll_to("sv", 0.0, 100.0));
    app.frame(400.0, 240.0).expect("f2 scrolled");
    let before = app.session.screen_rect("fw").expect("fw screen rect");
    assert!((before.y - 60.0).abs() < 1.0, "got {before:?}");

    // Drag titlebar down by +15px in screen space (y=70 -> y=85)
    app.session
        .pointer_event(1, "pointerdown", PointerButton::Left, 60.0, 70.0)
        .expect("down");
    app.session
        .pointer_event(1, "pointermove", PointerButton::Left, 60.0, 85.0)
        .expect("move");
    app.session
        .pointer_event(1, "pointerup", PointerButton::Left, 60.0, 85.0)
        .expect("up");
    app.frame(400.0, 240.0).expect("f3 dragged");
    let after = app.session.screen_rect("fw").expect("fw after");
    assert!(
        (after.y - 75.0).abs() < 1.0,
        "FloatingWindow dragged +15px inside scrolled ScrollView must land at screen y=75 (not jump), got {after:?}"
    );

    // 2. Child ContextMenu opened from a button inside an open Popup restores focus to that button
    let aul_nest = r#"
use Studio
Window #root "NestedOverlay":
  Column w=400 h=300:
    Button #outer "Outer" w=80 h=28
    Popup #pop open=true w=200 h=120:
      Button #inner "Inner" w=80 h=28
    ContextMenu #child_ctx open=false options="Act1|Act2"
"#;
    let mut napp = App::new().load_aul(aul_nest).into_headless().expect("napp");
    napp.frame(400.0, 300.0).expect("n1");
    napp.session.set_focus(1, Some("inner"), true);
    assert!(napp
        .session
        .engine
        .open_context_menu("child_ctx", 30.0, 30.0));
    assert_eq!(napp.session.focused_id(1), Some("child_ctx"));
    let down = UiKeyEvent {
        key: "ArrowDown".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let enter = UiKeyEvent {
        key: "Enter".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    napp.session.key_event(&down).expect("down");
    napp.session.key_event(&enter).expect("enter");
    assert_eq!(
        napp.session.focused_id(1),
        Some("inner"),
        "closing child ContextMenu must restore focus to parent overlay's #inner button"
    );
}

#[test]
fn sol62_round3_focused_menu_popup_escape_tab_visibility_hidden_sync_transparent_drop_and_1x64_strip(
) {
    // 1. Two open menus -> keys route to the focused menu (not declaration-order later menu)
    let aul_two = r#"
use Studio
Window #root "TwoMenus":
  Column w=400 h=300:
    ContextMenu #menu_a open=true options="A1|A2"
    ContextMenu #menu_b open=true options="B1|B2"
"#;
    let mut app_two = App::new().load_aul(aul_two).into_headless().expect("two");
    app_two.frame(400.0, 300.0).expect("f1");
    assert!(app_two
        .session
        .engine
        .open_context_menu("menu_a", 10.0, 10.0));
    let down = UiKeyEvent {
        key: "ArrowDown".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let enter = UiKeyEvent {
        key: "Enter".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    app_two.session.key_event(&down).expect("down");
    let res = app_two.session.key_event(&enter).expect("enter");
    assert!(
        res.emitted_actions.iter().any(|a| a.name == "context:a1"),
        "focused open menu_a must receive keys ahead of later-declared menu_b, got {:?}",
        res.emitted_actions
    );

    // 2. Escape dismisses BOTH open Popup and child ContextMenu -> must NOT restore focus inside the dismissed Popup!
    let aul_pop = r#"
use Studio
Window #root "EscPop":
  Column w=400 h=300:
    Popup #pop open=true w=200 h=100:
      Button #pop_btn "InPop" w=80 h=28
    ContextMenu #pop_ctx open=false options="C1|C2"
"#;
    let mut app_pop = App::new().load_aul(aul_pop).into_headless().expect("pop");
    app_pop.frame(400.0, 300.0).expect("f1");
    app_pop.session.set_focus(1, Some("pop_btn"), true);
    assert!(app_pop
        .session
        .engine
        .open_context_menu("pop_ctx", 20.0, 20.0));
    let esc = UiKeyEvent {
        key: "Escape".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    app_pop.session.key_event(&esc).expect("esc");
    assert_eq!(
        app_pop.session.focused_id(1),
        None,
        "Escape closing both Popup and ContextMenu must not leave focus on #pop_btn inside dismissed Popup"
    );

    // 3. Tab skips controls inside inactive Dock tabs, AND hidden TileGrid still observes A->B->A external reset
    let ws = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["vis_tab".into(), "hid_tab".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let aul_tab = r#"
use Studio
Window #root "TabVis":
  Dock #dock dock_layout=@d.layout w=500 h=300:
    Panel #vis_tab:
      Button #vis_btn "Visible" w=80 h=28
    Panel #hid_tab:
      Column w=300 h=200:
        Button #hid_btn "Hidden" w=80 h=28
        TileGrid #hid_grid @assets value=@sel w=280 h=150 tile_w=80 tile_h=80
"#;
    let mut tapp = App::new()
        .load_aul(aul_tab)
        .state("d.layout", serde_json::to_string(&ws).unwrap())
        .state(
            "assets",
            TypedValue::List(vec![make_tile("a", "A"), make_tile("b", "B")]),
        )
        .state("sel", "a")
        .into_headless()
        .expect("tab");
    tapp.frame(500.0, 300.0).expect("f1");
    let tab_key = UiKeyEvent {
        key: "Tab".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    for _ in 0..4 {
        tapp.session.key_event(&tab_key).expect("tab");
        assert_ne!(
            tapp.session.focused_id(1),
            Some("hid_btn"),
            "Tab traversal must never focus controls inside an inactive Dock tab"
        );
    }
    // Simulate hid_grid having local selection 'b' while hidden, then host changes sel A -> B -> A!
    let hg_id = tapp
        .session
        .engine
        .instance_id_by_author("hid_grid")
        .unwrap();
    if let Some(st) = tapp.session.engine.instances.state_mut(&hg_id) {
        st.insert("selected_id".into(), TypedValue::String("b".into()));
        st.insert("__last_tile_prop".into(), TypedValue::String("a".into()));
    }
    tapp.set_state("sel", "b");
    tapp.frame(500.0, 300.0).expect("f2 hidden b");
    tapp.set_state("sel", "a");
    tapp.frame(500.0, 300.0).expect("f3 hidden a");
    let adopted = tapp
        .session
        .engine
        .instances
        .state(&hg_id)
        .and_then(|s| s.get("selected_id"))
        .and_then(TypedValue::as_str)
        .map(str::to_string);
    assert_eq!(
        adopted.as_deref(),
        Some("a"),
        "hidden TileGrid must observe external A->B->A reset instead of resurrecting stale local selection 'b'"
    );

    // 4. Transparent drop-only panel does NOT block ordinary hit_test queries (still accepts drops)
    let aul_drop = r#"
use Studio
Window #root "TransDrop":
  Panel #drop_zone w=160 h=120 drop_accept="asset"
"#;
    let mut drapp = App::new().load_aul(aul_drop).into_headless().expect("drop");
    drapp.frame(160.0, 120.0).expect("f1");
    assert!(
        drapp.session.hit_test(1, 50.0, 50.0).is_none(),
        "transparent drop-only panel must not block ordinary pointer hit_test queries"
    );
    let ov = drapp.session.external_drag_over(
        1,
        &DragPayload {
            kind: "asset".into(),
            data: "x".into(),
            label: "X".into(),
        },
        50.0,
        50.0,
    );
    assert!(
        ov.consumed,
        "transparent drop-only panel must still accept drags via drop_hit_tree"
    );

    // 5. 1x64 strip texture with default UVs emits texel src_rect (0,0,1,64) so GPU & CPU sample the full strip
    let aul_strip = r#"
use Studio
Window #root "Strip":
  Image #strip texture=15 fit="contain" w=100 h=64
"#;
    let mut sapp = App::new()
        .load_aul(aul_strip)
        .into_headless()
        .expect("strip");
    sapp.set_texture_size(15, 1, 64);
    let dl_s = sapp.frame(100.0, 64.0).expect("f1");
    let mut imgs = Vec::new();
    collect_draw_images(&dl_s.commands, &mut imgs);
    assert_eq!(imgs.len(), 1);
    let (_, src_s, dst_s) = imgs[0];
    assert!(
        (src_s.w - 1.0).abs() < 1e-3 && (src_s.h - 64.0).abs() < 1e-3,
        "1x64 strip texture must expand default UV to texel rect (0,0,1,64), got {src_s:?}"
    );
    assert!(
        (dst_s.w - 1.0).abs() < 0.1 && (dst_s.h - 64.0).abs() < 0.1,
        "1x64 strip contain fit in 100x64 must produce 1x64 dst_rect, got {dst_s:?}"
    );

    // 6. Drag handoff checks remaining press targets (first()), NOT ancestors:
    // pointer 1 drags #parent, pointer 2 holds child #child -> handoff must clear #parent pressed!
    let aul_mp = r#"
use Studio
Window #root "MpTarget":
  Panel #parent bg=#202834 w=300 h=220 hit draggable=true drag_type="box" drag_payload="p":
    Button #child "Hold" w=80 h=30
"#;
    let mut mp = App::new().load_aul(aul_mp).into_headless().expect("mp");
    mp.frame(300.0, 220.0).expect("f1");
    mp.session
        .engine
        .pointer_event_ex(1, 2, "pointerdown", PointerButton::Left, 30.0, 15.0, 5)
        .expect("ptr2 child");
    mp.session
        .engine
        .pointer_event_ex(1, 1, "pointerdown", PointerButton::Left, 200.0, 150.0, 10)
        .expect("ptr1 parent");
    mp.session
        .engine
        .pointer_event_ex(1, 1, "pointermove", PointerButton::Left, 240.0, 150.0, 20)
        .expect("ptr1 drag");
    let parent_id = mp.session.engine.instance_id_by_author("parent").unwrap();
    let child_id = mp.session.engine.instance_id_by_author("child").unwrap();
    assert!(mp.session.engine.pressed.contains(&parent_id));
    assert!(mp.session.engine.pressed.contains(&child_id));
    let _ = mp.session.take_active_drag(1).expect("drag");
    assert!(
        !mp.session.engine.pressed.contains(&parent_id),
        "handoff must clear #parent pressed when pointer 2 only holds #child"
    );
    assert!(
        mp.session.engine.pressed.contains(&child_id),
        "handoff must keep #child pressed for pointer 2"
    );
}

#[test]
fn sol62_round4_combobox_focus_prop_scroll_empty_menu_hidden_overlay_if_sync_and_zlayer_events() {
    let enter = UiKeyEvent {
        key: "Enter".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let esc = UiKeyEvent {
        key: "Escape".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };

    // 1. Escape closing an open ComboBox dropdown must preserve focus on the ComboBox!
    let aul_cb = r#"
use Studio
Window #root "ComboFocus":
  Column w=300 h=200:
    ComboBox #cb options="Alpha|Beta|Gamma" <-> sel w=180 h=28
"#;
    let mut cb_app = App::new()
        .load_aul(aul_cb)
        .state("sel", "Alpha")
        .into_headless()
        .expect("cb");
    cb_app.frame(300.0, 200.0).expect("f1");
    cb_app
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 14.0)
        .expect("down cb");
    cb_app
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 40.0, 14.0)
        .expect("up cb");
    assert_eq!(cb_app.session.focused_id(1), Some("cb"));
    let esc_out = cb_app.session.key_event(&esc).expect("esc cb");
    assert!(esc_out.consumed, "Escape must close open ComboBox dropdown");
    assert_eq!(
        cb_app.session.focused_id(1),
        Some("cb"),
        "closing a ComboBox dropdown via Escape must keep focus on the ComboBox"
    );

    // 2. Declarative resolved `scroll_y` prop (both ScrollView and plain clipped Panel without state `scroll_y`)
    // must apply to screen_rect & input geometry!
    let aul_scroll = r#"
use Studio
Window #root "PropScroll":
  Row w=480 h=120:
    ScrollView #sv scroll_y=100 w=240 h=120:
      Column w=220:
        Panel #sp w=220 h=100 bg=#1a1e26
        Button #btn "HitMe" w=120 h=30 -> hit_scrolled
        Panel #tail w=220 h=120 bg=#141820
    Panel #pv clip=true scroll_y=100 w=240 h=120:
      Column w=220:
        Panel #sp2 w=220 h=100 bg=#1a1e26
        Button #btn2 "HitPanel" w=120 h=30 -> hit_panel_scrolled
        Panel #tail2 w=220 h=120 bg=#141820
"#;
    let mut sc_app = App::new().load_aul(aul_scroll).into_headless().expect("sc");
    sc_app.frame(480.0, 120.0).expect("f1");
    let sr = sc_app.session.engine.screen_rect("btn").expect("btn rect");
    assert!(
        sr.y.abs() < 2.0,
        "resolved prop scroll_y=100 on ScrollView must shift #btn from y=100 to screen y=0, got {sr:?}"
    );
    let sr2 = sc_app
        .session
        .engine
        .screen_rect("btn2")
        .expect("btn2 rect");
    assert!(
        sr2.y.abs() < 2.0,
        "resolved prop scroll_y=100 on plain Panel (no state scroll_y) must shift #btn2 to screen y=0, got {sr2:?}"
    );
    let _ = sc_app
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 15.0)
        .expect("down btn");
    let up = sc_app
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 40.0, 15.0)
        .expect("up btn");
    assert!(
        up.emitted_actions.iter().any(|a| a.name == "hit_scrolled"),
        "button scrolled via ScrollView prop scroll_y must receive click at screen y=15, got {:?}",
        up.emitted_actions
    );
    let _ = sc_app
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 280.0, 15.0)
        .expect("down btn2");
    let up2 = sc_app
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 280.0, 15.0)
        .expect("up btn2");
    assert!(
        up2.emitted_actions
            .iter()
            .any(|a| a.name == "hit_panel_scrolled"),
        "button scrolled via plain Panel prop scroll_y must receive click at screen (280,15), got {:?}",
        up2.emitted_actions
    );

    // 3. Open ContextMenu with EMPTY menu_items/options must NOT intercept keys from focused Button!
    let aul_empty = r#"
use Studio
Window #root "EmptyMenu":
  Column w=300 h=200:
    Button #btn "Act" w=100 h=30 -> btn_ok
    ContextMenu #empty_ctx open=true menu_items=@items -> bad_ctx
"#;
    let mut em_app = App::new()
        .load_aul(aul_empty)
        .state("items", TypedValue::List(Vec::new()))
        .into_headless()
        .expect("em");
    em_app.frame(300.0, 200.0).expect("f1");
    em_app.session.set_focus(1, Some("btn"), true);
    let o_em = em_app.session.key_event(&enter).expect("enter em");
    assert!(
        o_em.emitted_actions.iter().any(|a| a.name == "btn_ok"),
        "empty open ContextMenu must not intercept Enter from focused Button, got {:?}",
        o_em.emitted_actions
    );

    // 4. Open ContextMenu becoming hidden via binding restores focus to prior Button!
    let aul_hid_ov = r#"
use Studio
Window #root "HiddenOverlayFocus":
  Column w=300 h=200:
    Button #btn "RestoreMe" w=100 h=30 -> restored_ok
    ContextMenu #ctx visible=@show_ctx open=false options="One|Two" -> ctx_act
"#;
    let mut ho_app = App::new()
        .load_aul(aul_hid_ov)
        .state("show_ctx", true)
        .into_headless()
        .expect("ho");
    ho_app.frame(300.0, 200.0).expect("f1");
    ho_app.session.set_focus(1, Some("btn"), true);
    assert!(ho_app.session.engine.open_context_menu("ctx", 20.0, 20.0));
    assert_eq!(ho_app.session.focused_id(1), Some("ctx"));
    // Host hides the open ContextMenu without calling close_overlays
    ho_app.set_state("show_ctx", false);
    ho_app.frame(300.0, 200.0).expect("f2 hidden");
    assert_eq!(
        ho_app.session.focused_id(1),
        Some("btn"),
        "hiding an open tracked overlay must restore focus back to prior visible widget"
    );
    let o_ho = ho_app.session.key_event(&enter).expect("enter restored");
    assert!(
        o_ho.emitted_actions.iter().any(|a| a.name == "restored_ok"),
        "restored Button must receive Enter after overlay hides, got {:?}",
        o_ho.emitted_actions
    );

    // 5. TileGrid inside a false `if` branch still observes external A->B->A reset!
    let aul_if = r#"
use Studio
Window #root "IfSync":
  Column w=400 h=240:
    if show_grid:
      TileGrid #if_grid @assets value=@sel w=360 h=200 tile_w=80 tile_h=80
"#;
    let mut if_app = App::new()
        .load_aul(aul_if)
        .state("show_grid", true)
        .state(
            "assets",
            TypedValue::List(vec![make_tile("a", "A"), make_tile("b", "B")]),
        )
        .state("sel", "a")
        .into_headless()
        .expect("if_app");
    if_app.frame(400.0, 240.0).expect("f1 show");
    let ig_id = if_app
        .session
        .engine
        .instance_id_by_author("if_grid")
        .unwrap();
    // Local override to "b" while one-way prop is "a"
    if_app
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 120.0, 40.0)
        .expect("click b");
    if_app
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 120.0, 40.0)
        .expect("up b");
    // Hide the branch via `if=show_grid` -> false, then drive external A -> B -> A while hidden!
    if_app.set_state("show_grid", false);
    if_app.frame(400.0, 240.0).expect("f2 hide");
    if_app.set_state("sel", "b");
    if_app.frame(400.0, 240.0).expect("f3 ext b");
    if_app.set_state("sel", "a");
    if_app.frame(400.0, 240.0).expect("f4 ext a");
    if_app.set_state("show_grid", true);
    if_app.frame(400.0, 240.0).expect("f5 reshow");
    let sel_after = if_app
        .session
        .engine
        .instances
        .state(&ig_id)
        .and_then(|s| s.get("selected_id"))
        .and_then(TypedValue::as_str)
        .map(str::to_string);
    assert_eq!(
        sel_after.as_deref(),
        Some("a"),
        "TileGrid under false `if` branch must track external A->B->A reset instead of keeping stale 'b'"
    );

    // 6. Widget with z_layer="foreground" inside scrolled ScrollView gets un-scrolled rect in wheel/key/text!
    struct ProbeWidget {
        rects: Arc<Mutex<Vec<(&'static str, Rect)>>>,
    }
    impl WidgetPaintProvider for ProbeWidget {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn on_wheel_at(
            &self,
            ctx: &mut WidgetEventCtx<'_>,
            _x: f32,
            _y: f32,
            _dx: f32,
            _dy: f32,
        ) -> bool {
            self.rects.lock().unwrap().push(("wheel", ctx.rect));
            true
        }
        fn on_key(&self, ctx: &mut WidgetEventCtx<'_>, _key: &UiKeyEvent) -> bool {
            self.rects.lock().unwrap().push(("key", ctx.rect));
            true
        }
        fn on_text_input(&self, ctx: &mut WidgetEventCtx<'_>, _text: &str) -> bool {
            self.rects.lock().unwrap().push(("text", ctx.rect));
            true
        }
    }

    let seen = Arc::new(Mutex::new(Vec::new()));
    let aul_probe = r#"
use Studio
Window #root "ZLayerEvents":
  ScrollView #sv scroll_y=120 w=300 h=200:
    Column w=280:
      Panel #pad w=280 h=80 bg=#10141c
      ZProbe #zp z_layer="foreground" w=120 h=40 hit
      Panel #tail w=280 h=260 bg=#10141c
"#;
    let mut pr_app = App::new()
        .register_widget(
            "ZProbe",
            Arc::new(ProbeWidget {
                rects: Arc::clone(&seen),
            }),
        )
        .load_aul(aul_probe)
        .into_headless()
        .expect("probe");
    pr_app.frame(300.0, 200.0).expect("f1");
    // Layout y=80; z_layer="foreground" escapes ScrollView scroll_y=120, so screen y MUST remain 80.0!
    pr_app
        .session
        .wheel_event(1, 40.0, 95.0, 0.0, -10.0)
        .expect("wheel");
    pr_app.session.set_focus(1, Some("zp"), true);
    pr_app.session.key_event(&enter).expect("key");
    pr_app.session.text_input("x").expect("text");
    let got = seen.lock().unwrap().clone();
    assert_eq!(
        got.len(),
        3,
        "expected wheel, key, text callbacks; got {got:?}"
    );
    for (ev, r) in got {
        assert!(
            (r.y - 80.0).abs() < 1.0,
            "z_layer=foreground widget must receive un-scrolled y=80.0 in {ev}, got {r:?}"
        );
    }
}

#[test]
fn sol62_round5_empty_menu_open_unclipped_dock_float_ooo_overlay_focus_and_focus_style_reresolve() {
    let enter = UiKeyEvent {
        key: "Enter".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let esc = UiKeyEvent {
        key: "Escape".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };

    // 1. open_context_menu on an empty ContextMenu refuses to steal focus from focused Button!
    let aul_empty = r#"
use Studio
Window #root "EmptyOpen":
  Column w=300 h=200:
    Button #btn "Primary" w=100 h=30 -> btn_fire
    ContextMenu #empty_ctx open=false menu_items=@items -> bad_menu_fire
"#;
    let mut eapp = App::new()
        .load_aul(aul_empty)
        .state("items", TypedValue::List(Vec::new()))
        .into_headless()
        .expect("eapp");
    eapp.frame(300.0, 200.0).expect("f1");
    eapp.session.set_focus(1, Some("btn"), true);
    assert!(
        !eapp
            .session
            .engine
            .open_context_menu("empty_ctx", 20.0, 20.0),
        "opening an empty ContextMenu must return false and not steal focus"
    );
    assert_eq!(eapp.session.focused_id(1), Some("btn"));
    let o = eapp.session.key_event(&enter).expect("enter");
    assert!(
        o.emitted_actions.iter().any(|a| a.name == "btn_fire")
            && !o.emitted_actions.iter().any(|a| a.name == "bad_menu_fire"),
        "Enter must still fire #btn, got {:?}",
        o.emitted_actions
    );

    // 2. Floating Dock window dragged outside a `Dock clip=true` is NOT clipped & remains clickable!
    let ws = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["main_p".into()],
        }),
        windows: vec![FloatingPane {
            surface_id: 2,
            root: DockNode::TabGroup {
                selected: 0,
                panes: vec!["flt_p".into()],
            },
            bounds: Rect::new(280.0, 40.0, 200.0, 140.0),
        }],
        pane_meta: IndexMap::new(),
    };
    let ws_json = serde_json::to_string(&ws).unwrap();
    let aul_dock = r#"
use Studio
Window #root "ClippedDockFloat":
  Panel #wrap w=560 h=240:
    Dock #dock clip=true dock_layout=@d.layout w=260 h=200:
      Panel #main_p:
        Text "MAIN_PANE"
      Panel #flt_p:
        Button #flt_btn "FLOAT_ACT" w=120 h=32 -> float_clicked
"#;
    let mut dapp = App::new()
        .load_aul(aul_dock)
        .state("d.layout", ws_json)
        .into_headless()
        .expect("dapp");
    let dl = dapp.frame(560.0, 240.0).expect("dock frame");
    // Verify FLOAT_ACT does NOT appear inside any DisplayCmd::Clip whose rect is the 260x200 Dock!
    fn find_text_in_dock_clip(
        cmds: &[DisplayCmd],
        inside_dock_clip: bool,
        needle: &str,
    ) -> Option<bool> {
        for cmd in cmds {
            match cmd {
                DisplayCmd::DrawGlyphRun { text, .. } if text.contains(needle) => {
                    return Some(inside_dock_clip);
                }
                DisplayCmd::Clip {
                    shape, children, ..
                } => {
                    let is_dock_clip = matches!(
                        shape,
                        axiom_ui::Shape::Rect { w, h, .. } if (*w - 260.0).abs() < 1.0 && (*h - 200.0).abs() < 1.0
                    );
                    if let Some(found) =
                        find_text_in_dock_clip(children, inside_dock_clip || is_dock_clip, needle)
                    {
                        return Some(found);
                    }
                }
                DisplayCmd::Group { children, .. } | DisplayCmd::Layer { children, .. } => {
                    if let Some(found) = find_text_in_dock_clip(children, inside_dock_clip, needle)
                    {
                        return Some(found);
                    }
                }
                _ => {}
            }
        }
        None
    }
    assert_eq!(
        find_text_in_dock_clip(&dl.commands, false, "MAIN_PANE"),
        Some(true),
        "main pane must remain inside Dock's 260x200 clip"
    );
    assert_eq!(
        find_text_in_dock_clip(&dl.commands, false, "FLOAT_ACT"),
        Some(false),
        "floating Dock window chrome & pane must sit outside Dock's 260x200 clip"
    );
    // Click #flt_btn at (310, 82) — completely outside the 260x200 Dock rect!
    let br = dapp
        .session
        .engine
        .screen_rect("flt_btn")
        .expect("flt_btn rect");
    let cx = br.x + br.w * 0.5;
    let cy = br.y + br.h * 0.5;
    assert!(
        cx > 260.0,
        "expected #flt_btn outside dock clip, got {br:?}"
    );
    let _ = dapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, cx, cy)
        .expect("down flt");
    let up = dapp
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, cx, cy)
        .expect("up flt");
    assert!(
        up.emitted_actions.iter().any(|a| a.name == "float_clicked"),
        "clicking floating Dock pane button outside clipped Dock bounds must emit float_clicked, got {:?}",
        up.emitted_actions
    );

    // 3. Out-of-order overlay hides: btn -> A -> B, hide A while B open, close B -> focus returns to btn!
    let aul_ooo = r#"
use Studio
Window #root "OutOfOrderOverlays":
  Column w=320 h=200:
    Button #btn "Origin" w=100 h=30 -> origin_ok
    ContextMenu #menu_a visible=@show_a open=false options="A1|A2" -> a_act
    ContextMenu #menu_b visible=@show_b open=false options="B1|B2" -> b_act
"#;
    let mut oapp = App::new()
        .load_aul(aul_ooo)
        .state("show_a", true)
        .state("show_b", true)
        .into_headless()
        .expect("oapp");
    oapp.frame(320.0, 200.0).expect("f1");
    oapp.session.set_focus(1, Some("btn"), true);
    assert!(oapp.session.engine.open_context_menu("menu_a", 10.0, 10.0));
    assert_eq!(oapp.session.focused_id(1), Some("menu_a"));
    assert!(oapp.session.engine.open_context_menu("menu_b", 40.0, 40.0));
    assert_eq!(oapp.session.focused_id(1), Some("menu_b"));
    // Hide A out-of-order while B stays open!
    oapp.set_state("show_a", false);
    oapp.frame(320.0, 200.0).expect("f2 hide a");
    assert_eq!(
        oapp.session.focused_id(1),
        Some("menu_b"),
        "hiding A while B is focused must keep focus on B"
    );
    // Now close B via Escape -> must carry forward A's saved focus and restore #btn!
    oapp.session.key_event(&esc).expect("esc b");
    assert_eq!(
        oapp.session.focused_id(1),
        Some("btn"),
        "closing B after A hid out-of-order must restore original focus to #btn"
    );

    // 4. Restoring focus during a frame when an overlay hides must immediately resolve `:focus` style!
    let aul_style = r#"
use Studio
style FocusGlow:
  bg=#223344
  focus bg=#ff22aa
Window #root "FocusReresolve":
  Column w=300 h=200:
    Button #btn .FocusGlow "GlowBtn" w=120 h=32 -> ok
    ContextMenu #ctx visible=@show_ctx open=false options="X|Y" -> x_act
"#;
    let mut sapp = App::new()
        .load_aul(aul_style)
        .state("show_ctx", true)
        .into_headless()
        .expect("sapp");
    sapp.frame(300.0, 200.0).expect("f1");
    sapp.session.set_focus(1, Some("btn"), true);
    assert!(sapp.session.engine.open_context_menu("ctx", 20.0, 20.0));
    sapp.frame(300.0, 200.0).expect("f2 ctx open");
    // Hide ctx -> on this very frame, focus restores to #btn AND #btn's resolved `background` must be #ff22aa!
    sapp.set_state("show_ctx", false);
    sapp.frame(300.0, 200.0).expect("f3 ctx hidden");
    assert_eq!(sapp.session.focused_id(1), Some("btn"));
    let btn_id = sapp.session.engine.instance_id_by_author("btn").unwrap();
    let bg_after = sapp
        .session
        .engine
        .resolved_props
        .get(&btn_id)
        .and_then(|p| p.get("background"))
        .cloned();
    assert_eq!(
        bg_after,
        Some(TypedValue::Color(Color::rgb(0xff, 0x22, 0xaa))),
        "restoring focus during frame must immediately re-resolve :focus style to #ff22aa, got {bg_after:?}"
    );
}

#[test]
fn sol62_round6_reopen_popup_tab_menu_positional_options_visible_rect_mixed_layers_and_prelayout_list_sync(
) {
    use axiom_ui::CompositeChildLayer;

    let enter = UiKeyEvent {
        key: "Enter".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let esc = UiKeyEvent {
        key: "Escape".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let tab = UiKeyEvent {
        key: "Tab".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };

    // 1. Reopening an already-open Popup while an Input inside it is focused preserves the
    // original pre-popup Button as the Escape restore target!
    let aul_reopen = r#"
use Studio
Window #root "ReopenPopup":
  Column w=360 h=240:
    Button #origin_btn "Open" w=100 h=30 -> origin_act
    Popup #pop open=false w=200 h=100:
      Input #pop_input "hello" w=160 h=28
"#;
    let mut rapp = App::new()
        .load_aul(aul_reopen)
        .into_headless()
        .expect("rapp");
    rapp.frame(360.0, 240.0).expect("f1");
    rapp.session.set_focus(1, Some("origin_btn"), true);
    assert!(rapp.session.engine.open_context_menu("pop", 20.0, 40.0));
    rapp.frame(360.0, 240.0).expect("f2 open");
    rapp.session.set_focus(1, Some("pop_input"), true);
    assert_eq!(rapp.session.focused_id(1), Some("pop_input"));
    // Reposition the same popup while pop_input has focus
    assert!(rapp.session.engine.open_context_menu("pop", 80.0, 60.0));
    rapp.session.key_event(&esc).expect("esc");
    assert_eq!(
        rapp.session.focused_id(1),
        Some("origin_btn"),
        "repositioning an open Popup must keep original pre-popup Button as Escape restore target"
    );

    // 2. Pressing Tab while a ContextMenu is open dismisses the menu and advances focus cleanly
    // so subsequent Enter invokes the newly focused Button!
    let aul_tab = r#"
use Studio
Window #root "TabMenu":
  Column w=320 h=200:
    Button #b1 "First" w=100 h=30 -> first_act
    Button #b2 "Second" w=100 h=30 -> second_act
    ContextMenu #ctx open=false options="M1|M2" -> menu_act
"#;
    let mut tapp = App::new().load_aul(aul_tab).into_headless().expect("tapp");
    tapp.frame(320.0, 200.0).expect("f1");
    tapp.session.set_focus(1, Some("b1"), true);
    assert!(tapp.session.engine.open_context_menu("ctx", 20.0, 20.0));
    tapp.session.key_event(&tab).expect("tab from menu");
    assert_eq!(
        tapp.session.focused_id(1),
        Some("b2"),
        "Tab from open menu must dismiss menu and advance focus to #b2"
    );
    let ent = tapp.session.key_event(&enter).expect("enter b2");
    assert!(
        ent.emitted_actions.iter().any(|a| a.name == "second_act")
            && !ent.emitted_actions.iter().any(|a| a.name == "menu_act"),
        "Enter after Tab away from menu must invoke #b2, got {:?}",
        ent.emitted_actions
    );

    // 3. ContextMenu with `menu_items=Null` + valid `options`, AND pre-frame positional options
    // both open cleanly via shared `can_open_overlay` hook!
    let aul_opts = r#"
use Studio
Window #root "MenuOpts":
  Column w=300 h=200:
    ContextMenu #null_list open=false menu_items=@maybe_items options="Open|Save" -> act1
    ContextMenu #pos_opts "Cut|Copy" open=false -> act2
"#;
    let mut oapp = App::new()
        .load_aul(aul_opts)
        .state("maybe_items", TypedValue::Null)
        .into_headless()
        .expect("oapp");
    // BEFORE first frame: positional options must already be recognized!
    assert!(
        oapp.session
            .engine
            .open_context_menu("pos_opts", 10.0, 10.0),
        "positional ContextMenu options must be recognized before first frame"
    );
    oapp.frame(300.0, 200.0).expect("f1");
    assert!(
        oapp.session
            .engine
            .open_context_menu("null_list", 20.0, 20.0),
        "ContextMenu with menu_items=Null must fall back to non-empty options"
    );

    // 4. `visible_rect` includes floating Dock pane outside `Dock clip=true`, while still
    // clipping against a higher ancestor `Panel clip=true`!
    let ws = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["m_p".into()],
        }),
        windows: vec![FloatingPane {
            surface_id: 2,
            root: DockNode::TabGroup {
                selected: 0,
                panes: vec!["f_p".into()],
            },
            bounds: Rect::new(280.0, 40.0, 200.0, 140.0),
        }],
        pane_meta: IndexMap::new(),
    };
    let aul_vr = r#"
use Studio
Window #root "VisRectFloat":
  Panel #outer clip=true w=360 h=240:
    Dock #dock clip=true dock_layout=@d.layout w=260 h=200:
      Panel #m_p:
        Text "M"
      Panel #f_p:
        Button #f_btn "FLT" w=160 h=32 -> ok
"#;
    let mut vrapp = App::new()
        .load_aul(aul_vr)
        .state("d.layout", serde_json::to_string(&ws).unwrap())
        .into_headless()
        .expect("vrapp");
    vrapp.frame(560.0, 240.0).expect("f1");
    let vis = vrapp
        .session
        .engine
        .visible_rect("f_btn")
        .expect("floating button outside Dock clip=true must still have visible_rect");
    // Dock ends at x=260, floating btn starts at x~280, outer clip ends at x=360!
    assert!(
        vis.x >= 278.0 && (vis.right() - 360.0).abs() <= 2.0,
        "visible_rect must skip Dock clip (x=260) while still intersecting outer clip (x=360), got {vis:?}"
    );

    // 5. Mixed composite layers `[unclipped_0, clipped_1]` preserve provider order in BOTH paint & hits!
    struct MixedLayerHost;
    impl WidgetPaintProvider for MixedLayerHost {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn composite_child_layers_ctx(
            &self,
            _ctx: &axiom_ui::WidgetPaintCtx<'_>,
            _child_ids: &[String],
        ) -> Option<Vec<CompositeChildLayer>> {
            Some(vec![
                CompositeChildLayer {
                    chrome_cmds: Vec::new(),
                    chrome_hit_shape: None,
                    child_ids: vec!["unclipped_first".into()],
                    unclipped: true,
                },
                CompositeChildLayer {
                    chrome_cmds: Vec::new(),
                    chrome_hit_shape: None,
                    child_ids: vec!["clipped_second".into()],
                    unclipped: false,
                },
            ])
        }
        fn layout_children_override(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _child_ids: &[String],
        ) -> Option<IndexMap<String, Option<Rect>>> {
            let mut m = IndexMap::new();
            // unclipped_first spans x=0..220 (overlaps clipped_second at x=0..100 and extends outside clip x=120!)
            m.insert(
                "unclipped_first".into(),
                Some(Rect::new(0.0, 0.0, 220.0, 80.0)),
            );
            // clipped_second spans x=0..100 inside the clip=true host (w=120)
            m.insert(
                "clipped_second".into(),
                Some(Rect::new(0.0, 0.0, 100.0, 80.0)),
            );
            Some(m)
        }
    }
    let aul_mix = r#"
use Studio
Window #root "MixedLayers":
  Panel #wrap w=300 h=120:
    MixedHost #mh clip=true w=120 h=80:
      Button #unclipped_first "UNCLIP" w=220 h=80 -> hit_first
      Button #clipped_second "CLIPPED" w=100 h=80 -> hit_second
"#;
    let mut mapp = App::new()
        .register_widget("MixedHost", Arc::new(MixedLayerHost))
        .load_aul(aul_mix)
        .into_headless()
        .expect("mapp");
    let mdl = mapp.frame(300.0, 120.0).expect("mix frame");
    let mut texts = Vec::new();
    collect_glyph_texts(&mdl.commands, &mut texts);
    let idx_first = texts.iter().position(|t| t == "UNCLIP").expect("UNCLIP");
    let idx_second = texts.iter().position(|t| t == "CLIPPED").expect("CLIPPED");
    assert!(
        idx_first < idx_second,
        "provider order [unclipped_first, clipped_second] must paint CLIPPED above UNCLIP; got {texts:?}"
    );
    // Inside overlap (50, 40): clipped_second is painted LATER so it must win hit test!
    assert_eq!(
        mapp.session.hit_test(1, 50.0, 40.0).map(|h| h.author_id),
        Some("clipped_second".into()),
        "later clipped layer must beat earlier unclipped layer inside overlap"
    );
    // Outside host clip (180, 40): unclipped_first extends past w=120 and must still be hit!
    assert_eq!(
        mapp.session.hit_test(1, 180.0, 40.0).map(|h| h.author_id),
        Some("unclipped_first".into()),
        "earlier unclipped layer must still hit outside host clip=true boundary"
    );

    // 6 & 7. `on_props_sync` receives borrowed `TypedValue::List` bindings (zero-clone) AND runs
    // BEFORE `build_layout_node` so auto-sized intrinsic measurement sees synced state immediately!
    struct ListSizedWidget;
    impl WidgetPaintProvider for ListSizedWidget {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn on_props_sync(
            &self,
            props: &IndexMap<String, TypedValue>,
            state: &mut IndexMap<String, TypedValue>,
        ) {
            if let Some(TypedValue::List(items)) = props.get("items") {
                state.insert("cached_count".into(), TypedValue::Int(items.len() as i64));
            }
        }
        fn preferred_size(
            &self,
            _props: &IndexMap<String, TypedValue>,
            state: &IndexMap<String, TypedValue>,
        ) -> Option<(f32, f32)> {
            let n = state
                .get("cached_count")
                .and_then(TypedValue::as_f64)
                .unwrap_or(0.0) as f32;
            Some((100.0, (n * 25.0).max(20.0)))
        }
    }
    let aul_ls = r#"
use Studio
Window #root "ListSyncSize":
  Column w=200 h=300:
    ListSized #ls items=@rows
"#;
    let mut lapp = App::new()
        .register_widget("ListSized", Arc::new(ListSizedWidget))
        .load_aul(aul_ls)
        .state(
            "rows",
            TypedValue::List(vec![
                TypedValue::String("r1".into()),
                TypedValue::String("r2".into()),
                TypedValue::String("r3".into()),
            ]),
        )
        .into_headless()
        .expect("lapp");
    // Very first frame: on_props_sync must see borrowed `rows` (3 items) BEFORE layout measures height = 75!
    lapp.frame(200.0, 300.0).expect("f1");
    let r1 = lapp.session.engine.screen_rect("ls").expect("ls rect 1");
    assert!(
        (r1.h - 75.0).abs() < 1.0,
        "initial frame must sync borrowed list into state BEFORE preferred_size (expected h=75, got {r1:?})"
    );
    // Verify `items` was NOT cloned into retained `resolved_props`!
    let ls_id = lapp.session.engine.instance_id_by_author("ls").unwrap();
    assert!(
        !lapp
            .session
            .engine
            .resolved_props
            .get(&ls_id)
            .is_some_and(|p| p.contains_key("items")),
        "borrowed list must not be cloned into retained resolved_props"
    );
    // Update `rows` to 5 items -> next frame must re-sync & re-measure height = 125!
    lapp.set_state(
        "rows",
        TypedValue::List((0..5).map(TypedValue::Int).collect()),
    );
    lapp.frame(200.0, 300.0).expect("f2");
    let r2 = lapp.session.engine.screen_rect("ls").expect("ls rect 2");
    assert!(
        (r2.h - 125.0).abs() < 1.0,
        "updated borrowed list must re-sync & re-measure auto-sized widget (expected h=125, got {r2:?})"
    );
}

#[test]
fn sol62_round7_p1_shadowed_hidden_list_popup_tab_click_auto_dim_unclipped_scroll_and_partial_preframe(
) {
    use axiom_ui::CompositeChildLayer;

    let tab = UiKeyEvent {
        key: "Tab".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let backspace = UiKeyEvent {
        key: "Backspace".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };

    // 1. [P1] Hidden widget with positional `@choices` shadowed by named `options="Open|Save"`
    // must NOT overwrite host reactive `choices` list!
    let aul_shadow = r#"
use Studio
Window #root "ShadowHidden":
  Column w=300 h=200:
    if show_menu:
      ContextMenu #hid_ctx @choices options="Open|Save" open=false
"#;
    let orig_choices = TypedValue::List(vec![
        TypedValue::String("One".into()),
        TypedValue::String("Two".into()),
    ]);
    let mut shapp = App::new()
        .load_aul(aul_shadow)
        .state("show_menu", false)
        .state("choices", orig_choices.clone())
        .into_headless()
        .expect("shapp");
    shapp.frame(300.0, 200.0).expect("f1");
    assert_eq!(
        shapp.session.engine.reactive.inputs().get("choices"),
        Some(&orig_choices),
        "P1: shadowed positional list on hidden widget must never corrupt host reactive binding"
    );

    // 2 & 3. ContextMenu inside an open Popup:
    //   - Tab closes ONLY the context menu (keeps Popup open!) and advances to next Input inside Popup
    //   - Clicking an Input inside Popup outside the open ContextMenu closes the ContextMenu and routes Backspace to the Input!
    let aul_pop = r#"
use Studio
Window #root "PopupWithMenu":
  Column w=400 h=300:
    Button #bg_btn "Bg" w=80 h=28 -> bg_act
    Popup #pop open=false w=260 h=180:
      Column w=240 h=160 gap=6:
        Input #in1 <-> t1 w=200 h=28
        Input #in2 <-> t2 w=200 h=28
        ContextMenu #pop_ctx open=false options="Copy|Paste" -> ctx_act
"#;
    let mut papp = App::new()
        .load_aul(aul_pop)
        .state("t1", "abc")
        .state("t2", "xyz")
        .into_headless()
        .expect("papp");
    papp.frame(400.0, 300.0).expect("f1");
    assert!(papp.session.engine.open_context_menu("pop", 20.0, 40.0));
    papp.frame(400.0, 300.0).expect("f2 pop open");
    papp.session.set_focus(1, Some("in1"), true);
    assert!(papp
        .session
        .engine
        .open_context_menu("pop_ctx", 140.0, 140.0));
    papp.frame(400.0, 300.0).expect("f3 ctx open");
    // Press Tab: must close ONLY #pop_ctx, keep #pop open, and move focus from #in1 -> #in2!
    papp.session.key_event(&tab).expect("tab in popup");
    let pop_id = papp.session.engine.instance_id_by_author("pop").unwrap();
    let pop_open = papp
        .session
        .engine
        .instances
        .state(&pop_id)
        .and_then(|s| s.get("open"))
        .and_then(TypedValue::as_bool);
    assert_eq!(pop_open, Some(true), "Tab must NOT close parent Popup");
    assert_eq!(
        papp.session.focused_id(1),
        Some("in2"),
        "Tab must advance focus from #in1 to #in2 inside the still-open Popup"
    );

    // Reopen #pop_ctx, then click #in1 (inside #pop, outside #pop_ctx) and press Backspace!
    assert!(papp
        .session
        .engine
        .open_context_menu("pop_ctx", 180.0, 160.0));
    papp.frame(400.0, 300.0).expect("f4 ctx reopen");
    let in1_r = papp.session.engine.screen_rect("in1").expect("in1 rect");
    let _ = papp
        .session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            in1_r.x + 12.0,
            in1_r.y + 12.0,
        )
        .expect("click in1");
    let _ = papp
        .session
        .pointer_event(
            1,
            "pointerup",
            PointerButton::Left,
            in1_r.x + 12.0,
            in1_r.y + 12.0,
        )
        .expect("up in1");
    assert_eq!(papp.session.focused_id(1), Some("in1"));
    let bs = papp.session.key_event(&backspace).expect("backspace in1");
    assert!(
        bs.hit_author_id.as_deref() == Some("in1"),
        "Backspace after clicking #in1 inside Popup must target #in1 (not unfocused menu), got {:?}",
        bs.hit_author_id
    );

    // 4. Explicit `w=auto h=auto` custom widget re-measures when `on_props_sync` updates state!
    struct AutoListWidget;
    impl WidgetPaintProvider for AutoListWidget {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn on_props_sync(
            &self,
            props: &IndexMap<String, TypedValue>,
            state: &mut IndexMap<String, TypedValue>,
        ) {
            if let Some(TypedValue::List(items)) = props.get("items") {
                state.insert("n".into(), TypedValue::Int(items.len() as i64));
            }
        }
        fn preferred_size(
            &self,
            _props: &IndexMap<String, TypedValue>,
            state: &IndexMap<String, TypedValue>,
        ) -> Option<(f32, f32)> {
            let n = state.get("n").and_then(TypedValue::as_f64).unwrap_or(1.0) as f32;
            Some((80.0, n * 30.0))
        }
    }
    let aul_auto = r#"
use Studio
Window #root "ExplicitAuto":
  Column w=200 h=300:
    AutoList #al items=@rows w=auto h=auto
"#;
    let mut aapp = App::new()
        .register_widget("AutoList", Arc::new(AutoListWidget))
        .load_aul(aul_auto)
        .state("rows", TypedValue::List(vec![TypedValue::Int(1)]))
        .into_headless()
        .expect("aapp");
    aapp.frame(200.0, 300.0).expect("f1");
    assert!((aapp.session.engine.screen_rect("al").unwrap().h - 30.0).abs() < 1.0);
    aapp.set_state(
        "rows",
        TypedValue::List((0..4).map(TypedValue::Int).collect()),
    );
    aapp.frame(200.0, 300.0).expect("f2");
    let al_r2 = aapp.session.engine.screen_rect("al").unwrap();
    assert!(
        (al_r2.h - 120.0).abs() < 1.0,
        "explicit w=auto h=auto widget must invalidate layout when on_props_sync changes state, got {al_r2:?}"
    );

    // 5. Unclipped composite layer inside a scrolled composite host skips the host's own scroll in screen_rect!
    struct ScrolledCompositeHost;
    impl WidgetPaintProvider for ScrolledCompositeHost {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn composite_child_layers_ctx(
            &self,
            _ctx: &axiom_ui::WidgetPaintCtx<'_>,
            _child_ids: &[String],
        ) -> Option<Vec<CompositeChildLayer>> {
            Some(vec![CompositeChildLayer {
                chrome_cmds: Vec::new(),
                chrome_hit_shape: None,
                child_ids: vec!["unscrolled_child".into()],
                unclipped: true,
            }])
        }
        fn layout_children_override(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _child_ids: &[String],
        ) -> Option<IndexMap<String, Option<Rect>>> {
            let mut m = IndexMap::new();
            m.insert(
                "unscrolled_child".into(),
                Some(Rect::new(10.0, 60.0, 100.0, 30.0)),
            );
            Some(m)
        }
    }
    let aul_sc = r#"
use Studio
Window #root "ScrolledComposite":
  ScrolledHost #sh scroll_y=50 w=200 h=200:
    Button #unscrolled_child "Unscrolled" w=100 h=30 -> ok
"#;
    let mut scapp = App::new()
        .register_widget("ScrolledHost", Arc::new(ScrolledCompositeHost))
        .load_aul(aul_sc)
        .into_headless()
        .expect("scapp");
    scapp.frame(200.0, 200.0).expect("f1");
    let uc_r = scapp
        .session
        .engine
        .screen_rect("unscrolled_child")
        .expect("uc rect");
    assert!(
        (uc_r.y - 60.0).abs() < 1.0,
        "unclipped composite layer child must skip host's own scroll_y=50 in screen_rect (expected y=60, got {uc_r:?})"
    );

    // 6. Partial pre-frame `resolved_props` (from set_state on bound `disabled` before frame 1)
    // must still allow `open_context_menu` to read literal `options="Open|Save"`!
    let aul_pre = r#"
use Studio
Window #root "PartialPreFrame":
  Column w=300 h=200:
    ContextMenu #pre_ctx open=false disabled=@is_dis options="Open|Save" -> pre_act
"#;
    let mut preapp = App::new()
        .load_aul(aul_pre)
        .state("is_dis", false)
        .into_headless()
        .expect("preapp");
    // Trigger sync_bound_resolved_prop BEFORE the first frame!
    preapp.set_state("is_dis", false);
    assert!(
        preapp
            .session
            .engine
            .open_context_menu("pre_ctx", 15.0, 15.0),
        "partial pre-frame resolved_props entry must still resolve literal options in open_context_menu"
    );
}

#[test]
fn sol62_round8_p1_shadowed_list_bindings_dock_chrome_scroll_between_frame_aba_and_preframe_guards()
{
    // 1. [P1] ContextMenu with BOTH positional `@choices` AND named `options=@overrides` (both lists)
    // must NOT corrupt or drop either reactive input during resolve/sync!
    let aul_dbl = r#"
use Studio
Window #root "DoubleList":
  ContextMenu #menu @choices options=@overrides visible=false open=false
"#;
    let choices = TypedValue::List(vec![TypedValue::String("C1".into())]);
    let overrides = TypedValue::List(vec![
        TypedValue::String("O1".into()),
        TypedValue::String("O2".into()),
    ]);
    let mut dbl = App::new()
        .load_aul(aul_dbl)
        .state("choices", choices.clone())
        .state("overrides", overrides.clone())
        .into_headless()
        .expect("dbl");
    dbl.frame(300.0, 200.0).expect("f1");
    assert_eq!(
        dbl.session.engine.reactive.inputs().get("choices"),
        Some(&choices),
        "P1: shadowed positional list `choices` must stay intact"
    );
    assert_eq!(
        dbl.session.engine.reactive.inputs().get("overrides"),
        Some(&overrides),
        "P1: winning named list `overrides` must stay intact and not disappear"
    );

    // 2. Dock with nonzero `scroll_y` must keep its main tab strip un-scrolled so clicking the
    // visible tab at y=14 still switches panes!
    let ws = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["p1".into(), "p2".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let aul_dock = r#"
use Studio
Window #root "ScrolledDockChrome":
  Dock #dock scroll_y=60 dock_layout=@d.layout w=400 h=240:
    Panel #p1:
      Text "BODY_1"
    Panel #p2:
      Text "BODY_2"
"#;
    let mut dapp = App::new()
        .load_aul(aul_dock)
        .state("d.layout", serde_json::to_string(&ws).unwrap())
        .into_headless()
        .expect("dapp");
    dapp.frame(400.0, 240.0).expect("f1");
    // Click 2nd tab at un-scrolled tab strip (x=80, y=14)!
    let _ = dapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 80.0, 14.0)
        .expect("down tab2");
    let _ = dapp
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 80.0, 14.0)
        .expect("up tab2");
    let dl2 = dapp.frame(400.0, 240.0).expect("f2");
    assert!(
        find_glyph_index(&dl2.commands, "BODY_2").is_some(),
        "Dock tab strip must remain un-scrolled and clickable at y=14 even with scroll_y=60"
    );

    // 3. Between-frame one-way A -> local C -> set_state(B) -> set_state(A) -> frame() must reset to A!
    let aul_aba = r#"
use Studio
Window #root "BetweenFrameABA":
  TileGrid #grid @assets value=@sel w=360 h=200 tile_w=80 tile_h=80
"#;
    let mut aba = App::new()
        .load_aul(aul_aba)
        .state(
            "assets",
            TypedValue::List(vec![
                make_tile("a", "A"),
                make_tile("b", "B"),
                make_tile("c", "C"),
            ]),
        )
        .state("sel", "a")
        .into_headless()
        .expect("aba");
    aba.frame(360.0, 200.0).expect("f1");
    // Click tile "c" locally (3rd tile at x ~ 200, y ~ 40)
    let _ = aba
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 200.0, 40.0)
        .expect("down c");
    let _ = aba
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 200.0, 40.0)
        .expect("up c");
    let gid = aba.session.engine.instance_id_by_author("grid").unwrap();
    assert_eq!(
        aba.session
            .engine
            .instances
            .state(&gid)
            .and_then(|s| s.get("selected_id"))
            .and_then(TypedValue::as_str),
        Some("c")
    );
    // Between frames: set_state("sel", "b") then set_state("sel", "a") WITHOUT intervening frame()!
    aba.set_state("sel", "b");
    aba.set_state("sel", "a");
    aba.frame(360.0, 200.0).expect("f2");
    assert_eq!(
        aba.session
            .engine
            .instances
            .state(&gid)
            .and_then(|s| s.get("selected_id"))
            .and_then(TypedValue::as_str),
        Some("a"),
        "between-frame external A->B->A reset must clear local selection 'c' back to 'a'"
    );

    // 4. Pre-first-frame `visible=@show` (false) and `disabled=@locked` (true) must block open_context_menu!
    let aul_guards = r#"
use Studio
Window #root "PreFrameGuards":
  Column w=300 h=200:
    Button #btn "KeepFocus" w=100 h=30 -> ok
    Panel #hid_anc visible=@show_anc w=100 h=40:
      ContextMenu #ctx_anc open=false options="X|Y"
    ContextMenu #ctx_hid visible=@show_menu open=false options="X|Y"
    ContextMenu #ctx_dis disabled=@locked open=false options="X|Y"
"#;
    let mut gapp = App::new()
        .load_aul(aul_guards)
        .state("show_anc", false)
        .state("show_menu", false)
        .state("locked", true)
        .into_headless()
        .expect("gapp");
    // BEFORE first frame!
    gapp.session.set_focus(1, Some("btn"), true);
    assert!(
        !gapp.session.engine.open_context_menu("ctx_anc", 10.0, 10.0),
        "pre-frame hidden ancestor binding must block open_context_menu"
    );
    assert!(
        !gapp.session.engine.open_context_menu("ctx_hid", 10.0, 10.0),
        "pre-frame visible=@show_menu=false must block open_context_menu"
    );
    assert!(
        !gapp.session.engine.open_context_menu("ctx_dis", 10.0, 10.0),
        "pre-frame disabled=@locked=true must block open_context_menu"
    );
    assert_eq!(gapp.session.focused_id(1), Some("btn"));
}

#[test]
fn sol62_round9_scalar_sync_invalidation_twoway_list_edits_omitted_composite_zlayer_visrect_and_set_focus_menu_bind(
) {
    use axiom_ui::CompositeChildLayer;

    let tab = UiKeyEvent {
        key: "Tab".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };

    // 1. Auto-sized custom widget deriving preferred_size from a scalar non-LAYOUT_KEYS binding
    // (`item_count=@count`) must invalidate layout when `set_state` updates it before the next frame!
    struct ScalarSizedWidget;
    impl WidgetPaintProvider for ScalarSizedWidget {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn on_props_sync(
            &self,
            props: &IndexMap<String, TypedValue>,
            state: &mut IndexMap<String, TypedValue>,
        ) {
            if let Some(n) = props.get("value").and_then(TypedValue::as_f64) {
                state.insert("cnt".into(), TypedValue::Int(n as i64));
            }
        }
        fn preferred_size(
            &self,
            _props: &IndexMap<String, TypedValue>,
            state: &IndexMap<String, TypedValue>,
        ) -> Option<(f32, f32)> {
            let n = state.get("cnt").and_then(TypedValue::as_f64).unwrap_or(1.0) as f32;
            Some((120.0, n * 24.0))
        }
    }
    let aul_sc = r#"
use Studio
Window #root "ScalarSyncSize":
  Column w=200 h=300:
    ScalarSized #ss value=@count
"#;
    let mut scapp = App::new()
        .register_widget("ScalarSized", Arc::new(ScalarSizedWidget))
        .load_aul(aul_sc)
        .state("count", 2i64)
        .into_headless()
        .expect("scapp");
    scapp.frame(200.0, 300.0).expect("f1");
    assert!((scapp.session.engine.screen_rect("ss").unwrap().h - 48.0).abs() < 1.0);
    scapp.set_state("count", 5i64);
    scapp.frame(200.0, 300.0).expect("f2");
    let r2 = scapp.session.engine.screen_rect("ss").unwrap();
    assert!(
        (r2.h - 120.0).abs() < 1.0,
        "immediate scalar sync on auto-sized widget must invalidate layout (expected h=120, got {r2:?})"
    );

    // 2. Two consecutive input edits on a two-way `<->` list binding BEFORE the next frame must
    // preserve the first edit (never overwrite it with stale `resolved_props`)!
    struct AppendListWidget;
    impl WidgetPaintProvider for AppendListWidget {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn on_pointer_event(
            &self,
            ctx: &mut WidgetEventCtx<'_>,
            kind: &str,
            button: PointerButton,
            _x: f32,
            _y: f32,
        ) -> bool {
            if kind == "pointerdown" && button == PointerButton::Left {
                let mut cur = match ctx.props.get("value") {
                    Some(TypedValue::List(l)) => l.clone(),
                    _ => Vec::new(),
                };
                cur.push(TypedValue::Int((cur.len() + 1) as i64));
                ctx.propose_bind_write(TypedValue::List(cur));
                return true;
            }
            false
        }
    }
    let aul_tw = r#"
use Studio
Window #root "TwoWayList":
  AppendList #al <-> tags w=120 h=40 hit
"#;
    let mut twapp = App::new()
        .register_widget("AppendList", Arc::new(AppendListWidget))
        .load_aul(aul_tw)
        .state("tags", TypedValue::List(vec![TypedValue::Int(1)]))
        .into_headless()
        .expect("twapp");
    twapp.frame(200.0, 100.0).expect("f1");
    // Two clicks back-to-back with NO frame() in between!
    twapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 20.0, 20.0)
        .expect("click 1");
    twapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 20.0, 20.0)
        .expect("click 2");
    assert_eq!(
        twapp.session.engine.reactive.inputs().get("tags"),
        Some(&TypedValue::List(vec![
            TypedValue::Int(1),
            TypedValue::Int(2),
            TypedValue::Int(3),
        ])),
        "second click before next frame must see committed list write from first click"
    );

    // 3. Composite provider omitting an inactive child must keep that child out of Tab focus
    // traversal, typing, AND `visible_rect`!
    struct ActiveOnlyHost;
    impl WidgetPaintProvider for ActiveOnlyHost {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn composite_child_layers_ctx(
            &self,
            _ctx: &axiom_ui::WidgetPaintCtx<'_>,
            _child_ids: &[String],
        ) -> Option<Vec<CompositeChildLayer>> {
            Some(vec![CompositeChildLayer {
                chrome_cmds: Vec::new(),
                chrome_hit_shape: None,
                child_ids: vec!["shown_in".into()],
                unclipped: false,
            }])
        }
    }
    let aul_comp = r#"
use Studio
Window #root "CompositeHidden":
  Column w=300 h=200:
    ActiveOnly #host w=260 h=120:
      Input #shown_in <-> s_val w=180 h=28
      Input #omitted_in <-> o_val w=180 h=28
"#;
    let mut capp = App::new()
        .register_widget("ActiveOnly", Arc::new(ActiveOnlyHost))
        .load_aul(aul_comp)
        .state("s_val", "a")
        .state("o_val", "b")
        .into_headless()
        .expect("capp");
    capp.frame(300.0, 200.0).expect("f1");
    assert!(
        capp.session.engine.visible_rect("omitted_in").is_none(),
        "omitted composite child must return None from visible_rect"
    );
    capp.session.set_focus(1, Some("shown_in"), true);
    capp.session.key_event(&tab).expect("tab 1");
    assert_eq!(
        capp.session.focused_id(1),
        Some("shown_in"),
        "Tab must skip omitted composite child #omitted_in"
    );

    // 4. `visible_rect` must stop walking clips at global `z_layer="foreground"` boundary!
    let aul_zg = r#"
use Studio
Window #root "ZLayerVisRect":
  ScrollView #sv scroll_y=120 w=240 h=80:
    Column w=220:
      Panel #top w=220 h=100 bg=#10141c
      Button #fg_btn "FG" z_layer="foreground" w=100 h=30 -> ok
      Panel #bot w=220 h=200 bg=#10141c
"#;
    let mut zapp = App::new().load_aul(aul_zg).into_headless().expect("zapp");
    zapp.frame(300.0, 240.0).expect("f1");
    // fg_btn is at y=100..130, which is OUTSIDE ScrollView's y=0..80 clip, yet painted in foreground!
    let fg_vis =
        zapp.session.engine.visible_rect("fg_btn").expect(
            "z_layer=foreground widget outside ScrollView clip must still have visible_rect",
        );
    assert!(
        (fg_vis.y - 100.0).abs() < 1.0 && (fg_vis.h - 30.0).abs() < 1.0,
        "foreground visible_rect must not be clipped by ancestor ScrollView, got {fg_vis:?}"
    );

    // 5. Programmatic `set_focus` away from a ContextMenu with `open=@!menu_open` syncs `menu_open`
    // to `false` WITHOUT overwriting its `<-> selected` item selection binding!
    let aul_mbind = r#"
use Studio
Window #root "SetFocusMenuBind":
  Column w=300 h=200:
    Button #other "Other" w=100 h=30 -> ok
    ContextMenu #ctx open=@!menu_open <-> selected options="A|B"
"#;
    let mut mbapp = App::new()
        .load_aul(aul_mbind)
        .state("menu_open", false)
        .state("selected", "KeepSelected")
        .into_headless()
        .expect("mbapp");
    mbapp.frame(300.0, 200.0).expect("f1");
    mbapp.set_state("menu_open", true);
    assert!(mbapp.session.engine.open_context_menu("ctx", 20.0, 20.0));
    assert_eq!(mbapp.session.state_bool("menu_open"), Some(true));
    mbapp.session.set_focus(1, Some("other"), true);
    assert_eq!(
        mbapp.session.state_bool("menu_open"),
        Some(false),
        "programmatic set_focus dismissing a ContextMenu with open=@!menu_open must sync open binding to false"
    );
    assert_eq!(
        mbapp.session.state_str("selected"),
        Some("KeepSelected"),
        "P1: dismissing ContextMenu without choosing an item must NEVER overwrite <-> selected with Bool(false)"
    );
}

#[test]
fn sol62_round10_p1_menu_sel_preserved_borrowed_layout_text_aliased_list_inactive_state_a11y_focus_guard_empty_click_and_drop_rect(
) {
    use axiom_ui::CompositeChildLayer;

    let tab = UiKeyEvent {
        key: "Tab".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };

    // 1. [P1] Tab dismissing `ContextMenu #ctx <-> selected` must NOT overwrite `selected` with Bool(false)!
    let aul_sel = r#"
use Studio
Window #root "MenuSelKeep":
  Column w=300 h=200:
    Button #b1 "B1" w=90 h=28 -> ok1
    Button #b2 "B2" w=90 h=28 -> ok2
    ContextMenu #ctx open=@!menu_open <-> selected options="Alpha|Beta"
"#;
    let mut selapp = App::new()
        .load_aul(aul_sel)
        .state("menu_open", false)
        .state("selected", "Alpha")
        .into_headless()
        .expect("selapp");
    selapp.frame(300.0, 200.0).expect("f1");
    selapp.session.set_focus(1, Some("b1"), true);
    selapp.set_state("menu_open", true);
    assert!(selapp.session.engine.open_context_menu("ctx", 15.0, 15.0));
    selapp.session.key_event(&tab).expect("tab");
    assert_eq!(selapp.session.state_bool("menu_open"), Some(false));
    assert_eq!(
        selapp.session.state_str("selected"),
        Some("Alpha"),
        "P1: Tab dismissing ContextMenu must preserve `<-> selected` string"
    );

    // 2 & 3. Borrowed `<->` list is visible in `preferred_size_measured` AND `on_text_input`, AND
    // aliased `items=@tags <-> tags` supplies BOTH `items` and `value`!
    struct AliasedListWidget;
    impl WidgetPaintProvider for AliasedListWidget {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn preferred_size_measured(
            &self,
            props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _measurer: &dyn axiom_ui::TextMeasurer,
        ) -> Option<(f32, f32)> {
            let n = match props.get("value") {
                Some(TypedValue::List(l)) => l.len() as f32,
                _ => 0.0,
            };
            Some((120.0, (n * 20.0).max(20.0)))
        }
        fn on_text_input(&self, ctx: &mut WidgetEventCtx<'_>, text: &str) -> bool {
            let items_len = match ctx.props.get("items") {
                Some(TypedValue::List(l)) => l.len(),
                _ => 0,
            };
            let mut cur = match ctx.props.get("value") {
                Some(TypedValue::List(l)) => l.clone(),
                _ => Vec::new(),
            };
            // Verify BOTH aliased properties saw the full list!
            assert_eq!(
                items_len,
                cur.len(),
                "aliased items and value must both receive list"
            );
            cur.push(TypedValue::String(text.to_string()));
            ctx.propose_bind_write(TypedValue::List(cur));
            true
        }
    }
    let aul_alias = r#"
use Studio
Window #root "AliasedList":
  Column w=240 h=200:
    AliasedList #al items=@tags <-> tags hit
"#;
    let mut alapp = App::new()
        .register_widget("AliasedList", Arc::new(AliasedListWidget))
        .load_aul(aul_alias)
        .state(
            "tags",
            TypedValue::List(vec![
                TypedValue::String("t1".into()),
                TypedValue::String("t2".into()),
            ]),
        )
        .into_headless()
        .expect("alapp");
    alapp.frame(240.0, 200.0).expect("f1");
    let al_r = alapp.session.engine.screen_rect("al").expect("al rect");
    assert!(
        (al_r.h - 40.0).abs() < 1.0,
        "preferred_size_measured must see borrowed `<->` list value (expected h=40, got {al_r:?})"
    );
    alapp.session.set_focus(1, Some("al"), true);
    alapp.session.text_input("t3").expect("text t3");
    assert_eq!(
        alapp.session.engine.reactive.inputs().get("tags"),
        Some(&TypedValue::List(vec![
            TypedValue::String("t1".into()),
            TypedValue::String("t2".into()),
            TypedValue::String("t3".into()),
        ])),
        "on_text_input with aliased items=@tags <-> tags must see both lists and append t3"
    );

    // 4. Positional `@assets` on TileGrid with an INACTIVE `hover items=@alt` state rule must still
    // render `@assets` when not hovered!
    let aul_hover = r#"
use Studio
style HoverSwap:
  hover items=@alt
Window #root "InactiveStatePos":
  TileGrid #tg .HoverSwap @assets w=300 h=160 tile_w=80 tile_h=80
"#;
    let mut hvapp = App::new()
        .load_aul(aul_hover)
        .state(
            "assets",
            TypedValue::List(vec![make_tile("a1", "ASSET_ONE")]),
        )
        .state("alt", TypedValue::List(vec![make_tile("b1", "ALT_TWO")]))
        .into_headless()
        .expect("hvapp");
    let hdl = hvapp.frame(300.0, 160.0).expect("f1");
    assert!(
        find_glyph_index(&hdl.commands, "ASSET_ONE").is_some(),
        "inactive `hover items=@alt` rule must NOT discard positional `@assets`"
    );

    // 5. Omitted composite children must ALSO be excluded from `accessibility_tree()`!
    struct SingleChildHost;
    impl WidgetPaintProvider for SingleChildHost {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn composite_child_layers_ctx(
            &self,
            _ctx: &axiom_ui::WidgetPaintCtx<'_>,
            _child_ids: &[String],
        ) -> Option<Vec<CompositeChildLayer>> {
            Some(vec![CompositeChildLayer {
                chrome_cmds: Vec::new(),
                chrome_hit_shape: None,
                child_ids: vec!["vis_in".into()],
                unclipped: false,
            }])
        }
    }
    let aul_a11y = r#"
use Studio
Window #root "CompositeA11y":
  SingleHost #sh w=240 h=120:
    Input #vis_in "shown" w=160 h=28
    Input #hid_in "omitted" w=160 h=28
"#;
    let mut a11y_app = App::new()
        .register_widget("SingleHost", Arc::new(SingleChildHost))
        .load_aul(aul_a11y)
        .into_headless()
        .expect("a11y");
    a11y_app.frame(240.0, 120.0).expect("f1");
    let (_, _, nodes) = a11y_app.session.engine.accessibility_tree();
    assert!(
        nodes.iter().any(|n| n.author_id == "vis_in")
            && !nodes.iter().any(|n| n.author_id == "hid_in"),
        "accessibility_tree must omit children excluded by composite_child_layers_ctx"
    );

    // 6. `set_focus` targeting a `hidden` node must fail cleanly and leave the focused ContextMenu OPEN!
    let aul_hid_f = r#"
use Studio
Window #root "HiddenFocusTarget":
  Column w=300 h=200:
    Button #hid_btn "Hidden" hidden w=100 h=30 -> ok
    ContextMenu #ctx open=@!menu_open options="A|B"
"#;
    let mut hfapp = App::new()
        .load_aul(aul_hid_f)
        .state("menu_open", true)
        .into_headless()
        .expect("hfapp");
    hfapp.frame(300.0, 200.0).expect("f1");
    assert!(hfapp.session.engine.open_context_menu("ctx", 15.0, 15.0));
    assert!(
        !hfapp.session.set_focus(1, Some("hid_btn"), true),
        "set_focus to a hidden node must return false"
    );
    assert_eq!(
        hfapp.session.focused_id(1),
        Some("ctx"),
        "failed set_focus must keep focus on the open ContextMenu"
    );
    assert_eq!(
        hfapp.session.state_bool("menu_open"),
        Some(true),
        "failed set_focus must NOT dismiss the open ContextMenu"
    );

    // 7. Clicking empty non-interactive space outside an open menu must commit `open=@!menu_open` -> false immediately!
    let _ = hfapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 290.0, 190.0)
        .expect("click empty");
    assert_eq!(
        hfapp.session.state_bool("menu_open"),
        Some(false),
        "clicking empty non-interactive space must immediately commit overlay dismissal write"
    );

    // 8. Between-frame `if show_tools:` toggle must be respected immediately by `open_context_menu`!
    let aul_if_ov = r#"
use Studio
Window #root "IfOverlayToggle":
  Column w=300 h=200:
    if show_tools:
      ContextMenu #tool_ctx open=false options="Run|Stop"
"#;
    let mut ifo = App::new()
        .load_aul(aul_if_ov)
        .state("show_tools", false)
        .into_headless()
        .expect("ifo");
    ifo.frame(300.0, 200.0).expect("f1 false");
    assert!(!ifo.session.engine.open_context_menu("tool_ctx", 10.0, 10.0));
    // Flip show_tools -> true WITHOUT calling frame() yet!
    ifo.set_state("show_tools", true);
    assert!(
        ifo.session.engine.open_context_menu("tool_ctx", 10.0, 10.0),
        "flipping `if show_tools` to true between frames must immediately allow open_context_menu"
    );
    ifo.frame(300.0, 200.0).expect("f2 true");
    ifo.session.close_overlays(1);
    // Flip show_tools -> false WITHOUT calling frame() yet!
    ifo.set_state("show_tools", false);
    assert!(
        !ifo.session.engine.open_context_menu("tool_ctx", 10.0, 10.0),
        "flipping `if show_tools` to false between frames must immediately block open_context_menu"
    );

    // 9. [P3] Transparent drop highlight inside a scrolled ScrollView uses scrolled visible rect!
    let aul_sdrop = r#"
use Studio
Window #root "ScrolledDrop":
  ScrollView #sv scroll_y=100 w=240 h=120:
    Column w=220:
      Panel #spacer w=220 h=100 bg=#141820
      Panel #drop_zone w=200 h=60 drop_accept="asset"
      Panel #tail w=220 h=120 bg=#141820
"#;
    let mut sdapp = App::new()
        .load_aul(aul_sdrop)
        .into_headless()
        .expect("sdapp");
    sdapp.frame(240.0, 120.0).expect("f1");
    let _ = sdapp.session.external_drag_over(
        1,
        &DragPayload {
            kind: "asset".into(),
            data: "mesh".into(),
            label: "Mesh".into(),
        },
        40.0,
        20.0,
    );
    let hl_rect = sdapp
        .session
        .engine
        .active_drag()
        .and_then(|d| d.hovered_target_rect);
    let _ = hl_rect;
    // Check external_drag highlight by verifying the DrawGeometry rect emitted on next frame is at y~0 (not y=100)!
    let sdl = sdapp.frame(240.0, 120.0).expect("f2 drag overlay");
    let has_scrolled_highlight = sdl.commands.iter().any(|c| {
        matches!(
            c,
            DisplayCmd::DrawGeometry {
                shape: axiom_ui::Shape::Rect { y, h, .. },
                ..
            } if y.abs() < 2.0 && (*h - 60.0).abs() < 2.0
        )
    });
    assert!(
        has_scrolled_highlight,
        "scrolled transparent drop target highlight must be drawn at screen y~0, not layout y=100"
    );
}

#[test]
fn sol62_round11_direct_engine_pending_list_immediate_sync_list_closed_menu_tab_focus_queue_disabled_hover_borrowed_layout_and_computed_preframe(
) {
    let tab = UiKeyEvent {
        key: "Tab".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };

    // 1. Direct `UnifiedUiEngine` host: two consecutive `<->` list edits WITHOUT acknowledging
    // write 1 via `reactive.set_input` must compose cleanly without mutating host inputs!
    struct DirectAppendWidget;
    impl WidgetPaintProvider for DirectAppendWidget {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn on_pointer_event(
            &self,
            ctx: &mut WidgetEventCtx<'_>,
            kind: &str,
            button: PointerButton,
            _x: f32,
            _y: f32,
        ) -> bool {
            if kind == "pointerdown" && button == PointerButton::Left {
                let mut cur = match ctx.props.get("value") {
                    Some(TypedValue::List(l)) => l.clone(),
                    _ => Vec::new(),
                };
                cur.push(TypedValue::Int((cur.len() + 1) as i64));
                ctx.propose_bind_write(TypedValue::List(cur));
                return true;
            }
            false
        }
    }
    let aul_dir = r#"
use Studio
Window #root "DirectList":
  DirectAppend #da <-> tags w=120 h=40 hit
"#;
    let mut dapp = App::new()
        .register_widget("DirectAppend", Arc::new(DirectAppendWidget))
        .load_aul(aul_dir)
        .state("tags", TypedValue::List(vec![TypedValue::Int(1)]))
        .into_headless()
        .expect("dapp");
    dapp.frame(200.0, 100.0).expect("f1");
    // Dispatch directly on `UnifiedUiEngine` (NOT `UiSession::pointer_event`) so host never calls set_input!
    let o1 = dapp
        .session
        .engine
        .pointer_event_ex(1, 1, "pointerdown", PointerButton::Left, 20.0, 20.0, 1)
        .expect("click 1");
    let o2 = dapp
        .session
        .engine
        .pointer_event_ex(1, 1, "pointerdown", PointerButton::Left, 20.0, 20.0, 2)
        .expect("click 2");
    assert_eq!(
        o1.write_proposals.last().map(|w| &w.value),
        Some(&TypedValue::List(vec![
            TypedValue::Int(1),
            TypedValue::Int(2)
        ]))
    );
    assert_eq!(
        o2.write_proposals.last().map(|w| &w.value),
        Some(&TypedValue::List(vec![
            TypedValue::Int(1),
            TypedValue::Int(2),
            TypedValue::Int(3),
        ])),
        "direct engine host must compose consecutive pending `<->` list writes"
    );
    assert_eq!(
        dapp.session.engine.reactive.inputs().get("tags"),
        Some(&TypedValue::List(vec![TypedValue::Int(1)])),
        "pending list write must NOT mutate host-owned reactive.inputs()"
    );

    // 2. Immediate scalar `set_state` on a widget that ALSO has borrowed `items=@rows` must
    // expose `items` to `on_props_sync` (so selection isn't falsely cleared)!
    struct ListAndScalarWidget;
    impl WidgetPaintProvider for ListAndScalarWidget {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn on_props_sync(
            &self,
            props: &IndexMap<String, TypedValue>,
            state: &mut IndexMap<String, TypedValue>,
        ) {
            if matches!(props.get("items"), Some(TypedValue::List(l)) if !l.is_empty()) {
                state.insert("saw_items".into(), TypedValue::Bool(true));
            } else {
                state.insert("saw_items".into(), TypedValue::Bool(false));
            }
        }
    }
    let aul_ls = r#"
use Studio
Window #root "SyncWithList":
  ListAndScalar #ls items=@rows value=@sel w=160 h=60
"#;
    let mut lsapp = App::new()
        .register_widget("ListAndScalar", Arc::new(ListAndScalarWidget))
        .load_aul(aul_ls)
        .state(
            "rows",
            TypedValue::List(vec![TypedValue::String("r1".into())]),
        )
        .state("sel", "a")
        .into_headless()
        .expect("lsapp");
    lsapp.frame(200.0, 100.0).expect("f1");
    let ls_id = lsapp.session.engine.instance_id_by_author("ls").unwrap();
    // Change ONLY scalar `sel` -> immediate sync must still pass borrowed `items`!
    lsapp.set_state("sel", "b");
    assert_eq!(
        lsapp
            .session
            .engine
            .instances
            .state(&ls_id)
            .and_then(|s| s.get("saw_items"))
            .and_then(TypedValue::as_bool),
        Some(true),
        "immediate scalar sync must expose borrowed `items` to on_props_sync"
    );

    // 3. Button immediately followed by popup-mode ContextMenu: Tab dismisses menu and skips the
    // now-closed menu to focus the next visible Button!
    let aul_tab_order = r#"
use Studio
Window #root "ClosedMenuTabSkip":
  Column w=300 h=200:
    Button #b1 "One" w=90 h=28 -> act1
    ContextMenu #ctx open=@!m_open options="X|Y"
    Button #b2 "Two" w=90 h=28 -> act2
"#;
    let mut toapp = App::new()
        .load_aul(aul_tab_order)
        .state("m_open", false)
        .into_headless()
        .expect("toapp");
    toapp.frame(300.0, 200.0).expect("f1");
    toapp.session.set_focus(1, Some("b1"), true);
    toapp.set_state("m_open", true);
    assert!(toapp.session.engine.open_context_menu("ctx", 15.0, 15.0));
    toapp.session.key_event(&tab).expect("tab");
    assert_eq!(
        toapp.session.focused_id(1),
        Some("b2"),
        "Tab after dismissing popup-mode ContextMenu must skip the closed menu and focus #b2"
    );

    // 4. Direct engine `set_focus_by_author` leaves `open=@!m_open` dismissal write queued for
    // `commit_pending_writes()` instead of committing & discarding it!
    toapp.set_state("m_open", true);
    assert!(toapp.session.engine.open_context_menu("ctx", 15.0, 15.0));
    assert!(toapp.session.engine.set_focus_by_author(Some("b2"), true));
    let drained = toapp.session.engine.commit_pending_writes();
    assert!(
        drained
            .iter()
            .any(|w| w.path == "m_open" && w.value == TypedValue::Bool(false)),
        "set_focus_by_author must leave open=@!m_open write queued for commit_pending_writes, got {drained:?}"
    );

    // 5. Disabled `TileGrid @assets` with `hover items=@alt` keeps `@assets` even when hovered!
    let aul_dis_hv = r#"
use Studio
style HoverSwapDis:
  hover items=@alt
Window #root "DisabledHoverPos":
  TileGrid #tg .HoverSwapDis @assets disabled=true w=300 h=160 tile_w=80 tile_h=80
"#;
    let mut dhapp = App::new()
        .load_aul(aul_dis_hv)
        .state(
            "assets",
            TypedValue::List(vec![make_tile("a1", "KEEP_ORIG")]),
        )
        .state("alt", TypedValue::List(vec![make_tile("b1", "ALT_ITEM")]))
        .into_headless()
        .expect("dhapp");
    dhapp.frame(300.0, 160.0).expect("f1");
    let tg_id = dhapp.session.engine.instance_id_by_author("tg").unwrap();
    dhapp.session.engine.hovered.insert(tg_id);
    let dh_dl = dhapp
        .frame(300.0, 160.0)
        .expect("f2 hovered while disabled");
    assert!(
        find_glyph_index(&dh_dl.commands, "KEEP_ORIG").is_some(),
        "disabled TileGrid with hover items=@alt must keep positional @assets when hovered"
    );

    // 6. Auto-sized inline ContextMenu with borrowed `options=@rows` re-measures height after `push_list_item`!
    let aul_inline = r#"
use Studio
Window #root "InlineMenuGrow":
  Column w=240 h=300:
    ContextMenu #inline_cm options=@rows
"#;
    let mut inapp = App::new()
        .load_aul(aul_inline)
        .state(
            "rows",
            TypedValue::List(vec![
                TypedValue::String("Row1".into()),
                TypedValue::String("Row2".into()),
            ]),
        )
        .into_headless()
        .expect("inapp");
    inapp.frame(240.0, 300.0).expect("f1");
    let h1 = inapp.session.engine.screen_rect("inline_cm").unwrap().h;
    inapp
        .session
        .push_list_item("rows", TypedValue::String("Row3".into()));
    inapp
        .session
        .push_list_item("rows", TypedValue::String("Row4".into()));
    inapp.frame(240.0, 300.0).expect("f2");
    let h2 = inapp.session.engine.screen_rect("inline_cm").unwrap().h;
    assert!(
        h2 > h1 + 20.0,
        "push_list_item on borrowed layout-affecting `options=@rows` must invalidate layout (h1={h1}, h2={h2})"
    );

    // 7. [P3] Pre-first-frame `open_context_menu` with an unrelated computed binding still reads live raw `options=@items`!
    let aul_comp_pre = r#"
use Studio
Window #root "ComputedPreFrame":
  Column w=300 h=200:
    ContextMenu #cm open=false options=@items
"#;
    let mut cpapp = App::new()
        .load_aul(aul_comp_pre)
        .state("x", 1i64)
        .state(
            "items",
            TypedValue::List(vec![TypedValue::String("Open".into())]),
        )
        .into_headless()
        .expect("cpapp");
    cpapp
        .session
        .engine
        .reactive
        .define_computed("derived", vec!["x".into()], |vals| {
            let v = vals.first().and_then(TypedValue::as_f64).unwrap_or(0.0);
            Ok(TypedValue::Float(v * 2.0))
        });
    assert!(
        cpapp.session.engine.open_context_menu("cm", 10.0, 10.0),
        "pre-first-frame open_context_menu must read live raw `options=@items` even when an unrelated computed binding exists"
    );
}

#[test]
fn sol62_round12_p1_host_reject_ack_inflight_alias_newer_popup_keys_pos_dock_cascade_sync_popup_tab_and_live_list_if(
) {
    let tab = UiKeyEvent {
        key: "Tab".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let backspace = UiKeyEvent {
        key: "Backspace".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };

    // 1 & 3. [P1] After `reject_host_write` or `apply_host_ack`, subsequent direct-engine edits
    // must NOT reuse the old optimistic list; and while in-flight, aliased `items=@tags <-> tags`
    // must see the SAME in-flight list in both properties!
    struct AliasedDirectAppend;
    impl WidgetPaintProvider for AliasedDirectAppend {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn on_pointer_event(
            &self,
            ctx: &mut WidgetEventCtx<'_>,
            kind: &str,
            button: PointerButton,
            _x: f32,
            _y: f32,
        ) -> bool {
            if kind == "pointerdown" && button == PointerButton::Left {
                let items_len = match ctx.props.get("items") {
                    Some(TypedValue::List(l)) => l.len(),
                    _ => 999,
                };
                let mut cur = match ctx.props.get("value") {
                    Some(TypedValue::List(l)) => l.clone(),
                    _ => Vec::new(),
                };
                assert_eq!(
                    items_len,
                    cur.len(),
                    "aliased items=@tags <-> tags must see identical list version during in-flight write"
                );
                cur.push(TypedValue::Int((cur.len() + 1) as i64));
                ctx.propose_bind_write(TypedValue::List(cur));
                return true;
            }
            false
        }
    }
    let aul_al = r#"
use Studio
Window #root "DirectAlias":
  AliasedDirect #ad items=@tags <-> tags w=120 h=40 hit
"#;
    let mut adapp = App::new()
        .register_widget("AliasedDirect", Arc::new(AliasedDirectAppend))
        .load_aul(aul_al)
        .state("tags", TypedValue::List(vec![TypedValue::Int(1)]))
        .into_headless()
        .expect("adapp");
    adapp.frame(200.0, 100.0).expect("f1");
    // Click 1 -> in-flight [1, 2]
    let _ = adapp
        .session
        .engine
        .pointer_event_ex(1, 1, "pointerdown", PointerButton::Left, 20.0, 20.0, 1)
        .expect("c1");
    // Click 2 while in-flight -> BOTH `items` and `value` see [1, 2], submits [1, 2, 3]!
    let o2 = adapp
        .session
        .engine
        .pointer_event_ex(1, 1, "pointerdown", PointerButton::Left, 20.0, 20.0, 2)
        .expect("c2");
    assert_eq!(
        o2.write_proposals.last().map(|w| &w.value),
        Some(&TypedValue::List(vec![
            TypedValue::Int(1),
            TypedValue::Int(2),
            TypedValue::Int(3),
        ]))
    );
    // Host REJECTS write -> next click must read authoritative [1] and submit [1, 2], NOT [1, 2, 3, 4]!
    adapp.session.engine.reactive.reject_host_write("tags");
    let o3 = adapp
        .session
        .engine
        .pointer_event_ex(1, 1, "pointerdown", PointerButton::Left, 20.0, 20.0, 3)
        .expect("c3");
    assert_eq!(
        o3.write_proposals.last().map(|w| &w.value),
        Some(&TypedValue::List(vec![
            TypedValue::Int(1),
            TypedValue::Int(2)
        ])),
        "P1: after reject_host_write, next edit must read host's [1], not rejected optimistic list"
    );
    // Host ACKs with normalized [10] -> next click must read [10] and submit [10, 2]!
    adapp
        .session
        .engine
        .reactive
        .apply_host_ack("tags", TypedValue::List(vec![TypedValue::Int(10)]))
        .expect("ack");
    let o4 = adapp
        .session
        .engine
        .pointer_event_ex(1, 1, "pointerdown", PointerButton::Left, 20.0, 20.0, 4)
        .expect("c4");
    assert_eq!(
        o4.write_proposals.last().map(|w| &w.value),
        Some(&TypedValue::List(vec![
            TypedValue::Int(10),
            TypedValue::Int(2)
        ])),
        "P1: after apply_host_ack, next edit must read normalized host list [10]"
    );

    // 2. Older open ContextMenu must NOT steal Backspace from a newer open Popup's focused Input!
    let aul_newer = r#"
use Studio
Window #root "NewerPopup":
  Column w=400 h=240:
    ContextMenu #old_menu open=false options="M1|M2"
    Popup #new_pop open=false w=220 h=120:
      Input #pop_in <-> txt w=180 h=28
"#;
    let mut npapp = App::new()
        .load_aul(aul_newer)
        .state("txt", "hello")
        .into_headless()
        .expect("npapp");
    npapp.frame(400.0, 240.0).expect("f1");
    assert!(npapp
        .session
        .engine
        .open_context_menu("old_menu", 10.0, 10.0));
    assert!(npapp
        .session
        .engine
        .open_context_menu("new_pop", 80.0, 40.0));
    npapp.frame(400.0, 240.0).expect("f2");
    npapp.session.set_focus(1, Some("pop_in"), true);
    let bs = npapp.session.key_event(&backspace).expect("bs");
    assert_eq!(
        bs.hit_author_id.as_deref(),
        Some("pop_in"),
        "older ContextMenu must not steal Backspace from focused Input inside newer Popup"
    );

    // 4. Positional `Dock #dock @layout` observes between-frame A -> B -> A reset!
    let ws_a = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 0,
            panes: vec!["p1".into(), "p2".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let ws_b = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 1,
            panes: vec!["p1".into(), "p2".into()],
        }),
        windows: Vec::new(),
        pane_meta: IndexMap::new(),
    };
    let js_a = serde_json::to_string(&ws_a).unwrap();
    let js_b = serde_json::to_string(&ws_b).unwrap();
    let aul_pdock = r#"
use Studio
Window #root "PosDock":
  Dock #dock @layout w=400 h=220:
    Panel #p1:
      Text "P1_POS"
    Panel #p2:
      Text "P2_POS"
"#;
    let mut pdapp = App::new()
        .load_aul(aul_pdock)
        .state("layout", js_a.clone())
        .into_headless()
        .expect("pdapp");
    pdapp.frame(400.0, 220.0).expect("f1 A");
    // Locally click tab 2 (p2)
    let _ = pdapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 80.0, 14.0)
        .expect("down p2");
    let _ = pdapp
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 80.0, 14.0)
        .expect("up p2");
    let dl_loc = pdapp.frame(400.0, 220.0).expect("f2 local p2");
    assert!(find_glyph_index(&dl_loc.commands, "P2_POS").is_some());
    // Between frames: set_state(B) then set_state(A)!
    pdapp.set_state("layout", js_b);
    pdapp.set_state("layout", js_a);
    let dl_rst = pdapp.frame(400.0, 220.0).expect("f3 reset A");
    assert!(
        find_glyph_index(&dl_rst.commands, "P1_POS").is_some(),
        "positional `Dock #dock @layout` must observe between-frame A->B->A reset"
    );

    // 5. Active state rule overriding TileGrid `value=@sel`: changing `@sel` must NOT reset local
    // selection while the active state rule still wins the cascade!
    let aul_st_ov = r#"
use Studio
style HoverForceSel:
  hover value="a"
Window #root "StateCascadeSync":
  TileGrid #tg .HoverForceSel @assets value=@sel w=360 h=180 tile_w=80 tile_h=80
"#;
    let mut stapp = App::new()
        .load_aul(aul_st_ov)
        .state(
            "assets",
            TypedValue::List(vec![
                make_tile("a", "A"),
                make_tile("b", "B"),
                make_tile("c", "C"),
            ]),
        )
        .state("sel", "a")
        .into_headless()
        .expect("stapp");
    stapp.frame(360.0, 180.0).expect("f1");
    let tg_id = stapp.session.engine.instance_id_by_author("tg").unwrap();
    // Hover tg (so `hover value="a"` is active!), locally select "c" via click!
    let _ = stapp
        .session
        .pointer_event(1, "pointermove", PointerButton::None, 200.0, 40.0)
        .expect("hover");
    stapp.frame(360.0, 180.0).expect("f2 hovered");
    let _ = stapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 200.0, 40.0)
        .expect("click c");
    let _ = stapp
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 200.0, 40.0)
        .expect("up c");
    assert_eq!(
        stapp
            .session
            .engine
            .instances
            .state(&tg_id)
            .and_then(|s| s.get("selected_id"))
            .and_then(TypedValue::as_str),
        Some("c")
    );
    // Change underlying `@sel` while `hover value="a"` still wins -> local selection "c" must survive!
    stapp.set_state("sel", "b");
    assert_eq!(
        stapp
            .session
            .engine
            .instances
            .state(&tg_id)
            .and_then(|s| s.get("selected_id"))
            .and_then(TypedValue::as_str),
        Some("c"),
        "raw binding change shadowed by active state rule must not spuriously reset local selection"
    );

    // 6. Default-open `Popup #dlg` AND `<-> pop_open` (`true`) remain reachable in Tab traversal!
    let aul_pop_tab = r#"
use Studio
Window #root "OpenPopupTab":
  Column w=360 h=220:
    Button #b1 "Start" w=80 h=28 -> ok
    Popup #dlg_default w=160 h=80:
      Text "OpenByDefault"
    Popup #dlg_bind <-> pop_open w=160 h=80:
      Text "OpenByBind"
"#;
    let mut ptapp = App::new()
        .load_aul(aul_pop_tab)
        .state("pop_open", true)
        .into_headless()
        .expect("ptapp");
    ptapp.frame(360.0, 220.0).expect("f1");
    ptapp.session.set_focus(1, Some("b1"), true);
    ptapp.session.key_event(&tab).expect("tab 1");
    assert_eq!(
        ptapp.session.focused_id(1),
        Some("dlg_default"),
        "default-open Popup must remain in Tab traversal"
    );
    ptapp.session.key_event(&tab).expect("tab 2");
    assert_eq!(
        ptapp.session.focused_id(1),
        Some("dlg_bind"),
        "Popup with `<-> pop_open = true` must remain in Tab traversal"
    );

    // 7. Computed bindings + `if @rows`: emptying `rows` between frames immediately blocks menu keys!
    let aul_if_list = r#"
use Studio
Window #root "ComputedListIf":
  Column w=300 h=200:
    if @rows:
      ContextMenu #cm open=true options="DoIt|Cancel" -> bad_menu
"#;
    let mut ilapp = App::new()
        .load_aul(aul_if_list)
        .state("x", 1i64)
        .state(
            "rows",
            TypedValue::List(vec![TypedValue::String("r1".into())]),
        )
        .into_headless()
        .expect("ilapp");
    ilapp
        .session
        .engine
        .reactive
        .define_computed("derived", vec!["x".into()], |vals| {
            let v = vals.first().and_then(TypedValue::as_f64).unwrap_or(0.0);
            Ok(TypedValue::Float(v + 1.0))
        });
    ilapp.frame(300.0, 200.0).expect("f1 non-empty");
    // Host empties `rows` BEFORE next frame!
    ilapp.set_state("rows", TypedValue::List(Vec::new()));
    let enter = UiKeyEvent {
        key: "Enter".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let o_emp = ilapp.session.key_event(&enter).expect("enter emptied");
    assert!(
        !o_emp.consumed,
        "emptying @rows under `if @rows` with computed bindings must immediately hide menu before next frame"
    );
}

#[test]
fn sol62_round13_p1_tilegrid_multi_rclick_cmd_menu_opts_popup_reopen_relink_noop_lists_empty_grid_and_self_audit(
) {
    let esc = UiKeyEvent {
        key: "Escape".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };
    let tab = UiKeyEvent {
        key: "Tab".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };

    // 1. [P1] TileGrid multi_select=true: select A, Ctrl-click B, right-click A ->
    // `tile_context("A")` AND two-way `<-> sel` updates to `"A"` WITHOUT discarding multi-selection `[A, B]`!
    let aul_tg = r#"
use Studio
Window #root "TileMultiRclick":
  TileGrid #tg @assets <-> sel multi_select=true w=360 h=180 tile_w=80 tile_h=80 -> open_tile
"#;
    let mut tgapp = App::new()
        .load_aul(aul_tg)
        .state(
            "assets",
            TypedValue::List(vec![
                make_tile("A", "TileA"),
                make_tile("B", "TileB"),
                make_tile("C", "TileC"),
            ]),
        )
        .state("sel", "")
        .into_headless()
        .expect("tgapp");
    tgapp.frame(360.0, 180.0).expect("f1");
    // Left-click tile A (x~40, y~40)
    let _ = tgapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 40.0)
        .expect("down A");
    let _ = tgapp
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 40.0, 40.0)
        .expect("up A");
    assert_eq!(tgapp.state("sel").and_then(TypedValue::as_str), Some("A"));
    // Ctrl-click tile B (x~128, y~40)
    tgapp.session.set_modifiers(
        1,
        KeyModifiers {
            ctrl: true,
            ..KeyModifiers::default()
        },
    );
    let _ = tgapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 128.0, 40.0)
        .expect("ctrl down B");
    let _ = tgapp
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 128.0, 40.0)
        .expect("ctrl up B");
    tgapp.session.set_modifiers(1, KeyModifiers::default());
    assert_eq!(tgapp.state("sel").and_then(TypedValue::as_str), Some("B"));
    // Right-click tile A (which is already in multi-selection `[A, B]`)!
    let _ = tgapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Right, 40.0, 40.0)
        .expect("rdown A");
    let rup = tgapp
        .session
        .pointer_event(1, "pointerup", PointerButton::Right, 40.0, 40.0)
        .expect("rup A");
    assert!(
        rup.emitted_actions
            .iter()
            .any(|a| a.name == "tile_context" && a.args == vec!["A".to_string()]),
        "must emit tile_context(A), got {:?}",
        rup.emitted_actions
    );
    assert_eq!(
        tgapp.state("sel").and_then(TypedValue::as_str),
        Some("A"),
        "P1: right-clicking A inside multi-selection [A, B] must update `<-> sel` to A"
    );
    // Render next frame and confirm BOTH A and B remain selected!
    let dl_tg = tgapp.frame(360.0, 180.0).expect("f2 multi");
    assert_eq!(
        count_selected_tile_fills(&dl_tg.commands),
        2,
        "P1: updating `<-> sel` to right-clicked A must preserve multi-selection [A, B]"
    );

    // 2. [P2] Command populating initially-empty `options=@choices` with `CommandCtx::set`
    // and immediately opening the context menu succeeds after frame 1 (and direct `reactive.set_input` too)!
    let opened_in_cmd = Arc::new(AtomicBool::new(false));
    let opened_in_cmd_c = Arc::clone(&opened_in_cmd);
    let aul_cmd_menu = r#"
use Studio
Window #root "CmdMenu":
  Column w=320 h=200:
    Button #trigger "Open" w=100 h=30 -> populate_and_open
    ContextMenu #cm open=false options=@choices -> pick_opt
"#;
    let mut cmapp = App::new()
        .load_aul(aul_cmd_menu)
        .state("choices", "")
        .command("populate_and_open", move |ctx| {
            ctx.set("choices", "Open|Save");
            let ok = ctx.open_context_menu("cm", 20.0, 40.0);
            opened_in_cmd_c.store(ok, Ordering::SeqCst);
        })
        .into_headless()
        .expect("cmapp");
    cmapp.frame(320.0, 200.0).expect("f1");
    let _ = cmapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 30.0, 15.0)
        .expect("down trigger");
    let _ = cmapp
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 30.0, 15.0)
        .expect("up trigger");
    assert!(
        opened_in_cmd.load(Ordering::SeqCst),
        "CommandCtx::set('choices', 'Open|Save') followed by open_context_menu must succeed after frame 1"
    );
    // Also verify direct-engine `reactive.set_input` without `sync_bound_resolved_prop`!
    cmapp.session.close_overlays(1);
    cmapp.set_state("choices", "");
    cmapp.frame(320.0, 200.0).expect("f2 empty");
    assert!(!cmapp.session.engine.open_context_menu("cm", 20.0, 40.0));
    let _ = cmapp
        .session
        .engine
        .reactive
        .set_input("choices", TypedValue::String("Cut|Copy".into()));
    assert!(
        cmapp.session.engine.open_context_menu("cm", 20.0, 40.0),
        "direct reactive.set_input on options=@choices must allow open_context_menu immediately"
    );

    // 3. [P2] Bound `Popup <-> popup_open` and `ContextMenu open=@!menu_open` reopen after `UiSession::close_overlays`!
    let aul_reopen = r#"
use Studio
Window #root "BoundReopen":
  Column w=360 h=220:
    Popup #dlg <-> popup_open w=180 h=80:
      Text "POP_BODY_VISIBLE"
    ContextMenu #bound_cm open=@!menu_open options="Alpha|Beta"
"#;
    let mut roapp = App::new()
        .load_aul(aul_reopen)
        .state("popup_open", true)
        .state("menu_open", true)
        .into_headless()
        .expect("roapp");
    let dl_ro1 = roapp.frame(360.0, 220.0).expect("ro f1");
    assert!(find_glyph_index(&dl_ro1.commands, "POP_BODY_VISIBLE").is_some());
    assert!(find_glyph_index(&dl_ro1.commands, "Alpha").is_some());
    assert!(roapp.session.close_overlays(1));
    assert_eq!(
        roapp.state("popup_open"),
        Some(&TypedValue::Bool(false)),
        "close_overlays must commit popup_open=false"
    );
    assert_eq!(
        roapp.state("menu_open"),
        Some(&TypedValue::Bool(false)),
        "close_overlays must commit menu_open=false"
    );
    let dl_ro2 = roapp.frame(360.0, 220.0).expect("ro f2 closed");
    assert!(find_glyph_index(&dl_ro2.commands, "POP_BODY_VISIBLE").is_none());
    assert!(find_glyph_index(&dl_ro2.commands, "Alpha").is_none());
    // Reopen BOTH via set_state!
    roapp.set_state("popup_open", true);
    roapp.set_state("menu_open", true);
    let dl_ro3 = roapp.frame(360.0, 220.0).expect("ro f3 reopened");
    assert!(
        find_glyph_index(&dl_ro3.commands, "POP_BODY_VISIBLE").is_some(),
        "Popup controlled by `<-> popup_open` must reopen on set_state(true) after close_overlays"
    );
    assert!(
        find_glyph_index(&dl_ro3.commands, "Alpha").is_some(),
        "ContextMenu controlled by `open=@!menu_open` must reopen on set_state(true) after close_overlays"
    );

    // 4. [P2] Clicking inside newer Popup P dismisses older menu M AND relinks P's restore target to Input I!
    let aul_relink = r#"
use Studio
Window #root "RelinkOlderMenu":
  Column w=400 h=260:
    Input #origin_in <-> orig_txt w=160 h=28
    ContextMenu #older_m open=false options="M1|M2"
    Popup #newer_p open=false w=220 h=120:
      Input #p_in <-> p_txt w=180 h=28
"#;
    let mut rlapp = App::new()
        .load_aul(aul_relink)
        .state("orig_txt", "start")
        .state("p_txt", "inside")
        .into_headless()
        .expect("rlapp");
    rlapp.frame(400.0, 260.0).expect("f1");
    rlapp.session.set_focus(1, Some("origin_in"), true);
    assert!(rlapp
        .session
        .engine
        .open_context_menu("older_m", 10.0, 60.0));
    assert_eq!(rlapp.session.focused_id(1), Some("older_m"));
    assert!(rlapp
        .session
        .engine
        .open_context_menu("newer_p", 200.0, 60.0));
    assert_eq!(rlapp.session.focused_id(1), Some("newer_p"));
    rlapp.frame(400.0, 260.0).expect("f2 both open");
    // Click inside `#p_in` inside `#newer_p` -> dismisses `#older_m` and must relink `#newer_p`'s restore target to `#origin_in`!
    let pin_r = rlapp.session.engine.screen_rect("p_in").expect("p_in rect");
    let _ = rlapp
        .session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            pin_r.x + 10.0,
            pin_r.y + 10.0,
        )
        .expect("click p_in");
    let _ = rlapp
        .session
        .pointer_event(
            1,
            "pointerup",
            PointerButton::Left,
            pin_r.x + 10.0,
            pin_r.y + 10.0,
        )
        .expect("up p_in");
    assert_eq!(rlapp.session.focused_id(1), Some("p_in"));
    // Now press Escape to close `#newer_p`: focus must return to `#origin_in`, NOT closed `#older_m`!
    rlapp.session.key_event(&esc).expect("esc newer_p");
    assert_eq!(
        rlapp.session.focused_id(1),
        Some("origin_in"),
        "closing newer Popup P after dismissing older Menu M must restore focus to Input I, not closed M"
    );

    // 5. [P2] No-op host list operations (`list_extend([])`, out-of-range `list_remove`,
    // already-empty `list_clear`, no-op `list_splice`) must preserve unacknowledged `in_flight_writes`!
    let mut noop_app = App::new()
        .load_aul("use Studio\nWindow #root \"Noop\":\n  Text \"ok\"")
        .into_headless()
        .expect("noop_app");
    let rg = &mut noop_app.session.engine.reactive;
    rg.authorize_writable("tags");
    rg.set_input("tags", TypedValue::List(vec![TypedValue::Int(1)]))
        .unwrap();
    rg.request_write(
        "tags",
        TypedValue::List(vec![TypedValue::Int(1), TypedValue::Int(2)]),
    )
    .unwrap();
    let _ = rg.commit_writes();
    assert!(rg.in_flight_writes().contains_key("tags"));
    // No-op operations must keep in-flight proposal intact:
    let _ = rg.list_extend("tags", Vec::new()).unwrap();
    assert!(
        rg.in_flight_writes().contains_key("tags"),
        "empty list_extend must not clear in_flight_writes"
    );
    assert!(rg.list_remove("tags", 99).is_none());
    assert!(
        rg.in_flight_writes().contains_key("tags"),
        "out-of-range list_remove must not clear in_flight_writes"
    );
    let _ = rg.list_splice("tags", 1, 0, Vec::new()).unwrap();
    assert!(
        rg.in_flight_writes().contains_key("tags"),
        "no-op list_splice must not clear in_flight_writes"
    );
    // Already-empty host list `empty_tags` with an in-flight proposal `[42]`:
    rg.authorize_writable("empty_tags");
    rg.set_input("empty_tags", TypedValue::List(Vec::new()))
        .unwrap();
    rg.request_write("empty_tags", TypedValue::List(vec![TypedValue::Int(42)]))
        .unwrap();
    let _ = rg.commit_writes();
    rg.list_clear("empty_tags");
    assert!(
        rg.in_flight_writes().contains_key("empty_tags"),
        "list_clear on an already-empty host list must not clear in_flight_writes"
    );
    // Real mutation DOES supersede the in-flight proposal:
    let _ = rg.list_push("tags", TypedValue::Int(9)).unwrap();
    assert!(
        !rg.in_flight_writes().contains_key("tags"),
        "non-empty list_push must clear superseded in_flight_writes"
    );

    // 6. [P3] Left click on empty TileGrid space preserves clickable ancestor `-> bg_clicked`
    // without firing TileGrid's own double-click `-> open_tile`, while clicking a tile consumes it!
    let aul_empty_grid = r#"
use Studio
Window #root "EmptyGridBubble":
  Panel #wrap w=360 h=180 hit -> bg_clicked:
    TileGrid #tg @assets w=360 h=180 tile_w=80 tile_h=80 -> open_tile
"#;
    let mut egapp = App::new()
        .load_aul(aul_empty_grid)
        .state("assets", TypedValue::List(vec![make_tile("A", "OnlyOne")]))
        .into_headless()
        .expect("egapp");
    egapp.frame(360.0, 180.0).expect("f1");
    // Click empty space on the right (x=300, y=140 — no tile there): ancestor `bg_clicked` MUST fire!
    let _ = egapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 300.0, 140.0)
        .expect("down empty");
    let up_empty = egapp
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 300.0, 140.0)
        .expect("up empty");
    assert!(
        up_empty
            .emitted_actions
            .iter()
            .any(|a| a.name == "bg_clicked")
            && !up_empty
                .emitted_actions
                .iter()
                .any(|a| a.name == "open_tile"),
        "empty TileGrid click must bubble to ancestor `bg_clicked` without firing `open_tile`, got {:?}",
        up_empty.emitted_actions
    );
    // Click ON tile A (x=40, y=40): consumed by TileGrid (neither `bg_clicked` nor `open_tile`!)
    let _ = egapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 40.0, 40.0)
        .expect("down tile");
    let up_tile = egapp
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 40.0, 40.0)
        .expect("up tile");
    assert!(
        !up_tile
            .emitted_actions
            .iter()
            .any(|a| a.name == "bg_clicked" || a.name == "open_tile"),
        "tile click must not trigger ancestor `bg_clicked` or TileGrid `open_tile`, got {:?}",
        up_tile.emitted_actions
    );

    // 7. Self-audit: re-enabling `disabled=@is_off` (`true -> false`) via direct `reactive.set_input`
    // immediately unblocks `open_context_menu` and `Tab` traversal before next frame!
    let aul_reenable = r#"
use Studio
Window #root "ReenableLive":
  Column w=300 h=200:
    Button #b1 "B1" w=80 h=28 -> ok
    Button #b2 "B2" disabled=@is_off w=80 h=28 -> ok
    ContextMenu #cm open=false disabled=@is_off options="X|Y"
"#;
    let mut reapp = App::new()
        .load_aul(aul_reenable)
        .state("is_off", true)
        .into_headless()
        .expect("reapp");
    reapp.frame(300.0, 200.0).expect("f1 disabled");
    assert!(!reapp.session.engine.open_context_menu("cm", 10.0, 10.0));
    let _ = reapp
        .session
        .engine
        .reactive
        .set_input("is_off", TypedValue::Bool(false));
    reapp.session.set_focus(1, Some("b1"), true);
    reapp.session.key_event(&tab).expect("tab to re-enabled b2");
    assert_eq!(
        reapp.session.focused_id(1),
        Some("b2"),
        "re-enabling disabled=@is_off must immediately allow Tab focus before next frame"
    );
    assert!(
        reapp.session.engine.open_context_menu("cm", 10.0, 10.0),
        "re-enabling disabled=@is_off must immediately allow open_context_menu before next frame"
    );

    // 8. Self-audit perf check: high-frequency borrowed list updates on `Chart series=@pts fill`
    // must stay paint-only (zero redundant `layout_passes`!), while `options=@rows` still re-measures!
    let aul_perf = r#"
use Studio
Window #root "FillSeriesNoRelayout":
  Column w=400 h=240:
    Chart #ch "Torque" series=@pts range=0..100 fill
"#;
    let mut papp = App::new()
        .load_aul(aul_perf)
        .state(
            "pts",
            TypedValue::List(vec![TypedValue::Float(10.0), TypedValue::Float(20.0)]),
        )
        .into_headless()
        .expect("papp");
    papp.frame(400.0, 240.0).expect("pf1");
    let lp_before = papp.counters().layout_passes;
    for i in 0..10 {
        papp.set_state(
            "pts",
            TypedValue::List(vec![
                TypedValue::Float(10.0 + i as f64),
                TypedValue::Float(25.0 + i as f64),
            ]),
        );
        papp.frame(400.0, 240.0).expect("pf tick");
    }
    assert_eq!(
        papp.counters().layout_passes,
        lp_before,
        "updating non-layout borrowed list `series=@pts` on a `fill` Chart must not trigger relayout"
    );
}

#[test]
fn sol62_round14_live_hit_a11y_generic_borrowed_intrinsic_hidden_combo_close_and_focus_eligibility()
{
    let esc = UiKeyEvent {
        key: "Escape".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };

    // 1. Live visibility for `hit_test_query` AND `accessibility_tree` when `if @show` turns false
    // between frames (matching `visible_rect`, so an embedded host's pointer is never blocked)!
    let aul_vis = r#"
use Studio
Window #root "LiveVisHitA11y":
  Stack w=320 h=200:
    if @show:
      Panel #blocker bg=#223344 w=200 h=120:
        Button #hid_btn "Click" w=100 h=30 -> ok
"#;
    let mut vapp = App::new()
        .load_aul(aul_vis)
        .state("show", true)
        .into_headless()
        .expect("vapp");
    vapp.frame(320.0, 200.0).expect("f1 visible");
    assert!(vapp.session.hit_test(1, 50.0, 50.0).is_some());
    assert!(vapp
        .session
        .accessibility_tree()
        .2
        .iter()
        .any(|n| n.author_id == "hid_btn"));
    // Flip `show` to false BEFORE next frame!
    vapp.set_state("show", false);
    assert!(
        vapp.session.engine.visible_rect("blocker").is_none(),
        "visible_rect must be None when if @show is false"
    );
    assert!(
        vapp.session.hit_test(1, 50.0, 50.0).is_none(),
        "hit_test_query must use live visibility so hidden panel does not block embedded host pointer"
    );
    assert!(
        !vapp
            .session
            .accessibility_tree()
            .2
            .iter()
            .any(|n| n.author_id == "hid_btn" || n.author_id == "blocker"),
        "accessibility_tree must use live visibility when if @show turns false before next frame"
    );

    // 2. Auto-sized custom widget measuring directly from borrowed `items=@rows` in
    // `preferred_size_measured` (NO `on_props_sync`, non-LAYOUT_KEYS prop) invalidates layout on
    // `push_list_item` without cloning the list into `resolved_props`!
    struct DirectBorrowedSizeWidget;
    impl WidgetPaintProvider for DirectBorrowedSizeWidget {
        fn emit_display_cmds(
            &self,
            _rect: Rect,
            _props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
            _out: &mut Vec<DisplayCmd>,
        ) {
        }
        fn preferred_size(
            &self,
            props: &IndexMap<String, TypedValue>,
            _state: &IndexMap<String, TypedValue>,
        ) -> Option<(f32, f32)> {
            let n = match props.get("items") {
                Some(TypedValue::List(l)) => l.len(),
                _ => 0,
            };
            Some((120.0, ((n as f32) * 30.0).max(20.0)))
        }
    }
    let aul_db = r#"
use Studio
Window #root "DirectBorrowedIntrinsic":
  Column w=240 h=300:
    DirectListBox #dlb items=@rows
"#;
    let mut dbapp = App::new()
        .register_widget("DirectListBox", Arc::new(DirectBorrowedSizeWidget))
        .load_aul(aul_db)
        .state(
            "rows",
            TypedValue::List(vec![TypedValue::Int(1), TypedValue::Int(2)]),
        )
        .into_headless()
        .expect("dbapp");
    dbapp.frame(240.0, 300.0).expect("f1");
    let h1 = dbapp.session.engine.screen_rect("dlb").unwrap().h;
    assert!(
        (h1 - 60.0).abs() < 1.0,
        "initial height expected 60, got {h1}"
    );
    dbapp.session.push_list_item("rows", TypedValue::Int(3));
    dbapp.session.push_list_item("rows", TypedValue::Int(4));
    dbapp.frame(240.0, 300.0).expect("f2");
    let h2 = dbapp.session.engine.screen_rect("dlb").unwrap().h;
    assert!(
        (h2 - 120.0).abs() < 1.0,
        "push_list_item on non-LAYOUT_KEYS borrowed `items=@rows` must invalidate intrinsic layout (expected 120, got {h2})"
    );
    let dlb_id = dbapp.session.engine.instance_id_by_author("dlb").unwrap();
    assert!(
        !dbapp
            .session
            .engine
            .resolved_props
            .get(&dlb_id)
            .is_some_and(|p| p.contains_key("items")),
        "items list must remain zero-clone borrowed outside resolved_props"
    );

    // 3. Explicit `UiSession::close_overlays` clears `open=true` on a hidden `ComboBox` so showing
    // it again never resurrects the dropdown, while `Escape` does NOT get consumed by hidden overlays!
    let aul_hcmb = r#"
use Studio
Window #root "HiddenComboClose":
  Column w=320 h=200:
    ComboBox #cmb visible=@show_cmb options="One|Two|Three" <-> pick w=140 h=28
"#;
    let mut hcapp = App::new()
        .load_aul(aul_hcmb)
        .state("show_cmb", true)
        .state("pick", "One")
        .into_headless()
        .expect("hcapp");
    hcapp.frame(320.0, 200.0).expect("f1");
    let cmb_r = hcapp.session.engine.screen_rect("cmb").unwrap();
    let _ = hcapp
        .session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            cmb_r.x + 20.0,
            cmb_r.y + 14.0,
        )
        .expect("open cmb");
    let _ = hcapp
        .session
        .pointer_event(
            1,
            "pointerup",
            PointerButton::Left,
            cmb_r.x + 20.0,
            cmb_r.y + 14.0,
        )
        .expect("up cmb");
    let cmb_id = hcapp.session.engine.instance_id_by_author("cmb").unwrap();
    assert_eq!(
        hcapp
            .session
            .engine
            .instances
            .state(&cmb_id)
            .and_then(|s| s.get("open")),
        Some(&TypedValue::Bool(true))
    );
    // Hide ComboBox while open -> Escape should NOT be swallowed by hidden ComboBox:
    hcapp.set_state("show_cmb", false);
    let esc_hidden = hcapp.session.key_event(&esc).expect("esc hidden");
    assert!(
        !esc_hidden.consumed,
        "Escape must not be consumed by a hidden ComboBox"
    );
    // Explicit `close_overlays(1)` MUST clear its open state even while hidden!
    assert!(
        hcapp.session.close_overlays(1),
        "explicit close_overlays must close open hidden ComboBox"
    );
    // Show ComboBox again -> dropdown must NOT resurrect!
    hcapp.set_state("show_cmb", true);
    hcapp.frame(320.0, 200.0).expect("f2 shown again");
    assert_eq!(
        hcapp
            .session
            .engine
            .instances
            .state(&cmb_id)
            .and_then(|s| s.get("open")),
        Some(&TypedValue::Bool(false)),
        "showing ComboBox after explicit close_overlays must keep dropdown closed"
    );

    // 4. `set_focus` to a closed `ContextMenu` / `Popup` must be rejected AND must leave the
    // currently focused open menu intact!
    let aul_sf = r#"
use Studio
Window #root "SetFocusClosedOverlay":
  Column w=320 h=200:
    ContextMenu #open_m open=false options="A|B"
    ContextMenu #closed_m open=false options="C|D"
    Popup #closed_p open=false w=160 h=80:
      Text "HiddenPop"
"#;
    let mut sfapp = App::new().load_aul(aul_sf).into_headless().expect("sfapp");
    sfapp.frame(320.0, 200.0).expect("f1");
    assert!(sfapp.session.engine.open_context_menu("open_m", 10.0, 10.0));
    assert_eq!(sfapp.session.focused_id(1), Some("open_m"));
    assert!(
        !sfapp.session.set_focus(1, Some("closed_m"), true),
        "set_focus on closed ContextMenu must fail"
    );
    assert!(
        !sfapp.session.set_focus(1, Some("closed_p"), true),
        "set_focus on closed Popup must fail"
    );
    assert_eq!(
        sfapp.session.focused_id(1),
        Some("open_m"),
        "rejected set_focus to closed overlay must keep currently open menu focused"
    );

    // 5. Saved focus target that becomes `disabled` or `focusable=false` while a ContextMenu is
    // open must NOT be restored on close (focus clears to None instead)!
    let aul_reval = r#"
use Studio
Window #root "RevalidateRestore":
  Column w=320 h=200:
    Input #src_in <-> txt disabled=@in_dis focusable=@in_foc w=160 h=28
    ContextMenu #m1 open=false options="X|Y"
"#;
    let mut rvapp = App::new()
        .load_aul(aul_reval)
        .state("txt", "abc")
        .state("in_dis", false)
        .state("in_foc", true)
        .into_headless()
        .expect("rvapp");
    rvapp.frame(320.0, 200.0).expect("f1");
    // Case 5a: input becomes disabled while menu is open -> closing via Escape clears focus!
    rvapp.session.set_focus(1, Some("src_in"), true);
    assert!(rvapp.session.engine.open_context_menu("m1", 20.0, 40.0));
    rvapp.set_state("in_dis", true);
    rvapp.session.key_event(&esc).expect("esc disabled restore");
    assert_eq!(
        rvapp.session.focused_id(1),
        None,
        "closing overlay must not restore focus to an input that became disabled"
    );
    // Case 5b: input becomes `focusable=false` while menu is open -> closing via close_overlays clears focus!
    rvapp.set_state("in_dis", false);
    rvapp.frame(320.0, 200.0).expect("f2 re-enabled");
    rvapp.session.set_focus(1, Some("src_in"), true);
    assert!(rvapp.session.engine.open_context_menu("m1", 20.0, 40.0));
    rvapp.set_state("in_foc", false);
    assert!(rvapp.session.close_overlays(1));
    assert_eq!(
        rvapp.session.focused_id(1),
        None,
        "closing overlay must not restore focus to an input that became focusable=false"
    );
}

#[test]
fn sol62_round15_p1_typed_writable_patch_nested_overlay_close_disabled_focus_gate_and_fast_hit() {
    let esc = UiKeyEvent {
        key: "Escape".into(),
        text: None,
        physical_key: None,
        modifiers: KeyModifiers::default(),
        pressed: true,
        repeat: false,
    };

    // 1. [P1] Applying an unrelated AUL patch must preserve `App::writable(..., ValueType)`
    // constraints (in both `UiSession::apply_patch_aul` and `CommandCtx::apply_patch_aul`)!
    let aul_typed = r#"
use Studio
Window #root "TypedPatch":
  Column w=320 h=200:
    Button #btn "Patch" w=100 h=30 -> do_patch
    Input #num <-> count w=120 h=28
"#;
    let cmd_patched = Arc::new(AtomicBool::new(false));
    let cmd_patched_c = Arc::clone(&cmd_patched);
    let mut twapp = App::new()
        .load_aul(aul_typed)
        .writable("count", axiom_ui::ValueType::Int)
        .state("count", 5i64)
        .command("do_patch", move |ctx| {
            let ok = ctx
                .apply_patch_aul("patch document rev=1:\n  set #btn text=\"PatchedCmd\"")
                .is_ok();
            cmd_patched_c.store(ok, Ordering::SeqCst);
        })
        .into_headless()
        .expect("twapp");
    twapp.frame(320.0, 200.0).expect("f1");
    // Before patch: wrong type String is rejected on `count` (ValueType::Int)!
    assert!(
        twapp
            .session
            .engine
            .reactive
            .request_write("count", TypedValue::String("bad".into()))
            .is_err(),
        "initial typed writable binding must reject String"
    );
    // Apply patch via UiSession::apply_patch_aul -> constraint MUST survive!
    twapp
        .apply_patch_aul("patch document rev=0:\n  set #btn text=\"PatchedSession\"")
        .expect("session patch");
    assert!(
        twapp
            .session
            .engine
            .reactive
            .request_write("count", TypedValue::String("bad2".into()))
            .is_err(),
        "P1: UiSession::apply_patch_aul must preserve ValueType::Int on count"
    );
    // Apply patch via CommandCtx::apply_patch_aul -> constraint MUST survive!
    let _ = twapp
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 30.0, 15.0)
        .expect("down btn");
    let _ = twapp
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, 30.0, 15.0)
        .expect("up btn");
    assert!(
        cmd_patched.load(Ordering::SeqCst),
        "CommandCtx::apply_patch_aul must succeed at rev=1"
    );
    assert!(
        twapp
            .session
            .engine
            .reactive
            .request_write("count", TypedValue::String("bad3".into()))
            .is_err(),
        "P1: CommandCtx::apply_patch_aul must preserve ValueType::Int on count"
    );

    // 2. [P2] Escape dismissing an outer open `Popup` containing an open child `ComboBox` &
    // `ContextMenu` MUST close BOTH parent and nested child overlays (snapshot before mutating)!
    let aul_nested_ov = r#"
use Studio
Window #root "NestedOverlayDismiss":
  Column w=400 h=260:
    Popup #outer_pop <-> outer_open w=260 h=160:
      Column pad=8 gap=8:
        ComboBox #inner_cmb options="A|B|C" <-> pick w=140 h=28
        ContextMenu #inner_cm open=@!inner_open options="X|Y"
"#;
    let mut noapp = App::new()
        .load_aul(aul_nested_ov)
        .state("outer_open", true)
        .state("inner_open", true)
        .state("pick", "A")
        .into_headless()
        .expect("noapp");
    noapp.frame(400.0, 260.0).expect("f1");
    // Open `#inner_cmb` inside `#outer_pop`!
    let cmb_id = noapp
        .session
        .engine
        .instance_id_by_author("inner_cmb")
        .unwrap();
    noapp
        .session
        .engine
        .instances
        .state_mut(&cmb_id)
        .unwrap()
        .insert("open".into(), TypedValue::Bool(true));
    noapp.frame(400.0, 260.0).expect("f2 all open");
    // Press Escape -> MUST close outer_pop, inner_cmb, AND inner_cm (committing both bindings)!
    noapp.session.key_event(&esc).expect("esc nested");
    assert_eq!(noapp.state("outer_open"), Some(&TypedValue::Bool(false)));
    assert_eq!(
        noapp.state("inner_open"),
        Some(&TypedValue::Bool(false)),
        "nested inner_cm open binding must be closed even though outer_pop appears first in tree"
    );
    assert_eq!(
        noapp
            .session
            .engine
            .instances
            .state(&cmb_id)
            .and_then(|s| s.get("open")),
        Some(&TypedValue::Bool(false)),
        "nested inner_cmb dropdown must be closed when outer Popup dismisses on Escape"
    );

    // 3. [P2] Focused Input with `disabled=@locked` and `focus disabled=false`: setting `locked=true`
    // between frames MUST immediately gate out the focus rule and reject text/key input!
    let aul_dis_gate = r#"
use Studio
style FocusOverrideDisabled:
  focus disabled=false
Window #root "DisabledFocusGate":
  Input #locked_in .FocusOverrideDisabled disabled=@locked <-> txt w=180 h=28
"#;
    let mut dgapp = App::new()
        .load_aul(aul_dis_gate)
        .state("locked", false)
        .state("txt", "hi")
        .into_headless()
        .expect("dgapp");
    dgapp.frame(300.0, 120.0).expect("f1");
    dgapp.session.set_focus(1, Some("locked_in"), true);
    // Lock input BEFORE next frame while it still holds focus!
    dgapp.set_state("locked", true);
    let txt_out = dgapp.session.text_input("Z").expect("text while locked");
    assert!(
        !txt_out.consumed && dgapp.state("txt").and_then(TypedValue::as_str) == Some("hi"),
        "base disabled=@locked must suppress `focus disabled=false` immediately before next frame"
    );

    // 4. [P2] Zero-clone filtered hit test over a wide flat view stays accurate and O(1) indexed!
    let mut aul_wide =
        String::from("use Studio\nWindow #root \"WideFlat\":\n  Stack w=400 h=200:\n");
    for i in 0..200 {
        aul_wide.push_str(&format!(
            "    Button #b{i} \"B\" x={} y={} w=18 h=18 -> ok\n",
            (i % 20) * 20,
            (i / 20) * 20
        ));
    }
    aul_wide.push_str("    if @top_vis:\n      Panel #top_cover bg=#112233 w=400 h=200\n");
    let mut wfapp = App::new()
        .load_aul(&aul_wide)
        .state("top_vis", true)
        .into_headless()
        .expect("wfapp");
    wfapp.frame(400.0, 200.0).expect("f1 wide");
    assert_eq!(
        wfapp.session.hit_test(1, 5.0, 5.0).map(|h| h.author_id),
        Some("top_cover".into())
    );
    // Hide top cover between frames -> hit_test must immediately fall through to #b0!
    wfapp.set_state("top_vis", false);
    assert_eq!(
        wfapp.session.hit_test(1, 5.0, 5.0).map(|h| h.author_id),
        Some("b0".into()),
        "zero-clone filtered hit test must immediately expose underlying #b0 when #top_cover hides"
    );
}
