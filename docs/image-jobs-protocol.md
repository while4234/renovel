# Image jobs protocol 1 — joint release 1.0.2

This contract is shared by RENovel and AI2API. Protocol version `1` is independent
of release version `1.0.2`. Implementation/acceptance receipts determine deployment
status; this document alone does not mean the feature is running.

## Endpoint scope

RENovel only probes this protocol on the exact HTTPS hosts
`reprise-gorgeous-undocked.ngrok-free.dev` and `stroller-robust-video.ngrok-free.dev`,
or port 8787 on `localhost`, `127.0.0.1`, `[::1]`, and the explicitly configured
local hosts `192.168.1.6` / `172.29.112.1`. Base paths are root or `/v1`.
Other gateways use the original synchronous image flow without a jobs probe,
even if they expose a similarly named route. No wildcard ngrok/private-network
match or rewriting of saved base URLs is permitted. A saved jobs checkpoint
moved outside this scope stops safely instead of falling back to generation.

## Authentication and discovery

All routes require the existing Bearer credential. Ownership is a keyed digest
of that authenticated credential, never a supplied user ID or a stored plaintext
key. A rotated credential is a different owner. The persistent gateway instance ID
must match before recovery; changing a hostname does not change this identity.

`GET /v1/image-jobs/capabilities` returns:
```json
{"protocol_version":1,"gateway_version":"1.0.2","instance_id":"opaque",
 "idempotency":true,"idempotency_retention_seconds":2592000,
 "result_retention_seconds":604800,"models":[
 {"model":"a2e","operations":["generate"],"max_references":0},
 {"model":"a2e-i2i","operations":["edit"],"max_references":2}],
 "limits":{"workers":2,"queue":64,"storage_bytes":2147483648,
 "reference_bytes":20971520,"result_bytes":20971520,"request_bytes":44040192,"max_references":16,"upload_timeout_seconds":600},
 "cleanup":"Expired results are removed; keys remain as tombstones. In-flight jobs are never evicted."}
```
The example truncates the model list. Jobs inherit every registered A2E model
and its supported operations from the same catalog as synchronous generation,
including `a2e`, Seedream, Wan, Qwen, Kling, Flux, Z-Image and Nano Banana variants.
Short names, prefixed IDs and existing aliases are included automatically;
there is no separate model-name allowlist. Each model keeps its actual upstream
route, version, parameters and reference limits. Text-only entries remain
generate-only. Registered direct OpenAI image adapters (GPT Image 2, the existing
experimental Sunburst/Flare aliases, and Grok image/quality) also use durable jobs
on these AI2API endpoints. The per-model
`max_references` is authoritative; the global limit is the largest catalog limit.

For direct adapters, the worker sends one synchronous upstream request after a
durable submission intent, requests one `b64_json` image, bounds and decodes the
response, and retains it independently of the original public connection.
Client disconnects do not cancel the worker. A restart after intent but before a
retained result remains `unknown`: these providers expose no task ID to recover,
so the gateway never repeats that POST. An atomically retained image is recovered
after restart without a new submission. Overload and interrupted upstream replies
remain explicit unknown outcomes. Existing synchronous endpoints stay compatible.
A network failure or HTML error is not evidence that jobs are unsupported.
A legacy path may be selected before any submission when a real legacy JSON
model directory proves availability and the jobs route explicitly returns 404/405,
or when capabilities explicitly exclude the selected model. Never switch protocol
after sending a create request.

## Create and read

- `POST /v1/image-jobs`: required `Idempotency-Key` (16–128 ASCII letters,
  digits, underscores, hyphens); this is also the stable logical operation ID.
  JSON generate input has `operation:"generate", model, prompt, n:1` and optional
  size/aspect_ratio/resolution/quality and existing A2E options such as name,
  negative_prompt, prompt_extend, force_generate, image_size and google_search.
  The existing model-specific payload builder validates and maps these options.
  Multipart edit uses `operation=edit`, the edit model, the same scalar fields,
  and ordered repeated `image[]` files within that model's reference limit.
  The complete request is bounded to 42 MiB and an independent 600-second upload
  budget (`imageJobsUploadTimeoutSeconds`, configurable from 30 to 3600 seconds).
  Only validated, fully received, durable input becomes runnable.
- `GET /v1/image-jobs/by-key/{key}`: owner-scoped recovery if create response was lost.
- `GET /v1/image-jobs/{job_id}`: owner-scoped state, with no input or credentials.
- `GET /v1/image-jobs/{job_id}/result`: authenticated immutable image bytes.
  Repeat download is free of generation side effects. Content-Type, Content-Length,
  X-Content-SHA256 and ETag describe the exact retained file.

Create/replay returns 202, even for completed jobs; read returns 200:
```json
{"protocol_version":1,"job_id":"opaque","operation_id":"original-key",
 "idempotency_key":"original-key","operation":"edit","model":"seedream-5.0-pro-i2i",
 "instance_id":"opaque","state":"generating","stage":"poll",
 "generation_state":"submitted","created_at":1793232000,"updated_at":1793232001,
 "next_poll_seconds":2,"error":null,"result":null,"request_id":"http-request-id"}
```
Result metadata: `size, mime_type, sha256, width, height, expires_at`.
A structured error has `code, type, message, stage, generation_state, http_status,
request_id, job_id, recovery_action`. The client additionally records its own
stage, actual timeout, operation ID and attempt number. Unknown fields are ignored.
Missing generation state means unknown. Submitted does not mean successful.
Interrupted input errors also include safe integer `input_received_bytes` and,
when declared, `input_expected_bytes`. These are gateway input observations,
distinct from client response bytes. Incomplete input never creates a runnable job.

| Condition | HTTP / code | Action |
| --- | --- | --- |
| Same owner/key and same canonical request | 202 / original job | Query original |
| Same owner/key and different input | 409 / idempotency_conflict | Do not resubmit |
| Unknown or other owner's ID/key | 404 / image_job_not_found | Check identity/retention |
| Result not ready | 409 / result_not_ready | Query original |
| Retained result expired | 410 / result_expired | No automatic generation |
| Input/unsupported operation | 400 / invalid_image_job or unsupported_image_job_model | Fix before submit |
| Queue/storage limit | 429 / image_job_queue_full or 507 / image_job_storage_full | No new job accepted |
| Query rate limit | 429 / image_job_rate_limited + Retry-After | Back off; never generate |
| Missing authentication | 401 / invalid_api_key | Fix credential |

## Durable execution

SQLite WAL + synchronous FULL transactions bind (owner, key) uniquely to a
SHA-256 canonical fingerprint of operation, effective route/model, complete
validated parameters and ordered decoded reference-content hashes. Input files
are fsynced before the insert/202. Database leases fence cross-process workers.
Accounts are fixed by a credential digest before paid operations.

States: queued -> preparing/reference_upload -> submitting -> generating ->
downloading -> completed. Terminal states: failed, unknown, expired.
The separate stage describes presign/reference_upload/submit/poll/download.
Before any charged signing or generation POST, its intent is committed.
Lost signing responses or expired signed addresses stop with explicit fee risk;
lost generation acceptance without a persisted upstream ID stops unknown.
Neither window is retried automatically. This is not unconditional exactly-once.
Known IDs resume GET; known signed upload addresses resume PUT within expiry.
Temporary polling/download errors retain the original task, back off and stop
automatic polling after a bounded recovery budget without submitting again.

Results are decoded, fsynced to a temporary file and atomically published before
completed is committed. A crash between publication and commit reuses the same
file. Cleanup removes expired result/input bytes but never deletes key tombstones
or in-flight state. Capacity reserves space for pending outputs and rejects new
work before jeopardizing existing tasks. Docker mounts the store on the host.
Graceful shutdown cancels workers after checkpoints, releases leases, and startup
reclaims safe states; a submitting checkpoint without an ID becomes unknown.

## RENovel recovery and user experience

Persist operation/key, immutable request/reference binding, model/service identity,
first-send time, retention promise and gateway instance before sending. Persist
job ID immediately. After lost create, query by key first; bounded replay uses the
same bytes/key only inside the original promise and same instance/credential.
An existing job ID is never replaced. Short requests, backoff/jitter and bounded
concurrency are independent of the user's waiting budget.
The create request waits for at least the advertised upload budget plus 30 seconds
to receive the gateway response (or the longer configured model timeout). The
generation waiting budget restarts after the gateway job is first found. Queries
remain bounded to 30 seconds. Three automatic create attempts exhaust the current
upload budget, not the retention promise: `image_create_attempts_exhausted` is a
local recovery guard with no new network timeout. Explicit recovery may grant
three further attempts while retaining the same key, immutable input, instance,
credential and original retention deadline. Restarts do not renew this budget.

Store a complete local result atomically, then bind one deterministic asset per
operation in a database transaction. Recovery from disk/DB/UI failures only saves
or binds that original result. App/page cancellation stops waiting, not the remote
task. Restart reopens pending operations; explicit recovery is separate from
explicit new generation. A bulk retry must not recreate unknown/submitted work.

Error presentation distinguishes local validation, connection/upload, presign,
reference upload/check, upstream rejection/failure, authentication, quota/balance,
permission, rate limit, missing model, missing route, unknown outcome, download,
decode and local save. Only explicit upstream evidence implies rejection,
not_started or exhausted balance. Non-JSON 5xx and truncated success are unknown,
not proof of no generation. Never log prompts/images/keys/signed URLs.
Chinese summaries appear in cards, notifications, histories and connection tests;
details and copy diagnostics expose only safe IDs, codes, stages/status and timing.

## Acceptance

Use controlled upstream counters for create replay/concurrency/conflict, partial
upload, lost 202, account isolation, every restart checkpoint, signing/submission
uncertainty, transient polls/downloads, expired results/tombstones and disk/DB
failures. Preserve sync Codex/GPT/text regressions. Validate installed Windows
business recovery and both native UI matrices. Android production speech/physical
phone behavior remains user-owned. At most one authorized public two-reference
Seedream generation; recovery/download probes must not add paid POSTs.
