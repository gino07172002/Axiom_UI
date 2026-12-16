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
        instance_override: Default::default(),
        binding: state_map(&[("opacity", TypedValue::Float(0.5))]),
        runtime_debug: Default::default(),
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
    g.authorize_writable_typed("x", ValueType::Float);
    // Wrong type rejected before commit (`P1.4`)
    assert_eq!(
        g.request_write("x", TypedValue::String("bad".into()))
            .unwrap_err()
            .diagnostics[0]
            .code,
        "type_mismatch"
    );
    g.request_write("x", TypedValue::Float(4.0)).unwrap();
    g.request_write("x", TypedValue::Float(5.0)).unwrap(); // coalesced to single write
    let proposed = g.commit_writes();
    assert_eq!(proposed.len(), 1);
    assert_eq!(proposed[0].value, TypedValue::Float(5.0));
    // Before host ack, graph STILL reflects authoritative host input (2.0 -> z=7.0)!
    near(
        g.evaluate_all()
            .unwrap()
            .get("z")
            .unwrap()
            .as_f64()
            .unwrap(),
        7.0,
    );
    // Host acknowledges (accepting 5.0) -> now z updates to 16.0!
    g.apply_host_ack("x", TypedValue::Float(5.0)).unwrap();
    near(
        g.evaluate_all()
            .unwrap()
            .get("z")
            .unwrap()
            .as_f64()
            .unwrap(),
        16.0,
    );
    // Host rejection leaves input untouched
    g.request_write("x", TypedValue::Float(99.0)).unwrap();
    let _ = g.commit_writes();
    g.reject_host_write("x");
    near(
        g.evaluate_all()
            .unwrap()
            .get("z")
            .unwrap()
            .as_f64()
            .unwrap(),
        16.0,
    );
    // Re-entrant write during host commit callback is rejected (`P1.4`)
    g.request_write("x", TypedValue::Float(10.0)).unwrap();
    let rec_err = g.commit_with_host(|cmd, graph| {
        graph.request_write("x", TypedValue::Float(11.0))?;
        Ok(Some(cmd.value.clone()))
    });
    assert_eq!(rec_err.unwrap_err().diagnostics[0].code, "recursive_write");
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

#[test]
fn codex_batch2_runtime_gestures_behaviors_skins_layout_virt_anim() {
    use axiom_ui_core::{
        compute_layout, execute_authoring_commands, validate_skin_for_spec, ActionRef,
        AnimationEngine, BehaviorCmd, ClockDomain, CommandPermissions, CustomLayoutAlgorithm,
        Easing, ExecutionBudget, ExprEnv, ExprVal, FillPolicy, HeuristicTextMeasurer, LayoutNode,
        LayoutRegistry, Length, Rect, RepeatKey, SemanticControlSpec, Shape, SkinDef, SkinSlotDef,
        VirtualListController,
    };
    use indexmap::IndexMap;

    // 1. P1.5: Typed repeat keys (`Int(42) != Str("42")`), same-kind schema change resets state,
    //    ancestor hiding cancels descendant capture, multi-surface capture keys, and live teardown callbacks!
    let k_int = InstanceId::keyed_typed("doc", vec![], vec![RepeatKey::Int(42)], "row");
    let k_str = InstanceId::keyed_typed("doc", vec![], vec![RepeatKey::Str("42".into())], "row");
    assert_ne!(k_int, k_str);

    let mut tree = InstanceTree::new();
    let mut leaf = InstanceSpec::new(InstanceId::simple("leaf"), "Panel");
    leaf.initial_state
        .insert("count".into(), TypedValue::Int(1));
    let mut parent = InstanceSpec::new(InstanceId::simple("parent"), "Box");
    parent.children.push(leaf.clone());
    let mut root = InstanceSpec::new(InstanceId::simple("root"), "Window");
    root.children.push(parent.clone());
    tree.reconcile(&root).unwrap();
    tree.nodes
        .get_mut(&InstanceId::simple("leaf"))
        .unwrap()
        .state
        .insert("count".into(), TypedValue::Int(99));

    // Multi-surface capture isolation: same pointer_id 1 on surface 1 and surface 2 do NOT collide
    tree.set_capture_on_surface(1, 1, InstanceId::simple("leaf"))
        .unwrap();
    tree.set_capture_on_surface(2, 1, InstanceId::simple("parent"))
        .unwrap();
    assert_eq!(tree.capture_owner(1, 1), Some(&InstanceId::simple("leaf")));
    assert_eq!(
        tree.capture_owner(2, 1),
        Some(&InstanceId::simple("parent"))
    );

    // Hiding ANCESTOR `parent` MUST cancel descendant `leaf` capture while old live instance exists in callback!
    let mut saw_live_during_cancel = false;
    let mut root_hidden = root.clone();
    root_hidden.children[0].hidden = true;
    let evs = tree
        .reconcile_with_callbacks(&root_hidden, |ev, live_tree| {
            if let LifecycleEvent::PointerCancel { id, .. } = ev {
                if id == &InstanceId::simple("leaf") && live_tree.nodes.contains_key(id) {
                    saw_live_during_cancel = true;
                }
            }
        })
        .unwrap();
    assert!(saw_live_during_cancel);
    assert!(evs.iter().any(|e| matches!(
        e,
        LifecycleEvent::PointerCancel { id, pointer_id: 1 } if id == &InstanceId::simple("leaf")
    )));
    assert!(tree.capture_owner(1, 1).is_none());
    // Dispatching to effectively-hidden descendant is rejected!
    assert!(dispatch_event(
        &tree,
        "pointermove",
        &InstanceId::simple("leaf"),
        Some(1),
        0.0,
        0.0,
        None,
        |_| {}
    )
    .is_err());

    // Same-kind schema change (field type Int -> String) MUST reset incompatible state!
    let mut root_schema2 = root.clone();
    root_schema2.children[0].children[0]
        .initial_state
        .insert("count".into(), TypedValue::String("reset".into()));
    tree.reconcile(&root_schema2).unwrap();
    assert_eq!(
        tree.state(&InstanceId::simple("leaf"))
            .unwrap()
            .get("count"),
        Some(&TypedValue::String("reset".into()))
    );

    // 2. P1.6: Pinch rejects Click and LongPress on BOTH pointers + hierarchical child-drag vs parent-scroll
    let mut ga = GestureArbiter::default();
    let canvas = InstanceId::simple("canvas");
    ga.pointer_down(1, canvas.clone(), 100.0, 100.0, 0, true, false, true);
    ga.pointer_down(2, canvas.clone(), 200.0, 100.0, 10, true, false, true);
    let pinch_acts = ga.pointer_move(2, 240.0, 100.0);
    assert_eq!(pinch_acts.len(), 1);
    assert_eq!(pinch_acts[0].kind, GestureKind::Pinch);
    // Advancing clock past long_press_ms MUST NOT emit LongPress during pinch!
    assert!(ga.tick(1000).is_empty());
    // Releasing primary pointer over original target MUST NOT emit Click after pinch!
    assert!(ga
        .pointer_up(1, Some(&canvas), 100.0, 100.0, 1050)
        .is_empty());
    assert!(ga
        .pointer_up(2, Some(&canvas), 240.0, 100.0, 1060)
        .is_empty());

    // Hierarchical child-drag vs ancestor-scroll competition
    let mut ga_h = GestureArbiter::default();
    let child_item = InstanceId::simple("slider_knob");
    let scroll_pane = InstanceId::simple("scroll_view");
    ga_h.pointer_down_hierarchy(
        1,
        child_item.clone(),
        scroll_pane.clone(),
        50.0,
        50.0,
        0,
        false,
    );
    let scroll_win = ga_h.pointer_move(1, 51.0, 75.0);
    assert_eq!(scroll_win[0].kind, GestureKind::Scroll);
    assert_eq!(scroll_win[0].target, scroll_pane);
    ga_h.cancel_all();
    ga_h.pointer_down_hierarchy(
        2,
        child_item.clone(),
        scroll_pane.clone(),
        50.0,
        50.0,
        0,
        false,
    );
    let drag_win = ga_h.pointer_move(2, 75.0, 51.0);
    assert_eq!(drag_win[0].kind, GestureKind::Drag);
    assert_eq!(drag_win[0].target, child_item);

    // 3. P1.7: Aggregate nested repeat budget + unified authoring BehaviorCmd interpreter atomic rollback
    let nested_bomb = r##"
widget Bomb 100 100:
  repeat i 100:
    repeat j 100:
      Rect r x=i y=j w=1 h=1 fill="#ffffff"
"##;
    let prog = ComposableProgram::compile(nested_bomb).unwrap();
    assert_eq!(
        ComposableRuntime::new(prog, "Bomb")
            .unwrap_err()
            .diagnostics[0]
            .code,
        "primitive_budget_exceeded"
    );

    let mut st = IndexMap::new();
    st.insert("x".into(), ExprVal::Num(1.0));
    let mut cap = false;
    let mut perms = CommandPermissions::default();
    perms.allowed_state_writes.insert("x".into());
    perms.allowed_emit_actions.insert("save".into());
    perms.allow_capture_control = true;
    let mut budget = ExecutionBudget::default();
    // Second command (`emit forbidden`) fails -> BOTH `x` write and `RequestCapture` roll back!
    let err = execute_authoring_commands(
        &[
            BehaviorCmd::Set {
                target: "x".into(),
                expr: "42".into(),
            },
            BehaviorCmd::RequestCapture,
            BehaviorCmd::Emit {
                action: ActionRef {
                    name: "forbidden".into(),
                    args: vec![],
                },
            },
        ],
        &mut st,
        &mut cap,
        &ExprEnv::new(),
        &perms,
        &mut budget,
    );
    assert_eq!(err.unwrap_err().diagnostics[0].code, "permission_denied");
    assert_eq!(st["x"].as_num().unwrap(), 1.0);
    assert!(!cap);

    // Valid batch commits state + capture + typed action atomically
    let out = execute_authoring_commands(
        &[
            BehaviorCmd::Set {
                target: "x".into(),
                expr: "42".into(),
            },
            BehaviorCmd::RequestCapture,
            BehaviorCmd::Emit {
                action: ActionRef {
                    name: "save".into(),
                    args: vec![],
                },
            },
        ],
        &mut st,
        &mut cap,
        &ExprEnv::new(),
        &perms,
        &mut budget,
    )
    .unwrap();
    assert_eq!(st["x"].as_num().unwrap(), 42.0);
    assert!(cap);
    assert_eq!(out.emitted_actions.len(), 1);

    // 4. P2.3: Skin validation rejects undeclared interactive extra slots
    let mut bad_slots = IndexMap::new();
    bad_slots.insert(
        "activate".into(),
        SkinSlotDef {
            role: "button".into(),
            hit: Shape::Rect {
                x: 0.0,
                y: 0.0,
                w: 40.0,
                h: 20.0,
                radius: 0.0,
            },
            mapping: None,
        },
    );
    bad_slots.insert(
        "hijack".into(),
        SkinSlotDef {
            role: "button".into(),
            hit: Shape::Rect {
                x: 0.0,
                y: 0.0,
                w: 40.0,
                h: 20.0,
                radius: 0.0,
            },
            mapping: None,
        },
    );
    let extra_skin = SkinDef {
        name: "Extra".into(),
        target_control: "Button".into(),
        slots: bad_slots,
        paint: vec![],
    };
    let spec = SemanticControlSpec::new("Button", &[("activate", "button")]);
    assert_eq!(
        validate_skin_for_spec(&extra_skin, &spec)
            .unwrap_err()
            .diagnostics[0]
            .code,
        "undeclared_slot"
    );

    // 5. P2.4: Layout rejects duplicate ID, inverted min>max, and short custom placement vector
    let mut dup_root = LayoutNode::new("r", "flex_column");
    dup_root.children.push(LayoutNode::leaf("dup", 10.0, 10.0));
    dup_root.children.push(LayoutNode::leaf("dup", 10.0, 10.0));
    assert_eq!(
        compute_layout(
            &dup_root,
            Rect::new(0.0, 0.0, 200.0, 200.0),
            &LayoutRegistry::new(),
            &HeuristicTextMeasurer
        )
        .unwrap_err()
        .diagnostics[0]
            .code,
        "duplicate_layout_id"
    );
    let mut inv = LayoutNode::leaf("inv", 50.0, 50.0);
    inv.style.min_width = 100.0;
    inv.style.max_width = 50.0;
    assert_eq!(
        compute_layout(
            &inv,
            Rect::new(0.0, 0.0, 200.0, 200.0),
            &LayoutRegistry::new(),
            &HeuristicTextMeasurer
        )
        .unwrap_err()
        .diagnostics[0]
            .code,
        "invalid_bounds"
    );
    struct ShortLayout;
    impl CustomLayoutAlgorithm for ShortLayout {
        fn measure(
            &self,
            _n: &LayoutNode,
            _c: axiom_ui_core::Constraints,
            _s: &[(f32, f32)],
        ) -> (f32, f32) {
            (100.0, 100.0)
        }
        fn arrange(&self, _n: &LayoutNode, _r: Rect, _s: &[(f32, f32)]) -> Vec<Rect> {
            vec![Rect::new(0.0, 0.0, 10.0, 10.0)] // only 1 placement for 2 children!
        }
    }
    let mut reg = LayoutRegistry::new();
    reg.register("short_bad", std::sync::Arc::new(ShortLayout));
    let mut short_root = LayoutNode::new("sr", "short_bad");
    short_root.children.push(LayoutNode::leaf("c1", 10.0, 10.0));
    short_root.children.push(LayoutNode::leaf("c2", 10.0, 10.0));
    assert_eq!(
        compute_layout(
            &short_root,
            Rect::new(0.0, 0.0, 200.0, 200.0),
            &reg,
            &HeuristicTextMeasurer
        )
        .unwrap_err()
        .diagnostics[0]
            .code,
        "invalid_layout_placements"
    );

    // 6. P2.5: Variable-height anchor compensation + stale async generation rejection + mounted_rows
    let keys: Vec<String> = (0..200).map(|i| format!("r{i}")).collect();
    let mut vl = VirtualListController::new(keys, 24.0, 240.0, 2);
    let reqs = vl.set_scroll_requests(480.0); // anchor at r20 (top = 480)
    assert_eq!(vl.anchor_key.as_deref(), Some("r20"));
    assert!(vl.mounted_rows.len() <= 16);
    // Measuring row r5 ABOVE anchor grows it from 24 -> 64 (+40px); scroll_y MUST compensate to 520!
    vl.set_measured_height("r5", 64.0);
    assert!((vl.scroll_y - 520.0).abs() < 1e-3);
    assert!((vl.row_top(20) - 520.0).abs() < 1e-3);
    // Updating keys increments data_generation; stale page completion from old gen is rejected!
    let old_req = reqs[0];
    let mut reordered = vl.keys.clone();
    reordered.insert(0, "r_new".into());
    vl.update_keys(reordered);
    assert!(!vl.complete_page_load(old_req.page, old_req.generation));

    // 7. P2.6: Finished animation stops masking base property (default RemoveOnFinish) + repeated reverse
    let mut anim = AnimationEngine::new();
    anim.start_tween(
        "fade",
        "btn",
        "opacity",
        0.0,
        1.0,
        100.0,
        Easing::Linear,
        AnimComposeMode::Replace,
        ClockDomain::UiUnscaled,
        0,
    );
    anim.step(50.0, 50.0);
    assert_eq!(anim.overlays_for("btn", "opacity").len(), 1);
    // Repeated reversal toggles cleanly between true origin 0.0 and 1.0!
    anim.reverse("fade"); // target -> 0.0
    assert!((anim.get("fade").unwrap().to - 0.0).abs() < 1e-6);
    anim.step(20.0, 20.0);
    anim.reverse("fade"); // target -> 1.0 (NOT intermediate 0.5!)
    assert!((anim.get("fade").unwrap().to - 1.0).abs() < 1e-6);
    anim.step(120.0, 120.0);
    assert!(anim.get("fade").unwrap().finished);
    // Default FillPolicy::RemoveOnFinish reveals base property once finished!
    assert!(anim.overlays_for("btn", "opacity").is_empty());
    // Opt-in Hold keeps overlay active
    anim.set_fill_policy("fade", FillPolicy::Hold);
    assert_eq!(anim.overlays_for("btn", "opacity").len(), 1);

    // 8. Regression checks from Codex re-review:
    // (a) Nonfinite or wrong-type host normalization in `commit_with_host` MUST NOT leave writes locked!
    let mut g_rec = ReactiveGraph::new();
    g_rec.set_input("x", TypedValue::Float(1.0)).unwrap();
    g_rec.authorize_writable_typed("x", ValueType::Float);
    g_rec.request_write("x", TypedValue::Float(2.0)).unwrap();
    assert!(g_rec
        .commit_with_host(|_, _| Ok(Some(TypedValue::Float(f64::NAN))))
        .is_err());
    // Subsequent write must succeed (in_write_commit was cleanly cleared!)
    g_rec.request_write("x", TypedValue::Float(3.0)).unwrap();
    let ok_writes = g_rec
        .commit_with_host(|cmd, _| Ok(Some(cmd.value.clone())))
        .unwrap();
    assert_eq!(ok_writes.len(), 1);

    // (b) Accepted LongPress blocks subsequent Pinch on the same target!
    let mut arb_lp = GestureArbiter::new(GestureConfig::default());
    let target_lp = InstanceId::simple("canvas");
    arb_lp.pointer_down(1, target_lp.clone(), 100.0, 100.0, 0, false, false, true);
    let lp_events = arb_lp.tick(600);
    assert!(lp_events.iter().any(|g| g.kind == GestureKind::LongPress));
    // Landing a 2nd finger after LongPress was accepted must NOT start a Pinch!
    arb_lp.pointer_down(2, target_lp, 160.0, 100.0, 610, false, false, false);
    let after_move = arb_lp.pointer_move(2, 260.0, 100.0);
    assert!(
        !after_move.iter().any(|g| g.kind == GestureKind::Pinch),
        "accepted LongPress must block subsequent Pinch"
    );
    let _ = Length::Auto;
}
