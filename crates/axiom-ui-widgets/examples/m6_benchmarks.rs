//! M6 Native Release Performance & Token Benchmark Harness (`PERF-02`, `AI-02`).
//!
//! Run in RELEASE mode:
//!   `cargo run --release -p axiom-ui-widgets --example m6_benchmarks --offline`
//!
//! Measures 600+ release frames after warm-up on real hardware GPU + CPU, writing
//! reproducible JSON reports to `docs/evidence/m6/perf_release_report.json` and
//! `docs/evidence/m6/token_report.json`.

use axiom_ui_authoring::compile_aul;
use axiom_ui_core::{
    AnimComposeMode, AnimationEngine, Catalog, ClockDomain, Color, Easing, HeuristicTextMeasurer,
    IncrementalScene, LayoutNode, LayoutRegistry, Length, Rect, TypedValue, Vec3,
    VirtualListController,
};
use axiom_ui_render::{wgpu, AxiomWgpuRenderer, FontSystem, HeadlessGpuContext, UiViewport};
use axiom_ui_widgets::{
    build_studio_editor_display_list, DockController, PropertyField, PropertyGridModel, TreeRow,
    TreeViewModel,
};
use serde_json::json;
use std::path::PathBuf;
use std::time::Instant;

fn percentile(sorted: &[f64], pct: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (((sorted.len() - 1) as f64) * pct).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn stats_ms(samples: &mut [f64]) -> serde_json::Value {
    samples.sort_by(|a, b| a.total_cmp(b));
    let mean = samples.iter().sum::<f64>() / samples.len().max(1) as f64;
    json!({
        "frames": samples.len(),
        "median_ms": (percentile(samples, 0.50) * 1000.0).round() / 1000.0,
        "p95_ms": (percentile(samples, 0.95) * 1000.0).round() / 1000.0,
        "p99_ms": (percentile(samples, 0.99) * 1000.0).round() / 1000.0,
        "mean_ms": (mean * 1000.0).round() / 1000.0,
    })
}

fn regex_cl100k_style_tokens(s: &str) -> usize {
    let mut tokens = 0usize;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            tokens += (i - start).div_ceil(6);
        } else if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            tokens += (i - start).div_ceil(3);
        } else {
            tokens += 1;
            i += 1;
        }
    }
    tokens
}

fn main() {
    let build_profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let evidence_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/evidence/m6");
    std::fs::create_dir_all(&evidence_dir).unwrap();

    // -------------------------------------------------------------------------
    // Workload A: 600 frames Studio Editor 1080p native wgpu 24 GPU encode + submit
    // -------------------------------------------------------------------------
    let gpu_ctx = HeadlessGpuContext::new().expect("wgpu adapter");
    let mut gpu = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    let fonts = FontSystem::with_system_defaults();
    let dock = DockController::studio_default();
    let tree = TreeViewModel {
        rows: (0..24)
            .map(|i| TreeRow {
                id: format!("e{i}"),
                label: format!("Entity_{i:02}"),
                depth: usize::from(i > 0),
                has_children: i == 0,
                parent: if i == 0 { None } else { Some("e0".into()) },
            })
            .collect(),
        expanded: ["e0".into()].into_iter().collect(),
        ..Default::default()
    };
    let inspector = PropertyGridModel::new(
        "Entity_01",
        vec![
            PropertyField {
                section: "Transform".into(),
                key: "pos".into(),
                label: "Position".into(),
                value: TypedValue::Vec3(Vec3::new(1.0, 2.0, 3.0)),
            },
            PropertyField {
                section: "Physics".into(),
                key: "mass".into(),
                label: "Mass".into(),
                value: TypedValue::Float(68.5),
            },
        ],
    );
    let target = gpu_ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("perf_1080p_target"),
        size: wgpu::Extent3d {
            width: 1920,
            height: 1080,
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
    let vp = UiViewport::full(1920, 1080, 1.0);
    let dl = build_studio_editor_display_list(&dock, &tree, &inspector, 1920.0, 1080.0);

    // Warm-up 30 frames (populates glyph atlas & driver caches)
    for _ in 0..30 {
        gpu.render_to_texture(
            &gpu_ctx.device,
            &gpu_ctx.queue,
            &target,
            vp,
            &dl,
            &fonts,
            Some(Color::rgb(30, 32, 36)),
        )
        .unwrap();
    }
    gpu_ctx.device.poll(wgpu::Maintain::Wait);

    let mut gpu_cpu_ms = Vec::with_capacity(600);
    let mut last_draw_calls = 0u32;
    let mut last_tris = 0u32;
    let mut last_offscreen_bytes = 0u64;
    for _ in 0..600 {
        let t0 = Instant::now();
        let st = gpu
            .render_to_texture(
                &gpu_ctx.device,
                &gpu_ctx.queue,
                &target,
                vp,
                &dl,
                &fonts,
                Some(Color::rgb(30, 32, 36)),
            )
            .unwrap();
        gpu_cpu_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        last_draw_calls = st.draw_calls;
        last_tris = st.triangles;
        last_offscreen_bytes = st.offscreen_bytes;
    }
    gpu_ctx.device.poll(wgpu::Maintain::Wait);

    // -------------------------------------------------------------------------
    // Workload B: 10,000 mounted nodes incremental 120Hz telemetry update (600 ticks)
    // -------------------------------------------------------------------------
    let catalog = Catalog::standard();
    let reg = LayoutRegistry::new();
    let measurer = HeuristicTextMeasurer;
    let mut root = LayoutNode::new("root", "flex_column");
    root.style.width = Length::Px(1920.0);
    root.style.height = Length::Px(1080.0);
    for i in 0..9999 {
        let mut cell = LayoutNode::leaf(format!("n{i}"), 120.0, 18.0);
        cell.text = Some(("0.00".into(), "monospace".into(), 11.0));
        root.children.push(cell);
    }
    let mut scene = IncrementalScene::from_layout_tree(
        root,
        Rect::new(0.0, 0.0, 1920.0, 1080.0),
        &reg,
        &measurer,
    )
    .unwrap();
    let mut inc_ms = Vec::with_capacity(600);
    let mut total_layout_recomputes = 0usize;
    for frame in 0..600usize {
        let target_id = format!("n{}", frame % 9999);
        let t0 = Instant::now();
        scene
            .set_property(
                &target_id,
                "text",
                TypedValue::String(format!("{:.2} Hz", 120.0 + (frame % 10) as f32 * 0.1)),
                &catalog,
            )
            .unwrap();
        let c = scene.recompute_incremental(&reg, &measurer).unwrap();
        inc_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        total_layout_recomputes += c.layout_recomputes;
    }

    // -------------------------------------------------------------------------
    // Workload C: 1,000 concurrent animations stepped for 600 frames
    // -------------------------------------------------------------------------
    let mut anim = AnimationEngine::new();
    for i in 0..1000 {
        anim.start_tween(
            format!("a{i}"),
            format!("n{i}"),
            "opacity",
            0.0,
            1.0,
            10_000.0,
            if i % 2 == 0 {
                Easing::EaseOutCubic
            } else {
                Easing::Spring
            },
            AnimComposeMode::Multiply,
            ClockDomain::UiUnscaled,
            0,
        );
    }
    let mut anim_ms = Vec::with_capacity(600);
    for _ in 0..600 {
        let t0 = Instant::now();
        anim.step(16.666, 16.666);
        anim_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    // -------------------------------------------------------------------------
    // Workload D: 100,000-row virtual list scrolling (600 frames)
    // -------------------------------------------------------------------------
    let keys: Vec<String> = (0..100_000).map(|i| format!("row_{i:06}")).collect();
    let mut vlist = VirtualListController::new(keys, 24.0, 480.0, 3);
    let mut virt_ms = Vec::with_capacity(600);
    let mut max_mounted = 0usize;
    for f in 0..600 {
        let t0 = Instant::now();
        vlist.set_scroll((f * 371) as f32);
        let vis = vlist.visible_indices();
        virt_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        max_mounted = max_mounted.max(vis.len());
    }

    let perf_report = json!({
        "build_profile": build_profile,
        "resolution": "1920x1080",
        "gpu_adapter": gpu_ctx.adapter_name,
        "gpu_backend": gpu_ctx.backend,
        "gpu_timestamps_supported_by_adapter": gpu_ctx.supports_timestamps,
        "gpu_timestamp_readback": "not_enabled_in_offscreen_loop",
        "studio_editor_1080p_cpu_encode": stats_ms(&mut gpu_cpu_ms),
        "studio_editor_draw_calls": last_draw_calls,
        "studio_editor_triangles": last_tris,
        "studio_editor_offscreen_bytes": last_offscreen_bytes,
        "incremental_10k_nodes_120hz": {
            "timing": stats_ms(&mut inc_ms),
            "total_layout_recomputes": total_layout_recomputes,
            "mounted_nodes": 10_000,
        },
        "animations_1k_concurrent": stats_ms(&mut anim_ms),
        "virtual_list_100k_rows": {
            "timing": stats_ms(&mut virt_ms),
            "max_mounted_rows": max_mounted,
        },
    });
    std::fs::write(
        evidence_dir.join("perf_release_report.json"),
        serde_json::to_string_pretty(&perf_report).unwrap(),
    )
    .unwrap();
    println!(
        "=== PERF REPORT ({build_profile}) ===\n{}",
        serde_json::to_string_pretty(&perf_report).unwrap()
    );

    // -------------------------------------------------------------------------
    // Token Report (AI-02): Deterministic cl100k-style local tokenizer on identical IR
    // -------------------------------------------------------------------------
    let v02_dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/axiom-ui/fixtures/v02");
    let mut fixture_rows = Vec::new();
    for stem in ["editor", "dashboard", "game"] {
        let aul = std::fs::read_to_string(v02_dir.join(format!("{stem}.aul"))).unwrap();
        let (_, compiled) = compile_aul(stem, &aul, &catalog).unwrap();
        let compact_json = serde_json::to_string(&compiled.root).unwrap();
        let aul_tok = regex_cl100k_style_tokens(&aul);
        let json_tok = regex_cl100k_style_tokens(&compact_json);
        let pct_saved = (1.0 - aul_tok as f64 / json_tok as f64) * 100.0;
        fixture_rows.push(json!({
            "fixture": stem,
            "aul_bytes": aul.len(),
            "compact_json_bytes": compact_json.len(),
            "aul_tokens": aul_tok,
            "compact_json_tokens": json_tok,
            "token_reduction_pct": (pct_saved * 10.0).round() / 10.0,
        }));
    }

    let mut scaling_rows = Vec::new();
    for n in [10usize, 100, 1000, 10_000] {
        let mut aul = String::from("use Studio\nWindow #root:\n");
        for i in 0..n {
            aul.push_str(&format!("  Text #n{i} \"Item {i}\" w=120\n"));
        }
        let patch = format!("patch document rev=0:\n  set #n{} w=240\n", n / 2);
        scaling_rows.push(json!({
            "nodes": n,
            "full_aul_tokens": regex_cl100k_style_tokens(&aul),
            "local_patch_tokens": regex_cl100k_style_tokens(&patch),
        }));
    }

    let token_report = json!({
        "tokenizer": "deterministic_cl100k_style_local_v1",
        "disclaimer": "Deterministic local subword pre-tokenizer over identical compiled IR; live LLM API multi-run task benchmarks (o200k_base / agent repair loops) require external model execution and are tracked separately.",
        "fixtures": fixture_rows,
        "local_patch_scaling": scaling_rows,
    });
    std::fs::write(
        evidence_dir.join("token_report.json"),
        serde_json::to_string_pretty(&token_report).unwrap(),
    )
    .unwrap();
    println!(
        "=== TOKEN REPORT ===\n{}",
        serde_json::to_string_pretty(&token_report).unwrap()
    );
}
