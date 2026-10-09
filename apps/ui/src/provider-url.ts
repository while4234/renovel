const URL_SCHEME = /^[a-z][a-z\d+.-]*:\/\//iu;

/**
 * The legacy Android model dialog accepts a host and port without a scheme.
 * Keep that input convenient while preserving HTTPS as the safe default for
 * non-local provider names.
 */
export function normalizeProviderBaseUrl(raw: string): string {
  const value = raw.trim();
  if (!value || URL_SCHEME.test(value)) return value;

  try {
    const localCandidate = new URL(`http://${value}`);
    if (isLocalNetworkHost(localCandidate.hostname)) return `http://${value}`;
  } catch {
    // Let the provider boundary report malformed input with its usual error.
  }
  return `https://${value}`;
}

/**
 * Plain HTTP is only auto-enabled for an explicitly local address. Remote
 * HTTP endpoints still require a separate server-side opt-in and therefore
 * remain fail-closed.
 */
export function isLocalHttpProviderUrl(raw: string): boolean {
  try {
    const url = new URL(raw.trim());
    return url.protocol === "http:" && isLocalNetworkHost(url.hostname);
  } catch {
    return false;
  }
}

function isLocalNetworkHost(rawHost: string): boolean {
  const host = rawHost.toLowerCase().replace(/^\[|\]$/gu, "");
  if (host === "localhost" || host === "::1") return true;

  const octets = host.split(".");
  if (octets.length === 4 && octets.every((part) => /^\d+$/u.test(part))) {
    const [first, second, third, fourth] = octets.map(Number);
    if ([first, second, third, fourth].some((part) => !Number.isInteger(part) || part < 0 || part > 255)) {
      return false;
    }
    return first === 10
      || first === 127
      || (first === 172 && second >= 16 && second <= 31)
      || (first === 192 && second === 168)
      || (first === 169 && second === 254)
      || (first === 100 && second >= 64 && second <= 127);
  }

  // IPv6 loopback, unique-local, and link-local literals. URL.hostname is
  // already normalized enough for these prefix checks in Android WebView.
  return host === "0:0:0:0:0:0:0:1"
    || /^f[cd][0-9a-f]{2}:/u.test(host)
    || /^fe[89ab][0-9a-f]:/u.test(host);
}
