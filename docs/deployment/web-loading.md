# Web loading and retention audit (1.0.5)

Web pays for every network round trip. Desktop and Android normally read their
local server. This audit therefore separates shared export correctness from
Web-only transport, retention and component lifetimes.

| Feature / source | Retain across navigation | Refresh / release boundary |
| --- | --- | --- |
| Project catalogue (`workbench-bridge.ts`, `workbench-read-cache.ts`) | Small catalogue for 5 seconds; coalesce concurrent reads | Any write invalidates. Web cover URLs load independently of the list; a broken cover cannot trigger the legacy full-workspace fallback. |
| Chapter directories | Index metadata, paginated where requested; overlapping refreshes share a 350 ms projection | Refresh after mutations and on subsequent navigation. No manuscript in directory responses. |
| Reading (`web-revision-cache.ts`) | Up to 32 recently read chapters / 8 MiB, separate original/display bodies | Reuse only when an index checked within 10 seconds confirms source/split/result hashes. Later navigation revalidates the index. Changed versions, writes, oversized entries and LRU pressure discard bodies. Late responses cannot repopulate an invalidated cache. |
| Merge statistics / exports | Coalesce pending statistics; retain visible numbers while mounted | Dedicated counts response; never load repeated full-book snapshots just to count. Export uses compact artifact metadata plus a binary download. Release download object URLs after saving. |
| Project configuration | Mounted draft; reuse the current revision during one save | Save reads the index and settings concurrently, then writes with the expected revision. No full manuscript. Confirmed writes remain successful if optional read-back fails; rejected writes still fail. Next open reads the server. |
| Model / prompt management | Existing catalogue state and mounted editors; share concurrent Web JSON reads | No permanent response cache for mutable settings. Writes clear pending reads before and after completion. Independent response copies avoid cross-consumer mutations. Another device's edits are read on reopening. |
| Prompt documents | Separate 32-entry / 8 MiB revision cache, verified against freshly fetched template catalogue | Web fetches at most four documents concurrently instead of a serial round trip per template. Changed currentRevision reloads only that document. Failed reads are retryable; list order remains stable. |
| Image assets (`illustration-bridge.ts`, `web-image-cache.ts`) | Session Blob/object-URL LRU: 64 MiB / 128 idle entries, keyed by project/asset/thumbnail; shared in-flight requests | Release component leases on close, retain idle cache. Evict least recently used idle entries; mounted entries remain valid. Asset/project deletion invalidates including in-flight work. At most four image downloads run concurrently. Full-image save reuses downloaded bytes. |
| Image cards, portraits, reference choices, cover library (`illustrations/components.tsx`) | Web cards remain loaded after first visibility; panels reacquire cached leases on reopening | Thumbnail and original variants are separate. Native visibility/release behavior is preserved. Load failures stay retryable. |
| Current cover, thumbnail crop, original preview, image history | Same AssetImage/IllustrationClient/host cache pipeline | A newly selected cover has another asset ID; no mutable URL alias. Project/listening cover uses the authenticated thumbnail URL and browser private cache. |
| Inline illustrations (`illustration-reader.ts`, bridge) | Same Web asset cache | Reader text appears before optional illustrations. Placement/order metadata is reread, so removing a placement is visible without deleting its reusable asset. |
| Skin wallpaper / model-card background (`packages/skin/src/runtime.ts`, `crop.ts`, settings-center) | IndexedDB local skin blob; applied image identity already avoids repeat decoding/application | No cloud download on navigation. Release old local preview URLs after crop/replacement/dialog close. The iframe reuses the host wallpaper. |
| Image jobs / batch progress | Durable jobs remain on server; one document-level poller survives closing panels | Existing poller prevents overlapping requests, polls active jobs at 2.5 s and idle lists at 15 s; errors retry without deleting jobs. Panel effects unsubscribe on unmount. Do not cache a completed-looking status indefinitely. |
| Novel uploads / split preview | One pending upload/preview per source; compact chapter boundaries | Confirm against immutable source bytes on server. Cancel wizard deletes its draft; source upload deduplication does not create a second project. |
| Config bundles / temporary file selection | Only the active operation | Password/key content is not added to these caches. Do not repeat a successful import. |
| Authentication | Existing mounted workbench and unsaved fields during re-login | 401 requests trigger re-login; no automatic repeat of writes. Browser close/reload clears session object URLs and in-memory text. |
| Transient gateway / incomplete JSON | Share the pending read including its retries | Retry a read at most twice (250/750 ms), then expose failure. Never repeat a mutation or authentication failure automatically. A truncated 200 JSON response is an error, not an empty successful object. |

The image budget is a bound on **idle** retained content, not a promise that all
images forever remain in memory. Visible leases can exceed it; once released,
LRU eviction resumes. Browsers may evict their own disk cache. No new service
worker or offline copy of credentials/manuscripts is introduced.

## Proxy requirements

Keep mutable JSON and HTML private/non-stored. Preserve the image endpoint's
`Cache-Control: private, max-age=31536000, immutable`: asset IDs are immutable.
A global `no-store` override defeats image reuse even if the application is
correct. For Caddy use `?Cache-Control "private, no-store"` as a default, not
an unconditional overwrite; the official [header directive](https://caddyserver.com/docs/caddyfile/directives/header)
documents the default-only behavior. Compress JSON/text at the proxy without
buffering event streams. Never put authenticated images in a public CDN cache.

On the deployed Windows host, a delayed empty chunked GET reproduced an upstream
response truncation through Caddy: only 3,795 or 36,563 of 47,405 response bytes
arrived, followed by ECONNRESET; a direct API request completed. Disabling
keepalive, rewriting the method or changing response flushing did not resolve it.
Buffering the first 4 KiB of the request resolved this reproducer (six complete
responses). The deployed API proxy now uses the normal response flush behavior:

```caddyfile
reverse_proxy 127.0.0.1:4317 {
    request_buffers 4KiB
    header_up X-Forwarded-Proto {$RENOVEL_PROXY_SCHEME}
}
```

This is a bounded **request** buffer, not a full response/manuscript buffer; large
uploads continue streaming. Preserve the auth/origin rules and log response
truncations separately from provider errors. See the official
[reverse_proxy buffer documentation](https://caddyserver.com/docs/caddyfile/directives/reverse_proxy).
The local reproduction establishes the deployed mitigation, not a guarantee
against every future network failure. Browser read retries remain bounded and
writes are never automatically replayed.

## Evidence and scope

Regression tests: `apps/ui/test/web-loading.test.mjs` covers deduplication,
navigation reuse, variant separation, eviction, concurrency, failure/retry,
deletion races, revision invalidation, settings-save read-back failure and native
URL-release compatibility. Merge tests cover original-only counts and compact
downloads; Rust export tests verify original text and EPUB images/cover.

Actual HTTPS timings, repeated-navigation request counts, mobile screenshots,
installed native acceptance and release verification belong in the current
ignored acceptance batch and release handoff. Unit tests alone are not evidence
of public network latency or physical-phone performance.
