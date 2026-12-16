//! M2 Conformance Suite:
//! GRAM-03, LIFE-01, LIFE-02, PROP-01, PROP-02, BIND-01,
//! EVENT-01, EVENT-02, SKIN-01, SKIN-02, SKIN-03, BEH-01, BEH-02.
//!
//! Ports all v0.3, v0.4 (incl. 516 shared-vs-inline equivalence cases), and v0.5
//! semantic & skin fixtures onto the unified Rust core runtime.

use axiom_ui_core::{
    dispatch_event, parse_expr, parse_skins_json, resolve_property, state_map, validate_skin,
    AnimComposeMode, AnimOverlay, AnimationSupport, AxisMapping, CascadeInput, Catalog,
    ColorProfile, ComposableProgram, ComposableRuntime, DirtyFlags, EventPhase, ExprVal,
    GestureArbiter, GestureConfig, GestureKind, InstanceId, InstanceSpec, InstanceTree,
    InteractionState, LifecycleEvent, NodeKindSpec, PropertySpec, PropertyValidator, ReactiveGraph,
    RecognizerState, Shape, SkinEventLog, SkinnedControlPair, TypedValue, ValueType,
};
use indexmap::{IndexMap, IndexSet};
use std::path::PathBuf;

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/axiom-ui/fixtures")
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "expected {a} ~= {b}");
}

#[test]
fn gram03_extension_registry_without_grammar_or_renderer_changes() {
    // 1. Register new widget kind, property, layout, and material into Catalog dynamically
    let mut catalog = Catalog::standard();
    catalog.register_layout("radial_ring");
    catalog.register_material("hologram_scanline");
    catalog.register_property(PropertySpec {
        id: "sweep_angle".into(),
        aliases: vec![],
        value_type: ValueType::Float,
        default: TypedValue::Float(270.0),
        inherited: false,
        validator: PropertyValidator::Positive,
        animation: AnimationSupport::NumericAll,
        dirty: DirtyFlags::PAINT | DirtyFlags::HIT,
    });
    catalog.register_node_kind(NodeKindSpec {
        kind: "RotaryDial".into(),
        positional_prop: Some("value".into()),
        default_role: Some("slider".into()),
        is_container: false,
        supports_text: false,
        layout_algorithm: Some("radial_ring".into()),
    });
    assert!(catalog.node_kind("RotaryDial").is_some());
    assert!(catalog.has_layout("radial_ring"));
    assert!(catalog.property("sweep_angle").is_some());

    // 2. Register a brand-new 8th custom widget into ComposableProgram and emit DisplayList
    let widgets_src = std::fs::read_to_string(fixtures_dir().join("v04/widgets.aul")).unwrap();
    let mut prog = ComposableProgram::compile(&widgets_src).unwrap();
    assert_eq!(prog.widgets.len(), 7);

    prog.register_from_source(
        "widget CustomMultiplier 100 100:\n  state n=1\n  Rect r x=0 y=0 w=40 h=20 fill=\"#5591cf\" hit=true focus=true:\n    on click:\n      set n = s.n*2\n",
    )
    .unwrap();
    assert_eq!(prog.widgets.len(), 8);

    let mut rt = ComposableRuntime::new(prog, "CustomMultiplier").unwrap();
    rt.pointer("down", Some("r"), 10.0, 10.0, 1).unwrap();
    rt.pointer("up", Some("r"), 10.0, 10.0, 1).unwrap();
    assert_eq!(rt.state.get("n"), Some(&ExprVal::Num(2.0)));
    // Same generic DisplayList renderer contract — zero widget names in DisplayList!
    let dl = rt.to_display_list(ColorProfile::SrgbCompatibility).unwrap();
    assert_eq!(dl.commands.len(), 1);
}

#[test]
fn life01_and_life02_keyed_identity_unmount_cancel_and_order() {
    let item = |id: &str, kind: &str| {
        let mut s = InstanceSpec::new(InstanceId::simple(id), kind);
        s.initial_state
            .insert("draft".into(), TypedValue::String(String::new()));
        s
    };
    let root = |children: Vec<InstanceSpec>| {
        let mut r = InstanceSpec::new(InstanceId::simple("root"), "Window");
        r.children = children;
        r
    };

    // Collision-free scoped IDs (`LIFE-01`)
    assert_ne!(
        InstanceId::scoped("a/b", "c"),
        InstanceId::scoped("a", "b/c")
    );

    // Parent-first mount order (`LIFE-02`)
    let mut tree = InstanceTree::new();
    let mut parent = item("parent", "Box");
    parent.children = vec![item("child", "Row")];
    let mount_ev = tree.reconcile(&root(vec![parent])).unwrap();
    assert_eq!(
        mount_ev,
        vec![
            LifecycleEvent::Mount {
                id: InstanceId::simple("root")
            },
            LifecycleEvent::Mount {
                id: InstanceId::simple("parent")
            },
            LifecycleEvent::Mount {
                id: InstanceId::simple("child")
            },
        ]
    );

    // Reorder preserves local state, focus, and active capture (`LIFE-01`)
    tree.reconcile(&root(vec![item("a", "Row"), item("b", "Row")]))
        .unwrap();
    tree.state_mut(&InstanceId::simple("a"))
        .unwrap()
        .insert("draft".into(), TypedValue::String("edited".into()));
    tree.set_focus(Some(InstanceId::simple("a"))).unwrap();
    tree.set_capture(1, InstanceId::simple("a")).unwrap();

    let reorder_ev = tree
        .reconcile(&root(vec![item("b", "Row"), item("a", "Row")]))
        .unwrap();
    assert!(reorder_ev.is_empty());
    assert_eq!(
        tree.state(&InstanceId::simple("a")).unwrap().get("draft"),
        Some(&TypedValue::String("edited".into()))
    );
    assert_eq!(tree.focus, Some(InstanceId::simple("a")));
    assert_eq!(tree.capture.get(&1), Some(&InstanceId::simple("a")));

    // Duplicate ID rejected atomically without mutating live instances (`LIFE-01`)
    assert!(tree
        .reconcile(&root(vec![item("x", "Row"), item("x", "Row")]))
        .is_err());
    assert!(tree.nodes.contains_key(&InstanceId::simple("a")));
    assert!(!tree.nodes.contains_key(&InstanceId::simple("x")));

    // Kind replacement resets local state (`LIFE-01`)
    tree.reconcile(&root(vec![item("a", "Input"), item("b", "Row")]))
        .unwrap();
    assert_eq!(
        tree.state(&InstanceId::simple("a")).unwrap().get("draft"),
        Some(&TypedValue::String(String::new()))
    );

    // PointerCancel and Blur precede child-first Unmount; zero ghost focus/capture (`LIFE-02`)
    let mut p = item("p", "Box");
    p.children = vec![item("c", "Row")];
    tree.reconcile(&root(vec![p])).unwrap();
    tree.set_focus(Some(InstanceId::simple("c"))).unwrap();
    tree.set_capture(7, InstanceId::simple("c")).unwrap();

    let unmount_ev = tree.reconcile(&root(vec![])).unwrap();
    assert_eq!(
        unmount_ev,
        vec![
            LifecycleEvent::PointerCancel {
                id: InstanceId::simple("c"),
                pointer_id: 7
            },
            LifecycleEvent::Blur {
                id: InstanceId::simple("c")
            },
            LifecycleEvent::Unmount {
                id: InstanceId::simple("c")
            },
            LifecycleEvent::Unmount {
                id: InstanceId::simple("p")
            },
        ]
    );
    assert!(tree.focus.is_none());
    assert!(tree.capture.is_empty());
}

#[test]
fn prop01_and_prop02_cascade_provenance_disabled_gate_and_animation_overlay() {
    // Full precedence: default < theme < style0 < style1 < local < binding < state(Hover < Pressed)
    let mut input = CascadeInput {
        defaults: state_map(&[("opacity", TypedValue::Float(1.0))]),
        theme: state_map(&[("opacity", TypedValue::Float(0.8))]),
        styles: vec![
            (
                "Base".into(),
                state_map(&[("opacity", TypedValue::Float(0.7))]),
            ),
            (
                "Hi".into(),
                state_map(&[("opacity", TypedValue::Float(0.65))]),
            ),
        ],
        local: state_map(&[("opacity", TypedValue::Float(0.6))]),
        binding: state_map(&[("opacity", TypedValue::Float(0.5))]),
        // Deliberately unsorted states; must resolve Pressed over Hover deterministically
        active_states: vec![
            (
                InteractionState::Pressed,
                state_map(&[("opacity", TypedValue::Float(0.95))]),
            ),
            (
                InteractionState::Hover,
                state_map(&[("opacity", TypedValue::Float(0.9))]),
            ),
        ],
        disabled: false,
        animations: vec![],
    };
    let res = resolve_property("opacity", &input).unwrap();
    assert_eq!(res.value, TypedValue::Float(0.95));
    assert_eq!(res.source, "state:pressed");
    assert!(res.trace.len() >= 7);

    // Disabled gate suppresses Hover/Focus/Pressed overrides (`PROP-01`)
    input.disabled = true;
    input.active_states.push((
        InteractionState::Disabled,
        state_map(&[("opacity", TypedValue::Float(0.35))]),
    ));
    let dis_res = resolve_property("opacity", &input).unwrap();
    assert_eq!(dis_res.value, TypedValue::Float(0.35));
    assert_eq!(dis_res.source, "state:disabled");
    assert!(dis_res.disabled_gated);

    // PROP-02 exact v0.3 animation overlay oracle:
    // base 0.4 * 0.5 = 0.2 -> update base to 0.8 -> 0.4 -> cancel overlay -> 0.8
    let mut anim_in = CascadeInput {
        binding: state_map(&[("opacity", TypedValue::Float(0.4))]),
        animations: vec![AnimOverlay {
            id: "fade".into(),
            mode: AnimComposeMode::Multiply,
            value: TypedValue::Float(0.5),
            priority: 0,
            sequence: 1,
        }],
        ..Default::default()
    };
    near(
        resolve_property("opacity", &anim_in)
            .unwrap()
            .value
            .as_f64()
            .unwrap(),
        0.2,
    );
    anim_in
        .binding
        .insert("opacity".into(), TypedValue::Float(0.8));
    near(
        resolve_property("opacity", &anim_in)
            .unwrap()
            .value
            .as_f64()
            .unwrap(),
        0.4,
    );
    anim_in.animations.clear();
    near(
        resolve_property("opacity", &anim_in)
            .unwrap()
            .value
            .as_f64()
            .unwrap(),
        0.8,
    );

    // Multi-overlay deterministic order: Replace -> Add -> Multiply
    anim_in.animations = vec![
        AnimOverlay {
            id: "mul".into(),
            mode: AnimComposeMode::Multiply,
            value: TypedValue::Float(2.0),
            priority: 1,
            sequence: 2,
        },
        AnimOverlay {
            id: "add".into(),
            mode: AnimComposeMode::Add,
            value: TypedValue::Float(0.1),
            priority: 0,
            sequence: 1,
        },
        AnimOverlay {
            id: "rep".into(),
            mode: AnimComposeMode::Replace,
            value: TypedValue::Float(0.2),
            priority: 5,
            sequence: 0,
        },
    ];
    // (0.2 + 0.1) * 2.0 = 0.6
    near(
        resolve_property("opacity", &anim_in)
            .unwrap()
            .value
            .as_f64()
            .unwrap(),
        0.6,
    );
}

#[test]
fn bind01_reactive_topological_eval_cycles_and_writable_ref_auth() {
    let mut g = ReactiveGraph::new();
    g.set_input("x", TypedValue::Float(2.0)).unwrap();
    g.define_computed("z", vec!["y".into()], |deps| {
        Ok(TypedValue::Float(deps[0].as_f64().unwrap() + 1.0))
    });
    g.define_computed("y", vec!["x".into()], |deps| {
        Ok(TypedValue::Float(deps[0].as_f64().unwrap() * 3.0))
    });
    let vals = g.evaluate_all().unwrap();
    near(vals.get("z").unwrap().as_f64().unwrap(), 7.0);

    // Cycle rejection
    let mut cyclic = ReactiveGraph::new();
    cyclic.define_computed("a", vec!["b".into()], |d| Ok(d[0].clone()));
    cyclic.define_computed("b", vec!["a".into()], |d| Ok(d[0].clone()));
    assert_eq!(
        cyclic.evaluate_all().unwrap_err().diagnostics[0].code,
        "binding_cycle"
    );

    // Writable ref authorization & coalesced commit (no recursive setter loop)
    assert_eq!(
        g.request_write("x", TypedValue::Float(5.0))
            .unwrap_err()
            .diagnostics[0]
            .code,
        "unauthorized_write"
    );
    g.authorize_writable("x");
    g.request_write("x", TypedValue::Float(4.0)).unwrap();
    g.request_write("x", TypedValue::Float(5.0)).unwrap(); // coalesced to single write
    let committed = g.commit_writes();
    assert_eq!(committed.len(), 1);
    assert_eq!(committed[0].value, TypedValue::Float(5.0));
    near(
        g.evaluate_all()
            .unwrap()
            .get("z")
            .unwrap()
            .as_f64()
            .unwrap(),
        16.0,
    );
}

#[test]
fn event01_and_event02_routing_capture_and_gesture_arbitration() {
    // EVENT-01: capture -> target -> bubble, stopPropagation != preventDefault, capture overrides hit
    let mut tree = InstanceTree::new();
    let leaf = InstanceSpec::new(InstanceId::simple("a"), "Button");
    let sibling = InstanceSpec::new(InstanceId::simple("b"), "Button");
    let mut parent = InstanceSpec::new(InstanceId::simple("parent"), "Box");
    parent.children = vec![leaf, sibling];
    let mut root = InstanceSpec::new(InstanceId::simple("root"), "Window");
    root.children = vec![parent];
    tree.reconcile(&root).unwrap();

    let res = dispatch_event(
        &tree,
        "click",
        &InstanceId::simple("a"),
        None,
        0.0,
        0.0,
        None,
        |_| {},
    )
    .unwrap();
    assert_eq!(
        res.trace,
        vec![
            (EventPhase::Capture, InstanceId::simple("root")),
            (EventPhase::Capture, InstanceId::simple("parent")),
            (EventPhase::Target, InstanceId::simple("a")),
            (EventPhase::Bubble, InstanceId::simple("parent")),
            (EventPhase::Bubble, InstanceId::simple("root")),
        ]
    );

    // stopPropagation stops after target while preventDefault is independently recorded
    let stopped = dispatch_event(
        &tree,
        "click",
        &InstanceId::simple("a"),
        None,
        0.0,
        0.0,
        None,
        |e| {
            if e.phase == EventPhase::Target {
                e.stop_propagation();
                e.prevent_default();
            }
        },
    )
    .unwrap();
    assert_eq!(stopped.trace.len(), 3);
    assert!(stopped.default_prevented);

    // Pointer capture overrides hit target `b` -> routes to `a`
    tree.set_capture(2, InstanceId::simple("a")).unwrap();
    let captured = dispatch_event(
        &tree,
        "pointermove",
        &InstanceId::simple("b"),
        Some(2),
        10.0,
        20.0,
        None,
        |_| {},
    )
    .unwrap();
    assert_eq!(captured.effective_target, InstanceId::simple("a"));

    // EVENT-02: Gesture arbitration — Drag suppresses Click; Scroll wins vertical over Drag;
    // cancel suppresses Click; competing pointer cannot hijack owner.
    let mut arb = GestureArbiter::new(GestureConfig::default());
    let btn = InstanceId::simple("a");

    // 1. Click without moving past drag slop
    arb.pointer_down(1, btn.clone(), 10.0, 10.0, 100, true, false, false);
    assert!(arb.pointer_move(1, 12.0, 10.0).is_empty());
    let up_acts = arb.pointer_up(1, Some(&btn), 12.0, 10.0, 120);
    assert_eq!(up_acts.len(), 1);
    assert_eq!(up_acts[0].kind, GestureKind::Click);

    // 2. Drag past threshold accepts Drag and rejects Click (NEVER double fires!)
    arb.pointer_down(1, btn.clone(), 10.0, 10.0, 600, true, false, false);
    let drag_acts = arb.pointer_move(1, 25.0, 10.0);
    assert_eq!(drag_acts.len(), 1);
    assert_eq!(drag_acts[0].kind, GestureKind::Drag);
    assert_eq!(
        arb.state_of(1, GestureKind::Click),
        Some(RecognizerState::Rejected)
    );
    // Competing pointer 2 cannot hijack active drag
    arb.pointer_down(
        2,
        InstanceId::simple("b"),
        0.0,
        0.0,
        610,
        true,
        false,
        false,
    );
    assert!(arb.pointer_move(2, 50.0, 50.0).is_empty());
    arb.cancel_pointer(2);
    assert_eq!(arb.active_owner().map(|(id, _)| id), Some(1));
    // Release after drag emits ZERO click
    assert!(arb.pointer_up(1, Some(&btn), 25.0, 10.0, 650).is_empty());

    // 3. Nested Drag + Scroll: dominant vertical motion accepts Scroll and rejects Drag & Click
    arb.pointer_down(3, btn.clone(), 10.0, 10.0, 800, true, true, false);
    let scr = arb.pointer_move(3, 11.0, 28.0);
    assert_eq!(scr.len(), 1);
    assert_eq!(scr[0].kind, GestureKind::Scroll);
    assert_eq!(
        arb.state_of(3, GestureKind::Drag),
        Some(RecognizerState::Rejected)
    );
    assert!(arb.pointer_up(3, Some(&btn), 11.0, 28.0, 840).is_empty());

    // 4. Cancel suppresses click
    arb.pointer_down(4, btn.clone(), 10.0, 10.0, 900, true, false, false);
    arb.cancel_pointer(4);
    assert!(arb.pointer_up(4, Some(&btn), 10.0, 10.0, 910).is_empty());
}

#[test]
fn skin01_skin02_skin03_five_skins_105_samples_live_swap_and_rollback() {
    let skins_src = std::fs::read_to_string(fixtures_dir().join("v05/skins.json")).unwrap();
    let skins = parse_skins_json(&skins_src).unwrap();
    assert_eq!(skins.len(), 5);

    // SKIN-01: 5 skins x 21 normalized samples = 105 samples, identical logical value/activation/keyboard
    for (name, skin) in &skins {
        let mut pair = SkinnedControlPair::new(skins.clone(), name).unwrap();
        let act_pt = match &skin.slots["activate"].hit {
            Shape::Rect { .. } => (160.0f32, 65.0f32),
            _ => (88.0f32, 78.0f32),
        };
        pair.pointer_down(act_pt.0, act_pt.1, 1);
        pair.pointer_up(act_pt.0, act_pt.1, 1);
        assert_eq!(pair.count(), 1, "skin {name} pointer activate");
        pair.key("Enter");
        assert_eq!(pair.count(), 2, "skin {name} keyboard activate");

        let mapping = skin.slots["adjust"].mapping.as_ref().unwrap();
        for i in 0..=20 {
            let v = i as f32 / 20.0;
            let (px, py) = match *mapping {
                AxisMapping::X { lo, hi } => (lo + (hi - lo) * v, 129.0),
                AxisMapping::Y { lo, hi } => (267.0, lo + (hi - lo) * v),
                AxisMapping::Angle { cx, cy, lo, hi } => {
                    let a = (lo + (hi - lo) * v).to_radians();
                    (cx + 43.0 * a.cos(), cy + 43.0 * a.sin())
                }
            };
            pair.pointer_down(px, py, 1);
            pair.pointer_up(px, py, 1);
            near(pair.value(), v as f64);
            let dl = pair.display_list(ColorProfile::SrgbCompatibility).unwrap();
            assert!(!dl.commands.is_empty());
        }
        // Keyboard semantic role routing identical across all 5 skins
        pair.key("Home");
        near(pair.value(), 0.0);
        pair.key("ArrowRight");
        near(pair.value(), 0.05);
        pair.key("End");
        near(pair.value(), 1.0);
        // Accessible roles remain independent of skin (`SKIN-03`)
        let snap = pair.snapshot();
        assert_eq!(
            snap.accessible_roles.get("activate").map(String::as_str),
            Some("button")
        );
        assert_eq!(
            snap.accessible_roles.get("adjust").map(String::as_str),
            Some("slider")
        );
    }

    // SKIN-02: Live skin swap preserves state & focus; cancels old capture so stale release cannot activate
    let mut pair = SkinnedControlPair::new(skins.clone(), "Studio").unwrap();
    pair.pointer_down(160.0, 129.0, 1);
    pair.pointer_up(160.0, 129.0, 1);
    near(pair.value(), 0.5);
    pair.swap_skin("Arcane").unwrap();
    near(pair.value(), 0.5);
    assert_eq!(pair.snapshot().focus.as_deref(), Some("adjust"));
    pair.key("ArrowRight");
    near(pair.value(), 0.55);

    // Active gesture canceled on swap; stale release at Arcane button coords cannot activate
    let mut pair2 = SkinnedControlPair::new(skins.clone(), "Studio").unwrap();
    pair2.pointer_down(160.0, 65.0, 9);
    pair2.swap_skin("Arcane").unwrap();
    pair2.pointer_up(88.0, 78.0, 9);
    assert_eq!(pair2.count(), 0);
    assert!(pair2.instances.capture.is_empty());
    assert!(pair2
        .log
        .iter()
        .any(|e| matches!(e, SkinEventLog::Cancel(_))));

    // Failed skin swap leaves prior skin, state, and capture completely intact
    let mut skins_with_bad = skins.clone();
    let mut bad = skins["Studio"].clone();
    bad.name = "Bad".into();
    bad.slots.clear();
    skins_with_bad.insert("Bad".into(), bad);
    let mut pair3 = SkinnedControlPair::new(skins_with_bad, "Studio").unwrap();
    pair3.pointer_down(160.0, 129.0, 2);
    let before_snap = pair3.snapshot();
    assert!(pair3.swap_skin("Bad").is_err());
    assert_eq!(pair3.snapshot(), before_snap);
    assert_eq!(
        pair3.instances.capture.get(&2),
        Some(&InstanceId::simple("adjust"))
    );

    // SKIN-03: Wrong role, invalid hit shape, and `eval()` expression rejected
    let mut wrong_role = skins["Studio"].clone();
    wrong_role.slots.get_mut("activate").unwrap().role = "textbox".into();
    assert!(validate_skin(&wrong_role, &[("activate", "button"), ("adjust", "slider")]).is_err());

    let mut bad_shape = skins["Studio"].clone();
    bad_shape.slots.get_mut("activate").unwrap().hit = Shape::rect(0.0, 0.0, -1.0, 3.0);
    assert!(validate_skin(&bad_shape, &[("activate", "button"), ("adjust", "slider")]).is_err());

    let mut eval_skin = skins["Studio"].clone();
    eval_skin.paint = vec![serde_json::json!({"op":"rect","w":"=eval(1)"})];
    assert!(validate_skin(&eval_skin, &[("activate", "button"), ("adjust", "slider")]).is_err());

    // Nonrectangular polygon corner in Arcane misses; inside hits
    let mut arcane = SkinnedControlPair::new(skins, "Arcane").unwrap();
    arcane.pointer_down(20.0, 48.0, 1);
    arcane.pointer_up(20.0, 48.0, 1);
    assert_eq!(arcane.count(), 0);
    arcane.pointer_down(88.0, 78.0, 1);
    arcane.pointer_up(88.0, 78.0, 1);
    assert_eq!(arcane.count(), 1);
}

#[test]
fn beh01_and_beh02_516_equivalence_widgets_private_state_and_atomic_rollback() {
    let widgets_src = std::fs::read_to_string(fixtures_dir().join("v04/widgets.aul")).unwrap();
    let prog = ComposableProgram::compile(&widgets_src).unwrap();

    // Verify all 7 v0.4 widgets work identically in Rust runtime & emit validated DisplayLists
    // Slider
    let mut slider = ComposableRuntime::new(prog.clone(), "Slider").unwrap();
    slider
        .pointer("down", Some("touch"), 100.0, 73.0, 1)
        .unwrap();
    slider.pointer("move", None, 400.0, 73.0, 1).unwrap();
    slider.pointer("up", None, 400.0, 73.0, 1).unwrap();
    near(slider.state["value"].as_num().unwrap(), 1.0);
    slider
        .pointer("down", Some("touch"), 160.0, 73.0, 1)
        .unwrap();
    slider.pointer("up", Some("touch"), 160.0, 73.0, 1).unwrap();
    slider.key("ArrowRight").unwrap();
    near(slider.state["value"].as_num().unwrap(), 0.55);

    // Knob polar mapping
    let mut knob = ComposableRuntime::new(prog.clone(), "Knob").unwrap();
    knob.pointer("down", Some("touch"), 160.0, 30.0, 1).unwrap();
    knob.pointer("up", Some("touch"), 160.0, 30.0, 1).unwrap();
    near(knob.state["value"].as_num().unwrap(), 0.5);

    // ColorPicker atomic dual-write + nested repeat 245 unique nodes
    let mut picker = ComposableRuntime::new(prog.clone(), "ColorPicker").unwrap();
    assert_eq!(picker.nodes.len(), 245);
    picker
        .pointer("down", Some("pick"), 116.0, 75.0, 1)
        .unwrap();
    picker.pointer("up", Some("pick"), 116.0, 75.0, 1).unwrap();
    near(picker.state["hue"].as_num().unwrap(), 180.0);
    near(picker.state["light"].as_num().unwrap(), 50.0);

    // RadialMenu drag suppresses click & cancel suppresses click
    let mut radial = ComposableRuntime::new(prog.clone(), "RadialMenu").unwrap();
    radial
        .pointer("down", Some("wedge/i:4"), 0.0, 0.0, 1)
        .unwrap();
    radial
        .pointer("move", Some("wedge/i:4"), 10.0, 0.0, 1)
        .unwrap();
    radial
        .pointer("up", Some("wedge/i:4"), 10.0, 0.0, 1)
        .unwrap();
    near(radial.state["active"].as_num().unwrap(), 0.0);
    radial
        .pointer("down", Some("wedge/i:4"), 0.0, 0.0, 1)
        .unwrap();
    radial
        .pointer("up", Some("wedge/i:4"), 0.0, 0.0, 1)
        .unwrap();
    near(radial.state["active"].as_num().unwrap(), 4.0);

    // Timeline playhead + independent keyframes
    let mut tl = ComposableRuntime::new(prog.clone(), "Timeline").unwrap();
    tl.pointer("down", Some("scrub"), 160.0, 50.0, 1).unwrap();
    tl.pointer("up", Some("scrub"), 160.0, 50.0, 1).unwrap();
    near(tl.state["time"].as_num().unwrap(), 0.5);
    tl.pointer("down", Some("a"), 22.0 + 276.0 * 0.17, 91.0, 1)
        .unwrap();
    tl.pointer("move", None, 229.0, 91.0, 1).unwrap();
    tl.pointer("up", None, 229.0, 91.0, 1).unwrap();
    near(tl.state["keyA"].as_num().unwrap(), 0.75);
    near(tl.state["keyB"].as_num().unwrap(), 0.64);
    near(tl.state["time"].as_num().unwrap(), 0.5);

    // All 7 widgets emit valid DisplayLists through the exact same generic pipeline
    for name in prog.widgets.keys() {
        let rt = ComposableRuntime::new(prog.clone(), name).unwrap();
        let dl = rt.to_display_list(ColorProfile::SrgbCompatibility).unwrap();
        assert!(!dl.commands.is_empty(), "widget {name} display list empty");
    }

    // BEH-01: 516 shared-vs-inline equivalence cases across all 64 controls (control0..control63)
    let shared_src =
        std::fs::read_to_string(fixtures_dir().join("v04/bench_64_shared.aul")).unwrap();
    let inline_src =
        std::fs::read_to_string(fixtures_dir().join("v04/bench_64_inline.aul")).unwrap();
    let p_shared = ComposableProgram::compile(&shared_src).unwrap();
    let p_inline = ComposableProgram::compile(&inline_src).unwrap();
    let sample_xs = [0.0f32, 24.0, 75.0, 160.0, 210.0, 296.0, 350.0, 410.0];
    let mut rs = ComposableRuntime::new(p_shared.clone(), "Bench").unwrap();
    let mut ri = ComposableRuntime::new(p_inline.clone(), "Bench").unwrap();
    let mut equiv_cases = 0usize;
    for idx in 0..64 {
        let cid = format!("control{idx}");
        for &x in &sample_xs {
            rs.pointer("down", Some(&cid), x, 73.0, 1).unwrap();
            rs.pointer("move", None, x + 12.0, 73.0, 1).unwrap();
            rs.pointer("up", None, x + 12.0, 73.0, 1).unwrap();
            ri.pointer("down", Some(&cid), x, 73.0, 1).unwrap();
            ri.pointer("move", None, x + 12.0, 73.0, 1).unwrap();
            ri.pointer("up", None, x + 12.0, 73.0, 1).unwrap();
            assert_eq!(rs.state, ri.state, "divergence on {cid} @ x={x}");
            equiv_cases += 1;
        }
    }
    // + 4 extra click samples on bench_1_shared vs bench_1_inline = 516 exact equivalence cases!
    let s1 = ComposableProgram::compile(
        &std::fs::read_to_string(fixtures_dir().join("v04/bench_1_shared.aul")).unwrap(),
    )
    .unwrap();
    let i1 = ComposableProgram::compile(
        &std::fs::read_to_string(fixtures_dir().join("v04/bench_1_inline.aul")).unwrap(),
    )
    .unwrap();
    let mut rs0 = ComposableRuntime::new(s1, "Bench").unwrap();
    let mut ri0 = ComposableRuntime::new(i1, "Bench").unwrap();
    for x in [30.0f32, 100.0, 200.0, 280.0] {
        rs0.pointer("down", Some("control0"), x, 73.0, 1).unwrap();
        rs0.pointer("up", Some("control0"), x, 73.0, 1).unwrap();
        ri0.pointer("down", Some("control0"), x, 73.0, 1).unwrap();
        ri0.pointer("up", Some("control0"), x, 73.0, 1).unwrap();
        assert_eq!(rs0.state, ri0.state);
        equiv_cases += 1;
    }
    assert_eq!(equiv_cases, 516);

    // BEH-02: No eval; atomic rollback on invalid 2nd write & derived geometry failure;
    // private behavior state & command permission allowlist
    assert!(parse_expr("eval(\"1+1\")").is_err());

    let p_bad_write = ComposableProgram::compile(
        "widget Broken 100 100:\n  state a=1 b=2\n  Rect r x=0 y=0 w=10 h=10 hit=true:\n    on click:\n      set a = 3\n      set b = 1/0\n",
    )
    .unwrap();
    let mut rt_bad = ComposableRuntime::new(p_bad_write, "Broken").unwrap();
    rt_bad.pointer("down", Some("r"), 5.0, 5.0, 1).unwrap();
    assert!(rt_bad.pointer("up", Some("r"), 5.0, 5.0, 1).is_err());
    assert_eq!(rt_bad.state["a"], ExprVal::Num(1.0));
    assert_eq!(rt_bad.state["b"], ExprVal::Num(2.0));

    let p_bad_geom = ComposableProgram::compile(
        "widget BrokenGeom 100 100:\n  state a=1\n  Rect r x=0 y=0 w=1/s.a h=10 hit=true:\n    on click:\n      set a = 0\n",
    )
    .unwrap();
    let mut rt_geom = ComposableRuntime::new(p_bad_geom, "BrokenGeom").unwrap();
    rt_geom.pointer("down", Some("r"), 5.0, 5.0, 1).unwrap();
    assert!(rt_geom.pointer("up", Some("r"), 5.0, 5.0, 1).is_err());
    assert_eq!(rt_geom.state["a"], ExprVal::Num(1.0));

    // Private per-behavior state + permission allowlist
    let p_priv = ComposableProgram::compile(
        "behavior Counter target:\n  state hits=0\n  on click:\n    set p.hits = p.hits + 1\n    set $target = p.hits * 10\nwidget W 100 100:\n  state out=0 secret=42\n  Rect r x=0 y=0 w=20 h=20 hit=true:\n    use Counter target=out\n",
    )
    .unwrap();
    let mut rt_priv = ComposableRuntime::new(p_priv, "W").unwrap();
    // Restrict writes to only `secret` -> attempting to write `out` denied!
    rt_priv.allowed_writes = Some(IndexSet::from(["secret".to_string()]));
    rt_priv.pointer("down", Some("r"), 5.0, 5.0, 1).unwrap();
    assert_eq!(
        rt_priv
            .pointer("up", Some("r"), 5.0, 5.0, 1)
            .unwrap_err()
            .diagnostics[0]
            .code,
        "permission_denied"
    );
    // Allow `out` -> private state increments cleanly per behavior instance
    rt_priv.allowed_writes = Some(IndexSet::from(["out".to_string()]));
    rt_priv.pointer("down", Some("r"), 5.0, 5.0, 1).unwrap();
    rt_priv.pointer("up", Some("r"), 5.0, 5.0, 1).unwrap();
    assert_eq!(rt_priv.state["out"], ExprVal::Num(10.0));
    rt_priv.pointer("down", Some("r"), 5.0, 5.0, 1).unwrap();
    rt_priv.pointer("up", Some("r"), 5.0, 5.0, 1).unwrap();
    assert_eq!(rt_priv.state["out"], ExprVal::Num(20.0));

    // Conflicting handlers rejected at compile time
    assert!(ComposableProgram::compile(
        "behavior B target:\n  on click:\n    set $target = 1\nwidget Bad 100 100:\n  state n=0\n  Rect r x=0 y=0 w=10 h=10:\n    use B target=n\n    on click:\n      set n = 2\n"
    ).is_err());

    let _ = IndexMap::<String, ExprVal>::new();
}
