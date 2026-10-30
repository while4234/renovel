//! Immutable partial export planning and artifact generation.
//!
//! Export reads source, split, summary, and rewrite revisions once to create
//! an [`ExportSnapshot`]. Every preview and artifact is then rendered from
//! that value, which keeps a late rewrite or summary response out of an
//! export already in progress.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use renovel_domain::{
    EntityId, ExportChapterSnapshot, ExportChapterSource, ExportFileManifest, ExportImagePlacement,
    ExportManifest, ExportSnapshot, ExportSnapshotRecord, ExportStatistics, IllustratedBlock,
};
use renovel_storage::{Storage, StorageError};
use renovel_text::{DocumentNode, DocumentNodeKind, SplitDocument};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

use crate::rewrite_quality::{QUALITY_METRIC_VERSION, count_graphemes_non_whitespace};

const FULL_MODE: &str = "full_with_original_fallback";
const SELECTED_MODE: &str = "selected";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExportMode {
    #[default]
    FullWithOriginalFallback,
    Selected,
}

impl ExportMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FullWithOriginalFallback => FULL_MODE,
            Self::Selected => SELECTED_MODE,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExportDestination {
    #[default]
    BrowserDownload,
    NativeDirectory {
        path: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExportConflictPolicy {
    #[default]
    Fail,
    Increment,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    pub project_id: EntityId,
    pub source_id: EntityId,
    pub source_revision: i64,
    pub split_revision: i64,
    #[serde(default)]
    pub mode: ExportMode,
    #[serde(default)]
    pub chapter_ids: Vec<String>,
    #[serde(default)]
    pub include_short_candidates: bool,
    #[serde(default = "default_true")]
    pub merged_txt: bool,
    #[serde(default)]
    pub merged_epub: bool,
    #[serde(default)]
    pub chapters_zip: bool,
    #[serde(default)]
    pub summary_markdown: bool,
    #[serde(default)]
    pub summary_json: bool,
    #[serde(default = "default_filename_stem")]
    pub filename_stem: String,
    #[serde(default)]
    pub destination: ExportDestination,
    #[serde(default)]
    pub conflict_policy: ExportConflictPolicy,
}

fn default_true() -> bool {
    true
}

fn default_filename_stem() -> String {
    "renovel-export".to_owned()
}

impl Default for ExportRequest {
    fn default() -> Self {
        Self {
            project_id: EntityId::nil(),
            source_id: EntityId::nil(),
            source_revision: 0,
            split_revision: 0,
            mode: ExportMode::FullWithOriginalFallback,
            chapter_ids: Vec::new(),
            include_short_candidates: false,
            merged_txt: true,
            merged_epub: false,
            chapters_zip: false,
            summary_markdown: false,
            summary_json: false,
            filename_stem: default_filename_stem(),
            destination: ExportDestination::BrowserDownload,
            conflict_policy: ExportConflictPolicy::Fail,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPreview {
    pub snapshot: ExportSnapshot,
    pub manifest: ExportManifest,
    pub destination_notice: String,
}

/// Counts for the merge screen, without transferring a novel or rendering files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOverview {
    pub rewritten: usize,
    pub original: usize,
    pub total: usize,
    pub original_count: usize,
    pub output_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportArtifact {
    pub filename: String,
    pub format: String,
    pub byte_len: usize,
    pub sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<u8>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub snapshot: ExportSnapshot,
    pub manifest: ExportManifest,
    pub artifacts: Vec<ExportArtifact>,
    pub destination_notice: String,
}

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("export storage is unavailable: {0}")]
    Storage(#[from] StorageError),
    #[error("export request is invalid: {0}")]
    InvalidRequest(String),
    #[error("no chapters are available for export")]
    NoChapters,
    #[error("selected chapter is stale or missing: {0}")]
    StaleSelection(String),
    #[error("split revision is invalid: {0}")]
    InvalidSplit(String),
    #[error("export snapshot serialization failed: {0}")]
    Serialization(String),
    #[error("export was cancelled before a directory was selected")]
    DirectoryCancelled,
    #[error("export destination is unsafe: {0}")]
    UnsafeDestination(String),
    #[error("export filename already exists: {0}")]
    NameCollision(String),
    #[error("export destination is not writable: {0}")]
    DestinationPermission(String),
    #[error("export destination is full: {0}")]
    DiskFull(String),
    #[error("export file write failed: {0}")]
    Write(String),
}

#[derive(Clone)]
pub struct ExportService {
    storage: std::sync::Arc<Storage>,
}

impl ExportService {
    pub fn new(storage: std::sync::Arc<Storage>) -> Self {
        Self { storage }
    }

    pub fn storage(&self) -> &std::sync::Arc<Storage> {
        &self.storage
    }

    pub fn preview(&self, request: &ExportRequest) -> Result<ExportPreview, ExportError> {
        let snapshot = self.build_snapshot(request)?;
        let (manifest, _) = render_manifest(&snapshot, request, &self.storage)?;
        Ok(ExportPreview {
            snapshot,
            manifest,
            destination_notice: destination_notice(&request.destination),
        })
    }

    pub fn overview(&self, request: &ExportRequest) -> Result<ExportOverview, ExportError> {
        let snapshot = self.build_snapshot(request)?;
        let statistics = statistics(&snapshot);
        let rewritten = snapshot
            .chapters
            .iter()
            .filter(|chapter| chapter.source == ExportChapterSource::Rewrite)
            .count();
        Ok(ExportOverview {
            rewritten,
            original: snapshot.chapters.len() - rewritten,
            total: snapshot.chapters.len(),
            original_count: statistics.same_scope_original_count,
            output_count: statistics.output_count,
        })
    }

    pub fn export(&self, request: &ExportRequest) -> Result<ExportResult, ExportError> {
        let snapshot = self.build_snapshot(request)?;
        let snapshot_json = serde_json::to_string(&snapshot)
            .map_err(|error| ExportError::Serialization(error.to_string()))?;
        let persisted = self
            .storage
            .append_export_snapshot(&snapshot, &snapshot_json)?;
        debug_assert_eq!(persisted.snapshot_hash, snapshot.snapshot_hash);
        self.render_snapshot_value(snapshot, request)
    }

    /// Render a previously persisted snapshot with a different set of output
    /// formats. The source decisions and text remain the stored immutable
    /// value, so late task completion cannot alter the result.
    pub fn export_snapshot(
        &self,
        snapshot_id: EntityId,
        request: &ExportRequest,
    ) -> Result<ExportResult, ExportError> {
        let snapshot = self.get_snapshot(snapshot_id)?;
        if request.project_id != snapshot.project_id
            || request.source_id != snapshot.source_id
            || request.source_revision != snapshot.source_revision
            || request.split_revision != snapshot.split_revision
            || request.mode.as_str() != snapshot.mode
        {
            return Err(ExportError::StaleSelection(
                "request does not match the frozen export snapshot".to_owned(),
            ));
        }
        validate_request(request)?;
        self.render_snapshot_value(snapshot, request)
    }

    fn render_snapshot_value(
        &self,
        snapshot: ExportSnapshot,
        request: &ExportRequest,
    ) -> Result<ExportResult, ExportError> {
        let (mut manifest, content) = render_manifest(&snapshot, request, &self.storage)?;
        let artifacts = match &request.destination {
            ExportDestination::BrowserDownload => content
                .into_iter()
                .map(|(manifest_file, bytes)| ExportArtifact {
                    filename: manifest_file.filename,
                    format: manifest_file.format,
                    byte_len: manifest_file.byte_len,
                    sha256: manifest_file.sha256,
                    content: Some(bytes),
                    path: None,
                })
                .collect(),
            ExportDestination::NativeDirectory { path } => {
                let artifacts = write_artifacts(Path::new(path), request.conflict_policy, content)?;
                // A conflict increment changes the actual filename. Keep the
                // persisted manifest aligned with the file that was written.
                manifest.files = artifacts
                    .iter()
                    .map(|artifact| ExportFileManifest {
                        filename: artifact.filename.clone(),
                        format: artifact.format.clone(),
                        byte_len: artifact.byte_len,
                        sha256: artifact.sha256.clone(),
                    })
                    .collect();
                artifacts
            }
        };
        Ok(ExportResult {
            snapshot,
            manifest,
            artifacts,
            destination_notice: destination_notice(&request.destination),
        })
    }

    pub fn get_snapshot(&self, snapshot_id: EntityId) -> Result<ExportSnapshot, ExportError> {
        let record = self.storage.get_export_snapshot(snapshot_id)?;
        decode_snapshot_record(record)
    }

    fn build_snapshot(&self, request: &ExportRequest) -> Result<ExportSnapshot, ExportError> {
        validate_request(request)?;
        let source = self
            .storage
            .get_source(request.source_id)
            .map_err(ExportError::Storage)?;
        if source.project_id != request.project_id {
            return Err(ExportError::InvalidRequest(
                "source does not belong to project".to_owned(),
            ));
        }
        if source.current_revision != request.source_revision {
            return Err(ExportError::StaleSelection(format!(
                "source revision {} is no longer current",
                request.source_revision
            )));
        }
        if source.current_split_revision != request.split_revision {
            return Err(ExportError::StaleSelection(format!(
                "split revision {} is no longer current",
                request.split_revision
            )));
        }
        let source_revision = self
            .storage
            .get_source_revision(request.source_id, request.source_revision)?;
        let split_bytes = self
            .storage
            .read_split_revision(request.source_id, request.split_revision)?;
        let split: SplitDocument = serde_json::from_slice(&split_bytes)
            .map_err(|error| ExportError::InvalidSplit(error.to_string()))?;
        let source_text = self
            .storage
            .read_source_revision_text(request.source_id, request.source_revision)?;
        if sha256_hex(source_text.as_bytes()) != source_revision.working_blob_hash
            || split.reconstruct() != source_text
        {
            return Err(ExportError::InvalidSplit(
                "split text does not match the immutable source revision".to_owned(),
            ));
        }
        let all_chapters = split
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.kind == DocumentNodeKind::Chapter)
            .map(|(index, node)| {
                (
                    chapter_id(node, index),
                    i64::try_from(node.chapter_index.unwrap_or(index)).unwrap_or(i64::MAX),
                    node,
                )
            })
            .collect::<Vec<_>>();
        if all_chapters.is_empty() {
            return Err(ExportError::NoChapters);
        }
        let selected = selected_ids(request, &all_chapters)?;
        let mut chapters = Vec::with_capacity(all_chapters.len());
        for (id, order, node) in all_chapters.iter() {
            if request.mode == ExportMode::Selected && !selected.contains(id) {
                continue;
            }
            chapters.push(self.chapter_snapshot(
                request,
                &source_revision.working_blob_hash,
                id,
                *order,
                node,
            )?);
        }
        let full_original_text = split.reconstruct();
        let (scope_original_text, scope_output_text, images) =
            if request.mode == ExportMode::Selected {
                render_selected_scope(&split.nodes, &chapters, &selected)
            } else {
                render_full_scope(&split.nodes, &chapters)
            };
        if chapters.is_empty() || scope_output_text.is_empty() {
            return Err(ExportError::NoChapters);
        }
        let created_at = unix_now();
        let mut snapshot = ExportSnapshot {
            id: Uuid::new_v4(),
            project_id: request.project_id,
            source_id: request.source_id,
            source_revision: request.source_revision,
            split_revision: request.split_revision,
            source_hash: source_revision.working_blob_hash,
            mode: request.mode.as_str().to_owned(),
            selected_chapter_ids: selected.into_iter().collect(),
            chapters,
            full_original_text,
            scope_original_text,
            scope_output_text,
            include_short_candidates: request.include_short_candidates,
            created_at,
            snapshot_hash: String::new(),
            images,
            cover: self.storage.image_cover(request.project_id)?,
        };
        snapshot.snapshot_hash = hash_snapshot(&snapshot)?;
        Ok(snapshot)
    }

    fn chapter_snapshot(
        &self,
        request: &ExportRequest,
        source_hash: &str,
        chapter_id: &str,
        chapter_order: i64,
        node: &DocumentNode,
    ) -> Result<ExportChapterSnapshot, ExportError> {
        let original_text = node.text.clone();
        let original_hash = sha256_hex(original_text.as_bytes());
        let current = self.storage.current_rewrite_revision(
            request.source_id,
            request.source_revision,
            chapter_id,
        )?;
        let stale = if current.is_none() {
            self.storage
                .list_rewrite_revisions(request.source_id, request.source_revision, chapter_id)?
                .into_iter()
                .rev()
                .find(|revision| revision.status == "current")
        } else {
            None
        };
        let mut warning = None;
        let (source, revision_id, quality_status, status, output_text) = match current {
            Some(revision)
                if revision.source_hash == source_hash
                    && revision.split_revision == request.split_revision
                    && (is_exportable_quality(&revision.quality_status)
                        || request.include_short_candidates) =>
            {
                (
                    ExportChapterSource::Rewrite,
                    Some(revision.id),
                    revision.quality_status,
                    revision.status,
                    self.storage.read_rewrite_revision_text(revision.id)?,
                )
            }
            Some(revision) => {
                warning = Some(format!(
                    "{} 未纳入改写结果（{}），已回填原文",
                    chapter_id, revision.quality_status
                ));
                (
                    ExportChapterSource::Original,
                    None,
                    revision.quality_status,
                    "original_fallback".to_owned(),
                    original_text.clone(),
                )
            }
            None if stale.is_some() => {
                let revision = stale.expect("stale rewrite revision exists");
                warning = Some(format!(
                    "{} 的改写选择已失效（stale），已回填原文",
                    chapter_id
                ));
                (
                    ExportChapterSource::Original,
                    None,
                    revision.quality_status,
                    "stale_fallback".to_owned(),
                    original_text.clone(),
                )
            }
            None => {
                warning = Some(format!("{} 尚无可导出的改写结果，已回填原文", chapter_id));
                (
                    ExportChapterSource::Original,
                    None,
                    "not_processed".to_owned(),
                    "original_fallback".to_owned(),
                    original_text.clone(),
                )
            }
        };
        let summary = self.latest_summary(
            chapter_id,
            request.project_id,
            request.source_id,
            request.source_revision,
            request.split_revision,
            source_hash,
            &original_hash,
        )?;
        let source_binding = renovel_domain::Source {
            id: request.source_id,
            project_id: request.project_id,
            current_revision: request.source_revision,
            current_split_revision: request.split_revision,
        };
        let illustrated = crate::IllustrationService::new(self.storage.clone())
            .blocks_for_output(
                request.project_id,
                chapter_id,
                &source_binding,
                &output_text,
                revision_id,
            )
            .map_err(|error| ExportError::InvalidRequest(error.to_string()))?;
        let mut images = Vec::new();
        let mut offset = 0;
        for block in illustrated.blocks {
            match block {
                IllustratedBlock::Text { text } => offset += text.len(),
                IllustratedBlock::Image {
                    asset,
                    caption,
                    placement_id,
                } => images.push(ExportImagePlacement {
                    after_byte: offset,
                    asset,
                    caption,
                    placement_id,
                }),
            }
        }
        if !illustrated.unresolved_placement_ids.is_empty() {
            let message = format!(
                "{} 有 {} 张插图需要重新确认插入位置",
                chapter_id,
                illustrated.unresolved_placement_ids.len()
            );
            warning = Some(
                warning.map_or_else(|| message.clone(), |prior| format!("{prior}；{message}")),
            );
        }
        Ok(ExportChapterSnapshot {
            chapter_id: chapter_id.to_owned(),
            chapter_order,
            title: node.title.clone(),
            source,
            revision_id,
            quality_status,
            status,
            original_hash,
            output_hash: sha256_hex(output_text.as_bytes()),
            original_text,
            output_text,
            summary_json: summary
                .as_ref()
                .and_then(|revision| revision.summary_json.clone()),
            identification_json: summary.and_then(|revision| revision.identification_json),
            warning,
            images,
        })
    }

    fn latest_summary(
        &self,
        chapter_id: &str,
        project_id: EntityId,
        source_id: EntityId,
        source_revision: i64,
        split_revision: i64,
        source_hash: &str,
        chapter_hash: &str,
    ) -> Result<Option<renovel_domain::SummaryRevision>, ExportError> {
        let run = self
            .storage
            .list_summary_runs(project_id)?
            .into_iter()
            .rev()
            .find(|run| {
                run.source_id == source_id
                    && run.source_revision == source_revision
                    && run.split_revision == split_revision
                    && run.source_hash == source_hash
            });
        let Some(run) = run else {
            return Ok(None);
        };
        let task = self
            .storage
            .list_summary_chapters(run.id)?
            .into_iter()
            .find(|task| task.chapter_id == chapter_id);
        task.filter(|task| task.source_hash == chapter_hash)
            .map(|task| self.storage.current_summary_revision(task.id))
            .transpose()
            .map(|value| value.flatten())
            .map(|value| value.filter(|revision| revision.source_hash == chapter_hash))
            .map_err(ExportError::Storage)
    }
}

fn validate_request(request: &ExportRequest) -> Result<(), ExportError> {
    if request.source_revision < 1 || request.split_revision < 1 {
        return Err(ExportError::InvalidRequest(
            "source and split revisions must be positive".to_owned(),
        ));
    }
    if request.filename_stem.trim().is_empty() {
        return Err(ExportError::InvalidRequest(
            "filename stem cannot be empty".to_owned(),
        ));
    }
    if request.mode == ExportMode::Selected && request.chapter_ids.is_empty() {
        return Err(ExportError::InvalidRequest(
            "selected export requires at least one chapter".to_owned(),
        ));
    }
    if !(request.merged_txt
        || request.merged_epub
        || request.chapters_zip
        || request.summary_markdown
        || request.summary_json)
    {
        return Err(ExportError::InvalidRequest(
            "select at least one export format".to_owned(),
        ));
    }
    validate_component(&request.filename_stem)?;
    Ok(())
}

fn selected_ids(
    request: &ExportRequest,
    all_chapters: &[(String, i64, &DocumentNode)],
) -> Result<std::collections::BTreeSet<String>, ExportError> {
    let all_ids = all_chapters
        .iter()
        .map(|(id, _, _)| id.clone())
        .collect::<std::collections::BTreeSet<_>>();
    if request.mode == ExportMode::FullWithOriginalFallback {
        return Ok(all_ids);
    }
    let selected = request
        .chapter_ids
        .iter()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    if let Some(stale) = selected.difference(&all_ids).next() {
        return Err(ExportError::StaleSelection(stale.clone()));
    }
    Ok(selected)
}

fn chapter_id(node: &DocumentNode, index: usize) -> String {
    format!("chapter-{}", node.chapter_index.unwrap_or(index))
}

fn render_full_scope(
    nodes: &[DocumentNode],
    chapters: &[ExportChapterSnapshot],
) -> (String, String, Vec<ExportImagePlacement>) {
    let by_id = chapters
        .iter()
        .map(|chapter| (chapter.chapter_id.as_str(), chapter))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut original = String::new();
    let mut output = String::new();
    let mut images = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        let id = chapter_id(node, index);
        original.push_str(&node.text);
        // Non-chapter indices can collide with chapter_index (e.g. a preface
        // at node 0 and the first chapter numbered 0). Never substitute them.
        if let Some(chapter) = (node.kind == DocumentNodeKind::Chapter)
            .then(|| by_id.get(id.as_str()))
            .flatten()
        {
            for image in &chapter.images {
                let mut image = image.clone();
                image.after_byte += output.len();
                images.push(image);
            }
            output.push_str(&chapter.output_text);
        } else {
            output.push_str(&node.text);
        }
    }
    (original, output, images)
}

fn render_selected_scope(
    nodes: &[DocumentNode],
    chapters: &[ExportChapterSnapshot],
    selected: &std::collections::BTreeSet<String>,
) -> (String, String, Vec<ExportImagePlacement>) {
    let by_id = chapters
        .iter()
        .map(|chapter| (chapter.chapter_id.as_str(), chapter))
        .collect::<std::collections::BTreeMap<_, _>>();
    let selected_volumes = nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| {
            if node.kind != DocumentNodeKind::Chapter {
                return None;
            }
            let id = chapter_id(node, index);
            if !selected.contains(id.as_str()) {
                return None;
            }
            Some(node.volume_index)
        })
        .collect::<std::collections::BTreeSet<_>>();
    let mut original = String::new();
    let mut output = String::new();
    let mut images = Vec::new();
    let mut emitted_volumes = std::collections::BTreeSet::new();
    for (index, node) in nodes.iter().enumerate() {
        let include = if node.kind == DocumentNodeKind::Chapter {
            selected.contains(chapter_id(node, index).as_str())
        } else if node.kind == DocumentNodeKind::Volume {
            node.volume_index.is_some_and(|volume| {
                selected_volumes.contains(&Some(volume)) && emitted_volumes.insert(volume)
            })
        } else {
            false
        };
        if !include {
            continue;
        }
        let id = chapter_id(node, index);
        original.push_str(&node.text);
        let chapter = (node.kind == DocumentNodeKind::Chapter)
            .then(|| by_id.get(id.as_str()))
            .flatten();
        if let Some(chapter) = chapter {
            for image in &chapter.images {
                let mut image = image.clone();
                image.after_byte += output.len();
                images.push(image);
            }
        }
        output.push_str(
            chapter
                .map(|chapter| chapter.output_text.as_str())
                .unwrap_or(node.text.as_str()),
        );
    }
    (original, output, images)
}

pub(crate) fn is_exportable_quality(status: &str) -> bool {
    // `too_short` and `too_long` are quality warnings on a structurally valid
    // published body. They remain exportable; technical or policy outcomes
    // are the cases that fall back to the original text.
    matches!(
        status,
        "passed" | "too_short" | "too_long" | "skipped_no_scene" | "no_scene_skipped"
    )
}

type PendingArtifact = (ExportFileManifest, Vec<u8>);

type RenderedManifest = (ExportManifest, Vec<PendingArtifact>);

fn render_manifest(
    snapshot: &ExportSnapshot,
    request: &ExportRequest,
    storage: &Storage,
) -> Result<RenderedManifest, ExportError> {
    let mut files = Vec::new();
    let mut content = Vec::new();
    let stem = safe_stem(&request.filename_stem)?;
    if request.merged_txt {
        push_file(
            &mut files,
            &mut content,
            format!("{stem}.txt"),
            "merged_txt",
            snapshot.scope_output_text.as_bytes().to_vec(),
        );
    }
    if request.merged_epub {
        push_file(
            &mut files,
            &mut content,
            format!("{stem}.epub"),
            "merged_epub",
            merged_epub(snapshot, storage)?,
        );
    }
    if request.chapters_zip {
        push_file(
            &mut files,
            &mut content,
            format!("{stem}-chapters.zip"),
            "chapters_zip",
            chapter_zip(snapshot),
        );
    }
    if request.summary_markdown {
        push_file(
            &mut files,
            &mut content,
            format!("{stem}-summary.md"),
            "summary_markdown",
            summary_markdown(snapshot).into_bytes(),
        );
    }
    if request.summary_json {
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({
            "snapshot": snapshot,
            "statistics": statistics(snapshot),
        }))
        .map_err(|error| ExportError::Serialization(error.to_string()))?;
        push_file(
            &mut files,
            &mut content,
            format!("{stem}-summary.json"),
            "summary_json",
            bytes,
        );
    }
    let statistics = statistics(snapshot);
    let warnings = snapshot
        .chapters
        .iter()
        .filter_map(|chapter| chapter.warning.clone())
        .collect();
    let manifest = ExportManifest {
        snapshot_id: snapshot.id,
        project_id: snapshot.project_id,
        source_id: snapshot.source_id,
        source_revision: snapshot.source_revision,
        split_revision: snapshot.split_revision,
        mode: snapshot.mode.clone(),
        chapters: snapshot.chapters.clone(),
        statistics,
        files: files.clone(),
        warnings,
        created_at: snapshot.created_at,
    };
    Ok((manifest, content))
}

pub fn compute_export_statistics(
    full_original_text: &str,
    same_scope_original_text: &str,
    output_text: &str,
) -> ExportStatistics {
    let full_original_count = count_graphemes_non_whitespace(full_original_text);
    let same_scope_original_count = count_graphemes_non_whitespace(same_scope_original_text);
    let output_count = count_graphemes_non_whitespace(output_text);
    let actual_delta = output_count as i64 - same_scope_original_count as i64;
    ExportStatistics {
        metric_version: QUALITY_METRIC_VERSION.to_owned(),
        full_original_count,
        same_scope_original_count,
        output_count,
        actual_delta,
        net_added: actual_delta,
        growth_rate: (same_scope_original_count > 0)
            .then_some(actual_delta as f64 / same_scope_original_count as f64),
    }
}

fn statistics(snapshot: &ExportSnapshot) -> ExportStatistics {
    compute_export_statistics(
        &snapshot.full_original_text,
        &snapshot.scope_original_text,
        &snapshot.scope_output_text,
    )
}

fn push_file(
    manifests: &mut Vec<ExportFileManifest>,
    content: &mut Vec<(ExportFileManifest, Vec<u8>)>,
    filename: String,
    format: &str,
    bytes: Vec<u8>,
) {
    let file = ExportFileManifest {
        filename,
        format: format.to_owned(),
        byte_len: bytes.len(),
        sha256: sha256_hex(&bytes),
    };
    manifests.push(file.clone());
    content.push((file, bytes));
}

fn summary_markdown(snapshot: &ExportSnapshot) -> String {
    let mut markdown = format!(
        "# RENovel 总结\n\n- 导出快照：`{}`\n- 模式：`{}`\n- 统计口径：{}\n\n",
        snapshot.id, snapshot.mode, QUALITY_METRIC_VERSION
    );
    for chapter in &snapshot.chapters {
        markdown.push_str(&format!(
            "## {}{}\n\n来源：{}；质量：{}；状态：{}\n\n",
            chapter.chapter_id,
            chapter
                .title
                .as_deref()
                .map(|title| format!(" · {title}"))
                .unwrap_or_default(),
            match chapter.source {
                ExportChapterSource::Rewrite => "改写结果",
                ExportChapterSource::Original => "原文回填",
            },
            chapter.quality_status,
            chapter.status
        ));
        if let Some(summary) = &chapter.summary_json {
            markdown.push_str("```json\n");
            markdown.push_str(summary);
            markdown.push_str("\n```\n\n");
        } else {
            markdown.push_str("尚无可导出的总结版本。\n\n");
        }
        if let Some(identification) = &chapter.identification_json {
            markdown.push_str("<details><summary>场景证据</summary>\n\n```json\n");
            markdown.push_str(identification);
            markdown.push_str("\n```\n</details>\n\n");
        }
    }
    markdown
}

fn chapter_zip(snapshot: &ExportSnapshot) -> Vec<u8> {
    let entries = snapshot
        .chapters
        .iter()
        .enumerate()
        .map(|(index, chapter)| {
            (
                format!(
                    "{:04}-{}.txt",
                    index + 1,
                    safe_component(&chapter.chapter_id)
                ),
                chapter.output_text.as_bytes().to_vec(),
            )
        })
        .collect::<Vec<_>>();
    stored_zip(&entries)
}

fn merged_epub(snapshot: &ExportSnapshot, storage: &Storage) -> Result<Vec<u8>, ExportError> {
    // Split only at frozen byte boundaries. TXT and EPUB therefore preserve
    // the same prose, prefaces, volume headings, and rewrite selection.
    let image_path = |asset: &renovel_domain::ImageAsset| {
        format!(
            "images/{}.{}",
            asset.blob_hash,
            match asset.mime_type.as_str() {
                "image/jpeg" => "jpg",
                "image/webp" => "webp",
                _ => "png",
            }
        )
    };
    let mut assets = std::collections::BTreeMap::new();
    for asset in snapshot
        .images
        .iter()
        .map(|image| &image.asset)
        .chain(snapshot.cover.iter())
    {
        assets.insert(asset.blob_hash.clone(), asset);
    }
    let mut body = String::new();
    let mut cursor = 0;
    for image in &snapshot.images {
        if image.after_byte < cursor
            || image.after_byte > snapshot.scope_output_text.len()
            || !snapshot
                .scope_output_text
                .is_char_boundary(image.after_byte)
        {
            return Err(ExportError::Serialization(
                "invalid frozen illustration position".into(),
            ));
        }
        body.push_str(&format!(
            "<pre>{}</pre><figure><img src=\"{}\" alt=\"{}\"/><figcaption>{}</figcaption></figure>",
            escape_xml(&snapshot.scope_output_text[cursor..image.after_byte]),
            image_path(&image.asset),
            escape_xml(&image.caption),
            escape_xml(&image.caption)
        ));
        cursor = image.after_byte;
    }
    body.push_str(&format!(
        "<pre>{}</pre>",
        escape_xml(&snapshot.scope_output_text[cursor..])
    ));
    let mut image_manifest = String::new();
    for (hash, asset) in &assets {
        let cover = if snapshot
            .cover
            .as_ref()
            .is_some_and(|cover| cover.blob_hash == *hash)
        {
            " properties=\"cover-image\""
        } else {
            ""
        };
        image_manifest.push_str(&format!(
            "<item id=\"img-{hash}\" href=\"{}\" media-type=\"{}\"{cover}/>",
            image_path(asset),
            asset.mime_type
        ));
    }
    let cover_manifest = if snapshot.cover.is_some() {
        "<item id=\"cover\" href=\"cover.xhtml\" media-type=\"application/xhtml+xml\"/>"
    } else {
        ""
    };
    let cover_spine = if snapshot.cover.is_some() {
        "<itemref idref=\"cover\"/>"
    } else {
        ""
    };
    let mut entries = vec![
        ("mimetype".to_owned(), b"application/epub+zip".to_vec()),
        (
            "META-INF/container.xml".to_owned(),
            br#"<?xml version="1.0" encoding="UTF-8"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/package.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_vec(),
        ),
        (
            "OEBPS/package.opf".to_owned(),
            format!(r#"<?xml version="1.0" encoding="UTF-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="book-id">urn:uuid:{}</dc:identifier><dc:title>RENOVEL</dc:title><dc:language>zh</dc:language><meta property="dcterms:modified">2000-01-01T00:00:00Z</meta></metadata><manifest><item id="content" href="content.xhtml" media-type="application/xhtml+xml"/><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>{image_manifest}{cover_manifest}</manifest><spine>{cover_spine}<itemref idref="content"/></spine></package>"#, snapshot.id).into_bytes(),
        ),
        (
            "OEBPS/nav.xhtml".to_owned(),
            br#"<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head><body><nav epub:type="toc"><h1>Contents</h1><ol><li><a href="content.xhtml">Book</a></li></ol></nav></body></html>"#.to_vec(),
        ),
        (
            "OEBPS/content.xhtml".to_owned(),
            format!(r#"<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>RENOVEL</title><style>pre {{ white-space: pre-wrap; font-family: serif; margin:0; }} figure {{ margin:1em 0; text-align:center; }} img {{ max-width:100%; height:auto; object-fit:contain; }}</style></head><body>{body}</body></html>"#).into_bytes(),
        ),
    ];
    if let Some(cover) = &snapshot.cover {
        entries.push(("OEBPS/cover.xhtml".into(),format!(r#"<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Cover</title></head><body><img src="{}" alt="Cover" style="max-width:100%;height:auto;object-fit:contain"/></body></html>"#,image_path(cover)).into_bytes()));
    }
    for asset in assets.values() {
        entries.push((
            format!("OEBPS/{}", image_path(asset)),
            storage.read_blob(&asset.blob_hash)?,
        ));
    }
    Ok(stored_zip(&entries))
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn stored_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut central = Vec::new();
    for (filename, content) in entries {
        let name = filename.as_bytes();
        let crc = crc32(content);
        let offset = bytes.len() as u32;
        bytes.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        bytes.extend_from_slice(&20_u16.to_le_bytes());
        bytes.extend_from_slice(&0x0800_u16.to_le_bytes());
        bytes.extend_from_slice(&0_u16.to_le_bytes());
        bytes.extend_from_slice(&0_u16.to_le_bytes());
        bytes.extend_from_slice(&0_u16.to_le_bytes());
        bytes.extend_from_slice(&crc.to_le_bytes());
        bytes.extend_from_slice(&(content.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(content.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(name.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&0_u16.to_le_bytes());
        bytes.extend_from_slice(name);
        bytes.extend_from_slice(content);

        central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes());
        central.extend_from_slice(&0x0800_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(content.len() as u32).to_le_bytes());
        central.extend_from_slice(&(content.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name);
    }
    let central_offset = bytes.len() as u32;
    bytes.extend_from_slice(&central);
    bytes.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    bytes.extend_from_slice(&(central.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&central_offset.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn write_artifacts(
    directory: &Path,
    conflict_policy: ExportConflictPolicy,
    content: Vec<(ExportFileManifest, Vec<u8>)>,
) -> Result<Vec<ExportArtifact>, ExportError> {
    if directory.as_os_str().is_empty() {
        return Err(ExportError::DirectoryCancelled);
    }
    fs::create_dir_all(directory).map_err(|error| destination_error(directory, error))?;
    let mut artifacts = Vec::with_capacity(content.len());
    for (manifest, bytes) in content {
        let destination = choose_destination(directory, &manifest.filename, conflict_policy)?;
        let temp = directory.join(format!(".renovel-export-{}.tmp", Uuid::new_v4()));
        let result = (|| -> Result<(), ExportError> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|error| destination_error(&temp, error))?;
            file.write_all(&bytes)
                .map_err(|error| destination_error(&temp, error))?;
            file.sync_all()
                .map_err(|error| destination_error(&temp, error))?;
            drop(file);
            fs::rename(&temp, &destination)
                .map_err(|error| destination_error(&destination, error))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
            return result.map(|_| Vec::new());
        }
        artifacts.push(ExportArtifact {
            filename: destination
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or(&manifest.filename)
                .to_owned(),
            format: manifest.format,
            byte_len: manifest.byte_len,
            sha256: manifest.sha256,
            content: None,
            path: Some(destination.display().to_string()),
        });
    }
    Ok(artifacts)
}

fn choose_destination(
    directory: &Path,
    filename: &str,
    policy: ExportConflictPolicy,
) -> Result<PathBuf, ExportError> {
    validate_component(filename)?;
    let initial = directory.join(filename);
    if !initial.exists() {
        return Ok(initial);
    }
    if policy == ExportConflictPolicy::Fail {
        return Err(ExportError::NameCollision(initial.display().to_string()));
    }
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("export");
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    for index in 2..=10_000 {
        let candidate = if extension.is_empty() {
            format!("{stem} ({index})")
        } else {
            format!("{stem} ({index}).{extension}")
        };
        let destination = directory.join(candidate);
        if !destination.exists() {
            return Ok(destination);
        }
    }
    Err(ExportError::NameCollision(initial.display().to_string()))
}

fn validate_component(value: &str) -> Result<(), ExportError> {
    if value.trim().is_empty()
        || value == "."
        || value == ".."
        || value.contains('/')
        || value.contains('\\')
        || value.contains('\0')
    {
        return Err(ExportError::UnsafeDestination(value.to_owned()));
    }
    Ok(())
}

fn safe_stem(value: &str) -> Result<String, ExportError> {
    validate_component(value)?;
    Ok(safe_component(value))
}

fn safe_component(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if !character.is_control()
                && !matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                character
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches(|character| character == ' ' || character == '.')
        .to_owned()
}

fn destination_error(path: &Path, error: io::Error) -> ExportError {
    match error.kind() {
        io::ErrorKind::PermissionDenied => {
            ExportError::DestinationPermission(path.display().to_string())
        }
        io::ErrorKind::StorageFull => ExportError::DiskFull(path.display().to_string()),
        io::ErrorKind::AlreadyExists => ExportError::NameCollision(path.display().to_string()),
        _ => ExportError::Write(format!("{}: {error}", path.display())),
    }
}

fn decode_snapshot_record(record: ExportSnapshotRecord) -> Result<ExportSnapshot, ExportError> {
    let snapshot: ExportSnapshot = serde_json::from_str(&record.snapshot_json)
        .map_err(|error| ExportError::Serialization(error.to_string()))?;
    if snapshot.id != record.id
        || snapshot.snapshot_hash != record.snapshot_hash
        || snapshot.source_hash != record.source_hash
    {
        return Err(ExportError::Serialization(
            "stored export snapshot metadata does not match its payload".to_owned(),
        ));
    }
    if hash_snapshot(&snapshot)? != snapshot.snapshot_hash
        || sha256_hex(snapshot.full_original_text.as_bytes()) != snapshot.source_hash
        || snapshot.chapters.iter().any(|chapter| {
            sha256_hex(chapter.original_text.as_bytes()) != chapter.original_hash
                || sha256_hex(chapter.output_text.as_bytes()) != chapter.output_hash
        })
    {
        return Err(ExportError::Serialization(
            "stored export snapshot hash does not match its immutable text".to_owned(),
        ));
    }
    Ok(snapshot)
}

fn hash_snapshot(snapshot: &ExportSnapshot) -> Result<String, ExportError> {
    let mut value = snapshot.clone();
    value.snapshot_hash.clear();
    let bytes = serde_json::to_vec(&value)
        .map_err(|error| ExportError::Serialization(error.to_string()))?;
    Ok(sha256_hex(&bytes))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn destination_notice(destination: &ExportDestination) -> String {
    match destination {
        ExportDestination::BrowserDownload => {
            "浏览器将决定下载位置；服务端不会写入客户端目录。".to_owned()
        }
        ExportDestination::NativeDirectory { .. } => {
            "已通过系统目录授权写入；临时文件已安全重命名。".to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renovel_text::split::{SplitOptions, preview};
    use tempfile::TempDir;

    fn setup() -> (TempDir, std::sync::Arc<Storage>, EntityId, EntityId) {
        setup_text("第一章\n原文一。\n第二章\n原文二。\n第三章\n原文三。")
    }

    fn setup_text(text: &str) -> (TempDir, std::sync::Arc<Storage>, EntityId, EntityId) {
        let directory = TempDir::new().expect("directory");
        let storage = std::sync::Arc::new(
            Storage::open(
                directory.path().join("renovel.db"),
                directory.path().join("blobs"),
            )
            .expect("storage"),
        );
        let project = storage.create_project("export").expect("project");
        let source = storage.create_source(project.id).expect("source");
        storage
            .append_source_revision(source.id, 0, text.as_bytes(), "UTF-8")
            .expect("source revision");
        let split = preview(text, &SplitOptions::default())
            .expect("split")
            .confirm()
            .expect("confirm");
        storage
            .append_split_revision(
                source.id,
                1,
                "export-test-split",
                "{}",
                &serde_json::to_vec(&split).expect("split json"),
                split.nodes.len() as i64,
                split.chapter_count as i64,
            )
            .expect("split revision");
        (directory, storage, project.id, source.id)
    }

    fn request(project_id: EntityId, source_id: EntityId, mode: ExportMode) -> ExportRequest {
        ExportRequest {
            project_id,
            source_id,
            source_revision: 1,
            split_revision: 1,
            mode,
            chapter_ids: vec!["chapter-0".to_owned()],
            merged_txt: true,
            ..ExportRequest::default()
        }
    }

    #[test]
    fn original_export_preserves_preface_volumes_and_separators_without_chapter_collisions() {
        let text = "书名与简介\n\n第一卷 初入江湖\n\n第一章\n原文一。\n\n------------\n\n第二章\n原文二。\n\n------------\n\n第三章\n原文三。";
        let (_directory, storage, project_id, source_id) = setup_text(text);
        let service = ExportService::new(storage);
        for mode in [ExportMode::FullWithOriginalFallback, ExportMode::Selected] {
            let mut request = request(project_id, source_id, mode);
            request.merged_epub = true;
            let preview = service.preview(&request).unwrap();
            assert_eq!(
                preview.snapshot.scope_original_text,
                preview.snapshot.scope_output_text
            );
            assert_eq!(preview.manifest.statistics.actual_delta, 0);
            if mode == ExportMode::FullWithOriginalFallback {
                assert_eq!(preview.snapshot.scope_output_text, text);
            }
        }
    }

    #[test]
    fn selected_stats_use_the_same_scope_baseline() {
        let (_directory, storage, project_id, source_id) = setup();
        let service = ExportService::new(storage);
        let preview = service
            .preview(&request(project_id, source_id, ExportMode::Selected))
            .expect("preview");
        let stats = &preview.manifest.statistics;
        assert_eq!(
            stats.same_scope_original_count,
            count_graphemes_non_whitespace("第一章\n原文一。")
        );
        assert_eq!(
            stats.full_original_count,
            count_graphemes_non_whitespace("第一章\n原文一。\n第二章\n原文二。\n第三章\n原文三。")
        );
        assert_eq!(stats.actual_delta, 0);
    }

    #[test]
    fn overview_counts_original_only_books_without_serializing_manuscript() {
        let (_directory, storage, project_id, source_id) = setup();
        let service = ExportService::new(storage);
        for mode in [ExportMode::FullWithOriginalFallback, ExportMode::Selected] {
            let request = request(project_id, source_id, mode);
            let overview = service.overview(&request).unwrap();
            let preview = service.preview(&request).unwrap();
            assert_eq!(overview.rewritten, 0);
            assert_eq!(overview.original, preview.snapshot.chapters.len());
            assert_eq!(overview.total, overview.original);
            assert!(overview.output_count > 0);
            assert_eq!(overview.original_count, overview.output_count);
            assert_eq!(
                overview.output_count,
                preview.manifest.statistics.output_count
            );
            let json = serde_json::to_string(&overview).unwrap();
            assert!(json.len() < 200);
            assert!(!json.contains("原文"));
        }
    }

    #[test]
    fn statistics_match_selected_and_full_book_golden_arithmetic() {
        let selected = compute_export_statistics(
            &"o".repeat(40_000),
            &"o".repeat(12_000),
            &"o".repeat(15_000),
        );
        assert_eq!(selected.same_scope_original_count, 12_000);
        assert_eq!(selected.output_count, 15_000);
        assert_eq!(selected.net_added, 3_000);
        assert_eq!(selected.growth_rate, Some(0.25));

        let full = compute_export_statistics(
            &"o".repeat(40_000),
            &"o".repeat(40_000),
            &"o".repeat(43_000),
        );
        assert_eq!(full.same_scope_original_count, 40_000);
        assert_eq!(full.net_added, 3_000);
        assert_eq!(full.growth_rate, Some(0.075));

        let empty = compute_export_statistics("", "", "");
        assert_eq!(empty.net_added, 0);
        assert_eq!(empty.growth_rate, None);
    }

    #[test]
    fn full_export_falls_back_to_original_and_persists_snapshot() {
        let (_directory, storage, project_id, source_id) = setup();
        let service = ExportService::new(storage.clone());
        let result = service
            .export(&request(
                project_id,
                source_id,
                ExportMode::FullWithOriginalFallback,
            ))
            .expect("export");
        assert_eq!(result.manifest.statistics.actual_delta, 0);
        let restored = service.get_snapshot(result.snapshot.id).expect("snapshot");
        assert_eq!(restored, result.snapshot);
        assert!(
            result.artifacts[0]
                .content
                .as_ref()
                .is_some_and(|bytes| { sha256_hex(bytes) == result.manifest.files[0].sha256 })
        );
    }

    #[test]
    fn epub_export_emits_one_epub_artifact_with_fallback_content() {
        let (_directory, storage, project_id, source_id) = setup();
        let service = ExportService::new(storage);
        let mut request = request(project_id, source_id, ExportMode::FullWithOriginalFallback);
        request.merged_txt = false;
        request.merged_epub = true;
        request.filename_stem = "书名".to_owned();
        let result = service.export(&request).expect("epub export");
        assert_eq!(result.artifacts.len(), 1);
        assert_eq!(result.artifacts[0].filename, "书名.epub");
        let bytes = result.artifacts[0].content.as_ref().expect("epub bytes");
        assert_eq!(&bytes[..2], b"PK");
        assert_eq!(result.manifest.files[0].format, "merged_epub");
    }

    #[test]
    fn persisted_snapshot_is_unchanged_when_source_work_advances() {
        let (_directory, storage, project_id, source_id) = setup();
        let service = ExportService::new(storage.clone());
        let first_request = request(project_id, source_id, ExportMode::FullWithOriginalFallback);
        let first = service.export(&first_request).expect("export");
        storage
            .append_source_revision(source_id, 1, b"a later source revision", "UTF-8")
            .expect("advance source");
        let rendered = service
            .export_snapshot(first.snapshot.id, &first_request)
            .expect("render frozen snapshot");
        assert_eq!(
            rendered.snapshot.snapshot_hash,
            first.snapshot.snapshot_hash
        );
        assert_eq!(
            rendered.manifest.files[0].sha256,
            first.manifest.files[0].sha256
        );
    }

    #[test]
    fn path_traversal_and_name_collisions_are_rejected_or_incremented() {
        let (_directory, storage, project_id, source_id) = setup();
        let service = ExportService::new(storage);
        let mut request = request(project_id, source_id, ExportMode::Selected);
        request.filename_stem = "../escape".to_owned();
        assert!(matches!(
            service.preview(&request),
            Err(ExportError::UnsafeDestination(_))
        ));
        request.filename_stem = "book".to_owned();
        let target = TempDir::new().expect("target");
        request.destination = ExportDestination::NativeDirectory {
            path: target.path().display().to_string(),
        };
        request.conflict_policy = ExportConflictPolicy::Increment;
        fs::write(target.path().join("book.txt"), b"old").expect("old file");
        let result = service.export(&request).expect("export");
        assert!(result.artifacts[0].filename.contains("(2)"));
        assert_eq!(
            fs::read(target.path().join("book (2).txt")).expect("file"),
            "第一章\n原文一。\n".as_bytes()
        );
    }

    #[test]
    fn preview_and_written_artifact_share_manifest_hash_and_cancel_cleanly() {
        let (_directory, storage, project_id, source_id) = setup();
        let service = ExportService::new(storage);
        let mut request = request(project_id, source_id, ExportMode::Selected);
        request.destination = ExportDestination::BrowserDownload;
        let preview = service.preview(&request).expect("preview");
        let browser = service.export(&request).expect("browser export");
        assert_eq!(preview.manifest.files, browser.manifest.files);
        assert_eq!(
            browser.destination_notice,
            "浏览器将决定下载位置；服务端不会写入客户端目录。"
        );
        assert_eq!(
            browser.artifacts[0].content.as_deref().map(sha256_hex),
            Some(browser.manifest.files[0].sha256.clone())
        );

        request.destination = ExportDestination::NativeDirectory {
            path: String::new(),
        };
        assert!(matches!(
            service.export(&request),
            Err(ExportError::DirectoryCancelled)
        ));
    }

    #[test]
    fn fail_policy_preserves_existing_output_without_temp_files() {
        let (_directory, storage, project_id, source_id) = setup();
        let service = ExportService::new(storage);
        let target = TempDir::new().expect("target");
        fs::write(target.path().join("book.txt"), b"old").expect("old file");
        let mut request = request(project_id, source_id, ExportMode::Selected);
        request.filename_stem = "book".to_owned();
        request.destination = ExportDestination::NativeDirectory {
            path: target.path().display().to_string(),
        };
        assert!(matches!(
            service.export(&request),
            Err(ExportError::NameCollision(_))
        ));
        assert_eq!(
            fs::read(target.path().join("book.txt")).expect("old"),
            b"old"
        );
        assert_eq!(
            fs::read_dir(target.path())
                .expect("directory")
                .filter_map(Result::ok)
                .count(),
            1
        );
    }
}
