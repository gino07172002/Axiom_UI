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
