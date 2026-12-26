//! Regression suite for the second batch of gaps found while moving the Axiom editor onto Axiom UI
//! (`G-126`, `G-129`, `G-130`, `G-132`..`G-136`).

use axiom_ui::{
    App, Color, DisplayCmd, HeadlessApp, KeyModifiers, PointerButton, Rect, UiKeyEvent,
};
use std::sync::{Arc, Mutex};

const LEFT: PointerButton = PointerButton::Left;

fn pointer(app: &mut HeadlessApp, kind: &str, button: PointerButton, x: f32, y: f32) {
    app.session
        .pointer_event(1, kind, button, x, y)
        .expect(kind);
}

fn frame(app: &mut HeadlessApp) -> Vec<DisplayCmd> {
    app.frame(480.0, 320.0).expect("frame").commands
}

fn press(app: &mut HeadlessApp, id: &str) {
    let r = app.session.screen_rect(id).expect(id);
    let (x, y) = (r.x + r.w * 0.6, r.y + r.h * 0.5);
    pointer(app, "pointerdown", LEFT, x, y);
    pointer(app, "pointerup", LEFT, x, y);
    frame(app);
}

fn key(app: &mut HeadlessApp, key: &str) {
    app.session.key_event(&UiKeyEvent::press(key)).expect(key);
    frame(app);
}

fn typed(app: &mut HeadlessApp, text: &str) {
    app.session.text_input_on_surface(1, text).expect("text");
    frame(app);
}

fn shows(cmds: &[DisplayCmd], what: &str) -> bool {
    cmds.iter().any(|c| match c {
        DisplayCmd::Clip { children, .. }
        | DisplayCmd::Group { children, .. }
        | DisplayCmd::Layer { children, .. } => shows(children, what),
        DisplayCmd::DrawGlyphRun { text, .. } => text == what,
        _ => false,
    })
}

type Use = fn(&mut HeadlessApp, f32, f32);
type Leave = (&'static str, fn(&mut HeadlessApp));
type Said = Arc<Mutex<Vec<String>>>;

/// A window with `body` whose command `set` writes down what `#a` is bound to.
fn app(body: &str) -> (HeadlessApp, Said) {
    let said = Said::default();
    let of_command = Arc::clone(&said);
    let mut app = App::new()
        .load_aul(format!(
            "use Studio\nWindow #root \"\" w=480 h=320:\n  Column #col pad=12 gap=8 fill:\n{body}"
        ))
        .state("a", 1.23456)
        .state("b", 5.0)
        .state("shown", true)
        .command("set", move |ctx| {
            let a = ctx.get_f64("a").unwrap();
            of_command.lock().unwrap().push(format!("{a}"));
        })
        .command("go", |_| {})
        .into_headless()
        .expect("headless");
    frame(&mut app);
    (app, said)
}

const FIELDS: &str =
    "    NumberInput #a <-> a -> set\n    NumberInput #b <-> b\n    Button #go \"Go\" -> go\n";

fn said(said: &Said) -> Vec<String> {
    std::mem::take(&mut said.lock().unwrap())
}

#[test]
fn a_number_field_follows_what_it_is_bound_to() {
    let (mut app, _) = app(FIELDS);
    // Dragged, stepped and typed: the host has the last word each time (`G-135`).
    let r = app.session.screen_rect("a").unwrap();
    let (x, y) = (r.x + 20.0, r.y + 10.0);
    let uses: [Use; 3] = [
        |app, x, y| {
            pointer(app, "pointerdown", LEFT, x, y);
            pointer(app, "pointermove", PointerButton::None, x + 30.0, y);
            pointer(app, "pointerup", LEFT, x + 30.0, y);
        },
        |app, _, _| key(app, "ArrowUp"),
        |app, _, _| {
            key(app, "Enter");
            typed(app, "7");
            key(app, "Enter");
        },
    ];
    for (at, used) in uses.into_iter().enumerate() {
        let before = app.state_f64("a").unwrap();
        used(&mut app, x, y);
        assert_ne!(app.state_f64("a").unwrap(), before, "{at}: it was used");
        app.set_state("a", 44.0 + at as f64);
        let now = format!("{}.00", 44 + at);
        assert!(shows(&frame(&mut app), &now), "{at}: undone by the host");
    }
}

#[test]
fn a_drag_moves_by_the_keys_held_and_is_what_the_field_shows() {
    let (mut app, said_) = app(FIELDS);
    let r = app.session.screen_rect("a").unwrap();
    let (x, y) = (r.x + 20.0, r.y + 10.0);
    pointer(&mut app, "pointerdown", LEFT, x, y);
    pointer(&mut app, "pointermove", PointerButton::None, x + 2.0, y);
    assert_eq!(app.state_f64("a"), Some(1.23456), "a click may shake");
    pointer(&mut app, "pointermove", PointerButton::None, x + 10.0, y);
    assert_eq!(app.state_f64("a"), Some(2.23));
    let shift = KeyModifiers {
        shift: true,
        ..KeyModifiers::default()
    };
    app.session.engine.set_modifiers(shift);
    pointer(&mut app, "pointermove", PointerButton::None, x + 20.0, y);
    assert_eq!(app.state_f64("a"), Some(2.33), "slower from here on");
    assert!(said(&said_).is_empty());
    pointer(&mut app, "pointerup", LEFT, x + 20.0, y);
    assert_eq!(said(&said_), ["2.33"]);
    // Taken away: no commit, and the next click is one again.
    pointer(&mut app, "pointerdown", LEFT, x, y);
    pointer(&mut app, "pointermove", PointerButton::None, x + 40.0, y);
    app.session.cancel_pointer_on_surface(1);
    pointer(&mut app, "pointermove", PointerButton::None, x + 90.0, y);
    let after = app.state_f64("a");
    pointer(&mut app, "pointermove", PointerButton::None, x + 95.0, y);
    assert_eq!(app.state_f64("a"), after);
    assert!(said(&said_).is_empty());
}

#[test]
fn a_number_is_typed_like_other_text() {
    let (mut app, said_) = app(FIELDS);
    // Looking at it does not round it.
    for leave in ["Enter", "Tab", "Escape"] {
        press(&mut app, "a");
        key(&mut app, leave);
        assert_eq!(app.state_f64("a"), Some(1.23456), "{leave}");
    }
    assert!(said(&said_).is_empty());
    // All of it is selected; the caret moves; what is no number stays out.
    press(&mut app, "a");
    typed(&mut app, "2x5");
    key(&mut app, "ArrowLeft");
    typed(&mut app, ".");
    key(&mut app, "Enter");
    assert_eq!(said(&said_), ["2.5"]);
    // Copied and pasted.
    press(&mut app, "a");
    let copied = app.shortcut("Ctrl+C").expect("copy").clipboard_write;
    assert_eq!(copied.as_deref(), Some("2.50"));
    press(&mut app, "b");
    app.shortcut("Ctrl+V").expect("paste");
    key(&mut app, "Enter");
    assert_eq!(app.state_f64("b"), Some(2.5));
    // Too large for a number: refused, not zero.
    press(&mut app, "b");
    typed(&mut app, "1e999");
    key(&mut app, "Enter");
    assert_eq!(app.state_f64("b"), Some(2.5));
}

#[test]
fn a_typed_number_is_written_when_the_field_loses_the_keyboard() {
    let ways: [Leave; 5] = [
        ("another field", |app| press(app, "b")),
        ("a button", |app| press(app, "go")),
        ("nothing", |app| {
            pointer(app, "pointerdown", LEFT, 470.0, 310.0)
        }),
        ("Tab", |app| key(app, "Tab")),
        ("the host", |app| {
            app.session.set_focus(1, None, false);
        }),
    ];
    for (way, leave) in ways {
        let (mut app, said_) = app(FIELDS);
        press(&mut app, "a");
        typed(&mut app, "8");
        assert!(said(&said_).is_empty(), "{way}: not yet");
        leave(&mut app);
        assert_eq!(said(&said_), ["8"], "{way}");
        frame(&mut app);
        assert_eq!(app.state_f64("a"), Some(8.0), "{way}");
        assert!(shows(&frame(&mut app), "8.00"), "{way}");
    }
    // Not when it is for something else now, or was hidden by the host.
    let (mut app, said_) =
        app("    NumberInput #a visible=@shown <-> a -> set\n    Button #go \"Go\" -> go\n");
    press(&mut app, "a");
    typed(&mut app, "8");
    app.session.reset_edit_state(1, "a");
    press(&mut app, "go");
    assert!(said(&said_).is_empty());
    assert_eq!(app.state_f64("a"), Some(1.23456));
}

#[test]
fn escape_and_a_click_outside_end_a_field_in_a_popup() {
    let body = "    Button #go \"Go\" -> go\n    Popup #pop <-> shown x=40 y=90 w=200 h=80:\n      NumberInput #a <-> a -> set\n";
    for (escape, want) in [(true, None), (false, Some("8"))] {
        let (mut app, said_) = app(body);
        press(&mut app, "a");
        typed(&mut app, "8");
        if escape {
            key(&mut app, "Escape");
        } else {
            pointer(&mut app, "pointerdown", LEFT, 470.0, 310.0);
        }
        frame(&mut app);
        let said = said(&said_);
        assert_eq!(said.first().map(String::as_str), want, "escape: {escape}");
    }
}

#[test]
fn a_hidden_widget_is_no_longer_dragged() {
    for kind in ["Slider #a min=0 max=100", "NumberInput #a"] {
        let (mut app, said_) = app(&format!("    {kind} visible=@shown <-> a -> set\n"));
        let r = app.session.screen_rect("a").unwrap();
        let (x, y) = (r.x + 40.0, r.y + 10.0);
        pointer(&mut app, "pointerdown", LEFT, x, y);
        pointer(&mut app, "pointermove", PointerButton::None, x + 20.0, y);
        app.set_state("shown", false);
        frame(&mut app);
        app.set_state("a", 3.0);
        pointer(&mut app, "pointermove", PointerButton::None, x + 40.0, y);
        pointer(&mut app, "pointerup", LEFT, x + 40.0, y);
        assert_eq!(app.state_f64("a"), Some(3.0), "{kind}");
        assert!(said(&said_).is_empty(), "{kind}");
        app.set_state("shown", true);
        frame(&mut app);
        pointer(&mut app, "pointermove", PointerButton::None, x + 60.0, y);
        assert_eq!(app.state_f64("a"), Some(3.0), "{kind}: and stays so");
    }
}

fn strokes(cmds: &[DisplayCmd], out: &mut Vec<(Color, f32)>) {
    for c in cmds {
        match c {
            DisplayCmd::Clip { children, .. }
            | DisplayCmd::Group { children, .. }
            | DisplayCmd::Layer { children, .. } => strokes(children, out),
            DisplayCmd::DrawGeometry {
                stroke: Some(s), ..
            } => out.push((s.color, s.width)),
            _ => {}
        }
    }
}

#[test]
fn containers_have_the_border_they_are_given() {
    for kind in ["Row", "Column", "Stack"] {
        let body = format!("    {kind} #box w=80 h=40 border=#12ab34 stroke_width=3\n");
        let (mut app, _) = app(&body);
        let mut found = Vec::new();
        strokes(&frame(&mut app), &mut found);
        let want = (Color::rgb(0x12, 0xab, 0x34), 3.0);
        assert!(found.contains(&want), "{kind}: {found:?}");
    }
}

#[test]
fn a_button_makes_room_for_an_icon_that_comes_later() {
    for icon in ["icon_texture", "right_icon_texture"] {
        let body = format!("    Row:\n      Button #go \"Go\" {icon}=@tex -> go\n");
        let (mut app, _) = app(&body);
        let width = |app: &HeadlessApp| app.session.screen_rect("go").unwrap().w;
        let before = width(&app);
        app.set_state("tex", 7i64);
        frame(&mut app);
        assert!(width(&app) > before + 8.0, "{icon}");
    }
}

#[test]
fn the_open_menus_are_named() {
    let body = "    MenuBar #bar options=\"File|Edit\" w=200 h=24\n    ComboBox #combo \"One|Two\" w=120\n    ContextMenu #menu options=\"A|B\" open=false\n";
    let (mut app, _) = app(body);
    let open = |app: &HeadlessApp| app.session.open_overlays(1);
    assert!(open(&app).is_empty());
    press(&mut app, "combo");
    assert_eq!(open(&app), ["combo"]);
    key(&mut app, "Escape");
    assert!(open(&app).is_empty());
    app.session.open_context_menu(1, "menu", 50.0, 50.0);
    assert_eq!(open(&app), ["menu"]);
    assert!(app.session.close_overlays(1));
    assert!(open(&app).is_empty() && !app.session.close_overlays(1));
}

#[test]
fn the_input_method_is_at_the_caret_of_a_text_area() {
    let (mut app, _) = app("    TextArea #a w=300 h=120 <-> text\n");
    app.set_state("text", "first\nsecond line\nthird");
    frame(&mut app);
    app.session.set_focus(1, Some("a"), false);
    key(&mut app, "ArrowUp");
    let area = |app: &HeadlessApp| app.session.ime_cursor_area(1).unwrap();
    let r = app.session.screen_rect("a").unwrap();
    let second = area(&app);
    key(&mut app, "Home");
    let home = area(&app);
    assert!(
        home.x < second.x && home.y == second.y,
        "{home:?} {second:?}"
    );
    assert!(home.x > r.x + 40.0 && home.h < 40.0);
    key(&mut app, "ArrowUp");
    let first = area(&app);
    assert!((home.y - first.y - first.h).abs() < 0.5, "a row above");
    app.session.ime_preedit(1, "ㄓㄨ", None);
    frame(&mut app);
    assert!(area(&app).x > first.x + 10.0, "behind what is composed");
    let inside = |a: Rect| a.x >= r.x && a.right() <= r.right() && a.y >= r.y;
    assert!(inside(area(&app)));
}

#[test]
fn a_frame_that_fails_leaves_the_pointer_to_what_is_on_the_screen() {
    let mut app = App::new()
        .load_aul("use Studio\nRow #root:\n  Box #left w=@w border=#ffffff stroke_width=@stroke\n  Button #go \"Go\" w=80 h=30 -> go")
        .state("gone", 0.0)
        .state("w", 40.0)
        .state("stroke", 1.0)
        .command("go", |ctx| {
            let gone = ctx.get_f64("gone").unwrap();
            ctx.set("gone", gone + 1.0);
        })
        .into_headless()
        .expect("headless");
    frame(&mut app);
    let shown = app.session.screen_rect("go").unwrap();
    app.set_state("w", 200.0);
    app.set_state("stroke", -1.0);
    assert!(app.frame(480.0, 320.0).is_err());
    assert_eq!(app.session.screen_rect("go"), Some(shown));
    let (x, y) = (shown.x + 40.0, shown.y + 15.0);
    pointer(&mut app, "pointerdown", LEFT, x, y);
    pointer(&mut app, "pointerup", LEFT, x, y);
    assert_eq!(app.state_f64("gone"), Some(1.0));
    // The next frame is laid out again.
    app.set_state("stroke", 1.0);
    frame(&mut app);
    let moved = app.session.screen_rect("go").unwrap();
    assert_eq!(moved.x, shown.x + 160.0);
}

#[test]
fn a_host_of_the_engine_commits_what_a_field_writes_when_it_loses_the_keyboard() {
    let (mut app, _) = app(FIELDS);
    app.session.set_focus(1, Some("a"), false);
    typed(&mut app, "8");
    assert!(app.session.engine.set_focus_by_author(Some("b"), false));
    let writes = app.session.engine.commit_pending_writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(
        (writes[0].path.as_str(), writes[0].value.as_f64()),
        ("a", Some(8.0))
    );
}
