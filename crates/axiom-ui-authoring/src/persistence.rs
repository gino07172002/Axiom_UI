//! Scope-separated atomic persistence & deterministic journal replay (`PATCH-03`).

use crate::patch::{DocumentStore, JournalEvent};
use axiom_ui_core::{AuthorDocument, Catalog, UiError, SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedEnvelope {
    pub schema_version: u32,
    pub document_id: String,
    pub revision: u64,
    pub payload_sha256: String,
    pub initial_document: AuthorDocument,
    pub document: AuthorDocument,
    pub journal: Vec<JournalEvent>,
}

fn compute_payload_sha256(
    doc: &AuthorDocument,
    journal: &[JournalEvent],
) -> Result<String, UiError> {
    let bytes = serde_json::to_vec(&(doc, journal))
        .map_err(|e| UiError::code("serialize_error", format!("failed to serialize: {e}")))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Atomically persist the document + replay journal to disk (`PATCH-03`).
///
/// Writes to a sibling temporary file, fsyncs, and replaces the target path.
/// If any I/O error occurs, the previous on-disk file and in-memory revision remain intact.
pub fn save_store_atomic(store: &DocumentStore, path: &Path) -> Result<(), UiError> {
    let parent = path
        .parent()
        .ok_or_else(|| UiError::code("io_error", "persistence path has no parent directory"))?;
    if !parent.exists() {
        return Err(UiError::code(
            "io_error",
            format!("parent directory '{}' does not exist", parent.display()),
        ));
    }
    let sha = compute_payload_sha256(store.document(), store.journal())?;
    let envelope = PersistedEnvelope {
        schema_version: store.document().schema_version,
        document_id: store.document().document_id.clone(),
        revision: store.revision(),
        payload_sha256: sha,
        initial_document: store.initial_document().clone(),
        document: store.document().clone(),
        journal: store.journal().to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&envelope)
        .map_err(|e| UiError::code("serialize_error", format!("serialize error: {e}")))?;

    let tmp_name = format!(
        ".{}.tmp.{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("axiom_ui"),
        std::process::id()
    );
    let tmp_path = parent.join(tmp_name);

    {
        let mut f = File::create(&tmp_path)
            .map_err(|e| UiError::code("io_error", format!("failed to create temp file: {e}")))?;
        f.write_all(&bytes)
            .and_then(|_| f.sync_all())
            .map_err(|e| {
                let _ = fs::remove_file(&tmp_path);
                UiError::code("io_error", format!("failed to write temp file: {e}"))
            })?;
    }

    // Windows rename over existing file requires removing target or using temp swap;
    // keep backup so a failed replace never loses previous revision.
    if path.exists() {
        let bak_path = parent.join(format!(
            ".{}.bak.{}",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("axiom_ui"),
            std::process::id()
        ));
        let _ = fs::remove_file(&bak_path);
        fs::rename(path, &bak_path).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            UiError::code("io_error", format!("failed to stage backup: {e}"))
        })?;
        if let Err(e) = fs::rename(&tmp_path, path) {
            let _ = fs::rename(&bak_path, path);
            let _ = fs::remove_file(&tmp_path);
            return Err(UiError::code(
                "io_error",
                format!("failed atomic replace: {e}"),
            ));
        }
        let _ = fs::remove_file(&bak_path);
    } else {
        fs::rename(&tmp_path, path).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            UiError::code("io_error", format!("failed to commit file: {e}"))
        })?;
    }

    Ok(())
}

/// Load a persisted document, verify checksum & schema version, and replay the journal to prove determinism.
pub fn load_store_verified(path: &Path, catalog: Catalog) -> Result<DocumentStore, UiError> {
    let bytes = fs::read(path).map_err(|e| {
        UiError::code(
            "io_error",
            format!("failed to read '{}': {e}", path.display()),
        )
    })?;
    let env: PersistedEnvelope = serde_json::from_slice(&bytes)
        .map_err(|e| UiError::code("corrupt_file", format!("invalid persisted JSON: {e}")))?;

    if env.schema_version != SCHEMA_VERSION {
        return Err(UiError::code(
            "schema_mismatch",
            format!(
                "unsupported persisted schema_version {} (expected {SCHEMA_VERSION})",
                env.schema_version
            ),
        ));
    }
    let actual_sha = compute_payload_sha256(&env.document, &env.journal)?;
    if actual_sha != env.payload_sha256 {
        return Err(UiError::code(
            "checksum_mismatch",
            "persisted document failed SHA-256 integrity check",
        ));
    }

    let replayed = DocumentStore::replay_from_journal(env.initial_document, &env.journal, catalog)?;
    if replayed.document() != &env.document || replayed.revision() != env.revision {
        return Err(UiError::code(
            "replay_mismatch",
            "replayed journal state diverged from persisted document snapshot",
        ));
    }
    Ok(replayed)
}
