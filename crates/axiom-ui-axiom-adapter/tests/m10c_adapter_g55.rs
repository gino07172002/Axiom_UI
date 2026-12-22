use axiom_ui_axiom_adapter::{
    CompiledUiDocument, Condition, LoweringOptions, PanelLayout, Region, RuntimeCommand,
    UiDocument, UiPage, UiPanel, UiRuntimeSnapshot, Widget,
};
use std::collections::BTreeMap;

/// `A12` / `G-55`: Non-modal open page panels must be z-sorted alongside base root panels,
/// while modal pages still render above every base panel (regardless of base `z`).
#[test]
fn m10c_g55_non_modal_open_pages_sort_with_base_z_while_modal_stays_on_top() {
    let mut pages = BTreeMap::new();
    pages.insert(
        "hud_overlay".into(),
        UiPage {
            modal: false,
            escape: false,
            pause: false,
            panels: vec!["page_low_z".into(), "page_high_z".into()],
        },
    );
    pages.insert(
        "pause_modal".into(),
        UiPage {
            modal: true,
            escape: true,
            pause: true,
            panels: vec!["modal_panel".into()],
        },
    );

    let mk_panel = |id: &str, z: i16, child: &str| UiPanel {
        id: id.into(),
        anchor: Region::Center,
        offset: [0.0, 0.0],
        width: Some(axiom_ui_axiom_adapter::DocLength::Px(200.0)),
        height: Some(axiom_ui_axiom_adapter::DocLength::Px(60.0)),
        layout: PanelLayout::Column,
        columns: None,
        gap: None,
        z: Some(z),
        style: None,
        children: vec![child.into()],
    };
    let mk_btn = |id: &str| Widget::Button {
        id: id.into(),
        text: id.into(),
        command: RuntimeCommand::Call {
            capability: "test".into(),
            action: format!("act.{id}"),
            args: serde_json::json!({}),
        },
        when: Condition::Always {},
    };

    let doc = UiDocument {
        panels: vec![
            mk_panel("base_z5", 5, "btn_base_z5"),
            mk_panel("page_low_z", 1, "btn_page_low"),
            mk_panel("page_high_z", 10, "btn_page_high"),
            mk_panel("modal_panel", 0, "btn_modal"),
        ],
        pages,
        widgets: vec![
            mk_btn("btn_base_z5"),
            mk_btn("btn_page_low"),
            mk_btn("btn_page_high"),
            mk_btn("btn_modal"),
        ],
        ..Default::default()
    };
    let compiled = CompiledUiDocument::compile(&doc).expect("compile");

    // Case 1: Only non-modal page open -> draw order must be page_low_z (z=1) < base_z5 (z=5) < page_high_z (z=10)
    let snap_non_modal = UiRuntimeSnapshot {
        open_pages: vec!["hud_overlay".into()],
        ..Default::default()
    };
    let (_dl1, obs1) = compiled
        .lower(
            &snap_non_modal,
            [800.0, 600.0],
            &BTreeMap::new(),
            &LoweringOptions::default(),
        )
        .expect("lower non-modal");
    let order1: Vec<&str> = obs1.panels.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        order1,
        vec!["page_low_z", "base_z5", "page_high_z"],
        "G-55 failed: non-modal open page panels must interleave with base panels by z-order, got {order1:?}"
    );
    // Hit test at center must hit topmost (page_high_z -> btn_page_high)
    let hit1 = obs1.hit_test_interactive(400.0, 300.0).expect("hit");
    assert_eq!(hit1.widget_id, "btn_page_high");

    // Case 2: Modal page open on top -> modal_panel (z=0) MUST still draw AFTER base_z5 (z=5) and win hit test!
    let snap_modal = UiRuntimeSnapshot {
        open_pages: vec!["hud_overlay".into(), "pause_modal".into()],
        ..Default::default()
    };
    let (_dl2, obs2) = compiled
        .lower(
            &snap_modal,
            [800.0, 600.0],
            &BTreeMap::new(),
            &LoweringOptions::default(),
        )
        .expect("lower modal");
    let order2: Vec<&str> = obs2.panels.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        order2,
        vec!["base_z5", "modal_panel"],
        "G-55 failed: modal page must stay above base panels and hide pages beneath it, got {order2:?}"
    );
    let hit2 = obs2.hit_test_interactive(400.0, 300.0).expect("hit modal");
    assert_eq!(hit2.widget_id, "btn_modal");
}
