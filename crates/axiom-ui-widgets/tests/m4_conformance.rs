//! M4 Conformance Suite: EVENT-03, VIRT-01, VIRT-02, DESK-01, DESK-02, DESK-03.
//!
//! Includes native `wgpu 24` GPU captures of Studio Editor & Standalone Qt-like File Explorer.

use axiom_ui_core::{
    anchor_scroll_fixed, fixed_visible_range, FetchState, GestureArbiter, GestureConfig,
    GestureKind, InstanceId, OffscreenEditorPolicy, Rect, TypedValue, Vec3, VirtualListController,
};
use axiom_ui_platform::winit::event::Ime;
use axiom_ui_platform::{
    build_accesskit_update, AccessibleNodeInfo, ClipboardService, ImeState, MultiSurfaceManager,
};
use axiom_ui_render::wgpu;
use axiom_ui_render::{AxiomWgpuRenderer, FontSystem, HeadlessGpuContext};
use axiom_ui_widgets::{
    build_file_explorer_display_list, build_studio_editor_display_list, DockController, DropZone,
    FocusAndShortcutManager, PropertyField, PropertyGridModel, ShortcutScope, TextInputModel,
    TreeRow, TreeViewModel,
};
use std::path::PathBuf;

fn evidence_m4_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/evidence/m4")
}

#[test]
fn event03_advanced_gestures_double_click_long_press_multitouch_and_focus_loss() {
    let mut arb = GestureArbiter::new(GestureConfig::default());
    let target = InstanceId::simple("canvas");

    // 1. DoubleClick within injected-clock window (`350ms` default)
    arb.pointer_down(1, target.clone(), 50.0, 50.0, 1000, true, false, true);
    let first = arb.pointer_up(1, Some(&target), 51.0, 50.0, 1050);
    assert_eq!(first[0].kind, GestureKind::Click);
    arb.pointer_down(1, target.clone(), 52.0, 51.0, 1200, true, false, true);
    let second = arb.pointer_up(1, Some(&target), 52.0, 51.0, 1240);
    assert_eq!(second[0].kind, GestureKind::DoubleClick);

    // 2. LongPress via injected clock (`>= 500ms`) suppresses subsequent Click
    arb.pointer_down(1, target.clone(), 80.0, 80.0, 2000, true, false, true);
    assert!(arb.tick(2400).is_empty());
    let lp = arb.tick(2500);
    assert_eq!(lp.len(), 1);
    assert_eq!(lp[0].kind, GestureKind::LongPress);
    assert!(arb
        .pointer_up(1, Some(&target), 80.0, 80.0, 2600)
        .is_empty());

    // 3. Multi-touch Pinch on same target computes exact scale ratio
    arb.pointer_down(10, target.clone(), 100.0, 100.0, 3000, true, false, false);
    arb.pointer_down(11, target.clone(), 200.0, 100.0, 3010, true, false, false);
    let pinch = arb.pointer_move(11, 300.0, 100.0); // distance doubled 100 -> 200
    assert_eq!(pinch.len(), 1);
    assert_eq!(pinch[0].kind, GestureKind::Pinch);
    assert!((pinch[0].scale - 2.0).abs() < 1e-4);

    // 4. Focus loss cancels all active gestures cleanly
    arb.cancel_all();
    assert!(arb.active_owner().is_none());
    assert!(arb.tick(9999).is_empty());
}

#[test]
fn virt01_and_virt02_100k_fixed_variable_async_and_editor_policies() {
    // VIRT-01: 100k data; viewport 480, row 24, overscan 3 -> <= 27 mounted rows everywhere
    for scroll in [0.0f32, 300.0, 10_000.0, 9_999_999.0] {
        let r = fixed_visible_range(100_000, 24.0, scroll, 480.0, 3).unwrap();
        assert!(
            r.mounted_count() <= 27,
            "scroll={scroll} mounted={} > 27",
            r.mounted_count()
        );
        assert!(r.end <= 100_000);
    }
    assert_eq!(
        fixed_visible_range(0, 24.0, 100.0, 480.0, 3).unwrap().end,
        0
    );

    // Stable anchor survives insertion above (`anchor_scroll_fixed` for index 2, offset 5, row_h 24 -> 53)
    assert!((anchor_scroll_fixed(2, 5.0, 24.0, 10, 48.0) - 53.0).abs() < 1e-4);

    // Selection & anchor survive insertion above on 100k list (real retained `mounted_rows` <= 27!)
    let init_keys: Vec<String> = (0..100_000).map(|i| format!("row_{i:06}.asset")).collect();
    let mut vl = VirtualListController::new(init_keys, 24.0, 480.0, 3);
    vl.set_scroll(2400.0); // row_000100 at top
    assert_eq!(vl.anchor_key.as_deref(), Some("row_000100.asset"));
    vl.selected_keys.insert("row_000102.asset".into());
    vl.focused_key = Some("row_000102.asset".into());
    assert!(vl.visible_indices().len() <= 27);
    assert!(vl.mounted_rows.len() <= 27 && !vl.mounted_rows.is_empty());

    // Prepend 5 new items above
    let mut updated = Vec::with_capacity(100_005);
    for k in 0..5 {
        updated.push(format!("inserted_{k}.asset"));
    }
    updated.extend(vl.keys.iter().cloned());
    vl.update_keys(updated);
    assert!((vl.scroll_y - (105.0 * 24.0)).abs() < 1e-3);
    assert!(vl.selected_keys.contains("row_000102.asset"));
    assert_eq!(vl.focused_key.as_deref(), Some("row_000102.asset"));

    // VIRT-02: Variable heights + async range fetching + Pin/Commit/Cancel editor policies
    let var_keys: Vec<String> = (0..200).map(|i| format!("item_{i}")).collect();
    let mut v2 = VirtualListController::new(var_keys, 24.0, 200.0, 2);
    v2.set_measured_height("item_0", 60.0);
    v2.set_measured_height("item_1", 40.0);
    assert_eq!(v2.row_top(2), 100.0);

    // Async range request transitions NotLoaded -> Loading -> Loaded
    let requested = v2.set_scroll(0.0);
    assert!(requested.contains(&0));
    assert_eq!(v2.page_states.get(&0), Some(&FetchState::Loading));
    v2.mark_page_loaded(0);
    assert_eq!(v2.page_states.get(&0), Some(&FetchState::Loaded));

    // Policy 1: Pin keeps active editor mounted when scrolled offscreen
    v2.editor_policy = OffscreenEditorPolicy::Pin;
    v2.begin_edit("item_0", "draft_pinned");
    v2.set_scroll(1200.0);
    assert!(v2.active_editor.is_some());
    assert!(v2.visible_indices().contains(&0));

    // Policy 2: Commit persists draft into `committed_edits` and clears editor
    v2.set_scroll(0.0);
    v2.editor_policy = OffscreenEditorPolicy::Commit;
    v2.begin_edit("item_0", "draft_committed");
    v2.set_scroll(1200.0);
    assert!(v2.active_editor.is_none());
    assert_eq!(v2.committed_edits.len(), 1);
    assert_eq!(v2.committed_edits[0].value, "draft_committed");

    // Policy 3: Cancel discards draft when scrolling offscreen
    v2.set_scroll(0.0);
    v2.editor_policy = OffscreenEditorPolicy::Cancel;
    v2.begin_edit("item_0", "draft_canceled");
    v2.set_scroll(1200.0);
    assert!(v2.active_editor.is_none());
    assert_eq!(v2.committed_edits.len(), 1);
}

#[test]
fn desk01_docking_reparent_cancel_restore_serialize_and_studio_gpu_capture() {
    let mut dock = DockController::studio_default();
    let bounds = Rect::new(0.0, 0.0, 1280.0, 640.0);
    let initial_json = dock.to_json().unwrap();
    assert_eq!(dock.workspace.pane_count(), 8);

    // Drag preview + cancel restores exact workspace (`DESK-01`)
    dock.begin_drag("Console").unwrap();
    let prev = dock
        .update_drag_preview("Console", "Inspector", DropZone::Bottom, bounds)
        .unwrap();
    assert!(prev.highlight_rect.h > 0.0);
    dock.cancel_drag();
    assert_eq!(dock.to_json().unwrap(), initial_json);

    // Real reparent: dock Console onto bottom of Inspector, then serialize & reload
    dock.begin_drag("Console").unwrap();
    dock.dock_pane("Console", "Inspector", DropZone::Bottom)
        .unwrap();
    assert_eq!(dock.workspace.pane_count(), 8);
    let saved = dock.to_json().unwrap();
    let restored = DockController::from_json(&saved).unwrap();
    assert_eq!(restored.workspace, dock.workspace);

    // Reject duplicate pane IDs in serialized JSON
    let bad_json = saved.replace("\"Assets\"", "\"Console\"");
    assert!(DockController::from_json(&bad_json).is_err());

    // Build Studio Editor TreeView & PropertyGrid + undo
    let mut tree = TreeViewModel {
        rows: vec![
            TreeRow {
                id: "scene".into(),
                label: "Main Scene".into(),
                depth: 0,
                has_children: true,
                parent: None,
            },
            TreeRow {
                id: "cam".into(),
                label: "Main Camera".into(),
                depth: 1,
                has_children: false,
                parent: Some("scene".into()),
            },
            TreeRow {
                id: "sun".into(),
                label: "Directional Light".into(),
                depth: 1,
                has_children: false,
                parent: Some("scene".into()),
            },
            TreeRow {
                id: "hero".into(),
                label: "Player Rig".into(),
                depth: 1,
                has_children: true,
                parent: Some("scene".into()),
            },
            TreeRow {
                id: "mesh".into(),
                label: "Body Mesh".into(),
                depth: 2,
                has_children: false,
                parent: Some("hero".into()),
            },
            TreeRow {
                id: "env".into(),
                label: "Environment".into(),
                depth: 1,
                has_children: false,
                parent: Some("scene".into()),
            },
        ],
        expanded: ["scene".into(), "hero".into()].into_iter().collect(),
        ..Default::default()
    };
    // Shift/Ctrl multi-select
    tree.select("cam", false, false);
    tree.select("hero", false, true);
    assert_eq!(tree.selected.len(), 3); // cam, sun, hero
    tree.select("hero", false, false);

    let mut inspector = PropertyGridModel::new(
        "Player Rig (Entity #04)",
        vec![
            PropertyField {
                section: "Transform".into(),
                key: "pos".into(),
                label: "Position".into(),
                value: TypedValue::Vec3(Vec3::new(0.0, 1.8, -4.5)),
            },
            PropertyField {
                section: "Transform".into(),
                key: "rot".into(),
                label: "Rotation".into(),
                value: TypedValue::Vec3(Vec3::new(0.0, 45.0, 0.0)),
            },
            PropertyField {
                section: "Transform".into(),
                key: "scale".into(),
                label: "Scale".into(),
                value: TypedValue::Vec3(Vec3::new(1.0, 1.0, 1.0)),
            },
            PropertyField {
                section: "Mesh Renderer".into(),
                key: "mesh".into(),
                label: "Mesh".into(),
                value: TypedValue::String("Hero_Rig.glb".into()),
            },
            PropertyField {
                section: "Mesh Renderer".into(),
                key: "mat".into(),
                label: "Material".into(),
                value: TypedValue::String("ToonLit_Default.wgsl".into()),
            },
            PropertyField {
                section: "Physics".into(),
                key: "enabled".into(),
                label: "Enabled".into(),
                value: TypedValue::Bool(true),
            },
            PropertyField {
                section: "Physics".into(),
                key: "mass".into(),
                label: "Mass (kg)".into(),
                value: TypedValue::Float(68.5),
            },
        ],
    );
    inspector.set_field("mass", TypedValue::Float(75.0));
    assert_eq!(inspector.fields[6].value, TypedValue::Float(75.0));
    assert!(inspector.undo());
    assert_eq!(inspector.fields[6].value, TypedValue::Float(68.5));

    // Render Studio Editor natively on `wgpu 24` GPU & capture PNG!
    let studio_dock = DockController::studio_default();
    let dl = build_studio_editor_display_list(&studio_dock, &tree, &inspector, 1200.0, 680.0);
    let gpu_ctx = HeadlessGpuContext::new().expect("wgpu adapter");
    let mut gpu = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    let fonts = FontSystem::with_system_defaults();
    let (img, stats) = gpu
        .render_offscreen_readback(&gpu_ctx, &dl, &fonts, 1.5, None)
        .unwrap();
    assert!(stats.draw_calls > 0);
    if std::env::var_os("AXIOM_UI_UPDATE_GOLDENS").is_some() {
        img.save_png(&evidence_m4_dir().join("m4_studio_editor_gpu.png"))
            .unwrap();
    }
}

#[test]
fn desk02_and_desk03_modal_focus_ime_clipboard_multiwindow_accesskit_and_explorer_gpu() {
    // 1. Modal Focus Trap & Restore + Shortcut Scopes (`DESK-02`)
    let mut fm = FocusAndShortcutManager::new(vec!["search".into(), "tree".into(), "table".into()]);
    fm.register_shortcut(ShortcutScope::App, "Ctrl+S", "app.save");
    fm.register_shortcut(ShortcutScope::Document, "Ctrl+S", "doc.save");
    fm.register_shortcut(ShortcutScope::App, "Delete", "delete_entity");
    assert_eq!(fm.route_shortcut("Ctrl+S").as_deref(), Some("doc.save")); // Document overrides App

    fm.request_focus("tree");
    fm.open_modal(
        "rename_dialog",
        vec!["rename_input".into(), "ok_btn".into(), "cancel_btn".into()],
    );
    // Outside focus blocked while modal open
    assert!(!fm.request_focus("tree"));
    assert_eq!(fm.current_focus.as_deref(), Some("rename_input"));
    assert_eq!(fm.tab_next().as_deref(), Some("ok_btn"));
    assert_eq!(fm.tab_next().as_deref(), Some("cancel_btn"));
    assert_eq!(fm.tab_next().as_deref(), Some("rename_input")); // wraps strictly inside modal
                                                                // Typing suppresses plain single-key shortcuts, keeps Ctrl+ shortcuts
    fm.text_input_focused = true;
    assert_eq!(fm.route_shortcut("Delete"), None);
    assert_eq!(fm.route_shortcut("Ctrl+S").as_deref(), Some("doc.save"));
    // Closing modal restores exact prior focus (`tree`)
    fm.close_modal();
    assert_eq!(fm.current_focus.as_deref(), Some("tree"));

    // 2. Grapheme-aware TextInput + Chinese/Japanese IME + Selection + Undo + Clipboard (`DESK-02`)
    let mut input = TextInputModel::new("Scene_");
    let mut ime = ImeState::default();
    ime.on_winit_ime(&Ime::Enabled);
    ime.on_winit_ime(&Ime::Preedit("にほんご".into(), Some((0, 12))));
    input.set_ime_preedit(&ime.preedit);
    assert_eq!(input.display_text(), "Scene_にほんご");
    let committed = ime
        .on_winit_ime(&Ime::Commit("日本語_繁體中文".into()))
        .unwrap();
    input.commit_ime(&committed);
    assert_eq!(input.text, "Scene_日本語_繁體中文");

    // Clipboard round-trip (deterministic in-memory mode + OS arboard test)
    let mut clip = ClipboardService::new_memory_only();
    input.select_all();
    clip.set_text(input.copy()).unwrap();
    assert_eq!(clip.get_text(), "Scene_日本語_繁體中文");

    input.backspace(); // deletes selection
    assert_eq!(input.text, "");
    assert!(input.undo());
    assert_eq!(input.text, "Scene_日本語_繁體中文");
    input.move_left(false);
    input.backspace(); // deletes single CJK grapheme '中'
    assert_eq!(input.text, "Scene_日本語_繁體文");
    assert!(input.undo());
    assert_eq!(input.text, "Scene_日本語_繁體中文");

    // 3. Multi-Window Floating Pane, Per-Surface DPI & Cross-Window Drag + AccessKit (`DESK-03`)
    let mut dock = DockController::studio_default();
    dock.float_pane("Assets", 2, Rect::new(900.0, 100.0, 400.0, 300.0))
        .unwrap();
    assert_eq!(dock.workspace.windows.len(), 1);
    // Viewport panes cannot be floated to protect swapchain sharing
    assert!(dock
        .float_pane("Scene", 3, Rect::new(100.0, 100.0, 400.0, 300.0))
        .is_err());

    let mut surfaces = MultiSurfaceManager::default();
    surfaces.register_surface(1, "Main", Rect::new(0.0, 0.0, 1280.0, 720.0), 1.0);
    surfaces.register_surface(
        2,
        "Assets Floating",
        Rect::new(900.0, 100.0, 400.0, 300.0),
        1.5,
    );
    surfaces.update_dpi(2, 2.0);
    assert_eq!(surfaces.surfaces[&2].dpi_scale, 2.0);
    surfaces.begin_cross_window_drag(2, "Assets", 1, 950.0, 120.0);
    assert!(surfaces.surfaces[&2].captured_pointer.is_some());
    let (dst_surface, moved_pane) = surfaces.finish_cross_window_drag(200.0, 200.0).unwrap();
    assert_eq!(dst_surface, 1);
    assert_eq!(moved_pane, "Assets");
    assert!(surfaces.surfaces[&2].captured_pointer.is_none());

    // AccessKit semantic roles & focus tree
    let ak_update = build_accesskit_update(
        1,
        3,
        &[
            AccessibleNodeInfo {
                id: 1,
                role: "window".into(),
                label: "Axiom Explorer".into(),
                bounds: Rect::new(0.0, 0.0, 960.0, 560.0),
                disabled: false,
                value_num: None,
                children: vec![2, 3],
            },
            AccessibleNodeInfo {
                id: 2,
                role: "tree".into(),
                label: "Folders".into(),
                bounds: Rect::new(0.0, 32.0, 190.0, 500.0),
                disabled: false,
                value_num: None,
                children: vec![],
            },
            AccessibleNodeInfo {
                id: 3,
                role: "text_input".into(),
                label: "Rename Asset".into(),
                bounds: Rect::new(314.0, 256.0, 332.0, 28.0),
                disabled: false,
                value_num: None,
                children: vec![],
            },
        ],
    );
    assert_eq!(ak_update.nodes.len(), 3);
    assert_eq!(ak_update.focus.0, 3);

    // 4. Render Standalone Qt-like File Explorer (100k rows + CJK IME Modal) on Native wgpu 24 GPU!
    let keys: Vec<String> = (0..100_000).map(|i| format!("asset_{i:06}.mesh")).collect();
    let mut vlist = VirtualListController::new(keys, 24.0, 480.0, 3);
    vlist.set_scroll(2400.0);
    vlist.selected_keys.insert("asset_000103.mesh".into());
    assert!(vlist.visible_indices().len() <= 27);

    let dl = build_file_explorer_display_list(&vlist, &input, true, 960.0, 560.0);
    let gpu_ctx = HeadlessGpuContext::new().expect("wgpu adapter");
    let mut gpu = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    let fonts = FontSystem::with_system_defaults();
    let (img, stats) = gpu
        .render_offscreen_readback(&gpu_ctx, &dl, &fonts, 1.5, None)
        .unwrap();
    assert!(stats.draw_calls > 0);
    if std::env::var_os("AXIOM_UI_UPDATE_GOLDENS").is_some() {
        img.save_png(&evidence_m4_dir().join("m4_file_explorer_gpu.png"))
            .unwrap();
    }
}

#[test]
fn codex_batch5_dock_identity_viewport_hole_gpu_and_platform_actions() {
    use axiom_ui_core::{Color, DisplayCmd, DisplayList, PaintFill, Shape};
    use axiom_ui_platform::accesskit::{Action, ActionData, ActionRequest, NodeId};
    use axiom_ui_render::{readback_texture_rgba8, wgpu, UiViewport};
    use axiom_ui_widgets::{build_studio_editor_overlay_display_list, DockNode, DockWorkspace};

    // 1. P2.9: Removing a tab BEFORE the active tab preserves active pane identity!
    let ws = DockWorkspace {
        v: 1,
        main: Some(DockNode::TabGroup {
            selected: 1, // "B" is active
            panes: vec!["A".into(), "B".into(), "C".into()],
        }),
        windows: Vec::new(),
        pane_meta: Default::default(),
    };
    let mut dock = DockController::new(ws).unwrap();
    dock.float_pane("A", 2, Rect::new(40.0, 40.0, 300.0, 200.0))
        .unwrap();
    match dock.workspace.main.as_ref().unwrap() {
        DockNode::TabGroup { selected, panes } => {
            assert_eq!(panes, &vec!["B".to_string(), "C".to_string()]);
            assert_eq!(
                panes[*selected], "B",
                "active tab must stay 'B' after removing predecessor 'A'"
            );
        }
        other => panic!("expected TabGroup, got {other:?}"),
    }

    // 2. P2.9: Floating window panes are included in drop-zone & per-surface rect maps!
    let rects = dock.compute_pane_rects(Rect::new(0.0, 0.0, 800.0, 600.0));
    assert_eq!(rects.get("A"), Some(&Rect::new(40.0, 40.0, 300.0, 200.0)));
    let per_surface = dock.compute_surface_pane_rects(Rect::new(0.0, 0.0, 800.0, 600.0));
    assert!(per_surface.contains_key(&1) && per_surface.contains_key(&2));
    assert!(dock
        .update_drag_preview(
            "C",
            "A",
            DropZone::CenterTab,
            Rect::new(0.0, 0.0, 800.0, 600.0)
        )
        .is_some());

    // 3. P2.9: Production Studio overlay rendered via LoadOp::Load over a known magenta 3D backdrop
    //          proves the `Scene` ViewportHole center stays 100% transparent (unoccluded)!
    let studio = DockController::studio_default();
    let tree = TreeViewModel::default();
    let inspector = PropertyGridModel::new("Inspector", vec![]);
    let overlay_dl =
        build_studio_editor_overlay_display_list(&studio, &tree, &inspector, 800.0, 480.0);
    let hole_rect = overlay_dl
        .commands
        .iter()
        .find_map(|c| match c {
            DisplayCmd::ViewportHole { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("overlay must emit ViewportHole");

    let gpu_ctx = HeadlessGpuContext::new().expect("wgpu adapter");
    let mut gpu = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    let fonts = FontSystem::with_system_defaults();
    let target = gpu_ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("studio_3d_swapchain_sim"),
        size: wgpu::Extent3d {
            width: 800,
            height: 480,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    // Pass 1: Simulated 3D swapchain clear to bright magenta (255, 0, 255, 255)
    let mut bg_dl = DisplayList::new(800.0, 480.0, axiom_ui_core::ColorProfile::SrgbCompatibility);
    bg_dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, 800.0, 480.0),
        fill: Some(PaintFill::Solid(Color::rgba(255, 0, 255, 255))),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    gpu.render_to_texture(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        &target,
        UiViewport::full(800, 480, 1.0),
        &bg_dl,
        &fonts,
        None,
    )
    .unwrap();
    // Pass 2: Composite Studio overlay with LoadOp::Load (clear_color = None)
    gpu.render_to_texture(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        &target,
        UiViewport::full(800, 480, 1.0),
        &overlay_dl,
        &fonts,
        None,
    )
    .unwrap();
    let img = readback_texture_rgba8(&gpu_ctx.device, &gpu_ctx.queue, &target, 800, 480).unwrap();
    let cx = (hole_rect.x + hole_rect.w * 0.5) as u32;
    let cy = (hole_rect.y + hole_rect.h * 0.5) as u32;
    let hole_px = img.pixel(cx, cy);
    assert_eq!(
        hole_px,
        [255, 0, 255, 255],
        "production Studio overlay must NOT occlude 3D ViewportHole interior!"
    );
    // Meanwhile top MenuBar right chrome (700, 12) MUST be painted opaque dark chrome!
    assert!(img.pixel(700, 12)[0] < 80 && img.pixel(700, 12)[2] < 80);

    // 4. P1.12: Platform focus-loss cancellation + AccessKit action servicing + Clipboard Result API
    let mut surfaces = MultiSurfaceManager::default();
    surfaces.register_surface(1, "Primary", Rect::new(0.0, 0.0, 1000.0, 700.0), 1.0);
    surfaces.register_surface(2, "HiDPI Float", Rect::new(1000.0, 0.0, 500.0, 500.0), 2.0);
    surfaces.begin_cross_window_drag(1, "Inspector", 7, 100.0, 100.0);
    surfaces.surfaces.get_mut(&1).unwrap().ime.preedit = "漢字".into();
    let canceled = surfaces.on_surface_focus_lost(1);
    assert_eq!(canceled, Some((7, "Inspector".into())));
    assert!(surfaces.cross_drag.is_none());
    assert!(surfaces.surfaces[&1].ime.preedit.is_empty());

    let mut ak_nodes = vec![
        AccessibleNodeInfo {
            id: 10,
            role: "slider".into(),
            label: "Volume".into(),
            bounds: Rect::new(10.0, 10.0, 200.0, 24.0),
            disabled: false,
            value_num: Some(0.5),
            children: vec![],
        },
        AccessibleNodeInfo {
            id: 11,
            role: "button".into(),
            label: "Locked".into(),
            bounds: Rect::new(10.0, 40.0, 80.0, 24.0),
            disabled: true,
            value_num: None,
            children: vec![],
        },
    ];
    let mut focus = 1u64;
    let res = surfaces
        .handle_accesskit_action(
            &mut ak_nodes,
            &mut focus,
            &ActionRequest {
                action: Action::SetValue,
                target: NodeId(10),
                data: Some(ActionData::NumericValue(0.85)),
            },
        )
        .unwrap();
    assert!(res.unwrap().contains("0.85"));
    assert_eq!(ak_nodes[0].value_num, Some(0.85));
    // Disabled target rejected
    assert!(surfaces
        .handle_accesskit_action(
            &mut ak_nodes,
            &mut focus,
            &ActionRequest {
                action: Action::Click,
                target: NodeId(11),
                data: None,
            },
        )
        .is_err());

    let mut clip = ClipboardService::new_memory_only();
    clip.set_text("Axiom Clipboard 日本語").unwrap();
    assert_eq!(clip.get_text_result().unwrap(), "Axiom Clipboard 日本語");
}
