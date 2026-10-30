type RequestIdCrypto = {
  randomUUID?: () => string;
  getRandomValues?: (array: Uint8Array) => Uint8Array;
};

function fillFallback(bytes: Uint8Array): void {
  const timestamp = Date.now();
  for (let index = 0; index < bytes.length; index += 1) {
    const timeByte = (timestamp >>> ((index % 4) * 8)) & 0xff;
    bytes[index] = timeByte ^ Math.floor(Math.random() * 256);
  }
}

function formatUuid(bytes: Uint8Array): string {
  const hex = Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

/**
 * Generate an idempotency key in both secure and insecure browser contexts.
 * HTTP LAN pages expose getRandomValues but omit randomUUID and subtle.
 */
export function createRequestId(source: RequestIdCrypto | undefined = globalThis.crypto as RequestIdCrypto | undefined): string {
  try {
    if (typeof source?.randomUUID === "function") return source.randomUUID();
  } catch {
    // Fall through to the byte-based implementation if the browser rejects the call.
  }

  const bytes = new Uint8Array(16);
  try {
    if (typeof source?.getRandomValues === "function") source.getRandomValues(bytes);
    else fillFallback(bytes);
  } catch {
    fillFallback(bytes);
  }
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  return formatUuid(bytes);
}
