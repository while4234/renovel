/**
 * The Rust runtime is authoritative for persisted counts.  This helper is
 * only for immediate UI previews and follows the same grapheme and whitespace
 * rules as `GraphemeNonWhitespaceV1`.
 */
export const qualityMetricVersion = "GraphemeNonWhitespaceV1" as const;

const graphemeSegmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
// Rust's `char::is_whitespace` includes the four information separators in
// addition to Unicode White_Space. Keep browser previews byte-for-byte
// compatible with the persisted metric until the metric version changes.
const unicodeWhitespace = /^[\p{White_Space}\u001C-\u001F]+$/u;

export function countGraphemesNonWhitespace(value: string): number {
  return Array.from(graphemeSegmenter.segment(value), (part) => part.segment)
    .filter((grapheme) => !unicodeWhitespace.test(grapheme))
    .length;
}
