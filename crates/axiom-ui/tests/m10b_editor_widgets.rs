//! M10b Editor & Interactive Framework Gap Verification (`C1`, `C2`, `C5`, `C6`, `C7`, `N5`, `N6`, `N9`, `N10`, `G-52`, `G-54`).

use axiom_ui::{
    indexmap::IndexMap, wgpu, ActionRef, App, AxiomWgpuRenderer, Color, ColorProfile, DisplayCmd,
    DisplayList, DockController, DragDropEvent, FontSystem, HeadlessGpuContext, KeyModifiers, Rect,
    ResourceHandle, TextureFilter, TypedValue, UiKeyEvent, UiViewport,
};
use axiom_ui_core::{NineSlice, NineSliceCenter};
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn rec(pairs: Vec<(&str, TypedValue)>) -> TypedValue {
    let mut m = IndexMap::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    TypedValue::Record(m)
}

#[test]
fn m10b_c1_structured_table_incremental_list_for_args_and_4k_console_perf() {
    let actions: Arc<Mutex<Vec<ActionRef>>> = Arc::new(Mutex::new(Vec::new()));
    let act_clone = Arc::clone(&actions);

    let aul = r#"
use Studio
Window #root "Console & Loop":
  Column pad=8 gap=6 fill:
    TableView #console columns="Level|File|Message" col_widths="80,140,1*" multi_select=true stick_to_bottom=true rows=@console.rows <-> console.selected h=220
    Column #loop_box gap=4:
      for row in @quick.items key=row.seq:
        Button @row.label h=26 -> open(@row.seq)
"#;

    let mut rows: Vec<TypedValue> = Vec::with_capacity(4000);
    for i in 0..4000usize {
        let lvl = if i % 10 == 0 {
            "ERROR"
        } else if i % 5 == 0 {
            "WARN"
        } else {
            "INFO"
        };
        let col = if lvl == "ERROR" {
            "#e04c54"
        } else if lvl == "WARN" {
            "#e8a834"
        } else {
            "#589ef2"
        };
        rows.push(rec(vec![
            ("id", TypedValue::String(format!("log_{i}"))),
            (
                "cells",
                TypedValue::List(vec![
                    rec(vec![
                        ("text", TypedValue::String(lvl.into())),
                        ("color", TypedValue::String(col.into())),
                        ("badge", TypedValue::Bool(true)),
                    ]),
                    rec(vec![
                        (
                            "text",
                            TypedValue::String(format!("src/mod_{}.rs:12", i % 20)),
                        ),
                        ("link", TypedValue::Bool(true)),
                        (
                            "action",
                            TypedValue::String(format!("jump_file(src/mod_{}.rs:12)", i % 20)),
                        ),
                    ]),
                    TypedValue::String(format!("Structured engine message #{i}")),
                ]),
            ),
        ]));
    }

    let quick_items = TypedValue::List(vec![
        rec(vec![
            ("seq", TypedValue::Int(101)),
            ("label", TypedValue::String("Entry A".into())),
        ]),
        rec(vec![
            ("seq", TypedValue::Int(102)),
            ("label", TypedValue::String("Entry B".into())),
        ]),
    ]);

    let mut app = App::new()
        .load_aul(aul)
        .state("console.rows", TypedValue::List(rows))
        .state("console.selected", "")
        .state("quick.items", quick_items)
        .command("open", {
            let a = Arc::clone(&act_clone);
            move |ctx| a.lock().unwrap().push(ctx.action.clone())
        })
        .command("jump_file", {
            let a = Arc::clone(&act_clone);
            move |ctx| a.lock().unwrap().push(ctx.action.clone())
        })
        .into_headless()
        .expect("headless");

    let dl = app.frame(960.0, 540.0).expect("frame 0");
    assert!(
        !dl.commands.is_empty(),
        "4,000-row virtualized console must emit display commands"
    );

    // 1. Incremental list append + splice without replacing the whole list (`G-10`)
    let new_len = app.push_list_item(
        "console.rows",
        rec(vec![
            ("id", TypedValue::String("log_4000".into())),
            (
                "cells",
                TypedValue::List(vec![
                    rec(vec![
                        ("text", TypedValue::String("ERROR".into())),
                        ("color", TypedValue::String("#ff5566".into())),
                        ("badge", TypedValue::Bool(true)),
                    ]),
                    rec(vec![
                        ("text", TypedValue::String("src/shader.wgsl:42".into())),
                        ("link", TypedValue::Bool(true)),
                        (
                            "action",
                            TypedValue::String("jump_file(src/shader.wgsl:42)".into()),
                        ),
                    ]),
                    TypedValue::String("Appended incrementally".into()),
                ]),
            ),
        ]),
    );
    assert_eq!(new_len, 4001);

    // Measure incremental append + frame resolve on 4,001 rows (must be O(visible), fast!)
    let t0 = Instant::now();
    for k in 0..10usize {
        app.push_list_item(
            "console.rows",
            rec(vec![
                ("id", TypedValue::String(format!("log_inc_{k}"))),
                (
                    "cells",
                    TypedValue::List(vec![
                        TypedValue::String("INFO".into()),
                        TypedValue::String("tick.rs:1".into()),
                        TypedValue::String(format!("Live log {k}")),
                    ]),
                ),
            ]),
        );
        let _ = app.frame(960.0, 540.0).expect("incremental frame");
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / 10.0;
    println!(
        "[M10b C1] 4,000-row structured Console incremental append+resolve avg = {avg_ms:.3} ms"
    );

    // 2. Scroll programmatically to top (row 0) and click row 0's link column (column 1: x in 80..220)
    let tbl_rect = app.layout_rect("console").expect("console rect");
    app.scroll_to("console", 0.0, 0.0).expect("scroll top");
    app.click(tbl_rect.x + 120.0, tbl_rect.y + 28.0 + 13.0)
        .expect("click row 0 link");
    assert_eq!(app.state_str("console.selected"), Some("log_0"));
    assert!(
        actions
            .lock()
            .unwrap()
            .iter()
            .any(|a| a.name == "jump_file"),
        "clicking link cell must emit cell action 'jump_file', got {:?}",
        *actions.lock().unwrap()
    );

    // Ctrl+Click row 1 -> multi-select keeps both log_0 and log_1
    app.set_modifiers(KeyModifiers {
        ctrl: true,
        ..KeyModifiers::default()
    });
    app.click(tbl_rect.x + 20.0, tbl_rect.y + 28.0 + 26.0 + 13.0)
        .expect("ctrl-click row 1");
    app.set_modifiers(KeyModifiers::default());
    let sel_ids = app
        .session
        .engine
        .instances
        .state(&app.session.engine.instance_id_by_author("console").unwrap())
        .and_then(|s| s.get("selected_ids"))
        .cloned();
    assert_eq!(
        sel_ids,
        Some(TypedValue::List(vec![
            TypedValue::String("log_0".into()),
            TypedValue::String("log_1".into()),
        ]))
    );

    // 3. `for` loop action argument interpolation (`G-11`): clicking 2nd expanded button emits `open(102)`!
    let loop_btn_102 = app
        .layout_rect("quick_items_102_0")
        .expect("expanded keyed loop button for seq 102");
    app.click(
        loop_btn_102.x + loop_btn_102.w * 0.5,
        loop_btn_102.y + loop_btn_102.h * 0.5,
    )
    .expect("click loop item 102");
    assert!(
        actions
            .lock()
            .unwrap()
            .iter()
            .any(|a| a.name == "open" && a.args == vec!["102".to_string()]),
        "for-loop action must interpolate @row.seq -> 102, got {:?}",
        *actions.lock().unwrap()
    );
}

#[test]
fn m10b_c2_treeview_stable_ids_collapse_multiselect_rename_reparent() {
    let events: Arc<Mutex<Vec<ActionRef>>> = Arc::new(Mutex::new(Vec::new()));
    let ev_c = Arc::clone(&events);

    let aul = r#"
use Studio
Window #root "Hierarchy":
  TreeView #tree rows=@hier.rows multi_select=true editable=true draggable=true <-> hier.selected fill
"#;

    let tree_rows = TypedValue::List(vec![
        rec(vec![
            ("id", TypedValue::String("root_scene".into())),
            ("label", TypedValue::String("SceneRoot".into())),
            ("depth", TypedValue::Int(0)),
            ("icon", TypedValue::String("folder".into())),
        ]),
        rec(vec![
            ("id", TypedValue::String("ent_1".into())),
            ("label", TypedValue::String("Cube".into())),
            ("depth", TypedValue::Int(1)),
            ("icon", TypedValue::String("mesh".into())),
        ]),
        rec(vec![
            ("id", TypedValue::String("ent_2".into())),
            ("label", TypedValue::String("Cube".into())),
            ("depth", TypedValue::Int(1)),
            ("icon", TypedValue::String("mesh".into())),
        ]),
    ]);

    let mut app = App::new()
        .load_aul(aul)
        .state("hier.rows", tree_rows)
        .state("hier.selected", "")
        .command("tree_toggle", {
            let e = Arc::clone(&ev_c);
            move |ctx| e.lock().unwrap().push(ctx.action.clone())
        })
        .command("tree_rename", {
            let e = Arc::clone(&ev_c);
            move |ctx| e.lock().unwrap().push(ctx.action.clone())
        })
        .command("tree_reparent", {
            let e = Arc::clone(&ev_c);
            move |ctx| e.lock().unwrap().push(ctx.action.clone())
        })
        .into_headless()
        .expect("headless");

    app.frame(320.0, 300.0).expect("frame");
    let tr = app.layout_rect("tree").expect("tree rect");

    // 1. Two identically named "Cube" rows resolve to distinct stable IDs ("ent_1" vs "ent_2")
    app.click(tr.x + 80.0, tr.y + 4.0 + 24.0 + 12.0)
        .expect("click first Cube");
    assert_eq!(app.state_str("hier.selected"), Some("ent_1"));

    app.click(tr.x + 80.0, tr.y + 4.0 + 48.0 + 12.0)
        .expect("click second Cube");
    assert_eq!(app.state_str("hier.selected"), Some("ent_2"));

    // 2. Ctrl+Click multi-select
    app.set_modifiers(KeyModifiers {
        ctrl: true,
        ..KeyModifiers::default()
    });
    app.click(tr.x + 80.0, tr.y + 4.0 + 24.0 + 12.0)
        .expect("ctrl-click ent_1");
    app.set_modifiers(KeyModifiers::default());
    let sel_ids = app
        .session
        .engine
        .instances
        .state(&app.session.engine.instance_id_by_author("tree").unwrap())
        .and_then(|s| s.get("selected_ids"))
        .cloned();
    assert_eq!(
        sel_ids,
        Some(TypedValue::List(vec![
            TypedValue::String("ent_2".into()),
            TypedValue::String("ent_1".into()),
        ]))
    );

    // 3. Inline rename via F2 + typing + Enter (and verify `is_text_input_focused` yields shortcuts!)
    app.press_key("F2").expect("F2 rename");
    assert!(app.session.is_text_input_focused(1));
    app.type_text("_Hero").expect("type suffix");
    app.press_key("Enter").expect("commit rename");
    assert!(!app.session.is_text_input_focused(1));
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .any(|a| a.name == "tree_rename" && a.args == vec!["ent_1", "Cube_Hero"]),
        "expected tree_rename(ent_1, Cube_Hero), got {:?}",
        *events.lock().unwrap()
    );

    // 4. Drag reparent ent_2 onto ent_1
    app.drag(
        tr.x + 80.0,
        tr.y + 4.0 + 48.0 + 12.0,
        tr.x + 80.0,
        tr.y + 4.0 + 24.0 + 12.0,
        4,
    )
    .expect("drag reparent");
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .any(|a| a.name == "tree_reparent" && a.args[0] == "ent_2" && a.args[1] == "ent_1"),
        "expected tree_reparent(ent_2, ent_1, ...), got {:?}",
        *events.lock().unwrap()
    );

    // 5. Collapse SceneRoot by clicking disclosure chevron -> children disappear!
    app.click(tr.x + 12.0, tr.y + 4.0 + 12.0)
        .expect("collapse root");
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .any(|a| a.name == "tree_toggle" && a.args == vec!["root_scene", "false"]),
        "expected tree_toggle(root_scene, false)"
    );
    let dl_collapsed = app.frame(320.0, 300.0).expect("collapsed frame");
    let has_cube_text = dl_collapsed.commands.iter().any(|c| match c {
        DisplayCmd::Clip { children, .. } => children.iter().any(|ch| {
            matches!(
                ch,
                DisplayCmd::DrawGlyphRun { text, .. } if text.contains("Cube")
            )
        }),
        _ => false,
    });
    assert!(
        !has_cube_text,
        "collapsed children must not be painted after collapsing parent"
    );
}

#[test]
fn m10b_c5_dnd_viewport_hole_c6_dock_c7_menus_n5_n6_n9_n10() {
    let fired: Arc<Mutex<Vec<ActionRef>>> = Arc::new(Mutex::new(Vec::new()));
    let f_clone = Arc::clone(&fired);

    // A) C5 Drag & Drop across widget -> rejecting target -> ViewportHole + Escape cancel
    let dnd_aul = r#"
use Studio
Window #root "DnD":
  Row pad=8 gap=12 fill:
    Button #asset_card "Crate.glb" draggable=true drag_kind="asset" drag_payload="meshes/crate.glb" w=120 h=40
    Panel #mat_slot "Material Only" drop_target=true drop_accept="material" bg=#222832 w=140 h=80
    Panel #scene_vp viewport_hole=true drop_accept="asset" fill
"#;
    let mut dnd = App::new()
        .load_aul(dnd_aul)
        .command("drop", {
            let f = Arc::clone(&f_clone);
            move |ctx| f.lock().unwrap().push(ctx.action.clone())
        })
        .into_headless()
        .expect("dnd headless");
    dnd.frame(800.0, 400.0).expect("dnd frame");
    let card = dnd.layout_rect("asset_card").unwrap();
    let mat_slot = dnd.layout_rect("mat_slot").unwrap();
    let vp = dnd.layout_rect("scene_vp").unwrap();

    // Drag onto incompatible target -> rejected (DragCancel on release)
    let out_rej = dnd
        .drag(
            card.x + 20.0,
            card.y + 20.0,
            mat_slot.x + 20.0,
            mat_slot.y + 20.0,
            4,
        )
        .expect("drag reject");
    assert!(
        out_rej
            .drag_drop_events
            .iter()
            .any(|e| matches!(e, DragDropEvent::DragCancel { .. })),
        "incompatible drop_accept must cancel drop"
    );

    // Drag onto ViewportHole -> accepted Drop!
    let out_ok = dnd
        .drag(card.x + 20.0, card.y + 20.0, vp.x + 60.0, vp.y + 60.0, 4)
        .expect("drag to viewport");
    assert!(
        out_ok.drag_drop_events.iter().any(|e| matches!(
            e,
            DragDropEvent::Drop {
                target_id,
                on_viewport_hole: true,
                payload,
                ..
            } if target_id == "scene_vp" && payload.data == "meshes/crate.glb"
        )),
        "expected Drop onto ViewportHole, got {:?}",
        out_ok.drag_drop_events
    );
    assert!(
        fired
            .lock()
            .unwrap()
            .iter()
            .any(|a| a.name == "drop" && a.args == vec!["scene_vp", "asset", "meshes/crate.glb"]),
        "expected drop command emission"
    );

    // B) C6 Interactive DockWidget backed by DockController with real child panes
    let init_dock = DockController::studio_default().to_json().unwrap();
    let dock_aul = r#"
use Studio
Window #root "Dock":
  Dock #dock <-> dock.json fill:
    Panel #Hierarchy bg=#1c212b fill:
      Text #h_lbl "Hierarchy Pane"
    Panel #Scene viewport_hole=true fill
    Panel #Game viewport_hole=true fill
    Panel #Inspector bg=#1c212b fill:
      Text #i_lbl "Inspector Pane"
"#;
    let mut dock_app = App::new()
        .load_aul(dock_aul)
        .state("dock.json", init_dock)
        .into_headless()
        .expect("dock app");
    let dl_dock = dock_app.frame(1000.0, 600.0).expect("dock frame");
    assert!(
        dl_dock
            .commands
            .iter()
            .any(|c| matches!(c, DisplayCmd::ViewportHole { .. })),
        "Dock must emit ViewportHole for Scene"
    );
    let h_rect = dock_app
        .layout_rect("Hierarchy")
        .expect("Hierarchy pane rect");
    let s_rect = dock_app.layout_rect("Scene").expect("Scene pane rect");
    assert!(
        s_rect.x > h_rect.x,
        "Scene must be placed to the right of Hierarchy"
    );

    // Drag Hierarchy tab onto right edge of Scene -> updates persisted DockController JSON!
    let dock_rect = dock_app.layout_rect("dock").unwrap();
    dock_app
        .drag(
            dock_rect.x + 24.0,
            dock_rect.y + 14.0,
            s_rect.x + s_rect.w * 0.9,
            s_rect.y + s_rect.h * 0.5,
            5,
        )
        .expect("drag dock tab");
    let updated_json = dock_app.state_str("dock.json").expect("updated dock json");
    let parsed_back =
        DockController::from_json(updated_json).expect("valid saved DockController JSON");
    assert!(parsed_back.workspace.contains_pane("Hierarchy"));

    // C) C7 Nested MenuBar & ContextMenu at cursor + N5 FloatingWindow + N6 2D ScrollView + N9 Popup + N10 Icons
    let menu_items = TypedValue::List(vec![
        rec(vec![
            ("label", TypedValue::String("File".into())),
            (
                "children",
                TypedValue::List(vec![
                    rec(vec![
                        ("label", TypedValue::String("Save".into())),
                        ("shortcut", TypedValue::String("Ctrl+S".into())),
                        ("checked", TypedValue::Bool(true)),
                        ("action", TypedValue::String("file_save".into())),
                    ]),
                    rec(vec![("separator", TypedValue::Bool(true))]),
                    rec(vec![
                        ("label", TypedValue::String("Export".into())),
                        (
                            "children",
                            TypedValue::List(vec![rec(vec![
                                ("label", TypedValue::String("glTF".into())),
                                ("action", TypedValue::String("export_gltf".into())),
                            ])]),
                        ),
                    ]),
                    rec(vec![
                        ("label", TypedValue::String("Disabled Item".into())),
                        ("disabled", TypedValue::Bool(true)),
                        ("action", TypedValue::String("must_not_fire".into())),
                    ]),
                ]),
            ),
        ]),
        rec(vec![
            ("label", TypedValue::String("Edit".into())),
            ("children", TypedValue::List(vec![])),
        ]),
    ]);

    let ctx_items = TypedValue::List(vec![
        rec(vec![
            ("label", TypedValue::String("Duplicate".into())),
            ("shortcut", TypedValue::String("Ctrl+D".into())),
            ("action", TypedValue::String("ctx_dup".into())),
        ]),
        rec(vec![("separator", TypedValue::Bool(true))]),
        rec(vec![
            ("label", TypedValue::String("Delete".into())),
            ("action", TypedValue::String("ctx_del".into())),
        ]),
    ]);

    let tab_items = TypedValue::List(vec![
        rec(vec![
            ("id", TypedValue::String("scene".into())),
            ("label", TypedValue::String("Scene".into())),
            ("icon_texture", TypedValue::Int(77)),
            ("badge", TypedValue::String("3".into())),
            ("closable", TypedValue::Bool(true)),
        ]),
        rec(vec![
            ("id", TypedValue::String("game".into())),
            ("label", TypedValue::String("Game".into())),
        ]),
    ]);

    let chrome_aul = r#"
use Studio
Window #root "Editor Chrome":
  Column fill:
    MenuBar #menubar menu_items=@menus.main h=28
    Row gap=8 pad=8:
      Button #btn_anchor "Anchor" icon_texture=77 icon_uv="0,0,1,1" icon_size=16 context_menu="ctx_menu" w=110 h=30
      Tabs #icon_tabs tabs=@tabs.list h=32 w=280
    ScrollView #scroller stick_to_bottom=true w=240 h=100:
      Column w=420 gap=4:
        Text "Line 1" h=40
        Text "Line 2" h=40
        Text "Line 3" h=40
        Text "Line 4" h=40
    FloatingWindow #float_win "Inspector Float" x=420 y=80 w=220 h=150 z_layer="foreground":
      Text #fw_body "Floating Content"
    Popup #anchor_popup anchor_id="btn_anchor" open=@popup.open <-> popup.open w=180 h=80 z_layer="foreground":
      Text #pop_body "Anchored Popup"
    ContextMenu #ctx_menu menu_items=@menus.ctx open=false z_layer="foreground"
"#;

    let chrome_acts: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let ca_c = Arc::clone(&chrome_acts);
    let mut app = App::new()
        .load_aul(chrome_aul)
        .state("menus.main", menu_items)
        .state("menus.ctx", ctx_items)
        .state("tabs.list", tab_items)
        .state("popup.open", true)
        .command("file_save", {
            let a = Arc::clone(&ca_c);
            move |_| a.lock().unwrap().push("file_save".into())
        })
        .command("export_gltf", {
            let a = Arc::clone(&ca_c);
            move |_| a.lock().unwrap().push("export_gltf".into())
        })
        .command("ctx_dup", {
            let a = Arc::clone(&ca_c);
            move |_| a.lock().unwrap().push("ctx_dup".into())
        })
        .command("must_not_fire", {
            let a = Arc::clone(&ca_c);
            move |_| a.lock().unwrap().push("must_not_fire".into())
        })
        .into_headless()
        .expect("chrome app");

    let dl = app.frame(900.0, 500.0).expect("chrome frame");

    // N10: Button + Tabs emit DrawImage for texture handle 77!
    let icon_draws = dl
        .commands
        .iter()
        .filter(|c| {
            matches!(
                c,
                DisplayCmd::DrawImage { texture, .. } if texture.id == 77
            )
        })
        .count();
    assert!(
        icon_draws >= 2,
        "expected DrawImage on both Button and Tabs, got {icon_draws}"
    );

    // N9: Anchored Popup positioned below `#btn_anchor`, then dismissed by Escape!
    let anchor_r = app.layout_rect("btn_anchor").unwrap();
    let pop_body_r = app.layout_rect("pop_body").unwrap();
    assert!(
        pop_body_r.y >= anchor_r.bottom(),
        "anchored popup child y={} must open below anchor bottom={}",
        pop_body_r.y,
        anchor_r.bottom()
    );
    app.press_key("Escape").expect("Esc closes popup");
    assert_eq!(app.state_bool("popup.open"), Some(false));

    // N6: 2D ScrollView (`stick_to_bottom=true` + Shift+wheel horizontal + programmatic `scroll_to`)
    let (_, sy0) = app.scroll_offset("scroller").expect("scroll offset");
    assert!(
        sy0 > 20.0,
        "stick_to_bottom should start scrolled to bottom, got {sy0}"
    );
    let scr_r = app.layout_rect("scroller").unwrap();
    app.set_modifiers(KeyModifiers {
        shift: true,
        ..KeyModifiers::default()
    });
    app.wheel(scr_r.x + 20.0, scr_r.y + 20.0, 0.0, -40.0)
        .expect("shift-wheel horizontal");
    app.set_modifiers(KeyModifiers::default());
    let (sx1, _) = app
        .scroll_offset("scroller")
        .expect("scroll offset after shift-wheel");
    assert!(sx1 > 0.0, "Shift+wheel must scroll horizontally, got {sx1}");
    app.scroll_to("scroller", 15.0, 10.0)
        .expect("programmatic scroll_to");
    assert_eq!(app.scroll_offset("scroller"), Some((15.0, 10.0)));

    // N5: FloatingWindow drag move + bottom-right resize
    let fw0 = app.layout_rect("float_win").unwrap();
    app.drag(fw0.x + 40.0, fw0.y + 12.0, fw0.x + 90.0, fw0.y + 42.0, 3)
        .expect("move floating window");
    let fw1 = app.layout_rect("float_win").unwrap();
    assert!((fw1.x - (fw0.x + 50.0)).abs() < 2.0);
    assert!((fw1.y - (fw0.y + 30.0)).abs() < 2.0);
    app.drag(
        fw1.right() - 4.0,
        fw1.bottom() - 4.0,
        fw1.right() + 36.0,
        fw1.bottom() + 26.0,
        3,
    )
    .expect("resize floating window");
    let fw2 = app.layout_rect("float_win").unwrap();
    assert!((fw2.w - (fw1.w + 40.0)).abs() < 2.0);
    assert!((fw2.h - (fw1.h + 30.0)).abs() < 2.0);

    // C7: Nested MenuBar (open File -> hover Export -> click glTF!)
    let mb = app.layout_rect("menubar").unwrap();
    app.click(mb.x + 24.0, mb.y + 14.0).expect("open File menu");
    // Item 0: Save (y+4..y+30), Item 1: Sep (y+30..y+39), Item 2: Export (y+39..y+65)
    app.move_pointer(mb.x + 40.0, mb.bottom() + 50.0)
        .expect("hover Export submenu");
    // Submenu opens to the right of File panel (x ~ mb.x + 176 + 30)
    app.click(mb.x + 220.0, mb.bottom() + 50.0)
        .expect("click glTF submenu leaf");
    assert!(
        chrome_acts
            .lock()
            .unwrap()
            .iter()
            .any(|s| s == "export_gltf"),
        "nested submenu item must fire 'export_gltf', got {:?}",
        *chrome_acts.lock().unwrap()
    );

    // C7: Right-click `#btn_anchor` opens `ContextMenu` at cursor -> click Duplicate!
    app.right_click_id("btn_anchor")
        .expect("right click anchor");
    let cx = anchor_r.x + anchor_r.w * 0.5;
    let cy = anchor_r.y + anchor_r.h * 0.5;
    app.click(cx + 24.0, cy + 14.0).expect("click Duplicate");
    assert!(
        chrome_acts.lock().unwrap().iter().any(|s| s == "ctx_dup"),
        "context menu item must fire 'ctx_dup', got {:?}",
        *chrome_acts.lock().unwrap()
    );
}

#[test]
fn m10b_g52_oversized_nine_slice_and_g54_font_hot_reload() {
    let gpu = HeadlessGpuContext::new().expect("wgpu adapter");
    let fonts = FontSystem::with_system_defaults();
    let gen0 = fonts.font_generation();

    // G-54: Load & replace custom family on shared FontSystem -> generation increments, no duplicate faces!
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let sample_font = std::path::Path::new(&windir)
        .join("Fonts")
        .join("arial.ttf");
    if let Ok(bytes) = std::fs::read(&sample_font) {
        let added1 = fonts
            .load_font_bytes_shared("hot_custom", bytes.clone())
            .expect("load 1");
        assert!(added1 >= 1);
        let gen1 = fonts.font_generation();
        assert!(gen1 > gen0);
        let count_after_first = fonts.font_count();

        let _ = fonts
            .replace_font_bytes_shared("hot_custom", bytes)
            .expect("replace");
        let gen2 = fonts.font_generation();
        assert!(gen2 > gen1);
        assert!(
            fonts.font_count() <= count_after_first + 1,
            "replacing font family should not accumulate unbounded duplicates"
        );

        let removed = fonts.remove_font_family("hot_custom");
        assert!(removed >= 1);
        assert!(fonts.font_generation() > gen2);
    }

    // G-52: Oversized nine-slice margins [40, 40, 40, 40] on a 16x16 texture must scale down & render cleanly!
    let mut renderer =
        AxiomWgpuRenderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm);
    let tex_rgba = vec![255u8; 16 * 16 * 4];
    let handle = renderer.upload_rgba_auto(
        &gpu.device,
        &gpu.queue,
        16,
        16,
        &tex_rgba,
        false,
        TextureFilter::Linear,
    );
    let mut dl = DisplayList::new(128.0, 128.0, ColorProfile::SrgbCompatibility);
    dl.push(DisplayCmd::DrawImage {
        texture: handle,
        src_rect: Rect::new(0.0, 0.0, 16.0, 16.0),
        dst_rect: Rect::new(16.0, 16.0, 96.0, 64.0),
        tint: Color::rgb(80, 190, 255),
        nine_slice: Some(NineSlice {
            margins: [40, 40, 40, 40],
            center: NineSliceCenter::Stretch,
        }),
    });
    let (img, stats) = renderer
        .render_offscreen_readback(&gpu, &dl, &fonts, 1.0, Some(Color::rgb(0, 0, 0)))
        .expect("oversized nine-slice must NOT fail preflight with invalid_nine_slice");
    assert!(stats.draw_calls >= 1);
    let px = img.pixel(64, 48);
    assert!(
        px[2] > 200,
        "expected blue-tinted 9-slice pixels inside dst_rect, got {px:?}"
    );
    let _ = ResourceHandle::new(1, 1);
    let _ = UiViewport::full(128, 128, 1.0);
    let _ = UiKeyEvent::press("Escape");
}
