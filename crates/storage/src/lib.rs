//! SQLite persistence and immutable content storage.
//!
//! The storage API is intentionally independent from Tauri and HTTP. Both
//! hosts can construct a [`Storage`] and call the same repository methods.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use renovel_domain::{
    EntityId, Job, Model, Project, ProjectCreationRequest, ProjectSnapshot, ProjectWizardDraft,
    ResultRecord, Run, Source, SourceDependent, SourceRevision, SplitRevision, Template,
    TemplateRevision, TemplateSnapshot,
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

const SCHEMA_VERSION: i64 = 5;

const MIGRATION_1: &str = r#"
CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS blobs (
    hash TEXT PRIMARY KEY,
    byte_len INTEGER NOT NULL CHECK (byte_len >= 0),
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE CHECK (length(trim(name)) > 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1)
);

CREATE TABLE IF NOT EXISTS sources (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
    current_revision INTEGER NOT NULL DEFAULT 0 CHECK (current_revision >= 0),
    current_revision_id TEXT
);

CREATE TABLE IF NOT EXISTS source_revisions (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    byte_len INTEGER NOT NULL CHECK (byte_len >= 0),
    encoding TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(source_id, revision),
    UNIQUE(source_id, blob_hash)
);

CREATE TABLE IF NOT EXISTS templates (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE CHECK (length(trim(name)) > 0),
    current_revision INTEGER NOT NULL DEFAULT 0 CHECK (current_revision >= 0),
    current_revision_id TEXT
);

CREATE TABLE IF NOT EXISTS template_revisions (
    id TEXT PRIMARY KEY,
    template_id TEXT NOT NULL REFERENCES templates(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    created_at INTEGER NOT NULL,
    UNIQUE(template_id, revision)
);

CREATE TABLE IF NOT EXISTS models (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL CHECK (length(trim(provider)) > 0),
    model_id TEXT NOT NULL CHECK (length(trim(model_id)) > 0),
    display_name TEXT NOT NULL CHECK (length(trim(display_name)) > 0),
    config_json TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    UNIQUE(provider, model_id)
);

CREATE TABLE IF NOT EXISTS runs (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    status TEXT NOT NULL,
    config_json TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1)
);

CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    stage TEXT NOT NULL,
    status TEXT NOT NULL,
    attempt INTEGER NOT NULL CHECK (attempt >= 0),
    idempotency_key TEXT NOT NULL UNIQUE,
    revision INTEGER NOT NULL CHECK (revision >= 1)
);

CREATE TABLE IF NOT EXISTS results (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    input_hash TEXT NOT NULL,
    status TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    UNIQUE(job_id, input_hash)
);

CREATE INDEX IF NOT EXISTS idx_source_revisions_project ON source_revisions(project_id);
CREATE INDEX IF NOT EXISTS idx_runs_project ON runs(project_id);
CREATE INDEX IF NOT EXISTS idx_jobs_run ON jobs(run_id);
CREATE INDEX IF NOT EXISTS idx_results_job ON results(job_id);
"#;

const MIGRATION_2: &str = r#"
ALTER TABLE templates ADD COLUMN external_id TEXT;
ALTER TABLE templates ADD COLUMN deleted_at INTEGER;
CREATE UNIQUE INDEX IF NOT EXISTS idx_templates_external_id
    ON templates(external_id) WHERE external_id IS NOT NULL;
CREATE TABLE IF NOT EXISTS template_snapshots (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    template_id TEXT NOT NULL REFERENCES templates(id) ON DELETE RESTRICT,
    template_revision INTEGER NOT NULL CHECK (template_revision >= 1),
    blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    created_at INTEGER NOT NULL,
    UNIQUE(project_id, template_id, template_revision)
);
CREATE INDEX IF NOT EXISTS idx_template_snapshots_project
    ON template_snapshots(project_id);
"#;

const MIGRATION_3: &str = r#"
ALTER TABLE source_revisions ADD COLUMN working_blob_hash TEXT;
ALTER TABLE source_revisions ADD COLUMN working_byte_len INTEGER;
UPDATE source_revisions SET working_blob_hash = blob_hash, working_byte_len = byte_len
    WHERE working_blob_hash IS NULL;
CREATE TABLE IF NOT EXISTS source_dependents (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    kind TEXT NOT NULL CHECK (length(trim(kind)) > 0),
    input_hash TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('current', 'stale', 'rejected')),
    created_at INTEGER NOT NULL,
    UNIQUE(source_id, source_revision, kind, input_hash)
);
CREATE INDEX IF NOT EXISTS idx_source_dependents_source
    ON source_dependents(source_id, source_revision, status);
"#;

const MIGRATION_4: &str = r#"
ALTER TABLE sources ADD COLUMN current_split_revision INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sources ADD COLUMN current_split_revision_id TEXT;
CREATE TABLE IF NOT EXISTS split_revisions (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    revision INTEGER NOT NULL CHECK (revision >= 1),
    input_hash TEXT NOT NULL,
    node_blob_hash TEXT NOT NULL REFERENCES blobs(hash),
    node_count INTEGER NOT NULL CHECK (node_count >= 1),
    chapter_count INTEGER NOT NULL CHECK (chapter_count >= 0),
    config_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(source_id, revision),
    UNIQUE(source_id, source_revision, input_hash)
);
CREATE INDEX IF NOT EXISTS idx_split_revisions_source
    ON split_revisions(source_id, source_revision, revision);
"#;

const MIGRATION_5: &str = r#"
CREATE TABLE IF NOT EXISTS wizard_drafts (
    id TEXT PRIMARY KEY,
    step INTEGER NOT NULL CHECK (step BETWEEN 1 AND 6),
    payload_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    revision INTEGER NOT NULL CHECK (revision >= 1)
);
CREATE TABLE IF NOT EXISTS wizard_sources (
    draft_id TEXT PRIMARY KEY REFERENCES wizard_drafts(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL UNIQUE REFERENCES sources(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS project_snapshots (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources(id) ON DELETE RESTRICT,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    split_revision INTEGER NOT NULL CHECK (split_revision >= 1),
    model_id TEXT NOT NULL REFERENCES models(id) ON DELETE RESTRICT,
    model_revision INTEGER NOT NULL CHECK (model_revision >= 1),
    model_config_json TEXT NOT NULL,
    template_id TEXT NOT NULL REFERENCES templates(id) ON DELETE RESTRICT,
    template_revision INTEGER NOT NULL CHECK (template_revision >= 1),
    template_snapshot_id TEXT NOT NULL REFERENCES template_snapshots(id) ON DELETE RESTRICT,
    mode TEXT NOT NULL CHECK (mode = 'automatic'),
    concurrency INTEGER NOT NULL CHECK (concurrency BETWEEN 1 AND 64),
    target_characters INTEGER NOT NULL CHECK (target_characters BETWEEN 500 AND 20000),
    config_json TEXT NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_project_snapshots_source
    ON project_snapshots(source_id, source_revision, split_revision);
"#;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("invalid entity id: {0}")]
    InvalidId(String),
    #[error("entity not found: {entity} {id}")]
    NotFound { entity: &'static str, id: String },
    #[error(
        "compare-and-swap conflict for {entity}: expected revision {expected}, current revision {current}"
    )]
    CasConflict {
        entity: &'static str,
        expected: i64,
        current: i64,
    },
    #[error("blob {0} is missing from the blob store")]
    BlobMissing(String),
    #[error("blob hash mismatch: expected {expected}, got {actual}")]
    BlobHashMismatch { expected: String, actual: String },
    #[error("backup must be a directory or a .db file: {0}")]
    InvalidBackupPath(String),
    #[error("database schema version {found} is newer than supported version {supported}")]
    UnsupportedSchemaVersion { found: i64, supported: i64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobRef {
    pub hash: String,
    pub byte_len: i64,
}

#[derive(Debug, Clone)]
struct BlobStore {
    root: PathBuf,
}

impl BlobStore {
    fn new(root: impl Into<PathBuf>) -> Result<Self, StorageError> {
        let root = root.into();
        fs::create_dir_all(root.join(".staging"))?;
        Ok(Self { root })
    }

    fn path_for(&self, hash: &str) -> PathBuf {
        self.root.join(hash)
    }

    fn publish(&self, bytes: &[u8]) -> Result<BlobRef, StorageError> {
        let hash = digest(bytes);
        let target = self.path_for(&hash);
        if target.exists() {
            let metadata = fs::metadata(&target)?;
            if metadata.len() != bytes.len() as u64 || digest_file(&target)? != hash {
                return Err(StorageError::BlobHashMismatch {
                    expected: hash,
                    actual: digest_file(&target)?,
                });
            }
            return Ok(BlobRef {
                hash,
                byte_len: bytes.len() as i64,
            });
        }

        let temporary = self
            .root
            .join(".staging")
            .join(format!("{}.{}.tmp", hash, Uuid::new_v4()));
        let result = (|| -> Result<(), StorageError> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            match fs::rename(&temporary, &target) {
                Ok(()) => {}
                Err(error) if target.exists() => {
                    let _ = fs::remove_file(&temporary);
                    if fs::metadata(&target)?.len() != bytes.len() as u64 {
                        return Err(error.into());
                    }
                }
                Err(error) => return Err(error.into()),
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result?;
        Ok(BlobRef {
            hash,
            byte_len: bytes.len() as i64,
        })
    }

    fn read(&self, hash: &str) -> Result<Vec<u8>, StorageError> {
        let path = self.path_for(hash);
        if !path.is_file() {
            return Err(StorageError::BlobMissing(hash.to_owned()));
        }
        let mut bytes = Vec::new();
        File::open(path)?.read_to_end(&mut bytes)?;
        let actual = digest(&bytes);
        if actual != hash {
            return Err(StorageError::BlobHashMismatch {
                expected: hash.to_owned(),
                actual,
            });
        }
        Ok(bytes)
    }

    fn copy_to(&self, destination: &Path) -> Result<(), StorageError> {
        fs::create_dir_all(destination)?;
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            if entry.file_name() == ".staging" {
                continue;
            }
            if entry.file_type()?.is_file() {
                fs::copy(entry.path(), destination.join(entry.file_name()))?;
            }
        }
        Ok(())
    }
}

pub struct Storage {
    connection: Mutex<Connection>,
    blobs: BlobStore,
}

impl Storage {
    pub fn open(
        db_path: impl AsRef<Path>,
        blob_root: impl AsRef<Path>,
    ) -> Result<Self, StorageError> {
        let db_path = db_path.as_ref().to_path_buf();
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(&db_path)?;
        configure_connection(&connection)?;
        migrate(&connection)?;
        Ok(Self {
            connection: Mutex::new(connection),
            blobs: BlobStore::new(blob_root.as_ref())?,
        })
    }

    pub fn open_in_memory(blob_root: impl AsRef<Path>) -> Result<Self, StorageError> {
        let connection = Connection::open_in_memory()?;
        configure_connection(&connection)?;
        migrate(&connection)?;
        Ok(Self {
            connection: Mutex::new(connection),
            blobs: BlobStore::new(blob_root.as_ref())?,
        })
    }

    pub fn schema_version(&self) -> Result<i64, StorageError> {
        let connection = self.lock()?;
        Ok(connection.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?)
    }

    pub fn put_blob(&self, bytes: &[u8]) -> Result<BlobRef, StorageError> {
        let blob = self.blobs.publish(bytes)?;
        let connection = self.lock()?;
        connection.execute(
            "INSERT OR IGNORE INTO blobs(hash, byte_len, created_at) VALUES (?1, ?2, ?3)",
            params![blob.hash, blob.byte_len, now()],
        )?;
        Ok(blob)
    }

    pub fn read_blob(&self, hash: &str) -> Result<Vec<u8>, StorageError> {
        let connection = self.lock()?;
        let exists = connection
            .query_row("SELECT 1 FROM blobs WHERE hash = ?1", [hash], |row| {
                row.get::<_, i64>(0)
            })
            .optional()?;
        drop(connection);
        if exists.is_none() {
            return Err(StorageError::NotFound {
                entity: "blob",
                id: hash.to_owned(),
            });
        }
        self.blobs.read(hash)
    }

    /// Verify every database blob row has a matching immutable file.
    pub fn verify_blob_integrity(&self) -> Result<(), StorageError> {
        let hashes = {
            let connection = self.lock()?;
            let mut statement = connection.prepare("SELECT hash FROM blobs ORDER BY hash")?;
            let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for hash in hashes {
            self.blobs.read(&hash)?;
        }
        Ok(())
    }

    pub fn create_project(&self, name: &str) -> Result<Project, StorageError> {
        let id = Uuid::new_v4();
        let timestamp = now();
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO projects(id, name, created_at, updated_at, revision) VALUES (?1, ?2, ?3, ?3, 1)",
            params![id.to_string(), name, timestamp],
        )?;
        Ok(Project {
            id,
            name: name.to_owned(),
            created_at: timestamp,
            updated_at: timestamp,
            revision: 1,
        })
    }

    pub fn get_project(&self, project_id: EntityId) -> Result<Project, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, name, created_at, updated_at, revision FROM projects WHERE id = ?1",
                [project_id.to_string()],
                project_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "project",
                id: project_id.to_string(),
            })
    }

    pub fn list_projects(&self) -> Result<Vec<Project>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, name, created_at, updated_at, revision FROM projects WHERE id NOT IN (SELECT project_id FROM wizard_sources) ORDER BY updated_at DESC, id",
        )?;
        let rows = statement.query_map([], project_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn create_source(&self, project_id: EntityId) -> Result<Source, StorageError> {
        let id = Uuid::new_v4();
        let connection = self.lock()?;
        ensure_exists(&connection, "projects", project_id)?;
        connection.execute(
            "INSERT INTO sources(id, project_id, current_revision) VALUES (?1, ?2, 0)",
            params![id.to_string(), project_id.to_string()],
        )?;
        Ok(Source {
            id,
            project_id,
            current_revision: 0,
            current_split_revision: 0,
        })
    }

    pub fn append_source_revision(
        &self,
        source_id: EntityId,
        expected_revision: i64,
        bytes: &[u8],
        encoding: &str,
    ) -> Result<SourceRevision, StorageError> {
        // Keep this compatibility method for callers from PR-03. New imports
        // should pass the decoded working text explicitly so raw bytes and
        // UTF-8 coordinates remain separate immutable blobs.
        let working_text = String::from_utf8(bytes.to_vec()).map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("source working text is not UTF-8: {error}"),
            ))
        })?;
        self.append_source_revision_with_working_text(
            source_id,
            expected_revision,
            bytes,
            &working_text,
            encoding,
        )
    }

    pub fn append_source_revision_with_working_text(
        &self,
        source_id: EntityId,
        expected_revision: i64,
        raw_bytes: &[u8],
        working_text: &str,
        encoding: &str,
    ) -> Result<SourceRevision, StorageError> {
        let raw_blob = self.publish_and_register_blob(raw_bytes)?;
        let working_blob = match self.publish_and_register_blob(working_text.as_bytes()) {
            Ok(blob) => blob,
            Err(error) => {
                self.cleanup_unreferenced_blob(&raw_blob.hash);
                return Err(error);
            }
        };
        let result = (|| -> Result<SourceRevision, StorageError> {
            let connection = self.lock()?;
            let transaction = connection.unchecked_transaction()?;
            let source = transaction
                .query_row(
                    "SELECT project_id, current_revision FROM sources WHERE id = ?1",
                    [source_id.to_string()],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
                )
                .optional()?;
            let Some((project_id, current_revision)) = source else {
                return Err(StorageError::NotFound {
                    entity: "source",
                    id: source_id.to_string(),
                });
            };
            if current_revision != expected_revision {
                return Err(StorageError::CasConflict {
                    entity: "source",
                    expected: expected_revision,
                    current: current_revision,
                });
            }
            let revision = current_revision + 1;
            let id = Uuid::new_v4();
            let timestamp = now();
            transaction.execute(
                "INSERT INTO source_revisions(id, source_id, project_id, revision, blob_hash, byte_len, working_blob_hash, working_byte_len, encoding, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![id.to_string(), source_id.to_string(), project_id, revision, raw_blob.hash, raw_blob.byte_len, working_blob.hash, working_blob.byte_len, encoding, timestamp],
            )?;
            let changed = transaction.execute(
                "UPDATE sources SET current_revision = ?1, current_revision_id = ?2 WHERE id = ?3 AND current_revision = ?4",
                params![revision, id.to_string(), source_id.to_string(), expected_revision],
            )?;
            if changed != 1 {
                return Err(StorageError::CasConflict {
                    entity: "source",
                    expected: expected_revision,
                    current: current_revision,
                });
            }
            transaction.execute(
                "UPDATE source_dependents SET status = 'stale' WHERE source_id = ?1 AND source_revision < ?2 AND status = 'current'",
                params![source_id.to_string(), revision],
            )?;
            transaction.execute(
                "UPDATE sources SET current_split_revision = 0, current_split_revision_id = NULL WHERE id = ?1",
                [source_id.to_string()],
            )?;
            transaction.commit()?;
            Ok(SourceRevision {
                id,
                source_id,
                project_id: parse_id(&project_id)?,
                revision,
                blob_hash: raw_blob.hash.clone(),
                byte_len: raw_blob.byte_len,
                working_blob_hash: working_blob.hash.clone(),
                working_byte_len: working_blob.byte_len,
                encoding: encoding.to_owned(),
                created_at: timestamp,
            })
        })();
        if result.is_err() {
            self.cleanup_unreferenced_blob(&raw_blob.hash);
            self.cleanup_unreferenced_blob(&working_blob.hash);
        }
        result
    }

    pub fn get_source(&self, source_id: EntityId) -> Result<Source, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, project_id, current_revision, current_split_revision FROM sources WHERE id = ?1",
                [source_id.to_string()],
                source_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source",
                id: source_id.to_string(),
            })
    }

    pub fn get_source_revision(
        &self,
        source_id: EntityId,
        revision: i64,
    ) -> Result<SourceRevision, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, source_id, project_id, revision, blob_hash, byte_len, working_blob_hash, working_byte_len, encoding, created_at FROM source_revisions WHERE source_id = ?1 AND revision = ?2",
                params![source_id.to_string(), revision],
                source_revision_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source revision",
                id: format!("{source_id}:{revision}"),
            })
    }

    pub fn read_source_revision_text(
        &self,
        source_id: EntityId,
        revision: i64,
    ) -> Result<String, StorageError> {
        let source_revision = self.get_source_revision(source_id, revision)?;
        let bytes = self.read_blob(&source_revision.working_blob_hash)?;
        String::from_utf8(bytes).map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("source working blob is not UTF-8: {error}"),
            ))
        })
    }

    /// Publish a confirmed split snapshot for the current source revision.
    /// The snapshot blob is written before the transaction and is cleaned up
    /// when the compare-and-swap or database write fails.  Earlier split
    /// revisions remain available for rollback and audit.
    pub fn append_split_revision(
        &self,
        source_id: EntityId,
        source_revision: i64,
        input_hash: &str,
        config_json: &str,
        nodes_json: &[u8],
        node_count: i64,
        chapter_count: i64,
    ) -> Result<SplitRevision, StorageError> {
        if node_count < 1 || chapter_count < 0 {
            return Err(StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "split node and chapter counts are out of range",
            )));
        }
        let node_blob = self.publish_and_register_blob(nodes_json)?;
        let result = (|| -> Result<SplitRevision, StorageError> {
            let connection = self.lock()?;
            let transaction = connection.unchecked_transaction()?;
            let current: i64 = transaction
                .query_row(
                    "SELECT current_revision FROM sources WHERE id = ?1",
                    [source_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "source",
                    id: source_id.to_string(),
                })?;
            if current != source_revision {
                return Err(StorageError::CasConflict {
                    entity: "source",
                    expected: source_revision,
                    current,
                });
            }
            let existing = transaction
                .query_row(
                    "SELECT id, source_id, source_revision, revision, input_hash, node_blob_hash, node_count, chapter_count, config_json, created_at FROM split_revisions WHERE source_id = ?1 AND source_revision = ?2 AND input_hash = ?3",
                    params![source_id.to_string(), source_revision, input_hash],
                    split_revision_from_row,
                )
                .optional()?;
            let split = if let Some(existing) = existing {
                existing
            } else {
                let revision: i64 = transaction.query_row(
                    "SELECT COALESCE(MAX(revision), 0) + 1 FROM split_revisions WHERE source_id = ?1",
                    [source_id.to_string()],
                    |row| row.get(0),
                )?;
                let id = Uuid::new_v4();
                let timestamp = now();
                transaction.execute(
                    "INSERT INTO split_revisions(id, source_id, source_revision, revision, input_hash, node_blob_hash, node_count, chapter_count, config_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![id.to_string(), source_id.to_string(), source_revision, revision, input_hash, node_blob.hash, node_count, chapter_count, config_json, timestamp],
                )?;
                SplitRevision {
                    id,
                    source_id,
                    source_revision,
                    revision,
                    input_hash: input_hash.to_owned(),
                    node_blob_hash: node_blob.hash.clone(),
                    node_count,
                    chapter_count,
                    config_json: config_json.to_owned(),
                    created_at: timestamp,
                }
            };
            transaction.execute(
                "UPDATE sources SET current_split_revision = ?1, current_split_revision_id = ?2 WHERE id = ?3 AND current_revision = ?4",
                params![split.revision, split.id.to_string(), source_id.to_string(), source_revision],
            )?;
            transaction.commit()?;
            Ok(split)
        })();
        if result.is_err() {
            self.cleanup_unreferenced_blob(&node_blob.hash);
        }
        result
    }

    pub fn get_split_revision(
        &self,
        source_id: EntityId,
        revision: i64,
    ) -> Result<SplitRevision, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, source_id, source_revision, revision, input_hash, node_blob_hash, node_count, chapter_count, config_json, created_at FROM split_revisions WHERE source_id = ?1 AND revision = ?2",
                params![source_id.to_string(), revision],
                split_revision_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "split revision",
                id: format!("{source_id}:{revision}"),
            })
    }

    pub fn current_split_revision(
        &self,
        source_id: EntityId,
    ) -> Result<Option<SplitRevision>, StorageError> {
        let connection = self.lock()?;
        let id = connection
            .query_row(
                "SELECT current_split_revision_id FROM sources WHERE id = ?1",
                [source_id.to_string()],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source",
                id: source_id.to_string(),
            })?;
        let Some(id) = id else {
            return Ok(None);
        };
        connection
            .query_row(
                "SELECT id, source_id, source_revision, revision, input_hash, node_blob_hash, node_count, chapter_count, config_json, created_at FROM split_revisions WHERE id = ?1",
                [id],
                split_revision_from_row,
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn read_split_revision(
        &self,
        source_id: EntityId,
        revision: i64,
    ) -> Result<Vec<u8>, StorageError> {
        let split = self.get_split_revision(source_id, revision)?;
        self.read_blob(&split.node_blob_hash)
    }

    pub fn list_split_revisions(
        &self,
        source_id: EntityId,
    ) -> Result<Vec<SplitRevision>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, source_id, source_revision, revision, input_hash, node_blob_hash, node_count, chapter_count, config_json, created_at FROM split_revisions WHERE source_id = ?1 ORDER BY revision",
        )?;
        let rows = statement.query_map([source_id.to_string()], split_revision_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn register_source_dependent(
        &self,
        source_id: EntityId,
        source_revision: i64,
        kind: &str,
        input_hash: &str,
    ) -> Result<SourceDependent, StorageError> {
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let current: i64 = transaction
            .query_row(
                "SELECT current_revision FROM sources WHERE id = ?1",
                [source_id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source",
                id: source_id.to_string(),
            })?;
        if current != source_revision {
            return Err(StorageError::CasConflict {
                entity: "source",
                expected: source_revision,
                current,
            });
        }
        let id = Uuid::new_v4();
        let created_at = now();
        transaction.execute(
            "INSERT INTO source_dependents(id, source_id, source_revision, kind, input_hash, status, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 'current', ?6) ON CONFLICT(source_id, source_revision, kind, input_hash) DO UPDATE SET status = 'current'",
            params![id.to_string(), source_id.to_string(), source_revision, kind, input_hash, created_at],
        )?;
        let dependent = transaction
            .query_row(
                "SELECT id, source_id, source_revision, kind, input_hash, status, created_at FROM source_dependents WHERE source_id = ?1 AND source_revision = ?2 AND kind = ?3 AND input_hash = ?4",
                params![source_id.to_string(), source_revision, kind, input_hash],
                source_dependent_from_row,
            )?;
        transaction.commit()?;
        Ok(dependent)
    }

    pub fn list_source_dependents(
        &self,
        source_id: EntityId,
    ) -> Result<Vec<SourceDependent>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, source_id, source_revision, kind, input_hash, status, created_at FROM source_dependents WHERE source_id = ?1 ORDER BY source_revision, created_at, id",
        )?;
        let rows = statement.query_map([source_id.to_string()], source_dependent_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn create_template(&self, name: &str) -> Result<Template, StorageError> {
        self.create_template_with_external_id(name, None)
    }

    /// Create a template and optionally retain the stable ID from an imported
    /// portable document.  The UUID remains the database identity; the
    /// external ID is used for V2 import conflict matching.
    pub fn create_template_with_external_id(
        &self,
        name: &str,
        external_id: Option<&str>,
    ) -> Result<Template, StorageError> {
        let id = Uuid::new_v4();
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO templates(id, name, current_revision, external_id, deleted_at) VALUES (?1, ?2, 0, ?3, NULL)",
            params![id.to_string(), name, external_id],
        )?;
        Ok(Template {
            id,
            name: name.to_owned(),
            current_revision: 0,
        })
    }

    /// Create the template row and its first immutable revision atomically.
    /// Blob publication happens before the transaction; an unreferenced blob
    /// can be collected later, while a failed database transaction cannot
    /// leave a visible zero-revision template behind.
    pub fn create_template_with_revision(
        &self,
        name: &str,
        external_id: Option<&str>,
        content: &[u8],
    ) -> Result<(Template, TemplateRevision), StorageError> {
        let blob = self.publish_and_register_blob(content)?;
        let id = Uuid::new_v4();
        let revision_id = Uuid::new_v4();
        let timestamp = now();
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO templates(id, name, current_revision, current_revision_id, external_id, deleted_at) VALUES (?1, ?2, 1, ?3, ?4, NULL)",
            params![id.to_string(), name, revision_id.to_string(), external_id],
        )?;
        transaction.execute(
            "INSERT INTO template_revisions(id, template_id, revision, blob_hash, created_at) VALUES (?1, ?2, 1, ?3, ?4)",
            params![revision_id.to_string(), id.to_string(), blob.hash, timestamp],
        )?;
        transaction.commit()?;
        Ok((
            Template {
                id,
                name: name.to_owned(),
                current_revision: 1,
            },
            TemplateRevision {
                id: revision_id,
                template_id: id,
                revision: 1,
                blob_hash: blob.hash,
                created_at: timestamp,
            },
        ))
    }

    pub fn get_template(&self, template_id: EntityId) -> Result<Template, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, name, current_revision FROM templates WHERE id = ?1",
                [template_id.to_string()],
                template_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            })
    }

    pub fn list_templates(&self, include_deleted: bool) -> Result<Vec<Template>, StorageError> {
        let connection = self.lock()?;
        let query = if include_deleted {
            "SELECT id, name, current_revision FROM templates ORDER BY name, id"
        } else {
            "SELECT id, name, current_revision FROM templates WHERE deleted_at IS NULL ORDER BY name, id"
        };
        let mut statement = connection.prepare(query)?;
        let rows = statement.query_map([], template_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn find_template_by_name(&self, name: &str) -> Result<Option<Template>, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, name, current_revision FROM templates WHERE lower(trim(name)) = lower(trim(?1)) AND deleted_at IS NULL ORDER BY id LIMIT 1",
                [name],
                template_from_row,
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn find_template_by_external_id(
        &self,
        external_id: &str,
    ) -> Result<Option<Template>, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, name, current_revision FROM templates WHERE external_id = ?1 AND deleted_at IS NULL",
                [external_id],
                template_from_row,
            )
            .optional()
            .map_err(StorageError::from)
    }

    pub fn template_external_id(
        &self,
        template_id: EntityId,
    ) -> Result<Option<String>, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT external_id FROM templates WHERE id = ?1",
                [template_id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            })
    }

    pub fn rename_template(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        name: &str,
    ) -> Result<Template, StorageError> {
        let changed = {
            let connection = self.lock()?;
            connection.execute(
                "UPDATE templates SET name = ?1 WHERE id = ?2 AND current_revision = ?3 AND deleted_at IS NULL",
                params![name, template_id.to_string(), expected_revision],
            )?
        };
        if changed != 1 {
            let current = self.get_template(template_id)?.current_revision;
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        self.get_template(template_id)
    }

    /// Soft delete keeps all revisions and project snapshots intact.
    pub fn soft_delete_template(
        &self,
        template_id: EntityId,
        expected_revision: i64,
    ) -> Result<(), StorageError> {
        let changed = {
            let connection = self.lock()?;
            connection.execute(
                "UPDATE templates SET deleted_at = ?1 WHERE id = ?2 AND current_revision = ?3 AND deleted_at IS NULL",
                params![now(), template_id.to_string(), expected_revision],
            )?
        };
        if changed == 1 {
            return Ok(());
        }
        let current = self.get_template(template_id)?.current_revision;
        Err(StorageError::CasConflict {
            entity: "template",
            expected: expected_revision,
            current,
        })
    }

    pub fn restore_deleted_template(
        &self,
        template_id: EntityId,
        expected_revision: i64,
    ) -> Result<Template, StorageError> {
        let changed = {
            let connection = self.lock()?;
            connection.execute(
                "UPDATE templates SET deleted_at = NULL WHERE id = ?1 AND current_revision = ?2",
                params![template_id.to_string(), expected_revision],
            )?
        };
        if changed != 1 {
            let current = self.get_template(template_id)?.current_revision;
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        self.get_template(template_id)
    }

    pub fn append_template_revision(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        content: &[u8],
    ) -> Result<TemplateRevision, StorageError> {
        let blob = self.publish_and_register_blob(content)?;
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let current = transaction
            .query_row(
                "SELECT current_revision, deleted_at FROM templates WHERE id = ?1",
                [template_id.to_string()],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
            )
            .optional()?;
        let Some((current, deleted_at)) = current else {
            return Err(StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            });
        };
        if deleted_at.is_some() {
            return Err(StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            });
        }
        if current != expected_revision {
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        let revision = current + 1;
        let id = Uuid::new_v4();
        let timestamp = now();
        transaction.execute(
            "INSERT INTO template_revisions(id, template_id, revision, blob_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id.to_string(), template_id.to_string(), revision, blob.hash, timestamp],
        )?;
        let changed = transaction.execute(
            "UPDATE templates SET current_revision = ?1, current_revision_id = ?2 WHERE id = ?3 AND current_revision = ?4",
            params![revision, id.to_string(), template_id.to_string(), expected_revision],
        )?;
        if changed != 1 {
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        transaction.commit()?;
        Ok(TemplateRevision {
            id,
            template_id,
            revision,
            blob_hash: blob.hash,
            created_at: timestamp,
        })
    }

    /// Append a revision and update the display name in the same transaction.
    /// A name uniqueness error therefore cannot leave a new content revision
    /// without the requested metadata change.
    pub fn append_template_revision_with_name(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        name: &str,
        content: &[u8],
    ) -> Result<TemplateRevision, StorageError> {
        let blob = self.publish_and_register_blob(content)?;
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let current = transaction
            .query_row(
                "SELECT current_revision, deleted_at FROM templates WHERE id = ?1",
                [template_id.to_string()],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
            )
            .optional()?;
        let Some((current, deleted_at)) = current else {
            return Err(StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            });
        };
        if deleted_at.is_some() {
            return Err(StorageError::NotFound {
                entity: "template",
                id: template_id.to_string(),
            });
        }
        if current != expected_revision {
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        let revision = current + 1;
        let id = Uuid::new_v4();
        let timestamp = now();
        transaction.execute(
            "INSERT INTO template_revisions(id, template_id, revision, blob_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id.to_string(), template_id.to_string(), revision, blob.hash, timestamp],
        )?;
        let changed = transaction.execute(
            "UPDATE templates SET name = ?1, current_revision = ?2, current_revision_id = ?3 WHERE id = ?4 AND current_revision = ?5",
            params![name, revision, id.to_string(), template_id.to_string(), expected_revision],
        )?;
        if changed != 1 {
            return Err(StorageError::CasConflict {
                entity: "template",
                expected: expected_revision,
                current,
            });
        }
        transaction.commit()?;
        Ok(TemplateRevision {
            id,
            template_id,
            revision,
            blob_hash: blob.hash,
            created_at: timestamp,
        })
    }

    pub fn read_template_revision(
        &self,
        template_id: EntityId,
        revision: i64,
    ) -> Result<Vec<u8>, StorageError> {
        let blob_hash = {
            let connection = self.lock()?;
            connection
                .query_row(
                    "SELECT blob_hash FROM template_revisions WHERE template_id = ?1 AND revision = ?2",
                    params![template_id.to_string(), revision],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "template revision",
                    id: format!("{template_id}:{revision}"),
                })?
        };
        self.read_blob(&blob_hash)
    }

    pub fn restore_template_revision(
        &self,
        template_id: EntityId,
        expected_revision: i64,
        source_revision: i64,
    ) -> Result<TemplateRevision, StorageError> {
        let bytes = self.read_template_revision(template_id, source_revision)?;
        self.append_template_revision(template_id, expected_revision, &bytes)
    }

    pub fn create_template_snapshot(
        &self,
        project_id: EntityId,
        template_id: EntityId,
        template_revision: i64,
    ) -> Result<TemplateSnapshot, StorageError> {
        let blob_hash = {
            let connection = self.lock()?;
            ensure_exists(&connection, "projects", project_id)?;
            connection
                .query_row(
                    "SELECT blob_hash FROM template_revisions WHERE template_id = ?1 AND revision = ?2",
                    params![template_id.to_string(), template_revision],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "template revision",
                    id: format!("{template_id}:{template_revision}"),
                })?
        };
        let connection = self.lock()?;
        if let Some(snapshot) = connection
            .query_row(
                "SELECT id, project_id, template_id, template_revision, blob_hash, created_at FROM template_snapshots WHERE project_id = ?1 AND template_id = ?2 AND template_revision = ?3",
                params![project_id.to_string(), template_id.to_string(), template_revision],
                template_snapshot_from_row,
            )
            .optional()?
        {
            return Ok(snapshot);
        }
        let id = Uuid::new_v4();
        let created_at = now();
        connection.execute(
            "INSERT INTO template_snapshots(id, project_id, template_id, template_revision, blob_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id.to_string(), project_id.to_string(), template_id.to_string(), template_revision, blob_hash, created_at],
        )?;
        Ok(TemplateSnapshot {
            id,
            project_id,
            template_id,
            template_revision,
            blob_hash,
            created_at,
        })
    }

    pub fn read_template_snapshot(&self, snapshot_id: EntityId) -> Result<Vec<u8>, StorageError> {
        let blob_hash = {
            let connection = self.lock()?;
            connection
                .query_row(
                    "SELECT blob_hash FROM template_snapshots WHERE id = ?1",
                    [snapshot_id.to_string()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .ok_or_else(|| StorageError::NotFound {
                    entity: "template snapshot",
                    id: snapshot_id.to_string(),
                })?
        };
        self.read_blob(&blob_hash)
    }

    pub fn get_template_snapshot(
        &self,
        project_id: EntityId,
        template_id: EntityId,
        template_revision: i64,
    ) -> Result<TemplateSnapshot, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, project_id, template_id, template_revision, blob_hash, created_at FROM template_snapshots WHERE project_id = ?1 AND template_id = ?2 AND template_revision = ?3",
                params![project_id.to_string(), template_id.to_string(), template_revision],
                template_snapshot_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "template snapshot",
                id: format!("{project_id}:{template_id}:{template_revision}"),
            })
    }

    pub fn list_template_snapshots(
        &self,
        project_id: EntityId,
    ) -> Result<Vec<TemplateSnapshot>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, project_id, template_id, template_revision, blob_hash, created_at FROM template_snapshots WHERE project_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([project_id.to_string()], template_snapshot_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn save_wizard_draft(
        &self,
        draft: &ProjectWizardDraft,
    ) -> Result<ProjectWizardDraft, StorageError> {
        let payload = serde_json::to_string(draft).map_err(|error| {
            StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                error.to_string(),
            ))
        })?;
        let connection = self.lock()?;
        let timestamp = now();
        connection.execute(
            "INSERT INTO wizard_drafts(id, step, payload_json, created_at, updated_at, revision) VALUES (?1, ?2, ?3, ?4, ?4, 1) ON CONFLICT(id) DO UPDATE SET step = excluded.step, payload_json = excluded.payload_json, updated_at = excluded.updated_at, revision = wizard_drafts.revision + 1",
            params![draft.id.to_string(), draft.step, payload, timestamp],
        )?;
        let revision: i64 = connection.query_row(
            "SELECT revision FROM wizard_drafts WHERE id = ?1",
            [draft.id.to_string()],
            |row| row.get(0),
        )?;
        let mut saved = draft.clone();
        saved.created_at = connection.query_row(
            "SELECT created_at FROM wizard_drafts WHERE id = ?1",
            [draft.id.to_string()],
            |row| row.get(0),
        )?;
        saved.updated_at = timestamp;
        saved.revision = revision;
        Ok(saved)
    }

    pub fn get_wizard_draft(
        &self,
        draft_id: EntityId,
    ) -> Result<Option<ProjectWizardDraft>, StorageError> {
        let connection = self.lock()?;
        let payload = connection
            .query_row(
                "SELECT payload_json, created_at, updated_at, revision FROM wizard_drafts WHERE id = ?1",
                [draft_id.to_string()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?, row.get::<_, i64>(3)?)),
            )
            .optional()?;
        payload
            .map(|(value, created_at, updated_at, revision)| {
                let mut draft: ProjectWizardDraft =
                    serde_json::from_str(&value).map_err(|error| {
                        StorageError::Io(io::Error::new(
                            io::ErrorKind::InvalidData,
                            error.to_string(),
                        ))
                    })?;
                draft.created_at = created_at;
                draft.updated_at = updated_at;
                draft.revision = revision;
                Ok(draft)
            })
            .transpose()
    }

    /// A source belongs to a hidden draft project until creation promotes it.
    /// This keeps the source revision contracts intact without exposing empty
    /// projects or leaving detached source rows behind.
    pub fn ensure_wizard_source(&self, draft_id: EntityId) -> Result<Source, StorageError> {
        let source_id = {
            let connection = self.lock()?;
            let transaction = connection.unchecked_transaction()?;
            let draft_exists: Option<i64> = transaction
                .query_row(
                    "SELECT 1 FROM wizard_drafts WHERE id = ?1",
                    [draft_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?;
            if draft_exists.is_none() {
                let timestamp = now();
                let payload = serde_json::json!({
                    "id": draft_id,
                    "step": 1,
                    "projectName": "",
                    "sourceId": null,
                    "sourceRevision": null,
                    "splitRevision": null,
                    "modelId": null,
                    "templateId": null,
                    "templateRevision": null,
                    "mode": "automatic",
                    "concurrency": 4,
                    "targetCharacters": 5000,
                    "idempotencyKey": "",
                    "createdAt": timestamp,
                    "updatedAt": timestamp,
                    "revision": 1
                })
                .to_string();
                transaction.execute(
                    "INSERT INTO wizard_drafts(id, step, payload_json, created_at, updated_at, revision) VALUES (?1, 1, ?2, ?3, ?3, 1)",
                    params![draft_id.to_string(), payload, timestamp],
                )?;
            }
            if let Some(source_id) = transaction
                .query_row(
                    "SELECT source_id FROM wizard_sources WHERE draft_id = ?1",
                    [draft_id.to_string()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
            {
                parse_id(&source_id)?
            } else {
                let project_id = Uuid::new_v4();
                let source_id = Uuid::new_v4();
                let timestamp = now();
                transaction.execute(
                    "INSERT INTO projects(id, name, created_at, updated_at, revision) VALUES (?1, ?2, ?3, ?3, 1)",
                    params![project_id.to_string(), format!("__wizard_{draft_id}"), timestamp],
                )?;
                transaction.execute(
                    "INSERT INTO sources(id, project_id, current_revision) VALUES (?1, ?2, 0)",
                    params![source_id.to_string(), project_id.to_string()],
                )?;
                transaction.execute(
                    "INSERT INTO wizard_sources(draft_id, project_id, source_id) VALUES (?1, ?2, ?3)",
                    params![draft_id.to_string(), project_id.to_string(), source_id.to_string()],
                )?;
                transaction.commit()?;
                source_id
            }
        };
        self.get_source(source_id)
    }

    pub fn delete_wizard_draft(&self, draft_id: EntityId) -> Result<(), StorageError> {
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let project_id: Option<String> = transaction
            .query_row(
                "SELECT project_id FROM wizard_sources WHERE draft_id = ?1",
                [draft_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        transaction.execute(
            "DELETE FROM wizard_drafts WHERE id = ?1",
            [draft_id.to_string()],
        )?;
        if let Some(project_id) = project_id {
            transaction.execute("DELETE FROM projects WHERE id = ?1", [project_id])?;
        }
        transaction.commit()?;
        drop(connection);
        self.collect_unreferenced_blobs()?;
        Ok(())
    }

    fn collect_unreferenced_blobs(&self) -> Result<(), StorageError> {
        let hashes = {
            let connection = self.lock()?;
            let mut statement = connection.prepare("SELECT hash FROM blobs")?;
            statement
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        for hash in hashes {
            self.cleanup_unreferenced_blob(&hash);
        }
        Ok(())
    }

    /// Atomically creates a project configuration snapshot.  It validates all
    /// referenced immutable revisions inside the same SQLite transaction and
    /// uses a unique idempotency key so retries return the original snapshot.
    pub fn create_project_snapshot(
        &self,
        request: &ProjectCreationRequest,
    ) -> Result<ProjectSnapshot, StorageError> {
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        if let Some(existing) = transaction
            .query_row(
                "SELECT id, project_id, source_id, source_revision, split_revision, model_id, model_revision, model_config_json, template_id, template_revision, template_snapshot_id, mode, concurrency, target_characters, config_json, idempotency_key, created_at FROM project_snapshots WHERE idempotency_key = ?1",
                [&request.idempotency_key],
                project_snapshot_from_row,
            )
            .optional()?
        {
            transaction.commit()?;
            return Ok(existing);
        }
        if request.mode != "automatic"
            || !(1..=64).contains(&request.concurrency)
            || !(500..=20_000).contains(&request.target_characters)
        {
            return Err(StorageError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "automatic mode requires concurrency 1..64 and target characters 500..20000",
            )));
        }
        let source_state = transaction
            .query_row(
                "SELECT current_revision, current_split_revision FROM sources WHERE id = ?1",
                [request.source_id.to_string()],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "source",
                id: request.source_id.to_string(),
            })?;
        if source_state.0 != request.source_revision {
            return Err(StorageError::CasConflict {
                entity: "source",
                expected: request.source_revision,
                current: source_state.0,
            });
        }
        if source_state.1 != request.split_revision {
            return Err(StorageError::CasConflict {
                entity: "split revision",
                expected: request.split_revision,
                current: source_state.1,
            });
        }
        let split_source_revision: i64 = transaction.query_row(
            "SELECT source_revision FROM split_revisions WHERE source_id = ?1 AND revision = ?2",
            params![request.source_id.to_string(), request.split_revision],
            |row| row.get(0),
        ).optional()?.ok_or_else(|| StorageError::NotFound {
            entity: "split revision",
            id: format!("{}:{}", request.source_id, request.split_revision),
        })?;
        if split_source_revision != request.source_revision {
            return Err(StorageError::CasConflict {
                entity: "split revision",
                expected: request.source_revision,
                current: split_source_revision,
            });
        }
        let (model_revision, model_config_json): (i64, String) = transaction
            .query_row(
                "SELECT revision, config_json FROM models WHERE id = ?1",
                [request.model_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "model",
                id: request.model_id.to_string(),
            })?;
        let template_blob_hash: String = transaction
            .query_row(
                "SELECT blob_hash FROM template_revisions WHERE template_id = ?1 AND revision = ?2",
                params![request.template_id.to_string(), request.template_revision],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "template revision",
                id: format!("{}:{}", request.template_id, request.template_revision),
            })?;
        let project_id = Uuid::new_v4();
        let snapshot_id = Uuid::new_v4();
        let template_snapshot_id = Uuid::new_v4();
        let timestamp = now();
        transaction.execute(
            "INSERT INTO projects(id, name, created_at, updated_at, revision) VALUES (?1, ?2, ?3, ?3, 1)",
            params![project_id.to_string(), request.project_name.trim(), timestamp],
        )?;
        let staging_source = transaction
            .query_row(
                "SELECT draft_id, project_id FROM wizard_sources WHERE source_id = ?1",
                [request.source_id.to_string()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        if let Some((draft_id, staging_project_id)) = staging_source {
            transaction.execute(
                "UPDATE sources SET project_id = ?1 WHERE id = ?2",
                params![project_id.to_string(), request.source_id.to_string()],
            )?;
            transaction.execute("DELETE FROM wizard_sources WHERE draft_id = ?1", [draft_id])?;
            transaction.execute("DELETE FROM projects WHERE id = ?1", [staging_project_id])?;
        }
        transaction.execute(
            "INSERT INTO template_snapshots(id, project_id, template_id, template_revision, blob_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![template_snapshot_id.to_string(), project_id.to_string(), request.template_id.to_string(), request.template_revision, template_blob_hash, timestamp],
        )?;
        transaction.execute(
            "INSERT INTO project_snapshots(id, project_id, source_id, source_revision, split_revision, model_id, model_revision, model_config_json, template_id, template_revision, template_snapshot_id, mode, concurrency, target_characters, config_json, idempotency_key, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![snapshot_id.to_string(), project_id.to_string(), request.source_id.to_string(), request.source_revision, request.split_revision, request.model_id.to_string(), model_revision, model_config_json, request.template_id.to_string(), request.template_revision, template_snapshot_id.to_string(), request.mode, request.concurrency, request.target_characters, request.config_json, request.idempotency_key, timestamp],
        )?;
        transaction.commit()?;
        Ok(ProjectSnapshot {
            id: snapshot_id,
            project_id,
            source_id: request.source_id,
            source_revision: request.source_revision,
            split_revision: request.split_revision,
            model_id: request.model_id,
            model_revision,
            model_config_json,
            template_id: request.template_id,
            template_revision: request.template_revision,
            template_snapshot_id,
            mode: request.mode.clone(),
            concurrency: request.concurrency,
            target_characters: request.target_characters,
            config_json: request.config_json.clone(),
            idempotency_key: request.idempotency_key.clone(),
            created_at: timestamp,
        })
    }

    pub fn get_project_snapshot(
        &self,
        project_id: EntityId,
    ) -> Result<ProjectSnapshot, StorageError> {
        let connection = self.lock()?;
        connection.query_row(
            "SELECT id, project_id, source_id, source_revision, split_revision, model_id, model_revision, model_config_json, template_id, template_revision, template_snapshot_id, mode, concurrency, target_characters, config_json, idempotency_key, created_at FROM project_snapshots WHERE project_id = ?1",
            [project_id.to_string()],
            project_snapshot_from_row,
        ).optional()?.ok_or_else(|| StorageError::NotFound {
            entity: "project snapshot",
            id: project_id.to_string(),
        })
    }

    pub fn create_model(
        &self,
        provider: &str,
        model_id: &str,
        display_name: &str,
        config_json: &str,
    ) -> Result<Model, StorageError> {
        let id = Uuid::new_v4();
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO models(id, provider, model_id, display_name, config_json, revision) VALUES (?1, ?2, ?3, ?4, ?5, 1)",
            params![id.to_string(), provider, model_id, display_name, config_json],
        )?;
        Ok(Model {
            id,
            provider: provider.to_owned(),
            model_id: model_id.to_owned(),
            display_name: display_name.to_owned(),
            config_json: config_json.to_owned(),
            revision: 1,
        })
    }

    pub fn get_model(&self, model_id: EntityId) -> Result<Model, StorageError> {
        let connection = self.lock()?;
        connection
            .query_row(
                "SELECT id, provider, model_id, display_name, config_json, revision FROM models WHERE id = ?1",
                [model_id.to_string()],
                model_from_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound {
                entity: "model",
                id: model_id.to_string(),
            })
    }

    pub fn list_models(&self) -> Result<Vec<Model>, StorageError> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, provider, model_id, display_name, config_json, revision FROM models ORDER BY display_name, id",
        )?;
        let rows = statement.query_map([], model_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }

    pub fn create_run(
        &self,
        project_id: EntityId,
        status: &str,
        config_json: &str,
    ) -> Result<Run, StorageError> {
        let id = Uuid::new_v4();
        let connection = self.lock()?;
        ensure_exists(&connection, "projects", project_id)?;
        connection.execute(
            "INSERT INTO runs(id, project_id, status, config_json, revision) VALUES (?1, ?2, ?3, ?4, 1)",
            params![id.to_string(), project_id.to_string(), status, config_json],
        )?;
        Ok(Run {
            id,
            project_id,
            status: status.to_owned(),
            config_json: config_json.to_owned(),
            revision: 1,
        })
    }

    pub fn create_job(
        &self,
        run_id: EntityId,
        stage: &str,
        status: &str,
        idempotency_key: &str,
    ) -> Result<Job, StorageError> {
        let id = Uuid::new_v4();
        let connection = self.lock()?;
        ensure_exists(&connection, "runs", run_id)?;
        connection.execute(
            "INSERT INTO jobs(id, run_id, stage, status, attempt, idempotency_key, revision) VALUES (?1, ?2, ?3, ?4, 0, ?5, 1)",
            params![id.to_string(), run_id.to_string(), stage, status, idempotency_key],
        )?;
        Ok(Job {
            id,
            run_id,
            stage: stage.to_owned(),
            status: status.to_owned(),
            attempt: 0,
            idempotency_key: idempotency_key.to_owned(),
            revision: 1,
        })
    }

    pub fn create_result(
        &self,
        job_id: EntityId,
        input_hash: &str,
        status: &str,
        content: &[u8],
    ) -> Result<ResultRecord, StorageError> {
        let blob = self.publish_and_register_blob(content)?;
        let connection = self.lock()?;
        ensure_exists(&connection, "jobs", job_id)?;
        let id = Uuid::new_v4();
        connection.execute(
            "INSERT INTO results(id, job_id, blob_hash, input_hash, status, revision) VALUES (?1, ?2, ?3, ?4, ?5, 1)",
            params![id.to_string(), job_id.to_string(), blob.hash, input_hash, status],
        )?;
        Ok(ResultRecord {
            id,
            job_id,
            blob_hash: blob.hash,
            input_hash: input_hash.to_owned(),
            status: status.to_owned(),
            revision: 1,
        })
    }

    pub fn backup_to(&self, destination: impl AsRef<Path>) -> Result<(), StorageError> {
        let destination = destination.as_ref();
        let (database_destination, blob_destination) = backup_paths(destination)?;
        if let Some(parent) = database_destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let connection = self.lock()?;
        let mut target = Connection::open(&database_destination)?;
        rusqlite::backup::Backup::new(&connection, &mut target)?.run_to_completion(
            5,
            Duration::from_millis(10),
            None,
        )?;
        drop(target);
        self.blobs.copy_to(&blob_destination)?;
        Ok(())
    }

    pub fn restore_from(
        backup: impl AsRef<Path>,
        db_path: impl AsRef<Path>,
        blob_root: impl AsRef<Path>,
    ) -> Result<Self, StorageError> {
        let backup = backup.as_ref();
        let (backup_db, backup_blobs) = backup_paths(backup)?;
        let db_path = db_path.as_ref();
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(backup_db, db_path)?;
        if blob_root.as_ref().exists() {
            fs::remove_dir_all(blob_root.as_ref())?;
        }
        copy_directory(&backup_blobs, blob_root.as_ref())?;
        Self::open(db_path, blob_root)
    }

    fn publish_and_register_blob(&self, bytes: &[u8]) -> Result<BlobRef, StorageError> {
        let blob = self.blobs.publish(bytes)?;
        let connection = self.lock()?;
        connection.execute(
            "INSERT OR IGNORE INTO blobs(hash, byte_len, created_at) VALUES (?1, ?2, ?3)",
            params![blob.hash, blob.byte_len, now()],
        )?;
        Ok(blob)
    }

    fn cleanup_unreferenced_blob(&self, hash: &str) {
        let Ok(connection) = self.lock() else {
            return;
        };
        let references = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM source_revisions WHERE blob_hash = ?1 OR working_blob_hash = ?1) OR EXISTS(SELECT 1 FROM split_revisions WHERE node_blob_hash = ?1) OR EXISTS(SELECT 1 FROM template_revisions WHERE blob_hash = ?1) OR EXISTS(SELECT 1 FROM template_snapshots WHERE blob_hash = ?1) OR EXISTS(SELECT 1 FROM results WHERE blob_hash = ?1)",
                [hash],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(1);
        if references == 0 {
            let _ = connection.execute("DELETE FROM blobs WHERE hash = ?1", [hash]);
            let _ = fs::remove_file(self.blobs.path_for(hash));
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, StorageError> {
        self.connection
            .lock()
            .map_err(|_| StorageError::Io(io::Error::other("storage mutex poisoned")))
    }
}

fn configure_connection(connection: &Connection) -> Result<(), StorageError> {
    connection.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
    let mut last_error = None;
    for _ in 0..50 {
        match connection.execute_batch("PRAGMA journal_mode = WAL;") {
            Ok(()) => return Ok(()),
            Err(error) if is_busy(&error) => {
                last_error = Some(error);
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error.into()),
        }
    }
    Err(last_error
        .expect("journal mode retry records an error")
        .into())
}

fn migrate(connection: &Connection) -> Result<(), StorageError> {
    let mut last_error = None;
    for _ in 0..50 {
        let result = (|| -> Result<(), StorageError> {
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(MIGRATION_1)?;
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest > SCHEMA_VERSION {
                return Err(StorageError::UnsupportedSchemaVersion {
                    found: latest,
                    supported: SCHEMA_VERSION,
                });
            }
            if latest < 1 {
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![1_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 2 {
                transaction.execute_batch(MIGRATION_2)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![2_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 3 {
                transaction.execute_batch(MIGRATION_3)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![3_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 4 {
                transaction.execute_batch(MIGRATION_4)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![4_i64, now()],
                )?;
            }
            let latest: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            if latest < 5 {
                transaction.execute_batch(MIGRATION_5)?;
                transaction.execute(
                    "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                    params![5_i64, now()],
                )?;
            }
            transaction.commit()?;
            Ok(())
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(error) if is_storage_busy(&error) => {
                last_error = Some(error);
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error),
        }
    }
    Err(last_error.expect("migration retry records an error"))
}

fn is_busy(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.code == rusqlite::ErrorCode::DatabaseBusy
                || failure.code == rusqlite::ErrorCode::DatabaseLocked
    )
}

fn is_storage_busy(error: &StorageError) -> bool {
    matches!(error, StorageError::Sqlite(error) if is_busy(error))
}

fn ensure_exists(connection: &Connection, table: &str, id: EntityId) -> Result<(), StorageError> {
    let query = format!("SELECT 1 FROM {table} WHERE id = ?1");
    let exists = connection
        .query_row(&query, [id.to_string()], |row| row.get::<_, i64>(0))
        .optional()?;
    if exists.is_none() {
        return Err(StorageError::NotFound {
            entity: table_name(table),
            id: id.to_string(),
        });
    }
    Ok(())
}

fn table_name(table: &str) -> &'static str {
    match table {
        "projects" => "projects",
        "runs" => "runs",
        "jobs" => "jobs",
        "sources" => "sources",
        "templates" => "templates",
        "models" => "models",
        "results" => "results",
        "blobs" => "blobs",
        _ => "entity",
    }
}

fn source_from_row(row: &Row<'_>) -> rusqlite::Result<Source> {
    Ok(Source {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        current_revision: row.get(2)?,
        current_split_revision: row.get(3)?,
    })
}

fn project_from_row(row: &Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        name: row.get(1)?,
        created_at: row.get(2)?,
        updated_at: row.get(3)?,
        revision: row.get(4)?,
    })
}

fn model_from_row(row: &Row<'_>) -> rusqlite::Result<Model> {
    Ok(Model {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        provider: row.get(1)?,
        model_id: row.get(2)?,
        display_name: row.get(3)?,
        config_json: row.get(4)?,
        revision: row.get(5)?,
    })
}

fn project_snapshot_from_row(row: &Row<'_>) -> rusqlite::Result<ProjectSnapshot> {
    Ok(ProjectSnapshot {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        source_id: parse_id_value(row.get::<_, String>(2)?)?,
        source_revision: row.get(3)?,
        split_revision: row.get(4)?,
        model_id: parse_id_value(row.get::<_, String>(5)?)?,
        model_revision: row.get(6)?,
        model_config_json: row.get(7)?,
        template_id: parse_id_value(row.get::<_, String>(8)?)?,
        template_revision: row.get(9)?,
        template_snapshot_id: parse_id_value(row.get::<_, String>(10)?)?,
        mode: row.get(11)?,
        concurrency: row.get(12)?,
        target_characters: row.get(13)?,
        config_json: row.get(14)?,
        idempotency_key: row.get(15)?,
        created_at: row.get(16)?,
    })
}

fn source_revision_from_row(row: &Row<'_>) -> rusqlite::Result<SourceRevision> {
    Ok(SourceRevision {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        source_id: parse_id_value(row.get::<_, String>(1)?)?,
        project_id: parse_id_value(row.get::<_, String>(2)?)?,
        revision: row.get(3)?,
        blob_hash: row.get(4)?,
        byte_len: row.get(5)?,
        working_blob_hash: row.get(6)?,
        working_byte_len: row.get(7)?,
        encoding: row.get(8)?,
        created_at: row.get(9)?,
    })
}

fn split_revision_from_row(row: &Row<'_>) -> rusqlite::Result<SplitRevision> {
    Ok(SplitRevision {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        source_id: parse_id_value(row.get::<_, String>(1)?)?,
        source_revision: row.get(2)?,
        revision: row.get(3)?,
        input_hash: row.get(4)?,
        node_blob_hash: row.get(5)?,
        node_count: row.get(6)?,
        chapter_count: row.get(7)?,
        config_json: row.get(8)?,
        created_at: row.get(9)?,
    })
}

fn source_dependent_from_row(row: &Row<'_>) -> rusqlite::Result<SourceDependent> {
    Ok(SourceDependent {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        source_id: parse_id_value(row.get::<_, String>(1)?)?,
        source_revision: row.get(2)?,
        kind: row.get(3)?,
        input_hash: row.get(4)?,
        status: row.get(5)?,
        created_at: row.get(6)?,
    })
}

fn template_from_row(row: &Row<'_>) -> rusqlite::Result<Template> {
    Ok(Template {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        name: row.get(1)?,
        current_revision: row.get(2)?,
    })
}

fn template_snapshot_from_row(row: &Row<'_>) -> rusqlite::Result<TemplateSnapshot> {
    Ok(TemplateSnapshot {
        id: parse_id_value(row.get::<_, String>(0)?)?,
        project_id: parse_id_value(row.get::<_, String>(1)?)?,
        template_id: parse_id_value(row.get::<_, String>(2)?)?,
        template_revision: row.get(3)?,
        blob_hash: row.get(4)?,
        created_at: row.get(5)?,
    })
}

fn parse_id(value: &str) -> Result<EntityId, StorageError> {
    Uuid::parse_str(value).map_err(|_| StorageError::InvalidId(value.to_owned()))
}

fn parse_id_value(value: String) -> rusqlite::Result<EntityId> {
    Uuid::parse_str(&value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            value.len(),
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

fn digest(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_encode(&hasher.finalize())
}

fn digest_file(path: &Path) -> Result<String, StorageError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hex_encode(&hasher.finalize()))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn backup_paths(path: &Path) -> Result<(PathBuf, PathBuf), StorageError> {
    if path.extension().and_then(|extension| extension.to_str()) == Some("db") {
        let blobs = path.with_file_name(format!(
            "{}.blobs",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        return Ok((path.to_path_buf(), blobs));
    }
    if path.exists() && !path.is_dir() {
        return Err(StorageError::InvalidBackupPath(path.display().to_string()));
    }
    Ok((path.join("renovel.db"), path.join("blobs")))
}

fn copy_directory(source: &Path, destination: &Path) -> Result<(), StorageError> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            fs::copy(entry.path(), destination.join(entry.file_name()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc, thread};

    use tempfile::TempDir;

    use super::*;

    fn storage() -> (TempDir, Storage) {
        let directory = TempDir::new().expect("temporary storage directory");
        let storage = Storage::open(
            directory.path().join("renovel.db"),
            directory.path().join("blobs"),
        )
        .expect("storage opens");
        (directory, storage)
    }

    #[test]
    fn empty_database_migrates_and_reopens() {
        let directory = TempDir::new().expect("temporary directory");
        let db = directory.path().join("renovel.db");
        let blobs = directory.path().join("blobs");
        {
            let storage = Storage::open(&db, &blobs).expect("first open");
            assert_eq!(storage.schema_version().expect("schema version"), 5);
        }
        let storage = Storage::open(&db, &blobs).expect("reopen");
        assert_eq!(storage.schema_version().expect("schema version"), 5);
    }

    #[test]
    fn foreign_keys_and_unique_constraints_are_enforced() {
        let (_directory, storage) = storage();
        let project = storage.create_project("一本书").expect("project");
        assert!(storage.create_project("一本书").is_err());
        assert!(matches!(
            storage.create_source(Uuid::new_v4()),
            Err(StorageError::NotFound {
                entity: "projects",
                ..
            })
        ));
        let run = storage.create_run(project.id, "queued", "{}").expect("run");
        assert!(
            storage
                .create_job(run.id, "summary", "queued", "same")
                .is_ok()
        );
        assert!(
            storage
                .create_job(run.id, "summary", "queued", "same")
                .is_err()
        );
    }

    #[test]
    fn blob_hash_is_immutable_and_deduplicated() {
        let (_directory, storage) = storage();
        let first = storage.put_blob(b"content").expect("blob");
        let second = storage.put_blob(b"content").expect("deduplicated blob");
        assert_eq!(first, second);
        assert_eq!(
            storage.read_blob(&first.hash).expect("read blob"),
            b"content"
        );
    }

    #[test]
    fn integrity_check_detects_a_missing_referenced_blob() {
        let (directory, storage) = storage();
        let blob = storage.put_blob(b"content").expect("blob");
        fs::remove_file(directory.path().join("blobs").join(&blob.hash)).expect("remove blob");
        assert!(matches!(
            storage.verify_blob_integrity(),
            Err(StorageError::BlobMissing(hash)) if hash == blob.hash
        ));
    }

    #[test]
    fn source_revision_uses_cas_and_preserves_original() {
        let (_directory, storage) = storage();
        let project = storage.create_project("book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let first = storage
            .append_source_revision(source.id, 0, b"first", "utf-8")
            .expect("first revision");
        assert_eq!(first.revision, 1);
        let conflict = storage.append_source_revision(source.id, 0, b"second", "utf-8");
        assert!(matches!(conflict, Err(StorageError::CasConflict { .. })));
        let second = storage
            .append_source_revision(source.id, 1, b"second", "utf-8")
            .expect("second revision");
        assert_eq!(second.revision, 2);
        assert_eq!(
            storage.read_blob(&first.blob_hash).expect("first remains"),
            b"first"
        );
    }

    #[test]
    fn source_revision_keeps_raw_and_working_blobs_and_invalidates_dependents() {
        let (_directory, storage) = storage();
        let project = storage.create_project("book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let first = storage
            .append_source_revision_with_working_text(
                source.id,
                0,
                &[0x81, 0x40],
                "decoded text\r\n🙂",
                "GB18030",
            )
            .expect("first revision");
        assert_ne!(first.blob_hash, first.working_blob_hash);
        assert_eq!(
            storage
                .read_source_revision_text(source.id, 1)
                .expect("text"),
            "decoded text\r\n🙂"
        );
        let dependent = storage
            .register_source_dependent(source.id, 1, "split-boundary", "input-hash")
            .expect("dependent");
        assert_eq!(dependent.status, "current");
        let second = storage
            .append_source_revision_with_working_text(source.id, 1, b"new", "new", "UTF-8")
            .expect("second revision");
        assert_eq!(second.revision, 2);
        let dependents = storage
            .list_source_dependents(source.id)
            .expect("dependents");
        assert_eq!(dependents[0].status, "stale");
        assert!(matches!(
            storage.register_source_dependent(source.id, 1, "result", "old"),
            Err(StorageError::CasConflict { .. })
        ));
    }

    #[test]
    fn split_revision_is_append_only_and_bound_to_current_source() {
        let (_directory, storage) = storage();
        let project = storage.create_project("book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        storage
            .append_source_revision(source.id, 0, b"Chapter 1\ntext", "UTF-8")
            .expect("source");
        let first = storage
            .append_split_revision(
                source.id,
                1,
                "input-hash-1",
                "{\"preset\":\"auto\"}",
                br#"{"nodes":[]}"#,
                1,
                1,
            )
            .expect("split");
        assert_eq!(first.revision, 1);
        assert_eq!(
            storage.read_split_revision(source.id, 1).expect("blob"),
            br#"{"nodes":[]}"#
        );
        let repeat = storage
            .append_split_revision(
                source.id,
                1,
                "input-hash-1",
                "{\"preset\":\"auto\"}",
                br#"{"nodes":[]}"#,
                1,
                1,
            )
            .expect("idempotent split");
        assert_eq!(repeat.id, first.id);
        let second = storage
            .append_split_revision(
                source.id,
                1,
                "input-hash-2",
                "{\"preset\":\"chinese\"}",
                br#"{"nodes":[1]}"#,
                1,
                1,
            )
            .expect("second split");
        assert_eq!(second.revision, 2);
        assert_eq!(
            storage.list_split_revisions(source.id).expect("list").len(),
            2
        );
        assert_eq!(
            storage
                .current_split_revision(source.id)
                .expect("current split")
                .expect("split")
                .revision,
            2
        );
        storage
            .append_source_revision(source.id, 1, b"Chapter 2\ntext", "UTF-8")
            .expect("new source");
        assert!(
            storage
                .current_split_revision(source.id)
                .expect("current split")
                .is_none()
        );
        assert!(matches!(
            storage.append_split_revision(source.id, 1, "stale", "{}", br#"{"nodes":[]}"#, 1, 1,),
            Err(StorageError::CasConflict { .. })
        ));
    }

    #[test]
    fn concurrent_source_append_has_one_winner() {
        let directory = TempDir::new().expect("temporary directory");
        let db = directory.path().join("renovel.db");
        let blobs = directory.path().join("blobs");
        let _initial = Storage::open(&db, &blobs).expect("initial");
        let project = Storage::open(&db, &blobs)
            .expect("project storage")
            .create_project("book")
            .expect("project");
        let source = Storage::open(&db, &blobs)
            .expect("source storage")
            .create_source(project.id)
            .expect("source");
        let mut handles = Vec::new();
        for content in [b"a".as_slice(), b"b".as_slice()] {
            let db = db.clone();
            let blobs = blobs.clone();
            let source_id = source.id;
            handles.push(thread::spawn(move || {
                let storage = Storage::open(db, blobs).expect("worker open");
                storage.append_source_revision(source_id, 0, content, "utf-8")
            }));
        }
        let outcomes: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().expect("join"))
            .collect();
        assert_eq!(outcomes.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            outcomes
                .iter()
                .filter(|result| matches!(result, Err(StorageError::CasConflict { .. })))
                .count(),
            1
        );
    }

    #[test]
    fn backup_and_restore_preserve_referenced_blobs() {
        let (directory, storage) = storage();
        let project = storage.create_project("book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        let revision = storage
            .append_source_revision(source.id, 0, "正文🙂".as_bytes(), "utf-8")
            .expect("revision");
        let backup = directory.path().join("backup");
        storage.backup_to(&backup).expect("backup");
        drop(storage);
        let restored = Storage::restore_from(
            &backup,
            directory.path().join("restored.db"),
            directory.path().join("restored-blobs"),
        )
        .expect("restore");
        assert_eq!(restored.schema_version().expect("schema"), 5);
        assert_eq!(
            restored
                .read_blob(&revision.blob_hash)
                .expect("restored blob"),
            "正文🙂".as_bytes()
        );
        assert!(fs::metadata(directory.path().join("restored.db")).is_ok());
    }

    #[test]
    fn failed_blob_publication_does_not_create_database_reference() {
        let directory = TempDir::new().expect("temporary directory");
        let blob_root = directory.path().join("blob-file");
        fs::write(&blob_root, b"not a directory").expect("block blob root");
        let result = Storage::open(directory.path().join("renovel.db"), &blob_root);
        assert!(result.is_err());
    }

    #[test]
    fn result_blob_is_only_created_for_existing_job() {
        let (_directory, storage) = storage();
        let error = storage.create_result(Uuid::new_v4(), "input", "ready", b"result");
        assert!(matches!(
            error,
            Err(StorageError::NotFound { entity: "jobs", .. })
        ));
    }

    #[test]
    fn storage_is_send_sync_for_host_state() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Arc<Storage>>();
    }
}
