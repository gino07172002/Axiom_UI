//! M7 Conformance Suite (`INT-01`): Axiom Game Engine `ui.document` v1/v2 lowering,
//! `RuntimeCommandBus`, `observe.ui_layout` projection, `egui` coexistence/fallback contract,
//! Axiom Editor `layout.rs` Spec v1 round-trip, real `D:\rust_learn\content\*` verification,
//! and native `wgpu 24` GPU rendering of a lowered Axiom `ui.document` scene.

use axiom_ui_authoring::{AiInspector, DocumentStore, NodeQuery};
use axiom_ui_axiom_adapter::{
    lower_to_author_document, lower_to_display_list, round_trip_editor_dock_spec_v1,
    select_backend, DocLength, PanelLayout, Region, RuntimeCommand, RuntimeCommandBus, Scalar,
    UiBackendMode, UiDocument, UiRuntimeSnapshot, UploadedTextureInfo, AXIOM_EDITOR_DOCK_TABS,
};
use axiom_ui_core::{
    Catalog, Color, ColorProfile, DisplayCmd, DisplayList, GradientStop, LinearGradient, PaintFill,
    Rect, ResourceHandle, Shape,
};
use axiom_ui_render::{wgpu, AxiomWgpuRenderer, FontSystem, HeadlessGpuContext};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

/// Self-contained v2 `ui.document` fixture modeled directly after `axiom-town/world.json`
/// (ensures deterministic CI execution even without `D:\rust_learn`).
fn sample_axiom_town_v2_json() -> &'static str {
    r#"{
      "locale": "zh-TW",
      "images": {
        "dialog": "ui/dialog-frame.png",
        "tracker": "ui/tracker-frame.png",
        "btn_normal": "ui/button-normal.png"
      },
      "theme": {
        "frames": {
          "dialog": {"image": "dialog", "slice": [16, 16, 16, 16]},
          "tracker": {"image": "tracker", "slice": [12, 12, 12, 12]},
          "btn_normal": {"image": "btn_normal", "slice": [10, 10, 10, 10]}
        },
        "panel": {
          "dialog": {"padding": 22, "frame": "dialog"},
          "tracker": {"padding": 16, "frame": "tracker"},
          "hud": {"fill": [12, 16, 24, 205], "corner": 8, "padding": 10}
        },
        "text": {
          "tracker_title": {"size": 17, "color": [102, 245, 205, 255]},
          "speaker": {"size": 20, "color": [233, 196, 120, 255], "shadow": [0, 0, 0, 170]},
          "dialog_line": {"size": 17, "color": [236, 232, 222, 255]}
        },
        "button": {
          "emote": {
            "size": 14,
            "padding": 8,
            "normal": {"frame": "btn_normal", "text": [243, 230, 200, 255]},
            "hover": {"text": [255, 244, 214, 255]},
            "pressed": {"text": [255, 255, 255, 255]},
            "disabled": {"text": [150, 140, 130, 255]}
          }
        },
        "reference": [1280, 720]
      },
      "classes": {
        "title": "tracker_title",
        "speaker": "speaker",
        "line": "dialog_line",
        "choices": "emote",
        "pause_title": "speaker",
        "pause_resume": "emote",
        "pause_en": "emote"
      },
      "pages": {
        "pause": {"panels": ["pause_menu"], "pause": true, "escape": true}
      },
      "templates": {
        "emote_button": {
          "params": ["name"],
          "widgets": [{
            "kind": "button",
            "id": "emote_{name}",
            "text": "e_{name}",
            "command": {"kind": "emit", "event": "emote_{name}"}
          }],
          "classes": {"emote_{name}": "emote"}
        }
      },
      "uses": [{
        "id": "emote_buttons",
        "template": "emote_button",
        "into": "emotes",
        "instances": [
          {"name": "wave"}, {"name": "bow"}, {"name": "dance"},
          {"name": "cheer"}, {"name": "pose"}, {"name": "think"}
        ]
      }],
      "panels": [
        {"id": "tracker", "anchor": "top_left", "offset": [16, 14], "width": 320, "style": "tracker", "gap": 6,
         "children": ["title", "quest", "coins_row", "affection"]},
        {"id": "coins_row", "anchor": "top_left", "layout": "row", "gap": 8, "children": ["coins_label", "coins"]},
        {"id": "prompt_bar", "anchor": "top", "offset": [0, 14], "style": "hud", "children": ["prompt"]},
        {"id": "dialog", "anchor": "bottom", "offset": [0, -18], "width": 860, "style": "dialog", "gap": 8,
         "children": ["speaker", "line", "choices"]},
        {"id": "emotes", "anchor": "right", "offset": [-16, -40], "style": "hud", "layout": "grid", "columns": 3, "gap": 8, "children": []},
        {"id": "pause_menu", "anchor": "center", "width": 340, "style": "dialog", "gap": 10,
         "children": ["pause_title", "pause_resume", "pause_en"]}
      ],
      "catalogs": {
        "zh-TW": {
          "title": "AXIOM TOWN · 中央廣場",
          "quest_find": "任務：在噴泉附近找露米的髮夾",
          "coins_label": "硬幣",
          "prompt_talk": "[E] 與露米交談",
          "lumi": "露米",
          "lumi_hello": "嗨！今天的廣場好熱鬧呢。要一起做點什麼嗎？",
          "lumi_chat": "聊聊天",
          "lumi_dance": "一起跳舞",
          "lumi_quest": "妳看起來在找東西？",
          "e_wave": "1 揮手", "e_bow": "2 鞠躬", "e_dance": "3 跳舞",
          "e_cheer": "4 歡呼", "e_pose": "5 比 YA", "e_think": "6 思考",
          "pause_title": "暫停", "pause_resume": "繼續遊戲", "pause_en": "English"
        },
        "en": {
          "title": "AXIOM TOWN · Central Plaza",
          "quest_find": "Quest: find Lumi's hair clip near the fountain",
          "coins_label": "Coins",
          "prompt_talk": "[E] Talk to Lumi",
          "lumi": "Lumi",
          "lumi_hello": "Hi! The plaza is lively today. Want to do something together?",
          "lumi_chat": "Chat",
          "lumi_dance": "Dance together",
          "lumi_quest": "Looking for something?",
          "e_wave": "1 Wave", "e_bow": "2 Bow", "e_dance": "3 Dance",
          "e_cheer": "4 Cheer", "e_pose": "5 Pose", "e_think": "6 Think",
          "pause_title": "PAUSED", "pause_resume": "Resume", "pause_en": "English"
        }
      },
      "widgets": [
        {"kind": "text", "id": "title", "binding": {"kind": "key", "id": "title"}},
        {"kind": "text", "id": "quest", "binding": {"kind": "localized_variable", "id": "quest"}},
        {"kind": "text", "id": "prompt", "binding": {"kind": "prompt"}},
        {"kind": "text", "id": "coins_label", "binding": {"kind": "key", "id": "coins_label"}},
        {"kind": "text", "id": "coins", "binding": {"kind": "variable", "id": "coins"}},
        {"kind": "progress", "id": "affection", "variable": "affection", "max": 100},
        {"kind": "text", "id": "speaker", "binding": {"kind": "speaker"}},
        {"kind": "text", "id": "line", "binding": {"kind": "line"}},
        {"kind": "choices", "id": "choices"},
        {"kind": "text", "id": "pause_title", "binding": {"kind": "key", "id": "pause_title"}},
        {"kind": "button", "id": "pause_resume", "text": "pause_resume", "command": {"kind": "close", "page": "pause"}},
        {"kind": "button", "id": "pause_en", "text": "pause_en", "command": {"kind": "locale", "locale": "en"}},
        {"kind": "slider", "id": "master_vol", "text": "coins_label", "min": 0.0, "max": 1.0, "step": 0.05,
         "command": {"kind": "setting", "key": "audio.master"}}
      ]
    }"#
}

fn make_ornate_nine_slice_rgba(
    size: u32,
    border: [u8; 4],
    inner_border: [u8; 4],
    fill: [u8; 4],
) -> Vec<u8> {
    let mut buf = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let d = x.min(y).min(size - 1 - x).min(size - 1 - y);
            let corner_cut = (x < 3 && y < 3)
                || (x >= size - 3 && y < 3)
                || (x < 3 && y >= size - 3)
                || (x >= size - 3 && y >= size - 3);
            let col = if corner_cut {
                [0, 0, 0, 0]
            } else if d < 3 {
                border
            } else if d < 6 {
                inner_border
            } else {
                // subtle vertical sheen across interior
                let t = y as f32 / size as f32;
                let lift = ((1.0 - t) * 14.0) as u8;
                [
                    fill[0].saturating_add(lift),
                    fill[1].saturating_add(lift),
                    fill[2].saturating_add(lift),
                    fill[3],
                ]
            };
            let idx = ((y * size + x) * 4) as usize;
            buf[idx..idx + 4].copy_from_slice(&col);
        }
    }
    buf
}

#[test]
fn int01_uidoc_v2_templates_commands_pages_and_ai_inspect_parity() {
    let doc: UiDocument = serde_json::from_str(sample_axiom_town_v2_json()).unwrap();
    let expanded = doc.expand_templates().unwrap();
    expanded.validate_expanded().unwrap();

    // 13 authored widgets + 6 expanded emote_button instances = 19 widgets
    assert_eq!(expanded.widgets.len(), 19);
    let emotes_panel = expanded.panels.iter().find(|p| p.id == "emotes").unwrap();
    assert_eq!(emotes_panel.children.len(), 6);
    assert_eq!(emotes_panel.children[0], "emote_wave");
    assert_eq!(emotes_panel.children[5], "emote_think");

    let mut snap = UiRuntimeSnapshot::for_document(&doc);
    snap.variables
        .insert("quest".into(), Scalar::Text("quest_find".into()));
    snap.variables.insert("coins".into(), Scalar::Int(42));
    snap.variables
        .insert("affection".into(), Scalar::Number(78.0));
    snap.prompt = Some("prompt_talk".into());
    snap.speaker = "lumi".into();
    snap.line = "lumi_hello".into();
    snap.choices = vec![
        ("chat".into(), "lumi_chat".into()),
        ("dance".into(), "lumi_dance".into()),
        ("quest".into(), "lumi_quest".into()),
    ];

    // Canonical AuthorDocument lowering preserves Axiom IDs so AI inspector works directly
    let author_doc = lower_to_author_document(&doc, &snap, "axiom-town").unwrap();
    let store = DocumentStore::from_document(author_doc, Catalog::standard()).unwrap();
    let inspector = AiInspector::new(&store);
    let tree_view = inspector.tree(4, 64, 0);
    assert!(tree_view.total_matching >= 20);
    let found = inspector.find(&NodeQuery {
        kind: Some("Button".into()),
        class: Some("emote".into()),
        id_prefix: Some("emote_".into()),
        limit: 16,
        max_work: None,
    });
    assert_eq!(
        found.len(),
        6,
        "all 6 expanded emote buttons inspectable by AI"
    );

    // RuntimeCommandBus: atomic Batch, Locale switch, Open/Close pages, Slide -> Setting
    let mut bus = RuntimeCommandBus::new();
    // Invalid batch (second command references unknown page) must fail atomically with NO mutation
    let err = bus.execute(
        &expanded,
        &mut snap,
        RuntimeCommand::Batch {
            commands: vec![
                RuntimeCommand::Locale {
                    locale: "en".into(),
                },
                RuntimeCommand::Open {
                    page: "nonexistent_page".into(),
                },
            ],
        },
    );
    assert!(err.is_err());
    assert_eq!(
        snap.locale, "zh-TW",
        "atomic batch rollback preserved locale"
    );
    assert!(snap.open_pages.is_empty());

    // Valid open page + locale + slider setting
    bus.execute(
        &expanded,
        &mut snap,
        RuntimeCommand::Open {
            page: "pause".into(),
        },
    )
    .unwrap();
    assert_eq!(snap.open_pages, vec!["pause"]);

    let (_dl_paused, obs_paused) =
        lower_to_display_list(&doc, &snap, [1280.0, 720.0], &BTreeMap::new()).unwrap();
    assert!(
        obs_paused.has_panel("pause_menu"),
        "pause page panel visible while open"
    );

    bus.execute(&expanded, &mut snap, RuntimeCommand::Close { page: None })
        .unwrap();
    assert!(snap.open_pages.is_empty());
    let (_dl_closed, obs_closed) =
        lower_to_display_list(&doc, &snap, [1280.0, 720.0], &BTreeMap::new()).unwrap();
    assert!(
        !obs_closed.has_panel("pause_menu"),
        "pause page panel hidden once closed"
    );

    bus.execute(
        &expanded,
        &mut snap,
        RuntimeCommand::Slide {
            widget: "master_vol".into(),
            value: 0.73,
        },
    )
    .unwrap();
    assert!((snap.slider_values["master_vol"] - 0.75).abs() < 1e-6);
    assert_eq!(snap.settings["audio.master"], json!(0.75));
}

#[test]
fn int01_observe_ui_layout_overlap_and_offscreen_diagnostics() {
    let mut doc: UiDocument = serde_json::from_str(sample_axiom_town_v2_json()).unwrap();
    // Intentionally push `tracker` partially offscreen and overlap `prompt_bar` with `tracker`
    doc.panels[0].offset = [-20.0, 10.0];
    doc.panels[2].anchor = Region::TopLeft;
    doc.panels[2].offset = [10.0, 10.0];
    doc.panels[2].width = Some(DocLength::Px(200.0));
    doc.panels[2].layout = PanelLayout::Column;

    let mut snap = UiRuntimeSnapshot::for_document(&doc);
    snap.prompt = Some("prompt_talk".into());
    snap.variables
        .insert("quest".into(), Scalar::Text("quest_find".into()));

    let (_dl, obs) = lower_to_display_list(&doc, &snap, [1280.0, 720.0], &BTreeMap::new()).unwrap();
    assert!(
        obs.diagnostics.iter().any(|d| d.code() == "ui_offscreen"),
        "offscreen panel must trigger ui_offscreen diagnostic"
    );
    assert!(
        obs.diagnostics.iter().any(|d| d.code() == "ui_overlap"),
        "overlapping root panels must trigger ui_overlap diagnostic"
    );
}

#[test]
fn int01_egui_coexistence_fallback_and_editor_dock_spec_v1_roundtrip() {
    let doc: UiDocument = serde_json::from_str(sample_axiom_town_v2_json()).unwrap();

    // Default preserves egui
    assert_eq!(UiBackendMode::default(), UiBackendMode::EguiLegacy);

    // Requesting AxiomFull without explicit human visual sign-off MUST preserve egui fallback!
    let dec_unapproved = select_backend(UiBackendMode::AxiomFull, &doc, false, false);
    assert!(dec_unapproved.fell_back_to_egui);
    assert!(matches!(
        dec_unapproved.effective,
        UiBackendMode::AxiomHybrid {
            ui_document_native: true,
            editor_chrome_egui: true,
            ..
        }
    ));

    // With legacy plugin draw_ui present, even post-approval keeps egui overlay alive for plugin
    let dec_plugin = select_backend(UiBackendMode::AxiomFull, &doc, true, true);
    assert!(dec_plugin.fell_back_to_egui);
    assert!(matches!(
        dec_plugin.effective,
        UiBackendMode::AxiomHybrid {
            legacy_draw_ui_egui: true,
            ..
        }
    ));

    // Only when approved and no legacy draw_ui remains does AxiomFull activate
    let dec_full = select_backend(UiBackendMode::AxiomFull, &doc, false, true);
    assert!(!dec_full.fell_back_to_egui);
    assert_eq!(dec_full.effective, UiBackendMode::AxiomFull);

    // Round-trip Axiom Editor layout.rs Spec v1 JSON containing all 21 built-in Axiom dock tabs
    let axiom_editor_spec = json!({
        "v": 1,
        "main": {
            "split": "h",
            "fraction": 0.2,
            "a": {"tabs": ["hierarchy", "assets"], "active": 0},
            "b": {
                "split": "h",
                "fraction": 0.72,
                "a": {
                    "split": "v",
                    "fraction": 0.68,
                    "a": {"tabs": ["scene", "game", "ui_editor", "animation", "vfx"], "active": 0},
                    "b": {"tabs": ["changes", "proposals", "history", "problems", "scenarios", "graphs", "agent", "console", "profiler", "trace", "input_map", "localization"], "active": 7}
                },
                "b": {"tabs": ["inspector"], "active": 0}
            }
        },
        "windows": [
            {"rect": [300.0, 50.0, 400.0, 560.0], "node": {"tabs": ["world"], "active": 0}}
        ]
    });
    let spec_str = serde_json::to_string(&axiom_editor_spec).unwrap();
    let rt = round_trip_editor_dock_spec_v1(&spec_str).unwrap();
    for tab in AXIOM_EDITOR_DOCK_TABS {
        assert!(
            rt.contains(&format!("\"{tab}\"")),
            "round-tripped Spec v1 JSON lost Axiom Editor dock tab '{tab}'"
        );
    }
}

#[test]
fn int01_real_axiom_content_packs_and_wgpu_render_evidence() {
    // 1. If D:\rust_learn\content exists locally, parse, expand, validate & lower EVERY real pack!
    let content_root = Path::new(r"D:\rust_learn\content");
    let mut real_packs_verified = 0usize;
    let mut real_axiom_town_doc: Option<UiDocument> = None;

    if content_root.exists() {
        for pack in [
            "adv",
            "animation",
            "animator-lab",
            "axiom-town",
            "character-lab",
            "duet-lab",
            "rts",
            "rts-bench",
            "street",
            "style-lab",
        ] {
            let world_path = content_root.join(pack).join("world.json");
            if !world_path.exists() {
                continue;
            }
            let text = std::fs::read_to_string(&world_path).unwrap();
            let doc = UiDocument::from_world_json(&text)
                .unwrap_or_else(|e| panic!("failed parsing ui.document in {pack}: {e}"));
            let expanded = doc
                .expand_templates()
                .unwrap_or_else(|e| panic!("failed expanding templates in {pack}: {e}"));
            expanded
                .validate_expanded()
                .unwrap_or_else(|e| panic!("failed validating {pack}: {e}"));

            let snap = UiRuntimeSnapshot::for_document(&expanded);
            let (dl, _obs) = lower_to_display_list(&doc, &snap, [1280.0, 720.0], &BTreeMap::new())
                .unwrap_or_else(|e| panic!("failed lowering {pack} to DisplayList: {e}"));
            dl.validate().unwrap();
            if pack == "axiom-town" {
                real_axiom_town_doc = Some(doc);
            }
            real_packs_verified += 1;
        }
        assert_eq!(
            real_packs_verified, 10,
            "expected to verify ALL 10 real Axiom content packs when D:\\rust_learn is present, got {real_packs_verified}"
        );
    }

    // 2. Render lowered `axiom-town` v2 ui.document (real pack when present, else self-contained fixture)
    //    on real hardware `wgpu 24` with genuine uploaded 9-slice frame textures!
    let doc = real_axiom_town_doc
        .unwrap_or_else(|| serde_json::from_str(sample_axiom_town_v2_json()).unwrap());
    let mut snap = UiRuntimeSnapshot::for_document(&doc);
    snap.locale = "zh-TW".into();
    snap.variables
        .insert("quest".into(), Scalar::Text("quest_find".into()));
    snap.variables.insert("coins".into(), Scalar::Int(42));
    snap.variables
        .insert("affection".into(), Scalar::Number(76.0));
    snap.prompt = Some("hub".into());
    snap.speaker = "lumi".into();
    snap.line = "lumi_hello".into();
    snap.choices = vec![
        ("chat".into(), "lumi_chat".into()),
        ("dance".into(), "lumi_dance".into()),
        ("quest".into(), "lumi_quest".into()),
    ];

    let gpu_ctx = HeadlessGpuContext::new().expect("wgpu adapter");
    let mut gpu = AxiomWgpuRenderer::new(
        &gpu_ctx.device,
        &gpu_ctx.queue,
        wgpu::TextureFormat::Rgba8Unorm,
    );

    // Upload real PNG textures from D:\rust_learn\content\axiom-town\ui\* when present,
    // falling back to procedural 9-slice frames only in standalone CI without D:\rust_learn (`P2.10`).
    let town_dir = content_root.join("axiom-town");
    let mut textures = BTreeMap::new();
    let mut next_tex_id = 701u32;
    let mut loaded_real_pngs = 0usize;
    for (img_key, rel_path) in &doc.images {
        let full = town_dir.join(rel_path);
        if full.exists() {
            if let Ok(cpu_img) = axiom_ui_render::CpuImage::load_png(&full) {
                let h = ResourceHandle::new(next_tex_id, 1);
                next_tex_id += 1;
                gpu.upload_rgba_texture(
                    &gpu_ctx.device,
                    &gpu_ctx.queue,
                    h,
                    cpu_img.width,
                    cpu_img.height,
                    &cpu_img.rgba,
                );
                textures.insert(
                    img_key.clone(),
                    UploadedTextureInfo {
                        handle: h,
                        width: cpu_img.width as f32,
                        height: cpu_img.height as f32,
                    },
                );
                loaded_real_pngs += 1;
            }
        }
    }
    if loaded_real_pngs == 0 {
        let h_dialog = ResourceHandle::new(701, 1);
        let h_tracker = ResourceHandle::new(702, 1);
        let h_btn = ResourceHandle::new(703, 1);

        let dialog_rgba = make_ornate_nine_slice_rgba(
            96,
            [214, 178, 108, 255],
            [92, 74, 48, 255],
            [20, 24, 34, 232],
        );
        let tracker_rgba = make_ornate_nine_slice_rgba(
            64,
            [88, 206, 184, 255],
            [36, 86, 88, 255],
            [14, 22, 30, 224],
        );
        let btn_rgba = make_ornate_nine_slice_rgba(
            48,
            [182, 148, 92, 255],
            [72, 60, 44, 255],
            [36, 42, 56, 238],
        );
        gpu.upload_rgba_texture(
            &gpu_ctx.device,
            &gpu_ctx.queue,
            h_dialog,
            96,
            96,
            &dialog_rgba,
        );
        gpu.upload_rgba_texture(
            &gpu_ctx.device,
            &gpu_ctx.queue,
            h_tracker,
            64,
            64,
            &tracker_rgba,
        );
        gpu.upload_rgba_texture(&gpu_ctx.device, &gpu_ctx.queue, h_btn, 48, 48, &btn_rgba);

        textures.insert(
            "dialog".into(),
            UploadedTextureInfo {
                handle: h_dialog,
                width: 96.0,
                height: 96.0,
            },
        );
        textures.insert(
            "tracker".into(),
            UploadedTextureInfo {
                handle: h_tracker,
                width: 64.0,
                height: 64.0,
            },
        );
        textures.insert(
            "btn_normal".into(),
            UploadedTextureInfo {
                handle: h_btn,
                width: 48.0,
                height: 48.0,
            },
        );
    }

    let (ui_dl, obs) = lower_to_display_list(&doc, &snap, [1280.0, 720.0], &textures).unwrap();
    assert!(
        obs.diagnostics.is_empty(),
        "clean axiom-town layout should have zero overlap/offscreen diagnostics, got: {:?}",
        obs.diagnostics
    );

    // Compose over a simulated 3D town sky + twilight plaza backdrop (proving LoadOp::Load HUD layering)
    let mut scene_dl = DisplayList::new(1280.0, 720.0, ColorProfile::SrgbCompatibility);
    scene_dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::Rect {
            x: 0.0,
            y: 0.0,
            w: 1280.0,
            h: 420.0,
            radius: 0.0,
        },
        fill: Some(PaintFill::LinearGradient {
            rect: Rect::new(0.0, 0.0, 1280.0, 420.0),
            gradient: LinearGradient {
                angle_deg: 180.0,
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: Color::rgba(24, 38, 66, 255),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Color::rgba(62, 92, 126, 255),
                    },
                ],
            },
        }),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    scene_dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::Rect {
            x: 0.0,
            y: 420.0,
            w: 1280.0,
            h: 300.0,
            radius: 0.0,
        },
        fill: Some(PaintFill::LinearGradient {
            rect: Rect::new(0.0, 420.0, 1280.0, 300.0),
            gradient: LinearGradient {
                angle_deg: 180.0,
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: Color::rgba(46, 56, 68, 255),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Color::rgba(22, 26, 34, 255),
                    },
                ],
            },
        }),
        stroke: None,
        shadow: None,
        antialias: false,
    });
    // Glowing plaza fountain silhouette in background center
    scene_dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::Circle {
            x: 640.0,
            y: 340.0,
            r: 95.0,
        },
        fill: Some(PaintFill::Solid(Color::rgba(94, 188, 214, 70))),
        stroke: None,
        shadow: None,
        antialias: true,
    });
    for cmd in ui_dl.commands {
        scene_dl.push(cmd);
    }

    let fonts = FontSystem::with_system_defaults();
    let (img, stats) = gpu
        .render_offscreen_readback(&gpu_ctx, &scene_dl, &fonts, 1.0, None)
        .expect("wgpu render axiom-town ui.document");
    assert!(stats.draw_calls > 0 && stats.triangles > 0);

    if std::env::var_os("AXIOM_UI_UPDATE_GOLDENS").is_some() {
        let out_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/evidence/m7");
        std::fs::create_dir_all(&out_dir).unwrap();
        img.save_png(&out_dir.join("m7_axiom_uidoc_gpu.png"))
            .expect("save m7_axiom_uidoc_gpu.png");
    }
    println!(
        "M7 verified {real_packs_verified} real Axiom content packs ({loaded_real_pngs} real PNG textures); rendered 1280x720 GPU HUD ({} draw calls, {} tris)",
        stats.draw_calls, stats.triangles
    );
}

#[test]
fn codex_batch5_host_commands_observe_wire_format_template_strictness_and_null_main_dock() {
    use axiom_ui_axiom_adapter::{
        HostCommandContext, UiEffect, UiEffectKind, UiLayoutDiagnostic, UiTrigger,
    };

    // -------------------------------------------------------------------------
    // P1.13: Host command authority, integer slider snapping + Call/arg injection,
    //        and unified select_backend validation (including AxiomFull & effects fallback)
    // -------------------------------------------------------------------------
    let mut doc: UiDocument = serde_json::from_str(sample_axiom_town_v2_json()).unwrap();
    // Add an integer-variable slider that also triggers a capability Call with arg injection
    doc.widgets.push(axiom_ui_axiom_adapter::Widget::Slider {
        id: "difficulty_slider".into(),
        text: "coins_label".into(),
        min: 1.0,
        max: 5.0,
        step: Some(0.5),
        variable: Some("difficulty".into()),
        value: Some(2.0),
        command: Some(RuntimeCommand::Call {
            capability: "game".into(),
            action: "set_difficulty".into(),
            args: json!({"source": "hud"}),
        }),
        arg: Some("level".into()),
        when: Default::default(),
    });
    let expanded = doc.expand_templates().unwrap();

    let mut snap = UiRuntimeSnapshot::for_document(&expanded);
    snap.variables.insert("difficulty".into(), Scalar::Int(2));
    let mut host = HostCommandContext::default();
    host.capabilities
        .insert(("game".into(), "set_difficulty".into()));
    host.active_node = Some("plaza_lumi".into());
    host.active_choices.insert("chat".into());
    host.event_schemas
        .insert("emote_wave".into(), vec!["intensity".into()]);
    host.integer_variables.insert("difficulty".into());

    let mut bus = RuntimeCommandBus::new();
    // Unregistered Call rejected
    assert!(bus
        .execute_with_host(
            &expanded,
            &mut snap,
            &host,
            RuntimeCommand::Call {
                capability: "unknown_cap".into(),
                action: "hack".into(),
                args: json!({}),
            }
        )
        .is_err());
    // Inactive narrative choice rejected
    assert!(bus
        .execute_with_host(
            &expanded,
            &mut snap,
            &host,
            RuntimeCommand::Choose {
                node: "plaza_lumi".into(),
                choice: "nonexistent_branch".into()
            }
        )
        .is_err());
    // Wrong active narrative node rejected
    assert!(bus
        .execute_with_host(
            &expanded,
            &mut snap,
            &host,
            RuntimeCommand::Choose {
                node: "wrong_node".into(),
                choice: "chat".into()
            }
        )
        .is_err());
    // Emit missing required schema field rejected
    assert!(bus
        .execute_with_host(
            &expanded,
            &mut snap,
            &host,
            RuntimeCommand::Emit {
                event: "emote_wave".into(),
                fields: BTreeMap::new(),
            }
        )
        .is_err());
    // Integer slider snaps 3.4 -> 3.5 (step) -> 4 (integer round!), stores Scalar::Int(4),
    // AND injects `level: 4` into the triggered `game.set_difficulty` Call command!
    let dispatched = bus
        .execute_with_host(
            &expanded,
            &mut snap,
            &host,
            RuntimeCommand::Slide {
                widget: "difficulty_slider".into(),
                value: 3.4,
            },
        )
        .unwrap();
    assert_eq!(snap.variables["difficulty"], Scalar::Int(4));
    assert_eq!(
        dispatched[0].triggered_command.as_deref(),
        Some(&RuntimeCommand::Call {
            capability: "game".into(),
            action: "set_difficulty".into(),
            args: json!({"source": "hud", "level": 4}),
        })
    );

    // Unified select_backend fallback for AxiomFull when doc has invalid template or unsupported effects
    let mut doc_with_effects = doc.clone();
    doc_with_effects.effects.push(UiEffect {
        id: "fx_tracker_in".into(),
        widget: "title".into(),
        kind: UiEffectKind::FadeIn,
        on: Some(UiTrigger::Show),
        event: None,
        when: Default::default(),
        ticks: Some(20),
        ease: None,
        direction: None,
        amount: None,
        from: None,
    });
    let dec_eff = select_backend(UiBackendMode::AxiomFull, &doc_with_effects, false, true);
    assert!(dec_eff.fell_back_to_egui);
    assert_eq!(dec_eff.effective, UiBackendMode::EguiLegacy);

    let mut invalid_doc = doc.clone();
    invalid_doc
        .pages
        .get_mut("pause")
        .unwrap()
        .panels
        .push("no_such_panel".into());
    let dec_bad = select_backend(UiBackendMode::AxiomFull, &invalid_doc, false, true);
    assert!(dec_bad.fell_back_to_egui);
    assert_eq!(dec_bad.effective, UiBackendMode::EguiLegacy);

    // -------------------------------------------------------------------------
    // P1.14: Exact Axiom Engine `observe.ui_layout` wire JSON format!
    // -------------------------------------------------------------------------
    let mut wire_doc: UiDocument = serde_json::from_str(sample_axiom_town_v2_json()).unwrap();
    wire_doc.panels[0].offset = [-25.0, 10.0]; // pushes tracker + its child widgets offscreen
    let mut wire_snap = UiRuntimeSnapshot::for_document(&wire_doc);
    wire_snap
        .variables
        .insert("quest".into(), Scalar::Text("quest_find".into()));
    let (_dl, obs) =
        lower_to_display_list(&wire_doc, &wire_snap, [1280.0, 720.0], &BTreeMap::new()).unwrap();
    let v = serde_json::to_value(&obs).unwrap();
    assert_eq!(v["screen"], json!([1280.0, 720.0]));
    assert!(v["scale"].is_number());
    assert!(v["regions"].is_array());
    assert!(v["panels"].is_array());
    assert!(v["widgets"].is_array());
    // Nested panel `coins_row` must carry `"parent": "tracker"` just like bound_ui.rs:1701!
    let coins_row_panel = v["panels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "coins_row")
        .expect("nested panel coins_row present");
    assert_eq!(coins_row_panel["parent"], json!("tracker"));
    // Diagnostics use exact engine shape: {code:"ui_offscreen", id:"widget:...", rect:[...]}
    assert!(obs.diagnostics.iter().any(|d| matches!(
        d,
        UiLayoutDiagnostic::UiOffscreen { id, .. } if id.starts_with("widget:")
    )));
    let first_diag = &v["diagnostics"][0];
    assert_eq!(first_diag["code"], json!("ui_offscreen"));
    assert!(first_diag["id"].is_string() && first_diag["rect"].is_array());

    // -------------------------------------------------------------------------
    // P2.9: Floating-only Axiom Editor workspace (`"main": null`) round-trips losslessly!
    // -------------------------------------------------------------------------
    let floating_only_spec = json!({
        "v": 1,
        "main": null,
        "windows": [
            {"rect": [120.0, 80.0, 420.0, 560.0], "node": {"tabs": ["inspector", "world"], "active": 1}}
        ]
    });
    let rt = round_trip_editor_dock_spec_v1(&serde_json::to_string(&floating_only_spec).unwrap())
        .unwrap();
    let rt_val: serde_json::Value = serde_json::from_str(&rt).unwrap();
    assert!(rt_val["main"].is_null());
    assert_eq!(rt_val["windows"][0]["node"]["active"], json!(1));

    // -------------------------------------------------------------------------
    // P2.10: Strict `ui_template.rs` parity (reserved 'i', extra param, invalid value chars)
    // -------------------------------------------------------------------------
    let mut bad_tpl_i: UiDocument = serde_json::from_str(sample_axiom_town_v2_json()).unwrap();
    bad_tpl_i
        .templates
        .get_mut("emote_button")
        .unwrap()
        .params
        .push("i".into());
    assert!(bad_tpl_i.expand_templates().is_err());

    let mut bad_extra_param: UiDocument =
        serde_json::from_str(sample_axiom_town_v2_json()).unwrap();
    bad_extra_param.uses[0].instances[0].insert("undeclared".into(), "x".into());
    assert!(bad_extra_param.expand_templates().is_err());

    // Regression: integer slider with no integer in [min, max] (e.g. [0.2, 0.8]) must fail
    // validation cleanly instead of panicking inside clamp(min.ceil(), max.floor())!
    let mut bad_int_doc = expanded.clone();
    bad_int_doc
        .widgets
        .push(axiom_ui_axiom_adapter::Widget::Slider {
            id: "empty_int_range".into(),
            text: "coins_label".into(),
            min: 0.2,
            max: 0.8,
            step: None,
            variable: Some("difficulty".into()),
            value: Some(0.5),
            command: None,
            arg: None,
            when: Default::default(),
        });
    assert!(bus
        .execute_with_host(
            &bad_int_doc,
            &mut snap,
            &host,
            RuntimeCommand::Slide {
                widget: "empty_int_range".into(),
                value: 0.5,
            }
        )
        .is_err());

    let mut bad_val_chars: UiDocument = serde_json::from_str(sample_axiom_town_v2_json()).unwrap();
    bad_val_chars.uses[0].instances[0].insert("name".into(), "bad space!".into());
    assert!(bad_val_chars.expand_templates().is_err());
}
