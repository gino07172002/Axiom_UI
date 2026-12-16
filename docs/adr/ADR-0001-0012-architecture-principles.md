# ADR-0001 through ADR-0012: Core Architectural Principles

**Status:** Adopted (from `docs/research/axiom-ui/SPECIFICATION.md` §3)  
**Date:** 2026-12-16

These twelve foundational decisions govern every crate in `Axiom_UI` and must not be silently weakened. Any revision requires a superseding ADR with experimental evidence and regression tests.

| ADR | Decision | Enforcement Mechanism |
|---|---|---|
| **ADR-0001** | Independent shared UI Core | `scripts/check-deps.ps1` (`ARCH-01`) blocks game runtime, genre, Editor, and `egui` deps |
| **ADR-0002** | Retained Mode + Stable Identity | `InstanceId = (document, component_scope, key_path, author_node_id)` in `axiom-ui-core` |
| **ADR-0003** | Authoring / Runtime separation + single canonical Typed IR | `AuthorDocument` (`axiom-ui-authoring`) vs `CompiledTemplate` / `RuntimeTree` (`axiom-ui-core`) |
| **ADR-0004** | AUL indentation syntax + Schema-driven semantic controls | Two-space AUL parser backed by `Catalog` property/widget schemas; canonical IR stores canonical property IDs |
| **ADR-0005** | Component / Behavior / Skin composition | `Control` semantics decoupled from `Skin` visuals & hit/mapping geometry; registry-driven extensions (`GRAM-03`) |
| **ADR-0006** | Layout / Paint / Hit / Composite separation | Independent `layout_rect`, `paint_bounds`, `clip_shape`, `hit_shape`; glow/shadow never expands hit area |
| **ADR-0007** | Backend-neutral Display List / Render Plan | Tree-structured `DisplayList` validated before lowering; Renderer has zero widget/AUL knowledge (`REND-01`) |
| **ADR-0008** | Authoring Patch, Revision, Undo, Inspect | Atomic CAS transactions, monotonic revisions on Undo/Redo, read-only bounded AI inspection APIs |
| **ADR-0009** | Typed command & binding boundary | No arbitrary eval or hidden host mutation; `<->` restricted to authorized writable refs; typed Command Bus |
| **ADR-0010** | Multi-dimensional acceptance (Token, Visual, Behavior, Perf) | `CONFORMANCE.csv` tracks all dimensions; shortening syntax never sacrifices semantics or visual fidelity |
| **ADR-0011** | Incremental `egui` migration & `ui.document` compatibility | `axiom-ui-axiom-adapter` lowers `ui.document` v1/v2 while `egui` remains intact until M7 sign-off |
| **ADR-0012** | Mature replaceable native primitives | Reuses `wgpu 24`, `naga 24`, `winit 0.30`, `ab_glyph`, `ttf-parser`, `arboard`, `accesskit` |
