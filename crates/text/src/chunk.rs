//! Natural, balanced text parts shared by model-facing workflows.
//!
//! The source splitter owns document structure (chapters, volumes and source
//! byte ranges).  This module owns a smaller concern: dividing one immutable
//! text value into model-sized, non-overlapping parts without cutting a
//! paragraph or sentence when a useful boundary is available.

/// One UTF-8 byte range in the original text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPart {
    pub index: usize,
    pub start_byte: usize,
    pub end_byte: usize,
}

impl TextPart {
    pub fn text<'a>(self, source: &'a str) -> &'a str {
        &source[self.start_byte..self.end_byte]
    }

    pub fn char_len(self, source: &str) -> usize {
        self.text(source).chars().count()
    }
}

/// Split `source` into balanced parts of at most `max_chars` Unicode scalar
/// values.  Boundaries prefer paragraph/newline ends and sentence punctuation;
/// a character boundary is used only when one natural unit itself is larger
/// than the configured budget.
pub fn split_text_balanced(source: &str, max_chars: usize) -> Vec<TextPart> {
    if source.is_empty() {
        return vec![TextPart {
            index: 0,
            start_byte: 0,
            end_byte: 0,
        }];
    }

    let max_chars = max_chars.max(1);
    let total_chars = source.chars().count();
    if total_chars <= max_chars {
        return vec![TextPart {
            index: 0,
            start_byte: 0,
            end_byte: source.len(),
        }];
    }

    let boundaries = natural_boundaries(source);
    // Start with the minimum number of parts required by the hard budget.
    // When natural units are very coarse, one extra part can be much closer
    // to equal-sized than forcing a 2:1 split at the nearest sentence end.
    let minimum_part_count = total_chars.div_ceil(max_chars);
    let natural_part_limit = boundaries.len().saturating_sub(1);
    let mut part_count = minimum_part_count;
    loop {
        let parts = partition_with_count(source, &boundaries, max_chars, part_count);
        let shortest = parts
            .iter()
            .map(|part| part.char_len(source))
            .min()
            .unwrap_or(0);
        let longest = parts
            .iter()
            .map(|part| part.char_len(source))
            .max()
            .unwrap_or(0);
        let imbalance_limit = (total_chars / 5).max(256);
        if longest.saturating_sub(shortest) <= imbalance_limit
            || part_count >= natural_part_limit.max(minimum_part_count)
            || part_count >= total_chars
        {
            return parts;
        }
        part_count += 1;
    }
}

fn partition_with_count(
    source: &str,
    boundaries: &[(usize, usize)],
    max_chars: usize,
    part_count: usize,
) -> Vec<TextPart> {
    let total_chars = source.chars().count();
    let mut parts = Vec::with_capacity(part_count);
    let mut start_byte = 0usize;
    let mut start_chars = 0usize;

    for part_index in 0..part_count {
        let remaining_parts = part_count - part_index;
        let remaining_chars = total_chars - start_chars;
        if remaining_parts == 1 {
            parts.push(TextPart {
                index: part_index,
                start_byte,
                end_byte: source.len(),
            });
            break;
        }

        let minimum_end_chars =
            total_chars.saturating_sub(max_chars.saturating_mul(remaining_parts - 1));
        let maximum_end_chars = (start_chars + max_chars).min(total_chars);
        let average_end_chars = start_chars + remaining_chars.div_ceil(remaining_parts);
        let target_end_chars = average_end_chars
            .max(minimum_end_chars)
            .min(maximum_end_chars);

        let (end_byte, end_chars) = choose_boundary(
            source,
            &boundaries,
            start_byte,
            start_chars,
            minimum_end_chars,
            maximum_end_chars,
            target_end_chars,
        );
        // `choose_boundary` always advances at least one scalar.  Keep this
        // guard as a last line of defence if the boundary list changes later.
        if end_byte <= start_byte || end_chars <= start_chars {
            let fallback_end_chars = (start_chars + 1).min(total_chars);
            let fallback_end_byte = byte_at_char(source, fallback_end_chars);
            parts.push(TextPart {
                index: part_index,
                start_byte,
                end_byte: fallback_end_byte,
            });
            start_byte = fallback_end_byte;
            start_chars = fallback_end_chars;
            continue;
        }

        parts.push(TextPart {
            index: part_index,
            start_byte,
            end_byte,
        });
        start_byte = end_byte;
        start_chars = end_chars;
    }

    parts
}

fn natural_boundaries(source: &str) -> Vec<(usize, usize)> {
    let mut boundaries = vec![(0usize, 0usize)];
    let mut chars = source.char_indices().peekable();
    let mut character_count = 0usize;
    while let Some((_, character)) = chars.next() {
        character_count += 1;
        let next = chars.peek().copied();
        let next_byte = next.map_or(source.len(), |(next, _)| next);
        let next_character = next.map(|(_, value)| value);
        let is_paragraph_end = character == '\n';
        let is_sentence_end =
            matches!(character, '。' | '！' | '？' | '!' | '?' | '；' | ';' | '…')
                || (character == '.' && next_character.is_none_or(char::is_whitespace));
        if is_paragraph_end || is_sentence_end {
            boundaries.push((next_byte, character_count));
        }
    }
    if boundaries
        .last()
        .is_none_or(|(byte, _)| *byte != source.len())
    {
        boundaries.push((source.len(), character_count));
    }
    boundaries.dedup_by_key(|(byte, _)| *byte);
    boundaries
}

fn choose_boundary(
    source: &str,
    boundaries: &[(usize, usize)],
    start_byte: usize,
    start_chars: usize,
    minimum_end_chars: usize,
    maximum_end_chars: usize,
    target_end_chars: usize,
) -> (usize, usize) {
    let mut best: Option<(usize, usize, usize, usize)> = None;
    for (byte, chars) in boundaries.iter().copied() {
        if byte <= start_byte || chars < minimum_end_chars || chars > maximum_end_chars {
            continue;
        }
        let distance = chars.abs_diff(target_end_chars);
        // Prefer the closest boundary; when two are equally close, prefer the
        // later one so a short paragraph is not stranded as a tiny part.
        let candidate = (distance, usize::MAX - chars, byte, chars);
        if best.is_none_or(|current| candidate < current) {
            best = Some(candidate);
        }
    }
    best.map_or_else(
        || {
            let chars = target_end_chars.max(start_chars + 1);
            (byte_at_char(source, chars), chars)
        },
        |(_, _, byte, chars)| (byte, chars),
    )
}

fn byte_at_char(source: &str, char_index: usize) -> usize {
    source
        .char_indices()
        .nth(char_index)
        .map_or(source.len(), |(byte, _)| byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_sentence_boundaries_and_keeps_parts_balanced() {
        let source = "甲甲甲。乙乙乙。\n丙丙丙。丁丁丁。\n戊戊戊。己己己。";
        let parts = split_text_balanced(source, 16);
        assert_eq!(parts.len(), 2);
        assert!(parts[0].text(source).ends_with('。') || parts[0].text(source).ends_with('\n'));
        assert!(parts[1].text(source).ends_with('。'));
        assert!(
            parts[0]
                .char_len(source)
                .abs_diff(parts[1].char_len(source))
                <= 3
        );
    }

    #[test]
    fn falls_back_to_scalar_boundary_for_an_oversized_sentence() {
        let source = "甲".repeat(25);
        let parts = split_text_balanced(&source, 10);
        assert_eq!(
            parts
                .iter()
                .map(|part| part.char_len(&source))
                .sum::<usize>(),
            25
        );
        assert!(parts.iter().all(|part| part.char_len(&source) <= 10));
    }
}
