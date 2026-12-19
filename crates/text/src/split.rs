//! Lossless chapter and volume splitting for UTF-8 working text.
//!
//! The splitter is line-oriented and lossless.  A match normally describes the
//! whole (trimmed) source line; a safe sentence-boundary match can also split
//! an inline heading such as `一句话结束。第十三章 清算`.  Every node keeps its
//! byte range and source slice, so preview, persistence, and later export can
//! use the same result without re-running a second parser.

use std::collections::{BTreeMap, HashMap, HashSet};

use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const DEFAULT_MAX_SPLIT_BYTES: usize = 50 * 1024 * 1024;
pub const DEFAULT_MAX_CHAPTERS: usize = 10_000;
pub const DEFAULT_MAX_NODES: usize = 20_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SplitPreset {
    #[default]
    Auto,
    Chinese,
    English,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitOptions {
    pub preset: SplitPreset,
    pub custom_pattern: Option<String>,
    pub max_input_bytes: usize,
    pub max_chapters: usize,
    pub max_nodes: usize,
    pub allow_short_numeric: bool,
}

impl Default for SplitOptions {
    fn default() -> Self {
        Self {
            preset: SplitPreset::Auto,
            custom_pattern: None,
            max_input_bytes: DEFAULT_MAX_SPLIT_BYTES,
            max_chapters: DEFAULT_MAX_CHAPTERS,
            max_nodes: DEFAULT_MAX_NODES,
            allow_short_numeric: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DocumentNodeKind {
    FrontMatter,
    BackMatter,
    Volume,
    VolumeMatter,
    Chapter,
    Matter,
    WholeDocument,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentNode {
    pub kind: DocumentNodeKind,
    pub title: Option<String>,
    pub text: String,
    pub byte_start: usize,
    pub byte_end: usize,
    pub volume_number: Option<u32>,
    pub chapter_number: Option<u32>,
    pub volume_index: Option<usize>,
    pub chapter_index: Option<usize>,
    pub rule: String,
    pub score: u16,
}

impl DocumentNode {
    pub fn is_chapter(&self) -> bool {
        self.kind == DocumentNodeKind::Chapter
    }

    pub fn len(&self) -> usize {
        self.byte_end.saturating_sub(self.byte_start)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetScore {
    pub preset: SplitPreset,
    pub score: u32,
    pub matched_headers: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitPreview {
    pub input_hash: String,
    pub input_byte_len: usize,
    pub options: SplitOptions,
    pub preset: SplitPreset,
    pub preset_scores: Vec<PresetScore>,
    pub nodes: Vec<DocumentNode>,
    pub chapter_count: usize,
    pub volume_count: usize,
    pub warnings: Vec<String>,
    pub requires_confirmation: bool,
}

impl SplitPreview {
    pub fn reconstruct(&self) -> String {
        self.nodes
            .iter()
            .map(|node| node.text.as_str())
            .collect::<String>()
    }

    /// Confirm the exact boundaries shown by the preview.  No parsing occurs
    /// here; saving a confirmed document therefore cannot diverge from the
    /// preview the user approved.
    pub fn confirm(self) -> Result<SplitDocument, SplitError> {
        if self.nodes.is_empty() {
            return Err(SplitError::NoNodes);
        }
        Ok(SplitDocument {
            input_hash: self.input_hash,
            input_byte_len: self.input_byte_len,
            options: self.options,
            preset: self.preset,
            preset_scores: self.preset_scores,
            nodes: self.nodes,
            chapter_count: self.chapter_count,
            volume_count: self.volume_count,
            warnings: self.warnings,
            requires_confirmation: false,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitDocument {
    pub input_hash: String,
    pub input_byte_len: usize,
    pub options: SplitOptions,
    pub preset: SplitPreset,
    pub preset_scores: Vec<PresetScore>,
    pub nodes: Vec<DocumentNode>,
    pub chapter_count: usize,
    pub volume_count: usize,
    pub warnings: Vec<String>,
    pub requires_confirmation: bool,
}

impl SplitDocument {
    pub fn reconstruct(&self) -> String {
        self.nodes
            .iter()
            .map(|node| node.text.as_str())
            .collect::<String>()
    }

    pub fn node_json(&self) -> Result<Vec<u8>, SplitError> {
        serde_json::to_vec(self).map_err(|error| SplitError::Serialization(error.to_string()))
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SplitError {
    #[error("split input is {actual} bytes, exceeding the {maximum}-byte limit")]
    InputTooLarge { actual: usize, maximum: usize },
    #[error("chapter splitting was cancelled")]
    Cancelled,
    #[error("split input must contain valid UTF-8 working text")]
    InvalidUtf8,
    #[error("split would create more than {maximum} chapters")]
    TooManyChapters { maximum: usize },
    #[error("split would create more than {maximum} document nodes")]
    TooManyNodes { maximum: usize },
    #[error("custom Rust regex is empty")]
    CustomRegexEmpty,
    #[error("custom Rust regex is invalid: {message}")]
    CustomRegexInvalid { message: String },
    #[error("custom Rust regex uses unsupported look-around syntax")]
    CustomRegexLookAround,
    #[error("custom Rust regex matches an empty string; it cannot define a boundary")]
    CustomRegexZeroLength,
    #[error("split preview produced no document nodes")]
    NoNodes,
    #[error("failed to serialize split revision: {0}")]
    Serialization(String),
}

/// Run the built-in Rust splitter without cancellation checks.
pub fn preview(text: &str, options: &SplitOptions) -> Result<SplitPreview, SplitError> {
    preview_with_cancellation(text, options, || false)
}

/// Run the same engine used by preview and persistence while periodically
/// checking the host's cancellation source.  The closure is intentionally
/// tiny so the text crate does not depend on Tokio or a host runtime.
pub fn preview_with_cancellation<F>(
    text: &str,
    options: &SplitOptions,
    is_cancelled: F,
) -> Result<SplitPreview, SplitError>
where
    F: Fn() -> bool,
{
    validate_options(text, options)?;
    if is_cancelled() {
        return Err(SplitError::Cancelled);
    }

    let custom = if options.preset == SplitPreset::Custom || options.custom_pattern.is_some() {
        Some(compile_custom(options.custom_pattern.as_deref())?)
    } else {
        None
    };

    let lines = source_lines(text);
    // Short numeric headings (for example `001. Title`) are common in
    // serialized web novels but are too ambiguous to enable unconditionally:
    // dates and prose such as `1.5 公里` can look similar.  Auto mode enables
    // the rule only when the file contains a left-aligned, sequential series
    // and no stronger chapter dialect.  A numbered questionnaire or choice
    // list inside an otherwise normally numbered novel must stay body text.
    // Explicit `allow_short_numeric` remains available for one-off formats.
    let mut effective_options = options.clone();
    let auto_numeric_series = effective_options.preset == SplitPreset::Auto
        && !effective_options.allow_short_numeric
        && looks_like_short_numeric_series(&lines)
        && !has_explicit_chapter_series(&lines);
    if auto_numeric_series {
        effective_options.allow_short_numeric = true;
    }
    let mut marks = Vec::new();
    for (line_index, line) in lines.iter().enumerate() {
        if line_index % 256 == 0 && is_cancelled() {
            return Err(SplitError::Cancelled);
        }
        let Some(mark) = (match custom.as_ref() {
            Some(regex) => custom_mark(line, regex),
            None => builtin_mark(line, &effective_options),
        }) else {
            continue;
        };
        marks.push(mark.with_line_index(line_index));
        if marks.len() > options.max_chapters.saturating_add(options.max_nodes) {
            return Err(SplitError::TooManyNodes {
                maximum: options.max_nodes,
            });
        }
    }
    if auto_numeric_series {
        // Once a strong numeric chapter series has been established, prose
        // beginning with phrases such as `第一集` or `第二回` is body text,
        // not a second chapter dialect.  Keep explicit extra/prologue marks,
        // volumes and matter boundaries, but discard competing Chinese
        // chapter matches so the series remains the sole story boundary.
        marks.retain(|mark| {
            mark.kind != MarkKind::Chapter
                || mark.rule == "short-numeric"
                || mark.rule.contains("matter-chapter")
        });
    }
    demote_repeated_metadata_headings(&lines, &mut marks);

    let mut warnings = Vec::new();
    let directory_prefix = directory_prefix(&lines, &marks);
    if directory_prefix {
        warnings.push(
            "the input starts with a directory-like list; chapter boundaries there were kept as matter and require confirmation"
                .to_owned(),
        );
        let end_line = directory_end_line(&lines, &marks);
        marks.retain(|mark| mark.line_index > end_line);
    }

    let mut nodes = build_nodes(text, &lines, marks, &mut warnings, options)?;
    if nodes.is_empty() {
        nodes.push(whole_document_node(text, directory_prefix));
        warnings.push(
            "no chapter boundary matched; confirm the whole file as one chapter before saving"
                .to_owned(),
        );
    }

    let chapter_count = nodes.iter().filter(|node| node.is_chapter()).count();
    if chapter_count > options.max_chapters {
        return Err(SplitError::TooManyChapters {
            maximum: options.max_chapters,
        });
    }
    if nodes.len() > options.max_nodes {
        return Err(SplitError::TooManyNodes {
            maximum: options.max_nodes,
        });
    }
    if nodes
        .iter()
        .map(|node| node.text.as_str())
        .collect::<String>()
        != text
    {
        return Err(SplitError::InvalidUtf8);
    }
    if chapter_count == 0 {
        warnings.push(
            "the preview has no processable chapter; saving it keeps all text in one confirmed document node"
                .to_owned(),
        );
    }

    let volume_count = nodes
        .iter()
        .filter_map(|node| node.volume_index)
        .collect::<HashSet<_>>()
        .len();
    let matched_headers = nodes
        .iter()
        .filter(|node| node.title.is_some() && node.kind != DocumentNodeKind::Matter)
        .count();
    let preset_scores = vec![
        PresetScore {
            preset: SplitPreset::Auto,
            score: (matched_headers as u32).saturating_mul(10),
            matched_headers,
        },
        PresetScore {
            preset: SplitPreset::Chinese,
            score: nodes
                .iter()
                .filter(|node| node.is_chapter() && node.rule.starts_with("chinese"))
                .count() as u32
                * 12,
            matched_headers: nodes
                .iter()
                .filter(|node| node.is_chapter() && node.rule.starts_with("chinese"))
                .count(),
        },
        PresetScore {
            preset: SplitPreset::English,
            score: nodes
                .iter()
                .filter(|node| node.is_chapter() && node.rule.starts_with("english"))
                .count() as u32
                * 12,
            matched_headers: nodes
                .iter()
                .filter(|node| node.is_chapter() && node.rule.starts_with("english"))
                .count(),
        },
    ];
    let requires_confirmation = directory_prefix
        || chapter_count == 0
        || !warnings.is_empty()
        || nodes
            .iter()
            .any(|node| node.score < 50 && node.title.is_some());
    let preset = if custom.is_some() {
        SplitPreset::Custom
    } else {
        choose_preset(&preset_scores, options.preset)
    };
    Ok(SplitPreview {
        input_hash: digest(text.as_bytes()),
        input_byte_len: text.len(),
        options: options.clone(),
        preset,
        preset_scores,
        nodes,
        chapter_count,
        volume_count,
        warnings,
        requires_confirmation,
    })
}

/// Convenience alias for callers that want a named split operation.
pub fn split(text: &str, options: &SplitOptions) -> Result<SplitDocument, SplitError> {
    preview(text, options)?.confirm()
}

#[derive(Debug, Clone)]
struct SourceLine<'a> {
    start: usize,
    end: usize,
    content: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkKind {
    Volume,
    Chapter,
    FrontMatter,
    BackMatter,
    Matter,
}

#[derive(Debug, Clone)]
struct BoundaryMark {
    line_index: usize,
    start: usize,
    line_end: usize,
    title: String,
    kind: MarkKind,
    volume_number: Option<u32>,
    chapter_number: Option<u32>,
    rule: String,
    score: u16,
}

impl BoundaryMark {
    fn with_line_index(mut self, line_index: usize) -> Self {
        self.line_index = line_index;
        self
    }
}

#[derive(Debug, Clone)]
struct ParsedLabel {
    kind: MarkKind,
    rule: String,
    score: u16,
    volume_number: Option<u32>,
    chapter_number: Option<u32>,
}

fn validate_options(text: &str, options: &SplitOptions) -> Result<(), SplitError> {
    if text.len() > options.max_input_bytes {
        return Err(SplitError::InputTooLarge {
            actual: text.len(),
            maximum: options.max_input_bytes,
        });
    }
    if options.max_chapters == 0 {
        return Err(SplitError::TooManyChapters { maximum: 0 });
    }
    if options.max_nodes == 0 {
        return Err(SplitError::TooManyNodes { maximum: 0 });
    }
    Ok(())
}

fn compile_custom(pattern: Option<&str>) -> Result<Regex, SplitError> {
    let pattern = pattern.unwrap_or_default().trim();
    if pattern.is_empty() {
        return Err(SplitError::CustomRegexEmpty);
    }
    if ["(?=", "(?!", "(?<=", "(?<!"]
        .iter()
        .any(|token| pattern.contains(token))
    {
        return Err(SplitError::CustomRegexLookAround);
    }
    let regex = Regex::new(pattern).map_err(|error| SplitError::CustomRegexInvalid {
        message: error.to_string(),
    })?;
    if regex.is_match("") {
        return Err(SplitError::CustomRegexZeroLength);
    }
    Ok(regex)
}

fn source_lines(text: &str) -> Vec<SourceLine<'_>> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut start = 0;
    for (offset, character) in text.char_indices() {
        if character == '\n' {
            let end = offset + character.len_utf8();
            let content_end = if text.as_bytes().get(offset.saturating_sub(1)) == Some(&b'\r') {
                offset.saturating_sub(1)
            } else {
                offset
            };
            lines.push(SourceLine {
                start,
                end,
                content: &text[start..content_end],
            });
            start = end;
        }
    }
    if start < text.len() {
        lines.push(SourceLine {
            start,
            end: text.len(),
            content: &text[start..],
        });
    }
    lines
}

fn looks_like_short_numeric_series(lines: &[SourceLine<'_>]) -> bool {
    let candidates = lines
        .iter()
        .filter(|line| line.content == line.content.trim_start())
        .filter_map(|line| parse_short_numeric(line.content.trim()).map(|(number, _)| number))
        .collect::<Vec<_>>();
    if candidates.len() < 3 {
        return false;
    }
    let sequential_pairs = candidates
        .windows(2)
        .filter(|pair| pair[1] == pair[0].saturating_add(1))
        .count();
    sequential_pairs >= 2
}

fn has_explicit_chapter_series(lines: &[SourceLine<'_>]) -> bool {
    let options = SplitOptions {
        allow_short_numeric: false,
        ..SplitOptions::default()
    };
    lines
        .iter()
        .filter_map(|line| {
            let title = line.content.trim();
            if title.is_empty() {
                return None;
            }
            let mark = builtin_mark(line, &options)?;
            (mark.kind == MarkKind::Chapter && mark.rule != "short-numeric").then_some(())
        })
        .take(2)
        .count()
        >= 2
}

fn custom_mark(line: &SourceLine<'_>, regex: &Regex) -> Option<BoundaryMark> {
    let trimmed = normalize_full_width(line.content.trim());
    let matched = regex.find(&trimmed)?;
    if matched.start() != 0 || matched.end() == matched.start() {
        return None;
    }
    Some(BoundaryMark {
        line_index: 0,
        start: line.start,
        line_end: line.end,
        title: line.content.trim().to_owned(),
        kind: MarkKind::Chapter,
        volume_number: None,
        chapter_number: None,
        rule: "custom-rust-regex".to_owned(),
        score: 90,
    })
}

fn builtin_mark(line: &SourceLine<'_>, options: &SplitOptions) -> Option<BoundaryMark> {
    let title = line.content.trim();
    if title.is_empty() {
        return None;
    }
    if let Some(parsed) = parse_builtin_label(title, options) {
        // Indented numeric-looking lines are frequently source-site metadata
        // or recommendation entries.  They may be enabled explicitly for a
        // custom source, but the built-in short-number rule must stay
        // left-aligned so auto detection does not split those entries.
        if parsed.rule == "short-numeric" && line.content != line.content.trim_start() {
            return None;
        }
        return Some(BoundaryMark {
            line_index: 0,
            start: line.start,
            line_end: line.end,
            title: title.to_owned(),
            kind: parsed.kind,
            volume_number: parsed.volume_number,
            chapter_number: parsed.chapter_number,
            rule: parsed.rule,
            score: parsed.score,
        });
    }
    inline_builtin_mark(line, options)
}

fn parse_builtin_label(title: &str, options: &SplitOptions) -> Option<ParsedLabel> {
    if is_bracketed_volume_title(title) {
        return Some(ParsedLabel {
            kind: MarkKind::Volume,
            rule: "chinese-bracketed-volume".to_owned(),
            score: 94,
            volume_number: None,
            chapter_number: None,
        });
    }
    let normalized_owned = normalize_heading_title(title);
    let normalized = normalized_owned.trim();
    let lower = normalized.to_ascii_lowercase();
    if matches!(lower.as_str(), "目录" | "contents" | "table of contents") {
        return Some(ParsedLabel {
            kind: MarkKind::FrontMatter,
            rule: "matter-directory".to_owned(),
            score: 95,
            volume_number: None,
            chapter_number: None,
        });
    }
    if matches!(normalized, "前言" | "前记" | "序言" | "序" | "公告") {
        return Some(ParsedLabel {
            kind: MarkKind::FrontMatter,
            rule: "matter-front".to_owned(),
            score: 92,
            volume_number: None,
            chapter_number: None,
        });
    }
    if matches!(normalized, "后记" | "附录" | "后言") {
        return Some(ParsedLabel {
            kind: MarkKind::BackMatter,
            rule: "matter-back".to_owned(),
            score: 92,
            volume_number: None,
            chapter_number: None,
        });
    }
    if is_source_site_heading_noise(normalized) {
        return Some(ParsedLabel {
            kind: MarkKind::Matter,
            rule: "source-site-heading-noise".to_owned(),
            score: 35,
            volume_number: None,
            chapter_number: None,
        });
    }
    if is_special_chapter_label(normalized)
        || lower.starts_with("prologue")
        || lower.starts_with("epilogue")
        || lower.starts_with("extra")
    {
        return Some(ParsedLabel {
            kind: MarkKind::Chapter,
            rule: "matter-chapter".to_owned(),
            score: 88,
            volume_number: None,
            chapter_number: None,
        });
    }

    if let Some((volume_number, remainder)) = parse_chinese_volume_prefix(normalized, '卷')
        .or_else(|| parse_chinese_volume_prefix(normalized, '部'))
    {
        let remainder = remainder.trim();
        if let Some((chapter_number, _)) = parse_episode_section(remainder) {
            return Some(ParsedLabel {
                kind: MarkKind::Chapter,
                rule: "chinese-volume-episode-section".to_owned(),
                score: 98,
                volume_number: Some(volume_number),
                chapter_number: Some(chapter_number),
            });
        }
        if let Some((chapter_number, _)) = parse_embedded_chinese_chapter(remainder) {
            return Some(ParsedLabel {
                kind: MarkKind::Chapter,
                rule: "chinese-volume-chapter".to_owned(),
                score: 100,
                volume_number: Some(volume_number),
                chapter_number: Some(chapter_number),
            });
        }
        if is_special_chapter_suffix(remainder) {
            return Some(ParsedLabel {
                kind: MarkKind::Chapter,
                rule: "chinese-volume-matter".to_owned(),
                score: 96,
                volume_number: Some(volume_number),
                chapter_number: None,
            });
        }
        if is_non_story_heading(remainder) {
            return Some(ParsedLabel {
                kind: MarkKind::Matter,
                rule: "non-story-heading".to_owned(),
                score: 72,
                volume_number: Some(volume_number),
                chapter_number: None,
            });
        }
        return Some(ParsedLabel {
            kind: MarkKind::Volume,
            rule: "chinese-volume".to_owned(),
            score: 96,
            volume_number: Some(volume_number),
            chapter_number: None,
        });
    }
    if let Some((chapter_number, _)) = parse_episode_section(normalized) {
        return Some(ParsedLabel {
            kind: MarkKind::Chapter,
            rule: "chinese-episode-section".to_owned(),
            score: 98,
            volume_number: None,
            chapter_number: Some(chapter_number),
        });
    }
    // Short-story collections and side-story books often put the collection
    // name before the numbered heading, for example
    // `短篇集 Each Stories 第1话 荷包蛋` or
    // `Another Side Story 三岛柚叶 第1话 日常`.  The ordinary chapter rules
    // intentionally require `第...` at the start, so these headings used to
    // remain unclassified matter and the tail of the book disappeared from
    // the chapter list.  Restrict the embedded form to collection prefixes;
    // a random prose sentence containing `第N话` must remain body text.
    if let Some((chapter_number, _)) = parse_collection_chapter(normalized) {
        return Some(ParsedLabel {
            kind: MarkKind::Chapter,
            rule: "chinese-collection-chapter".to_owned(),
            score: 96,
            volume_number: None,
            chapter_number: Some(chapter_number),
        });
    }
    // A book-level `《书名》第N集 ... 作者：...` line is a volume marker.  Keep
    // the existing episode-section rule above so `第一集 ... 第一节 ...`
    // remains a chapter heading in formats that use episode/section nesting.
    if title.trim_start().starts_with('《')
        && (title.contains("作者：") || title.contains("作者:"))
        && parse_chinese_prefix(normalized, '集').is_some()
    {
        let (volume_number, _) = parse_chinese_prefix(normalized, '集').expect("checked above");
        return Some(ParsedLabel {
            kind: MarkKind::Volume,
            rule: "chinese-episode-volume".to_owned(),
            score: 96,
            volume_number: Some(volume_number),
            chapter_number: None,
        });
    }
    for marker in ['章', '回', '话', '节', '幕', '集'] {
        if let Some((number, _)) = parse_chinese_prefix(normalized, marker) {
            return Some(ParsedLabel {
                kind: MarkKind::Chapter,
                rule: "chinese-chapter".to_owned(),
                score: 100,
                volume_number: None,
                chapter_number: Some(number),
            });
        }
        if let Some((number, _)) = parse_bare_chinese_prefix(normalized, marker) {
            return Some(ParsedLabel {
                kind: MarkKind::Chapter,
                rule: "chinese-chapter-bare".to_owned(),
                score: 82,
                volume_number: None,
                chapter_number: Some(number),
            });
        }
    }
    if let Some(number) = parse_parenthesized_chinese_chapter(normalized) {
        return Some(ParsedLabel {
            kind: MarkKind::Chapter,
            rule: "chinese-parenthesized".to_owned(),
            score: 76,
            volume_number: None,
            chapter_number: Some(number),
        });
    }
    if is_non_story_heading(normalized) {
        return Some(ParsedLabel {
            kind: MarkKind::Matter,
            rule: "non-story-heading".to_owned(),
            score: 72,
            volume_number: None,
            chapter_number: None,
        });
    }

    if let Some((volume_number, prefix_end)) =
        parse_english_prefix(normalized, &["volume", "book", "part"])
    {
        let _ = prefix_end;
        return Some(ParsedLabel {
            kind: MarkKind::Volume,
            rule: "english-volume".to_owned(),
            score: 96,
            volume_number,
            chapter_number: None,
        });
    }
    if let Some((chapter_number, _)) =
        parse_english_prefix(normalized, &["chapter", "ch.", "chap."])
    {
        return Some(ParsedLabel {
            kind: MarkKind::Chapter,
            rule: "english-chapter".to_owned(),
            score: 100,
            volume_number: None,
            chapter_number,
        });
    }
    if options.allow_short_numeric
        && let Some((number, _)) = parse_short_numeric(normalized)
    {
        return Some(ParsedLabel {
            kind: MarkKind::Chapter,
            rule: "short-numeric".to_owned(),
            score: 60,
            volume_number: None,
            chapter_number: Some(number),
        });
    }
    None
}

fn inline_builtin_mark(line: &SourceLine<'_>, options: &SplitOptions) -> Option<BoundaryMark> {
    for (index, character) in line.content.char_indices().skip(1) {
        if !matches!(
            character,
            '第' | '序'
                | '楔'
                | '引'
                | '尾'
                | '番'
                | '外'
                | '终'
                | '前'
                | '后'
                | '【'
                | '〖'
                | '《'
                | '('
                | '（'
                | 'C'
                | 'c'
                | 'E'
                | 'e'
        ) {
            continue;
        }
        let prefix = line.content[..index].trim_end();
        let Some(last) = prefix.chars().next_back() else {
            continue;
        };
        if !"。！？!?…；;:：」』”\"’'".contains(last) {
            continue;
        }
        let candidate = line.content[index..].trim_start();
        let leading = line.content[index..].len().saturating_sub(candidate.len());
        let start = line.start + index + leading;
        let Some(parsed) = parse_builtin_label(candidate, options) else {
            continue;
        };
        if parsed.kind != MarkKind::Chapter {
            continue;
        }
        return Some(BoundaryMark {
            line_index: 0,
            start,
            line_end: line.end,
            title: candidate.trim().to_owned(),
            kind: parsed.kind,
            volume_number: parsed.volume_number,
            chapter_number: parsed.chapter_number,
            rule: "inline-".to_owned() + &parsed.rule,
            score: parsed.score.saturating_sub(4),
        });
    }
    None
}

fn demote_repeated_metadata_headings(lines: &[SourceLine<'_>], marks: &mut [BoundaryMark]) {
    for index in 0..marks.len().saturating_sub(1) {
        let (first, second) = (&marks[index], &marks[index + 1]);
        if first.kind != MarkKind::Chapter || second.kind != MarkKind::Chapter {
            continue;
        }
        let first_title = semantic_title(&first.title);
        if first_title.is_empty() || first_title != semantic_title(&second.title) {
            continue;
        }
        let metadata_only = (first.line_index + 1..second.line_index).all(|line_index| {
            lines
                .get(line_index)
                .is_some_and(|line| is_metadata_only_line(line.content))
        });
        if !metadata_only {
            continue;
        }
        let first = &mut marks[index];
        first.kind = MarkKind::Matter;
        first.rule = "duplicate-heading-metadata".to_owned();
        first.score = 40;
    }
}

fn is_metadata_only_line(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty()
        || value.starts_with("作者:")
        || value.starts_with("作者：")
        || value.starts_with("字数:")
        || value.starts_with("字数：")
        || value
            .chars()
            .all(|character| matches!(character, '*' | '＊' | '-' | '—' | '–' | '_' | ' ' | '\t'))
    {
        return true;
    }
    let digits = value
        .chars()
        .filter(|character| character.is_ascii_digit())
        .count();
    digits >= 4
        && value
            .chars()
            .all(|character| character.is_ascii_digit() || "-/:年年月日 .".contains(character))
}

fn normalize_heading_title(value: &str) -> String {
    let normalized = normalize_full_width(value);
    let mut title = normalized
        .trim()
        .trim_start_matches('\u{feff}')
        .trim()
        .to_owned();
    loop {
        // Some text exports wrap every chapter heading in separator marks,
        // such as `=== 第1章 标题 ===`. They are presentation noise rather
        // than part of the heading grammar, so remove them before parsing.
        let without_separators = title
            .trim()
            .trim_matches(is_heading_separator)
            .trim()
            .to_owned();
        if without_separators != title {
            title = without_separators;
            continue;
        }
        let without_hashes = title.trim_start_matches('#').trim_start().to_owned();
        if without_hashes != title {
            title = without_hashes;
            continue;
        }
        if let Some(remainder) = title.strip_prefix("正文") {
            let remainder = remainder.trim_start();
            if remainder.is_empty() || looks_like_heading_start(remainder) {
                title = remainder.to_owned();
                continue;
            }
        }
        if let Some((open, close)) = matching_outer_brackets(&title) {
            let inner = title[open.len_utf8()..title.len() - close.len_utf8()]
                .trim()
                .to_owned();
            title = inner;
            continue;
        }
        if let Some((_, close_index, remainder)) = leading_bracket_prefix(&title) {
            if looks_like_heading_start(remainder) {
                title = remainder.to_owned();
                continue;
            }
            let _ = close_index;
        }
        break;
    }
    title
}

fn is_heading_separator(character: char) -> bool {
    matches!(
        character,
        '=' | '＝' | '-' | '—' | '–' | '_' | '*' | '＊' | '~' | '～'
    )
}

fn matching_outer_brackets(value: &str) -> Option<(char, char)> {
    let mut chars = value.chars();
    let open = chars.next()?;
    let close = match open {
        '【' => '】',
        '〖' => '〗',
        '《' => '》',
        _ => return None,
    };
    value.ends_with(close).then_some((open, close))
}

fn leading_bracket_prefix(value: &str) -> Option<(char, usize, &str)> {
    let open = value.chars().next()?;
    let close = match open {
        '【' => '】',
        '〖' => '〗',
        '《' => '》',
        _ => return None,
    };
    let close_index = value.find(close)?;
    let remainder = value[close_index + close.len_utf8()..].trim_start();
    (!remainder.is_empty()).then_some((open, close_index, remainder))
}

fn looks_like_heading_start(value: &str) -> bool {
    value.chars().next().is_some_and(|character| {
        matches!(
            character,
            '第' | '卷'
                | '部'
                | '序'
                | '楔'
                | '引'
                | '尾'
                | '番'
                | '外'
                | '终'
                | '正'
                | '('
                | '（'
                | 'C'
                | 'c'
                | 'E'
                | 'e'
                | 'V'
                | 'v'
                | 'B'
                | 'b'
                | 'P'
                | 'p'
        )
    })
}

fn parse_chinese_prefix(value: &str, marker: char) -> Option<(u32, &str)> {
    let value = value.trim();
    let remainder = value.strip_prefix('第')?;
    let marker_index = remainder.find(marker)?;
    let number_text = remainder[..marker_index].trim();
    if number_text.is_empty() {
        return None;
    }
    let number = parse_number(number_text)?;
    Some((number, &remainder[marker_index + marker.len_utf8()..]))
}

fn parse_chinese_volume_prefix(value: &str, marker: char) -> Option<(u32, &str)> {
    let value = value.trim();
    if let Some(parsed) = parse_chinese_prefix(value, marker) {
        return Some(parsed);
    }
    let remainder = value.strip_prefix(marker)?.trim_start();
    let mut parsed = None;
    for (index, character) in remainder.char_indices() {
        let end = index + character.len_utf8();
        if let Some(number) = parse_number(&remainder[..end]) {
            parsed = Some((number, &remainder[end..]));
        }
    }
    parsed
}

fn parse_embedded_chinese_chapter(value: &str) -> Option<(u32, &str)> {
    for (index, character) in value.char_indices() {
        if character != '第' {
            continue;
        }
        let candidate = &value[index..];
        if let Some(parsed) = parse_chinese_prefix(candidate, '章')
            .or_else(|| parse_chinese_prefix(candidate, '回'))
            .or_else(|| parse_chinese_prefix(candidate, '话'))
            .or_else(|| parse_chinese_prefix(candidate, '节'))
            .or_else(|| parse_chinese_prefix(candidate, '幕'))
        {
            return Some(parsed);
        }
    }
    None
}

fn parse_episode_section(value: &str) -> Option<(u32, &str)> {
    let (_, remainder) = parse_chinese_prefix(value, '集')?;
    parse_embedded_chinese_chapter(remainder)
}

fn parse_collection_chapter(value: &str) -> Option<(u32, &str)> {
    let marker_index = value.find('第')?;
    if marker_index == 0 {
        return None;
    }
    let prefix = value[..marker_index].trim();
    if !is_episode_collection_prefix(prefix) {
        return None;
    }
    parse_embedded_chinese_chapter(&value[marker_index..])
}

fn is_episode_collection_prefix(value: &str) -> bool {
    let normalized = normalize_full_width(value).trim().to_owned();
    let lower = normalized.to_ascii_lowercase();
    let starts_with_label = |label: &str| {
        normalized.strip_prefix(label).is_some_and(|remainder| {
            remainder.is_empty()
                || remainder.chars().next().is_some_and(|character| {
                    character.is_whitespace() || ":：·.．—–-".contains(character)
                })
        })
    };
    starts_with_label("短篇集")
        || starts_with_label("短篇")
        || starts_with_label("番外")
        || starts_with_label("外传")
        || lower.starts_with("side story")
        || lower.starts_with("another side story")
        || lower.starts_with("extra story")
}

fn parse_bare_chinese_prefix(value: &str, marker: char) -> Option<(u32, &str)> {
    let value = value.trim();
    if value.starts_with('第') {
        return None;
    }
    let marker_index = value.find(marker)?;
    let number_text = value[..marker_index].trim();
    if number_text.is_empty() || !is_chinese_number_text(number_text) {
        return None;
    }
    let character_count = number_text.chars().count();
    if character_count < 2
        && !number_text
            .chars()
            .next()
            .is_some_and(|character| matches!(character, '十' | '拾' | '廿' | '卅'))
    {
        return None;
    }
    let number = parse_number(number_text)?;
    Some((number, &value[marker_index + marker.len_utf8()..]))
}

fn is_chinese_number_text(value: &str) -> bool {
    value.chars().all(|character| {
        matches!(
            character,
            '零' | '〇'
                | '一'
                | '壹'
                | '二'
                | '两'
                | '貳'
                | '贰'
                | '三'
                | '叁'
                | '參'
                | '四'
                | '肆'
                | '五'
                | '伍'
                | '六'
                | '陆'
                | '陸'
                | '七'
                | '柒'
                | '八'
                | '捌'
                | '九'
                | '玖'
                | '十'
                | '拾'
                | '百'
                | '佰'
                | '千'
                | '仟'
                | '万'
                | '萬'
                | '亿'
                | '億'
                | '廿'
                | '卅'
                | '卌'
        )
    })
}

fn parse_parenthesized_chinese_chapter(value: &str) -> Option<u32> {
    let value = value.trim();
    let (open, close) = match value.chars().next()? {
        '(' => ('(', ')'),
        '（' => ('（', '）'),
        _ => return None,
    };
    let close_index = value.find(close)?;
    let inner = &value[open.len_utf8()..close_index];
    let inner = inner.trim();
    if !is_chinese_number_text(inner) {
        return None;
    }
    parse_number(inner)
}

fn is_special_chapter_suffix(value: &str) -> bool {
    value
        .split(|character: char| character.is_whitespace() || ":：—–-".contains(character))
        .filter(|part| !part.is_empty())
        .any(is_special_chapter_label)
}

fn is_special_chapter_label(value: &str) -> bool {
    let value = value.trim();
    if matches!(
        value,
        "序章" | "序幕" | "楔子" | "引子" | "尾声" | "终章" | "番外" | "外传"
    ) {
        return true;
    }
    // Web-novel extras commonly carry a descriptive title (`番外 成婚`)
    // instead of the numbered/separator forms handled below.
    if value
        .strip_prefix("番外")
        .is_some_and(|suffix| !suffix.trim().is_empty())
    {
        return true;
    }
    for prefix in [
        "序章", "序幕", "楔子", "引子", "尾声", "终章", "番外", "外传",
    ] {
        let Some(suffix) = value.strip_prefix(prefix) else {
            continue;
        };
        let suffix = suffix.trim();
        if suffix.is_empty() {
            return true;
        }
        if suffix.chars().all(|character| {
            character.is_ascii_digit() || is_chinese_number_text(&character.to_string())
        }) && parse_number(suffix).is_some()
        {
            return true;
        }
        if suffix
            .chars()
            .next()
            .is_some_and(|character| ":：·.．—–-".contains(character))
        {
            return true;
        }
    }
    false
}

fn is_bracketed_volume_title(value: &str) -> bool {
    let trimmed = value.trim();
    let Some((open, close)) = matching_outer_brackets(trimmed) else {
        return false;
    };
    let inner = trimmed[open.len_utf8()..trimmed.len() - close.len_utf8()].trim();
    inner.chars().count() > 1
        && inner
            .chars()
            .next_back()
            .is_some_and(|character| matches!(character, '篇' | '部' | '卷'))
}

fn is_non_story_heading(value: &str) -> bool {
    ["预告", "灵异档案", "编者语"]
        .iter()
        .any(|cue| value.trim_start().starts_with(cue))
}

fn is_source_site_heading_noise(value: &str) -> bool {
    if !value.contains("免费阅读") {
        return false;
    }
    value.starts_with('第')
        || value.starts_with('卷')
        || value.to_ascii_lowercase().starts_with("chapter")
}

fn parse_english_prefix(value: &str, prefixes: &[&str]) -> Option<(Option<u32>, usize)> {
    let lower = value.to_ascii_lowercase();
    for prefix in prefixes {
        if !lower.starts_with(prefix) {
            continue;
        }
        let after = value.get(prefix.len()..)?;
        if !after.is_empty()
            && !after.chars().next().is_some_and(|character| {
                character.is_ascii_whitespace() || ":.-—–".contains(character)
            })
        {
            continue;
        }
        let token = after
            .trim_start_matches(|character: char| {
                character.is_ascii_whitespace() || ":.-—–".contains(character)
            })
            .split(|character: char| character.is_ascii_whitespace() || ":—–-".contains(character))
            .next()
            .unwrap_or_default();
        let number = parse_number(token);
        return Some((number, prefix.len()));
    }
    None
}

fn parse_short_numeric(value: &str) -> Option<(u32, usize)> {
    let separator = value
        .char_indices()
        .find(|(_, character)| matches!(character, '.' | '．' | ')' | '）'))
        .map(|(index, character)| (index, character.len_utf8()))?;
    let number = &value[..separator.0];
    let rest = &value[separator.0 + separator.1..];
    if number.len() > 5 || !number.chars().all(|character| character.is_ascii_digit()) {
        return None;
    }
    let number = number.parse::<u32>().ok()?;
    if rest.trim().is_empty() {
        return None;
    }
    Some((number, separator.0 + separator.1))
}

fn parse_number(value: &str) -> Option<u32> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let normalized = normalize_full_width(value);
    if normalized
        .chars()
        .all(|character| character.is_ascii_digit())
    {
        return normalized.parse().ok();
    }
    let upper = normalized.to_ascii_uppercase();
    if let Some(number) = roman_number(&upper) {
        return Some(number);
    }
    let words = [
        ("ZERO", 0),
        ("ONE", 1),
        ("TWO", 2),
        ("THREE", 3),
        ("FOUR", 4),
        ("FIVE", 5),
        ("SIX", 6),
        ("SEVEN", 7),
        ("EIGHT", 8),
        ("NINE", 9),
        ("TEN", 10),
        ("ELEVEN", 11),
        ("TWELVE", 12),
        ("THIRTEEN", 13),
        ("FOURTEEN", 14),
        ("FIFTEEN", 15),
        ("SIXTEEN", 16),
        ("SEVENTEEN", 17),
        ("EIGHTEEN", 18),
        ("NINETEEN", 19),
        ("TWENTY", 20),
    ];
    if let Some((_, number)) = words.iter().find(|(word, _)| *word == upper) {
        return Some(*number);
    }
    if let Some((first, base)) = normalized
        .chars()
        .next()
        .and_then(|character| match character {
            '廿' => Some((character, 20_u32)),
            '卅' => Some((character, 30_u32)),
            '卌' => Some((character, 40_u32)),
            _ => None,
        })
    {
        let suffix = &normalized[first.len_utf8()..];
        return if suffix.is_empty() {
            Some(base)
        } else {
            parse_number(suffix).map(|number| base.saturating_add(number))
        };
    }
    let digits = [
        ('零', 0),
        ('〇', 0),
        ('一', 1),
        ('壹', 1),
        ('二', 2),
        ('两', 2),
        ('貳', 2),
        ('贰', 2),
        ('三', 3),
        ('叁', 3),
        ('參', 3),
        ('四', 4),
        ('肆', 4),
        ('五', 5),
        ('伍', 5),
        ('六', 6),
        ('陆', 6),
        ('陸', 6),
        ('七', 7),
        ('柒', 7),
        ('八', 8),
        ('捌', 8),
        ('九', 9),
        ('玖', 9),
    ];
    if normalized.chars().all(|character| {
        digits.iter().any(|(digit, _)| *digit == character)
            || matches!(
                character,
                '十' | '拾' | '百' | '佰' | '千' | '仟' | '万' | '萬' | '亿' | '億'
            )
    }) {
        let mut total = 0_u32;
        let mut section = 0_u32;
        let mut current = 0_u32;
        for character in normalized.chars() {
            if let Some((_, digit)) = digits.iter().find(|(known, _)| *known == character) {
                current = *digit;
                continue;
            }
            let unit = match character {
                '十' | '拾' => 10,
                '百' | '佰' => 100,
                '千' | '仟' => 1_000,
                '万' | '萬' => 10_000,
                '亿' | '億' => 100_000_000,
                _ => 1,
            };
            if unit >= 10_000 {
                section = section.saturating_add(current);
                total = total.saturating_add(section.saturating_mul(unit));
                section = 0;
                current = 0;
            } else {
                section = section.saturating_add(if current == 0 { unit } else { current * unit });
                current = 0;
            }
        }
        return Some(total.saturating_add(section).saturating_add(current));
    }
    None
}

fn roman_number(value: &str) -> Option<u32> {
    if value.is_empty() || !value.chars().all(|character| "IVXLCDM".contains(character)) {
        return None;
    }
    let mut total = 0_i32;
    let mut previous = 0_i32;
    for character in value.chars().rev() {
        let current = match character {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            'D' => 500,
            'M' => 1_000,
            _ => return None,
        };
        if current < previous {
            total -= current;
        } else {
            total += current;
            previous = current;
        }
    }
    (total > 0).then_some(total as u32)
}

fn normalize_full_width(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '\u{3000}' => ' ',
            '\u{FF01}'..='\u{FF5E}' => {
                char::from_u32(character as u32 - 0xfee0).unwrap_or(character)
            }
            _ => character,
        })
        .collect()
}

fn directory_prefix(lines: &[SourceLine<'_>], marks: &[BoundaryMark]) -> bool {
    let first_nonblank = lines
        .iter()
        .enumerate()
        .find(|(_, line)| !line.content.trim().is_empty())
        .map(|(_, line)| normalize_full_width(line.content.trim()).to_ascii_lowercase());
    if !matches!(
        first_nonblank.as_deref(),
        Some("目录" | "contents" | "table of contents")
    ) {
        return false;
    }
    let mut recognized = 0;
    let mut previous_line = None;
    for mark in marks {
        if mark.kind == MarkKind::Chapter {
            if previous_line.is_some_and(|previous| mark.line_index <= previous + 2) {
                recognized += 1;
            }
            previous_line = Some(mark.line_index);
        }
    }
    recognized > 0
}

fn directory_end_line(lines: &[SourceLine<'_>], marks: &[BoundaryMark]) -> usize {
    let mut previous = None;
    let mut end = 0;
    for mark in marks.iter().filter(|mark| mark.kind == MarkKind::Chapter) {
        let contiguous = previous.is_none_or(|line| {
            (line + 1..mark.line_index).all(|index| {
                lines
                    .get(index)
                    .is_none_or(|source_line| source_line.content.trim().is_empty())
            })
        });
        if !contiguous {
            break;
        }
        end = mark.line_index;
        previous = Some(mark.line_index);
    }
    end
}

fn build_nodes(
    text: &str,
    lines: &[SourceLine<'_>],
    marks: Vec<BoundaryMark>,
    warnings: &mut Vec<String>,
    options: &SplitOptions,
) -> Result<Vec<DocumentNode>, SplitError> {
    if marks.is_empty() {
        return Ok(Vec::new());
    }
    let mut nodes = Vec::new();
    let mut cursor = 0;
    let mut pending: Option<(usize, BoundaryMark)> = None;
    let mut volume_index = 0_usize;
    let mut chapter_index = 0_usize;
    let mut current_volume: Option<(usize, Option<u32>)> = None;
    let mut seen_titles = HashSet::new();
    let mut last_chapter_number: HashMap<Option<usize>, u32> = HashMap::new();
    let mut seen_chapter_number: HashMap<Option<usize>, BTreeMap<u32, usize>> = HashMap::new();

    for mark in marks {
        if mark.start < cursor || mark.line_end > text.len() || mark.start > mark.line_end {
            continue;
        }
        if let Some((start, previous)) = pending.take() {
            let kind = node_kind(&previous, start == 0, mark.start == text.len());
            if !(start == mark.start && previous.rule == "volume-matter") {
                nodes.push(node_from_mark(
                    text,
                    start,
                    mark.start,
                    &previous,
                    kind,
                    current_volume,
                    chapter_index,
                ));
            }
            if previous.kind == MarkKind::Chapter {
                chapter_index += 1;
            }
        } else if cursor < mark.start {
            nodes.push(matter_node(
                text,
                cursor,
                mark.start,
                if cursor == 0 {
                    DocumentNodeKind::FrontMatter
                } else {
                    DocumentNodeKind::Matter
                },
                current_volume,
            ));
        }
        if mark.kind == MarkKind::Volume {
            volume_index += 1;
            current_volume = Some((volume_index, mark.volume_number));
            nodes.push(node_from_mark(
                text,
                mark.start,
                mark.line_end,
                &mark,
                DocumentNodeKind::Volume,
                current_volume,
                chapter_index,
            ));
            cursor = mark.line_end;
            if mark.line_end < text.len() {
                pending = Some((
                    mark.line_end,
                    BoundaryMark {
                        kind: MarkKind::Matter,
                        title: String::new(),
                        score: 0,
                        rule: "volume-matter".to_owned(),
                        ..mark.clone()
                    },
                ));
            }
            continue;
        }
        if mark.kind == MarkKind::Chapter
            && let Some(number) = mark.volume_number
            && current_volume.and_then(|(_, current)| current) != Some(number)
        {
            volume_index += 1;
            current_volume = Some((volume_index, Some(number)));
        }
        let title_key = semantic_title(&mark.title);
        if !title_key.is_empty() && !seen_titles.insert(title_key) {
            warnings.push(format!("duplicate chapter title detected: {}", mark.title));
        }
        // Collection chapters restart their local numbering for every
        // collection (`Each Stories`, `Another Side Story ... 上/下`, ...).
        // The collection title is the scope, so comparing those numbers with
        // the surrounding volume would create false reset/duplicate warnings
        // and force an otherwise unambiguous book into manual confirmation.
        if mark.kind == MarkKind::Chapter
            && mark.rule != "chinese-collection-chapter"
            && let Some(number) = mark.chapter_number
        {
            let volume_key = current_volume.map(|(index, _)| index);
            if let Some(previous) = last_chapter_number.insert(volume_key, number) {
                if number > previous.saturating_add(1) {
                    warnings.push(format!(
                        "chapter numbering jumps from {previous} to {number}{}",
                        volume_key
                            .map(|index| format!(" in volume {index}"))
                            .unwrap_or_default()
                    ));
                } else if number < previous {
                    warnings.push(format!(
                        "chapter numbering resets or goes backwards at {}",
                        mark.title
                    ));
                }
            }
            let entries = seen_chapter_number.entry(volume_key).or_default();
            if entries.insert(number, mark.line_index).is_some() {
                warnings.push(format!("duplicate chapter number detected: {number}"));
            }
        }
        pending = Some((mark.start, mark));
        cursor = pending.as_ref().map(|(start, _)| *start).unwrap_or(cursor);
    }
    if let Some((start, previous)) = pending {
        let kind = node_kind(&previous, start == 0, true);
        nodes.push(node_from_mark(
            text,
            start,
            text.len(),
            &previous,
            kind,
            current_volume,
            chapter_index,
        ));
    } else if cursor < text.len() {
        nodes.push(matter_node(
            text,
            cursor,
            text.len(),
            DocumentNodeKind::BackMatter,
            current_volume,
        ));
    }
    if nodes.iter().any(DocumentNode::is_empty) {
        warnings.push(
            "an empty chapter boundary was detected; review the preview before saving".to_owned(),
        );
    }
    if nodes.len() > options.max_nodes {
        return Err(SplitError::TooManyNodes {
            maximum: options.max_nodes,
        });
    }
    let _ = lines;
    Ok(nodes)
}

fn node_kind(mark: &BoundaryMark, at_start: bool, at_end: bool) -> DocumentNodeKind {
    if mark.rule == "volume-matter" {
        return DocumentNodeKind::VolumeMatter;
    }
    match mark.kind {
        MarkKind::Volume => DocumentNodeKind::Volume,
        MarkKind::Chapter => DocumentNodeKind::Chapter,
        MarkKind::FrontMatter => DocumentNodeKind::FrontMatter,
        MarkKind::BackMatter => DocumentNodeKind::BackMatter,
        MarkKind::Matter if at_start => DocumentNodeKind::FrontMatter,
        MarkKind::Matter if at_end => DocumentNodeKind::BackMatter,
        MarkKind::Matter => DocumentNodeKind::Matter,
    }
}

fn node_from_mark(
    text: &str,
    start: usize,
    end: usize,
    mark: &BoundaryMark,
    kind: DocumentNodeKind,
    current_volume: Option<(usize, Option<u32>)>,
    chapter_index: usize,
) -> DocumentNode {
    DocumentNode {
        kind: kind.clone(),
        title: (!mark.title.is_empty()).then(|| mark.title.clone()),
        text: text[start..end].to_owned(),
        byte_start: start,
        byte_end: end,
        volume_number: mark
            .volume_number
            .or_else(|| current_volume.and_then(|(_, number)| number)),
        chapter_number: mark.chapter_number,
        volume_index: current_volume.map(|(index, _)| index),
        chapter_index: (kind == DocumentNodeKind::Chapter).then_some(chapter_index),
        rule: mark.rule.clone(),
        score: mark.score,
    }
}

fn matter_node(
    text: &str,
    start: usize,
    end: usize,
    kind: DocumentNodeKind,
    current_volume: Option<(usize, Option<u32>)>,
) -> DocumentNode {
    DocumentNode {
        kind,
        title: None,
        text: text[start..end].to_owned(),
        byte_start: start,
        byte_end: end,
        volume_number: current_volume.and_then(|(_, number)| number),
        chapter_number: None,
        volume_index: current_volume.map(|(index, _)| index),
        chapter_index: None,
        rule: "unmatched-text".to_owned(),
        score: 0,
    }
}

fn whole_document_node(text: &str, directory: bool) -> DocumentNode {
    DocumentNode {
        kind: DocumentNodeKind::WholeDocument,
        title: None,
        text: text.to_owned(),
        byte_start: 0,
        byte_end: text.len(),
        volume_number: None,
        chapter_number: None,
        volume_index: None,
        chapter_index: None,
        rule: if directory {
            "directory-confirmation".to_owned()
        } else {
            "no-match-confirmation".to_owned()
        },
        score: 0,
    }
}

fn semantic_title(title: &str) -> String {
    let normalized = normalize_heading_title(title);
    if let Some((_, remainder)) = parse_chinese_prefix(&normalized, '章')
        .or_else(|| parse_chinese_prefix(&normalized, '回'))
        .or_else(|| parse_chinese_prefix(&normalized, '话'))
        .or_else(|| parse_chinese_prefix(&normalized, '节'))
        .or_else(|| parse_chinese_prefix(&normalized, '幕'))
        .or_else(|| parse_chinese_prefix(&normalized, '集'))
        .or_else(|| parse_bare_chinese_prefix(&normalized, '章'))
        .or_else(|| parse_bare_chinese_prefix(&normalized, '回'))
        .or_else(|| parse_bare_chinese_prefix(&normalized, '话'))
        .or_else(|| parse_bare_chinese_prefix(&normalized, '节'))
        .or_else(|| parse_bare_chinese_prefix(&normalized, '幕'))
    {
        return remainder
            .trim_start_matches(|character: char| {
                character.is_ascii_whitespace() || ":.-—–".contains(character)
            })
            .to_ascii_lowercase();
    }
    let lower = normalized.to_ascii_lowercase();
    for prefix in ["chapter", "ch.", "chap."] {
        if lower.starts_with(prefix) {
            return normalized[prefix.len()..]
                .trim_start_matches(|character: char| {
                    character.is_ascii_whitespace() || ":.-—–".contains(character)
                })
                .split_once(|character: char| {
                    character.is_ascii_whitespace() || ":—–-".contains(character)
                })
                .map(|(_, rest)| rest)
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
        }
    }
    lower
}

fn choose_preset(scores: &[PresetScore], requested: SplitPreset) -> SplitPreset {
    if requested != SplitPreset::Auto {
        return requested;
    }
    scores
        .iter()
        .filter(|score| score.preset != SplitPreset::Auto && score.score > 0)
        .max_by_key(|score| score.score)
        .map(|score| score.preset)
        .unwrap_or(SplitPreset::Auto)
}

fn digest(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_lossless(text: &str, options: SplitOptions) -> SplitPreview {
        let preview = preview(text, &options).expect("preview");
        assert_eq!(preview.reconstruct(), text);
        for pair in preview.nodes.windows(2) {
            assert_eq!(pair[0].byte_end, pair[1].byte_start);
        }
        assert_eq!(preview.nodes.first().map(|node| node.byte_start), Some(0));
        assert_eq!(
            preview.nodes.last().map(|node| node.byte_end),
            Some(text.len())
        );
        preview
    }

    #[test]
    fn mixed_chinese_english_and_matter_is_lossless() {
        let text = "前言\n说明。\n第一卷 雨路\n卷前记\n第一章 雨夜\n正文\n第贰章 清晨\n正文\nVolume II: The Return\nChapter I — Arrival\nText\n尾声\n结束\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 4);
        assert_eq!(preview.volume_count, 2);
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.kind == DocumentNodeKind::FrontMatter)
        );
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.kind == DocumentNodeKind::VolumeMatter)
        );
    }

    #[test]
    fn supports_uppercase_full_width_roman_and_word_numbers() {
        let text =
            "第壹章 开始\nA\n第１２章 全角\nB\nCHAPTER IV — Roman\nC\nCHAPTER TWENTY — Word\nD\n";
        let preview = assert_lossless(text, SplitOptions::default());
        let numbers = preview
            .nodes
            .iter()
            .filter_map(|node| node.chapter_number)
            .collect::<Vec<_>>();
        assert_eq!(numbers, vec![1, 12, 4, 20]);
    }

    #[test]
    fn trailing_volume_header_does_not_create_an_empty_node() {
        let preview = assert_lossless("第一卷", SplitOptions::default());
        assert_eq!(preview.nodes.len(), 1);
        assert!(preview.nodes.iter().all(|node| !node.text.is_empty()));
    }

    #[test]
    fn same_line_volume_and_chapter_share_one_protected_node() {
        let preview = assert_lossless(
            "第一卷 第一章\na\n第一卷 第二章\nb",
            SplitOptions::default(),
        );
        assert_eq!(preview.chapter_count, 2);
        assert_eq!(preview.volume_count, 1);
        assert!(
            preview
                .nodes
                .iter()
                .all(|node| node.kind != DocumentNodeKind::Volume)
        );
        assert!(
            preview
                .nodes
                .iter()
                .all(|node| node.volume_index == Some(1))
        );
    }

    #[test]
    fn bare_volume_prefix_supports_embedded_chapters_and_specials() {
        let text = "卷一 白蛇妖仙 引子\n引子正文\n卷一 白蛇妖仙 第一章 医大女鬼\n正文\n卷一 白蛇妖仙 第二章 魅影\n正文\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 3);
        assert_eq!(preview.volume_count, 1);
        assert_eq!(
            preview
                .nodes
                .iter()
                .filter(|node| node.kind == DocumentNodeKind::Chapter)
                .map(|node| node.chapter_number)
                .collect::<Vec<_>>(),
            vec![None, Some(1), Some(2)]
        );
        assert!(
            preview
                .nodes
                .iter()
                .all(|node| node.volume_index == Some(1))
        );
    }

    #[test]
    fn supports_compatible_heading_variants() {
        let text = "# 正文 第一章 风起\n正文一\n【女神攻略】第二章 目睹\n正文二\n十一章 暗流\n正文三\n廿一节 转折\n正文四\n第一集 奔向黎明 第一节 破晓\n正文五\n（五）回望\n正文六\n第六话 余波\n正文七\n第七幕 决战\n正文八\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 8);
        assert_eq!(
            preview
                .nodes
                .iter()
                .filter(|node| node.kind == DocumentNodeKind::Chapter)
                .map(|node| node.chapter_number)
                .collect::<Vec<_>>(),
            vec![
                Some(1),
                Some(2),
                Some(11),
                Some(21),
                Some(1),
                Some(5),
                Some(6),
                Some(7)
            ]
        );
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.rule == "chinese-episode-section")
        );
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.rule == "chinese-parenthesized")
        );
    }

    #[test]
    fn supports_separator_wrapped_chinese_headings() {
        let text = "简介\n=== 第1章 英文 ===\n正文一\n=== 第2章 qq衣物 ===\n正文二\n===第3章 女仆装===\n正文三\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 3);
        assert_eq!(
            preview
                .nodes
                .iter()
                .filter(|node| node.kind == DocumentNodeKind::Chapter)
                .map(|node| node.chapter_number)
                .collect::<Vec<_>>(),
            vec![Some(1), Some(2), Some(3)]
        );
        assert_eq!(
            preview
                .nodes
                .iter()
                .filter(|node| node.kind == DocumentNodeKind::Chapter)
                .map(|node| node.title.as_deref().unwrap_or_default())
                .collect::<Vec<_>>(),
            vec![
                "=== 第1章 英文 ===",
                "=== 第2章 qq衣物 ===",
                "===第3章 女仆装==="
            ]
        );
    }

    #[test]
    fn recognizes_numbered_chapters_inside_story_collections() {
        let text = "第五卷 尾声\n正文\n第五卷 后记\n作者说明\n第五卷 插图\n短篇集 Each Stories 第1话 荷包蛋\n短篇正文一\n短篇集 Each Stories 第2话 迟到\n短篇正文二\nAnother Side Story 三岛柚叶 第1话 日常\n外传正文\n";
        let preview = assert_lossless(text, SplitOptions::default());
        let chapter_titles = preview
            .nodes
            .iter()
            .filter(|node| node.kind == DocumentNodeKind::Chapter)
            .filter_map(|node| node.title.as_deref())
            .collect::<Vec<_>>();
        assert_eq!(chapter_titles.len(), 4);
        assert!(chapter_titles.contains(&"短篇集 Each Stories 第1话 荷包蛋"));
        assert!(chapter_titles.contains(&"短篇集 Each Stories 第2话 迟到"));
        assert!(chapter_titles.contains(&"Another Side Story 三岛柚叶 第1话 日常"));
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.rule == "chinese-collection-chapter")
        );
    }

    #[test]
    fn embedded_collection_markers_in_prose_are_not_chapters() {
        let text = "第一章 开始\n短篇集里的角色提到第1话，但这仍然是正文。\n第二章 继续\n正文。\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 2);
        assert!(
            !preview
                .nodes
                .iter()
                .any(|node| node.rule == "chinese-collection-chapter")
        );
    }

    #[test]
    fn recognizes_book_episode_volume_headers_without_promoting_rule_lines() {
        let text = "《测试书》第一集 开始篇 作者：甲\n公告\n公告正文\n规定1第一条\n规则正文一\n規定２第二条\n规则正文二\n《测试书》第二集 续篇 作者：甲\n第一章 新的开始\n章节正文\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 1);
        assert_eq!(preview.volume_count, 2);
        assert_eq!(
            preview
                .nodes
                .iter()
                .filter(|node| node.kind == DocumentNodeKind::Chapter)
                .map(|node| node.title.as_deref().unwrap_or_default())
                .collect::<Vec<_>>(),
            vec!["第一章 新的开始"]
        );
        assert_eq!(
            preview
                .nodes
                .iter()
                .filter(|node| node.kind == DocumentNodeKind::Volume)
                .count(),
            2
        );
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.kind == DocumentNodeKind::FrontMatter)
        );
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.text.contains("规定1第一条") && node.text.contains("規定２第二条"))
        );
    }

    #[test]
    fn prose_mentions_of_non_story_cues_do_not_create_boundaries() {
        let text = "第一章 开始\n正文里提到预告，但这里仍然属于本章。\n第二章 继续\n正文。\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 2);
        assert!(
            preview
                .nodes
                .iter()
                .all(|node| node.kind == DocumentNodeKind::Chapter)
        );
        assert!(
            preview
                .nodes
                .iter()
                .all(|node| node.rule != "non-story-heading")
        );
    }

    #[test]
    fn non_story_volume_headings_are_boundaries_without_chapter_promotion() {
        let text = "卷二 灵异档案 白蛇异冢原形\n资料正文\n卷二 第一章 正文开始\n故事正文\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 1);
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.rule == "non-story-heading")
        );
        assert_eq!(preview.volume_count, 1);
    }

    #[test]
    fn non_story_cue_inside_a_real_chapter_title_stays_a_chapter() {
        let text = "第一章 死亡预告\n正文一\n第二章 真相\n正文二\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 2);
        assert_eq!(preview.nodes[0].title.as_deref(), Some("第一章 死亡预告"));
        assert!(
            preview
                .nodes
                .iter()
                .all(|node| node.kind == DocumentNodeKind::Chapter)
        );
    }

    #[test]
    fn repeated_source_heading_with_metadata_is_kept_as_matter() {
        let text = "第一章 起点\n作者：甲\n第一章 起点\n正文一\n第二章 继续\n正文二\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 2);
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.rule == "duplicate-heading-metadata")
        );
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.text.contains("作者：甲"))
        );
    }

    #[test]
    fn source_site_heading_noise_does_not_start_a_chapter() {
        let text = "第一章 起点\n正文一\n第1章 起点免费阅读：\n广告\n第二章 继续\n正文二\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 2);
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.rule == "source-site-heading-noise")
        );
    }

    #[test]
    fn bracketed_volumes_and_titled_extras_are_split_without_number_reset_warnings() {
        let text = "【天山篇】\n第一章 开端\n正文一\n【江南篇】\n第一章 转折\n正文二\n番外 成婚\n番外 命运\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 4);
        assert_eq!(preview.volume_count, 2);
        assert!(preview.warnings.is_empty());
        assert_eq!(
            preview
                .nodes
                .iter()
                .filter(|node| node.rule == "chinese-bracketed-volume")
                .count(),
            2
        );
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.title.as_deref() == Some("番外 成婚"))
        );
    }

    #[test]
    fn auto_numeric_series_ignores_indented_metadata_and_chinese_body_phrases() {
        let text = "001. One\n正文。\n第一集结束，片尾曲响起。\n002. Two\n正文。\n    003. 推荐条目\n003. Three\n正文。\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 3);
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.text.contains("第一集结束，片尾曲响起。"))
        );
        assert!(preview.nodes.iter().all(|node| {
            !node
                .title
                .as_deref()
                .is_some_and(|title| title.contains("推荐条目"))
        }));
        assert_eq!(preview.preset, SplitPreset::Auto);
    }

    #[test]
    fn numeric_lists_inside_explicit_chapters_stay_body_text() {
        let text =
            "第1章 开始\n正文。\n第2章 选择\n1. 选项一\n2. 选项二\n3. 选项三\n第3章 继续\n正文。\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 3);
        assert_eq!(
            preview
                .nodes
                .iter()
                .filter(|node| node.rule == "short-numeric")
                .count(),
            0
        );
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.text.contains("1. 选项一"))
        );
    }

    #[test]
    fn inline_trailing_heading_is_split_without_losing_source_bytes() {
        let text =
            "第一章 开始\n一句话结束。”第十三章 最后清算\n正文\n第十四章 收束\n尾声：归乡\n结束\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 4);
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.rule == "inline-chinese-chapter")
        );
        assert!(
            preview
                .nodes
                .iter()
                .any(|node| node.title.as_deref() == Some("尾声：归乡"))
        );
    }

    #[test]
    fn bom_prefixed_headings_after_file_boundaries_are_detected() {
        let preview = assert_lossless(
            "\u{feff}第1章 起点\n正文\n\u{feff}卷一 第一章 继续\n正文\n",
            SplitOptions::default(),
        );
        assert_eq!(preview.chapter_count, 2);
        assert!(
            preview
                .nodes
                .iter()
                .all(|node| node.kind == DocumentNodeKind::Chapter)
        );
    }

    #[test]
    fn duplicate_jump_and_volume_reset_are_warnings() {
        let text = "第一卷\n第1章 相同\nA\n第3章 相同\nB\n第二卷\n第1章 重置\nC\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert!(
            preview
                .warnings
                .iter()
                .any(|warning| warning.contains("jumps"))
        );
        assert!(
            preview
                .warnings
                .iter()
                .any(|warning| warning.contains("duplicate chapter title"))
        );
    }

    #[test]
    fn dates_and_numeric_body_do_not_become_headers() {
        let text = "说明\n2026年9月30日，正文中的数字。\n路牌写着 1.5 公里。\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 0);
        assert!(preview.requires_confirmation);
    }

    #[test]
    fn directory_entries_are_not_silently_promoted_to_chapters() {
        let text = "目录\n第一章\n第二章\n\n正文\n第一章\n真正的内容\n";
        let preview = assert_lossless(text, SplitOptions::default());
        assert!(preview.requires_confirmation);
        assert!(
            preview
                .warnings
                .iter()
                .any(|warning| warning.contains("directory-like"))
        );
        assert_ne!(
            preview.nodes.first().map(|node| &node.kind),
            Some(&DocumentNodeKind::Chapter)
        );
    }

    #[test]
    fn no_match_requires_whole_document_confirmation() {
        let preview = assert_lossless("没有章节标题的短文。\n", SplitOptions::default());
        assert_eq!(preview.nodes.len(), 1);
        assert_eq!(preview.nodes[0].kind, DocumentNodeKind::WholeDocument);
        assert!(preview.requires_confirmation);
        assert_eq!(
            preview.confirm().expect("confirm").reconstruct(),
            "没有章节标题的短文。\n"
        );
    }

    #[test]
    fn custom_rust_regex_has_strict_validation() {
        let mut options = SplitOptions {
            preset: SplitPreset::Custom,
            custom_pattern: Some(r"^Section\s+\d+.*$".to_owned()),
            ..SplitOptions::default()
        };
        let document_preview =
            assert_lossless("Section 1 One\nA\nSection 2 Two\nB", options.clone());
        assert_eq!(document_preview.chapter_count, 2);
        options.custom_pattern = Some(r"^Section\s+\d+".to_owned());
        assert_eq!(
            preview("Section 1 One\nA\nSection 2 Two\nB", &options)
                .expect("prefix regex")
                .chapter_count,
            2
        );
        options.custom_pattern = Some("^$".to_owned());
        assert!(matches!(
            preview("x", &options),
            Err(SplitError::CustomRegexZeroLength)
        ));
        options.custom_pattern = Some(r"(?=Chapter)".to_owned());
        assert!(matches!(
            preview("Chapter", &options),
            Err(SplitError::CustomRegexLookAround)
        ));
        options.custom_pattern = Some("[".to_owned());
        assert!(matches!(
            preview("x", &options),
            Err(SplitError::CustomRegexInvalid { .. })
        ));
    }

    #[test]
    fn cancellation_and_limits_are_observed() {
        let options = SplitOptions {
            max_input_bytes: 3,
            ..SplitOptions::default()
        };
        assert!(matches!(
            preview("1234", &options),
            Err(SplitError::InputTooLarge { .. })
        ));
        assert!(matches!(
            preview_with_cancellation("Chapter 1\ntext", &SplitOptions::default(), || true),
            Err(SplitError::Cancelled)
        ));
        let options = SplitOptions {
            max_chapters: 1,
            ..SplitOptions::default()
        };
        assert!(matches!(
            preview("第1章\na\n第2章\nb", &options),
            Err(SplitError::TooManyChapters { .. })
        ));
    }

    #[test]
    fn ten_thousand_chapter_synthetic_fixture_is_lossless() {
        let mut text = String::new();
        for chapter in 1..=10_000 {
            text.push_str(&format!("第{chapter}章\n正文{chapter}\n"));
        }
        let preview = assert_lossless(&text, SplitOptions::default());
        assert_eq!(preview.chapter_count, 10_000);
        assert_eq!(preview.input_byte_len, text.len());
    }

    #[test]
    fn forty_neutral_golden_cases_cover_common_header_shapes() {
        let cases = [
            ("第一章\na\n第二章\nb", 2),
            ("第壹章\na\n第贰章\nb", 2),
            ("第１章\na\n第２章\nb", 2),
            ("第一回\na\n第二回\nb", 2),
            ("第一节\na\n第二节\nb", 2),
            ("第十章\na\n第二十章\nb", 2),
            ("第百章\na\n第一百零一章\nb", 2),
            ("第一章：开端\na\n第二章：继续\nb", 2),
            ("序章\na\n第一章\nb", 2),
            ("楔子\na\n第一章\nb", 2),
            ("引子\na\n第一章\nb", 2),
            ("番外\na\n第一章\nb", 2),
            ("尾声\na\n第一章\nb", 2),
            ("Chapter 1\na\nChapter 2\nb", 2),
            ("CHAPTER 1 — Start\na\nCHAPTER 2 — Next\nb", 2),
            ("Chapter I\na\nChapter II\nb", 2),
            ("Chapter IV\na\nChapter V\nb", 2),
            ("Chapter One\na\nChapter Two\nb", 2),
            ("Chapter Ten\na\nChapter Eleven\nb", 2),
            ("Ch. 12\na\nCh. 13\nb", 2),
            ("Chap. 3: One\na\nChap. 4: Two\nb", 2),
            ("Volume I\nChapter 1\na\nChapter 2\nb", 2),
            ("Volume II: Return\nChapter I\na\nChapter II\nb", 2),
            ("Book One\nChapter 1\na\nChapter 2\nb", 2),
            ("Book 2\nChapter 1\na\nChapter 2\nb", 2),
            ("Part I\nChapter 1\na\nChapter 2\nb", 2),
            ("第一卷\n第1章\na\n第2章\nb", 2),
            ("第一部\n第1章\na\n第2章\nb", 2),
            ("第１卷 第１章\na\n第１卷 第２章\nb", 2),
            ("第二卷 第二章\na\n第二卷 第三章\nb", 2),
            ("前言\na\n第一章\nb", 1),
            ("前记\na\n第一章\nb", 1),
            ("后记\na\n第一章\nb", 1),
            ("附录\na\n第一章\nb", 1),
            ("Prologue\na\nChapter 1\nb", 2),
            ("Epilogue\na\nChapter 1\nb", 2),
            ("Extra 1\na\nChapter 1\nb", 2),
            ("Extra One\na\nChapter 1\nb", 2),
            ("第3章\na\n第5章\nb", 2),
            ("第2章 相同\na\n第3章 相同\nb", 2),
            ("第一章\r\na\r\n第二章\r\nb", 2),
        ];
        assert!(cases.len() >= 40);
        for (text, expected_chapters) in cases {
            let preview = preview(text, &SplitOptions::default()).expect("golden preview");
            assert_eq!(
                preview.chapter_count, expected_chapters,
                "fixture: {text:?}"
            );
            assert_eq!(preview.reconstruct(), text, "fixture: {text:?}");
        }
    }

    #[test]
    fn fifty_mib_resource_limit_is_measured_without_truncation() {
        let mut text = String::from("第一章\n");
        text.push_str(&"x".repeat(DEFAULT_MAX_SPLIT_BYTES.saturating_sub(text.len())));
        let preview = preview(&text, &SplitOptions::default()).expect("50 MiB preview");
        assert_eq!(preview.input_byte_len, DEFAULT_MAX_SPLIT_BYTES);
        assert_eq!(preview.reconstruct(), text);
    }
}
