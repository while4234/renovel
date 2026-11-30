# Web loading and retention audit (1.0.5)

Web pays for every network round trip. Desktop and Android normally read their
local server. This audit therefore separates shared export correctness from
Web-only transport, retention and component lifetimes.

| Feature / source | Retain across navigation | Refresh / release boundary |
| --- | --- | --- |
| Project catalogue (`workbench-bridge.ts`, `workbench-read-cache.ts`) | Small catalogue for 5 seconds; coalesce concurrent reads | Any write invalidates. Web cover URLs load independently of the list; a broken cover cannot trigger the legacy full-workspace fallback. |
| Chapter directories | Index metadata, paginated where requested; overlapping refreshes share a 350 ms projection | Refresh after mutations and on subsequent navigation. No manuscript in directory responses. |
| Reading (`web-revision-cache.ts`) | Up to 32 recently read chapters / 8 MiB, separate original/display bodies | Reuse only when an index checked within 10 seconds confirms source/split/result hashes. Later navigation revalidates the index. Changed versions, writes, oversized entries and LRU pressure discard bodies. Late responses cannot repopulate an invalidated cache. |
| Merge statistics / exports | Coalesce pending statistics; retain visible numbers while mounted | Dedicated counts response; never load repeated full-book snapshots just to count. Web export uses compact artifact metadata and a same-origin authenticated snapshot GET handled directly by the current device's browser download manager, avoiding a full-body JavaScript fetch/Blob copy. The optional filename query only changes the sanitized UTF-8 Content-Disposition filename; no cookie, credential or token is copied into the link. Retain the latest automatic/manual link for 5 minutes; retries reuse the snapshot GET and never repeat the export POST. Legacy inline/config bytes use attached Blob links with a 60-second release grace after close/replacement/expiry. Reload releases session Blob URLs. Native file/SAF saves and requests without a filename query retain their existing behavior. |
| Project configuration | Mounted draft; reuse the current revision during one save | Save reads the index and settings concurrently, then writes with the expected revision. No full manuscript. Confirmed writes remain successful if optional read-back fails; rejected writes still fail. Next open reads the server. |
| Web identification category labels | Mounted category config; hydrated chapter labels use the existing 64-entry detail cache | Statistics read project settings and compact index concurrently. Detail reads only the requested chapter plus settings and shares the same category resolver. Prefer project-local summary categories; if the catalogue is empty, read the bound summary template's current display labels. Replace ID-only scene labels before detail caching; preserve explicit/historical names, boundaries, evidence and products, and use `未匹配分类` for unknown IDs. Directory polls retain hydrated labels while source/split/result/summary revisions match. Reopening detail rereads settings/template, so binding/name changes refresh without a permanent label cache. Existing mutation invalidation fences pending transport/index reads. Do not change prompts or restart processing. Native category resolution stays unchanged. |
| Model / prompt management | Existing catalogue state and mounted editors; share concurrent Web JSON reads | No permanent response cache for mutable settings. Writes clear pending reads before and after completion. Independent response copies avoid cross-consumer mutations. Another device's edits are read on reopening. |
| Prompt documents | Separate 32-entry / 8 MiB revision cache, verified against freshly fetched template catalogue | Web fetches at most four documents concurrently instead of a serial round trip per template. Changed currentRevision reloads only that document. Failed reads are retryable; list order remains stable. |
| Image assets (`illustration-bridge.ts`, `web-image-cache.ts`) | Session Blob/object-URL LRU: 64 MiB / 128 idle entries, keyed by project/asset/thumbnail; shared in-flight requests | Release component leases on close, retain idle cache. Evict least recently used idle entries; mounted entries remain valid. Asset/project deletion invalidates including in-flight work. At most four image downloads run concurrently. Full-image save reuses downloaded bytes. |
| Image cards, portraits, reference choices, cover library (`illustrations/components.tsx`) | Web cards remain loaded after first visibility; panels reacquire cached leases on reopening | Thumbnail and original variants are separate. Native visibility/release behavior is preserved. Load failures stay retryable. |
| Current cover, thumbnail crop, original preview, image history | Same AssetImage/IllustrationClient/host cache pipeline | A newly selected cover has another asset ID; no mutable URL alias. Project/listening cover uses the authenticated thumbnail URL and browser private cache. |
| Inline illustrations (`illustration-reader.ts`, bridge) | Same Web asset cache | Reader text appears before optional illustrations. Placement/order metadata is reread, so removing a placement is visible without deleting its reusable asset. |
| Skin wallpaper / model-card background (`packages/skin/src/runtime.ts`, `crop.ts`, settings-center) | IndexedDB local skin blob; applied image identity already avoids repeat decoding/application | No cloud download on navigation. Release old local preview URLs after crop/replacement/dialog close. The iframe reuses the host wallpaper. |
| Image jobs / batch progress | Durable jobs remain on server; one document-level poller survives closing panels | Existing poller prevents overlapping requests, polls active jobs at 2.5 s and idle lists at 15 s; errors retry without deleting jobs. Panel effects unsubscribe on unmount. Do not cache a completed-looking status indefinitely. |
| Video task overview and playback | Keep the most recently read task page while its tab is open. Use a same-origin authenticated media URL for the selected video. | Read the active page five seconds after each settled observation. Server state and timestamps replace that page on success. Page changes and leaving the tab discard the snapshot and fence late responses. Request failures retain the last page and expose a retry. Video bytes use the task's saved content hash as an ETag and support Range. Closing playback releases the video element. |
| Video first-frame observation | The composer retains one compact description with its frame and model IDs in its saved form. The server retains the latest observation for each asset and model. Drafts retain their original observation in the snapshot. | One click starts the observation and then sends its confirmed ID to the draft request. The mounted form blocks duplicate clicks. Leaving the form or changing the selected frame or vision model fences a late observation. Changes to the draft inputs during recognition keep the matching observation for the next click. The server validates the observation ID, asset and current model revision. A confirmed observation conflict clears it from the form. Re-observation replaces the previous result for that asset and model. Deleting the asset removes its observation. A text-generation retry reuses a valid observation. Interrupted mutations require an explicit retry. |
| Project task progress (`web-task-monitor.ts`, `web-task-status.ts`) | Current project's last confirmed metadata and failures, independently of provider requests | Authenticated Web activity projection: 2 s after each settled read, one request at a time, 8 s timeout and 5 s reconnect delay. Suspend when hidden; stop/abort on navigation; refresh on return/focus. Failed reads retain prior state and timestamp. No manuscript, prompt or replacement blobs. |
| Rewrite failures / Retry | Durable per-scene errors on server; current-project observation updates chapter retry affordances | Start/Retry resets only selected failed checkpoint metadata, preserving successful allocations/scenes. Abort pre-reset polls so old errors cannot return. Show failed chapter/scene counts, scene ordinals and detailed errorInfo; actual provider guards supersede old failures while a scene is running. Duplicate commands coalesce; single-chapter retries read only its checkpoints. |
| Start / retry preparation | Metadata for the active preparation, without a permanent configuration cache | Web execution view retains model/template bindings but excludes book bodies/history. Independent model/index and settings reads overlap; reuse source-bound run/skip metadata. Native requests remain unchanged. |
| Novel uploads / split preview | One pending upload/preview per source; compact chapter boundaries | Confirm against immutable source bytes on server. Cancel wizard deletes its draft; source upload deduplication does not create a second project. |
| Config bundles / temporary file selection | Only the active operation | Password/key content is not added to these caches. Do not repeat a successful import. |
| Authentication | Existing mounted workbench and unsaved fields during re-login | 401 requests trigger re-login; no automatic repeat of writes. Browser close/reload clears session object URLs and in-memory text. |
| Transient gateway / incomplete JSON | Share the pending read including its retries | Retry a read at most twice (250/750 ms), then expose failure. Never repeat a mutation or authentication failure automatically. A truncated 200 JSON response is an error, not an empty successful object. |

The image budget is a bound on **idle** retained content, not a promise that all
images forever remain in memory. Visible leases can exceed it; once released,
LRU eviction resumes. Browsers may evict their own disk cache. No new service
worker or offline copy of credentials/manuscripts is introduced.

## Web task panel themes (2026-10-30)

The browser-only task panel and command notice use the existing skin surface,
text, border, shadow and status tokens. An undefined `--bg-secondary` previously
fell back to a dark panel while day mode supplied dark text (measured contrast
1.01:1). The replacement follows day/night/system selection without remounting.
Failure and connection-warning text retain the primary text color, with semantic
markers/borders so their meaning is not conveyed by color alone.

Custom skins use one 72% tinted surface, the shared background token, 5px blur and
an edge highlight. This retains visible wallpaper while protecting task text
contrast on both bright and dark backgrounds. There is no separate Web palette,
theme storage, polling change or native layout change.

Real Chrome regression covers mounted theme switching, failure details, command
notices and stale-connection warnings in day/night/system and light/dark custom
modes, including return from glass to an opaque day surface. Actual HTTPS visual
acceptance uses a separate browser and temporary in-memory application of the
production skin tokens; it does not save settings or upload skins. See the
ignored `20261030-web-task-themes` receipts for viewport screenshots, contrast,
reload cleanup and exact deployment/CI results. No model call or config import
is required for this appearance-only check.

## Web task observation acceptance (2026-10-30)

The actual HTTPS mobile browser showed a paused 457-chapter project with 29
summaries, 29 identifications, seven published rewrites and 12 persisted rewrite
failures. Update responses arrived about every 2.45 seconds on the tested
connection. Leaving for model management stopped activity requests; returning
loaded current state. Connection-failure fixtures retain confirmed errors and
show a separate stale-status warning.

Retry feedback appeared in 59–71 ms (browser acknowledgement, not model
completion). The first model request moved from 20.313 s to 11.156 s after reducing
preparation reads. These individual samples are not latency guarantees. One
same-operation origin diagnostic confirmed an upstream provider HTTP 500. The
user initially confirmed exhausted quota, and generation tests were stopped.
Quota rejection is not a Web defect. The subsequent quota-restored report opened
a separate retry-observation correction: old persisted errors could override
locally reset pending chapters, and the observer omitted errorInfo and collapsed
multiple failed scenes into one entry. A read-only public observation confirmed
15 published rewrites and active scenes; it did not establish new retry acceptance.

The correction resets failed metadata through the authenticated Web router,
without deleting successful scene replacements or allocations. Chapter-scoped
retry preserves other chapters' errors. The monitor aborts pre-reset reads and
retains the reset state if a later read fails. Metadata includes scene ordinals
and counts from allocation window IDs, without transmitting allocation prompts,
original text or replacement bodies. The shared executor still owns retry budgets,
queueing and scene reuse; the Web observer does not replace its business logic.

Local Rust/UI and real Chrome fixture regressions cover this correction. After
the user explicitly requested deployment, the verified candidate was installed
through the reviewed script with no in-flight model requests. Actual HTTPS reads
confirmed 19 model configurations, 15 published chapters and per-scene failure
counts after restart. The deployed UI entry is index-DDVd0X51.js.
Automatic approval review initially rejected an actual provider retry, citing
the earlier request to stop generation tests. The user then explicitly renewed
authorization for one failed scene. That bounded live result is recorded
separately; do not infer model retry success from metadata or fixture results.

The authorized actual retry reset one failed scene to pending while retaining
its successful sibling (1 succeeded / 2 total). Only the failed window reached
the provider, twice under the existing retry settings; allocation and the other
scene were not regenerated. Both requests returned HTTP 502, after which that
specific scene returned to failed. This verifies reset/reuse/failure reporting,
not provider recovery or new chapter publication. Existing logs do not establish
the detailed upstream cause; no further provider call was made for diagnosis.

Native 1.0.5 binaries and layout are unchanged by this follow-up. The activity
endpoint is registered only on the authenticated Web router; native runtimes do
not install the observer. Browser reload/closure still ends the browser-owned
rewrite coordinator: this change improves observation and preparation, not
server-side execution ownership or offline operation.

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

## 视频定制、首帧资产与角标

首帧选择和视频记录仅保留当前挂载视图的数据。关闭后重新进入读取服务端；草稿可从项目历史恢复。缩略图与其他图片共享原有 Web 缓存和请求合并，删除首帧会按项目与资产 ID 使图片预览缓存及其待完成请求失效。媒体文件通过认证下载，播放沿用 ETag 和 Range。

媒体任务角标每五秒合并读取活动数量和最多 200 条终态修订，页面隐藏时暂停，聚焦或本地提交时刷新。最近 400 条已读任务修订保留在当前浏览器。详情仅在对应记录页挂载时观察，离开后停止。删除项目提交后使项目目录失效，旧目录请求不能覆盖当前列表。网络超时后仅查询项目当前状态。

新建项目将初始模板、导出格式和工作区绑定作为同一次提交。工作区从项目入口单独读取。创建响应中断时只按草稿编号查询提交结果，显式重试沿用原草稿的幂等键。确认创建和删除后立即清除待完成的项目目录读取并更新卡片。

## Project archive transfer

The authenticated archive routes are shared with the native loopback host. The Web export request sends selected project IDs and saved reading chapters. The server pins an atomic snapshot and streams the generated ZIP to a temporary file. The browser download uses an authenticated, opaque URL with `Cache-Control: private, no-store`. The server keeps up to four generated files for five minutes and evicts the oldest on overflow. The URL is available again if the browser blocks the automatic download. Expiry or a server restart requires a new export.

Import uploads the selected file as `application/zip` without reading it into JavaScript memory. The server checks the 2 GiB upload limit, the 2048 MiB expanded metadata limit per project and the 4 GiB total expanded budget, verifies blob hashes and project relationships, then publishes the batch in one transaction. Export compresses the current project progress with DEFLATE level 6 and omits superseded approval and rewrite history, rewrite caches and export snapshots. A deterministic identity for each archive entry makes manual retry safe if the upload response is interrupted. No mutation is retried automatically. Only one archive preparation or upload is admitted at a time. Temporary upload and unpacking files are removed when the request finishes.

The workbench invalidates the five-second catalogue and affected projection caches on acknowledgement. The catalogue generation fences older in-flight responses and concurrent refreshes share the new read. Imported progress seeds the destination reader when it has no saved position. Native uses its existing file chooser and streams the ZIP to the selected destination, with no archive data retained by the Web cache.

Video notification cleanup saves the dismissed task revision on the server. The overview suppresses that revision across authenticated devices. A newer task revision becomes visible again. The mounted task list fences the pre-cleanup poll, reloads after acknowledgement and refreshes the project history and unread indicator. The media URLs and asset reads still use the existing hash and Range contract. Native receives the same cleanup receipt and manages its local database independently.
