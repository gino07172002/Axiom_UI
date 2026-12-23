use axiom_ui_axiom_adapter::{
    CompiledUiDocument, Condition, LoweringOptions, TextBinding, UiDocument, UiRuntimeSnapshot,
    Widget,
};
use axiom_ui_core::DisplayCmd;
use axiom_ui_render::FontSystem;
use std::collections::BTreeMap;

fn collect_glyph_runs<'a>(
    cmds: &'a [DisplayCmd],
    out: &mut Vec<(&'a str, &'a str, f32, u16, Option<f32>)>,
) {
    for c in cmds {
        match c {
            DisplayCmd::DrawGlyphRun {
                font_family,
                text,
                size,
                weight,
                max_width,
                ..
            } => out.push((
                font_family.as_str(),
                text.as_str(),
                *size,
                *weight,
                *max_width,
            )),
            DisplayCmd::Group { children, .. }
            | DisplayCmd::Clip { children, .. }
            | DisplayCmd::Layer { children, .. } => collect_glyph_runs(children, out),
            _ => {}
        }
    }
}

/// `G-67`: Every ADV session-bar button (`"SAVE / 存檔"`, `"LOAD / 讀檔"`, locale buttons, etc.)
/// must measure with the exact same font size and sufficient padding that `draw_button_visual_state`
/// paints with so the emitted `DrawGlyphRun` stays on a single line at both 1.0x and 1.5x scale.
#[test]
fn m10e_g67_adv_session_bar_buttons_stay_single_line() {
    let fonts = FontSystem::with_system_defaults();
    let mut catalogs = BTreeMap::new();
    let mut en = BTreeMap::new();
    en.insert("title".into(), "Visual Novel".into());
    catalogs.insert("en".into(), en);
    let mut zh = BTreeMap::new();
    zh.insert("title".into(), "視覺小說".into());
    zh.insert("axiom.save".into(), "SAVE / 存檔".into());
    zh.insert("axiom.load".into(), "LOAD / 讀檔".into());
    catalogs.insert("zh-TW".into(), zh);

    let doc = UiDocument {
        session_controls: true,
        locale: "zh-TW".into(),
        catalogs,
        widgets: vec![Widget::Text {
            id: "line".into(),
            binding: TextBinding::Line {},
            when: Condition::Always {},
        }],
        ..Default::default()
    };
    let compiled = CompiledUiDocument::compile(&doc).expect("compile ADV doc");
    let snap = UiRuntimeSnapshot {
        locale: "zh-TW".into(),
        active_node: "intro".into(),
        line: "歡迎來到測試場景。".into(),
        ..Default::default()
    };

    for viewport in [[1280.0f32, 720.0], [1920.0, 1080.0]] {
        let opts = LoweringOptions {
            measurer: Some(&fonts),
            session_status_text: Some("Saved slot 1".into()),
            ..Default::default()
        };
        let (dl, _obs) = compiled
            .lower(&snap, viewport, &BTreeMap::new(), &opts)
            .expect("lower ADV with FontSystem");
        dl.validate().expect("valid DisplayList");

        let mut runs = Vec::new();
        collect_glyph_runs(&dl.commands, &mut runs);

        let mut found_save = false;
        let mut found_load = false;
        for (fam, text, size, weight, max_width) in &runs {
            if *text == "SAVE / 存檔" || *text == "LOAD / 讀檔" {
                if *text == "SAVE / 存檔" {
                    found_save = true;
                } else {
                    found_load = true;
                }
                let shaped = fonts.shape_text_styled(text, fam, *size, *weight, *max_width, 1.0);
                let single_line_h = (*size * 1.32).ceil().max(*size + 2.0);
                assert!(
                    shaped.height <= single_line_h + 2.0,
                    "G-67 regression at viewport={viewport:?}: session button '{text}' wrapped onto 2 lines \
                     (size={size}, weight={weight}, max_width={max_width:?}, shaped.height={}, single_line_h={single_line_h})",
                    shaped.height
                );
            }
        }
        assert!(found_save, "expected SAVE / 存檔 session button in ADV HUD");
        assert!(found_load, "expected LOAD / 讀檔 session button in ADV HUD");
    }
}
