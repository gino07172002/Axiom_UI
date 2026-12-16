//! `axiom-ui-authoring`: AUL Parser, Compiler, Deterministic Formatter,
//! Atomic Patch Store, Scope-Separated Persistence, and AI Inspection API.

pub mod compiler;
pub mod formatter;
pub mod inspect;
pub mod parser;
pub mod patch;
pub mod persistence;

pub use axiom_ui_core::SCHEMA_VERSION;
pub use compiler::{compile_aul, compile_document};
pub use formatter::{format_compiled, format_document};
pub use inspect::{
    AiInspector, BoundedTreePage, DiffEntry, NodeInspection, NodeQuery, TreeSummaryNode, WhyAspect,
    WhyExplanation,
};
pub use parser::parse_aul;
pub use patch::{
    parse_patch_aul, DocumentStore, EditScope, JournalEvent, PatchOp, PatchReceipt,
    PatchTransaction,
};
pub use persistence::{load_store_verified, save_store_atomic, PersistedEnvelope};
