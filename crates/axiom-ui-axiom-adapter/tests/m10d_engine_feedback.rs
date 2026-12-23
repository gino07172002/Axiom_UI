use axiom_ui_axiom_adapter::{
    eval_condition, CompiledUiDocument, Condition, DocLength, LoweringOptions, Operand,
    PanelLayout, Region, RuntimeCommand, Scalar, TextBinding, TextStyle, UiDocument, UiPage,
    UiPanel, UiRuntimeSnapshot, Widget,
};
use axiom_ui_core::{DisplayCmd, TextMeasurer};
use axiom_ui_render::FontSystem;
use std::collections::BTreeMap;

fn count_glyph_containing(cmds: &[DisplayCmd], needle: &str) -> usize {
    let mut n = 0;
    for c in cmds {
        match c {
            DisplayCmd::DrawGlyphRun { text, .. } if text.contains(needle) => n += 1,
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => {
                n += count_glyph_containing(children, needle);
            }
            _ => {}
        }
    }
    n
}

/// `G-62` (E0): Window of ANY height (`1280×1` through `1280×400`) must lay out cleanly
/// without panicking in scrollbar thumb `.clamp(min, max)`.
#[test]
fn m10d_g62_window_of_any_height_1_to_400_lays_out_without_panic() {
    let mut catalogs = BTreeMap::new();
    let mut en = BTreeMap::new();
    en.insert("title".into(), "Case File".into());
    catalogs.insert("en".into(), en);
    let doc = UiDocument {
        session_controls: true,
        locale: "en".into(),
        catalogs,
        widgets: vec![
            Widget::Text {
                id: "line".into(),
                binding: TextBinding::Line {},
                when: Condition::Always {},
            },
            Widget::Choices {
                id: "choices".into(),
            },
        ],
        ..Default::default()
    };
    let compiled = CompiledUiDocument::compile(&doc).expect("compile");
    let snap = UiRuntimeSnapshot {
        locale: "en".into(),
        active_node: "n0".into(),
        line: "Pick a lead to investigate.".into(),
        choices: (0..16)
            .map(|i| (format!("c{i}"), format!("Choice #{i}")))
            .collect(),
        ..Default::default()
    };
    for h in [1u32, 2, 10, 25, 50, 86, 87, 88, 120, 200, 400] {
        let (dl, _obs) = compiled
            .lower(
                &snap,
                [1280.0, h as f32],
                &BTreeMap::new(),
                &LoweringOptions::default(),
            )
            .unwrap_or_else(|e| panic!("G-62 failed at height {h}: {e}"));
        dl.validate()
            .unwrap_or_else(|e| panic!("invalid DL at height {h}: {e}"));
    }
}

/// `G-56` (E2): Integer `Ge` comparison must use exact `i64` arithmetic beyond `2^53`.
#[test]
fn m10d_g56_exact_i64_condition_comparison() {
    let mut snap = UiRuntimeSnapshot::default();
    snap.variables
        .insert("big".into(), Scalar::Int(9_007_199_254_740_992)); // 2^53
    let cond_lt = Condition::Ge {
        left: Operand::Variable { id: "big".into() },
        right: Operand::Literal {
            value: Scalar::Int(9_007_199_254_740_993), // 2^53 + 1
        },
    };
    assert!(
        !eval_condition(&cond_lt, &snap),
        "G-56 failed: 9007199254740992 >= 9007199254740993 must be false (i64, not f64)"
    );
    let cond_eq = Condition::Ge {
        left: Operand::Variable { id: "big".into() },
        right: Operand::Literal {
            value: Scalar::Int(9_007_199_254_740_992),
        },
    };
    assert!(eval_condition(&cond_eq, &snap));
}

/// `G-58` (E1) + `G-61` (E5): Weight-aware text measurement keeps bold numbers/titles/buttons
/// on 1 line, and `FontSystem` caches measurement results across repeated `lower` passes.
#[test]
fn m10d_g58_and_g61_weighted_measurement_single_line_and_cache() {
    let fonts = FontSystem::with_system_defaults();
    for (sample, weight, size) in [
        ("150", 700u16, 18.0f32),
        ("10", 700, 18.0),
        ("邊境之戰", 700, 20.0),
        ("SAVE / 存檔", 600, 13.0),
        ("zh-TW", 600, 13.0),
    ] {
        let (mw, _mh) = fonts.measure_text_weighted(sample, "sans-serif", size, weight, None);
        let shaped = fonts.shape_text_styled(sample, "sans-serif", size, weight, Some(mw), 1.0);
        let single_line_h = (size * 1.32).ceil().max(size + 2.0);
        assert!(
            shaped.height <= single_line_h + 2.0,
            "G-58 failed: '{sample}' (weight={weight}) wrapped at measured width {mw} (shaped.height={} > {single_line_h})",
            shaped.height
        );
    }

    // Verify measurement cache populates on first lower and does NOT grow on identical re-lower (`G-61`)
    let mut styles = BTreeMap::new();
    styles.insert("num".into(), TextStyle::Heading);
    let doc = UiDocument {
        styles,
        widgets: vec![Widget::Text {
            id: "num".into(),
            binding: TextBinding::Variable {
                id: "minerals".into(),
            },
            when: Condition::Always {},
        }],
        regions: [("num".into(), Region::Top)].into_iter().collect(),
        ..Default::default()
    };
    let compiled = CompiledUiDocument::compile(&doc).expect("compile");
    let mut snap = UiRuntimeSnapshot::default();
    snap.variables.insert("minerals".into(), Scalar::Int(150));
    let opts = LoweringOptions {
        measurer: Some(&fonts),
        ..Default::default()
    };
    let _ = compiled
        .lower(&snap, [1280.0, 720.0], &BTreeMap::new(), &opts)
        .expect("lower 1");
    let c1 = fonts.measure_cache_len();
    assert!(
        c1 > 0,
        "G-61 failed: FontSystem measurement cache should populate"
    );
    let _ = compiled
        .lower(&snap, [1280.0, 720.0], &BTreeMap::new(), &opts)
        .expect("lower 2");
    assert_eq!(
        fonts.measure_cache_len(),
        c1,
        "G-61 failed: identical re-lower should hit measurement cache without growing entries"
    );
}

/// `G-59` (E3): Unplaced bottom document panel renders BELOW root panels, and an open modal page
/// ALWAYS stays on top even if a non-modal page appears after it in `open_pages`.
#[test]
fn m10d_g59_bottom_panel_below_root_panel_and_modal_always_topmost() {
    let mk_btn = |id: &str| Widget::Button {
        id: id.into(),
        text: id.into(),
        command: RuntimeCommand::Call {
            capability: "test".into(),
            action: id.into(),
            args: serde_json::json!({}),
        },
        when: Condition::Always {},
    };
    let mut pages = BTreeMap::new();
    pages.insert(
        "pause_modal".into(),
        UiPage {
            modal: true,
            escape: true,
            pause: true,
            panels: vec!["modal_p".into()],
        },
    );
    pages.insert(
        "after_non_modal".into(),
        UiPage {
            modal: false,
            escape: false,
            pause: false,
            panels: vec!["after_p".into()],
        },
    );
    let doc = UiDocument {
        panels: vec![
            UiPanel {
                id: "root_bottom_overlay".into(),
                anchor: Region::Bottom,
                offset: [0.0, -8.0],
                width: Some(DocLength::Px(300.0)),
                height: Some(DocLength::Px(80.0)),
                layout: PanelLayout::Column,
                columns: None,
                gap: None,
                z: Some(0),
                style: None,
                children: vec!["btn_root".into()],
            },
            UiPanel {
                id: "modal_p".into(),
                anchor: Region::Center,
                offset: [0.0, 0.0],
                width: Some(DocLength::Px(240.0)),
                height: Some(DocLength::Px(80.0)),
                layout: PanelLayout::Column,
                columns: None,
                gap: None,
                z: Some(0),
                style: None,
                children: vec!["btn_modal".into()],
            },
            UiPanel {
                id: "after_p".into(),
                anchor: Region::Center,
                offset: [0.0, 0.0],
                width: Some(DocLength::Px(240.0)),
                height: Some(DocLength::Px(80.0)),
                layout: PanelLayout::Column,
                columns: None,
                gap: None,
                z: Some(99),
                style: None,
                children: vec!["btn_after".into()],
            },
        ],
        pages,
        widgets: vec![
            mk_btn("btn_unplaced"),
            mk_btn("btn_root"),
            mk_btn("btn_modal"),
            mk_btn("btn_after"),
        ],
        ..Default::default()
    };
    let compiled = CompiledUiDocument::compile(&doc).expect("compile");

    // 1. Root panel draws AFTER (above) unplaced bottom document panel -> wins clicks!
    let (_dl1, obs1) = compiled
        .lower(
            &UiRuntimeSnapshot::default(),
            [1280.0, 720.0],
            &BTreeMap::new(),
            &LoweringOptions::default(),
        )
        .expect("lower 1");
    let root_idx = obs1
        .hit_targets
        .iter()
        .position(|t| t.id == "btn_root")
        .expect("btn_root");
    let unplaced_idx = obs1
        .hit_targets
        .iter()
        .position(|t| t.id == "btn_unplaced")
        .expect("btn_unplaced");
    assert!(
        root_idx > unplaced_idx,
        "G-59 failed: root panel button ({root_idx}) must render above unplaced bottom panel ({unplaced_idx})"
    );

    // 2. Modal page followed by a non-modal page in `open_pages` -> modal STILL wins clicks at center!
    let snap2 = UiRuntimeSnapshot {
        open_pages: vec!["pause_modal".into(), "after_non_modal".into()],
        ..Default::default()
    };
    let (_dl2, obs2) = compiled
        .lower(
            &snap2,
            [1280.0, 720.0],
            &BTreeMap::new(),
            &LoweringOptions::default(),
        )
        .expect("lower 2");
    let modal_idx = obs2
        .hit_targets
        .iter()
        .position(|t| t.id == "btn_modal")
        .expect("btn_modal");
    let after_idx = obs2
        .hit_targets
        .iter()
        .position(|t| t.id == "btn_after")
        .expect("btn_after");
    assert!(
        modal_idx > after_idx,
        "G-59 failed: modal button ({modal_idx}) must render above non-modal page opened after it ({after_idx})"
    );
    let mr = obs2.widget_rect("btn_modal").expect("btn_modal rect");
    let hit = obs2
        .hit_test_interactive(mr[0] + mr[2] * 0.5, mr[1] + mr[3] * 0.5)
        .expect("modal button hit");
    assert_eq!(
        hit.widget_id, "btn_modal",
        "G-59 failed: modal page must stay topmost even when a non-modal page was opened after it"
    );
}

/// `G-60` + `G-26` (E4): Session status text, preserved locale casing (including single locale),
/// offscreen scrollable choice keyboard focus + `scroll_bottom_to_focus`, and `slider_step`.
#[test]
fn m10d_g60_and_g26_session_status_locale_casing_offscreen_focus_and_slider_step() {
    let mut catalogs = BTreeMap::new();
    let mut zhtw = BTreeMap::new();
    zhtw.insert("vol".into(), "Volume".into());
    catalogs.insert("zh-TW".into(), zhtw);

    let doc = UiDocument {
        session_controls: true,
        locale: "zh-TW".into(),
        catalogs,
        widgets: vec![
            Widget::Slider {
                id: "vol".into(),
                text: "vol".into(),
                variable: Some("vol".into()),
                min: 0.0,
                max: 1.0,
                step: Some(0.1),
                value: Some(0.5),
                command: None,
                arg: None,
                when: Condition::Always {},
            },
            Widget::Choices {
                id: "choices".into(),
            },
        ],
        ..Default::default()
    };
    let compiled = CompiledUiDocument::compile(&doc).expect("compile");
    let snap = UiRuntimeSnapshot {
        locale: "zh-TW".into(),
        active_node: "n1".into(),
        choices: (0..16)
            .map(|i| (format!("c{i}"), format!("Option {i}")))
            .collect(),
        ..Default::default()
    };
    let opts = LoweringOptions {
        session_status_text: Some("PAUSED / 按 RUN 繼續".into()),
        ..Default::default()
    };
    let (dl, obs) = compiled
        .lower(&snap, [800.0, 480.0], &BTreeMap::new(), &opts)
        .expect("lower");

    // 1. Session bar renders host status text + single locale with original casing "zh-TW"
    assert!(count_glyph_containing(&dl.commands, "PAUSED / 按 RUN 繼續") >= 1);
    assert!(
        count_glyph_containing(&dl.commands, "zh-TW") >= 1,
        "G-60 failed: locale label must preserve original casing 'zh-TW'"
    );

    // 2. Non-modal focus_order contains slider + ALL 16 choices (even offscreen ones!)
    assert!(obs.focus_order.contains(&"vol".to_string()));
    assert!(obs.focus_order.contains(&"choice:choices:15".to_string()));
    assert_eq!(
        obs.focus_next(Some("choice:choices:14"), 1).as_deref(),
        Some("choice:choices:15")
    );
    assert!(
        obs.command_for_target("choice:choices:15").is_some(),
        "G-60 failed: offscreen focused choice must still resolve its RuntimeCommand"
    );
    let scrolled_y = obs
        .scroll_bottom_to_focus(0.0, "choice:choices:15")
        .expect("scroll_bottom_to_focus");
    assert!(
        scrolled_y > 100.0,
        "G-60 failed: scroll_bottom_to_focus must scroll down to reveal choice 15 (got {scrolled_y})"
    );

    // 3. Keyboard slider stepping (`G-26`)
    let stepped = obs.slider_step("vol", 0.5, 1).expect("slider_step");
    assert!((stepped - 0.6).abs() < 1e-6, "expected 0.6, got {stepped}");
    let clamped = obs.slider_step("vol", 1.0, 5).expect("slider clamp");
    assert!((clamped - 1.0).abs() < 1e-6);
}
