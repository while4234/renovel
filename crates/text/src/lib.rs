//! Lossless TXT decoding used by both the native and web hosts.
//!
//! The decoder deliberately keeps the raw bytes separate from the UTF-8
//! working text.  No trimming, line-ending conversion, or Unicode
//! normalization happens here; those would make later source coordinates
//! impossible to audit against the imported file.

use encoding_rs::{BIG5, GB18030};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub mod chunk;
pub mod split;
pub use chunk::{TextPart, split_text_balanced};
pub use split::{
    DocumentNode, DocumentNodeKind, PresetScore, SplitDocument, SplitError, SplitOptions,
    SplitPreset, SplitPreview, preview as preview_split, preview_with_cancellation, split,
};

pub const DEFAULT_MAX_INPUT_BYTES: usize = 50 * 1024 * 1024;
const PREVIEW_CHAR_LIMIT: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EncodingKind {
    Utf8,
    Utf8Bom,
    Gb18030,
    Big5,
    Utf16Le,
    Utf16Be,
}

impl EncodingKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Gb18030 => "GB18030",
            Self::Big5 => "Big5",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
        }
    }

    pub fn parse_label(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "utf-8" | "utf8" => Some(Self::Utf8),
            "utf-8 bom" | "utf-8-bom" | "utf8-bom" => Some(Self::Utf8Bom),
            "gb18030" | "gbk" => Some(Self::Gb18030),
            "big5" | "big-5" => Some(Self::Big5),
            "utf-16 le" | "utf-16-le" | "utf16le" => Some(Self::Utf16Le),
            "utf-16 be" | "utf-16-be" | "utf16be" => Some(Self::Utf16Be),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DetectionConfidence {
    Certain,
    High,
    Low,
    ManualSelectionRequired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncodingCandidate {
    pub encoding: EncodingKind,
    pub score: u32,
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecodePreview {
    pub raw_sha256: String,
    pub byte_len: usize,
    pub suggested_encoding: Option<EncodingKind>,
    pub confidence: DetectionConfidence,
    pub candidates: Vec<EncodingCandidate>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecodedText {
    pub raw_sha256: String,
    pub raw_byte_len: usize,
    pub encoding: EncodingKind,
    pub working_text: String,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DecodeError {
    #[error("TXT input is empty")]
    EmptyInput,
    #[error("TXT input is {actual} bytes, exceeding the {maximum}-byte limit")]
    InputTooLarge { actual: usize, maximum: usize },
    #[error("{encoding} contains malformed bytes near byte {offset}")]
    Malformed {
        encoding: &'static str,
        offset: usize,
    },
    #[error("encoding selection is ambiguous; choose one of: {candidates}")]
    Ambiguous { candidates: String },
}

/// Inspect bytes without publishing a source revision.  The returned
/// previews are safe to show to a user before they confirm an ambiguous
/// legacy encoding.
pub fn inspect(bytes: &[u8], maximum: usize) -> Result<DecodePreview, DecodeError> {
    validate_size(bytes, maximum)?;
    let raw_sha256 = digest(bytes);
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let text = match decode_with_kind(bytes, EncodingKind::Utf8Bom) {
            Ok(text) => text,
            Err(error) => {
                return Ok(preview_for(
                    raw_sha256,
                    bytes,
                    None,
                    DetectionConfidence::ManualSelectionRequired,
                    Vec::new(),
                    Some(error.to_string()),
                ));
            }
        };
        return Ok(preview_for(
            raw_sha256,
            bytes,
            Some(EncodingKind::Utf8Bom),
            DetectionConfidence::Certain,
            vec![candidate(EncodingKind::Utf8Bom, &text)],
            None,
        ));
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let text = match decode_with_kind(bytes, EncodingKind::Utf16Le) {
            Ok(text) => text,
            Err(error) => {
                return Ok(preview_for(
                    raw_sha256,
                    bytes,
                    None,
                    DetectionConfidence::ManualSelectionRequired,
                    Vec::new(),
                    Some(error.to_string()),
                ));
            }
        };
        return Ok(preview_for(
            raw_sha256,
            bytes,
            Some(EncodingKind::Utf16Le),
            DetectionConfidence::Certain,
            vec![candidate(EncodingKind::Utf16Le, &text)],
            None,
        ));
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let text = match decode_with_kind(bytes, EncodingKind::Utf16Be) {
            Ok(text) => text,
            Err(error) => {
                return Ok(preview_for(
                    raw_sha256,
                    bytes,
                    None,
                    DetectionConfidence::ManualSelectionRequired,
                    Vec::new(),
                    Some(error.to_string()),
                ));
            }
        };
        return Ok(preview_for(
            raw_sha256,
            bytes,
            Some(EncodingKind::Utf16Be),
            DetectionConfidence::Certain,
            vec![candidate(EncodingKind::Utf16Be, &text)],
            None,
        ));
    }
    if let Some(text) = decode_strict_utf8(bytes) {
        return Ok(preview_for(
            raw_sha256,
            bytes,
            Some(EncodingKind::Utf8),
            DetectionConfidence::Certain,
            vec![candidate(EncodingKind::Utf8, text)],
            None,
        ));
    }

    let mut candidates = Vec::new();
    for encoding in [
        EncodingKind::Utf16Le,
        EncodingKind::Utf16Be,
        EncodingKind::Gb18030,
        EncodingKind::Big5,
    ] {
        if let Ok(text) = decode_strict(bytes, encoding) {
            candidates.push(candidate(encoding, &text));
        }
    }
    candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.score));
    let (suggested_encoding, confidence, warning) = match candidates.as_slice() {
        [] => (None, DetectionConfidence::ManualSelectionRequired, Some("No lossless decoder accepted these bytes; the file is malformed or uses an unsupported encoding.".to_owned())),
        [only] => (Some(only.encoding), DetectionConfidence::High, None),
        [first, second, ..] if first.score > second.score + 8 => (Some(first.encoding), DetectionConfidence::Low, Some("Multiple legacy decoders accepted this file. Confirm the suggested encoding in the preview.".to_owned())),
        [..] => (None, DetectionConfidence::ManualSelectionRequired, Some("Multiple legacy decoders accepted this file. Choose the encoding that produces the readable preview.".to_owned())),
    };
    Ok(preview_for(
        raw_sha256,
        bytes,
        suggested_encoding,
        confidence,
        candidates,
        warning,
    ))
}

/// Decode a confirmed choice and retain the exact raw hash and byte length.
/// Passing `None` accepts an automatic result only when the detector has one
/// clear candidate; ambiguous legacy files must be confirmed by the caller.
pub fn decode(
    bytes: &[u8],
    selection: Option<EncodingKind>,
    maximum: usize,
) -> Result<DecodedText, DecodeError> {
    validate_size(bytes, maximum)?;
    let kind = match selection {
        Some(kind) => kind,
        None => {
            let preview = inspect(bytes, maximum)?;
            if preview.confidence == DetectionConfidence::ManualSelectionRequired {
                let labels = preview
                    .candidates
                    .iter()
                    .map(|candidate| candidate.encoding.label())
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(DecodeError::Ambiguous { candidates: labels });
            }
            preview
                .suggested_encoding
                .ok_or_else(|| DecodeError::Ambiguous {
                    candidates: "unknown".to_owned(),
                })?
        }
    };
    let working_text = decode_with_kind(bytes, kind)?;
    Ok(DecodedText {
        raw_sha256: digest(bytes),
        raw_byte_len: bytes.len(),
        encoding: kind,
        working_text,
    })
}

fn validate_size(bytes: &[u8], maximum: usize) -> Result<(), DecodeError> {
    if bytes.is_empty() {
        return Err(DecodeError::EmptyInput);
    }
    if bytes.len() > maximum {
        return Err(DecodeError::InputTooLarge {
            actual: bytes.len(),
            maximum,
        });
    }
    Ok(())
}

fn decode_with_kind(bytes: &[u8], kind: EncodingKind) -> Result<String, DecodeError> {
    let payload = match kind {
        EncodingKind::Utf8Bom => bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes),
        EncodingKind::Utf16Le => bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes),
        EncodingKind::Utf16Be => bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes),
        _ => bytes,
    };
    decode_strict(payload, kind).map_err(|offset| DecodeError::Malformed {
        encoding: kind.label(),
        offset,
    })
}

fn decode_strict_utf8(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes).ok()
}

fn decode_strict(bytes: &[u8], kind: EncodingKind) -> Result<String, usize> {
    match kind {
        EncodingKind::Utf8 | EncodingKind::Utf8Bom => std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|error| error.valid_up_to()),
        EncodingKind::Gb18030 => GB18030
            .decode_without_bom_handling_and_without_replacement(bytes)
            .map(|text| text.into_owned())
            .ok_or_else(|| first_invalid_legacy_offset(bytes)),
        EncodingKind::Big5 => BIG5
            .decode_without_bom_handling_and_without_replacement(bytes)
            .map(|text| text.into_owned())
            .ok_or_else(|| first_invalid_legacy_offset(bytes)),
        EncodingKind::Utf16Le => decode_utf16(bytes, true),
        EncodingKind::Utf16Be => decode_utf16(bytes, false),
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<String, usize> {
    let (pairs, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(bytes.len().saturating_sub(1));
    }
    let units = pairs.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    let mut text = String::new();
    for (index, result) in std::char::decode_utf16(units).enumerate() {
        match result {
            Ok(character) => text.push(character),
            Err(_) => return Err(index * 2),
        }
    }
    Ok(text)
}

fn first_invalid_legacy_offset(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len().saturating_sub(1))
}

fn candidate(encoding: EncodingKind, text: &str) -> EncodingCandidate {
    let common = text
        .chars()
        .filter(|character| "的一是在不了有和人这中大为上个国我以要他时来用们生到作地于出就分对成会可主发年动同工也能下过子说产种面而方后多定行学法所民得经十三之进着等你好世界繁體中文".contains(*character))
        .count() as u32;
    let cjk = text
        .chars()
        .filter(|character| ('\u{3400}'..='\u{9fff}').contains(character))
        .count() as u32;
    let printable = text
        .chars()
        .filter(|character| !character.is_control())
        .count() as u32;
    EncodingCandidate {
        encoding,
        score: common.saturating_mul(8) + cjk.saturating_mul(2) + printable.min(32),
        preview: text.chars().take(PREVIEW_CHAR_LIMIT).collect(),
    }
}

fn preview_for(
    raw_sha256: String,
    bytes: &[u8],
    suggested_encoding: Option<EncodingKind>,
    confidence: DetectionConfidence,
    candidates: Vec<EncodingCandidate>,
    warning: Option<String>,
) -> DecodePreview {
    DecodePreview {
        raw_sha256,
        byte_len: bytes.len(),
        suggested_encoding,
        confidence,
        candidates,
        warning,
    }
}

fn digest(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_bom_is_detected_without_leaking_the_bom_into_working_text() {
        let bytes = [0xEF, 0xBB, 0xBF, b'A', b'\r', b'\n', 0xF0, 0x9F, 0x99, 0x82];
        let decoded = decode(&bytes, None, DEFAULT_MAX_INPUT_BYTES).expect("decode");
        assert_eq!(decoded.encoding, EncodingKind::Utf8Bom);
        assert_eq!(decoded.working_text, "A\r\n🙂");
    }

    #[test]
    fn legacy_encodings_are_lossless_when_selected() {
        let (gb_bytes, _, _) = GB18030.encode("你好，世界");
        let gb = decode(
            &gb_bytes,
            Some(EncodingKind::Gb18030),
            DEFAULT_MAX_INPUT_BYTES,
        )
        .expect("gb");
        assert_eq!(gb.working_text, "你好，世界");
        assert_eq!(
            decode(&gb_bytes, None, DEFAULT_MAX_INPUT_BYTES)
                .expect("automatic gb")
                .working_text,
            "你好，世界"
        );

        let (big5_bytes, _, _) = BIG5.encode("繁體中文");
        let big5 = decode(
            &big5_bytes,
            Some(EncodingKind::Big5),
            DEFAULT_MAX_INPUT_BYTES,
        )
        .expect("big5");
        assert_eq!(big5.working_text, "繁體中文");
        assert_eq!(
            decode(&big5_bytes, None, DEFAULT_MAX_INPUT_BYTES)
                .expect("automatic big5")
                .working_text,
            "繁體中文"
        );
    }

    #[test]
    fn utf16_bom_and_invalid_bytes_are_reported() {
        let bytes = "A\r\n🙂"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        let mut with_bom = vec![0xFF, 0xFE];
        with_bom.extend_from_slice(&bytes);
        assert_eq!(
            decode(&with_bom, None, DEFAULT_MAX_INPUT_BYTES)
                .expect("utf16")
                .working_text,
            "A\r\n🙂"
        );
        assert!(matches!(
            decode(
                &[0xFF, 0xFF, 0xFF],
                Some(EncodingKind::Utf8),
                DEFAULT_MAX_INPUT_BYTES
            ),
            Err(DecodeError::Malformed { .. })
        ));
    }

    #[test]
    fn preview_rejects_empty_and_oversized_inputs() {
        assert!(matches!(inspect(&[], 4), Err(DecodeError::EmptyInput)));
        assert!(matches!(
            inspect(&[0; 5], 4),
            Err(DecodeError::InputTooLarge { .. })
        ));
        let malformed =
            inspect(&[0xEF, 0xBB, 0xBF, 0xFF], DEFAULT_MAX_INPUT_BYTES).expect("malformed preview");
        assert_eq!(
            malformed.confidence,
            DetectionConfidence::ManualSelectionRequired
        );
        assert!(malformed.warning.is_some());
    }

    #[test]
    fn whitespace_and_combining_marks_are_preserved() {
        let text = "  e\u{301}\r\n  emoji 🙂  ";
        let decoded = decode(text.as_bytes(), None, DEFAULT_MAX_INPUT_BYTES).expect("decode");
        assert_eq!(decoded.working_text, text);
    }
}
