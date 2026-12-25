//! Regression suite for the first batch of gaps found while moving the Axiom editor onto Axiom UI
//! (`G-89`, `G-91`..`G-96`, `G-120`..`G-122`).

use axiom_ui::{
    App, DisplayCmd, FontSystem, HeadlessApp, KeyModifiers, PointerButton, Rect, UiKeyEvent,
};
use axiom_ui_core::TextMeasurer;
use axiom_ui_render::CpuReferenceRenderer;

fn down(app: &mut HeadlessApp, button: PointerButton, x: f32, y: f32) {
    app.session
        .pointer_event(1, "pointerdown", button, x, y)
        .expect("pointerdown");
}

fn up(app: &mut HeadlessApp, button: PointerButton, x: f32, y: f32) {
    app.session
        .pointer_event(1, "pointerup", button, x, y)
        .expect("pointerup");
}

fn mv(app: &mut HeadlessApp, x: f32, y: f32) {
    app.session
        .pointer_event(1, "pointermove", PointerButton::None, x, y)
        .expect("pointermove");
}

fn widget_state(app: &HeadlessApp, id: &str, key: &str) -> Option<f64> {
    let engine = &app.session.engine;
    let id = engine.instance_id_by_author(id)?;
    engine.instances.state(&id)?.get(key)?.as_f64()
}

fn copied(app: &mut HeadlessApp) -> Option<String> {
    app.shortcut("Ctrl+C").expect("copy").clipboard_write
}

fn caret_x(app: &HeadlessApp, text: &str, byte: usize) -> f32 {
    let fonts: &FontSystem = app.session.fonts.as_ref();
    fonts.cursor_x_for_byte(text, byte, "sans", 13.0, 400)
}

/// Vertical accent caret line drawn by a focused `Input` / `TextArea`, if it is inside its clip.
fn caret_lines(cmds: &[DisplayCmd], clip: Option<Rect>, out: &mut Vec<(Rect, bool)>) {
    for c in cmds {
        match c {
            DisplayCmd::Clip {
                shape, children, ..
            } => caret_lines(children, Some(shape.bounds()), out),
            DisplayCmd::Group { children, .. } | DisplayCmd::Layer { children, .. } => {
                caret_lines(children, clip, out)
            }
            DisplayCmd::DrawLine {
                x1,
                y1,
                x2,
                y2,
                stroke,
            } if x1 == x2 && (stroke.width - 1.5).abs() < 0.01 => {
                let line = Rect::new(*x1, *y1, 0.0, y2 - y1);
                let seen = clip.is_some_and(|c| {
                    line.x >= c.x
                        && line.x <= c.right()
                        && line.y >= c.y
                        && line.bottom() <= c.bottom()
                });
                out.push((line, seen));
            }
            _ => {}
        }
    }
}

fn caret_seen(app: &mut HeadlessApp, w: f32, h: f32) -> bool {
    let dl = app.frame(w, h).expect("frame");
    let mut lines = Vec::new();
    caret_lines(&dl.commands, None, &mut lines);
    assert_eq!(lines.len(), 1, "exactly one caret expected: {lines:?}");
    lines[0].1
}

// ---------------------------------------------------------------------------------------------
// G-89: only the button that took the capture ends it
// ---------------------------------------------------------------------------------------------

#[test]
fn g89_another_button_does_not_end_a_drag() {
    let aul = r#"
use Studio
Column #root pad=10:
  Slider #s <-> v min=0 max=100 w=300 h=30
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("v", 0.0)
        .into_headless()
        .expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    let r = app.layout_rect("s").expect("slider");
    let y = r.y + r.h * 0.5;
    down(&mut app, PointerButton::Left, r.x + 40.0, y);
    mv(&mut app, r.x + 80.0, y);
    let before = app.state_f64("v").expect("v");
    down(&mut app, PointerButton::Right, r.x + 80.0, y);
    up(&mut app, PointerButton::Right, r.x + 80.0, y);
    // Outside the slider: only a capture that is still held routes this move to it.
    mv(&mut app, r.x + 160.0, y + 90.0);
    let during = app.state_f64("v").expect("v");
    assert!(during > before + 5.0, "drag went on: {before} -> {during}");
    up(&mut app, PointerButton::Left, r.x + 160.0, y + 90.0);
    mv(&mut app, r.x + 220.0, y);
    assert_eq!(app.state_f64("v"), Some(during), "the left release ends it");
}

#[test]
fn g89_a_release_that_names_no_button_ends_everything() {
    let aul = "use Studio\nColumn #root pad=10:\n  Slider #s <-> v min=0 max=100 w=300 h=30";
    let mut app = App::new()
        .load_aul(aul)
        .state("v", 0.0)
        .into_headless()
        .expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    let id = app.session.engine.instance_id_by_author("s").expect("id");
    down(&mut app, PointerButton::Left, 60.0, 25.0);
    assert!(app.session.engine.pressed.contains(&id));
    up(&mut app, PointerButton::None, 60.0, 25.0);
    assert!(app.session.engine.pressed.is_empty());
    assert_eq!(app.session.engine.instances.capture_owner(1, 1), None);
    let v = app.state_f64("v");
    mv(&mut app, 160.0, 25.0);
    assert_eq!(app.state_f64("v"), v);
}

#[test]
fn g89_the_left_release_ends_a_drag_while_another_button_is_still_held() {
    let aul = "use Studio\nColumn #root pad=10:\n  Slider #s <-> v min=0 max=100 w=300 h=30";
    let mut app = App::new()
        .load_aul(aul)
        .state("v", 0.0)
        .into_headless()
        .expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    down(&mut app, PointerButton::Left, 60.0, 25.0);
    down(&mut app, PointerButton::Right, 60.0, 25.0);
    up(&mut app, PointerButton::Left, 60.0, 25.0);
    let v = app.state_f64("v");
    mv(&mut app, 160.0, 25.0);
    assert_eq!(app.state_f64("v"), v);
}

#[test]
fn g89_a_release_without_a_button_lets_go_of_the_scroll_bar() {
    let aul =
        "use Studio\nColumn #root:\n  ScrollView #list w=200 h=100:\n    Column #tall w=150 h=900";
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    down(&mut app, PointerButton::Left, 196.0, 10.0);
    mv(&mut app, 196.0, 20.0);
    up(&mut app, PointerButton::None, 196.0, 20.0);
    let at = app.scroll_offset("list");
    assert!(at.is_some_and(|(_, y)| y > 0.0));
    mv(&mut app, 196.0, 60.0);
    assert_eq!(app.scroll_offset("list"), at);
}

#[test]
fn g89_a_drag_a_widget_starts_while_moving_is_dropped_by_the_button_it_holds() {
    let aul = r#"
use Studio
Row #root:
  TileGrid #tiles items=@items draggable=true drag_kind="asset" w=200 h=200
  Panel #slot hit drop_target=true drop_accept="asset" w=80 h=60
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("items", list(&["a", "b"]))
        .into_headless()
        .expect("headless");
    app.frame(500.0, 300.0).expect("frame");
    down(&mut app, PointerButton::Left, 30.0, 30.0);
    for x in [35.0, 45.0, 60.0, 80.0] {
        mv(&mut app, x, 30.0);
    }
    assert!(app.active_drag().is_some());
    up(&mut app, PointerButton::Right, 80.0, 30.0);
    assert!(app.active_drag().is_some());
    let s = app.layout_rect("slot").expect("slot");
    mv(&mut app, s.x + 10.0, s.y + 10.0);
    up(&mut app, PointerButton::Left, s.x + 10.0, s.y + 10.0);
    assert!(app.active_drag().is_none());
}

#[test]
fn g89_a_press_of_another_pointer_leaves_a_drag_and_a_capture_alone() {
    let aul = r#"
use Studio
Row #root:
  DragsOnRight #d w=100 h=100
  Panel #card hit draggable=true w=80 h=60
  Panel #slot hit drop_target=true drop_accept="asset" w=80 h=60
  Slider #s <-> v min=0 max=100 w=100 h=30
"#;
    let mut app = App::new()
        .register_widget("DragsOnRight", std::sync::Arc::new(DragsOnRight))
        .load_aul(aul)
        .state("v", 0.0)
        .into_headless()
        .expect("headless");
    app.frame(500.0, 200.0).expect("frame");
    let send = |app: &mut HeadlessApp, pointer, kind, button, x, y| {
        app.session
            .engine
            .pointer_event_ex(1, pointer, kind, button, x, y, 0)
            .expect(kind)
    };
    send(&mut app, 1, "pointerdown", PointerButton::Right, 30.0, 30.0);
    send(&mut app, 1, "pointermove", PointerButton::None, 60.0, 30.0);
    send(&mut app, 2, "pointerdown", PointerButton::Left, 120.0, 30.0);
    send(&mut app, 1, "pointermove", PointerButton::None, 200.0, 30.0);
    let out = send(&mut app, 1, "pointerup", PointerButton::Right, 200.0, 30.0);
    assert!(
        out.drag_drop_events.iter().any(
            |e| matches!(e, axiom_ui::DragDropEvent::Drop { target_id, .. } if target_id == "slot")
        ),
        "{:?}",
        out.drag_drop_events
    );
    send(&mut app, 2, "pointerup", PointerButton::Left, 120.0, 30.0);
    // A cancelled pointer lets go of its own things only.
    down(&mut app, PointerButton::Left, 280.0, 15.0);
    send(&mut app, 2, "pointermove", PointerButton::None, 120.0, 30.0);
    send(
        &mut app,
        2,
        "pointercancel",
        PointerButton::None,
        120.0,
        30.0,
    );
    mv(&mut app, 340.0, 15.0);
    let v = app.state_f64("v").expect("v");
    assert!(v > 60.0, "{v}");
}

#[test]
fn g89_a_second_drag_waits_and_another_button_cannot_give_the_capture_away() {
    let aul = r#"
use Studio
Row #root:
  LetsGo #w w=100 h=100
  Panel #card hit draggable=true drag_kind="card" w=80 h=60
  Panel #other hit draggable=true drag_kind="card" w=80 h=60
  Panel #slot hit drop_target=true drop_accept="card" w=80 h=60
"#;
    let mut app = App::new()
        .register_widget("LetsGo", std::sync::Arc::new(LetsGo))
        .load_aul(aul)
        .into_headless()
        .expect("headless");
    app.frame(500.0, 200.0).expect("frame");
    let send = |app: &mut HeadlessApp, pointer, kind, button, x, y| {
        app.session
            .engine
            .pointer_event_ex(1, pointer, kind, button, x, y, 0)
            .expect(kind)
    };
    let dropped = |out: axiom_ui::FrameInputOutcome| {
        out.drag_drop_events.into_iter().find_map(|e| match e {
            axiom_ui::DragDropEvent::Drop { source_id, .. } => Some(source_id),
            _ => None,
        })
    };
    send(&mut app, 1, "pointerdown", PointerButton::Left, 120.0, 30.0);
    send(&mut app, 1, "pointermove", PointerButton::None, 140.0, 30.0);
    send(&mut app, 2, "pointerdown", PointerButton::Left, 200.0, 30.0);
    send(&mut app, 2, "pointermove", PointerButton::None, 220.0, 30.0);
    send(&mut app, 1, "pointermove", PointerButton::None, 300.0, 30.0);
    let out = send(&mut app, 1, "pointerup", PointerButton::Left, 300.0, 30.0);
    assert_eq!(dropped(out).as_deref(), Some("card"));
    send(&mut app, 2, "pointermove", PointerButton::None, 300.0, 30.0);
    let out = send(&mut app, 2, "pointerup", PointerButton::Left, 300.0, 30.0);
    assert_eq!(dropped(out).as_deref(), Some("other"));

    down(&mut app, PointerButton::Left, 30.0, 30.0);
    down(&mut app, PointerButton::Right, 30.0, 30.0);
    up(&mut app, PointerButton::Right, 30.0, 30.0);
    mv(&mut app, 400.0, 150.0);
    let moves = |app: &HeadlessApp| widget_state(app, "w", "moves");
    assert_eq!(moves(&app), Some(1.0));
    up(&mut app, PointerButton::Left, 400.0, 150.0);
    mv(&mut app, 410.0, 150.0);
    assert_eq!(moves(&app), Some(1.0));
}

#[test]
fn g89_an_authored_release_of_another_button_keeps_the_capture() {
    let aul = r#"
use Studio
Column #root:
  Panel #p hit w=100 h=60:
    on press:
      request_capture
    on release:
      release_capture
"#;
    let mut app = App::new()
        .allow_capture_control(true)
        .load_aul(aul)
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    let mut send = |kind, button| {
        let engine = &mut app.session.engine;
        engine
            .pointer_event_ex(1, 7, kind, button, 30.0, 30.0, 0)
            .expect(kind);
        engine.instances.capture_owner(1, 7).is_some()
    };
    assert!(send("pointerdown", PointerButton::Left));
    assert!(send("pointerdown", PointerButton::Right));
    assert!(send("pointerup", PointerButton::Right));
    assert!(!send("pointerup", PointerButton::Left));
}

#[test]
fn g89_a_drop_leaves_what_another_button_holds() {
    let aul = r#"
use Studio
Row #root:
  DragsOnRight #d w=100 h=100
  Panel #slot hit drop_target=true drop_accept="asset" w=80 h=60
  Slider #s <-> v min=0 max=100 w=200 h=30
"#;
    let mut app = App::new()
        .register_widget("DragsOnRight", std::sync::Arc::new(DragsOnRight))
        .load_aul(aul)
        .state("v", 0.0)
        .into_headless()
        .expect("headless");
    app.frame(500.0, 200.0).expect("frame");
    let s = app.layout_rect("s").expect("s");
    down(&mut app, PointerButton::Right, 30.0, 30.0);
    mv(&mut app, 60.0, 30.0);
    assert!(app.active_drag().is_some());
    down(&mut app, PointerButton::Left, s.x + 50.0, 15.0);
    mv(&mut app, 140.0, 30.0);
    let out = app
        .session
        .pointer_event(1, "pointerup", PointerButton::Right, 140.0, 30.0)
        .expect("pointerup");
    assert!(matches!(
        out.drag_drop_events.as_slice(),
        [axiom_ui::DragDropEvent::Drop { .. }]
    ));
    // Below the slider: only its capture brings the move there.
    mv(&mut app, s.x + 150.0, 150.0);
    let v = app.state_f64("v").expect("v");
    assert!(v > 60.0, "{v}");
    up(&mut app, PointerButton::Left, s.x + 150.0, 150.0);
    mv(&mut app, s.x + 20.0, 15.0);
    assert_eq!(app.state_f64("v"), Some(v));
}

#[test]
fn g89_a_pointer_of_another_surface_leaves_a_captured_field_alone() {
    let mut app = input_app("hello world", 220);
    let r = app.layout_rect("f").expect("f");
    let y = r.y + 15.0;
    let engine = &mut app.session.engine;
    let mut send = |surface, kind, button, x| {
        engine
            .pointer_event_ex(surface, 1, kind, button, x, y, 0)
            .expect(kind);
    };
    send(1, "pointerdown", PointerButton::Left, r.x + 8.0);
    send(2, "pointermove", PointerButton::None, r.x + 60.0);
    send(2, "pointerup", PointerButton::Left, r.x + 60.0);
    send(1, "pointermove", PointerButton::None, r.right() + 50.0);
    send(1, "pointerup", PointerButton::Left, r.right() + 50.0);
    assert_eq!(copied(&mut app).as_deref(), Some("hello world"));
}

#[test]
fn g89_a_drag_handed_over_leaves_what_another_button_holds() {
    let aul = r#"
use Studio
Row #root:
  DragsOnRight #d w=100 h=100
  Slider #s <-> v min=0 max=100 w=200 h=30
"#;
    let mut app = App::new()
        .register_widget("DragsOnRight", std::sync::Arc::new(DragsOnRight))
        .load_aul(aul)
        .state("v", 0.0)
        .into_headless()
        .expect("headless");
    app.frame(500.0, 200.0).expect("frame");
    let s = app.layout_rect("s").expect("s");
    down(&mut app, PointerButton::Right, 30.0, 30.0);
    mv(&mut app, 60.0, 30.0);
    down(&mut app, PointerButton::Left, s.x + 50.0, 15.0);
    assert!(app.session.take_active_drag(1).is_some());
    mv(&mut app, s.x + 150.0, 150.0);
    let v = app.state_f64("v").expect("v");
    assert!(v > 60.0, "{v}");
}

/// Takes the pointer at the first move while it is pressed.
struct TakesLate;

impl axiom_ui::WidgetPaintProvider for TakesLate {
    fn emit_display_cmds(
        &self,
        _rect: Rect,
        _props: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _state: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _out: &mut Vec<DisplayCmd>,
    ) {
    }

    fn on_pointer_event(
        &self,
        ctx: &mut axiom_ui::WidgetEventCtx<'_>,
        kind: &str,
        _button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        if kind == "pointermove" && ctx.pressed {
            ctx.request_capture = Some(true);
        }
        true
    }
}

#[test]
fn g89_a_late_capture_belongs_to_the_button_that_pressed_its_widget() {
    let aul = "use Studio\nRow #root:\n  Button #a \"a\" w=100 h=60\n  TakesLate #b w=100 h=60";
    let mut app = App::new()
        .register_widget("TakesLate", std::sync::Arc::new(TakesLate))
        .load_aul(aul)
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    let b = app.layout_rect("b").expect("b");
    down(&mut app, PointerButton::Right, 30.0, 30.0);
    down(&mut app, PointerButton::Left, b.x + 30.0, 30.0);
    mv(&mut app, b.x + 40.0, 30.0);
    let owned = |app: &HeadlessApp| !app.session.engine.instances.surface_capture.is_empty();
    assert!(owned(&app));
    up(&mut app, PointerButton::Left, b.x + 40.0, 30.0);
    assert!(!owned(&app));
}

#[test]
fn g89_a_field_that_captures_by_itself_and_by_its_handler_goes_on_with_a_second_pointer() {
    let aul = r#"
use Studio
Column #root:
  Input #f <-> v w=200 h=30:
    on press:
      request_capture
"#;
    let mut app = App::new()
        .allow_capture_control(true)
        .load_aul(aul)
        .state("v", "some words to select")
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    let mut send = |pointer, kind, button, x| {
        let engine = &mut app.session.engine;
        engine
            .pointer_event_ex(1, pointer, kind, button, x, 15.0, 0)
            .expect(kind);
        let id = engine.instance_id_by_author("f").expect("f");
        let state = engine.instances.state(&id).expect("state");
        state.get("caret").and_then(|c| c.as_f64())
    };
    let first = send(1, "pointerdown", PointerButton::Left, 20.0);
    send(2, "pointerdown", PointerButton::Left, 60.0);
    let dragged = send(1, "pointermove", PointerButton::None, 120.0);
    assert!(dragged > first, "{dragged:?} {first:?}");
}

#[test]
fn g89_a_drop_leaves_the_drag_another_button_asked_for() {
    let aul = r#"
use Studio
Row #root:
  Both #d w=100 h=60
  Panel #slot hit drop_target=true drop_accept="asset" w=100 h=60
"#;
    for handed_over in [false, true] {
        let mut app = App::new()
            .register_widget("Both", std::sync::Arc::new(TakesAndDrags))
            .load_aul(aul)
            .into_headless()
            .expect("headless");
        app.frame(400.0, 100.0).expect("frame");
        let slot = app.layout_rect("slot").expect("slot");
        down(&mut app, PointerButton::Left, 20.0, 15.0);
        mv(&mut app, 60.0, 15.0);
        assert!(app.active_drag().is_some());
        down(&mut app, PointerButton::Right, 60.0, 15.0);
        if handed_over {
            assert!(app.session.take_active_drag(1).is_some());
        } else {
            up(&mut app, PointerButton::Left, slot.x + 20.0, 20.0);
        }
        assert!(app.active_drag().is_none());
        mv(&mut app, slot.x + 40.0, 25.0);
        assert!(app.active_drag().is_some(), "{handed_over}");
        up(&mut app, PointerButton::Right, slot.x + 40.0, 25.0);
        assert!(app.active_drag().is_none(), "{handed_over}");
    }
}

/// Takes the pointer and asks for a drag on every button.
struct TakesAndDrags;

impl axiom_ui::WidgetPaintProvider for TakesAndDrags {
    fn emit_display_cmds(
        &self,
        _rect: Rect,
        _props: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _state: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _out: &mut Vec<DisplayCmd>,
    ) {
    }

    fn on_pointer_event(
        &self,
        ctx: &mut axiom_ui::WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        if kind == "pointerdown" {
            ctx.request_capture = Some(true);
            ctx.start_drag = Some(axiom_ui::DragPayload {
                kind: "asset".into(),
                data: format!("{button:?}"),
                label: String::new(),
            });
        }
        true
    }
}

/// Asks for a drag while moving once the right button went down on it; the left one takes the pointer.
struct DragsLateOnRight;

impl axiom_ui::WidgetPaintProvider for DragsLateOnRight {
    fn emit_display_cmds(
        &self,
        _rect: Rect,
        _props: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _state: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _out: &mut Vec<DisplayCmd>,
    ) {
    }

    fn on_pointer_event(
        &self,
        ctx: &mut axiom_ui::WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        if kind == "pointerdown" && button == PointerButton::Left {
            ctx.request_capture = Some(true);
        }
        if kind == "pointermove" && ctx.pressed && ctx.active_drag.is_none() {
            ctx.start_drag = Some(axiom_ui::DragPayload {
                kind: "asset".into(),
                data: "a".into(),
                label: "a".into(),
            });
        }
        true
    }
}

#[test]
fn g89_a_late_drag_does_not_go_by_a_button_that_captured_meanwhile() {
    let mut app = App::new()
        .register_widget("DragsLate", std::sync::Arc::new(DragsLateOnRight))
        .load_aul("use Studio\nColumn #root:\n  DragsLate #d w=200 h=100")
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    down(&mut app, PointerButton::Right, 30.0, 30.0);
    down(&mut app, PointerButton::Left, 30.0, 30.0);
    mv(&mut app, 32.0, 30.0);
    mv(&mut app, 80.0, 30.0);
    assert!(app.active_drag().is_some());
    up(&mut app, PointerButton::Right, 80.0, 30.0);
    assert!(app.active_drag().is_none());
}

#[test]
fn g89_a_draggable_field_does_not_select_after_it_was_dropped() {
    let aul = r#"
use Studio
Row #root:
  Input #f <-> v draggable=true drag_kind="asset" w=200 h=30
  Panel #slot hit drop_target=true drop_accept="asset" w=100 h=60
"#;
    for handed_over in [false, true] {
        let mut app = App::new()
            .load_aul(aul)
            .state("v", "some words to select")
            .into_headless()
            .expect("headless");
        app.frame(400.0, 100.0).expect("frame");
        let slot = app.layout_rect("slot").expect("slot");
        down(&mut app, PointerButton::Left, 20.0, 15.0);
        mv(&mut app, 60.0, 15.0);
        mv(&mut app, slot.x + 20.0, 20.0);
        assert!(app.active_drag().is_some());
        if handed_over {
            assert!(app.session.take_active_drag(1).is_some());
        } else {
            up(&mut app, PointerButton::Left, slot.x + 20.0, 20.0);
        }
        let caret = |app: &HeadlessApp| {
            let id = app.session.engine.instance_id_by_author("f").expect("f");
            app.session
                .engine
                .instances
                .state(&id)?
                .get("caret")
                .cloned()
        };
        let before = caret(&app);
        down(&mut app, PointerButton::Right, 30.0, 15.0);
        mv(&mut app, 100.0, 15.0);
        assert_eq!(caret(&app), before, "{handed_over}");
    }
}

#[test]
fn g89_cancelling_one_surface_leaves_the_drag_of_another() {
    let mut app = App::new()
        .load_aul("use Studio\nColumn #root:\n  Box #b hit draggable=true w=200 h=100")
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    down(&mut app, PointerButton::Left, 30.0, 30.0);
    mv(&mut app, 80.0, 30.0);
    app.session.engine.cancel_surface_interactions(2);
    assert!(app.active_drag().is_some());
    app.session.engine.cancel_surface_interactions(1);
    assert!(app.active_drag().is_none());
}

#[test]
fn g89_cancelling_one_surface_leaves_a_slider_of_another() {
    let mut app = App::new()
        .load_aul("use Studio\nColumn #root:\n  Slider #s <-> v min=0 max=100 w=300 h=30")
        .state("v", 0.0)
        .into_headless()
        .expect("headless");
    app.frame(400.0, 100.0).expect("frame");
    down(&mut app, PointerButton::Left, 30.0, 15.0);
    app.session.engine.cancel_surface_interactions(2);
    mv(&mut app, 200.0, 15.0);
    assert!(app.state_f64("v").expect("v") > 40.0);
    app.session.engine.cancel_surface_interactions(1);
    mv(&mut app, 30.0, 15.0);
    assert!(app.state_f64("v").expect("v") > 40.0);
}

#[test]
fn g89_cancelling_one_surface_leaves_a_press_of_another_that_took_nothing_yet() {
    let aul = "use Studio\nColumn #root:\n  Late #w w=200 h=40\n  Slider #s <-> v min=0 max=100 w=200 h=30";
    let mut app = App::new()
        .register_widget("Late", std::sync::Arc::new(TakesLate))
        .load_aul(aul)
        .state("v", 0.0)
        .into_headless()
        .expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    let s = app.layout_rect("s").expect("s");
    let engine = &mut app.session.engine;
    let mut send = |surface, kind, x, y| {
        engine
            .pointer_event_ex(surface, 1, kind, PointerButton::Left, x, y, 0)
            .expect("event");
    };
    send(1, "pointerdown", 30.0, 20.0);
    send(2, "pointerdown", s.x + 20.0, s.y + 15.0);
    app.session.engine.cancel_surface_interactions(2);
    mv(&mut app, 40.0, 20.0);
    let instances = &app.session.engine.instances;
    assert!(instances.capture_owner(1, 1).is_some());
}

/// Takes the pointer in the way its name says, and tells `dragging` about it.
struct Takes(&'static str, PointerButton);

impl axiom_ui::WidgetPaintProvider for Takes {
    fn emit_display_cmds(
        &self,
        _rect: Rect,
        _props: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _state: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _out: &mut Vec<DisplayCmd>,
    ) {
    }

    fn on_pointer_event(
        &self,
        ctx: &mut axiom_ui::WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        let mut tell = |on| {
            let value = axiom_ui::TypedValue::Bool(on);
            ctx.write_proposals.push(("dragging".into(), value));
        };
        if kind == self.0 && (button == self.1 || kind == "wheel") {
            tell(true);
            ctx.request_capture = Some(true);
        } else if kind == "pointercancel" {
            tell(false);
        }
        true
    }
}

fn takes_app(kind: &'static str, button: PointerButton, extra: &str) -> HeadlessApp {
    let aul = format!("use Studio\nColumn #root:\n  Takes #w <-> dragging w=200 h=40 {extra}");
    let mut app = App::new()
        .register_widget("Takes", std::sync::Arc::new(Takes(kind, button)))
        .load_aul(aul)
        .state("dragging", false)
        .into_headless()
        .expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    app
}

#[test]
fn g89_a_capture_goes_by_the_button_the_move_names() {
    let mut app = takes_app("pointermove", PointerButton::Right, "");
    down(&mut app, PointerButton::Left, 30.0, 20.0);
    down(&mut app, PointerButton::Right, 30.0, 20.0);
    app.session
        .pointer_event(1, "pointermove", PointerButton::Right, 40.0, 20.0)
        .expect("move");
    let owner = |app: &HeadlessApp| app.session.engine.instances.capture_owner(1, 1).cloned();
    assert!(owner(&app).is_some());
    up(&mut app, PointerButton::Left, 40.0, 20.0);
    assert!(owner(&app).is_some(), "the right button still holds it");
    up(&mut app, PointerButton::Right, 40.0, 20.0);
    assert!(owner(&app).is_none());
}

#[test]
fn g89_a_capture_goes_by_the_named_button_even_when_it_went_down_elsewhere() {
    let mut app = takes_app(
        "pointermove",
        PointerButton::Right,
        "\n  Box #o hit w=200 h=40",
    );
    down(&mut app, PointerButton::Right, 30.0, 60.0);
    down(&mut app, PointerButton::Left, 30.0, 20.0);
    app.session
        .pointer_event(1, "pointermove", PointerButton::Right, 40.0, 20.0)
        .expect("move");
    up(&mut app, PointerButton::Left, 40.0, 20.0);
    let owner = |app: &HeadlessApp| app.session.engine.instances.capture_owner(1, 1).cloned();
    assert!(owner(&app).is_some(), "the right button still holds it");
    up(&mut app, PointerButton::Right, 40.0, 20.0);
    assert!(owner(&app).is_none());
}

#[test]
fn g89_a_button_pressed_on_nothing_can_take_a_capture_too() {
    let mut app = takes_app("pointermove", PointerButton::Right, "");
    down(&mut app, PointerButton::Right, 30.0, 150.0);
    down(&mut app, PointerButton::Left, 30.0, 20.0);
    app.session
        .pointer_event(1, "pointermove", PointerButton::Right, 40.0, 20.0)
        .expect("move");
    let owner = |app: &HeadlessApp| app.session.engine.instances.capture_owner(1, 1).cloned();
    up(&mut app, PointerButton::Left, 40.0, 20.0);
    assert!(owner(&app).is_some(), "the right button still holds it");
    up(&mut app, PointerButton::Right, 40.0, 20.0);
    assert!(owner(&app).is_none());
}

#[test]
fn g89_a_drag_handed_over_leaves_a_press_of_another_button() {
    let aul = "use Studio\nRow #root:\n  Box #d hit draggable=true drag_kind=\"x\" drag_payload=\"p\" w=100 h=100\n  Box #m hit context_menu=\"menu\" w=100 h=100\n  ContextMenu #menu open=false options=\"One|Two\"";
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(500.0, 200.0).expect("frame");
    down(&mut app, PointerButton::Left, 30.0, 30.0);
    mv(&mut app, 60.0, 30.0);
    down(&mut app, PointerButton::Right, 150.0, 30.0);
    assert!(app.session.take_active_drag(1).is_some());
    up(&mut app, PointerButton::Right, 150.0, 30.0);
    let engine = &app.session.engine;
    let menu = engine.instance_id_by_author("menu").expect("menu");
    let open = engine.instances.state(&menu).and_then(|s| s.get("open"));
    assert_eq!(open, Some(&axiom_ui::TypedValue::Bool(true)));
}

/// Takes the pointer when pressed and asks for it again at every wheel turn.
struct TakesOnWheel;

impl axiom_ui::WidgetPaintProvider for TakesOnWheel {
    fn emit_display_cmds(
        &self,
        _rect: Rect,
        _props: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _state: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _out: &mut Vec<DisplayCmd>,
    ) {
    }

    fn on_pointer_event(
        &self,
        ctx: &mut axiom_ui::WidgetEventCtx<'_>,
        kind: &str,
        _button: PointerButton,
        x: f32,
        _y: f32,
    ) -> bool {
        if kind == "pointerdown" {
            ctx.request_capture = Some(true);
        }
        let at = axiom_ui::TypedValue::Float(x as f64);
        ctx.write_proposals.push(("at".into(), at));
        true
    }

    fn on_wheel(&self, ctx: &mut axiom_ui::WidgetEventCtx<'_>, _dx: f32, _dy: f32) -> bool {
        ctx.request_capture = Some(true);
        true
    }
}

#[test]
fn g89_a_wheel_turn_does_not_take_what_a_pointer_has() {
    let mut app = App::new()
        .register_widget("Turns", std::sync::Arc::new(TakesOnWheel))
        .load_aul("use Studio\nColumn #root:\n  Turns #w <-> at w=200 h=40")
        .state("at", 0.0)
        .into_headless()
        .expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    down(&mut app, PointerButton::Left, 30.0, 20.0);
    let engine = &mut app.session.engine;
    engine.wheel_event(1, 30.0, 20.0, 0.0, 10.0).expect("wheel");
    mv(&mut app, 70.0, 20.0);
    assert_eq!(app.state_f64("at"), Some(70.0));
    up(&mut app, PointerButton::Left, 70.0, 20.0);
    // Nor does it keep a later press out.
    let engine = &mut app.session.engine;
    engine.wheel_event(1, 30.0, 20.0, 0.0, 10.0).expect("wheel");
    down(&mut app, PointerButton::Left, 30.0, 20.0);
    assert_eq!(app.state_f64("at"), Some(30.0));
}

#[test]
fn g89_an_engine_without_a_session_hears_what_a_widget_wrote_when_it_lost_the_pointer() {
    /// A host's handler from before there was an outcome.
    fn on_blur(engine: &mut axiom_ui_core::UnifiedUiEngine, surface: u64) {
        engine.cancel_surface_interactions(surface)
    }
    let ends = |outcome: &axiom_ui::FrameInputOutcome| {
        let writes = &outcome.write_proposals;
        writes
            .iter()
            .any(|w| w.path == "dragging" && matches!(w.value, axiom_ui::TypedValue::Bool(false)))
    };
    for (handed_over, asks) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut app = takes_app("pointerdown", PointerButton::Left, "draggable=true");
        down(&mut app, PointerButton::Left, 30.0, 20.0);
        mv(&mut app, 80.0, 20.0);
        let engine = &mut app.session.engine;
        if handed_over {
            assert!(engine.take_active_drag().is_some());
        } else {
            on_blur(engine, 1);
        }
        let told = if asks {
            engine.take_cancel_outcome()
        } else {
            engine
                .pointer_event_ex(1, 1, "pointermove", PointerButton::None, 5.0, 150.0, 0)
                .expect("move")
        };
        assert!(ends(&told), "{handed_over} {asks}");
        assert!(!ends(&engine.take_cancel_outcome()));
    }
}

#[test]
fn g89_a_double_click_does_not_take_what_another_pointer_has() {
    let mut app = takes_app("doubleclick", PointerButton::Left, "");
    let engine = &mut app.session.engine;
    for (pointer, held) in [(1, false), (1, true), (2, false), (2, true)] {
        for kind in ["pointerdown", "pointerup"] {
            if kind == "pointerdown" || !held {
                engine
                    .pointer_event_ex(1, pointer, kind, PointerButton::Left, 30.0, 20.0, 10)
                    .expect("event");
            }
        }
    }
    assert!(engine.instances.capture_owner(1, 1).is_some());
    assert!(engine.instances.capture_owner(1, 2).is_none());
}

#[test]
fn g89_what_a_widget_writes_when_it_loses_the_pointer_reaches_the_host() {
    for handed_over in [true, false] {
        let mut app = takes_app("pointerdown", PointerButton::Left, "draggable=true");
        down(&mut app, PointerButton::Left, 30.0, 20.0);
        assert_eq!(app.state_bool("dragging"), Some(true));
        if handed_over {
            mv(&mut app, 80.0, 20.0);
            assert!(app.session.take_active_drag(1).is_some());
        } else {
            app.session.cancel_pointer_on_surface(1);
        }
        assert_eq!(app.state_bool("dragging"), Some(false), "{handed_over}");
    }
}

#[test]
fn g89_only_the_left_button_drags_a_slider_or_a_splitter() {
    let aul = r#"
use Studio
Column #root:
  Slider #s <-> v min=0 max=100 w=300 h=30
  Row #r h=60:
    Panel w=100 h=60
    Splitter #bar <-> at unit="px" min=40 max=250 w=10 h=60
"#;
    for (id, key) in [("s", "v"), ("bar", "at")] {
        let mut app = App::new()
            .load_aul(aul)
            .state("v", 50.0)
            .state("at", 100.0)
            .into_headless()
            .expect("headless");
        app.frame(400.0, 200.0).expect("frame");
        let r = app.layout_rect(id).expect("rect");
        let (x, y) = (r.x + 3.0, r.y + 15.0);
        for (button, drags) in [
            (PointerButton::Right, false),
            (PointerButton::Left, true),
            (PointerButton::Right, false),
        ] {
            let before = app.state_f64(key);
            down(&mut app, button, x, y);
            mv(&mut app, x + 3.0, y);
            mv(&mut app, x + 6.0, y);
            up(&mut app, button, x + 6.0, y);
            assert_eq!(app.state_f64(key) != before, drags, "{id} {button:?}");
        }
    }
}

#[test]
fn g89_a_drag_asked_for_while_moving_goes_by_the_button_held_first() {
    let mut app = App::new()
        .register_widget("DragsOnMove", std::sync::Arc::new(DragsOnMove))
        .load_aul("use Studio\nColumn #root:\n  DragsOnMove #d w=200 h=100")
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    down(&mut app, PointerButton::Right, 30.0, 30.0);
    down(&mut app, PointerButton::Left, 30.0, 30.0);
    mv(&mut app, 32.0, 30.0);
    mv(&mut app, 80.0, 30.0);
    assert!(app.active_drag().is_some());
    up(&mut app, PointerButton::Right, 80.0, 30.0);
    assert!(app.active_drag().is_none());
}

#[test]
fn g89_a_disabled_part_of_a_card_leaves_its_click_alone() {
    let aul = r#"
use Studio
Column #root:
  Panel #card hit w=200 h=60 -> open:
    Slider #s <-> v disabled=true min=0 max=100 w=200 h=60
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("v", 0.0)
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    let out = app.click(50.0, 30.0).expect("click");
    let names: Vec<_> = out.emitted_actions.iter().map(|a| &a.name).collect();
    assert_eq!(names, ["open"]);
    assert_eq!(app.state_f64("v"), Some(0.0));
}

#[test]
fn g89_another_button_does_not_replace_a_drag() {
    let mut app = App::new()
        .register_widget("DragsOnAny", std::sync::Arc::new(DragsOnAny))
        .load_aul("use Studio\nColumn #root:\n  DragsOnAny #d w=200 h=100")
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    let dragged = |app: &HeadlessApp| app.active_drag().map(|d| d.payload.data.clone());
    down(&mut app, PointerButton::Left, 30.0, 30.0);
    mv(&mut app, 50.0, 30.0);
    down(&mut app, PointerButton::Right, 50.0, 30.0);
    mv(&mut app, 80.0, 30.0);
    assert_eq!(dragged(&app).as_deref(), Some("Left"));
    up(&mut app, PointerButton::Right, 80.0, 30.0);
    assert_eq!(dragged(&app).as_deref(), Some("Left"));
    // Its release got lost: the next press of the button starts afresh and says so.
    let out = app
        .session
        .pointer_event(1, "pointerdown", PointerButton::Left, 90.0, 30.0)
        .expect("pointerdown");
    assert!(
        matches!(
            out.drag_drop_events.as_slice(),
            [axiom_ui::DragDropEvent::DragCancel { payload, .. }] if payload.data == "Left"
        ),
        "{:?}",
        out.drag_drop_events
    );
    assert_eq!(dragged(&app), None);
}

/// Every button drags something else.
struct DragsOnAny;

impl axiom_ui::WidgetPaintProvider for DragsOnAny {
    fn emit_display_cmds(
        &self,
        _rect: Rect,
        _props: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _state: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _out: &mut Vec<DisplayCmd>,
    ) {
    }

    fn on_pointer_event(
        &self,
        ctx: &mut axiom_ui::WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        if kind == "pointerdown" {
            ctx.start_drag = Some(axiom_ui::DragPayload {
                kind: "asset".into(),
                data: format!("{button:?}"),
                label: String::new(),
            });
        }
        true
    }
}

/// Takes the pointer on the left button and lets it go on any release.
struct LetsGo;

impl axiom_ui::WidgetPaintProvider for LetsGo {
    fn accessible_role(&self) -> Option<&'static str> {
        Some("button")
    }

    fn emit_display_cmds(
        &self,
        _rect: Rect,
        _props: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _state: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _out: &mut Vec<DisplayCmd>,
    ) {
    }

    fn on_pointer_event(
        &self,
        ctx: &mut axiom_ui::WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        match kind {
            "pointerdown" if button == PointerButton::Left => ctx.request_capture = Some(true),
            "pointerup" => ctx.request_capture = Some(false),
            "pointermove" => {
                let n = ctx
                    .state
                    .get("moves")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                ctx.state
                    .insert("moves".into(), axiom_ui::TypedValue::Int(n as i64 + 1));
            }
            _ => {}
        }
        true
    }
}

/// Starts its drag with the right button.
struct DragsOnRight;

impl axiom_ui::WidgetPaintProvider for DragsOnRight {
    fn emit_display_cmds(
        &self,
        _rect: Rect,
        _props: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _state: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _out: &mut Vec<DisplayCmd>,
    ) {
    }

    fn on_pointer_event(
        &self,
        ctx: &mut axiom_ui::WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        if kind == "pointerdown" && button == PointerButton::Right {
            ctx.start_drag = Some(axiom_ui::DragPayload {
                kind: "asset".into(),
                data: "a".into(),
                label: "a".into(),
            });
        }
        true
    }
}

/// Asks for its drag while the pointer moves, as a widget with its own threshold does.
struct DragsOnMove;

impl axiom_ui::WidgetPaintProvider for DragsOnMove {
    fn emit_display_cmds(
        &self,
        _rect: Rect,
        _props: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _state: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _out: &mut Vec<DisplayCmd>,
    ) {
    }

    fn on_pointer_event(
        &self,
        ctx: &mut axiom_ui::WidgetEventCtx<'_>,
        kind: &str,
        _button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        if kind == "pointermove" && ctx.pressed && ctx.active_drag.is_none() {
            ctx.start_drag = Some(axiom_ui::DragPayload {
                kind: "asset".into(),
                data: "a".into(),
                label: "a".into(),
            });
        }
        true
    }
}

#[test]
fn g89_a_drag_asked_for_while_moving_ends_with_the_left_button() {
    let mut app = App::new()
        .register_widget("DragsOnMove", std::sync::Arc::new(DragsOnMove))
        .load_aul("use Studio\nColumn #root:\n  DragsOnMove #d w=200 h=100")
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    down(&mut app, PointerButton::Left, 30.0, 30.0);
    mv(&mut app, 32.0, 30.0);
    // Asked for again on every move until the threshold is passed at once.
    mv(&mut app, 80.0, 30.0);
    assert!(app.active_drag().is_some());
    up(&mut app, PointerButton::Left, 80.0, 30.0);
    assert!(app.active_drag().is_none());
}

fn list(items: &[&str]) -> axiom_ui::TypedValue {
    axiom_ui::TypedValue::List(
        items
            .iter()
            .map(|s| {
                let mut rec = indexmap::IndexMap::new();
                for key in ["id", "label", "value", "text"] {
                    rec.insert(key.to_string(), axiom_ui::TypedValue::String(s.to_string()));
                }
                axiom_ui::TypedValue::Record(rec)
            })
            .collect(),
    )
}

#[test]
fn g89_another_pointer_does_not_disturb_a_captured_field() {
    let mut app = input_app("hello world", 220);
    let r = app.layout_rect("f").expect("f");
    let y = r.y + 15.0;
    let engine = &mut app.session.engine;
    let mut send = |pointer, kind, button, x| {
        engine
            .pointer_event_ex(1, pointer, kind, button, x, y, 0)
            .expect(kind);
    };
    send(1, "pointerdown", PointerButton::Left, r.x + 8.0);
    send(2, "pointermove", PointerButton::None, r.x + 60.0);
    send(2, "pointerdown", PointerButton::Left, r.x + 60.0);
    send(2, "pointerup", PointerButton::Left, r.x + 60.0);
    send(1, "pointermove", PointerButton::None, r.right() + 50.0);
    send(1, "pointerup", PointerButton::Left, r.right() + 50.0);
    assert_eq!(copied(&mut app).as_deref(), Some("hello world"));
}

#[test]
fn g89_another_button_does_not_end_a_scroll_bar_drag_or_a_drop() {
    let aul = r#"
use Studio
Row #root:
  ScrollView #list w=200 h=100:
    Column #tall w=150 h=900
  Panel #card hit draggable=true drag_kind="card" drag_payload="c1" w=80 h=60
  Panel #slot hit drop_target=true drop_accept="card" w=80 h=60
"#;
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(500.0, 200.0).expect("frame");
    let r = app.layout_rect("list").expect("list");
    down(&mut app, PointerButton::Left, r.right() - 4.0, r.y + 10.0);
    mv(&mut app, r.right() - 4.0, r.y + 20.0);
    down(&mut app, PointerButton::Right, r.right() - 4.0, r.y + 20.0);
    up(&mut app, PointerButton::Right, r.right() - 4.0, r.y + 20.0);
    mv(&mut app, r.right() + 150.0, r.y + 60.0);
    let (_, sy) = app.scroll_offset("list").expect("offset");
    assert!(sy > 300.0, "the bar is still held: {sy}");
    up(&mut app, PointerButton::Left, r.right() + 150.0, r.y + 60.0);

    let c = app.layout_rect("card").expect("card");
    let s = app.layout_rect("slot").expect("slot");
    down(&mut app, PointerButton::Left, c.x + 10.0, c.y + 10.0);
    mv(&mut app, c.x + 30.0, c.y + 10.0);
    assert!(app.active_drag().is_some());
    down(&mut app, PointerButton::Right, c.x + 30.0, c.y + 10.0);
    up(&mut app, PointerButton::Right, c.x + 30.0, c.y + 10.0);
    assert!(app.active_drag().is_some(), "still dragging the card");
    mv(&mut app, s.x + 10.0, s.y + 10.0);
    let out = app
        .session
        .pointer_event(1, "pointerup", PointerButton::Left, s.x + 10.0, s.y + 10.0)
        .expect("drop");
    assert!(out.drag_drop_events.iter().any(
        |e| matches!(e, axiom_ui::DragDropEvent::Drop { target_id, .. } if target_id == "slot")
    ));
    assert!(app.active_drag().is_none());
}

// ---------------------------------------------------------------------------------------------
// G-91: wrapped text is measured with the width its column gets
// ---------------------------------------------------------------------------------------------

const LONG: &str = "The base revision of this proposal is older than the live revision, so it has to be checked again before it can be applied.";

#[test]
fn g91_wrapped_text_in_side_by_side_columns_keeps_its_height() {
    for (kind, open) in [("Row #r fill", "fill"), ("Grid #r cols=2 fill", "")] {
        let aul = format!(
            r#"
use Studio
Column #root:
  {kind}:
    Column #left {open}:
      Text "left"
    Column #right {open}:
      Text #warn "{LONG}" wrap=true
      Text #next "next"
"#
        );
        let mut app = App::new().load_aul(aul).into_headless().expect("headless");
        app.frame(900.0, 400.0).expect("frame");
        let col = app.layout_rect("right").expect("right");
        let warn = app.layout_rect("warn").expect("warn");
        let next = app.layout_rect("next").expect("next");
        let fonts: &FontSystem = app.session.fonts.as_ref();
        let (_, one) = fonts.measure_text("x", "sans", 14.0, None);
        assert!(col.w < 460.0, "{kind}: half the row: {col:?}");
        assert!(
            warn.h > one * 1.7,
            "{kind}: two lines need two lines of height: {warn:?} (one line {one})"
        );
        assert!(
            next.y >= warn.bottom() - 0.01,
            "{kind}: {next:?} is under {warn:?}"
        );
    }
}

#[test]
fn g91_text_with_a_largest_width_breaks_at_that_width() {
    let aul = "use Studio\nColumn #root:\n  Grid #g w=240 cols=2:\n    Text #t \"some words that need two lines\" max_w=120\n    Text \"b\"\n  Text #below \"below\"";
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    let fonts: &FontSystem = app.session.fonts.as_ref();
    let (_, one) = fonts.measure_text("x", "sans", 14.0, None);
    let t = app.layout_rect("t").expect("t");
    let below = app.layout_rect("below").expect("below");
    assert!(t.h > one * 1.7, "{t:?}");
    assert!(below.y + 0.01 >= t.bottom(), "{below:?} {t:?}");
    // A track that is wider than `max_w` is used in full: one line, and no room for a second one.
    let aul = aul
        .replace("cols=2", "cols=[240px,120px]")
        .replace("w=240", "w=360");
    let mut app = App::new()
        .load_aul(aul.as_str())
        .into_headless()
        .expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    let t = app.layout_rect("t").expect("t");
    assert!(t.w > 200.0 && t.h < one * 1.7, "{t:?}");
    let aul = aul.replace("max_w=120", "w=120");
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    let t = app.layout_rect("t").expect("t");
    assert!(t.w > 200.0 && t.h < one * 1.7, "{t:?}");
}

#[test]
fn g91_a_text_wider_than_its_track_reserves_the_lines_it_is_painted_with() {
    let aul = "use Studio\nColumn #root:\n  Grid #g w=100 cols=[100px]:\n    Text #t \"one two three four five six\" w=300 pad=0\n  Button #below \"below\"";
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    let fonts: &FontSystem = app.session.fonts.as_ref();
    let text = "one two three four five six";
    let (_, painted) = fonts.measure_text(text, "sans", 14.0, Some(100.0));
    let t = app.layout_rect("t").expect("t");
    let below = app.layout_rect("below").expect("below");
    assert!(t.w < 101.0 && t.h + 0.01 >= painted, "{t:?} {painted}");
    assert!(below.y + 0.01 >= t.bottom(), "{below:?} {t:?}");
}

#[test]
fn g91_the_layout_follows_a_bound_truncate_and_weight() {
    let aul = "use Studio\nColumn #root:\n  Text #t \"some words that need more lines\" w=100 truncate=@short weight=@weight\n  Row:\n    Text #r \"some words\" weight=@weight";
    let mut app = App::new()
        .load_aul(aul)
        .state("short", true)
        .state("weight", 400.0)
        .into_headless()
        .expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    let one = app.layout_rect("t").expect("t").h;
    let thin = app.layout_rect("r").expect("r").w;
    app.set_state("short", false);
    app.frame(400.0, 200.0).expect("frame");
    let t = app.layout_rect("t").expect("t").h;
    assert!(t > one * 1.7, "{one} {t}");
    app.set_state("weight", 700.0);
    app.frame(400.0, 200.0).expect("frame");
    let bold = app.layout_rect("r").expect("r").w;
    assert!(bold > thin + 0.5, "{thin} {bold}");
}

#[test]
fn g91_a_row_grows_with_the_wrapped_text_inside_it() {
    let aul = format!(
        r#"
use Studio
Column #root:
  Row #r:
    Column #left fill:
      Text "left"
    Column #right fill:
      Text #warn "{LONG}" wrap=true
  Text #below "below"
"#
    );
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    for w in [900.0, 600.0, 1600.0, 900.0] {
        app.frame(w, 400.0).expect("frame");
        let row = app.layout_rect("r").expect("row");
        let warn = app.layout_rect("warn").expect("warn");
        let below = app.layout_rect("below").expect("below");
        assert!(
            row.bottom() + 0.01 >= warn.bottom(),
            "{w}: {row:?} {warn:?}"
        );
        assert!(below.y + 0.01 >= warn.bottom(), "{w}: {below:?} {warn:?}");
        let fonts: &FontSystem = app.session.fonts.as_ref();
        let (_, one) = fonts.measure_text("x", "sans", 14.0, None);
        let lines = (warn.h / one).round();
        let expected = match w as u32 {
            600 => 3.0..=4.0,
            900 => 2.0..=2.0,
            _ => 1.0..=2.0,
        };
        assert!(expected.contains(&lines), "{w}: {lines} lines");
    }
}

#[test]
fn g91_text_cut_off_with_an_ellipsis_stays_one_line_high() {
    let aul = format!(
        "use Studio\nColumn #root:\n  Row #r fill:\n    Column #a fill:\n      Text #cut \"{LONG}\" truncate=true\n    Column #b fill:\n      Text \"b\""
    );
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    let cut = app.layout_rect("cut").expect("cut");
    let fonts: &FontSystem = app.session.fonts.as_ref();
    let (_, one) = fonts.measure_text("x", "sans", 14.0, None);
    assert!(cut.h < one * 1.5, "{cut:?}");
    assert!(cut.w <= 150.5, "{cut:?}");
}

#[test]
fn g91_a_text_that_is_cut_off_leaves_room_for_its_neighbour() {
    let aul = r#"
use Studio
Column #root align=start:
  Row #r w=200 align=start:
    Text #label "wwwwwwwwwwww mmmmmmmmmm" truncate=true pad=0
    Button #ok "ok" w=60 h=24
"#;
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(200.0, 100.0).expect("frame");
    let (label, ok) = (app.layout_rect("label"), app.layout_rect("ok"));
    let (label, ok) = (label.expect("label"), ok.expect("ok"));
    assert!(ok.right() <= 200.5, "{label:?} {ok:?}");
    let fonts: &FontSystem = app.session.fonts.as_ref();
    let (_, one) = fonts.measure_text("w", "sans", 14.0, None);
    assert!(label.h < one * 1.5, "{label:?}");
}

#[test]
fn g91_a_box_without_width_counts_in_a_wrapping_row() {
    let aul = r#"
use Studio
Column #root gap=0:
  WrapRow #r w=200 gap=10:
    Box #a w=0 h=30
    Box #b w=195 h=30
  Box #next w=200 h=20
"#;
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(300.0, 300.0).expect("frame");
    let b = app.layout_rect("b").expect("b");
    let next = app.layout_rect("next").expect("next");
    assert!(next.y >= b.bottom() - 0.01, "{b:?} {next:?}");
}

#[test]
fn g91_a_wrapping_row_in_a_narrow_cell_reserves_the_lines_it_breaks_into() {
    for w in ["w=100", ""] {
        let aul = format!(
            r#"
use Studio
Column #root gap=0:
  Grid #g w=300 cols=[200px,100px] gap=0:
    WrapRow #r {w} gap=0:
      Button #a "a" w=75% h=30
      Button #b "b" w=70 h=30
  Box #next w=300 h=20
"#
        );
        let mut app = App::new().load_aul(aul).into_headless().expect("headless");
        app.frame(400.0, 300.0).expect("frame");
        let b = app.layout_rect("b").expect("b");
        let next = app.layout_rect("next").expect("next");
        assert!(b.y >= 30.0, "wraps: {b:?}");
        assert!(next.y >= b.bottom() - 0.01, "{w}: {b:?} {next:?}");
    }
}

#[test]
fn more_columns_than_a_grid_makes_are_an_error() {
    let app = |n: u32| {
        App::new()
            .load_aul(format!("use Studio\nGrid #g cols={n}:\n  Box #a h=20"))
            .into_headless()
    };
    assert!(app(1024).is_ok());
    let said = app(1025).err().expect("refused").to_string();
    assert!(said.contains("at most 1024"), "{said}");
}

#[test]
fn a_number_of_columns_makes_that_many_columns() {
    let aul = "use Studio\nGrid #g cols=3 gap=10 w=320 h=100:\n  Box #a h=20\n  Box #b h=20\n  Box #c h=20\n  Box #d h=20";
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(320.0, 100.0).expect("frame");
    let at = |id: &str| {
        let r = app.layout_rect(id).expect("rect");
        (r.x, r.y, r.w)
    };
    assert_eq!(at("a"), (0.0, 0.0, 100.0));
    assert_eq!(at("b"), (110.0, 0.0, 100.0));
    assert_eq!(at("c"), (220.0, 0.0, 100.0));
    assert_eq!(at("d"), (0.0, 30.0, 100.0));
}

// ---------------------------------------------------------------------------------------------
// G-92: a field that edits something else forgets its history
// ---------------------------------------------------------------------------------------------

#[test]
fn g92_a_reset_field_cannot_undo_into_the_previous_text() {
    for kind in ["Input", "TextArea", "TextArea doc_id=\"one\""] {
        let (kind, props) = kind.split_once(' ').unwrap_or((kind, ""));
        let aul = format!("use Studio\nColumn #root:\n  {kind} #f <-> v w=200 h=60 {props}");
        let mut app = App::new()
            .load_aul(aul)
            .state("v", "first")
            .into_headless()
            .expect("headless");
        app.frame(300.0, 100.0).expect("frame");
        app.click(150.0, 15.0).expect("focus");
        app.type_text("!").expect("type");
        app.press_key("Home").expect("home");
        app.set_state("v", "second");
        assert!(app.reset_edit_state("f").expect("reset"));
        app.shortcut("Ctrl+Z").expect("undo");
        assert_eq!(app.state_str("v"), Some("second"), "{kind} {props}");
        // The caret is not where it was in the other text, and new edits can be undone.
        app.type_text("?").expect("type");
        assert_eq!(app.state_str("v"), Some("second?"), "{kind} {props}");
        app.shortcut("Ctrl+Z").expect("undo");
        assert_eq!(app.state_str("v"), Some("second"), "{kind} {props}");
        assert!(!app.reset_edit_state("nothing").expect("no such widget"));
    }
}

#[test]
fn g92_a_reset_goes_by_the_document_shown_now() {
    for doc_id in ["doc_id=@doc", ""] {
        reset_before_the_frame_that_shows_it(doc_id);
    }
}

/// Without `doc_id` in the document the host sets it on the widget.
fn reset_before_the_frame_that_shows_it(doc_id: &str) {
    use axiom_ui::TypedValue;
    let aul = format!("use Studio\nColumn #root:\n  TextArea #f <-> v {doc_id} w=200 h=60");
    let mut app = App::new()
        .load_aul(aul)
        .state("v", "")
        .state("tab", "a")
        .into_headless()
        .expect("headless");
    let reactive = &mut app.session.engine.reactive;
    reactive.define_computed("doc", vec!["tab".into()], |deps| {
        let tab = deps[0].as_str().unwrap_or_default();
        Ok(TypedValue::String(format!("doc-{tab}")))
    });
    if doc_id.is_empty() {
        let value = axiom_ui_core::PropValue::Binding("doc".into());
        let of_field = indexmap::IndexMap::from([("doc_id".to_string(), value)]);
        let overrides = &mut app.session.engine.instance_overrides;
        overrides.insert("f".into(), of_field);
    }
    app.frame(300.0, 100.0).expect("frame");
    app.click(150.0, 15.0).expect("focus");
    let open = |app: &mut HeadlessApp, tab: &str, text: &str| {
        app.set_state("tab", tab);
        app.set_state("v", text);
    };
    for tab in ["b", "a"] {
        open(&mut app, tab, tab);
        app.frame(300.0, 100.0).expect("frame");
        app.type_text("!").expect("type");
    }
    // Another text takes the place of document b, which is reset before it is shown.
    open(&mut app, "b", "new");
    assert!(app.reset_edit_state("f").expect("reset"));
    app.frame(300.0, 100.0).expect("frame");
    app.shortcut("Ctrl+Z").expect("undo");
    assert_eq!(app.state_str("v"), Some("new"));
    // Document a still has its history.
    open(&mut app, "a", "a!");
    app.frame(300.0, 100.0).expect("frame");
    app.shortcut("Ctrl+Z").expect("undo");
    assert_eq!(app.state_str("v"), Some("a"));
}

#[test]
fn g92_a_reset_in_a_repeat_goes_by_the_item_shown_now() {
    use axiom_ui::TypedValue;
    let aul = "use Studio\nColumn #root:\n  for item in @items key=item.slot:\n    TextArea <-> v doc_id=@item.doc w=200 h=60";
    let items = |doc: &str| {
        let text = |t: &str| TypedValue::String(t.into());
        TypedValue::List(vec![TypedValue::Record(indexmap::IndexMap::from([
            ("slot".to_string(), text("one")),
            ("doc".to_string(), text(doc)),
        ]))])
    };
    let mut app = App::new()
        .load_aul(aul)
        .state("v", "")
        .state("items", items("a"))
        .into_headless()
        .expect("headless");
    app.frame(300.0, 100.0).expect("frame");
    app.click(150.0, 15.0).expect("focus");
    let focus = app.session.engine.instances.focus.as_ref();
    let field = focus.expect("focus").author_id.clone();
    for doc in ["b", "a"] {
        app.set_state("items", items(doc));
        app.set_state("v", doc);
        app.frame(300.0, 100.0).expect("frame");
        app.type_text("!").expect("type");
    }
    app.set_state("items", items("b"));
    app.set_state("v", "new");
    assert!(app.reset_edit_state(&field).expect("reset"));
    app.frame(300.0, 100.0).expect("frame");
    app.shortcut("Ctrl+Z").expect("undo");
    assert_eq!(app.state_str("v"), Some("new"));
    app.set_state("items", items("a"));
    app.set_state("v", "a!");
    app.frame(300.0, 100.0).expect("frame");
    app.shortcut("Ctrl+Z").expect("undo");
    assert_eq!(app.state_str("v"), Some("a"));
}

#[test]
fn g92_a_repeat_over_a_computed_list_follows_it() {
    use axiom_ui::TypedValue;
    let aul = "use Studio\nColumn #root:\n  for item in @fields key=item.slot:\n    TextArea <-> v doc_id=@item.doc w=200 h=60";
    let mut app = App::new()
        .load_aul(aul)
        .state("v", "")
        .state("doc", "a")
        .into_headless()
        .expect("headless");
    let reactive = &mut app.session.engine.reactive;
    reactive.define_computed("fields", vec!["doc".into()], |deps| {
        Ok(TypedValue::List(vec![TypedValue::Record(
            indexmap::IndexMap::from([
                ("slot".to_string(), TypedValue::String("one".into())),
                ("doc".to_string(), deps[0].clone()),
            ]),
        )]))
    });
    app.frame(300.0, 100.0).expect("frame");
    app.click(150.0, 15.0).expect("focus");
    let focus = app.session.engine.instances.focus.as_ref();
    let field = focus.expect("focus").author_id.clone();
    for doc in ["b", "a"] {
        app.set_state("doc", doc);
        app.set_state("v", doc);
        app.frame(300.0, 100.0).expect("frame");
        app.type_text("!").expect("type");
    }
    app.set_state("doc", "b");
    app.set_state("v", "new");
    assert!(app.reset_edit_state(&field).expect("reset"));
    app.frame(300.0, 100.0).expect("frame");
    app.shortcut("Ctrl+Z").expect("undo");
    assert_eq!(app.state_str("v"), Some("new"));
    app.set_state("doc", "a");
    app.set_state("v", "a!");
    app.frame(300.0, 100.0).expect("frame");
    app.shortcut("Ctrl+Z").expect("undo");
    assert_eq!(app.state_str("v"), Some("a"));
}

#[test]
fn g92_nothing_is_reset_while_a_binding_has_an_error() {
    use axiom_ui::TypedValue;
    for repeated in [true, false] {
        let field = "TextArea <-> v doc_id=@item.doc w=200 h=60";
        let aul = if repeated {
            format!("use Studio\nColumn #root:\n  for item in @fields key=item.slot:\n    {field}")
        } else {
            format!(
                "use Studio\nColumn #root:\n  {}",
                field.replace("@item.doc", "@doc")
            )
        };
        let item = |doc: &str| {
            let of = |v: &str| TypedValue::String(v.into());
            TypedValue::List(vec![TypedValue::Record(indexmap::IndexMap::from([
                ("slot".to_string(), of("one")),
                ("doc".to_string(), of(doc)),
            ]))])
        };
        let mut app = App::new()
            .load_aul(aul)
            .state("v", "")
            .state("doc", "a")
            .state("fields", item("a"))
            .state("broken", false)
            .into_headless()
            .expect("headless");
        let reactive = &mut app.session.engine.reactive;
        reactive.define_computed("other", vec!["broken".into()], |deps| match deps[0] {
            TypedValue::Bool(true) => Err(axiom_ui_core::UiError::code("broken", "for now")),
            _ => Ok(TypedValue::Int(1)),
        });
        app.frame(300.0, 100.0).expect("frame");
        app.click(150.0, 15.0).expect("focus");
        let focus = app.session.engine.instances.focus.as_ref();
        let id = focus.expect("focus").author_id.clone();
        app.type_text("!").expect("type");
        app.set_state("doc", "b");
        app.set_state("fields", item("b"));
        app.set_state("broken", true);
        assert!(!app.session.reset_edit_state(1, &id), "{repeated}");
        // The document that was shown keeps its history.
        for (path, value) in [
            ("doc", TypedValue::String("a".into())),
            ("fields", item("a")),
        ] {
            app.set_state(path, value);
        }
        app.set_state("broken", false);
        app.frame(300.0, 100.0).expect("frame");
        app.shortcut("Ctrl+Z").expect("undo");
        assert_eq!(app.state_str("v"), Some(""), "{repeated}");
        assert!(app.session.reset_edit_state(1, &id));
    }
}

#[test]
fn g92_a_field_hidden_by_its_condition_is_reset_too() {
    let aul = "use Studio\nColumn #root:\n  TextArea #f <-> v doc_id=\"a\" w=200 h=60";
    let mut app = App::new()
        .load_aul(aul)
        .state("v", "")
        .state("show", true)
        .into_headless()
        .expect("headless");
    // A host can set it on the field itself; `if` in a document wraps the field.
    let mut next = app.session.engine.template.clone();
    next.revision += 1;
    next.root.children[0].condition = Some("@show".into());
    app.session.engine.update_template(next).expect("template");
    app.frame(300.0, 100.0).expect("frame");
    app.click(150.0, 15.0).expect("focus");
    app.type_text("!").expect("type");
    app.set_state("show", false);
    app.frame(300.0, 100.0).expect("frame");
    assert!(app.layout_rect("f").is_none_or(|r| r.h <= 0.0));
    assert!(app.reset_edit_state("f").expect("reset"));
    app.set_state("show", true);
    app.frame(300.0, 100.0).expect("frame");
    app.click(150.0, 15.0).expect("focus");
    app.shortcut("Ctrl+Z").expect("undo");
    assert_eq!(app.state_str("v"), Some("!"));
}

// ---------------------------------------------------------------------------------------------
// G-93: a wheel turn that a leaf on top of a list does not use reaches the list
// ---------------------------------------------------------------------------------------------

fn wheel_aul(on_top: &str) -> String {
    format!(
        r#"
use Studio
Overlay #root w=300 h=200:
  ScrollView #list w=300 h=200:
    Column #tall w=250 h=900
{on_top}
"#
    )
}

#[test]
fn g93_the_wheel_goes_through_a_leaf_that_does_not_use_it() {
    for top in [
        "  Input #edit w=120 h=30\n  Text #tag \"x\" bg=#203040 w=40 h=20",
        "  Button #edit \"ok\" w=120 h=30",
        "  ComboBox #edit options=\"a|b|c\" w=120 h=30",
    ] {
        let mut app = App::new()
            .load_aul(wheel_aul(top))
            .into_headless()
            .expect("headless");
        app.frame(300.0, 200.0).expect("frame");
        app.wheel(20.0, 10.0, 0.0, -50.0).expect("wheel");
        assert_eq!(app.scroll_offset("list"), Some((0.0, 50.0)), "{top}");
    }
}

#[test]
fn g93_the_wheel_passes_a_list_that_takes_no_pointer() {
    for (events, inner, at) in [
        ("pointer_events=none", "", 0.0),
        ("pointer_events=none", "pointer_events=auto", 50.0),
        ("", "", 50.0),
    ] {
        let aul = format!(
            r#"
use Studio
Overlay #root w=300 h=200:
  ScrollView #list {events} w=300 h=200:
    Column #tall {inner} w=250 h=900
"#
        );
        let mut app = App::new().load_aul(aul).into_headless().expect("headless");
        app.frame(300.0, 200.0).expect("frame");
        app.wheel(20.0, 10.0, 0.0, -50.0).expect("wheel");
        let y = app.scroll_offset("list").map_or(0.0, |(_, y)| y);
        assert_eq!(y, at, "{events} {inner}");
    }
}

#[test]
fn g93_the_wheel_stops_at_a_scrim_between_a_leaf_and_a_list() {
    let list = "  ScrollView #list w=300 h=200:\n    Column #tall w=250 h=900\n";
    let button = "  Button #ok \"ok\" w=80 h=30";
    let scrim = "  Box #scrim bg=#00000080 w=300 h=200\n";
    for (stack, at) in [
        (format!("{list}{scrim}{button}"), 0.0),
        // Painted beneath the list it is not in the way.
        (format!("{scrim}{list}{button}"), 50.0),
        (format!("{list}{button}"), 50.0),
    ] {
        let mut app = App::new()
            .load_aul(format!("use Studio\nOverlay #root w=300 h=200:\n{stack}"))
            .into_headless()
            .expect("headless");
        app.frame(300.0, 200.0).expect("frame");
        app.wheel(20.0, 10.0, 0.0, -50.0).expect("wheel");
        let y = app.scroll_offset("list").map_or(0.0, |(_, y)| y);
        assert_eq!(y, at, "{stack}");
    }
}

#[test]
fn g93_the_wheel_does_not_scroll_a_hidden_field() {
    let aul = r#"
use Studio
Overlay #root w=300 h=200:
  TextArea #t <-> v visible=@on w=300 h=160
"#;
    for on in [true, false] {
        let mut app = App::new()
            .load_aul(aul)
            .state("v", code(60))
            .state("on", on)
            .into_headless()
            .expect("headless");
        app.frame(300.0, 200.0).expect("frame");
        app.wheel(100.0, 50.0, 0.0, -80.0).expect("wheel");
        assert_eq!(scroll_y(&app) > 0.0, on);
    }
}

#[test]
fn g93_containers_and_open_drop_downs_keep_the_wheel() {
    for top in [
        "  Panel #dialog hit w=120 h=100:\n    Input #edit w=100 h=30",
        "  Box #scrim hit bg=#00000080 w=300 h=200",
        "  ComboBox #edit options=\"a|b|c\" w=120 h=30",
        "  ComboBox #edit options=@choices w=120 h=30",
        "  Tile #empty w=120 h=100",
    ] {
        let mut app = App::new()
            .register_container_widget("Tile", None, std::sync::Arc::new(LetsGo))
            .load_aul(wheel_aul(top))
            .state(
                "choices",
                axiom_ui::TypedValue::List(
                    ["a", "b", "c"]
                        .map(|s| axiom_ui::TypedValue::String(s.into()))
                        .to_vec(),
                ),
            )
            .into_headless()
            .expect("headless");
        app.frame(300.0, 200.0).expect("frame");
        let combo = top.contains("ComboBox");
        let y = if combo {
            app.click(20.0, 15.0).expect("open");
            app.frame(300.0, 200.0).expect("frame");
            45.0
        } else {
            10.0
        };
        app.wheel(20.0, y, 0.0, -50.0).expect("wheel");
        assert_eq!(app.scroll_offset("list"), Some((0.0, 0.0)), "{top}");
    }
}

// ---------------------------------------------------------------------------------------------
// G-94: no room is not an error
// ---------------------------------------------------------------------------------------------

#[test]
fn g94_a_part_without_room_leaves_the_rest_of_the_interface_alone() {
    let aul = r#"
use Studio
Column #root:
  Row #bar h=40:
    Button #ok "OK"
  ScrollView #list fill:
    Text "row"
  Overlay #over fill clip=true:
    Input #edit w=100 h=30
"#;
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    for h in [40.0, 40.5, 41.0, 12.0, 300.0, 40.0] {
        let dl = app
            .frame(200.0, h)
            .unwrap_or_else(|e| panic!("height {h}: {e}"));
        assert!(!dl.commands.is_empty());
    }
    assert_eq!(app.layout_rect("list").map(|r| r.h), Some(0.0));
    let dl = app.frame(200.0, 40.0).expect("frame");
    CpuReferenceRenderer::new(app.session.fonts.as_ref())
        .render(&dl)
        .expect("cpu");
}

/// Every built-in kind paints without an error in any room, down to none at all.
#[test]
fn g94_what_a_layer_without_room_does_not_show_cannot_be_clicked() {
    let child = ":\n    Button #over text=\"b\" w=100 h=40 -> over";
    let own = " #over hit_polygon=\"0,0 100,0 100,40 0,40\" bg=#ff0000 -> over";
    for (w, layer, hidden) in [
        (0, child, true),
        (150, child, false),
        (0, own, true),
        (150, own, false),
    ] {
        let aul = format!(
            "use Studio\nOverlay #root:\n  Button #under text=\"a\" w=100 h=40 -> under\n  Box w={w} h=100 opacity=0.5{layer}"
        );
        let mut app = App::new().load_aul(aul).into_headless().expect("headless");
        app.frame(300.0, 200.0).expect("frame");
        let hit = app.session.engine.hit_test_query(20.0, 20.0);
        let expected = if hidden { "under" } else { "over" };
        assert_eq!(hit.map(|h| h.author_id).as_deref(), Some(expected));
    }
}

#[test]
fn g94_every_kind_can_be_squeezed_to_nothing() {
    let app = App::new()
        .load_aul("use Studio\nColumn #root")
        .into_headless()
        .expect("headless");
    let kinds: Vec<_> = app
        .session
        .engine
        .catalog
        .all_node_kinds()
        .cloned()
        .collect();
    assert!(kinds.len() > 40);
    let mut failed = Vec::new();
    for kind in kinds {
        let aul = format!(
            "use Studio\nColumn #root:\n  Box #host w=@b.w h=@b.h:\n    {} #it w=@b.w h=@b.h",
            kind.kind
        );
        let Ok(mut app) = App::new()
            .load_aul(aul)
            .state("b.w", 100.0)
            .state("b.h", 100.0)
            .into_headless()
        else {
            continue;
        };
        for (w, h) in [
            (100.0, 100.0),
            (0.0, 100.0),
            (100.0, 0.0),
            (0.0, 0.0),
            (1.0, 1.0),
            (3.0, 60.0),
            (60.0, 3.0),
            (9.0, 9.0),
        ] {
            app.set_state("b.w", w);
            app.set_state("b.h", h);
            if let Err(e) = app.frame(300.0, 300.0) {
                failed.push(format!("{} at {w}x{h}: {e}", kind.kind));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

// ---------------------------------------------------------------------------------------------
// G-95 / G-96: selecting with the mouse in `Input`, and text longer than the field
// ---------------------------------------------------------------------------------------------

fn input_app(value: &str, w: u32) -> HeadlessApp {
    let aul = format!("use Studio\nColumn #root pad=10:\n  Input #f <-> v w={w} h=30");
    let mut app = App::new()
        .load_aul(aul)
        .state("v", value)
        .into_headless()
        .expect("headless");
    app.frame(500.0, 200.0).expect("frame");
    app
}

#[test]
fn g95_dragging_selects_text_in_an_input() {
    let text = "hello world";
    let mut app = input_app(text, 220);
    let r = app.layout_rect("f").expect("f");
    let x = |b: usize, app: &HeadlessApp| r.x + 8.0 + caret_x(app, text, b);
    let (w, end, early) = (x(6, &app), x(text.len(), &app), x(2, &app));
    let y = r.y + 15.0;
    // Hovering without a button selects nothing.
    mv(&mut app, w, y);
    mv(&mut app, end, y);
    down(&mut app, PointerButton::Left, w, y);
    mv(&mut app, w + 12.0, y);
    app.frame(500.0, 200.0).expect("a frame between two moves");
    // The pointer may leave the field before the release.
    mv(&mut app, end + 60.0, y + 70.0);
    up(&mut app, PointerButton::Left, end + 60.0, y + 70.0);
    assert_eq!(copied(&mut app).as_deref(), Some("world"));
    // Released: moving on changes nothing.
    mv(&mut app, early, y);
    assert_eq!(copied(&mut app).as_deref(), Some("world"));
    // Backwards, over a wide character.
    app.set_state("v", "a漢字b");
    app.frame(500.0, 200.0).expect("frame");
    let b = r.x + 8.0 + caret_x(&app, "a漢字b", 7);
    let a = r.x + 8.0 + caret_x(&app, "a漢字b", 1);
    down(&mut app, PointerButton::Left, b, y);
    mv(&mut app, a, y);
    up(&mut app, PointerButton::Left, a, y);
    assert_eq!(copied(&mut app).as_deref(), Some("漢字"));
    app.type_text("Z").expect("type");
    assert_eq!(app.state_str("v"), Some("aZb"));
}

#[test]
fn g95_selecting_inside_a_draggable_card_does_not_drag_the_card() {
    let aul = r#"
use Studio
Column #root pad=10:
  Panel #card hit draggable=true drag_kind="card" w=300 h=80:
    Input #f <-> v w=220 h=30
"#;
    let mut app = App::new()
        .load_aul(aul)
        .state("v", "hello world")
        .into_headless()
        .expect("headless");
    app.frame(500.0, 200.0).expect("frame");
    let r = app.layout_rect("f").expect("f");
    down(&mut app, PointerButton::Left, r.x + 9.0, r.y + 15.0);
    mv(&mut app, r.x + 60.0, r.y + 15.0);
    assert!(app.active_drag().is_none());
    up(&mut app, PointerButton::Left, r.x + 60.0, r.y + 15.0);
    assert!(copied(&mut app).is_some());
    // The card itself still drags.
    let c = app.layout_rect("card").expect("card");
    down(
        &mut app,
        PointerButton::Left,
        c.right() - 10.0,
        c.bottom() - 10.0,
    );
    mv(&mut app, c.right() - 40.0, c.bottom() - 10.0);
    assert!(app.active_drag().is_some());
}

#[test]
fn g96_a_long_text_scrolls_with_the_caret() {
    let text = "0123456789".repeat(8);
    let mut app = input_app(&text, 120);
    let r = app.layout_rect("f").expect("f");
    let y = r.y + 15.0;
    app.click(r.x + 10.0, y).expect("focus");
    app.press_key("End").expect("end");
    assert!(caret_seen(&mut app, 500.0, 200.0), "caret after End");
    app.type_text("XYZ").expect("type");
    assert!(caret_seen(&mut app, 500.0, 200.0), "caret after typing");
    let area = app.ime_cursor_area().expect("ime area");
    assert!(area.x >= r.x && area.x <= r.right());
    // A click goes to the character under the pointer, not to one of the first.
    app.click(r.right() - 9.0, y).expect("click the end");
    app.press_key("Backspace").expect("delete");
    assert_eq!(app.state_str("v"), Some(format!("{text}XY").as_str()));
    app.press_key("Home").expect("home");
    assert!(caret_seen(&mut app, 500.0, 200.0), "caret after Home");
    app.type_text("A").expect("type");
    assert_eq!(app.state_str("v"), Some(format!("A{text}XY").as_str()));
    // A shorter text put there by the host is shown from its start.
    app.press_key("End").expect("end");
    app.set_state("v", "ab");
    app.click(r.x + 8.0, y).expect("start");
    app.type_text("-").expect("type");
    assert_eq!(app.state_str("v"), Some("-ab"));
}

#[test]
fn g96_the_ime_rect_follows_a_long_composition() {
    let mut app = input_app("", 80);
    let r = app.layout_rect("f").expect("f");
    app.click(r.x + 10.0, r.y + 15.0).expect("focus");
    let before = app.ime_cursor_area().expect("area");
    app.session.ime_preedit(1, "a long composition here", None);
    let after = app.ime_cursor_area().expect("area");
    assert!(before.x > r.x + 7.0);
    let dl = app.frame(500.0, 200.0).expect("frame");
    let mut lines = Vec::new();
    caret_lines(&dl.commands, None, &mut lines);
    let painted = lines.last().expect("caret").0.x;
    assert!((after.x - painted).abs() < 4.5, "{after:?} {painted}");
    assert!(after.x > before.x + 30.0, "{before:?} {after:?}");
}

#[test]
fn g96_the_caret_stays_in_view_when_the_field_gets_narrower() {
    let aul = "use Studio\nRow #root:\n  Input #f <-> v fill h=30";
    for text in ["0123456789".repeat(12), "0123456789".repeat(4)] {
        for by_key in [true, false] {
            let mut app = App::new()
                .load_aul(aul)
                .state("v", text.as_str())
                .into_headless()
                .expect("headless");
            app.frame(500.0, 100.0).expect("frame");
            app.click(250.0, 15.0).expect("focus");
            if by_key {
                app.shortcut("End").expect("end");
            }
            for w in [500.0, 180.0, 90.0, 400.0] {
                assert!(caret_seen(&mut app, w, 100.0), "{w} {by_key}");
            }
            // Clicking goes by what is painted.
            app.frame(120.0, 100.0).expect("frame");
            let at = app.ime_cursor_area().expect("area").x;
            app.click(at + 1.0, 15.0).expect("click");
            let again = app.ime_cursor_area().expect("area").x;
            assert!((at - again).abs() < 0.6, "{at} {again} {by_key}");
        }
    }
}

#[test]
fn g96_the_caret_stays_in_view_when_the_font_changes() {
    let aul = "use Studio\nRow #root:\n  Input #f <-> v font=@size font_family=@family w=200 h=30";
    let mut app = App::new()
        .load_aul(aul)
        .state("v", "0123456789".repeat(12).as_str())
        .state("size", 20.0)
        .state("family", "monospace")
        .into_headless()
        .expect("headless");
    app.frame(300.0, 100.0).expect("frame");
    app.click(100.0, 15.0).expect("focus");
    for _ in 0..60 {
        app.shortcut("ArrowRight").expect("right");
    }
    for (size, family) in [(20.0, "monospace"), (9.0, "monospace"), (24.0, "sans")] {
        app.set_state("size", size);
        app.set_state("family", family);
        assert!(caret_seen(&mut app, 300.0, 100.0), "{size} {family}");
    }
}

#[test]
fn g96_the_caret_stays_in_view_when_the_text_is_replaced() {
    let (wide, narrow) = ("W".repeat(40), "i".repeat(40));
    let rest = "0123456789".repeat(12);
    for (first, second) in [(&wide, &narrow), (&narrow, &wide)] {
        let mut app = input_app(&format!("{first}{rest}"), 260);
        app.click(20.0, 25.0).expect("focus");
        app.press_key("Home").expect("home");
        for _ in 0..40 {
            app.shortcut("ArrowRight").expect("right");
        }
        assert!(caret_seen(&mut app, 500.0, 200.0));
        app.set_state("v", format!("{second}{rest}").as_str());
        assert!(caret_seen(&mut app, 500.0, 200.0), "{second}");
    }
}

#[test]
fn g96_a_click_while_composing_goes_by_what_is_painted() {
    let text = "0123456789012345";
    // In the narrow field the composition scrolls the text.
    for (width, preedit) in [(150, "a long composition"), (400, "ab")] {
        for (digits_from_composition, expected) in [(-2.0, 8.0), (3.0, 13.0)] {
            let mut app = input_app(text, width);
            let r = app.layout_rect("f").expect("f");
            let y = r.y + 15.0;
            app.click(r.x + 8.0 + caret_x(&app, text, 10), y)
                .expect("click");
            app.session.ime_preedit(1, preedit, None);
            let end = app.ime_cursor_area().expect("area").x;
            let digit = caret_x(&app, text, 1);
            let at = if digits_from_composition < 0.0 {
                end - caret_x(&app, preedit, preedit.len()) + digits_from_composition * digit
            } else {
                end + digits_from_composition * digit
            };
            if at > r.right() {
                continue;
            }
            assert!(at > r.x, "{at}");
            app.click(at, y).expect("click");
            app.session.ime_preedit(1, "", None);
            assert_eq!(widget_state(&app, "f", "caret"), Some(expected), "{width}");
            assert!(caret_seen(&mut app, 500.0, 200.0));
        }
    }
}

#[test]
fn g96_dragging_past_the_edge_scrolls() {
    let text = "0123456789".repeat(8);
    let mut app = input_app(&text, 120);
    let r = app.layout_rect("f").expect("f");
    let y = r.y + 15.0;
    down(&mut app, PointerButton::Left, r.x + 8.0, y);
    for _ in 0..60 {
        mv(&mut app, r.right() + 30.0, y);
    }
    assert!(caret_seen(&mut app, 500.0, 200.0));
    up(&mut app, PointerButton::Left, r.right() + 30.0, y);
    assert_eq!(copied(&mut app), Some(text));
}

// ---------------------------------------------------------------------------------------------
// G-121: tooltips come back after a click, and follow the thing under the pointer
// ---------------------------------------------------------------------------------------------

#[test]
fn g121_a_tooltip_comes_back_after_a_click() {
    let aul = r#"
use Studio
Column #root pad=10:
  Panel #canvas tooltip="help" w=200 h=100
"#;
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    mv(&mut app, 50.0, 50.0);
    app.step_ms(500.0, 400.0, 200.0).expect("wait");
    assert_eq!(app.session.engine.active_tooltip().as_deref(), Some("help"));
    down(&mut app, PointerButton::Left, 50.0, 50.0);
    app.step_ms(900.0, 400.0, 200.0).expect("held");
    mv(&mut app, 60.0, 50.0);
    app.step_ms(900.0, 400.0, 200.0).expect("held");
    assert_eq!(app.session.engine.active_tooltip(), None, "not while held");
    up(&mut app, PointerButton::Left, 60.0, 50.0);
    app.step_ms(900.0, 400.0, 200.0).expect("still");
    assert_eq!(
        app.session.engine.active_tooltip(),
        None,
        "not without a move"
    );
    mv(&mut app, 70.0, 50.0);
    assert_eq!(app.session.engine.active_tooltip(), None, "not at once");
    app.step_ms(500.0, 400.0, 200.0).expect("wait");
    assert_eq!(app.session.engine.active_tooltip().as_deref(), Some("help"));
}

#[test]
fn g121_another_thing_in_the_same_widget_waits_for_its_own_tooltip() {
    use axiom_ui::TypedValue;
    let problem = |line: i64, message: &str| {
        let mut rec = indexmap::IndexMap::new();
        rec.insert("line".to_string(), TypedValue::Int(line));
        rec.insert("col".to_string(), TypedValue::Int(0));
        rec.insert("end_col".to_string(), TypedValue::Int(8));
        rec.insert(
            "message".to_string(),
            TypedValue::String(message.to_string()),
        );
        TypedValue::Record(rec)
    };
    let mut app = App::new()
        .load_aul(
            "use Studio\nColumn #root:\n  TextArea #t diagnostics=@problems <-> v w=300 h=160",
        )
        .state("v", code(5))
        .state(
            "problems",
            TypedValue::List(vec![problem(0, "first"), problem(2, "second")]),
        )
        .into_headless()
        .expect("headless");
    app.frame(500.0, 300.0).expect("frame");
    let shown = |app: &HeadlessApp| app.session.engine.active_tooltip();
    let row = |i: f32| 8.0 + LINE_H * (i + 0.5);
    mv(&mut app, 60.0, row(0.0));
    app.step_ms(900.0, 500.0, 300.0).expect("wait");
    assert_eq!(shown(&app).as_deref(), Some("first"));
    mv(&mut app, 60.0, row(2.0));
    assert_eq!(shown(&app), None, "not at once");
    app.step_ms(900.0, 500.0, 300.0).expect("wait");
    assert_eq!(shown(&app).as_deref(), Some("second"));
    mv(&mut app, 60.0, row(1.0));
    app.step_ms(900.0, 500.0, 300.0).expect("wait");
    assert_eq!(shown(&app), None, "nothing to say here");
}

// ---------------------------------------------------------------------------------------------
// G-122: `TextArea` as a code editor
// ---------------------------------------------------------------------------------------------

fn code(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("let line_{i} = {i};"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn area_app(text: &str, extra: &str) -> HeadlessApp {
    let aul = format!("use Studio\nColumn #root pad=10:\n  TextArea #t <-> v w=300 h=160 {extra}");
    let mut app = App::new()
        .load_aul(aul)
        .state("v", text)
        .into_headless()
        .expect("headless");
    app.frame(500.0, 300.0).expect("frame");
    app
}

fn scroll_y(app: &HeadlessApp) -> f64 {
    widget_state(app, "t", "scroll_y").unwrap_or(0.0)
}

const LINE_H: f32 = 21.0; // ceil(13 * 1.54)

#[test]
fn g122_the_caret_stays_in_view_on_the_way_down_and_right() {
    for extra in ["", "word_wrap=true"] {
        let mut app = area_app(&code(60), extra);
        let r = app.layout_rect("t").expect("t");
        app.click(r.x + 60.0, r.y + 12.0).expect("focus");
        for i in 0..59 {
            app.press_key("ArrowDown").expect("down");
            assert!(caret_seen(&mut app, 500.0, 300.0), "{extra} line {i}");
        }
        for i in 0..59 {
            app.press_key("ArrowUp").expect("up");
            assert!(caret_seen(&mut app, 500.0, 300.0), "{extra} line {i}");
        }
        app.type_text(&"wide ".repeat(40)).expect("type");
        assert!(caret_seen(&mut app, 500.0, 300.0), "{extra} wide");
        app.press_key("Home").expect("home");
        assert!(caret_seen(&mut app, 500.0, 300.0), "{extra} home");
    }
}

#[test]
fn g122_dragging_selects_lines() {
    let mut app = area_app(&code(60), "");
    let r = app.layout_rect("t").expect("t");
    let left = r.x + 54.0;
    down(
        &mut app,
        PointerButton::Left,
        left,
        r.y + 8.0 + LINE_H * 1.5,
    );
    mv(&mut app, left + 30.0, r.y + 8.0 + LINE_H * 2.5);
    mv(&mut app, left, r.y + 8.0 + LINE_H * 4.5);
    up(
        &mut app,
        PointerButton::Left,
        left,
        r.y + 8.0 + LINE_H * 4.5,
    );
    app.press_key("Delete").expect("delete");
    let v = app.state_str("v").expect("v").to_string();
    assert!(v.starts_with("let line_0 = 0;\nlet line_4 = 4;\n"), "{v}");
    assert_eq!(v.lines().count(), 57);
    // Past the lower edge the text follows.
    down(&mut app, PointerButton::Left, left, r.y + 12.0);
    for _ in 0..80 {
        mv(&mut app, left + 900.0, r.bottom() + 25.0);
    }
    up(
        &mut app,
        PointerButton::Left,
        left + 900.0,
        r.bottom() + 25.0,
    );
    assert_eq!(copied(&mut app), Some(v));
}

#[test]
fn g122_the_wheel_stops_at_the_last_line_and_the_bar_can_be_dragged() {
    let mut app = area_app(&code(60), "");
    let r = app.layout_rect("t").expect("t");
    let max = (60.0 * LINE_H + 16.0 - r.h) as f64;
    app.wheel(r.x + 100.0, r.y + 50.0, 0.0, -90_000.0)
        .expect("wheel");
    assert!(
        (scroll_y(&app) - max).abs() < 0.6,
        "{} {max}",
        scroll_y(&app)
    );
    app.wheel(r.x + 100.0, r.y + 50.0, 0.0, 90_000.0)
        .expect("wheel");
    assert_eq!(scroll_y(&app), 0.0);
    // Pressing the thumb does not move the text; dragging it to the end shows the last line.
    let bar = r.right() - 5.0;
    down(&mut app, PointerButton::Left, bar, r.y + 10.0);
    assert_eq!(scroll_y(&app), 0.0);
    mv(&mut app, bar + 50.0, r.y + 40.0);
    assert!(scroll_y(&app) > 0.0 && scroll_y(&app) < max);
    mv(&mut app, bar, r.bottom() + 200.0);
    assert!((scroll_y(&app) - max).abs() < 0.6);
    up(&mut app, PointerButton::Left, bar, r.bottom() + 200.0);
    mv(&mut app, bar, r.y + 10.0);
    assert!((scroll_y(&app) - max).abs() < 0.6, "released");
    // Text the host makes shorter is not left scrolled out of view.
    app.set_state("v", "one");
    let dl = app.frame(500.0, 300.0).expect("frame");
    let mut seen = false;
    fn look(cmds: &[DisplayCmd], r: Rect, seen: &mut bool) {
        for c in cmds {
            match c {
                DisplayCmd::DrawGlyphRun { text, y, .. } if text == "one" => {
                    *seen = *y > r.y && *y < r.bottom()
                }
                DisplayCmd::Clip { children, .. } | DisplayCmd::Group { children, .. } => {
                    look(children, r, seen)
                }
                _ => {}
            }
        }
    }
    look(&dl.commands, r, &mut seen);
    assert!(seen);
}

#[test]
fn g122_a_narrow_wrapped_field_shows_the_end_of_every_line() {
    for (w, font) in [
        (82, 13),
        (100, 13),
        (130, 13),
        (200, 13),
        (100, 32),
        (120, 24),
        (68, 32),
        (84, 32),
        (88, 32),
    ] {
        let aul = format!(
            "use Studio\nColumn #root:\n  TextArea #f <-> v w={w} h=300 font={font} word_wrap=true"
        );
        let text = "0123456789".repeat(5);
        let mut app = App::new()
            .load_aul(aul)
            .state("v", text.as_str())
            .into_headless()
            .expect("headless");
        app.frame(400.0, 320.0).expect("frame");
        app.click(60.0, 14.0).expect("focus");
        app.shortcut("Ctrl+Home").expect("start");
        for at in 0..=text.len() {
            assert!(caret_seen(&mut app, 400.0, 320.0), "{w} {font}: {at}");
            app.shortcut("ArrowRight").expect("right");
        }
    }
}

#[test]
fn g122_the_bar_of_a_low_field_can_still_be_dragged() {
    let aul = "use Studio\nColumn #root pad=10:\n  TextArea #t <-> v w=300 h=30";
    let mut app = App::new()
        .load_aul(aul)
        .state("v", code(60))
        .into_headless()
        .expect("headless");
    app.frame(500.0, 300.0).expect("frame");
    let r = app.layout_rect("t").expect("t");
    down(&mut app, PointerButton::Left, r.right() - 5.0, r.y + 6.0);
    mv(&mut app, r.right() - 5.0, r.bottom() + 40.0);
    let max = 60.0 * LINE_H as f64 + 16.0 - 30.0;
    assert!((scroll_y(&app) - max).abs() < 0.6, "{}", scroll_y(&app));
    // A reset while the bar is held lets go of it.
    assert!(app.reset_edit_state("t").expect("reset"));
    mv(&mut app, r.right() - 5.0, r.bottom() + 30.0);
    assert_eq!(scroll_y(&app), 0.0);
}

#[test]
fn g122_the_horizontal_bar_reaches_the_end_of_the_longest_line() {
    let text = format!("a\n{}END\nb", "0123456789 ".repeat(20));
    let mut app = area_app(&text, "");
    let r = app.layout_rect("t").expect("t");
    let bar = r.bottom() - 5.0;
    down(&mut app, PointerButton::Left, r.x + 60.0, bar);
    mv(&mut app, r.right() + 300.0, bar);
    up(&mut app, PointerButton::Left, r.right() + 300.0, bar);
    app.frame(500.0, 300.0).expect("frame");
    // The end of the long line is under the right edge now.
    app.click(r.right() - 14.0, r.y + 8.0 + LINE_H * 1.5)
        .expect("click");
    app.press_key("Backspace").expect("delete");
    let v = app.state_str("v").expect("v");
    assert!(v.contains(" EN\nb"), "{v}");
    let far = scroll_x(&app);
    app.wheel(r.x + 100.0, r.y + 50.0, -90_000.0, 0.0)
        .expect("wheel");
    assert!(scroll_x(&app) <= far + 20.0, "the wheel stops there too");
}

fn scroll_x(app: &HeadlessApp) -> f64 {
    widget_state(app, "t", "scroll_x").unwrap_or(0.0)
}

#[test]
fn g92_a_reset_text_area_reports_no_old_caret() {
    let mut app = area_app(&code(20), "");
    app.click(100.0, 40.0).expect("focus");
    assert!(widget_state(&app, "t", "cursor_line").is_some());
    app.reset_edit_state("t").expect("reset");
    for key in ["cursor_line", "cursor_col"] {
        assert_eq!(widget_state(&app, "t", key), None);
    }
}

#[test]
fn g122_shift_arrows_still_select_after_a_drag() {
    let mut app = area_app("one two\nthree", "");
    let r = app.layout_rect("t").expect("t");
    app.click(r.x + 54.0, r.y + 12.0).expect("focus");
    let shift = KeyModifiers {
        shift: true,
        ..KeyModifiers::default()
    };
    for _ in 0..3 {
        app.key(UiKeyEvent::press("ArrowRight").with_modifiers(shift))
            .expect("shift+right");
    }
    assert_eq!(copied(&mut app).as_deref(), Some("one"));
}

fn mono(app: &HeadlessApp, text: &str) -> f32 {
    let fonts: &FontSystem = app.session.fonts.as_ref();
    fonts.cursor_x_for_byte(text, text.len(), "monospace", 13.0, 400)
}

#[test]
fn g122_a_hint_is_found_where_it_is_painted_while_composing() {
    use axiom_ui::TypedValue;
    let text = "0123456789012345678901234567890123456789";
    let mut hint = indexmap::IndexMap::new();
    for (key, at) in [("line", 0), ("col", 15), ("end_col", 17)] {
        hint.insert(key.to_string(), TypedValue::Int(at));
    }
    hint.insert("message".to_string(), TypedValue::String("here".into()));
    let mut app = App::new()
        .load_aul(
            "use Studio\nColumn #root pad=10:\n  TextArea #t <-> v diagnostics=@hints w=300 h=160",
        )
        .state("v", text)
        .state("hints", TypedValue::List(vec![TypedValue::Record(hint)]))
        .into_headless()
        .expect("headless");
    app.frame(500.0, 300.0).expect("frame");
    let r = app.layout_rect("t").expect("t");
    let y = r.y + 8.0 + LINE_H * 0.5;
    let digit = mono(&app, "0");
    app.click(r.x + 54.0 + 20.0 * digit, y).expect("click");
    let preedit = "a rather long composition";
    app.session.ime_preedit(1, preedit, None);
    let dl = app.frame(500.0, 300.0).expect("frame");
    let mut lines = Vec::new();
    caret_lines(&dl.commands, None, &mut lines);
    let caret = lines.last().expect("caret").0.x;
    let text_x = caret - mono(&app, &format!("{}{preedit}", &text[..20]));
    assert!(text_x < r.x + 50.0, "the composition scrolls: {text_x}");
    mv(&mut app, text_x + 16.0 * digit, y);
    app.step_ms(900.0, 500.0, 300.0).expect("wait");
    let shown = app.session.engine.active_tooltip();
    assert_eq!(shown.as_deref(), Some("here"));
}

#[test]
fn g122_a_field_lets_go_of_its_bar_when_the_window_loses_the_pointer() {
    for through_the_engine in [false, true] {
        let mut app = area_app(&code(60), "");
        let r = app.layout_rect("t").expect("t");
        down(&mut app, PointerButton::Left, r.right() - 5.0, r.y + 6.0);
        mv(&mut app, r.right() + 80.0, r.y + 40.0);
        let held = scroll_y(&app);
        assert!(held > 0.0);
        if through_the_engine {
            app.session.engine.cancel_surface_interactions(1);
        } else {
            app.session.cancel_pointer_on_surface(1);
        }
        down(&mut app, PointerButton::Right, r.x + 100.0, r.y + 60.0);
        mv(&mut app, r.x + 100.0, r.y + 100.0);
        assert_eq!(scroll_y(&app), held, "{through_the_engine}");
    }
}

#[test]
fn g122_a_click_while_composing_goes_by_what_is_painted() {
    let text = "0123456789012345678901234567890123456789";
    // The long composition scrolls the text; the third click is behind the composed text.
    for (preedit, digits_from_composition, expected) in [
        ("a rather long composition", -3, 17),
        ("ab", -3, 17),
        ("ab", 2, 22),
    ] {
        let mut app = area_app(text, "");
        let r = app.layout_rect("t").expect("t");
        let y = r.y + 8.0 + LINE_H * 0.5;
        let digit = mono(&app, "0");
        app.click(r.x + 54.0 + 20.0 * digit, y).expect("click");
        app.session.ime_preedit(1, preedit, None);
        let dl = app.frame(500.0, 300.0).expect("frame");
        let mut lines = Vec::new();
        caret_lines(&dl.commands, None, &mut lines);
        let end = lines.last().expect("caret").0.x;
        let from = if digits_from_composition < 0 {
            end - mono(&app, preedit)
        } else {
            end
        };
        let at = from + digits_from_composition as f32 * digit;
        assert!(at > r.x + 44.0 && at < r.right(), "{at}");
        app.click(at, y).expect("click");
        app.session.ime_preedit(1, "", None);
        assert!(caret_seen(&mut app, 500.0, 300.0));
        app.type_text("X").expect("type");
        let v = app.state_str("v").expect("v");
        assert_eq!(v.find('X'), Some(expected), "{preedit} {v}");
    }
}

#[test]
fn g122_a_field_disabled_while_its_bar_is_held_lets_go_of_it() {
    let aul = "use Studio\nColumn #root pad=10:\n  TextArea #t <-> v disabled=@off w=300 h=160";
    let mut app = App::new()
        .load_aul(aul)
        .state("v", code(60))
        .state("off", false)
        .into_headless()
        .expect("headless");
    app.frame(500.0, 300.0).expect("frame");
    let r = app.layout_rect("t").expect("t");
    let bar = r.right() - 5.0;
    down(&mut app, PointerButton::Left, bar, r.y + 6.0);
    mv(&mut app, bar, r.y + 40.0);
    let held = scroll_y(&app);
    assert!(held > 0.0);
    app.set_state("off", true);
    app.frame(500.0, 300.0).expect("frame");
    mv(&mut app, bar, r.y + 60.0);
    assert_eq!(scroll_y(&app), held, "a disabled field does not scroll");
    up(&mut app, PointerButton::Left, bar, r.y + 60.0);
    app.set_state("off", false);
    app.frame(500.0, 300.0).expect("frame");
    down(&mut app, PointerButton::Right, r.x + 100.0, r.y + 60.0);
    mv(&mut app, r.x + 100.0, r.y + 100.0);
    assert_eq!(scroll_y(&app), held);
}

/// Counts what is measured. A `W` is 16 wide, every other character 8.
#[derive(Default)]
struct Counting(std::sync::atomic::AtomicUsize);

impl TextMeasurer for Counting {
    fn measure_text(&self, text: &str, _: &str, size: f32, _: Option<f32>) -> (f32, f32) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let widths = text.chars().map(|c| if c == 'W' { 16.0 } else { 8.0 });
        (widths.sum(), size)
    }
}

/// Also shows that a host can still build the context itself.
#[test]
fn g122_hovering_a_long_scrolled_text_does_not_measure_all_of_it() {
    use axiom_ui::TypedValue;
    let mut registry = axiom_ui::WidgetPaintRegistry::new();
    axiom_ui_widgets::register_standard_widgets(&mut registry);
    let area = registry.get("TextArea").expect("TextArea");
    let measurer = Counting::default();
    let mut text: Vec<String> = (0..5000).map(|i| format!("{i:0>90}")).collect();
    let mut props = indexmap::IndexMap::new();
    props.insert("value".to_string(), TypedValue::String(text.join("\n")));
    let mut hint = indexmap::IndexMap::new();
    hint.insert("line".to_string(), TypedValue::Int(1));
    hint.insert("message".to_string(), TypedValue::String("here".into()));
    let with_hint = TypedValue::List(vec![TypedValue::Record(hint)]);
    // The longest line has fewer bytes than the others in the end, and is scrolled to.
    text.insert(3000, "W".repeat(60));
    let wide = TypedValue::String(text.join("\n"));
    let mut state = indexmap::IndexMap::new();
    let short: Vec<String> = (0..5000).map(|i| format!("{i:0>9}")).collect();
    let short = TypedValue::String(short.join("\n"));
    for (step, scroll) in [60.0, 60.0, 740.0, 740.0, 740.0, -1.0]
        .into_iter()
        .enumerate()
    {
        if step == 1 {
            props.insert("diagnostics".into(), with_hint.clone());
        }
        if step == 2 {
            props.insert("value".into(), wide.clone());
        }
        if step == 4 {
            props.insert("value".into(), short.clone());
        }
        if scroll >= 0.0 {
            state.insert("scroll_x".to_string(), TypedValue::Float(scroll));
        }
        let rect = Rect::new(0.0, 0.0, 300.0, 200.0);
        let mut ctx = axiom_ui::WidgetEventCtx {
            author_id: "t",
            kind: "TextArea",
            rect,
            parent_rect: rect,
            props: &props,
            state: &mut state,
            hovered: true,
            pressed: false,
            focused: false,
            disabled: false,
            press_matched: false,
            modifiers: KeyModifiers::default(),
            viewport: rect,
            bind_path: None,
            action: None,
            clipboard_text: "",
            text_measurer: &measurer,
            active_drag: None,
            emitted_actions: Vec::new(),
            write_proposals: Vec::new(),
            request_capture: None,
            clipboard_write: None,
            request_file_dialog: None,
            start_drag: None,
            open_context_menu: None,
            dirty_layout: false,
            dirty_paint: false,
        };
        measurer.0.store(0, std::sync::atomic::Ordering::Relaxed);
        area.on_pointer_event(&mut ctx, "pointermove", PointerButton::None, 100.0, 50.0);
        let measured = measurer.0.load(std::sync::atomic::Ordering::Relaxed);
        // The first move over a new text has to look for its longest line.
        let new = step == 2 || step == 4;
        assert!(measured < 300 || new, "{step}: {measured}");
    }
}

#[test]
fn g89_a_release_without_a_button_ends_every_gesture() {
    let aul = "use Studio\nColumn #root:\n  Button #b text=\"b\" w=100 h=40 -> go";
    for (blank, on_button) in [
        (PointerButton::Right, PointerButton::Left),
        (PointerButton::Left, PointerButton::Right),
    ] {
        let mut app = App::new().load_aul(aul).into_headless().expect("headless");
        app.frame(300.0, 200.0).expect("frame");
        down(&mut app, blank, 30.0, 150.0);
        down(&mut app, on_button, 30.0, 20.0);
        up(&mut app, PointerButton::None, 30.0, 20.0);
        let late = app.session.engine.tick_gestures(1_000_000);
        assert!(late.is_empty(), "{late:?}");
    }
    // The button that went down on a widget and has it captured is not the left one.
    let mut app = takes_app("pointerdown", PointerButton::Right, "");
    down(&mut app, PointerButton::Left, 30.0, 20.0);
    down(&mut app, PointerButton::Right, 30.0, 20.0);
    up(&mut app, PointerButton::None, 30.0, 20.0);
    let late = app.session.engine.tick_gestures(1_000_000);
    assert!(late.is_empty(), "{late:?}");
}

/// Takes the pointer with the first button and lets go of it with the second.
struct HandsOver {
    takes: PointerButton,
    lets_go: Option<PointerButton>,
}

impl axiom_ui::WidgetPaintProvider for HandsOver {
    fn emit_display_cmds(
        &self,
        _rect: Rect,
        _props: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _state: &indexmap::IndexMap<String, axiom_ui::TypedValue>,
        _out: &mut Vec<DisplayCmd>,
    ) {
    }

    fn on_pointer_event(
        &self,
        ctx: &mut axiom_ui::WidgetEventCtx<'_>,
        kind: &str,
        button: PointerButton,
        _x: f32,
        _y: f32,
    ) -> bool {
        if kind == "pointerdown" && button == self.takes {
            ctx.request_capture = Some(true);
        } else if kind == "pointerdown" && Some(button) == self.lets_go {
            ctx.request_capture = Some(false);
        }
        false
    }
}

#[test]
fn g89_a_capture_handed_to_the_parent_goes_by_the_button_that_did_it() {
    let child = HandsOver {
        takes: PointerButton::Right,
        lets_go: Some(PointerButton::Left),
    };
    let parent = HandsOver {
        takes: PointerButton::Left,
        lets_go: None,
    };
    let mut app = App::new()
        .register_widget("Inner", std::sync::Arc::new(child))
        .register_widget("Outer", std::sync::Arc::new(parent))
        .load_aul("use Studio\nColumn #root:\n  Outer #o w=200 h=100:\n    Inner #i w=100 h=40")
        .into_headless()
        .expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    let owner = |app: &HeadlessApp| {
        let owner = app.session.engine.instances.capture_owner(1, 1);
        owner.map(|id| id.author_id.clone())
    };
    down(&mut app, PointerButton::Right, 30.0, 20.0);
    assert_eq!(owner(&app).as_deref(), Some("i"));
    down(&mut app, PointerButton::Left, 30.0, 20.0);
    assert_eq!(owner(&app).as_deref(), Some("o"));
    up(&mut app, PointerButton::Right, 30.0, 20.0);
    assert_eq!(owner(&app).as_deref(), Some("o"));
    up(&mut app, PointerButton::Left, 30.0, 20.0);
    assert_eq!(owner(&app), None);
}

#[test]
fn g89_a_drop_without_a_named_button_ends_every_gesture() {
    let aul = "use Studio\nRow #root:\n  Drags #w w=100 h=100\n  Panel #slot hit drop_target=true drop_accept=\"asset\" w=80 h=60";
    let mut app = App::new()
        .register_widget("Drags", std::sync::Arc::new(DragsOnRight))
        .load_aul(aul)
        .into_headless()
        .expect("headless");
    app.frame(500.0, 200.0).expect("frame");
    down(&mut app, PointerButton::Right, 30.0, 30.0);
    mv(&mut app, 140.0, 30.0);
    down(&mut app, PointerButton::Left, 140.0, 30.0);
    let out = app
        .session
        .pointer_event(1, "pointerup", PointerButton::None, 140.0, 30.0)
        .expect("release");
    let drop = |e: &axiom_ui::DragDropEvent| matches!(e, axiom_ui::DragDropEvent::Drop { .. });
    assert!(out.drag_drop_events.iter().any(drop), "{out:?}");
    let late = app.session.engine.tick_gestures(1_000_000);
    assert!(late.is_empty(), "{late:?}");
}

#[test]
fn g89_a_widget_that_takes_the_pointer_again_holds_it_with_the_new_button() {
    let widget = HandsOver {
        takes: PointerButton::Right,
        lets_go: Some(PointerButton::Left),
    };
    let mut app = App::new()
        .allow_capture_control(true)
        .register_widget("Inner", std::sync::Arc::new(widget))
        .load_aul("use Studio\nColumn #root:\n  Inner #i w=100 h=40:\n    on press:\n      request_capture")
        .into_headless()
        .expect("headless");
    app.frame(400.0, 200.0).expect("frame");
    let owned = |app: &HeadlessApp| app.session.engine.instances.capture_owner(1, 1).is_some();
    down(&mut app, PointerButton::Right, 30.0, 20.0);
    down(&mut app, PointerButton::Left, 30.0, 20.0);
    assert!(owned(&app));
    up(&mut app, PointerButton::Right, 30.0, 20.0);
    assert!(owned(&app), "the left button holds it now");
    up(&mut app, PointerButton::Left, 30.0, 20.0);
    assert!(!owned(&app));
}

#[test]
fn g89_a_press_elsewhere_disarms_a_drag_whose_release_was_lost() {
    let aul = "use Studio\nColumn #root:\n  Box #d hit draggable=true drag_kind=\"x\" drag_payload=\"p\" w=100 h=40";
    let mut app = App::new().load_aul(aul).into_headless().expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    down(&mut app, PointerButton::Left, 30.0, 20.0);
    down(&mut app, PointerButton::Left, 30.0, 150.0);
    mv(&mut app, 80.0, 150.0);
    assert!(app.session.take_active_drag(1).is_none());
}

#[test]
fn g92_a_wheel_turn_right_after_a_reset_leaves_the_other_document_where_it_was() {
    use axiom_ui::TypedValue;
    let text = "line|".repeat(60).replace('|', "\n");
    let mut app = App::new()
        .load_aul("use Studio\nColumn #root:\n  TextArea #f <-> v doc_id=@doc w=200 h=60")
        .state("v", text.as_str())
        .state("tab", "a")
        .into_headless()
        .expect("headless");
    let reactive = &mut app.session.engine.reactive;
    reactive.define_computed("doc", vec!["tab".into()], |deps| {
        let tab = deps[0].as_str().unwrap_or_default();
        Ok(TypedValue::String(format!("doc-{tab}")))
    });
    app.frame(300.0, 100.0).expect("frame");
    let scrolls = |app: &HeadlessApp| {
        let engine = &app.session.engine;
        let id = engine.instance_id_by_author("f").expect("field");
        let state = engine.instances.state(&id).expect("state");
        let of = |doc: &str| {
            let at = state.get(&format!("__scroll:{doc}"));
            at.and_then(TypedValue::as_f64).unwrap_or(0.0) > 0.0
        };
        (of("doc-a"), of("doc-b"))
    };
    app.set_state("tab", "b");
    assert!(app.session.reset_edit_state(1, "f"));
    app.session
        .wheel_event(1, 30.0, 30.0, 0.0, -50.0)
        .expect("wheel");
    assert_eq!(scrolls(&app), (false, true));
}

#[test]
fn g92_an_undo_right_after_a_reset_stays_in_the_document_shown_now() {
    use axiom_ui::TypedValue;
    let mut app = App::new()
        .load_aul("use Studio\nColumn #root:\n  TextArea #f <-> v doc_id=@doc w=200 h=60")
        .state("v", "a")
        .state("tab", "a")
        .into_headless()
        .expect("headless");
    let reactive = &mut app.session.engine.reactive;
    reactive.define_computed("doc", vec!["tab".into()], |deps| {
        let tab = deps[0].as_str().unwrap_or_default();
        Ok(TypedValue::String(format!("doc-{tab}")))
    });
    app.frame(300.0, 100.0).expect("frame");
    app.click(150.0, 15.0).expect("focus");
    app.type_text("!").expect("type");
    app.set_state("tab", "b");
    app.set_state("v", "b");
    assert!(app.session.reset_edit_state(1, "f"));
    let ctrl = KeyModifiers {
        ctrl: true,
        ..KeyModifiers::default()
    };
    let undo = UiKeyEvent::press("z").with_modifiers(ctrl);
    app.session.key_event(&undo).expect("undo");
    assert_eq!(app.state_str("v"), Some("b"));
    // Nor when another binding fails meanwhile.
    let reactive = &mut app.session.engine.reactive;
    reactive.define_computed("broken", vec!["tab".into()], |_| {
        Err(axiom_ui_core::UiError::code("broken", "no value"))
    });
    app.session.key_event(&undo).expect("undo");
    assert_eq!(app.state_str("v"), Some("b"));
    // The host still has to show the new document.
    assert!(app.session.needs_repaint());
}

#[test]
fn g94_a_field_in_a_container_without_room_takes_no_input() {
    let text = "line|".repeat(60).replace('|', "\n");
    for (props, takes) in [
        ("w=0 opacity=0.5", false),
        ("w=0 clip=true", false),
        ("w=150 opacity=0.5", true),
        ("w=150 clip=true", true),
        ("w=0", true),
    ] {
        let aul = format!(
            "use Studio\nOverlay #root:\n  Box #box h=100 {props}:\n    TextArea #f <-> v w=120 h=100"
        );
        let mut app = App::new()
            .load_aul(aul)
            .state("v", text.as_str())
            .into_headless()
            .expect("headless");
        app.frame(300.0, 200.0).expect("frame");
        app.wheel(20.0, 20.0, 0.0, -50.0).expect("wheel");
        let scrolled = widget_state(&app, "f", "scroll_y").unwrap_or(0.0);
        assert_eq!(scrolled > 0.0, takes, "{props}: scrolled {scrolled}");
        app.press_key("Tab").expect("tab");
        app.type_text("!").expect("type");
        let typed = app.state_str("v").is_some_and(|v| v.contains('!'));
        assert_eq!(typed, takes, "{props}: typed");
    }
}

#[test]
fn g94_a_field_in_a_container_that_opens_can_be_focused_at_once() {
    let aul = "use Studio\nColumn #root:\n  Column #box clip=true:\n    Input #f <-> v visible=@open w=120";
    let mut app = App::new()
        .load_aul(aul)
        .state("v", "")
        .state("open", false)
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    assert_eq!(app.layout_rect("box").expect("box").h, 0.0);
    assert!(!app.session.set_focus(1, Some("f"), true));
    app.set_state("open", true);
    assert!(app.session.set_focus(1, Some("f"), true));
    app.type_text("a").expect("type");
    app.frame(300.0, 200.0).expect("frame");
    app.type_text("b").expect("type");
    assert_eq!(app.state_str("v"), Some("ab"));
}

#[test]
fn g94_a_field_beside_its_clip_takes_no_wheel_there() {
    let text = "line|".repeat(60).replace('|', "\n");
    let aul = "use Studio\nOverlay #root:\n  Box w=50 h=100 clip=true:\n    TextArea #f <-> v w=120 h=100";
    let mut app = App::new()
        .load_aul(aul)
        .state("v", text.as_str())
        .into_headless()
        .expect("headless");
    app.frame(300.0, 200.0).expect("frame");
    for (x, takes) in [(80.0, false), (20.0, true)] {
        app.wheel(x, 20.0, 0.0, -50.0).expect("wheel");
        let scrolled = widget_state(&app, "f", "scroll_y").unwrap_or(0.0);
        assert_eq!(scrolled > 0.0, takes, "x={x} scrolled {scrolled}");
    }
}
