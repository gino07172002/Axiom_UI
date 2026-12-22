//! M10a Adapter Gap Closure Verification Suite (`A1`–`A10`, `N1`: `G-2`, `G-7`, `G-21`..`G-41`).

use axiom_ui_axiom_adapter::{
    lower_to_display_list_ex, AnimationField, ButtonClass, ButtonLook, CompiledUiDocument,
    Condition, DocLength, HitTargetKind, LoweringOptions, Operand, PanelLayout, PanelStyle,
    ProgressClass, ProgressFlash, Region, RuntimeCommand, Scalar, ScreenFadeOverride, TextBinding,
    TextClass, TextStyle, UiDocument, UiPage, UiPanel, UiRuntimeSnapshot, UiScale, UiTheme, Widget,
    WidgetVisualOverride,
};
use axiom_ui_core::{DisplayCmd, Insets};
use axiom_ui_render::FontSystem;
use std::collections::{BTreeMap, BTreeSet};

fn make_rts_doc() -> UiDocument {
    let mut doc = UiDocument {
        locale: "en".into(),
        session_controls: true,
        ..UiDocument::default()
    };
    let mut en = BTreeMap::new();
    for (k, v) in [
        ("res_gold", "Gold"),
        ("res_wood", "Wood"),
        ("res_pop", "Supply"),
        ("hint", "Left-drag select, right-click move or attack"),
        ("btn_train", "Train Worker"),
        ("btn_barracks", "Build Barracks"),
        ("btn_attack", "Attack Move"),
    ] {
        en.insert(k.into(), v.into());
    }
    doc.catalogs.insert("en".into(), en);
    let mut zh = BTreeMap::new();
    zh.insert("res_gold".into(), "黃金".into());
    doc.catalogs.insert("zh".into(), zh);

    for (id, key, style) in [
        ("gold_lbl", "res_gold", TextStyle::Label),
        ("wood_lbl", "res_wood", TextStyle::Label),
        ("pop_lbl", "res_pop", TextStyle::Label),
    ] {
        doc.widgets.push(Widget::Text {
            id: id.into(),
            binding: TextBinding::Key { id: key.into() },
            when: Condition::Always {},
        });
        doc.regions.insert(id.into(), Region::Top);
        doc.styles.insert(id.into(), style);
    }
    for (id, var) in [
        ("gold_val", "gold"),
        ("wood_val", "wood"),
        ("pop_val", "pop"),
    ] {
        doc.widgets.push(Widget::Text {
            id: id.into(),
            binding: TextBinding::Variable { id: var.into() },
            when: Condition::Always {},
        });
        doc.regions.insert(id.into(), Region::Top);
        doc.styles.insert(id.into(), TextStyle::Value);
    }
    for (id, key, act) in [
        ("train", "btn_train", "train"),
        ("barracks", "btn_barracks", "barracks"),
        ("attack", "btn_attack", "attack"),
    ] {
        doc.widgets.push(Widget::Button {
            id: id.into(),
            text: key.into(),
            command: RuntimeCommand::Call {
                capability: "rts".into(),
                action: act.into(),
                args: serde_json::Value::Null,
            },
            when: Condition::Always {},
        });
        doc.regions.insert(id.into(), Region::Bottom);
    }
    doc.widgets.push(Widget::Text {
        id: "hint_txt".into(),
        binding: TextBinding::Key { id: "hint".into() },
        when: Condition::Always {},
    });
    doc.regions.insert("hint_txt".into(), Region::Bottom);
    doc
}

#[test]
fn m10a_a1_a2_a6_a7_regions_wrap_measured_multiline_inset_empty_panels_and_session_controls() {
    let fonts = FontSystem::with_system_defaults();
    let doc = make_rts_doc();
    let mut snap = UiRuntimeSnapshot::for_document(&doc);
    snap.variables.insert("gold".into(), Scalar::Int(450));
    snap.variables.insert("wood".into(), Scalar::Int(180));
    snap.variables
        .insert("pop".into(), Scalar::Text("12/20".into()));
    snap.prompt = Some("Press E to inspect".into());

    let compiled = CompiledUiDocument::compile(&doc).expect("compile rts doc");
    let opts = LoweringOptions {
        measurer: Some(&fonts),
        safe_inset: Insets {
            top: 32.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        pre_localized_text: true,
        ..LoweringOptions::default()
    };
    let (dl, obs) = compiled
        .lower(&snap, [1280.0, 720.0], &BTreeMap::new(), &opts)
        .expect("lower rts");

    // A1: Top & Bottom regions wrap horizontally instead of 280px tall columns!
    let top_r = obs.region_rect("top").expect("top region");
    let bot_r = obs.region_rect("bottom").expect("bottom region");
    assert!(
        top_r[2] <= 760.5 && top_r[3] < 110.0,
        "A1 failed: top region should be compact horizontal wrap, got {top_r:?}"
    );
    assert!(
        bot_r[2] <= 900.5 && bot_r[3] < 140.0,
        "A1 failed: bottom region should be compact horizontal wrap, got {bot_r:?}"
    );
    // A6: safe_inset shifts top region below the 32px dev bar without shrinking scale
    assert!(
        top_r[1] >= 40.0,
        "A6 failed: top region y={} did not clear 32px safe_inset",
        top_r[1]
    );
    assert!((obs.scale - 1.0).abs() < 0.01);

    // A7: session_controls in TopRight (Save, Load, EN, ZH)
    let top_right = obs
        .region_rect("top_right")
        .expect("session controls in top_right");
    assert!(top_right[1] >= 40.0);
    assert!(obs.hit_targets.iter().any(
        |t| matches!(&t.kind, HitTargetKind::SessionControl { action, .. } if action == "save")
    ));
    assert!(obs.hit_targets.iter().any(|t| matches!(
        &t.kind,
        HitTargetKind::SessionControl {
            command: Some(RuntimeCommand::Locale { locale }),
            ..
        } if locale == "zh"
    )));

    // A7: default prompt pill drawn when no prompt widget exists
    let has_prompt_glyph = dl.commands.iter().any(
        |c| matches!(c, DisplayCmd::DrawGlyphRun { text, .. } if text == "Press E to inspect"),
    );
    assert!(has_prompt_glyph, "A7 failed: default prompt pill missing");

    // A2: ADV wrapped multi-line text never overlaps the following widget!
    let mut adv = UiDocument {
        locale: "en".into(),
        ..UiDocument::default()
    };
    adv.panels.push(UiPanel {
        id: "dialogue".into(),
        anchor: Region::Bottom,
        offset: [0.0, -16.0],
        width: Some(DocLength::Px(340.0)),
        height: None,
        layout: PanelLayout::Column,
        columns: None,
        gap: Some(6.0),
        z: None,
        style: None,
        children: vec!["line_w".into(), "progress_lbl".into()],
    });
    // Empty panel that MUST be suppressed recursively (A6 / G-34)
    adv.panels.push(UiPanel {
        id: "empty_root".into(),
        anchor: Region::TopLeft,
        offset: [12.0, 12.0],
        width: None,
        height: None,
        layout: PanelLayout::Column,
        columns: None,
        gap: Some(6.0),
        z: None,
        style: None,
        children: vec!["hidden_w".into()],
    });
    adv.widgets.push(Widget::Text {
        id: "line_w".into(),
        binding: TextBinding::Line {},
        when: Condition::Always {},
    });
    adv.widgets.push(Widget::Text {
        id: "progress_lbl".into(),
        binding: TextBinding::Key {
            id: "Investigation progress".into(),
        },
        when: Condition::Always {},
    });
    adv.widgets.push(Widget::Text {
        id: "hidden_w".into(),
        binding: TextBinding::Key {
            id: "Secret".into(),
        },
        when: Condition::Eq {
            left: Operand::Variable { id: "flag".into() },
            right: Operand::Literal {
                value: Scalar::Bool(true),
            },
        },
    });
    let mut adv_snap = UiRuntimeSnapshot::for_document(&adv);
    adv_snap.line =
        "She vanished near the harbor at dusk; will you help me find her before the tide turns?"
            .into();
    let (_, adv_obs) = lower_to_display_list_ex(
        &adv,
        &adv_snap,
        [1280.0, 720.0],
        &BTreeMap::new(),
        &LoweringOptions {
            measurer: Some(&fonts),
            pre_localized_text: true,
            ..LoweringOptions::default()
        },
    )
    .expect("lower adv");
    let line_r = adv_obs.widget_rect("line_w").expect("line rect");
    let next_r = adv_obs.widget_rect("progress_lbl").expect("next rect");
    assert!(
        line_r[3] >= 40.0,
        "A2 failed: wrapped multi-line height was only {}",
        line_r[3]
    );
    assert!(
        next_r[1] >= line_r[1] + line_r[3],
        "A2 failed: next widget overlapped wrapped line ({line_r:?} vs {next_r:?})"
    );
    assert!(
        !adv_obs.has_panel("empty_root"),
        "A6 failed: empty panel should not be drawn or observed"
    );
    assert!(
        adv_obs.diagnostics.is_empty(),
        "unexpected layout diagnostics: {:?}",
        adv_obs.diagnostics
    );
}

#[test]
fn m10a_a3_a4_a5_a9_a10_n1_states_hit_slider_effects_flash_modal_params_and_fade() {
    let mut doc = UiDocument {
        locale: "en".into(),
        ..UiDocument::default()
    };
    let mut theme = UiTheme {
        reference: Some([1280.0, 720.0]),
        scale: Some(UiScale::FitHeight),
        ..UiTheme::default()
    };
    theme.panel.insert(
        "box".into(),
        PanelStyle {
            fill: Some([20, 24, 34, 230]),
            corner: Some(8.0),
            padding: Some(12.0),
            frame: None,
        },
    );
    theme.button.insert(
        "primary".into(),
        ButtonClass {
            size: Some(15.0),
            font: None,
            padding: Some(8.0),
            normal: ButtonLook {
                frame: None,
                fill: Some([40, 60, 90, 255]),
                text: Some([240, 240, 240, 255]),
            },
            hover: ButtonLook {
                frame: None,
                fill: Some([70, 110, 170, 255]),
                text: None,
            },
            pressed: ButtonLook {
                frame: None,
                fill: Some([30, 45, 70, 255]),
                text: None,
            },
            disabled: ButtonLook {
                frame: None,
                fill: Some([50, 50, 55, 160]),
                text: Some([130, 130, 135, 200]),
            },
        },
    );
    theme.progress.insert(
        "heat".into(),
        ProgressClass {
            fill: Some([220, 70, 50, 255]),
            track: Some([30, 30, 40, 255]),
            ..ProgressClass::default()
        },
    );
    theme.text.insert(
        "fade_cap".into(),
        TextClass {
            size: Some(30.0),
            font: None,
            color: Some([255, 230, 180, 255]),
            shadow: Some([0, 0, 0, 200]),
        },
    );
    doc.theme = Some(theme);

    doc.panels.push(UiPanel {
        id: "hud".into(),
        anchor: Region::TopLeft,
        offset: [16.0, 16.0],
        width: Some(DocLength::Px(300.0)),
        height: None,
        layout: PanelLayout::Column,
        columns: None,
        gap: Some(8.0),
        z: None,
        style: Some("box".into()),
        children: vec![
            "score_txt".into(),
            "heat_bar".into(),
            "anim_guard".into(),
            "choices_w".into(),
            "vol_slider".into(),
        ],
    });
    doc.panels.push(UiPanel {
        id: "pause_panel".into(),
        anchor: Region::Center,
        offset: [0.0, 0.0],
        width: Some(DocLength::Px(280.0)),
        height: None,
        layout: PanelLayout::Column,
        columns: None,
        gap: Some(8.0),
        z: None,
        style: Some("box".into()),
        children: vec!["resume_btn".into(), "quit_btn".into()],
    });
    doc.pages.insert(
        "pause".into(),
        UiPage {
            panels: vec!["pause_panel".into()],
            modal: true,
            pause: true,
            escape: true,
        },
    );
    doc.widgets.push(Widget::Text {
        id: "score_txt".into(),
        binding: TextBinding::Variable { id: "score".into() },
        when: Condition::Ge {
            left: Operand::Variable { id: "score".into() },
            right: Operand::Literal {
                value: Scalar::Int(100),
            },
        },
    });
    doc.widgets.push(Widget::Progress {
        id: "heat_bar".into(),
        variable: "heat".into(),
        max: 100.0,
        when: Condition::Always {},
        vertical: false,
        marks: vec![0.5, 0.8],
        flash: Some(ProgressFlash { at: 0.8, hz: 4.0 }),
        label: Some("Heat".into()),
    });
    doc.widgets.push(Widget::Text {
        id: "anim_guard".into(),
        binding: TextBinding::Key {
            id: "Ready!".into(),
        },
        when: Condition::Eq {
            left: Operand::Animation {
                entity: "hero".into(),
                field: AnimationField::Param,
                param: Some("charge".into()),
            },
            right: Operand::Literal {
                value: Scalar::Int(2),
            },
        },
    });
    doc.widgets.push(Widget::Choices {
        id: "choices_w".into(),
    });
    doc.widgets.push(Widget::Slider {
        id: "vol_slider".into(),
        text: "Volume".into(),
        min: 0.0,
        max: 10.0,
        step: Some(2.0),
        variable: Some("vol_int".into()),
        value: None,
        command: None,
        arg: None,
        when: Condition::Always {},
    });
    doc.widgets.push(Widget::Button {
        id: "resume_btn".into(),
        text: "Resume".into(),
        command: RuntimeCommand::Close { page: None },
        when: Condition::Always {},
    });
    doc.widgets.push(Widget::Button {
        id: "quit_btn".into(),
        text: "Quit".into(),
        command: RuntimeCommand::Host {
            action: "quit".into(),
        },
        when: Condition::Always {},
    });
    doc.classes.insert("resume_btn".into(), "primary".into());
    doc.classes.insert("heat_bar".into(), "heat".into());

    let mut snap = UiRuntimeSnapshot::for_document(&doc);
    snap.variables.insert("score".into(), Scalar::Int(100));
    snap.variables.insert("heat".into(), Scalar::Number(90.0));
    snap.variables.insert("vol_int".into(), Scalar::Int(4));
    snap.active_node = "intro".into();
    snap.choices = vec![
        ("c1".into(), "Ask guard".into()),
        ("c2".into(), "Leave".into()),
    ];

    let mut effects = BTreeMap::new();
    effects.insert(
        "score_txt".into(),
        WidgetVisualOverride {
            alpha: 0.6,
            offset: [10.0, -4.0],
            scale: 1.2,
            number_override: Some(42.0),
            forced_visible: false,
        },
    );
    let mut anim_params = BTreeMap::new();
    anim_params.insert(
        ("hero".into(), "param".into(), Some("charge".into())),
        Scalar::Int(2),
    );
    anim_params.insert(
        ("hero".into(), "param".into(), Some("other".into())),
        Scalar::Int(99),
    );

    let opts = LoweringOptions {
        widget_effects: effects,
        time_s: 0.0,
        animation_read_params: anim_params,
        screen_fade: Some(ScreenFadeOverride {
            color: [0, 0, 0, 255],
            amount: 0.75,
            caption: Some("Chapter I".into()),
            caption_class: Some("fade_cap".into()),
        }),
        ..LoweringOptions::default()
    };

    let (dl, obs) = lower_to_display_list_ex(&doc, &snap, [1280.0, 720.0], &BTreeMap::new(), &opts)
        .expect("lower base");

    // A5: Layer + Group emitted for score_txt, displaying rolled "42" while condition stayed true!
    let has_layer_group = dl
        .commands
        .iter()
        .any(|c| matches!(c, DisplayCmd::Layer { opacity, .. } if (opacity - 0.6).abs() < 1e-3));
    assert!(
        has_layer_group,
        "A5 failed: expected Layer for alpha effect"
    );
    assert!(
        obs.widget_rect("anim_guard").is_some(),
        "A10/G-27 failed: animation param lookup did not match"
    );

    // A4: Choice hit testing returns individual choice index + slider_value_at snaps to step/int
    let choice1 = obs
        .hit_targets
        .iter()
        .find(|t| t.id == "choice:choices_w:1")
        .expect("choice 1 target");
    let hit = obs
        .hit_test_interactive(choice1.rect[0] + 10.0, choice1.rect[1] + 10.0)
        .expect("hit choice 1");
    assert_eq!(hit.id, "choice:choices_w:1");
    let slider_t = obs
        .hit_targets
        .iter()
        .find(|t| t.widget_id == "vol_slider")
        .expect("slider target");
    let mid_x = slider_t.rect[0] + slider_t.rect[2] * 0.52;
    let snapped = obs.slider_value_at("vol_slider", mid_x).expect("snap");
    assert!(
        (snapped - 6.0).abs() < 1e-6,
        "A4 failed: expected step=2 snapped 6.0, got {snapped}"
    );

    // N1: ScreenFade caption emitted
    assert!(dl
        .commands
        .iter()
        .any(|c| matches!(c, DisplayCmd::DrawGlyphRun { text, .. } if text == "Chapter I")));

    // A3 + A9: Open modal page -> focus_order has [resume_btn, quit_btn], modal scrim blocks background choices!
    snap.open_pages.push("pause".into());
    let modal_opts = LoweringOptions {
        focused: Some("resume_btn".into()),
        selected: BTreeSet::from(["quit_btn".to_string()]),
        ..LoweringOptions::default()
    };
    let (_, modal_obs) =
        lower_to_display_list_ex(&doc, &snap, [1280.0, 720.0], &BTreeMap::new(), &modal_opts)
            .expect("lower modal");
    assert_eq!(modal_obs.focus_order, vec!["resume_btn", "quit_btn"]);
    assert_eq!(
        modal_obs.modal_focus_next(Some("resume_btn"), 1).as_deref(),
        Some("quit_btn")
    );
    assert_eq!(
        modal_obs.command_for_target("quit_btn"),
        Some(RuntimeCommand::Host {
            action: "quit".into()
        })
    );
    assert!(
        modal_obs
            .hit_test_interactive(choice1.rect[0] + 10.0, choice1.rect[1] + 10.0)
            .is_none(),
        "A3/A4 failed: modal scrim must block background choice clicks"
    );
}
