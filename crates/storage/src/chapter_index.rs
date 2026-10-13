//! Disposable, hash-bound projections of immutable split documents.
//! These files are derived caches, not revisions: deletion or sync import can
//! always rebuild them from the original split blob without changing its hash.
use super::{BlobStore, Storage, StorageError, digest};
use serde::{Deserialize, Serialize};
use std::{fs, io, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SplitChapterIndex {
    pub id: String,
    pub order: usize,
    pub title: Option<String>,
    pub word_count: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub source_hash: String,
}

#[derive(Deserialize)]
struct Document {
    nodes: Vec<Node>,
}
#[derive(Deserialize)]
struct Node {
    kind: String,
    title: Option<String>,
    text: String,
    chapter_index: Option<usize>,
    byte_start: usize,
    byte_end: usize,
}

fn invalid(error: impl std::fmt::Display) -> StorageError {
    StorageError::Io(io::Error::new(
        io::ErrorKind::InvalidData,
        error.to_string(),
    ))
}

impl Storage {
    pub fn split_chapter_index(
        &self,
        split_hash: &str,
    ) -> Result<Arc<Vec<SplitChapterIndex>>, StorageError> {
        // A single builder prevents concurrent cold reads from parsing the same
        // novel or publishing duplicate derived files. This never holds a DB lock.
        let mut cache = self
            .chapter_indexes
            .lock()
            .map_err(|_| invalid("chapter index mutex poisoned"))?;
        if let Some(position) = cache.iter().position(|(hash, _)| hash == split_hash) {
            let entry = cache.remove(position).expect("existing cache entry");
            let result = Arc::clone(&entry.1);
            cache.push_back(entry);
            return Ok(result);
        }
        let derived = BlobStore::new(self.blobs.root.join(".chapter-index-v1"))?;
        // Hashes originate in the database; validate before using as a filename.
        if split_hash.len() != 64 || !split_hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(invalid("invalid split hash"));
        }
        let manifest = derived.root.join(format!("{split_hash}.json"));
        let saved = fs::read(&manifest)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<SplitChapterIndex>>(&bytes).ok());
        let chapters = match saved.filter(|rows| {
            rows.iter().all(|row| {
                row.source_hash.len() == 64
                    && row.source_hash.bytes().all(|c| c.is_ascii_hexdigit())
                    && derived.path_for(&row.source_hash).is_file()
            })
        }) {
            Some(rows) => rows,
            None => {
                let bytes = self.read_blob(split_hash)?;
                let document: Document = serde_json::from_slice(&bytes).map_err(invalid)?;
                let mut rows = Vec::new();
                for (index, node) in document
                    .nodes
                    .into_iter()
                    .enumerate()
                    .filter(|(_, node)| node.kind == "chapter")
                {
                    let blob = derived.publish(node.text.as_bytes())?;
                    let order = node.chapter_index.unwrap_or(index);
                    rows.push(SplitChapterIndex {
                        id: format!("chapter-{order}"),
                        order,
                        title: node.title,
                        word_count: node
                            .text
                            .graphemes(true)
                            .filter(|g| !g.chars().all(char::is_whitespace))
                            .count(),
                        byte_start: node.byte_start,
                        byte_end: node.byte_end,
                        source_hash: blob.hash,
                    });
                }
                let bytes = serde_json::to_vec(&rows).map_err(invalid)?;
                let temporary = derived.root.join(format!("{}.tmp", uuid::Uuid::new_v4()));
                fs::write(&temporary, bytes)?;
                // Another process may have published the same immutable index.
                if let Err(error) = fs::rename(&temporary, &manifest) {
                    let _ = fs::remove_file(&temporary);
                    if !manifest.is_file() {
                        return Err(error.into());
                    }
                }
                rows
            }
        };
        let chapters = Arc::new(chapters);
        let footprint = |rows: &Vec<SplitChapterIndex>| {
            rows.iter()
                .map(|row| {
                    std::mem::size_of::<SplitChapterIndex>()
                        + row.id.len()
                        + row.source_hash.len()
                        + row.title.as_ref().map_or(0, String::len)
                })
                .sum::<usize>()
        };
        let size = footprint(&chapters);
        if size <= 8 * 1024 * 1024 {
            while !cache.is_empty()
                && (cache.len() >= 16
                    || cache.iter().map(|(_, rows)| footprint(rows)).sum::<usize>() + size
                        > 8 * 1024 * 1024)
            {
                cache.pop_front();
            }
            cache.push_back((split_hash.to_owned(), Arc::clone(&chapters)));
        }
        Ok(chapters)
    }

    pub fn read_split_chapter_text(
        &self,
        chapter: &SplitChapterIndex,
    ) -> Result<String, StorageError> {
        let derived = BlobStore::new(self.blobs.root.join(".chapter-index-v1"))?;
        let bytes = derived.read(&chapter.source_hash)?;
        debug_assert_eq!(digest(&bytes), chapter.source_hash);
        String::from_utf8(bytes).map_err(invalid)
    }
}
