//! M10a SDK, Renderer & Embedding Gap Closure Verification Suite
//! (`B1`–`B7`, `N2`–`N4`, `N7`, `N8`, `N10`, `N11`: `G-1`, `G-4`, `G-5`, `G-13`..`G-20`, `G-31`).

use axiom_ui::{
    wgpu, App, Color, FontSystem, HeadlessGpuContext, KeyModifiers, PointerButton, TextureFilter,
    UiKeyEvent, UiViewport,
};
use std::sync::Arc;
use std::time::Instant;

#[test]
fn m10a_b1_to_b7_n2_n3_n4_n7_n10_n11_gpu_embedded_cache_hdr_multidevice_and_hit_query() {
    // B6 + A8 + N7: Shared Arc<FontSystem>, alias binding & glyph coverage check
    let fonts = Arc::new(FontSystem::with_system_defaults());
    assert!(fonts.has_glyph("sans", 'A'));
    let missing = fonts.find_missing_glyphs("sans", "Hello \u{10F000}");
    assert_eq!(missing, vec!['\u{10F000}']);

    // Test Overlay chrome-free root (G-5), WrapRow (N4), pointer_events="none" (N2),
    // ViewportHole (B2), opaque panel (B2), and `:focus-visible` (G-16)!
    let aul = r#"
use Studio
Overlay #root:
  Stack fill:
    Panel #scene_hole viewport_hole=true fill
    Panel #click_through pointer_events=none fill:
      Text #watermark "CLICK THROUGH" x=16 y=16
    Column #hud_box anchor=top-left offset=12,12 w=240 pad=10 gap=6 bg=#161b24 border=#334155 radius=6:
      WrapRow #chips gap=6:
        Button #b1 "Play" w=72 h=28 -> play
        Button #b2 "Step" w=72 h=28 -> step
        Button #b3 "Stop" w=72 h=28 -> stop
        Button #b4 "Reset" w=72 h=28 focusable=false -> reset
      Input #search placeholder="Filter..." <-> query
"#;

    let mut session = App::new()
        .fonts(Arc::clone(&fonts))
        .load_aul(aul)
        .state("query", "")
        .command("play", |_| {})
        .command("step", |_| {})
        .command("stop", |_| {})
        .command("reset", |_| {})
        .into_session()
        .expect("build session");

    let dl = session
        .resolve_display_list(640.0, 360.0, 0.0)
        .expect("resolve");
    assert!(!dl.commands.is_empty());

    // N4: WrapRow placed b4 on the second line (240 - 20 = 220 inner width; 72+6+72+6+72 = 228 > 220!)
    let r_b1 = session.layout_rect("b1").expect("b1");
    let r_b4 = session.layout_rect("b4").expect("b4");
    assert!(
        r_b4.y > r_b1.y + 20.0,
        "N4 failed: WrapRow did not wrap b4 onto second row ({r_b1:?} vs {r_b4:?})"
    );

    // B2 + N2: Non-dispatching hit_test distinguishes button, opaque panel, and ViewportHole (through click_through!)
    let hit_btn = session
        .hit_test(1, r_b1.x + 10.0, r_b1.y + 10.0)
        .expect("hit b1");
    assert_eq!(hit_btn.author_id, "b1");
    assert!(hit_btn.interactive && hit_btn.blocks_pointer && !hit_btn.viewport_hole);

    let r_box = session.layout_rect("hud_box").expect("hud_box");
    let hit_panel = session
        .hit_test(1, r_box.x + 3.0, r_box.y + 3.0)
        .expect("hit hud_box padding");
    assert!(!hit_panel.interactive && hit_panel.blocks_pointer && !hit_panel.viewport_hole);

    let hit_hole = session.hit_test(1, 500.0, 280.0).expect("hit scene_hole");
    assert_eq!(hit_hole.author_id, "scene_hole");
    assert!(hit_hole.viewport_hole && !hit_hole.blocks_pointer);

    // G-16 + N3 + N8: Cursor icon, focusable=false, and is_text_input_focused()
    let _ = session.pointer_event(
        1,
        "pointermove",
        PointerButton::None,
        r_b1.x + 10.0,
        r_b1.y + 10.0,
    );
    assert_eq!(session.current_cursor_icon(1), "pointer");
    let _ = session.pointer_event(
        1,
        "pointerdown",
        PointerButton::Left,
        r_b1.x + 10.0,
        r_b1.y + 10.0,
    );
    let _ = session.pointer_event(
        1,
        "pointerup",
        PointerButton::Left,
        r_b1.x + 10.0,
        r_b1.y + 10.0,
    );
    assert!(!session.is_text_input_focused(1));

    let _ = session.pointer_event(
        1,
        "pointerdown",
        PointerButton::Left,
        r_b4.x + 10.0,
        r_b4.y + 10.0,
    );
    let _ = session.pointer_event(
        1,
        "pointerup",
        PointerButton::Left,
        r_b4.x + 10.0,
        r_b4.y + 10.0,
    );
    assert_eq!(
        session.focused_id(1),
        None,
        "G-16 failed: focusable=false button must not acquire focus"
    );

    let r_inp = session.layout_rect("search").expect("search");
    let _ = session.pointer_event(
        1,
        "pointerdown",
        PointerButton::Left,
        r_inp.x + 10.0,
        r_inp.y + 10.0,
    );
    assert!(
        session.is_text_input_focused(1),
        "N8 failed: expected is_text_input_focused() == true on Input"
    );
    let _ = session.key_event(&UiKeyEvent {
        key: "Tab".into(),
        physical_key: Some("Tab".into()),
        text: None,
        pressed: true,
        repeat: false,
        modifiers: KeyModifiers::default(),
    });

    // Hardware GPU tests (B1, B3, B4, B5, B7/G-19 HDR, N10 Nearest, N11 sub-rect)
    let Ok(gpu1) = HeadlessGpuContext::new() else {
        eprintln!("Skipping hardware GPU assertions (no wgpu adapter)");
        return;
    };

    // B4: Warm up before frame 0
    session.prepare(
        &gpu1.device,
        &gpu1.queue,
        wgpu::TextureFormat::Rgba8Unorm,
        1.0,
        None,
    );

    // N10: Upload Nearest-filtered texture
    let tex_h = session.upload_texture_rgba(
        &gpu1.device,
        &gpu1.queue,
        wgpu::TextureFormat::Rgba8Unorm,
        2,
        2,
        &[255; 16],
        false,
        TextureFilter::Nearest,
    );
    assert!(tex_h.is_valid());
    session.release_texture(tex_h);

    let target = gpu1.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("m10a_rgba8"),
        size: wgpu::Extent3d {
            width: 640,
            height: 360,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let vp = UiViewport::full(640, 360, 1.0);

    // B3 + B1: Frame 0 encodes into host encoder (cache miss -> builds persistent buffers)
    let t0 = Instant::now();
    let mut enc0 = gpu1
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let s0 = session
        .encode_to_view(
            &gpu1.device,
            &gpu1.queue,
            &mut enc0,
            &view,
            None,
            wgpu::TextureFormat::Rgba8Unorm,
            vp,
            0.0,
            Some(Color::rgb(12, 16, 24)),
            None,
        )
        .expect("encode frame 0");
    gpu1.queue.submit(std::iter::once(enc0.finish()));
    let frame0_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert!(!s0.batch_cache_hit);
    assert!(s0.draw_calls > 0);

    // B1: Frames 1..30 unchanged DisplayList hit batch cache with zero shaping/tessellation!
    let mut cached_total_ms = 0.0f64;
    for _ in 0..30 {
        let mut enc = gpu1
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let st = session
            .encode_to_view(
                &gpu1.device,
                &gpu1.queue,
                &mut enc,
                &view,
                None,
                wgpu::TextureFormat::Rgba8Unorm,
                vp,
                0.0,
                None,
                None,
            )
            .expect("encode cached frame");
        assert!(
            st.batch_cache_hit,
            "B1 failed: expected batch_cache_hit == true"
        );
        cached_total_ms += st.cpu_encode_ms;
        gpu1.queue.submit(std::iter::once(enc.finish()));
    }
    let avg_cached_ms = cached_total_ms / 30.0;
    eprintln!(
        "[M10a B1/B4] prepared frame0={frame0_ms:.2}ms, cached encode avg={avg_cached_ms:.4}ms"
    );

    // N11: Sub-viewport clipped & independently scaled rendering (Play-in-Tab!)
    let sub_tex = gpu1.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("m10a_subrect"),
        size: wgpu::Extent3d {
            width: 320,
            height: 200,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let bg_fill = [40u8, 80, 120, 255].repeat(320 * 200);
    gpu1.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &sub_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &bg_fill,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(320 * 4),
            rows_per_image: Some(200),
        },
        wgpu::Extent3d {
            width: 320,
            height: 200,
            depth_or_array_layers: 1,
        },
    );
    let sub_view = sub_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let sub_vp = UiViewport {
        origin_px: [60.0, 40.0],
        size_px: [320, 200],
        logical_size: [200.0, 120.0],
        scale_factor: 1.0,
        scissor_px: Some([60, 40, 200, 120]),
    };
    let mut enc_sub = gpu1
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    session
        .encode_to_view(
            &gpu1.device,
            &gpu1.queue,
            &mut enc_sub,
            &sub_view,
            None,
            wgpu::TextureFormat::Rgba8Unorm,
            sub_vp,
            0.0,
            None,
            None,
        )
        .expect("encode sub-viewport");
    gpu1.queue.submit(std::iter::once(enc_sub.finish()));
    let img =
        axiom_ui_render::readback_texture_rgba8(&gpu1.device, &gpu1.queue, &sub_tex, 320, 200)
            .expect("readback subrect");
    let out_px = img.pixel(10, 10);
    assert_eq!(
        out_px,
        [40, 80, 120, 255],
        "N11 failed: drew outside scissor"
    );
    let in_px = img.pixel(80, 60);
    assert_ne!(
        in_px,
        [40, 80, 120, 255],
        "N11 failed: HUD not drawn inside sub-viewport"
    );

    // B7 / G-19: HDR Rgba16Float target must NOT panic!
    let hdr_tex = gpu1.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("m10a_hdr"),
        size: wgpu::Extent3d {
            width: 320,
            height: 180,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let hdr_view = hdr_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let mut enc_hdr = gpu1
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let s_hdr = session
        .encode_to_view(
            &gpu1.device,
            &gpu1.queue,
            &mut enc_hdr,
            &hdr_view,
            None,
            wgpu::TextureFormat::Rgba16Float,
            UiViewport::full(320, 180, 1.0),
            0.0,
            Some(Color::rgb(10, 12, 16)),
            None,
        )
        .expect("G-19 HDR render must succeed");
    gpu1.queue.submit(std::iter::once(enc_hdr.finish()));
    assert!(s_hdr.draw_calls > 0);

    // B5 / G-18: Switching to a brand-new wgpu::Device on the SAME UiSession must succeed!
    let gpu2 = HeadlessGpuContext::new().expect("second wgpu device");
    let tex2 = gpu2.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("m10a_dev2"),
        size: wgpu::Extent3d {
            width: 320,
            height: 180,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view2 = tex2.create_view(&wgpu::TextureViewDescriptor::default());
    let mut enc2 = gpu2
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let s2 = session
        .encode_to_view(
            &gpu2.device,
            &gpu2.queue,
            &mut enc2,
            &view2,
            None,
            wgpu::TextureFormat::Rgba8Unorm,
            UiViewport::full(320, 180, 1.0),
            0.0,
            Some(Color::rgb(10, 12, 16)),
            None,
        )
        .expect("B5 device switch must succeed without panic");
    gpu2.queue.submit(std::iter::once(enc2.finish()));
    assert!(s2.draw_calls > 0);
    session.release_gpu_resources();
}
