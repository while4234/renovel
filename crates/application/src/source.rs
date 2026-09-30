use std::{path::Path, sync::Arc};

use renovel_domain::{EntityId, SourceRevision};
use renovel_storage::{Storage, StorageError};
use renovel_text::{
    DEFAULT_MAX_INPUT_BYTES, DecodeError, DecodePreview, DecodedText, EncodingKind,
};
use serde::Serialize;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum InputOrigin {
    BrowserUpload,
    NativeFilePicker,
    MobileDocumentPicker,
}

#[derive(Debug, Clone, Serialize)]
pub struct InputFile {
    pub display_name: String,
    pub bytes: Vec<u8>,
    pub origin: InputOrigin,
}

#[derive(Debug, Clone, Serialize)]
pub struct InputFileRequest {
    pub display_name: String,
    pub bytes: Vec<u8>,
    pub origin: InputOrigin,
}

/// Host boundaries implement this port to turn a picker/drop/upload result
/// into owned bytes.  The resulting source revision never stores a URI or a
/// path, so a temporary browser/content URI is not treated as durable input.
pub trait InputFilePort: Send + Sync {
    fn acquire(&self, request: InputFileRequest) -> Result<InputFile, InputFileError>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct OwnedBytesInputFilePort;

impl InputFilePort for OwnedBytesInputFilePort {
    fn acquire(&self, request: InputFileRequest) -> Result<InputFile, InputFileError> {
        let display_name = request.display_name.trim().to_owned();
        if display_name.is_empty() {
            return Err(InputFileError::MissingName);
        }
        Ok(InputFile {
            display_name,
            bytes: request.bytes,
            origin: request.origin,
        })
    }
}

/// Native picker adapter. It reads the path only for the duration of the
/// request and stores no path in the resulting [`InputFile`].
#[derive(Debug, Default, Clone, Copy)]
pub struct NativeInputFilePort;

impl NativeInputFilePort {
    pub fn acquire_path(&self, path: &Path) -> Result<InputFile, InputFileError> {
        let display_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(InputFileError::MissingName)?
            .to_owned();
        let bytes = std::fs::read(path).map_err(InputFileError::Read)?;
        OwnedBytesInputFilePort.acquire(InputFileRequest {
            display_name,
            bytes,
            origin: InputOrigin::NativeFilePicker,
        })
    }
}

#[derive(Debug, Error)]
pub enum InputFileError {
    #[error("input file name is empty or is not valid UTF-8")]
    MissingName,
    #[error("failed to read selected input file: {0}")]
    Read(#[source] std::io::Error),
}

#[derive(Debug, Error)]
pub enum SourceIngestionError {
    #[error("input file was cancelled")]
    Cancelled,
    #[error("input file name is empty")]
    MissingName,
    #[error("TXT decoding failed: {0}")]
    Decode(#[from] DecodeError),
    #[error("source storage failed: {0}")]
    Storage(#[from] StorageError),
}

#[derive(Debug, Clone, Serialize)]
pub struct IngestedSource {
    pub display_name: String,
    pub origin: InputOrigin,
    pub source_revision: SourceRevision,
    pub decode: DecodedText,
}

#[derive(Clone)]
pub struct SourceIngestionService {
    storage: Arc<Storage>,
    maximum_bytes: usize,
}

impl std::fmt::Debug for SourceIngestionService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SourceIngestionService")
            .field("maximum_bytes", &self.maximum_bytes)
            .finish_non_exhaustive()
    }
}

impl SourceIngestionService {
    pub fn new(storage: Arc<Storage>) -> Self {
        Self {
            storage,
            maximum_bytes: DEFAULT_MAX_INPUT_BYTES,
        }
    }

    pub fn with_maximum_bytes(storage: Arc<Storage>, maximum_bytes: usize) -> Self {
        Self {
            storage,
            maximum_bytes,
        }
    }

    pub fn inspect(
        &self,
        input: &InputFile,
        cancellation: &CancellationToken,
    ) -> Result<DecodePreview, SourceIngestionError> {
        check_cancelled(cancellation)?;
        if input.display_name.trim().is_empty() {
            return Err(SourceIngestionError::MissingName);
        }
        let preview = renovel_text::inspect(&input.bytes, self.maximum_bytes)?;
        check_cancelled(cancellation)?;
        Ok(preview)
    }

    pub fn ingest(
        &self,
        source_id: EntityId,
        expected_revision: i64,
        input: InputFile,
        encoding: Option<EncodingKind>,
        cancellation: &CancellationToken,
    ) -> Result<IngestedSource, SourceIngestionError> {
        check_cancelled(cancellation)?;
        if input.display_name.trim().is_empty() {
            return Err(SourceIngestionError::MissingName);
        }
        let decoded = renovel_text::decode(&input.bytes, encoding, self.maximum_bytes)?;
        check_cancelled(cancellation)?;
        let source_revision = self.storage.append_source_revision_with_working_text(
            source_id,
            expected_revision,
            &input.bytes,
            &decoded.working_text,
            decoded.encoding.label(),
        )?;
        Ok(IngestedSource {
            display_name: input.display_name,
            origin: input.origin,
            source_revision,
            decode: decoded,
        })
    }
}

fn check_cancelled(cancellation: &CancellationToken) -> Result<(), SourceIngestionError> {
    if cancellation.is_cancelled() {
        Err(SourceIngestionError::Cancelled)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn native_and_upload_ports_produce_the_same_owned_boundary() {
        let upload = OwnedBytesInputFilePort
            .acquire(InputFileRequest {
                display_name: "book.txt".to_owned(),
                bytes: b"a\r\n\xF0\x9F\x99\x82".to_vec(),
                origin: InputOrigin::BrowserUpload,
            })
            .expect("upload");
        let directory = TempDir::new().expect("directory");
        let path = directory.path().join("book.txt");
        std::fs::write(&path, &upload.bytes).expect("write");
        let native = NativeInputFilePort.acquire_path(&path).expect("native");
        assert_eq!(upload.bytes, native.bytes);
        assert_eq!(native.display_name, "book.txt");
    }

    #[test]
    fn cancelled_preview_and_ingest_publish_no_source_revision() {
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
        let input = OwnedBytesInputFilePort
            .acquire(InputFileRequest {
                display_name: "book.txt".to_owned(),
                bytes: b"text".to_vec(),
                origin: InputOrigin::BrowserUpload,
            })
            .expect("input");
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        let service = SourceIngestionService::new(Arc::clone(&storage));
        assert!(matches!(
            service.inspect(&input, &cancelled),
            Err(SourceIngestionError::Cancelled)
        ));
        assert!(matches!(
            service.ingest(source.id, 0, input, None, &cancelled),
            Err(SourceIngestionError::Cancelled)
        ));
        assert_eq!(
            storage
                .get_source(source.id)
                .expect("source")
                .current_revision,
            0
        );
    }
}
