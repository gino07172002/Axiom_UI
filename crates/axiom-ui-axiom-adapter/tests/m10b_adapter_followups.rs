//! M10b Adapter Follow-Up Conformance Tests (`G-50`/`A11`, `G-51`, `G-53`).

use axiom_ui_axiom_adapter::{
    CompiledUiDocument, Condition, DocLength, FadeDirection, LoweringOptions, PanelLayout, Region,
    RuntimeCommand, Scalar, ScreenFade, TextBinding, TextClass, UiDocument, UiPage, UiPanel,
    UiRuntimeSnapshot, UiTheme, Widget,
};
use axiom_ui_core::DisplayCmd;
use std::collections::BTreeMap;

#[test]
fn m10b_g50_bottom_panel_scrolls_16_choices_at_800x480() {
    let mut doc = UiDocument {
        locale: "en".into(),
        ..UiDocument::default()
    };
    doc.widgets.push(Widget::Choices {
        id: "dlg_choices".into(),
    });

    let compiled = CompiledUiDocument::compile(&doc).expect("compile");
    let mut snap = UiRuntimeSnapshot::for_document(&doc);
    snap.active_node = "hub".into();
    snap.choices = (0..16)
        .map(|i| (format!("c_{i}"), format!("Dialogue Choice #{i}")))
        .collect();

    // Frame at scroll_y = 0 on compact 800x480 viewport
    let opts0 = LoweringOptions::default();
    let (_dl0, obs0) = compiled
        .lower(&snap, [800.0, 480.0], &BTreeMap::new(), &opts0)
        .expect("lower scroll 0");

    let doc_reg = obs0.region_rect("document").expect("document region");
    assert!(
        doc_reg[3] <= 480.0 * 0.87 + 2.0,
        "bottom panel height {} must be capped at 87% of viewport",
        doc_reg[3]
    );
    let bs0 = obs0
        .bottom_scroll
        .as_ref()
        .expect("16 choices on 800x480 must produce bottom_scroll metadata");
    assert!(
        bs0.max_scroll_y > 60.0,
        "expected significant overflow max_scroll_y, got {}",
        bs0.max_scroll_y
    );

    // Choice 0 should be visible and clickable at top
    let hit0 = obs0
        .hit_targets
        .iter()
        .find(|h| h.id == "choice:dlg_choices:0")
        .expect("choice 0 hit target at scroll 0");
    let c0_hit = obs0
        .hit_test_interactive(
            hit0.rect[0] + hit0.rect[2] * 0.5,
            hit0.rect[1] + hit0.rect[3] * 0.5,
        )
        .expect("choice 0 interactive hit");
    assert_eq!(c0_hit.id, "choice:dlg_choices:0");
    assert_eq!(
        obs0.command_for_target(&c0_hit.id),
        Some(RuntimeCommand::Choose {
            node: "hub".into(),
            choice: "c_0".into(),
        })
    );

    // Choice 15 is scrolled out of view at scroll_y = 0
    assert!(
        obs0.hit_targets
            .iter()
            .all(|h| h.id != "choice:dlg_choices:15"),
        "choice 15 should be clipped out at scroll_y = 0"
    );

    // Scroll to bottom via `scroll_bottom_by`
    let scroll_bottom = obs0
        .scroll_bottom_by(0.0, -(bs0.max_scroll_y + 100.0))
        .expect("scroll_bottom_by");
    assert!((scroll_bottom - bs0.max_scroll_y).abs() < 0.5);

    let opts1 = LoweringOptions {
        bottom_scroll_y: scroll_bottom,
        ..LoweringOptions::default()
    };
    let (_dl1, obs1) = compiled
        .lower(&snap, [800.0, 480.0], &BTreeMap::new(), &opts1)
        .expect("lower scrolled to bottom");

    // Choice 15 must now be visible and clickable inside viewport!
    let hit15 = obs1
        .hit_targets
        .iter()
        .find(|h| h.id == "choice:dlg_choices:15")
        .expect("choice 15 must be visible after scrolling to bottom");
    assert!(
        hit15.rect[1] >= 0.0 && hit15.rect[1] + hit15.rect[3] <= 480.0,
        "choice 15 rect {:?} must lie inside 800x480 viewport",
        hit15.rect
    );
    let c15_hit = obs1
        .hit_test_interactive(
            hit15.rect[0] + hit15.rect[2] * 0.5,
            hit15.rect[1] + hit15.rect[3] * 0.5,
        )
        .expect("choice 15 clickable");
    assert_eq!(
        obs1.command_for_target(&c15_hit.id),
        Some(RuntimeCommand::Choose {
            node: "hub".into(),
            choice: "c_15".into(),
        })
    );
}

#[test]
fn m10b_g51_open_page_panel_overlap_reported_and_g53_screen_fade_ticks_caption_class() {
    let mut doc = UiDocument {
        locale: "en".into(),
        ..UiDocument::default()
    };
    let mut theme = UiTheme::default();
    theme.text.insert(
        "fade_title".into(),
        TextClass {
            font: Some("display_serif".into()),
            size: Some(34.0),
            color: Some([255, 224, 140, 255]),
            shadow: Some([10, 12, 20, 200]),
        },
    );
    doc.theme = Some(theme);
    doc.fade = Some(ScreenFade {
        variable: "fading".into(),
        color: [0, 0, 0, 255],
        ticks: 60,
        direction: FadeDirection::ToColor,
        caption: Some("CHAPTER II".into()),
        caption_variable: None,
        caption_class: Some("fade_title".into()),
    });

    doc.widgets.push(Widget::Text {
        id: "lbl_a".into(),
        binding: TextBinding::Key {
            id: "Panel A".into(),
        },
        when: Condition::Always {},
    });
    doc.widgets.push(Widget::Text {
        id: "lbl_b".into(),
        binding: TextBinding::Key {
            id: "Panel B".into(),
        },
        when: Condition::Always {},
    });
    doc.panels.push(UiPanel {
        id: "page_panel_a".into(),
        anchor: Region::Center,
        offset: [0.0, 0.0],
        width: Some(DocLength::Px(220.0)),
        height: Some(DocLength::Px(120.0)),
        layout: PanelLayout::Column,
        columns: None,
        gap: Some(6.0),
        z: None,
        style: None,
        children: vec!["lbl_a".into()],
    });
    doc.panels.push(UiPanel {
        id: "page_panel_b".into(),
        anchor: Region::Center,
        offset: [10.0, 10.0],
        width: Some(DocLength::Px(220.0)),
        height: Some(DocLength::Px(120.0)),
        layout: PanelLayout::Column,
        columns: None,
        gap: Some(6.0),
        z: None,
        style: None,
        children: vec!["lbl_b".into()],
    });
    doc.pages.insert(
        "pause".into(),
        UiPage {
            modal: true,
            pause: true,
            escape: true,
            panels: vec!["page_panel_a".into(), "page_panel_b".into()],
        },
    );

    let compiled = CompiledUiDocument::compile(&doc).expect("compile");

    // 1. Page closed: no panel overlap diagnostic
    let mut snap = UiRuntimeSnapshot::for_document(&doc);
    let (_dl_closed, obs_closed) = compiled
        .lower(
            &snap,
            [1280.0, 720.0],
            &BTreeMap::new(),
            &LoweringOptions::default(),
        )
        .expect("lower closed");
    assert!(
        !obs_closed
            .diagnostics
            .iter()
            .any(|d| d.code() == "ui_overlap"),
        "closed page panels must not report overlap"
    );

    // 2. Page open + ScreenFade ticks=60 at elapsed=30 with caption_class="fade_title"
    snap.open_pages.push("pause".into());
    snap.variables.insert("fading".into(), Scalar::Bool(true));
    let opts = LoweringOptions {
        fade_elapsed_ticks: Some(30.0),
        ..LoweringOptions::default()
    };
    let (dl_open, obs_open) = compiled
        .lower(&snap, [1280.0, 720.0], &BTreeMap::new(), &opts)
        .expect("lower open");

    // G-51: overlapping open page panels reported
    assert!(
        obs_open.diagnostics.iter().any(|d| matches!(
            d,
            axiom_ui_axiom_adapter::UiLayoutDiagnostic::UiOverlap { ids }
                if ids.iter().any(|id| id == "panel:page_panel_a")
                    && ids.iter().any(|id| id == "panel:page_panel_b")
        )),
        "expected ui_overlap for open page panels, got {:?}",
        obs_open.diagnostics
    );

    // G-53: ScreenFade caption applies `caption_class` font family, size, alpha (~0.5), and drop shadow!
    let caption_runs: Vec<_> = dl_open
        .commands
        .iter()
        .filter_map(|c| match c {
            DisplayCmd::DrawGlyphRun {
                font_family,
                text,
                size,
                color,
                ..
            } if text == "CHAPTER II" => Some((font_family.as_str(), *size, *color)),
            _ => None,
        })
        .collect();
    assert_eq!(
        caption_runs.len(),
        2,
        "expected shadow + main glyph run for caption_class"
    );
    assert_eq!(caption_runs[0].0, "display_serif");
    assert_eq!(caption_runs[1].0, "display_serif");
    assert!((caption_runs[1].1 - 34.0).abs() < 0.5);
    assert!(
        (120..=135).contains(&caption_runs[1].2.a),
        "expected ~50% fade alpha at 30/60 ticks, got {}",
        caption_runs[1].2.a
    );
}
