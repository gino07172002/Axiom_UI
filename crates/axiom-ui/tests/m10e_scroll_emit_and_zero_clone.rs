use axiom_ui::{App, Color, PointerButton, TypedValue, UiViewport};
use std::sync::{Arc, Mutex};

/// `G-68` (F0): Very short or narrow scrollable widgets (`ScrollView`, `TextArea`, `TableView`,
/// `TreeView`, `ListBox`, `PropertyGrid`) must NEVER panic in scrollbar thumb `.clamp(min, max)`.
#[test]
fn m10e_g68_tiny_scrollable_widgets_never_panic() {
    let long_code = (0..40)
        .map(|i| format!("let line_{i} = \"a very long line of text that overflows horizontally and vertically\";"))
        .collect::<Vec<_>>()
        .join("\n");
    let rows_val: Vec<TypedValue> = (0..30)
        .map(|i| TypedValue::String(format!("r{i}|Row {i}|Details for row {i}")))
        .collect();
    let tree_val: Vec<TypedValue> = (0..20)
        .map(|i| TypedValue::String(format!("n{i}|Node {i}|0|0")))
        .collect();
    let props_val: Vec<TypedValue> = (0..20)
        .map(|i| TypedValue::String(format!("k{i}|Prop {i}|text|Value {i}")))
        .collect();

    for (w, h) in [
        (16u32, 16u32),
        (20, 20),
        (320, 20),
        (20, 200),
        (4, 4),
        (400, 36),
    ] {
        let aul = format!(
            r#"
use Studio
Window #root "TinyScrolls":
  Column w={w} h={h} gap=2:
    ScrollView #sv_v w={w} h={h} scroll_bars=vertical:
      Column h=400 w=400:
        Text "Line 1"
        Text "Line 2"
    ScrollView #sv_b w={w} h={h} scroll_bars=both:
      Column h=400 w=400:
        Text "Overflow both axes"
    TextArea #ta w={w} h={h} wrap=false <-> doc.code
    TableView #tv w={w} h={h} columns="ID|Name|Detail" @doc.rows
    TreeView #tree w={w} h={h} @doc.tree
    ListBox #lb w={w} h={h} options="A|B|C|D|E|F|G|H|I|J"
    PropertyGrid #pg w={w} h={h} @doc.props
"#
        );
        let mut app = App::new()
            .load_aul(aul)
            .state("doc.code", long_code.clone())
            .state("doc.rows", TypedValue::List(rows_val.clone()))
            .state("doc.tree", TypedValue::List(tree_val.clone()))
            .state("doc.props", TypedValue::List(props_val.clone()))
            .into_headless()
            .expect("build headless app with tiny scrollable widgets");
        let dl = app
            .frame(w.max(1) as f32, h.max(1) as f32)
            .unwrap_or_else(|e| panic!("G-68 failed at {w}x{h}: {e}"));
        dl.validate()
            .unwrap_or_else(|e| panic!("invalid DisplayList at {w}x{h}: {e}"));
    }
}

/// `G-70` (F2): `on press: emit <cmd>` in AUL must succeed when `.command("*", ...)` or
/// `.command("<cmd>", ...)` is registered, while still rejecting unpermitted commands.
#[test]
fn m10e_g70_on_press_emit_respects_registered_commands_and_wildcard() {
    let aul = r#"
use Studio
Window #root "EmitTest":
  Column pad=12 gap=8:
    Button #btn_a "Fire A" w=120 h=32:
      on press:
        emit fire_a
    Button #btn_b "Fire B" w=120 h=32:
      on press:
        emit fire_b
"#;

    // 1. Wildcard `.command("*", ...)` auto-permits any `on press: emit <cmd>` and receives it.
    let seen_wild: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_wild_cb = Arc::clone(&seen_wild);
    let mut app_wild = App::new()
        .load_aul(aul)
        .command("*", move |ctx| {
            seen_wild_cb.lock().unwrap().push(ctx.action.name.clone());
        })
        .into_headless()
        .expect("build wildcard app");
    app_wild.frame(400.0, 200.0).expect("frame");
    let rect_a = app_wild.layout_rect("btn_a").expect("btn_a rect");
    app_wild
        .session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            rect_a.x + rect_a.w * 0.5,
            rect_a.y + rect_a.h * 0.5,
        )
        .expect("G-70: on press: emit fire_a must succeed with wildcard .command(\"*\", ...)");
    assert_eq!(seen_wild.lock().unwrap().as_slice(), &["fire_a"]);

    // 2. Exact `.command("fire_a", ...)` permits `fire_a` but still blocks unregistered `fire_b`!
    let seen_exact: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_exact_cb = Arc::clone(&seen_exact);
    let mut app_exact = App::new()
        .load_aul(aul)
        .command("fire_a", move |ctx| {
            seen_exact_cb.lock().unwrap().push(ctx.action.name.clone());
        })
        .into_headless()
        .expect("build exact app");
    app_exact.frame(400.0, 200.0).expect("frame");
    let rect_a2 = app_exact.layout_rect("btn_a").expect("btn_a rect");
    let rect_b2 = app_exact.layout_rect("btn_b").expect("btn_b rect");
    app_exact
        .session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            rect_a2.x + rect_a2.w * 0.5,
            rect_a2.y + rect_a2.h * 0.5,
        )
        .expect("G-70: on press: emit fire_a must succeed with exact .command(\"fire_a\", ...)");
    assert_eq!(seen_exact.lock().unwrap().as_slice(), &["fire_a"]);

    app_exact
        .session
        .pointer_event(
            1,
            "pointerup",
            PointerButton::Left,
            rect_a2.x + rect_a2.w * 0.5,
            rect_a2.y + rect_a2.h * 0.5,
        )
        .expect("release pointer capture from btn_a");

    let err_b = app_exact
        .session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            rect_b2.x + rect_b2.w * 0.5,
            rect_b2.y + rect_b2.h * 0.5,
        )
        .expect_err("unpermitted emit fire_b must still fail with permission_denied");
    assert!(
        err_b.to_string().contains("permission_denied"),
        "expected permission_denied, got: {err_b}"
    );

    // 3. Explicit runtime permission grant via `UiSession::allow_emit("fire_b")` unblocks it!
    app_exact.session.allow_emit("fire_b");
    let out_b = app_exact
        .session
        .pointer_event(
            1,
            "pointerdown",
            PointerButton::Left,
            rect_b2.x + rect_b2.w * 0.5,
            rect_b2.y + rect_b2.h * 0.5,
        )
        .expect("allow_emit(\"fire_b\") should authorize emit fire_b");
    assert!(
        out_b.emitted_actions.iter().any(|a| a.name == "fire_b"),
        "expected fire_b in emitted_actions"
    );
}

/// `G-69`: `resolve_display_list_ref` and `encode_to_view` borrow the cached `DisplayList`
/// in place without cloning on unchanged frames.
#[test]
fn m10e_g69_idle_frame_borrows_cached_display_list_without_cloning() {
    let aul = r#"
use Studio
Window #root "StaticHud":
  Column pad=12 gap=6:
    Text "HP 100 / 100" font=16 weight=700
    Progress value=0.75 w=220 h=14
"#;
    let mut session = App::new()
        .load_aul(aul)
        .into_session()
        .expect("build session");

    let ptr1 = {
        let dl1 = session
            .resolve_display_list_ref(640.0, 360.0, 0.0)
            .expect("first resolve");
        dl1 as *const _
    };
    let ptr2 = {
        let dl2 = session
            .resolve_display_list_ref(640.0, 360.0, 0.0)
            .expect("second idle resolve");
        dl2 as *const _
    };
    assert_eq!(
        ptr1, ptr2,
        "G-69 failed: idle resolve_display_list_ref must return the exact same cached DisplayList pointer"
    );
    assert_eq!(session.engine.counters.paint_passes, 1);
    assert_eq!(session.engine.counters.cache_hit_frames, 1);

    // Also verify `encode_to_view` hits the zero-clone cache path cleanly on a real wgpu device if available.
    if let Ok(gpu) = axiom_ui::HeadlessGpuContext::new() {
        let format = axiom_ui::wgpu::TextureFormat::Rgba8Unorm;
        let tex = gpu
            .device
            .create_texture(&axiom_ui::wgpu::TextureDescriptor {
                label: Some("m10e_g69_target"),
                size: axiom_ui::wgpu::Extent3d {
                    width: 640,
                    height: 360,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: axiom_ui::wgpu::TextureDimension::D2,
                format,
                usage: axiom_ui::wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
        let view = tex.create_view(&axiom_ui::wgpu::TextureViewDescriptor::default());
        let vp = UiViewport::full(640, 360, 1.0);
        let mut enc =
            gpu.device
                .create_command_encoder(&axiom_ui::wgpu::CommandEncoderDescriptor {
                    label: Some("m10e_g69_enc"),
                });
        session
            .encode_to_view(
                &gpu.device,
                &gpu.queue,
                &mut enc,
                &view,
                None,
                format,
                vp,
                0.0,
                Some(Color::rgba(0, 0, 0, 255)),
                None,
            )
            .expect("encode_to_view on cached DisplayList");
        gpu.queue.submit(Some(enc.finish()));
        assert_eq!(
            session.engine.counters.paint_passes, 1,
            "G-69: encode_to_view must reuse cached DisplayList without repainting"
        );
        assert_eq!(session.engine.counters.cache_hit_frames, 2);
    }
}
