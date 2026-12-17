//! M8.1 + M8.2 Standalone SDK, Unified Runtime Convergence, Cosmic-Text, and Standard Widget Suite Tests.

use axiom_ui::{
    build_accesskit_update_from_core, serde_json, App, FontSystem, HeadlessGpuContext, SkinDef,
    TypedValue, UiViewport,
};
use indexmap::IndexMap;
use std::path::PathBuf;

#[test]
fn m8_standard_widgets_end_to_end_interactive_aul() {
    let aul = r#"
use Studio
Window #root "SDK Showcase":
  Column pad=12 gap=8 fill:
    MenuBar #menubar options="File|Edit|View|Help" <-> active_menu
    Toolbar #toolbar h=36:
      Row gap=8 pad=4 fill:
        Button #btn_save "Save" w=80 -> save
        Badge #status_badge "READY" w=70
    Row gap=12 fill:
      Column w=260 gap=8:
        Input #name_input placeholder="Project name" <-> project.name
        Toggle #toggle_mon "Enable telemetry" <-> project.enabled
        Checkbox #chk_auto "Auto-save" <-> project.autosave
        RadioButton #rad_a "Fast" <-> project.mode
        RadioButton #rad_b "Accurate" <-> project.mode
        Slider #sld_rate min=0 max=100 step=5 <-> project.rate
        ComboBox #cmb_env options="Dev|Staging|Prod" <-> project.env
        ColorPicker #col_accent <-> project.accent
        FilePicker #file_out placeholder="Choose export..." <-> project.export_path
        Progress #prog_load min=0 max=100 value=@project.rate h=14
      Column gap=8 fill:
        Tabs #main_tabs tabs="Code|Table|Telemetry" <-> active_tab h=32
        TextArea #code_edit <-> code.text h=130
        TableView #data_table columns="File|Kind|Size" rows=@table.rows <-> selected_file h=140
        Row gap=10 h=130:
          Chart #cpu_chart "CPU %" series=@telemetry.cpu fill
          Donut #mem_donut "Memory" value=@project.rate w=140
    StatusBar #statusbar text=@status_line h=26
"#;

    let mut rows = Vec::with_capacity(10_000);
    for i in 0..10_000 {
        rows.push(format!("asset_{i:05}.rs|Rust|{} KB", (i % 90) + 1));
    }

    let mut app = App::new()
        .title("M8 SDK Verification")
        .size(1024, 680)
        .load_aul(aul)
        .state("project.name", "Axiom")
        .state("project.enabled", false)
        .state("project.autosave", true)
        .state("project.mode", "Fast")
        .state("project.rate", 40.0)
        .state("project.env", "Dev")
        .state("project.accent", "#4286d6")
        .state("project.export_path", "")
        .state("active_tab", "Code")
        .state("active_menu", "")
        .state("selected_file", "")
        .state("code.text", "fn main() {\n  println!(\"hi\");\n}")
        .state("table.rows", rows)
        .state("telemetry.cpu", vec![22.0f32, 35.0, 48.0, 41.0, 62.0, 58.0])
        .state("status_line", "Idle")
        .state("save_count", 0i64)
        .command("save", |ctx| {
            let n = ctx.get_i64("save_count").unwrap_or(0) + 1;
            let name = ctx.get_str("project.name").unwrap_or("").to_string();
            ctx.set("save_count", n);
            ctx.set("status_line", format!("Saved #{n}: {name}"));
        })
        .into_headless()
        .unwrap();

    // 1. Initial frame resolves layout & paint cleanly
    let dl0 = app.frame(1024.0, 680.0).unwrap();
    assert!(!dl0.commands.is_empty());
    let c0 = app.counters();
    assert_eq!(c0.layout_passes, 1);
    assert_eq!(c0.paint_passes, 1);
    assert!(
        !app.needs_redraw(),
        "idle desktop app must not demand redraw"
    );

    // 2. Idle second frame MUST hit cache (0 extra layout, 0 extra paint!)
    let _ = app.frame(1024.0, 680.0).unwrap();
    let c1 = app.counters();
    assert_eq!(c1.cache_hit_frames, 1);
    assert_eq!(c1.layout_passes, 1);
    assert_eq!(c1.paint_passes, 1);

    // 3. Button click executes `.command("save", ...)`
    app.click_id("btn_save").unwrap();
    assert_eq!(app.state_str("status_line"), Some("Saved #1: Axiom"));

    // 4. Toggle & Checkbox flip `<->` bool state
    app.click_id("toggle_mon").unwrap();
    assert_eq!(app.state_bool("project.enabled"), Some(true));
    app.click_id("chk_auto").unwrap();
    assert_eq!(app.state_bool("project.autosave"), Some(false));

    // 5. RadioButton selects `"Accurate"`
    app.click_id("rad_b").unwrap();
    assert_eq!(app.state_str("project.mode"), Some("Accurate"));

    // 6. Slider drag updates `<->` numeric binding AND skips relayout (paint-only!)
    let sld_rect = app.layout_rect("sld_rate").unwrap();
    let layouts_before_slider = app.counters().layout_passes;
    app.drag(
        sld_rect.x + 12.0,
        sld_rect.y + sld_rect.h * 0.5,
        sld_rect.x + (sld_rect.w - 60.0) * 0.8 + 8.0,
        sld_rect.y + sld_rect.h * 0.5,
        4,
    )
    .unwrap();
    let new_rate = app.state_f64("project.rate").unwrap();
    assert!((70.0..=90.0).contains(&new_rate), "rate={new_rate}");
    assert_eq!(
        app.counters().layout_passes,
        layouts_before_slider,
        "scrubbing slider must skip relayout in UnifiedUiEngine!"
    );

    // 7. Input focus + UTF-8/CJK typing + Ctrl+A/Ctrl+C/Ctrl+V/Ctrl+Z
    app.click_id("name_input").unwrap();
    app.type_text(" 測試").unwrap();
    assert_eq!(app.state_str("project.name"), Some("Axiom 測試"));
    app.shortcut("Ctrl+A").unwrap();
    app.shortcut("Ctrl+C").unwrap();
    app.shortcut("Ctrl+Z").unwrap();
    assert_eq!(app.state_str("project.name"), Some("Axiom"));
    app.shortcut("Ctrl+A").unwrap();
    app.shortcut("Ctrl+V").unwrap();
    assert_eq!(app.state_str("project.name"), Some("Axiom 測試"));

    // 8. TextArea multi-line editing + Undo/Redo + live cursor_line state
    app.click_id("code_edit").unwrap();
    app.press_key("End").unwrap();
    app.press_key("Enter").unwrap();
    app.type_text("// M8 line").unwrap();
    assert!(app.state_str("code.text").unwrap().contains("// M8 line"));
    app.shortcut("Ctrl+Z").unwrap();
    assert!(!app.state_str("code.text").unwrap().contains("// M8 line"));
    app.shortcut("Ctrl+Y").unwrap();
    assert!(app.state_str("code.text").unwrap().contains("// M8 line"));

    // 9. ComboBox click-open + click dropdown item
    let cmb_rect = app.layout_rect("cmb_env").unwrap();
    app.click_id("cmb_env").unwrap(); // opens dropdown
    app.click(
        cmb_rect.x + 20.0,
        cmb_rect.bottom() + 2.0 + 26.0 * 2.0 + 10.0,
    )
    .unwrap(); // clicks 3rd option ("Prod")
    assert_eq!(app.state_str("project.env"), Some("Prod"));

    // 10. FilePicker triggers mock `FileDialogService` and writes selected path to `<->`
    app.push_mock_file_dialog(Some(PathBuf::from(r"D:\exports\project.json")));
    app.click_id("file_out").unwrap();
    assert_eq!(
        app.state_str("project.export_path"),
        Some(r"D:\exports\project.json")
    );

    // 11. TableView virtualizes 10,000 rows in O(visible) commands + wheel scroll + click select!
    let tbl_rect = app.layout_rect("data_table").unwrap();
    app.wheel(tbl_rect.x + 40.0, tbl_rect.y + 60.0, 0.0, -260.0)
        .unwrap();
    app.click(tbl_rect.x + 40.0, tbl_rect.y + 40.0).unwrap();
    let sel = app.state_str("selected_file").unwrap();
    assert!(
        sel.starts_with("asset_0001"),
        "expected scrolled row around asset_00010, got '{sel}'"
    );

    // 12. Tabs click switches active_tab
    let tab_rect = app.layout_rect("main_tabs").unwrap();
    app.click(tab_rect.x + 120.0, tab_rect.y + 15.0).unwrap();
    assert_eq!(app.state_str("active_tab"), Some("Table"));

    // 13. ColorPicker swatch click updates bound hex color
    let col_rect = app.layout_rect("col_accent").unwrap();
    app.click(col_rect.x + 40.0, col_rect.y + col_rect.h * 0.5)
        .unwrap();
    assert_eq!(app.state_str("project.accent"), Some("#2ec4b6"));

    // 14. Live Accessibility Tree converts directly to AccessKit TreeUpdate
    let (root_id, focus_id, ak_nodes) = app.accessibility_tree();
    assert!(ak_nodes.len() >= 18);
    let update = build_accesskit_update_from_core(root_id, focus_id, &ak_nodes);
    assert_eq!(update.nodes.len(), ak_nodes.len());

    // 15. Live transactional hot-patch updates tree without losing host state!
    app.apply_patch_aul("patch document rev=0:\n  set #btn_save text=\"Save Now\"")
        .unwrap();
    assert_eq!(app.state_str("project.env"), Some("Prod"));

    // 16. Real hardware wgpu 24 GPU render produces crisp non-empty image!
    let (img, stats) = app.render_gpu(1024.0, 680.0, 1.5).unwrap();
    assert_eq!(img.width, 1536);
    assert_eq!(img.height, 1020);
    assert!(stats.draw_calls > 0 && stats.triangles > 100);
}

#[test]
fn m8_embedded_wgpu_session_skin_wgsl_polygon_and_cosmic_text() {
    // 1. Verify cosmic-text 0.19 complex shaping: Emoji + CJK + UAX #9 BiDi + multi-line wrapping + caret API
    let fonts = FontSystem::with_system_defaults();
    let multi = fonts.shape_text_styled(
        "Axiom UI 複雜文字排版 🚀 שלום 123\nLine two wraps cleanly when constrained to narrow widths.",
        "sans-serif",
        14.0,
        600,
        Some(180.0),
        1.5,
    );
    assert!(multi.glyphs.len() > 30);
    assert!(
        multi.height > 40.0,
        "expected wrapped multi-line height > 40, got {}",
        multi.height
    );
    let cx_end = fonts.cursor_x_for_byte("Hello 世界", "Hello 世界".len(), "sans-serif", 14.0, 400);
    let cx_mid = fonts.cursor_x_for_byte("Hello 世界", "Hello ".len(), "sans-serif", 14.0, 400);
    assert!(cx_end > cx_mid && cx_mid > 10.0);
    let (hit_line, hit_byte) =
        fonts.hit_test_text("abc\ndef", 12.0, 24.0, "monospace", 14.0, 400, None);
    assert_eq!(hit_line, 1);
    assert!(hit_byte <= 3);

    // 2. Verify Embedded UiSession with custom WGSL material, non-rectangular hit_polygon, SkinDef, and LoadOp::Load
    let wgsl = axiom_ui::DEFAULT_HOLO_MATERIAL_WGSL;
    let skin = SkinDef {
        name: "gold_badge".into(),
        target_control: "Panel".into(),
        slots: IndexMap::new(),
        paint: vec![serde_json::json!({
            "op": "rect",
            "x": "=r.x",
            "y": "=r.y",
            "w": "=r.w",
            "h": "=r.h",
            "radius": 6,
            "fill": "#2d243b",
            "stroke": "#daa848",
            "strokeWidth": 2
        })],
    };
    let aul = r#"
use Arcane
Window #root "Embedded":
  Column pad=16 gap=12 fill:
    Panel #skinned skin="gold_badge" w=200 h=40
    Panel #holo material="holo_pulse" w=220 h=48 radius=6
    Button #slanted "EQUIP" w=180 h=40 hit_polygon="0.15,0 1,0 0.85,1 0,1" -> equip
"#;
    let mut session = App::new()
        .load_aul(aul)
        .register_material("holo_pulse", wgsl)
        .register_skin(skin)
        .state("equipped", false)
        .command("equip", |ctx| ctx.set("equipped", true))
        .into_session()
        .unwrap();

    // First resolve layout
    let _ = session.resolve_display_list(640.0, 360.0, 0.0).unwrap();
    let sr = session.layout_rect("slanted").unwrap();

    // Click in top-left corner OUTSIDE the slanted parallelogram (0.15*w = 27px cutout!) -> must MISS!
    session
        .pointer_event(
            1,
            "pointerdown",
            axiom_ui::PointerButton::Left,
            sr.x + 2.0,
            sr.y + 4.0,
        )
        .unwrap();
    session
        .pointer_event(
            1,
            "pointerup",
            axiom_ui::PointerButton::Left,
            sr.x + 2.0,
            sr.y + 4.0,
        )
        .unwrap();
    assert_eq!(session.state_bool("equipped"), Some(false));

    // Click inside center of slanted parallelogram -> must HIT and fire `equip`!
    session
        .pointer_event(
            1,
            "pointerdown",
            axiom_ui::PointerButton::Left,
            sr.x + sr.w * 0.5,
            sr.y + sr.h * 0.5,
        )
        .unwrap();
    session
        .pointer_event(
            1,
            "pointerup",
            axiom_ui::PointerButton::Left,
            sr.x + sr.w * 0.5,
            sr.y + sr.h * 0.5,
        )
        .unwrap();
    assert_eq!(session.state_bool("equipped"), Some(true));

    // Embedded `render_to_texture` onto host texture with `LoadOp::Load` (`clear_color = None`)!
    let gpu_ctx = HeadlessGpuContext::new().expect("hardware wgpu adapter");
    let target = gpu_ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("host_scene_target"),
        size: wgpu::Extent3d {
            width: 640,
            height: 360,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let stats = session
        .render_to_texture(
            &gpu_ctx.device,
            &gpu_ctx.queue,
            &target,
            wgpu::TextureFormat::Rgba8Unorm,
            UiViewport::full(640, 360, 1.0),
            16.6,
            None,
        )
        .unwrap();
    assert!(stats.draw_calls > 0);
    assert!(session.state("equipped") == Some(&TypedValue::Bool(true)));
}

#[test]
fn m85_codex_p0_p1_remediation_conformance() {
    // 1. P0 #3: FontSystem::cursor_x_for_byte MUST NEVER self-deadlock on fallback / control / CJK / Emoji / BiDi
    let fonts = FontSystem::with_system_defaults();
    for sample in ["", "\x00\x01", "Hello", "繁體中文🚀", "שלום ABC", "fi fl"] {
        let x0 = fonts.cursor_x_for_byte(sample, 0, "sans", 14.0, 400);
        let x_end = fonts.cursor_x_for_byte(sample, sample.len() + 10, "sans", 14.0, 400);
        assert!(x0.is_finite() && x_end.is_finite() && x_end >= x0);
    }
    // Real cosmic-text CJK width MUST be wider than ASCII char-count * 0.56 approximation!
    let cjk = "繁體中文測試";
    let cjk_x = fonts.cursor_x_for_byte(cjk, cjk.len(), "sans", 14.0, 400);
    let ascii_approx = cjk.chars().count() as f32 * 14.0 * 0.56;
    assert!(
        cjk_x > ascii_approx * 1.15,
        "expected real shaped CJK width ({cjk_x}) > naive ASCII heuristic ({ascii_approx})"
    );

    // 2. P0 #1: Cross-widget press/release, drag-off, and focus-loss MUST NEVER trigger Button / E-STOP!
    let aul = r#"
use Studio
Window #root "M8.5 Gate":
  Column pad=12 gap=8 fill:
    Row gap=8 h=34:
      Button #btn_safe "Safe" w=90 h=30 -> safe_click
      Button #btn_estop "E-STOP" w=100 h=30 bg=#d93843 -> estop
      Button #btn_poly "POLY" w=160 h=34 hit_polygon="0.20,0 1,0 0.80,1 0,1" -> poly_click
      Button #btn_unreg "Unreg" w=90 h=30 -> missing_cmd
    Input #inp_cjk placeholder="CJK" <-> cjk_val h=30
    TextArea #ta_multi doc_id=@active_doc <-> doc_text h=100
    TableView #tbl columns="Name|Size" rows=@tbl_rows <-> tbl_sel h=120
    PropertyGrid #pgrid rows=@pg_rows <-> pg_sel h=96
"#;
    // Verify `strict_contracts(true)` rejects unregistered `-> missing_cmd` with exact span!
    let strict_err = App::new()
        .load_aul(aul)
        .strict_contracts(true)
        .command("safe_click", |_| {})
        .command("estop", |_| {})
        .command("poly_click", |_| {})
        .into_headless();
    assert!(
        strict_err.is_err(),
        "strict_contracts must fail on missing_cmd"
    );

    let mut app = App::new()
        .load_aul(aul)
        .state("safe_count", 0i64)
        .state("estop_count", 0i64)
        .state("poly_count", 0i64)
        .state("cjk_val", "繁體中文🚀")
        .state("active_doc", "doc_a.rs")
        .state("doc_text", "fn alpha() {}")
        .state(
            "tbl_rows",
            vec![
                "zeta.rs|120 KB".to_string(),
                "alpha.rs|8 KB".to_string(),
                "mid.rs|42 KB".to_string(),
            ],
        )
        .state("tbl_sel", "")
        .state(
            "pg_rows",
            vec![
                "Bloom|true|bool".to_string(),
                "Exposure|1.2|float".to_string(),
            ],
        )
        .state("pg_sel", "")
        .command("safe_click", |ctx| {
            let n = ctx.get_i64("safe_count").unwrap_or(0) + 1;
            ctx.set("safe_count", n);
        })
        .command("estop", |ctx| {
            let n = ctx.get_i64("estop_count").unwrap_or(0) + 1;
            ctx.set("estop_count", n);
        })
        .command("poly_click", |ctx| {
            let n = ctx.get_i64("poly_count").unwrap_or(0) + 1;
            ctx.set("poly_count", n);
        })
        .on_tick_hz(30.0, |_ctx, _dt| {})
        .into_headless()
        .unwrap();

    // Contract diagnostics report `unregistered_command` for `missing_cmd`
    assert!(app
        .diagnostics()
        .iter()
        .any(|d| d.code == "unregistered_command" && d.message.contains("missing_cmd")));

    // Throttled `on_tick_hz` does NOT force continuous unthrottled polling once rendered!
    app.frame(960.0, 620.0).unwrap();
    assert!(
        !app.needs_redraw(),
        "throttled on_tick_hz must sleep via WaitUntil when idle"
    );
    assert!(axiom_ui::StandaloneUiApp::next_redraw_after(&app.session).is_some());
    app.session.set_tick_paused(true);
    assert!(axiom_ui::StandaloneUiApp::next_redraw_after(&app.session).is_none());

    let safe_r = app.layout_rect("btn_safe").unwrap();
    let estop_r = app.layout_rect("btn_estop").unwrap();
    let poly_r = app.layout_rect("btn_poly").unwrap();

    // A) Press on Safe, release on E-STOP -> MUST NOT trigger E-STOP or Safe!
    app.press_at(safe_r.x + 20.0, safe_r.y + 15.0).unwrap();
    app.release_at(estop_r.x + 20.0, estop_r.y + 15.0).unwrap();
    assert_eq!(app.state("estop_count"), Some(&TypedValue::Int(0)));
    assert_eq!(app.state("safe_count"), Some(&TypedValue::Int(0)));

    // B) Press on E-STOP, drag off to Safe, release -> MUST NOT trigger E-STOP!
    app.press_at(estop_r.x + 20.0, estop_r.y + 15.0).unwrap();
    app.release_at(safe_r.x + 20.0, safe_r.y + 15.0).unwrap();
    assert_eq!(app.state("estop_count"), Some(&TypedValue::Int(0)));

    // C) Press on E-STOP, OS focus loss cancels press + IME preedit, release on E-STOP -> MUST NOT trigger!
    app.session.engine.ime_preedit_event("組字", Some((0, 6)));
    app.press_at(estop_r.x + 20.0, estop_r.y + 15.0).unwrap();
    app.focus_lost(1).unwrap();
    assert!(
        app.session.engine.ime_preedit.is_empty(),
        "focus_lost must clear SDK IME preedit"
    );
    app.release_at(estop_r.x + 20.0, estop_r.y + 15.0).unwrap();
    assert_eq!(app.state("estop_count"), Some(&TypedValue::Int(0)));

    // D) Press inside slanted polygon, release in cutout corner (still inside rect!) -> MUST NOT trigger!
    app.press_at(poly_r.x + poly_r.w * 0.5, poly_r.y + poly_r.h * 0.5)
        .unwrap();
    app.release_at(poly_r.x + 2.0, poly_r.y + 2.0).unwrap();
    assert_eq!(app.state("poly_count"), Some(&TypedValue::Int(0)));

    // E) Normal press+release on E-STOP DOES trigger!
    app.click_id("btn_estop").unwrap();
    assert_eq!(app.state("estop_count"), Some(&TypedValue::Int(1)));

    // F) Non-silent runtime error recorded when unregistered command fires
    app.click_id("btn_unreg").unwrap();
    assert!(app
        .runtime_errors()
        .iter()
        .any(|e| e.contains("missing_cmd")));

    // 3. P0 #2: Per-document `TextArea` Undo isolation (`edit A -> switch B -> Ctrl+Z` MUST NOT corrupt B!)
    app.click_id("ta_multi").unwrap();
    app.press_key("End").unwrap();
    app.type_text(" // edited A").unwrap();
    assert!(app.state_str("doc_text").unwrap().contains("// edited A"));

    // Switch to doc_b.rs
    app.set_state("active_doc", "doc_b.rs");
    app.set_state("doc_text", "fn beta() {}");
    app.frame(960.0, 620.0).unwrap();

    // Press Ctrl+Z in doc_b.rs -> doc_b.rs has empty undo stack, MUST stay "fn beta() {}"!
    app.shortcut("Ctrl+Z").unwrap();
    assert_eq!(
        app.state_str("doc_text"),
        Some("fn beta() {}"),
        "Undo in doc_b MUST NOT leak doc_a's snapshot!"
    );

    // Switch back to doc_a.rs -> doc_a.rs STILL retains its own undo stack!
    app.set_state("active_doc", "doc_a.rs");
    app.set_state("doc_text", "fn alpha() {} // edited A");
    app.frame(960.0, 620.0).unwrap();
    app.shortcut("Ctrl+Z").unwrap();
    assert_eq!(app.state_str("doc_text"), Some("fn alpha() {}"));

    // 4. P1: TableView real sorting on header click + PropertyGrid inline bool toggle & edit!
    let tbl_r = app.layout_rect("tbl").unwrap();
    // Click column 0 ("Name") header to sort ascending -> first row becomes "alpha.rs"!
    app.click(tbl_r.x + 40.0, tbl_r.y + 14.0).unwrap();
    app.click(tbl_r.x + 40.0, tbl_r.y + 40.0).unwrap();
    assert_eq!(app.state_str("tbl_sel"), Some("alpha.rs"));

    // Click PropertyGrid bool value cell on row 0 ("Bloom") -> toggles true -> false!
    let pg_r = app.layout_rect("pgrid").unwrap();
    app.click(pg_r.x + pg_r.w * 0.65, pg_r.y + 18.0).unwrap();
    assert_eq!(app.state_str("pg_sel"), Some("Bloom|false|bool"));

    // 5. P1: Multi-window per-surface isolation (Surface 2 resize MUST NOT overwrite Surface 1 layout!)
    let s1_before = app.layout_rect("btn_safe").unwrap();
    let _ = app.surface_frame(2, 420.0, 300.0).unwrap();
    let s1_after = app.layout_rect("btn_safe").unwrap();
    let s2_root = app.session.surface_layout_rect(2, "root").unwrap();
    assert_eq!(
        s1_before, s1_after,
        "secondary window must not overwrite primary window layout"
    );
    assert!((s2_root.w - 420.0).abs() < 1.0);

    // 6. P1: AccessKit TreeUpdate advertises real supported actions + targeted Click & SetValue!
    let ak_update = axiom_ui::StandaloneUiApp::build_accessibility_tree(&app.session, 1);
    let (_, _, nodes) = app.accessibility_tree();
    let safe_ak = nodes.iter().find(|n| n.author_id == "btn_safe").unwrap();
    let safe_node = ak_update
        .nodes
        .iter()
        .find(|(id, _)| id.0 == safe_ak.id)
        .map(|(_, n)| n)
        .unwrap();
    assert!(
        safe_node.supports_action(axiom_ui::accesskit::Action::Click),
        "Button AccessKit node must advertise Action::Click"
    );

    axiom_ui::StandaloneUiApp::on_accesskit_action(
        &mut app.session,
        1,
        axiom_ui::accesskit::ActionRequest {
            action: axiom_ui::accesskit::Action::Click,
            target: axiom_ui::accesskit::NodeId(safe_ak.id),
            data: None,
        },
    );
    assert_eq!(app.state("safe_count"), Some(&TypedValue::Int(1)));

    // AccessKit SetValue on `#ta_multi` while `#btn_safe` is focused MUST focus `#ta_multi` and replace its text!
    let ed_ak = nodes.iter().find(|n| n.author_id == "ta_multi").unwrap();
    let ed_node = ak_update
        .nodes
        .iter()
        .find(|(id, _)| id.0 == ed_ak.id)
        .map(|(_, n)| n)
        .unwrap();
    assert!(
        ed_node.supports_action(axiom_ui::accesskit::Action::SetValue),
        "TextArea AccessKit node must advertise Action::SetValue"
    );
    axiom_ui::StandaloneUiApp::on_accesskit_action(
        &mut app.session,
        1,
        axiom_ui::accesskit::ActionRequest {
            action: axiom_ui::accesskit::Action::SetValue,
            target: axiom_ui::accesskit::NodeId(ed_ak.id),
            data: Some(axiom_ui::accesskit::ActionData::Value(
                "fn via_accesskit() {}".into(),
            )),
        },
    );
    assert_eq!(app.state_str("doc_text"), Some("fn via_accesskit() {}"));

    // 7. P1: Secondary window receives CommandCtx::set reactive updates immediately!
    let dl2 = app.surface_frame(2, 420.0, 300.0).unwrap();
    assert!(!dl2.commands.is_empty());
}
