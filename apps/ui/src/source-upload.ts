/** HTTP headers are byte strings, so Unicode filenames need an ASCII transport. */
export function sourceUploadHeaders(fileName: string): Record<string, string> {
  return {
    "content-type": "application/octet-stream",
    "x-file-name": encodeURIComponent(fileName),
    "x-file-name-encoding": "percent-utf8",
  };
}
