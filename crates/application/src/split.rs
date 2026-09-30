use std::sync::Arc;

use renovel_domain::{EntityId, SplitRevision};
use renovel_storage::{Storage, StorageError};
use renovel_text::split::{
    SplitDocument, SplitError, SplitOptions, SplitPreview, preview_with_cancellation,
};
use serde::Serialize;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Error)]
pub enum SplitServiceError {
    #[error("split operation was cancelled")]
    Cancelled,
    #[error("source revision is not available: {0}")]
    Storage(#[from] StorageError),
    #[error("chapter split failed: {0}")]
    Split(#[from] SplitError),
    #[error("split preview does not match the current source revision")]
    PreviewStale,
    #[error("split revision serialization failed: {0}")]
    Serialization(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct SavedSplit {
    pub split_revision: SplitRevision,
    pub document: SplitDocument,
}

#[derive(Clone)]
pub struct SplitService {
    storage: Arc<Storage>,
    maximum_bytes: usize,
}

impl std::fmt::Debug for SplitService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SplitService")
            .field("maximum_bytes", &self.maximum_bytes)
            .finish_non_exhaustive()
    }
}

impl SplitService {
    pub fn new(storage: Arc<Storage>) -> Self {
        Self {
            storage,
            maximum_bytes: renovel_text::split::DEFAULT_MAX_SPLIT_BYTES,
        }
    }

    pub fn with_maximum_bytes(storage: Arc<Storage>, maximum_bytes: usize) -> Self {
        Self {
            storage,
            maximum_bytes,
        }
    }

    pub fn preview(
        &self,
        source_id: EntityId,
        source_revision: i64,
        mut options: SplitOptions,
        cancellation: &CancellationToken,
    ) -> Result<SplitPreview, SplitServiceError> {
        check_cancelled(cancellation)?;
        options.max_input_bytes = options.max_input_bytes.min(self.maximum_bytes);
        let text = self
            .storage
            .read_source_revision_text(source_id, source_revision)?;
        check_cancelled(cancellation)?;
        let preview = preview_with_cancellation(&text, &options, || cancellation.is_cancelled())?;
        check_cancelled(cancellation)?;
        Ok(preview)
    }

    /// Persist exactly the preview a caller confirmed.  The source is read
    /// again and its hash is checked before publication so a replacement file
    /// can never receive boundaries from the old revision.
    pub fn save_confirmed(
        &self,
        source_id: EntityId,
        source_revision: i64,
        options: &SplitOptions,
        preview: SplitPreview,
        cancellation: &CancellationToken,
    ) -> Result<SavedSplit, SplitServiceError> {
        check_cancelled(cancellation)?;
        let mut normalized_options = options.clone();
        normalized_options.max_input_bytes =
            normalized_options.max_input_bytes.min(self.maximum_bytes);
        if preview.options != normalized_options {
            return Err(SplitServiceError::PreviewStale);
        }
        let text = self
            .storage
            .read_source_revision_text(source_id, source_revision)?;
        if preview.input_hash != sha256(text.as_bytes())
            || preview.input_byte_len != text.len()
            || preview.reconstruct() != text
        {
            return Err(SplitServiceError::PreviewStale);
        }
        check_cancelled(cancellation)?;
        let document = preview.confirm()?;
        let node_json = document
            .node_json()
            .map_err(|error| SplitServiceError::Serialization(error.to_string()))?;
        let config_json = serde_json::to_string(&normalized_options)
            .map_err(|error| SplitServiceError::Serialization(error.to_string()))?;
        let split_revision = self.storage.append_split_revision(
            source_id,
            source_revision,
            &document.input_hash,
            &config_json,
            &node_json,
            document.nodes.len() as i64,
            document.chapter_count as i64,
        )?;
        self.storage.register_source_dependent(
            source_id,
            source_revision,
            "split-boundary",
            &document.input_hash,
        )?;
        Ok(SavedSplit {
            split_revision,
            document,
        })
    }
}

fn check_cancelled(cancellation: &CancellationToken) -> Result<(), SplitServiceError> {
    if cancellation.is_cancelled() {
        Err(SplitServiceError::Cancelled)
    } else {
        Ok(())
    }
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use renovel_domain::EntityId;

    fn setup() -> (TempDir, Arc<Storage>, EntityId, EntityId) {
        let directory = TempDir::new().expect("directory");
        let storage = Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("book").expect("project");
        let source = storage.create_source(project.id).expect("source");
        storage
            .append_source_revision(
                source.id,
                0,
                "前言\n第一章\n正文\n第二章\n结尾".as_bytes(),
                "UTF-8",
            )
            .expect("source revision");
        (directory, storage, source.id, project.id)
    }

    #[test]
    fn preview_and_saved_revision_use_identical_nodes() {
        let (_directory, storage, source_id, _project_id) = setup();
        let service = SplitService::new(Arc::clone(&storage));
        let options = SplitOptions::default();
        let preview = service
            .preview(source_id, 1, options.clone(), &CancellationToken::new())
            .expect("preview");
        let saved = service
            .save_confirmed(
                source_id,
                1,
                &options,
                preview.clone(),
                &CancellationToken::new(),
            )
            .expect("save");
        assert_eq!(saved.document.nodes, preview.nodes);
        assert_eq!(
            saved.document.reconstruct(),
            "前言\n第一章\n正文\n第二章\n结尾"
        );
        assert_eq!(
            storage.list_split_revisions(source_id).expect("list").len(),
            1
        );
    }

    #[test]
    fn stale_preview_is_rejected_after_source_replacement() {
        let (_directory, storage, source_id, _project_id) = setup();
        let service = SplitService::new(Arc::clone(&storage));
        let options = SplitOptions::default();
        let preview = service
            .preview(source_id, 1, options.clone(), &CancellationToken::new())
            .expect("preview");
        storage
            .append_source_revision(source_id, 1, b"Chapter 1\nnew", "UTF-8")
            .expect("replace");
        assert!(matches!(
            service.save_confirmed(source_id, 1, &options, preview, &CancellationToken::new(),),
            Err(SplitServiceError::Storage(StorageError::CasConflict { .. }))
                | Err(SplitServiceError::PreviewStale)
        ));
    }

    #[test]
    fn cancellation_happens_before_read_or_publish() {
        let (_directory, storage, source_id, _project_id) = setup();
        let service = SplitService::new(storage);
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(matches!(
            service.preview(source_id, 1, SplitOptions::default(), &cancelled),
            Err(SplitServiceError::Cancelled)
        ));
    }
}
