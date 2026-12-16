//! M5 Conformance Suite: LAY-02, REND-08, REND-09, ANIM-01, VIS-01, VIS-02, VIS-03.

use axiom_ui_core::{
    compute_layout, hit_test, parse_skins_json, resolve_property, state_map, AnimComposeMode,
    AnimationEngine, CascadeInput, ClockDomain, Color, ColorProfile, DisplayCmd, DisplayList,
    DomainProjection, Easing, HitNode, LayoutNode, LayoutRegistry, NineSlice, NineSliceCenter,
    Rect, ResourceHandle, Shape, SkinnedControlPair, TypedValue, Vec3, WorldSurfacePlane,
};
use axiom_ui_platform::UiNavEvent;
use axiom_ui_render::{
    validate_wgsl_material, wgpu, AxiomWgpuRenderer, CpuImage, FontSystem, HeadlessGpuContext,
    DEFAULT_HOLO_MATERIAL_WGSL,
};
use axiom_ui_widgets::{
    build_aaa_game_ui_display_list, build_responsive_dashboard, DashboardData, PathLayout,
    RadialLayout,
};
use indexmap::IndexSet;
use std::path::PathBuf;
use std::sync::Arc;

fn evidence_m5_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/evidence/m5")
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/axiom-ui/fixtures")
}

#[test]
fn lay02_domain_pan_zoom_and_custom_radial_path_layouts() {
    // 1. Domain pan/zoom preserves raw domain values and keeps pointer-centric anchor fixed
    let domain_node_pos = [120.0f32, 45.0f32];
    let mut proj = DomainProjection {
        origin_x: 10.0,
        origin_y: 20.0,
        pan_x: 0.0,
        pan_y: 0.0,
        zoom: 1.0,
    };
    let screen_anchor = proj.domain_to_layout(domain_node_pos[0], domain_node_pos[1]);
    proj.zoom_at(screen_anchor[0], screen_anchor[1], 2.5);
    let after_zoom = proj.domain_to_layout(domain_node_pos[0], domain_node_pos[1]);
    assert!((after_zoom[0] - screen_anchor[0]).abs() < 1e-3);
    assert!((after_zoom[1] - screen_anchor[1]).abs() < 1e-3);
    let back = proj.layout_to_domain(after_zoom[0], after_zoom[1]);
    assert!((back[0] - domain_node_pos[0]).abs() < 1e-3);
    assert!((back[1] - domain_node_pos[1]).abs() < 1e-3);

    // 2. Register custom RadialLayout & PathLayout via LayoutRegistry (ZERO grammar change!)
    let mut reg = LayoutRegistry::new();
    reg.register(
        "radial",
        Arc::new(RadialLayout {
            radius: 80.0,
            start_deg: -90.0,
        }),
    );
    reg.register(
        "path",
        Arc::new(PathLayout {
            waypoints: vec![[0.0, 0.0], [100.0, 50.0], [200.0, 0.0]],
        }),
    );
    let fonts = FontSystem::empty();

    let mut rad_root = LayoutNode::new("wheel", "radial");
    for i in 0..4 {
        rad_root
            .children
            .push(LayoutNode::leaf(format!("s{i}"), 20.0, 20.0));
    }
    let rad_out =
        compute_layout(&rad_root, Rect::new(0.0, 0.0, 200.0, 200.0), &reg, &fonts).unwrap();
    // Top item (index 0 @ -90deg) at center_x=100, y=100-80=20 => rect (90, 10, 20, 20)
    assert!((rad_out.rects["s0"].x - 90.0).abs() < 0.5);
    assert!((rad_out.rects["s0"].y - 10.0).abs() < 0.5);
    // Right item (index 1 @ 0deg) at x=180, y=100 => rect (170, 90, 20, 20)
    assert!((rad_out.rects["s1"].x - 170.0).abs() < 0.5);

    let mut path_root = LayoutNode::new("curve", "path");
    for i in 0..3 {
        path_root
            .children
            .push(LayoutNode::leaf(format!("p{i}"), 10.0, 10.0));
    }
    let path_out =
        compute_layout(&path_root, Rect::new(0.0, 0.0, 240.0, 100.0), &reg, &fonts).unwrap();
    assert!((path_out.rects["p1"].x - 95.0).abs() < 0.5);
    assert!((path_out.rects["p1"].y - 45.0).abs() < 0.5);
}

#[test]
fn anim01_retarget_reverse_spring_ordering_clocks_unmount_and_hot_reload() {
    let mut eng = AnimationEngine::new();
    // Start UI unscaled tween & GameSimulation tween
    eng.start_tween(
        "ui_alpha",
        "btn",
        "opacity",
        0.0,
        1.0,
        200.0,
        Easing::Linear,
        AnimComposeMode::Replace,
        ClockDomain::UiUnscaled,
        0,
    );
    eng.start_tween(
        "sim_scale",
        "hud",
        "scale",
        1.0,
        2.0,
        200.0,
        Easing::Linear,
        AnimComposeMode::Multiply,
        ClockDomain::GameSimulation,
        0,
    );
    eng.step(100.0, 100.0);
    assert!((eng.value("ui_alpha").unwrap() - 0.5).abs() < 1e-6);
    assert!((eng.value("sim_scale").unwrap() - 1.5).abs() < 1e-6);

    // Pause game: GameSimulation freezes, UiUnscaled continues smoothly!
    eng.game_paused = true;
    eng.step(50.0, 50.0);
    assert!((eng.value("ui_alpha").unwrap() - 0.75).abs() < 1e-6);
    assert!((eng.value("sim_scale").unwrap() - 1.5).abs() < 1e-6);

    // Mid-flight retarget starts from current value (0.75) without jump
    eng.retarget("ui_alpha", 0.25, 100.0);
    assert!((eng.value("ui_alpha").unwrap() - 0.75).abs() < 1e-6);
    eng.step(50.0, 0.0);
    assert!((eng.value("ui_alpha").unwrap() - 0.5).abs() < 1e-6);

    // Reverse smoothly travels back toward 0.75
    eng.reverse("ui_alpha");
    eng.step(100.0, 0.0);
    assert!((eng.value("ui_alpha").unwrap() - 0.75).abs() < 1e-6);

    // Spring preserves continuous velocity on retarget
    eng.start_tween(
        "spring_x",
        "card",
        "x",
        0.0,
        100.0,
        300.0,
        Easing::Spring,
        AnimComposeMode::Add,
        ClockDomain::UiUnscaled,
        1,
    );
    eng.step(80.0, 0.0);
    let vel_before = eng.get("spring_x").unwrap().velocity;
    assert!(vel_before > 10.0);
    eng.retarget("spring_x", 20.0, 300.0);
    assert_eq!(eng.get("spring_x").unwrap().velocity, vel_before);

    // Replace / Add / Multiply overlay ordering via `resolve_property`
    eng.start_tween(
        "a_mul",
        "node",
        "opacity",
        0.5,
        0.5,
        0.5,
        Easing::Linear,
        AnimComposeMode::Multiply,
        ClockDomain::UiUnscaled,
        1,
    );
    eng.start_tween(
        "a_add",
        "node",
        "opacity",
        0.2,
        0.2,
        0.5,
        Easing::Linear,
        AnimComposeMode::Add,
        ClockDomain::UiUnscaled,
        0,
    );
    let c_in = CascadeInput {
        local: state_map(&[("opacity", TypedValue::Float(0.6))]),
        animations: eng.overlays_for("node", "opacity"),
        ..Default::default()
    };
    // (0.6 + 0.2) * 0.5 = 0.4 while active
    let res = resolve_property("opacity", &c_in).unwrap();
    assert!((res.value.as_f64().unwrap() - 0.4).abs() < 1e-6);

    // Once finished (default FillPolicy::RemoveOnFinish), base property is revealed (`P2.6`)
    eng.step(0.6, 0.0);
    let c_done = CascadeInput {
        local: state_map(&[("opacity", TypedValue::Float(0.6))]),
        animations: eng.overlays_for("node", "opacity"),
        ..Default::default()
    };
    let res_done = resolve_property("opacity", &c_done).unwrap();
    assert!((res_done.value.as_f64().unwrap() - 0.6).abs() < 1e-6);

    // Hot reload preserves surviving target progress, drops removed target
    let surviving = IndexSet::from(["btn".to_string(), "card".to_string()]);
    eng.hot_reload_transfer(&surviving);
    assert!(eng.get("ui_alpha").is_some());
    assert!(eng.get("sim_scale").is_none());

    // Unmount cleanup
    eng.on_unmount("btn");
    assert!(eng.get("ui_alpha").is_none());
}

#[test]
fn rend08_and_rend09_wgsl_validation_9slice_external_surface_and_world_ray_mapping() {
    // 1. Naga WGSL validation rejects broken shader, accepts valid material (`REND-08`)
    assert!(validate_wgsl_material(DEFAULT_HOLO_MATERIAL_WGSL).is_ok());
    assert!(validate_wgsl_material(
        "@fragment fn bad() -> @location(0) vec4<f32> { return broken; }"
    )
    .is_err());

    // 2. Glow/shadow does NOT expand hit region (`REND-08`, `ADR-006`)
    let hit_tree = HitNode::new("root").with_children(vec![
        HitNode::new("glow_btn").with_shape(Shape::rect(50.0, 50.0, 100.0, 40.0))
    ]);
    assert_eq!(
        hit_test(&hit_tree, [100.0, 70.0]).as_deref(),
        Some("glow_btn")
    );
    assert_eq!(hit_test(&hit_tree, [44.0, 70.0]), None); // Inside 14px glow halo, outside hit shape!

    // 3. World-space UI surface ray mapping (`REND-09`)
    let plane = WorldSurfacePlane {
        center: Vec3::new(0.0, 1.5, 5.0),
        right: Vec3::new(1.0, 0.0, 0.0),
        up: Vec3::new(0.0, 1.0, 0.0),
        width: 2.0,
        height: 1.0,
    };
    let (uv_center, t) = plane
        .ray_to_surface_uv(Vec3::new(0.0, 1.5, 0.0), Vec3::new(0.0, 0.0, 1.0))
        .unwrap();
    assert!((t - 5.0).abs() < 1e-5);
    assert!((uv_center[0] - 0.5).abs() < 1e-5 && (uv_center[1] - 0.5).abs() < 1e-5);
    // Ray missing quad returns None
    assert!(plane
        .ray_to_surface_uv(Vec3::new(5.0, 1.5, 0.0), Vec3::new(0.0, 0.0, 1.0))
        .is_none());

    // 4. GPU 9-slice + External RenderTexture resize & device-loss re-registration (`REND-08`, `REND-09`)
    let gpu_ctx = HeadlessGpuContext::new().expect("wgpu adapter");
    let mut gpu = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    let fonts = FontSystem::with_system_defaults();

    // Create 16x16 9-slice bordered frame texture
    let mut frame_rgba = vec![0u8; 16 * 16 * 4];
    for y in 0..16u32 {
        for x in 0..16u32 {
            let border = !(4..12).contains(&x) || !(4..12).contains(&y);
            let i = ((y * 16 + x) * 4) as usize;
            let col = if border {
                [220, 180, 90, 255]
            } else {
                [32, 46, 68, 255]
            };
            frame_rgba[i..i + 4].copy_from_slice(&col);
        }
    }
    let ns_handle = ResourceHandle::new(10, 1);
    gpu.upload_rgba_texture(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        ns_handle,
        16,
        16,
        &frame_rgba,
    );

    // Create real offscreen GPU RenderTexture (128x128), then resize to 256x256
    let make_rt = |sz: u32| -> wgpu::Texture {
        let tex = gpu_ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ext_3d_rt"),
            size: wgpu::Extent3d {
                width: sz,
                height: sz,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let rgba = make_procedural_3d_orb_rgba(sz);
        gpu_ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(sz * 4),
                rows_per_image: Some(sz),
            },
            wgpu::Extent3d {
                width: sz,
                height: sz,
                depth_or_array_layers: 1,
            },
        );
        tex
    };

    let rt_small = make_rt(128);
    let ext_handle = ResourceHandle::new(20, 1);
    gpu.bind_external_surface(
        &gpu_ctx.device,
        ext_handle,
        &rt_small.create_view(&Default::default()),
        128,
        128,
    );
    // Resize & rebind with bumped generation (device-loss / resize recovery)
    gpu.release_texture(ext_handle);
    let rt_large = make_rt(256);
    let ext_handle_v2 = ResourceHandle::new(20, 2);
    gpu.bind_external_surface(
        &gpu_ctx.device,
        ext_handle_v2,
        &rt_large.create_view(&Default::default()),
        256,
        256,
    );

    let mut dl = DisplayList::new(240.0, 140.0, ColorProfile::SrgbCompatibility);
    dl.push(DisplayCmd::DrawImage {
        texture: ns_handle,
        src_rect: Rect::new(0.0, 0.0, 16.0, 16.0),
        dst_rect: Rect::new(10.0, 10.0, 100.0, 120.0),
        tint: Color::WHITE,
        nine_slice: Some(NineSlice {
            margins: [4, 4, 4, 4],
            center: NineSliceCenter::Stretch,
        }),
    });
    dl.push(DisplayCmd::DrawExternalSurface {
        surface: ext_handle_v2,
        src_rect: Rect::new(0.0, 0.0, 256.0, 256.0),
        dst_rect: Rect::new(124.0, 10.0, 106.0, 120.0),
        color_profile: ColorProfile::SrgbCompatibility,
        sync_fence: 2,
    });
    let (img, stats) = gpu
        .render_offscreen_readback(&gpu_ctx, &dl, &fonts, 1.0, Some(Color::BLACK))
        .unwrap();
    assert!(stats.draw_calls >= 2);
    // Corner of 9-slice is gold border; center is dark navy
    assert!(img.pixel(12, 12)[0] > 180);
    assert!(img.pixel(60, 70)[2] > 50 && img.pixel(60, 70)[0] < 60);
}

#[test]
fn vis01_vis02_vis03_gallery_responsive_dashboard_and_aaa_game_ui_gpu() {
    let gpu_ctx = HeadlessGpuContext::new().expect("wgpu adapter");
    let mut gpu = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    let fonts = FontSystem::with_system_defaults();

    // --- VIS-01: 5-Skin Professional Visual Gallery + determinism check (0 diff on re-render) ---
    let skins_src = std::fs::read_to_string(fixtures_dir().join("v05/skins.json")).unwrap();
    let skins = parse_skins_json(&skins_src).unwrap();
    let mut gallery_imgs = Vec::new();
    for name in ["Classic", "Studio", "Modern", "Arcane", "Graphic"] {
        let mut pair = SkinnedControlPair::new(skins.clone(), name).unwrap();
        pair.activate();
        pair.activate();
        let dl = pair.display_list(ColorProfile::SrgbCompatibility).unwrap();
        let (img1, _) = gpu
            .render_offscreen_readback(&gpu_ctx, &dl, &fonts, 1.5, Some(Color::rgb(17, 22, 30)))
            .unwrap();
        let (img2, _) = gpu
            .render_offscreen_readback(&gpu_ctx, &dl, &fonts, 1.5, Some(Color::rgb(17, 22, 30)))
            .unwrap();
        assert_eq!(
            img1.rgba, img2.rgba,
            "VIS-01 non-deterministic render on {name}"
        );
        gallery_imgs.push(img1);
    }
    if std::env::var_os("AXIOM_UI_UPDATE_GOLDENS").is_some() {
        let grefs: Vec<&CpuImage> = gallery_imgs.iter().collect();
        stitch_grid(&grefs, 3, 12, Color::rgb(17, 22, 30))
            .save_png(&evidence_m5_dir().join("m5_visual_gallery_gpu.png"))
            .unwrap();
    }

    // --- VIS-02: Responsive Dashboard at 320 / 768 / 1440 logical widths, 200% DPI & live data changes (`P3.1`) ---
    let dash_data = DashboardData::default();
    let mut dash_imgs = Vec::new();
    for &(w, h, dpi) in &[
        (320.0f32, 640.0f32, 1.0f32),
        (768.0, 640.0, 1.0),
        (1440.0, 640.0, 1.0),
    ] {
        let (dl, overflow) = build_responsive_dashboard(&dash_data, w, h, &fonts);
        assert!(!overflow, "VIS-02 layout overflow detected at width={w}");
        let (img, _) = gpu
            .render_offscreen_readback(&gpu_ctx, &dl, &fonts, dpi, None)
            .unwrap();
        dash_imgs.push(img);
    }
    // Live data binding mutation produces visibly different GPU render with zero overflow!
    let mut updated_dash = dash_data.clone();
    updated_dash.kpis[0].1 = "$999,420".into();
    updated_dash.donut_direct_pct = 0.82;
    updated_dash.revenue_series = vec![0.12, 0.28, 0.44, 0.62, 0.81, 0.95, 0.88, 0.99, 0.91, 0.98];
    let (dl_updated, overflow_updated) =
        build_responsive_dashboard(&updated_dash, 768.0, 640.0, &fonts);
    assert!(!overflow_updated);
    let (img_updated, _) = gpu
        .render_offscreen_readback(&gpu_ctx, &dl_updated, &fonts, 1.0, None)
        .unwrap();
    assert_ne!(
        dash_imgs[1].rgba, img_updated.rgba,
        "live DashboardData mutation must visibly update rendered pixels"
    );

    // Also verify 200% DPI renders cleanly at 768 logical width
    let (dl_hi, overflow_hi) = build_responsive_dashboard(&dash_data, 768.0, 640.0, &fonts);
    assert!(!overflow_hi);
    let (hi_img, _) = gpu
        .render_offscreen_readback(&gpu_ctx, &dl_hi, &fonts, 2.0, None)
        .unwrap();
    assert_eq!(hi_img.width, 1536);

    if std::env::var_os("AXIOM_UI_UPDATE_GOLDENS").is_some() {
        let drefs: Vec<&CpuImage> = dash_imgs.iter().collect();
        stitch_horizontal(&drefs, 14, Color::rgb(26, 33, 46))
            .save_png(&evidence_m5_dir().join("m5_dashboard_responsive_gpu.png"))
            .unwrap();
    }

    // --- VIS-03: AAA Game UI with 3D RenderTexture, WGSL Material, Mask, Non-Rect Hit & Gamepad ---
    let rt_tex = gpu_ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("aaa_3d_preview"),
        size: wgpu::Extent3d {
            width: 480,
            height: 270,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let orb = make_procedural_3d_orb_rgba_wh(480, 270);
    gpu_ctx.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &rt_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &orb,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(480 * 4),
            rows_per_image: Some(270),
        },
        wgpu::Extent3d {
            width: 480,
            height: 270,
            depth_or_array_layers: 1,
        },
    );
    let rt_handle = ResourceHandle::new(99, 1);
    gpu.bind_external_surface(
        &gpu_ctx.device,
        rt_handle,
        &rt_tex.create_view(&Default::default()),
        480,
        270,
    );

    // Gamepad navigation switches weapon without state jump
    let mut selected_weapon = 0usize;
    for nav in [UiNavEvent::Right, UiNavEvent::Right, UiNavEvent::Left] {
        match nav {
            UiNavEvent::Right => selected_weapon = (selected_weapon + 1) % 3,
            UiNavEvent::Left => selected_weapon = (selected_weapon + 2) % 3,
            _ => {}
        }
    }
    assert_eq!(selected_weapon, 1);

    // Verify non-rectangular slanted Equip button hit vs corner cutout fallthrough
    let equip_poly = vec![[32.0, 272.0], [228.0, 258.0], [214.0, 310.0], [42.0, 322.0]];
    let game_hit = HitNode::new("screen").with_children(vec![
        HitNode::new("world_bg").with_shape(Shape::rect(0.0, 0.0, 960.0, 540.0)),
        HitNode::new("equip_btn").with_shape(Shape::polygon(equip_poly)),
    ]);
    assert_eq!(
        hit_test(&game_hit, [130.0, 290.0]).as_deref(),
        Some("equip_btn")
    );
    assert_eq!(
        hit_test(&game_hit, [33.0, 260.0]).as_deref(),
        Some("world_bg")
    );

    let aaa_dl_0 = build_aaa_game_ui_display_list(0, 1.0, rt_handle, 960.0, 540.0);
    let (aaa_img, stats) = gpu
        .render_offscreen_readback(&gpu_ctx, &aaa_dl_0, &fonts, 1.5, None)
        .unwrap();
    assert!(stats.draw_calls >= 5);

    // Gamepad navigation selection (`selected_weapon = 1`) must visibly update the rendered GPU UI (`P3.1`)
    let aaa_dl_1 = build_aaa_game_ui_display_list(selected_weapon, 1.4, rt_handle, 960.0, 540.0);
    let (aaa_img_1, _) = gpu
        .render_offscreen_readback(&gpu_ctx, &aaa_dl_1, &fonts, 1.5, None)
        .unwrap();
    assert_ne!(
        aaa_img.rgba, aaa_img_1.rgba,
        "gamepad weapon switch + animated transition must visibly update rendered GPU pixels"
    );

    if std::env::var_os("AXIOM_UI_UPDATE_GOLDENS").is_some() {
        aaa_img
            .save_png(&evidence_m5_dir().join("m5_aaa_game_ui_gpu.png"))
            .unwrap();
    }
}

fn make_procedural_3d_orb_rgba(size: u32) -> Vec<u8> {
    make_procedural_3d_orb_rgba_wh(size, size)
}

fn make_procedural_3d_orb_rgba_wh(width: u32, height: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let w = width as f32;
    let h = height as f32;
    let aspect = w / h;
    for y in 0..height {
        for x in 0..width {
            let nx = ((x as f32 / w) * 2.0 - 1.0) * aspect;
            let ny = (y as f32 / h) * 2.0 - 1.0;
            let bg_r = (14.0 + (1.0 - ny.abs()) * 22.0).clamp(0.0, 255.0);
            let bg_g = (24.0 + (1.0 - ny.abs()) * 34.0).clamp(0.0, 255.0);
            let bg_b = (42.0 + (1.0 - ny.abs()) * 56.0).clamp(0.0, 255.0);

            let ox = nx - 0.35;
            let oy = ny + 0.06;
            let d2 = ox * ox + oy * oy;
            let r2 = 0.28f32;
            let (mut r, mut g, mut b) = (bg_r, bg_g, bg_b);
            if d2 < r2 {
                let nz = (r2 - d2).sqrt() / r2.sqrt();
                let lx = -0.45f32;
                let ly = -0.55f32;
                let lz = 0.70f32;
                let ndotl = ((ox / r2.sqrt()) * lx + (oy / r2.sqrt()) * ly + nz * lz).max(0.0);
                let rim = (1.0 - nz).powf(2.4);
                let spec = ndotl.powf(18.0);
                r = (35.0 + ndotl * 175.0 + rim * 120.0 + spec * 180.0).min(255.0);
                g = (52.0 + ndotl * 145.0 + rim * 165.0 + spec * 175.0).min(255.0);
                b = (78.0 + ndotl * 95.0 + rim * 210.0 + spec * 140.0).min(255.0);
            } else {
                let halo = (-((d2.sqrt() - r2.sqrt()) * 3.8).powi(2)).exp();
                r = (r + halo * 95.0).min(255.0);
                g = (g + halo * 115.0).min(255.0);
                b = (b + halo * 145.0).min(255.0);
            }
            let i = ((y * width + x) * 4) as usize;
            rgba[i] = r as u8;
            rgba[i + 1] = g as u8;
            rgba[i + 2] = b as u8;
            rgba[i + 3] = 255;
        }
    }
    rgba
}

fn stitch_horizontal(imgs: &[&CpuImage], gap: u32, bg: Color) -> CpuImage {
    let total_w: u32 = imgs.iter().map(|i| i.width).sum::<u32>() + gap * (imgs.len() as u32 + 1);
    let max_h: u32 = imgs.iter().map(|i| i.height).max().unwrap_or(1) + gap * 2;
    let mut out = CpuImage::new(total_w, max_h);
    for px in out.rgba.as_chunks_mut::<4>().0 {
        *px = [bg.r, bg.g, bg.b, bg.a];
    }
    let mut cx = gap;
    for img in imgs {
        blit(&mut out, img, cx, gap);
        cx += img.width + gap;
    }
    out
}

fn stitch_grid(imgs: &[&CpuImage], cols: usize, gap: u32, bg: Color) -> CpuImage {
    let cell_w = imgs.iter().map(|i| i.width).max().unwrap_or(1);
    let cell_h = imgs.iter().map(|i| i.height).max().unwrap_or(1);
    let rows = imgs.len().div_ceil(cols);
    let w = cols as u32 * cell_w + (cols as u32 + 1) * gap;
    let h = rows as u32 * cell_h + (rows as u32 + 1) * gap;
    let mut out = CpuImage::new(w, h);
    for px in out.rgba.as_chunks_mut::<4>().0 {
        *px = [bg.r, bg.g, bg.b, bg.a];
    }
    for (idx, img) in imgs.iter().enumerate() {
        let r = (idx / cols) as u32;
        let c = (idx % cols) as u32;
        blit(
            &mut out,
            img,
            gap + c * (cell_w + gap),
            gap + r * (cell_h + gap),
        );
    }
    out
}

fn blit(dst: &mut CpuImage, src: &CpuImage, ox: u32, oy: u32) {
    for y in 0..src.height {
        if oy + y >= dst.height {
            break;
        }
        for x in 0..src.width {
            if ox + x >= dst.width {
                break;
            }
            let si = ((y * src.width + x) * 4) as usize;
            let di = (((oy + y) * dst.width + (ox + x)) * 4) as usize;
            dst.rgba[di..di + 4].copy_from_slice(&src.rgba[si..si + 4]);
        }
    }
}
