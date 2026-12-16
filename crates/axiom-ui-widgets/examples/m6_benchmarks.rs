//! M6 Native Release Performance & Byte-Heuristic Proxy Benchmark Harness (`PERF-02`, `AI-02`).
//!
//! Run in RELEASE mode:
//!   `cargo run --release -p axiom-ui-widgets --example m6_benchmarks --offline`
//!
//! Measures 600+ release frames after warm-up on real hardware GPU + CPU, keeping all 1,000
//! animations genuinely active across all 600 frames, measuring real retained `mounted_rows`,
//! recording Windows peak working-set memory, enforcing explicit budgets, and applying real
//! local patches through `DocumentStore::apply_patch_aul`.

use axiom_ui_authoring::{compile_aul, DocumentStore};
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

/// Local byte/identifier heuristic proxy counter (`P2.12`).
/// Explicitly NOT a BPE LLM model tokenizer (no merge table / vocabulary).
fn byte_heuristic_proxy_units(s: &str) -> usize {
    let mut units = 0usize;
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
            units += (i - start).div_ceil(6);
        } else if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            units += (i - start).div_ceil(3);
        } else {
            units += 1;
            i += 1;
        }
    }
    units
}

#[cfg(windows)]
fn process_peak_working_set_mib() -> Option<f64> {
    #[repr(C)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            ppsmem_counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }
    let mut counters = ProcessMemoryCounters {
        cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_peak_paged_pool_usage: 0,
        quota_paged_pool_usage: 0,
        quota_peak_non_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
    };
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok != 0 {
        let mib = counters.peak_working_set_size as f64 / (1024.0 * 1024.0);
        Some((mib * 100.0).round() / 100.0)
    } else {
        None
    }
}

#[cfg(not(windows))]
fn process_peak_working_set_mib() -> Option<f64> {
    None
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
    let mut gpu_wall_sync_ms = Vec::with_capacity(600);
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
        let cpu_ms = t0.elapsed().as_secs_f64() * 1000.0;
        gpu_ctx.device.poll(wgpu::Maintain::Wait);
        let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
        gpu_cpu_ms.push(cpu_ms);
        gpu_wall_sync_ms.push(wall_ms);
        last_draw_calls = st.draw_calls;
        last_tris = st.triangles;
        last_offscreen_bytes = st.offscreen_bytes;
    }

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
    // Workload C: 1,000 concurrent animations SUSTAINED ACTIVE across all 600 frames (`P1.15`)
    // Retargeting every 30 frames prevents springs from settling early on frame 50!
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
    for frame in 0..600usize {
        if frame > 0 && frame % 30 == 0 {
            let next_target = if (frame / 30) % 2 == 0 { 1.0 } else { 0.0 };
            for i in 0..1000 {
                anim.retarget(&format!("a{i}"), next_target, 10_000.0);
            }
        }
        let t0 = Instant::now();
        anim.step(16.666, 16.666);
        anim_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let anim_active_end = anim.active_count();
    assert_eq!(
        anim_active_end, 1000,
        "all 1,000 animations must remain genuinely active at frame 600, got {anim_active_end}"
    );

    // -------------------------------------------------------------------------
    // Workload D: 100,000-row virtual list scrolling (600 frames, real retained `mounted_rows`)
    // -------------------------------------------------------------------------
    let keys: Vec<String> = (0..100_000).map(|i| format!("row_{i:06}")).collect();
    let mut vlist = VirtualListController::new(keys, 24.0, 480.0, 3);
    let mut virt_ms = Vec::with_capacity(600);
    let mut max_mounted = 0usize;
    for f in 0..600 {
        let t0 = Instant::now();
        vlist.set_scroll((f * 371) as f32);
        let mounted_now = vlist.mounted_rows.len();
        virt_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        max_mounted = max_mounted.max(mounted_now);
    }
    assert!(
        max_mounted <= 27 && max_mounted > 0,
        "virtual list retained mounted_rows must stay <= 27, got {max_mounted}"
    );

    let peak_rss_mib = process_peak_working_set_mib();
    let cpu_encode_stats = stats_ms(&mut gpu_cpu_ms);
    let gpu_wall_stats = stats_ms(&mut gpu_wall_sync_ms);
    let inc_stats = stats_ms(&mut inc_ms);
    let anim_stats = stats_ms(&mut anim_ms);
    let virt_stats = stats_ms(&mut virt_ms);

    // Enforce explicit release budgets (`P1.15`)
    assert_eq!(total_layout_recomputes, 0);
    let inc_p95 = inc_stats["p95_ms"].as_f64().unwrap();
    let anim_p95 = anim_stats["p95_ms"].as_f64().unwrap();
    assert!(
        inc_p95 < 4.0,
        "10k incremental p95 exceeded 4.0ms: {inc_p95}"
    );
    assert!(
        anim_p95 < 2.0,
        "1k sustained animations p95 exceeded 2.0ms: {anim_p95}"
    );

    let perf_report = json!({
        "build_profile": build_profile,
        "resolution": "1920x1080",
        "gpu_adapter": gpu_ctx.adapter_name,
        "gpu_backend": gpu_ctx.backend,
        "gpu_timestamps_supported_by_adapter": gpu_ctx.supports_timestamps,
        "gpu_timestamp_readback": "not_enabled_in_offscreen_loop",
        "process_peak_working_set_mib": peak_rss_mib,
        "studio_editor_1080p_cpu_encode": cpu_encode_stats,
        "studio_editor_1080p_cpu_plus_gpu_sync_wait": gpu_wall_stats,
        "studio_editor_draw_calls": last_draw_calls,
        "studio_editor_triangles": last_tris,
        "studio_editor_offscreen_bytes": last_offscreen_bytes,
        "incremental_10k_nodes_120hz": {
            "timing": inc_stats,
            "total_layout_recomputes": total_layout_recomputes,
            "mounted_nodes": 10_000,
        },
        "animations_1k_concurrent_sustained_600f": {
            "timing": anim_stats,
            "active_at_frame_600": anim_active_end,
            "retarget_cadence_frames": 30,
        },
        "virtual_list_100k_rows": {
            "timing": virt_stats,
            "max_mounted_rows": max_mounted,
        },
        "budgets_checked": {
            "virtual_list_max_mounted_le_27": max_mounted <= 27,
            "animations_1k_active_at_frame_600": anim_active_end == 1000,
            "incremental_zero_unrelated_relayout": total_layout_recomputes == 0,
            "incremental_p95_lt_4ms": inc_p95 < 4.0,
            "animations_p95_lt_2ms": anim_p95 < 2.0,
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
    // Byte-Heuristic Proxy Report (`AI-02`, `P2.12`): honestly labeled proxy units +
    // real applied local patches via `DocumentStore::apply_patch_aul`.
    // -------------------------------------------------------------------------
    let v02_dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/axiom-ui/fixtures/v02");
    let mut fixture_rows = Vec::new();
    for stem in ["editor", "dashboard", "game"] {
        let aul = std::fs::read_to_string(v02_dir.join(format!("{stem}.aul"))).unwrap();
        let (_, compiled) = compile_aul(stem, &aul, &catalog).unwrap();
        let compact_json = serde_json::to_string(&compiled.root).unwrap();
        let aul_units = byte_heuristic_proxy_units(&aul);
        let json_units = byte_heuristic_proxy_units(&compact_json);
        let pct_saved = (1.0 - aul_units as f64 / json_units as f64) * 100.0;
        fixture_rows.push(json!({
            "fixture": stem,
            "aul_bytes": aul.len(),
            "compact_json_bytes": compact_json.len(),
            "aul_proxy_units": aul_units,
            "compact_json_proxy_units": json_units,
            "proxy_unit_reduction_pct": (pct_saved * 10.0).round() / 10.0,
        }));
    }

    let mut scaling_rows = Vec::new();
    for n in [10usize, 100, 1000, 10_000] {
        let mut aul = String::from("use Studio\nWindow #root:\n");
        for i in 0..n {
            aul.push_str(&format!("  Text #n{i} \"Item {i}\" w=120\n"));
        }
        let target_id = format!("n{}", n / 2);
        let patch = format!("patch document rev=0:\n  set #{target_id} w=240\n");
        // Actually compile & apply the local patch via DocumentStore (`P2.12`)
        let mut store =
            DocumentStore::from_aul(format!("scale_{n}"), &aul, catalog.clone()).unwrap();
        let receipt = store.apply_patch_aul(&patch).unwrap();
        assert_eq!(receipt.to_rev, 1);
        scaling_rows.push(json!({
            "nodes": n,
            "applied_revision": receipt.to_rev,
            "full_aul_bytes": aul.len(),
            "local_patch_bytes": patch.len(),
            "full_aul_proxy_units": byte_heuristic_proxy_units(&aul),
            "local_patch_proxy_units": byte_heuristic_proxy_units(&patch),
        }));
    }

    let token_report = json!({
        "metric": "byte_heuristic_proxy_v1",
        "is_real_bpe_tokenizer": false,
        "disclaimer": "Local byte/identifier heuristic proxy counts (NOT an LLM BPE tokenizer) plus verified DocumentStore::apply_patch_aul execution; AI-02 remains Partial-native until a pinned BPE tokenizer and matched cold/warm external LLM task trials are measured.",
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
