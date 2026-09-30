/**
 * The Rust runtime is authoritative for persisted counts.  This helper is
 * only for immediate UI previews and follows the same grapheme and whitespace
 * rules as `GraphemeNonWhitespaceV1`.
 */
export const qualityMetricVersion = "GraphemeNonWhitespaceV1" as const;

export function countGraphemesNonWhitespace(value: string): number {
  const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
  return Array.from(segmenter.segment(value), (part) => part.segment)
    .filter((grapheme) => !Array.from(grapheme).every((character) => /\s/u.test(character)))
    .length;
}
