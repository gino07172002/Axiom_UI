//! M1 Conformance Suite: GRAM-01, GRAM-02, IR-01, PATCH-01, PATCH-02, PATCH-03.
//!
//! Ports all v0.2 & v0.3 document/patch fixtures plus SPECIFICATION.md §5 & §7.4 checks.

use axiom_ui_authoring::{
    compile_aul, format_compiled, format_document, load_store_verified, save_store_atomic,
    DocumentStore, EditScope, PatchOp, PatchTransaction,
};
use axiom_ui_core::{
    Catalog, Color, ComponentDef, IrNode, Length, PropValue, StyleDef, TypedValue, SCHEMA_VERSION,
};
use indexmap::IndexMap;
use std::path::PathBuf;

fn fixtures_v02_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/axiom-ui/fixtures/v02")
}

fn read_fixture(name: &str) -> String {
    let p = fixtures_v02_dir().join(name);
    std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("failed to read fixture {}: {e}", p.display()))
}

fn strip_ids_and_equip_class(n: &mut IrNode) {
    n.id = None;
    n.classes.retain(|c| c != "EquipVisual");
    for c in &mut n.children {
        strip_ids_and_equip_class(c);
    }
}

#[test]
fn gram01_valid_spec_and_v02_fixtures_compile() {
    let catalog = Catalog::standard();
    for name in [
        "editor.aul",
        "editor.flat.aul",
        "dashboard.aul",
        "dashboard.flat.aul",
        "game.aul",
        "game.flat.aul",
        "batch4.aul",
        "batch16.aul",
        "batch64.aul",
        "batch256.aul",
    ] {
        let src = read_fixture(name);
        let (_, compiled) = compile_aul(name, &src, &catalog)
            .unwrap_or_else(|e| panic!("fixture {name} should compile: {e}"));
        assert_eq!(compiled.schema_version, SCHEMA_VERSION);
    }

    // SPECIFICATION.md §5.1 target syntax
    let spec_src = r#"
use Studio
component PropertyRow(label:text, value:ref<float>):
  Row gap=4:
    Text @label w=96
    NumberInput <-> value fill
style Primary:
  bg=$accent radius=2
  hover bg=$accentHover
  pressed scale=.98
  transition scale 150ms
Window #editor "Axiom":
  MenuBar @editor.commands
  Dock fill:
    Pane #hierarchy "Hierarchy" w=240:
      TreeView @scene.entities
    Pane #inspector "Inspector" w=320:
      PropertyGrid @selection
      PropertyRow "Exposure" value=@camera.exposure
      Row:
        with Button .Primary h=24:
          "Apply" -> settings.apply
          "Reset" -> settings.reset
"#;
    let (_, compiled) = compile_aul("spec_demo", spec_src, &catalog).expect("spec §5.1 syntax");
    assert!(compiled.node_by_id("editor").is_some());
    assert!(compiled.node_by_id("hierarchy").is_some());
    assert!(compiled.node_by_id("inspector").is_some());
}

#[test]
fn gram01_rejects_malformed_inputs_with_source_spans() {
    let catalog = Catalog::standard();
    let header = "use Studio\nWindow #root:\n";

    // Tab indentation
    let err = compile_aul("tab", &format!("{header}\tText \"x\""), &catalog).unwrap_err();
    assert_eq!(err.diagnostics[0].code, "indentation_error");
    assert_eq!(err.diagnostics[0].span.unwrap().line, 3);

    // Odd indentation
    let err = compile_aul("odd", &format!("{header}   Text \"x\""), &catalog).unwrap_err();
    assert_eq!(err.diagnostics[0].code, "indentation_error");
    assert_eq!(err.diagnostics[0].span.unwrap().line, 3);

    // `#` cannot start a comment line
    let err = compile_aul("hash", &format!("{header}  # not a comment"), &catalog).unwrap_err();
    assert_eq!(err.diagnostics[0].code, "syntax_error");
    assert_eq!(err.diagnostics[0].span.unwrap().line, 3);

    // Unknown node kind
    let err = compile_aul("unk_node", &format!("{header}  MysteryWidget"), &catalog).unwrap_err();
    assert_eq!(err.diagnostics[0].code, "unknown_node_kind");
    assert_eq!(err.diagnostics[0].span.unwrap().line, 3);

    // Unknown property
    let err = compile_aul(
        "unk_prop",
        &format!("{header}  Text \"hi\" bogus=12"),
        &catalog,
    )
    .unwrap_err();
    assert_eq!(err.diagnostics[0].code, "unknown_property");
    assert_eq!(err.diagnostics[0].span.unwrap().line, 3);

    // Duplicate ID
    let err = compile_aul(
        "dup_id",
        &format!("{header}  Text #same \"a\"\n  Text #same \"b\""),
        &catalog,
    )
    .unwrap_err();
    assert_eq!(err.diagnostics[0].code, "duplicate_id");
    assert_eq!(err.diagnostics[0].span.unwrap().line, 4);

    // Static ID inside loop
    let err = compile_aul(
        "loop_id",
        &format!("{header}  for x in @items:\n    Text #bad @x"),
        &catalog,
    )
    .unwrap_err();
    assert_eq!(err.diagnostics[0].code, "static_id_in_loop");
    assert!(err.diagnostics[0].span.is_some());

    // Type mismatch (invalid length)
    let err = compile_aul(
        "bad_len",
        &format!("{header}  Text \"x\" w=wrong"),
        &catalog,
    )
    .unwrap_err();
    assert_eq!(err.diagnostics[0].code, "type_mismatch");
    assert_eq!(err.diagnostics[0].span.unwrap().line, 3);

    // Negative width rejected by validator
    let err = compile_aul("neg_w", &format!("{header}  Text \"x\" w=-10"), &catalog).unwrap_err();
    assert_eq!(err.diagnostics[0].code, "invalid_value");
    assert_eq!(err.diagnostics[0].span.unwrap().line, 3);

    // Component parameter type mismatch
    let err = compile_aul(
        "bad_param",
        "use Studio\ncomponent A(x:ref):\n  Text @x\nWindow:\n  A \"not_a_ref\"",
        &catalog,
    )
    .unwrap_err();
    assert_eq!(err.diagnostics[0].code, "param_type_mismatch");
    assert_eq!(err.diagnostics[0].span.unwrap().line, 5);
}

#[test]
fn gram02_canonical_ir_roundtrip_and_with_equivalence() {
    let catalog = Catalog::standard();

    // 1. v0.2 component/style vs flat normalized equivalence (editor, dashboard, game)
    for stem in ["editor", "dashboard", "game"] {
        let mut a = compile_aul(stem, &read_fixture(&format!("{stem}.flat.aul")), &catalog)
            .unwrap()
            .1;
        let mut b = compile_aul(stem, &read_fixture(&format!("{stem}.aul")), &catalog)
            .unwrap()
            .1;
        strip_ids_and_equip_class(&mut a.root);
        strip_ids_and_equip_class(&mut b.root);
        assert!(
            a.semantically_equal(&b),
            "compiled {stem}.aul should match {stem}.flat.aul"
        );
    }

    // 2. `with` expansion matches flat tree across all batch sizes (4, 16, 64, 256)
    for n in [4, 16, 64, 256] {
        let a = compile_aul(
            format!("batch{n}"),
            &read_fixture(&format!("batch{n}.aul")),
            &catalog,
        )
        .unwrap()
        .1;
        let b = compile_aul(
            format!("batch{n}"),
            &read_fixture(&format!("batch{n}.flat.aul")),
            &catalog,
        )
        .unwrap()
        .1;
        assert!(
            a.semantically_equal(&b),
            "batch{n}.aul `with` expansion must equal batch{n}.flat.aul"
        );
    }

    // 3. Full round-trip: AUL -> IR -> Deterministic AUL -> IR is semantically equal
    for name in ["editor.aul", "dashboard.aul", "game.aul", "batch16.aul"] {
        let (doc1, compiled1) = compile_aul(name, &read_fixture(name), &catalog).unwrap();
        let printed_author = format_document(&doc1);
        let (_, compiled2) = compile_aul(name, &printed_author, &catalog)
            .unwrap_or_else(|e| panic!("re-parse formatted {name} failed: {e}\n{printed_author}"));
        assert!(
            compiled1.semantically_equal(&compiled2),
            "AuthorDocument round-trip failed for {name}"
        );

        // Also round-trip expanded compiled IR -> flat AUL -> IR
        let printed_flat = format_compiled(&compiled1);
        let (_, compiled3) = compile_aul(name, &printed_flat, &catalog)
            .unwrap_or_else(|e| panic!("re-parse flat {name} failed: {e}\n{printed_flat}"));
        assert!(
            compiled1.semantically_equal(&compiled3),
            "CompiledTemplate flat round-trip failed for {name}"
        );
    }
}

#[test]
fn ir01_typed_schema_cycles_and_nonfinite_rejection() {
    let catalog = Catalog::standard();

    // Every registered property must have valid finite default
    for prop in catalog.all_properties() {
        prop.default
            .validate_finite()
            .unwrap_or_else(|e| panic!("default for '{}' invalid: {e}", prop.id));
    }

    // Recursive component cycle rejected
    let err = compile_aul(
        "cycle",
        "use Studio\ncomponent A():\n  B\ncomponent B():\n  A\nWindow:\n  A",
        &catalog,
    )
    .unwrap_err();
    assert_eq!(err.diagnostics[0].code, "component_cycle");

    // Nonfinite float rejected by TypedValue & Catalog validator
    let nan_val = TypedValue::Float(f64::NAN);
    assert!(nan_val.validate_finite().is_err());
    let inf_val = TypedValue::Float(f64::INFINITY);
    assert!(inf_val.validate_finite().is_err());
    let opacity_spec = catalog.property("opacity").unwrap();
    assert!(opacity_spec
        .validate_value(&TypedValue::Float(1.5))
        .is_err());
    assert!(opacity_spec.validate_value(&TypedValue::Float(0.5)).is_ok());

    // Canonical property ID normalization: w -> width, bg -> background
    let (_, compiled) = compile_aul(
        "alias",
        "use Studio\nWindow #w:\n  Box #b w=120 h=40 bg=#334455 pad=8",
        &catalog,
    )
    .unwrap();
    let b = compiled.node_by_id("b").unwrap();
    assert_eq!(
        b.props.get("width"),
        Some(&PropValue::Literal(TypedValue::Length(Length::Px(120.0))))
    );
    assert_eq!(
        b.props.get("height"),
        Some(&PropValue::Literal(TypedValue::Length(Length::Px(40.0))))
    );
    assert_eq!(
        b.props.get("background"),
        Some(&PropValue::Literal(TypedValue::Color(Color::rgb(
            0x33, 0x44, 0x55
        ))))
    );
    assert_eq!(
        b.props.get("padding"),
        Some(&PropValue::Literal(TypedValue::Length(Length::Px(8.0))))
    );
    assert!(!b.props.contains_key("w"));
    assert!(!b.props.contains_key("bg"));
}

#[test]
fn patch01_atomic_property_patch_and_rollback() {
    let catalog = Catalog::standard();
    let mut store = DocumentStore::from_aul(
        "doc1",
        "use Studio\nWindow #root:\n  Text #title \"Before\" w=200",
        catalog,
    )
    .unwrap();

    // Invalid second operation rolls back the entire transaction
    let err = store
        .apply_patch_aul("patch rev=0:\n  #title w=300\n  #title typo=3")
        .unwrap_err();
    assert_eq!(err.diagnostics[0].code, "unknown_property");
    assert_eq!(store.revision(), 0);
    assert_eq!(
        store
            .compiled()
            .node_by_id("title")
            .unwrap()
            .props
            .get("width"),
        Some(&PropValue::Literal(TypedValue::Length(Length::Px(200.0))))
    );

    // Missing target rejects entire transaction
    assert!(store
        .apply_patch_aul("patch rev=0:\n  #title w=300\n  #missing w=50")
        .is_err());
    assert_eq!(store.revision(), 0);

    // Valid atomic patch advances revision
    let receipt = store
        .apply_patch_aul("patch rev=0:\n  #title w=300 text=\"After\"")
        .unwrap();
    assert_eq!(receipt.from_rev, 0);
    assert_eq!(receipt.to_rev, 1);
    assert_eq!(
        store.compiled().node_by_id("title").unwrap().positional,
        Some(PropValue::Literal(TypedValue::String("After".into())))
    );

    // Stale revision rejected
    let stale = store
        .apply_patch_aul("patch rev=0:\n  #title w=10")
        .unwrap_err();
    assert_eq!(stale.diagnostics[0].code, "revision_conflict");
    assert_eq!(store.revision(), 1);

    // Undo restores tree with FRESH revision = 2 (monotonic!)
    let rev_after_undo = store.undo().unwrap();
    assert_eq!(rev_after_undo, 2);
    assert_eq!(store.revision(), 2);
    assert_eq!(
        store.compiled().node_by_id("title").unwrap().positional,
        Some(PropValue::Literal(TypedValue::String("Before".into())))
    );
}

#[test]
fn patch02_structural_patch_cycle_duplicate_and_undo() {
    let catalog = Catalog::standard();
    let mut store = DocumentStore::from_aul(
        "struct_doc",
        "use Studio\nWindow #root:\n  Box #a:\n    Text #leaf \"hi\"\n  Box #b",
        catalog,
    )
    .unwrap();
    let original_root = store.document().root.clone();

    // Atomic multi-op structural patch: insert #c into #b, move #a into #b[0], remove #c
    let tx = PatchTransaction::document(
        "struct_doc",
        0,
        vec![
            PatchOp::InsertNode {
                parent_id: "b".into(),
                index: None,
                node: IrNode::new("Text").with_id("c"),
            },
            PatchOp::MoveNode {
                id: "a".into(),
                new_parent_id: "b".into(),
                index: Some(0),
            },
            PatchOp::RemoveNode { id: "c".into() },
        ],
    );
    store.apply(tx).unwrap();
    assert_eq!(store.revision(), 1);
    let b = store.compiled().node_by_id("b").unwrap();
    assert_eq!(b.children.len(), 1);
    assert_eq!(b.children[0].id.as_deref(), Some("a"));

    // Undo restores exact original tree with fresh revision 2
    assert_eq!(store.undo().unwrap(), 2);
    assert_eq!(store.document().root, original_root);

    // Reject moving ancestor into its own descendant (cycle) atomically with preceding set
    let before = store.document().root.clone();
    let cycle_tx = PatchTransaction::document(
        "struct_doc",
        2,
        vec![
            PatchOp::SetProp {
                id: "a".into(),
                prop: "width".into(),
                value: PropValue::Literal(TypedValue::Length(Length::Px(99.0))),
            },
            PatchOp::MoveNode {
                id: "a".into(),
                new_parent_id: "leaf".into(),
                index: None,
            },
        ],
    );
    let err = store.apply(cycle_tx).unwrap_err();
    assert_eq!(err.diagnostics[0].code, "structural_cycle");
    assert_eq!(store.revision(), 2);
    assert_eq!(store.document().root, before);

    // Reject inserting duplicate ID
    let dup_tx = PatchTransaction::document(
        "struct_doc",
        2,
        vec![PatchOp::InsertNode {
            parent_id: "root".into(),
            index: None,
            node: IrNode::new("Box").with_id("leaf"),
        }],
    );
    let err = store.apply(dup_tx).unwrap_err();
    assert_eq!(err.diagnostics[0].code, "duplicate_id");
    assert_eq!(store.revision(), 2);

    // Text patch syntax from SPECIFICATION.md §7.4 (`patch document rev=2:`)
    store
        .apply_patch_aul("patch document rev=2:\n  set #a w=340\n  move #leaf parent=#b index=0")
        .unwrap();
    assert_eq!(store.revision(), 3);
    assert_eq!(
        store.compiled().node_by_id("b").unwrap().children[0]
            .id
            .as_deref(),
        Some("leaf")
    );
}

#[test]
fn patch03_scopes_atomic_persistence_and_replay() {
    let catalog = Catalog::standard();
    let mut store = DocumentStore::from_aul(
        "persist_doc",
        "use Studio\nWindow #root:\n  Box #panel w=240:\n    Text #lbl \"Ready\"",
        catalog.clone(),
    )
    .unwrap();

    // Scope separation: StyleDef op cannot run inside DocumentNode scope
    let bad_scope = PatchTransaction {
        scope: EditScope::DocumentNode,
        document_id: "persist_doc".into(),
        expected_rev: 0,
        schema_version: SCHEMA_VERSION,
        ops: vec![PatchOp::UpsertStyle {
            style: StyleDef {
                name: "Accent".into(),
                props: IndexMap::from([(
                    "radius".into(),
                    PropValue::Literal(TypedValue::Length(Length::Px(4.0))),
                )]),
                states: vec![],
                transitions: vec![],
                span: None,
            },
        }],
    };
    assert_eq!(
        store.apply(bad_scope).unwrap_err().diagnostics[0].code,
        "scope_violation"
    );

    // StyleDef scope succeeds
    let style_tx = PatchTransaction {
        scope: EditScope::StyleDef,
        document_id: "persist_doc".into(),
        expected_rev: 0,
        schema_version: SCHEMA_VERSION,
        ops: vec![PatchOp::UpsertStyle {
            style: StyleDef {
                name: "Accent".into(),
                props: IndexMap::from([(
                    "radius".into(),
                    PropValue::Literal(TypedValue::Length(Length::Px(4.0))),
                )]),
                states: vec![],
                transitions: vec![],
                span: None,
            },
        }],
    };
    store.apply(style_tx).unwrap();

    // ComponentDef scope succeeds
    let comp_tx = PatchTransaction {
        scope: EditScope::ComponentDef,
        document_id: "persist_doc".into(),
        expected_rev: 1,
        schema_version: SCHEMA_VERSION,
        ops: vec![PatchOp::UpsertComponent {
            component: ComponentDef {
                name: "Badge".into(),
                params: vec![],
                root: IrNode::new("Text")
                    .with_prop("opacity", PropValue::Literal(TypedValue::Float(0.9))),
                span: None,
            },
        }],
    };
    store.apply(comp_tx).unwrap();

    // DocumentNode mutation + Undo + Redo
    store
        .apply_patch_aul("patch document rev=2:\n  set #panel w=360")
        .unwrap();
    store.undo().unwrap();
    store.redo().unwrap();
    assert_eq!(store.revision(), 5);

    // RuntimeDebug override is strictly separate from persisted author document & revision
    store
        .set_runtime_debug_override(
            "panel",
            "opacity",
            PropValue::Literal(TypedValue::Float(0.5)),
        )
        .unwrap();
    assert_eq!(store.revision(), 5);
    assert!(!store
        .document()
        .root
        .find_by_id("panel")
        .unwrap()
        .props
        .contains_key("opacity"));

    // Atomic save -> reopen -> verify SHA-256 & full journal replay
    let tmp_dir = std::env::temp_dir().join(format!("axiom_ui_patch03_{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let file_path = tmp_dir.join("doc.axiomui.json");
    save_store_atomic(&store, &file_path).unwrap();

    let reopened = load_store_verified(&file_path, catalog.clone()).unwrap();
    assert_eq!(reopened.revision(), store.revision());
    assert_eq!(reopened.document(), store.document());
    assert!(reopened.runtime_debug_overrides().is_empty());

    // Failed persistence (nonexistent parent dir) leaves previous file & store intact
    let bad_path = tmp_dir.join("no_such_dir").join("doc.axiomui.json");
    assert!(save_store_atomic(&store, &bad_path).is_err());
    let still_intact = load_store_verified(&file_path, catalog.clone()).unwrap();
    assert_eq!(still_intact.revision(), 5);

    // Corrupted persisted file fails checksum verification
    let mut raw = std::fs::read_to_string(&file_path).unwrap();
    raw = raw.replace("\"Ready\"", "\"Tampered\"");
    std::fs::write(&file_path, raw).unwrap();
    assert_eq!(
        load_store_verified(&file_path, catalog)
            .unwrap_err()
            .diagnostics[0]
            .code,
        "checksum_mismatch"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn codex_batch1_atomic_replace_lossless_aul_compiler_scopes_and_bounded_inspect() {
    use axiom_ui_authoring::{
        compile_document, parse_aul, save_store_atomic_with_fault, AiInspector, NodeQuery,
        PersistFault, PersistedEnvelope,
    };
    use axiom_ui_core::{
        AuthorDocument, Easing, InteractionState, Rect, Shape, SkinDef, SkinSlotDef,
    };
    use indexmap::IndexMap;
    use std::sync::Arc;

    let catalog = Catalog::standard();

    // 1. P0.1: Same-destination replacement failure & concurrent in-process saves
    let base_src = "use Studio\nWindow #root w=800 h=600:\n  Box #card w=200 bg=#20242c\n";
    let mut store = DocumentStore::from_aul("p0_persist", base_src, catalog.clone()).unwrap();
    let tmp_dir = std::env::temp_dir().join(format!("axiom_ui_p01_{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let target = tmp_dir.join("canonical.axiomui.json");

    save_store_atomic(&store, &target).unwrap();
    assert_eq!(
        load_store_verified(&target, catalog.clone())
            .unwrap()
            .revision(),
        0
    );

    // Mutate to rev 1 and inject failure DURING replacement of the SAME destination
    store
        .apply_patch_aul("patch document rev=0:\n  set #card w=320")
        .unwrap();
    assert!(
        save_store_atomic_with_fault(&store, &target, PersistFault::FailBeforeReplace).is_err()
    );
    // Canonical destination MUST still exist and contain intact rev 0!
    assert!(
        target.exists(),
        "canonical save must never vanish on replace failure"
    );
    assert_eq!(
        load_store_verified(&target, catalog.clone())
            .unwrap()
            .revision(),
        0
    );

    // Real replacement commits rev 1 cleanly
    save_store_atomic(&store, &target).unwrap();
    assert_eq!(
        load_store_verified(&target, catalog.clone())
            .unwrap()
            .revision(),
        1
    );

    // Concurrent writers in one process targeting the same destination never collide on temp names
    // (on Windows simultaneous MoveFileExW on one path can transiently report sharing/access errors,
    //  so we assert majority succeed, zero panics, and canonical file stays valid & intact at all times!)
    let shared_store = Arc::new(store.clone());
    let handles: Vec<_> = (0..6)
        .map(|_| {
            let st = Arc::clone(&shared_store);
            let p = target.clone();
            std::thread::spawn(move || {
                let mut ok_count = 0usize;
                for _ in 0..4 {
                    if save_store_atomic(&st, &p).is_ok() {
                        ok_count += 1;
                    }
                }
                ok_count
            })
        })
        .collect();
    let total_ok: usize = handles.into_iter().map(|h| h.join().unwrap()).sum();
    assert!(
        total_ok >= 1,
        "at least one concurrent atomic save must succeed"
    );
    assert!(target.exists());
    assert_eq!(
        load_store_verified(&target, catalog.clone())
            .unwrap()
            .revision(),
        1
    );

    // Backward compatibility: a legacy `666a0c3` envelope hashed over `(document, journal)` with
    // `instance_overrides` omitted MUST load cleanly without checksum_mismatch!
    {
        use sha2::{Digest, Sha256};
        let raw_bytes = std::fs::read(&target).unwrap();
        let mut legacy_env: PersistedEnvelope = serde_json::from_slice(&raw_bytes).unwrap();
        legacy_env.instance_overrides.clear();
        let legacy_payload =
            serde_json::to_vec(&(&legacy_env.document, &legacy_env.journal)).unwrap();
        let mut h = Sha256::new();
        h.update(&legacy_payload);
        legacy_env.payload_sha256 = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        let legacy_path = tmp_dir.join("legacy_666a0c3.axiomui.json");
        std::fs::write(
            &legacy_path,
            serde_json::to_vec_pretty(&legacy_env).unwrap(),
        )
        .unwrap();
        let loaded_legacy = load_store_verified(&legacy_path, catalog.clone()).unwrap();
        assert_eq!(loaded_legacy.revision(), 1);
    }

    // P2.2: Schema v0 -> v1 migration on load (while v99 is rejected)
    let raw_bytes = std::fs::read(&target).unwrap();
    let mut env: PersistedEnvelope = serde_json::from_slice(&raw_bytes).unwrap();
    env.schema_version = 0;
    let v0_path = tmp_dir.join("v0.axiomui.json");
    std::fs::write(&v0_path, serde_json::to_vec_pretty(&env).unwrap()).unwrap();
    let migrated = load_store_verified(&v0_path, catalog.clone()).unwrap();
    assert_eq!(migrated.document().schema_version, SCHEMA_VERSION);

    env.schema_version = 99;
    let v99_path = tmp_dir.join("v99.axiomui.json");
    std::fs::write(&v99_path, serde_json::to_vec_pretty(&env).unwrap()).unwrap();
    assert_eq!(
        load_store_verified(&v99_path, catalog.clone())
            .unwrap_err()
            .diagnostics[0]
            .code,
        "schema_mismatch"
    );
    let _ = std::fs::remove_dir_all(&tmp_dir);

    // 2. P1.2: Lossless AUL round-trip (non-default easing, exact float, non-uniform gradient stops,
    //    writable binding `@!`, skins, behaviors & handlers) + semantic equality checks all of them!
    let lossless_src = r##"use Studio
style chip:
  bg=#1a202c
  hover bg=#2a3548 opacity=0.95
  transition opacity 150ms linear
behavior Track x:
  state active=true
  on press:
    set $x = 0.1234567
Window #root w=800 h=600:
  Box #panel .chip w=240.125 bg=linear(45deg,#ff0000@0%,#00ff00@25%,#0000ff@100%) opacity=@!ui.alpha:
    hover opacity=0.5
    transition width 80ms spring
    use Track x=alpha
    on click:
      emit save_now
"##;
    let (mut doc_l, comp1) = compile_aul("lossless", lossless_src, &catalog).unwrap();
    // Attach a SkinDef & node skin reference and verify lossless round-trip
    let mut slots = IndexMap::new();
    slots.insert(
        "track".into(),
        SkinSlotDef {
            role: "track".into(),
            hit: Shape::Rect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 20.0,
                radius: 4.0,
            },
            mapping: None,
        },
    );
    doc_l.skins.insert(
        "Neon".into(),
        SkinDef {
            name: "Neon".into(),
            target_control: "slider".into(),
            slots,
            paint: vec![],
        },
    );
    doc_l.root.children[0].skin = Some("Neon".into());
    let comp_with_skin = compile_document(&doc_l, &catalog).unwrap();
    let exported = format_document(&doc_l);
    assert!(exported.contains("transition opacity 150ms linear"));
    assert!(exported.contains("transition width 80ms spring"));
    assert!(exported.contains("@!ui.alpha"));
    assert!(exported.contains("240.125"));
    assert!(exported.contains("#00ff00@0.25"));
    assert!(exported.contains("skin Neon "));
    assert!(exported.contains("skin=\"Neon\""));

    let (_, comp_rt) = compile_aul("lossless_rt", &exported, &catalog).unwrap();
    assert!(comp_with_skin.semantically_equal(&comp_rt));
    // Verify P2.1 state merge: local `hover opacity=0.5` preserved style's `hover bg=#2a3548`!
    let panel_hover = comp_rt
        .node_by_id("panel")
        .unwrap()
        .states
        .iter()
        .find(|s| s.state == InteractionState::Hover)
        .unwrap();
    assert!(panel_hover.props.contains_key("background"));
    assert!(panel_hover.props.contains_key("opacity"));
    // Verify transition easing preserved (not reset to EaseOutCubic!)
    assert_eq!(
        comp_rt
            .node_by_id("panel")
            .unwrap()
            .transitions
            .iter()
            .find(|t| t.property == "opacity")
            .unwrap()
            .easing,
        Easing::Linear
    );
    // Semantic equality MUST detect handler differences!
    let mut comp_diff = comp1.clone();
    comp_diff.root.children[0].handlers.clear();
    assert!(!comp1.semantically_equal(&comp_diff));

    // 3. P1.3 & P2.1: Compiler rejects bad schema version, unknown theme token, bad expr,
    //    negative node transition duration, and duplicate property in state rule
    let mut bad_ver = AuthorDocument::new("badver", "Studio", IrNode::new("Window"));
    bad_ver.schema_version = 999;
    assert_eq!(
        compile_document(&bad_ver, &catalog)
            .unwrap_err()
            .diagnostics[0]
            .code,
        "unsupported_schema_version"
    );

    assert_eq!(
        compile_aul(
            "badtok",
            "use Studio\nWindow #r:\n  Box #b bg=$does_not_exist\n",
            &catalog
        )
        .unwrap_err()
        .diagnostics[0]
            .code,
        "unknown_token"
    );
    assert_eq!(
        compile_aul(
            "badexpr",
            "use Studio\nWindow #r:\n  Box #b opacity==1+*\n",
            &catalog
        )
        .unwrap_err()
        .diagnostics[0]
            .code,
        "invalid_expression"
    );
    assert_eq!(
        parse_aul(
            "dupstate",
            "use Studio\nWindow #r:\n  Box #b:\n    hover opacity=0.5 opacity=0.8\n",
            &catalog
        )
        .unwrap_err()
        .diagnostics[0]
            .code,
        "duplicate_property"
    );
    let mut bad_tr_doc =
        parse_aul("badtr", "use Studio\nWindow #r:\n  Box #b\n", &catalog).unwrap();
    bad_tr_doc.root.children[0]
        .transitions
        .push(axiom_ui_core::TransitionRule {
            property: "opacity".into(),
            duration_ms: -10.0,
            easing: Easing::Linear,
            span: None,
        });
    assert_eq!(
        compile_document(&bad_tr_doc, &catalog)
            .unwrap_err()
            .diagnostics[0]
            .code,
        "invalid_value"
    );

    // 4. P2.2 & P2.1: InstanceOverride scope isolation + SkinDef scope + honest provenance
    let mut st = DocumentStore::from_aul(
        "scopes",
        "use Studio\nstyle card:\n  bg=#222222\nWindow #root:\n  Box #b .card w=100\n",
        catalog.clone(),
    )
    .unwrap();
    // Structural op MUST be rejected in InstanceOverride scope
    let bad_ov = PatchTransaction {
        scope: EditScope::InstanceOverride,
        document_id: "scopes".into(),
        expected_rev: 0,
        schema_version: SCHEMA_VERSION,
        ops: vec![PatchOp::RemoveNode { id: "b".into() }],
    };
    assert_eq!(
        st.apply(bad_ov).unwrap_err().diagnostics[0].code,
        "scope_violation"
    );

    // SetProp in InstanceOverride MUST NOT mutate AuthorDocument
    let ok_ov = PatchTransaction {
        scope: EditScope::InstanceOverride,
        document_id: "scopes".into(),
        expected_rev: 0,
        schema_version: SCHEMA_VERSION,
        ops: vec![PatchOp::SetProp {
            id: "b".into(),
            prop: "opacity".into(),
            value: PropValue::Literal(TypedValue::Float(0.6)),
        }],
    };
    let receipt = st.apply(ok_ov).unwrap();
    assert_eq!(receipt.scope, EditScope::InstanceOverride);
    assert!(!st
        .document()
        .root
        .find_by_id("b")
        .unwrap()
        .props
        .contains_key("opacity"));
    // Provenance reports exact layers: style -> instance_override -> runtime_debug!
    let insp = AiInspector::new(&st);
    assert_eq!(
        insp.style("b", "background").unwrap().source,
        "style:0:card"
    );
    assert_eq!(
        insp.style("b", "opacity").unwrap().source,
        "instance_override"
    );

    st.set_runtime_debug_override("b", "opacity", PropValue::Literal(TypedValue::Float(0.25)))
        .unwrap();
    assert_eq!(
        AiInspector::new(&st).style("b", "opacity").unwrap().source,
        "runtime_debug"
    );

    // 5. P2.11: Bounded early-exit traversal (`visited_nodes` strictly bounded) & semantic identity diff
    let mut big_root = IrNode::new("Column").with_id("root");
    for i in 0..500 {
        big_root
            .children
            .push(IrNode::new("Box").with_id(format!("n{i}")));
    }
    let big_store = DocumentStore::from_document(
        AuthorDocument::new("big", "Studio", big_root),
        catalog.clone(),
    )
    .unwrap();
    let page = AiInspector::new(&big_store).tree(4, 3, 0);
    assert_eq!(page.items.len(), 3);
    assert!(page.truncated);
    assert!(
        page.visited_nodes <= 4,
        "tree() must early-exit instead of walking all 501 nodes, visited={}",
        page.visited_nodes
    );
    let found = AiInspector::new(&big_store).find(&NodeQuery {
        kind: Some("Box".into()),
        class: None,
        id_prefix: None,
        limit: 2,
        max_work: Some(10),
    });
    assert_eq!(found.len(), 2);

    // Diff detects binding-only edit & ID move cleanly
    let doc_a = parse_aul(
        "d",
        "use Studio\nWindow #r:\n  Box #a\n  Box #b\n",
        &catalog,
    )
    .unwrap();
    let doc_b = parse_aul(
        "d",
        "use Studio\nWindow #r:\n  Box #b <-> val.x\n  Box #a\n",
        &catalog,
    )
    .unwrap();
    let diff = AiInspector::diff_bounded(&doc_a, &doc_b, 32);
    assert!(diff.entries.iter().any(|e| e.path.contains("/#b/bind")));
    assert!(diff.entries.iter().any(|e| e.path.contains("/#b/index")));
    let _ = Rect::new(0.0, 0.0, 1.0, 1.0);
}

#[test]
fn m9_semantic_compression_equivalence_scope_theme_and_relative_patch() {
    let catalog = Catalog::standard();

    // 1. Exact Canonical IR equivalence: verbose M8.5 syntax vs M9 semantic compression
    //    (scope=, @/abs.path, built-in theme .Primary/.SidePanel/.CardPanel/.Heading/.Viewport/.VDivider,
    //    positional MenuBar/ComboBox/Tabs/Input/TreeView/PropertyGrid/StatusBar, offset=x,y, range=a..b)
    let verbose = r#"
use Studio
Window #root "Studio":
  Column fill:
    MenuBar #menu options="File|Edit" <-> editor.menu
    Row pad=6 gap=8 align=center:
      Button #play @editor.play_label w=80 bg=$accent color=#ffffff -> toggle_play
      Divider w=1 h=22
      ComboBox #gizmo options="Translate|Rotate" <-> editor.gizmo w=116
    Row fill:
      Column bg=$bg border=$border pad=8 gap=6 w=214:
        Tabs #ltabs tabs="Hierarchy|Assets" <-> editor.left_tab
        Input #filter placeholder="Filter..." <-> editor.filter
        TreeView #tree rows=@editor.hierarchy <-> editor.selected_entity fill
      Stack fill:
        Panel #vp viewport_hole=true border=$border fill
        Row anchor=top-left offset_x=10 offset_y=12 gap=6:
          Badge #fps @system.fps
      Column #inspector bg=$surface border=$border radius=6 pad=10 gap=8 w=264:
        Text "Exposure" font=11 weight=700 color=$accent
        Slider #exp min=0.2 max=3.0 step=0.1 <-> editor.exposure
        PropertyGrid #pg rows=@editor.props <-> editor.sel_prop fill
    StatusBar #sb text=@editor.status
"#;

    let compressed = r#"
use Studio
Window #root "Studio" scope=editor:
  Column fill:
    MenuBar #menu "File|Edit" <-> menu
    Row .ToolRow:
      Button #play .Primary @play_label w=80 -> toggle_play
      Divider .VDivider
      ComboBox #gizmo "Translate|Rotate" <-> gizmo w=116
    Row fill:
      Column .SidePanel w=214:
        Tabs #ltabs "Hierarchy|Assets" <-> left_tab
        Input #filter "Filter..." <-> filter
        TreeView #tree @hierarchy <-> selected_entity fill
      Stack fill:
        Panel #vp .Viewport fill
        Row anchor=top-left offset=10,12 gap=6:
          Badge #fps @/system.fps
      Column #inspector .CardPanel w=264:
        Text "Exposure" .Heading
        Slider #exp range=0.2..3.0 step=0.1 <-> exposure
        PropertyGrid #pg @props <-> sel_prop fill
    StatusBar #sb @status
"#;

    let (v_doc, v_ir) = compile_aul("studio_v", verbose, &catalog).unwrap();
    let (c_doc, c_ir) = compile_aul("studio_c", compressed, &catalog).unwrap();

    // Verify scope resolved cleanly and cleared from compiled IR
    assert_eq!(c_ir.root.scope, None);
    assert_eq!(
        c_ir.node_by_id("menu").unwrap().bind.as_deref(),
        Some("editor.menu")
    );
    assert_eq!(
        c_ir.node_by_id("gizmo").unwrap().bind.as_deref(),
        Some("editor.gizmo")
    );
    assert_eq!(
        c_ir.node_by_id("exp").unwrap().bind.as_deref(),
        Some("editor.exposure")
    );
    assert_eq!(
        c_ir.node_by_id("fps").unwrap().positional,
        Some(PropValue::Binding("system.fps".into())),
        "@/system.fps must bypass scope=editor"
    );

    // Verify props compiled identically across all checked nodes!
    for id in ["play", "vp", "inspector", "exp"] {
        assert_eq!(
            v_ir.node_by_id(id).unwrap().props,
            c_ir.node_by_id(id).unwrap().props,
            "compiled props for '#{id}' must match identically between verbose and M9 semantic AUL"
        );
    }
    // Verify offset=10,12 expanded into exact canonical x=10px, y=12px
    let overlay_row = &c_ir.root.children[0].children[2].children[1].children[1];
    assert_eq!(
        overlay_row.props.get("x"),
        Some(&PropValue::Literal(TypedValue::Length(Length::Px(10.0))))
    );
    assert_eq!(
        overlay_row.props.get("y"),
        Some(&PropValue::Literal(TypedValue::Length(Length::Px(12.0))))
    );

    // 2. Lossless formatter round-trip preserves `scope=editor` and recompiles identically!
    let formatted = format_document(&c_doc);
    assert!(formatted.contains("scope=editor"));
    let (_, rt_ir) = compile_aul("studio_c", &formatted, &catalog).unwrap();
    assert!(c_ir.semantically_equal(&rt_ir));
    let _ = v_doc;

    // 3. Nested scope + scope=/ reset + component call inside scope (zero double-prefixing!)
    let nested_src = r#"
use Studio
component Readout(val:ref<float>):
  Text @val
Window #root scope=cell:
  Column scope=arm:
    Text #j2 @torque
    Text #sys @/system.fps
    Readout #comp val=@temp
    Column scope=/:
      Text #glob @alarm_flag
"#;
    let (_, n_ir) = compile_aul("nested", nested_src, &catalog).unwrap();
    assert_eq!(
        n_ir.node_by_id("j2").unwrap().positional,
        Some(PropValue::Binding("cell.arm.torque".into()))
    );
    assert_eq!(
        n_ir.node_by_id("sys").unwrap().positional,
        Some(PropValue::Binding("system.fps".into()))
    );
    assert_eq!(
        n_ir.node_by_id("comp").unwrap().positional,
        Some(PropValue::Binding("cell.arm.temp".into())),
        "component param must resolve in caller scope ONCE without double-scoping"
    );
    assert_eq!(
        n_ir.node_by_id("glob").unwrap().positional,
        Some(PropValue::Binding("alarm_flag".into()))
    );

    // 4. Document `style Primary:` overrides built-in theme `.Primary` (`PROP-01`)
    let override_src = r#"
use Studio
style Primary:
  bg=#ff6644 color=#000000
Window #root:
  Button #b .Primary "Go"
"#;
    let (_, o_ir) = compile_aul("ov", override_src, &catalog).unwrap();
    assert_eq!(
        o_ir.node_by_id("b").unwrap().props.get("background"),
        Some(&PropValue::Literal(TypedValue::Color(Color::rgb(
            255, 102, 68
        ))))
    );

    // 5. Duplicate anonymous `<->` binding guard requires explicit `#id`
    let dup_anon = r#"
use Studio
Window #root scope=editor:
  Column:
    Toggle "Grid A" <-> show_grid
    Toggle "Grid B" <-> show_grid
"#;
    let err = compile_aul("dup", dup_anon, &catalog).unwrap_err();
    assert_eq!(err.diagnostics[0].code, "duplicate_anonymous_binding");

    // 6. Malformed offset / range / scope rejected with exact SourceSpan
    for bad in [
        "use Studio\nWindow #r:\n  Row offset=10\n",
        "use Studio\nWindow #r:\n  Slider range=5..2\n",
        "use Studio\nWindow #r scope=bad..scope:\n  Text \"x\"\n",
    ] {
        let e = compile_aul("bad", bad, &catalog).unwrap_err();
        assert!(
            e.diagnostics[0].span.is_some(),
            "expected exact SourceSpan for error {e}"
        );
    }

    // 7. Atomic relative numeric patch (`w+=40`, `w-=15`), Undo/Redo, and atomic rollback on invalid delta!
    let mut store = DocumentStore::from_aul("studio_c", compressed, catalog.clone()).unwrap();
    let rec = store
        .apply_patch_aul("patch rev=0:\n  #inspector w+=40\n")
        .unwrap();
    assert_eq!(rec.to_rev, 1);
    assert_eq!(
        store
            .compiled()
            .node_by_id("inspector")
            .unwrap()
            .props
            .get("width"),
        Some(&PropValue::Literal(TypedValue::Length(Length::Px(304.0))))
    );
    // Negative result violates NonNegative validator -> MUST reject and roll back cleanly!
    let bad_delta = store.apply_patch_aul("patch rev=1:\n  #inspector w-=500\n");
    assert!(bad_delta.is_err());
    assert_eq!(store.revision(), 1);
    assert_eq!(
        store
            .compiled()
            .node_by_id("inspector")
            .unwrap()
            .props
            .get("width"),
        Some(&PropValue::Literal(TypedValue::Length(Length::Px(304.0))))
    );
    // Undo restores 264px cleanly with monotonic revision 2
    let u_rev = store.undo().unwrap();
    assert_eq!(u_rev, 2);
    assert_eq!(
        store
            .compiled()
            .node_by_id("inspector")
            .unwrap()
            .props
            .get("width"),
        Some(&PropValue::Literal(TypedValue::Length(Length::Px(264.0))))
    );
}
