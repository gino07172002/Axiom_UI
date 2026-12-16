//! Scope-separated atomic persistence & deterministic journal replay (`PATCH-03`, `P0.1`, `P2.2`).
//!
//! Uses exclusively created unique sibling temp files (`create_new(true)`), `sync_all`, and
//! OS-atomic replacement (`MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` on
//! Windows, `rename(2)` on Unix) so the canonical path is NEVER missing during replacement and
//! concurrent saves in one process never share temp filenames.

use crate::patch::{DocumentStore, JournalEvent};
use axiom_ui_core::{AuthorDocument, Catalog, PropValue, UiError, SCHEMA_VERSION};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_NONCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedEnvelope {
    pub schema_version: u32,
    pub document_id: String,
    pub revision: u64,
    pub payload_sha256: String,
    pub initial_document: AuthorDocument,
    pub document: AuthorDocument,
    pub journal: Vec<JournalEvent>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub instance_overrides: IndexMap<String, IndexMap<String, PropValue>>,
}

fn compute_payload_sha256(
    doc: &AuthorDocument,
    journal: &[JournalEvent],
    instance_overrides: &IndexMap<String, IndexMap<String, PropValue>>,
) -> Result<String, UiError> {
    let bytes = serde_json::to_vec(&(doc, journal, instance_overrides))
        .map_err(|e| UiError::code("serialize_error", format!("failed to serialize: {e}")))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Backward-compatible legacy `666a0c3` payload checksum over `(document, journal)` when
/// `instance_overrides` was absent from persisted envelopes.
fn compute_legacy_payload_sha256(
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

/// Fault-injection hook used by persistence crash/failure tests to fail strictly BEFORE
/// or AT replacement of an existing canonical destination without deleting the existing file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersistFault {
    None,
    FailBeforeReplace,
}

/// Atomically persist the document + instance overrides + replay journal to disk (`PATCH-03`, `P0.1`).
///
/// Guarantees:
/// - Concurrent writers in the same process create unique sibling temp files via `create_new(true)`.
/// - Temp file bytes are flushed with `sync_all()` before replacement.
/// - Replacement never unlinks or moves the canonical path away first; readers always observe
///   either the complete old file or the complete new file.
pub fn save_store_atomic(store: &DocumentStore, path: &Path) -> Result<(), UiError> {
    save_store_atomic_with_fault(store, path, PersistFault::None)
}

/// Same as `save_store_atomic` with an explicit fault-injection point for same-destination tests.
pub fn save_store_atomic_with_fault(
    store: &DocumentStore,
    path: &Path,
    fault: PersistFault,
) -> Result<(), UiError> {
    let parent = path
        .parent()
        .ok_or_else(|| UiError::code("io_error", "persistence path has no parent directory"))?;
    if !parent.exists() {
        return Err(UiError::code(
            "io_error",
            format!("parent directory '{}' does not exist", parent.display()),
        ));
    }

    let overrides = store.instance_overrides();
    let sha = compute_payload_sha256(store.document(), store.journal(), overrides)?;
    let envelope = PersistedEnvelope {
        schema_version: store.document().schema_version,
        document_id: store.document().document_id.clone(),
        revision: store.revision(),
        payload_sha256: sha,
        initial_document: store.initial_document().clone(),
        document: store.document().clone(),
        journal: store.journal().to_vec(),
        instance_overrides: overrides.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&envelope)
        .map_err(|e| UiError::code("serialize_error", format!("serialize error: {e}")))?;

    let (tmp_path, mut tmp_file) = create_unique_sibling_temp(parent, path)?;
    if let Err(e) = tmp_file.write_all(&bytes).and_then(|_| tmp_file.sync_all()) {
        drop(tmp_file);
        let _ = fs::remove_file(&tmp_path);
        return Err(UiError::code(
            "io_error",
            format!("failed to write temp file: {e}"),
        ));
    }
    drop(tmp_file);

    if fault == PersistFault::FailBeforeReplace {
        let _ = fs::remove_file(&tmp_path);
        return Err(UiError::code(
            "io_error",
            "injected replacement failure before atomic commit",
        ));
    }

    if let Err(e) = atomic_replace_file(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(UiError::code(
            "io_error",
            format!("failed atomic replace '{}': {e}", path.display()),
        ));
    }

    Ok(())
}

fn create_unique_sibling_temp(
    parent: &Path,
    target: &Path,
) -> Result<(PathBuf, fs::File), UiError> {
    let base = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("axiom_ui");
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = TEMP_NONCE.fetch_add(1, Ordering::Relaxed);
        let tmp_path = parent.join(format!(".{base}.tmp.{pid}.{seq}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
        {
            Ok(f) => return Ok((tmp_path, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(UiError::code(
                    "io_error",
                    format!("failed to create unique temp file: {e}"),
                ))
            }
        }
    }
    Err(UiError::code(
        "io_error",
        "exhausted attempts to create unique sibling temp file",
    ))
}

#[cfg(windows)]
fn atomic_replace_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(
            lpExistingFileName: *const u16,
            lpNewFileName: *const u16,
            dwFlags: u32,
        ) -> i32;
    }

    let src_w: Vec<u16> = src
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let dst_w: Vec<u16> = dst
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: both pointers are valid NUL-terminated UTF-16 buffers alive for the duration of the call.
    let ok = unsafe {
        MoveFileExW(
            src_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
fn atomic_replace_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::rename(src, dst)
}

/// Explicitly migrate legacy persisted envelopes (`schema_version == 0` -> `SCHEMA_VERSION = 1`).
/// Unsupported future schema versions (`> SCHEMA_VERSION`) are explicitly rejected (`P2.2`).
fn migrate_envelope(mut env: PersistedEnvelope) -> Result<PersistedEnvelope, UiError> {
    if env.schema_version == 0 {
        env.schema_version = SCHEMA_VERSION;
        env.initial_document.schema_version = SCHEMA_VERSION;
        env.document.schema_version = SCHEMA_VERSION;
        for evt in &mut env.journal {
            if let JournalEvent::Patch(tx) = evt {
                tx.schema_version = SCHEMA_VERSION;
            }
        }
        return Ok(env);
    }
    if env.schema_version != SCHEMA_VERSION {
        return Err(UiError::code(
            "schema_mismatch",
            format!(
                "unsupported persisted schema_version {} (expected {SCHEMA_VERSION})",
                env.schema_version
            ),
        ));
    }
    Ok(env)
}

/// Load a persisted document, verify checksum & schema version (migrating supported legacy v0),
/// and replay the journal to prove determinism (`PATCH-03`, `P0.1`, `P2.2`).
pub fn load_store_verified(path: &Path, catalog: Catalog) -> Result<DocumentStore, UiError> {
    let bytes = fs::read(path).map_err(|e| {
        UiError::code(
            "io_error",
            format!("failed to read '{}': {e}", path.display()),
        )
    })?;
    let raw_env: PersistedEnvelope = serde_json::from_slice(&bytes)
        .map_err(|e| UiError::code("corrupt_file", format!("invalid persisted JSON: {e}")))?;

    // Integrity check runs against the exact stored payload before migration.
    // Supports both current `(document, journal, instance_overrides)` AND legacy `666a0c3`
    // `(document, journal)` envelopes when `instance_overrides` is empty.
    let actual_sha = compute_payload_sha256(
        &raw_env.document,
        &raw_env.journal,
        &raw_env.instance_overrides,
    )?;
    let matches_legacy = raw_env.instance_overrides.is_empty()
        && compute_legacy_payload_sha256(&raw_env.document, &raw_env.journal)?
            == raw_env.payload_sha256;
    if actual_sha != raw_env.payload_sha256 && !matches_legacy {
        return Err(UiError::code(
            "checksum_mismatch",
            "persisted document failed SHA-256 integrity check",
        ));
    }

    let env = migrate_envelope(raw_env)?;

    let replayed = DocumentStore::replay_from_journal(env.initial_document, &env.journal, catalog)?;
    if replayed.document() != &env.document
        || replayed.revision() != env.revision
        || replayed.instance_overrides() != &env.instance_overrides
    {
        return Err(UiError::code(
            "replay_mismatch",
            "replayed journal state diverged from persisted document snapshot",
        ));
    }
    Ok(replayed)
}
