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
