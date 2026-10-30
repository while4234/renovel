# Web / Windows / Android parity — 2026-10-30

This delivery changes the Web UI and standalone server. Windows and Android
remain on the delivered 1.0.4 packages; their parser, native credential adapters,
installer and speech behavior are unchanged. The root `AGENTS.md` now requires
three-surface audits for every feature/version update and actual Web deployment
verification. Shared code alone is not acceptance evidence.

## Feature comparison

| Capability | Windows / Android | Authenticated Web | Evidence for this change |
| --- | --- | --- | --- |
| TXT decoding and chapter splitting | Shared Rust decoder/parser | Same parser; automatic preview, compact metadata, real source line numbers and visible errors | Original UTF-16LE novel: 457 chapters in installed desktop and actual HTTPS mobile browser; Web next-step preview also 457, about 1.458 million characters |
| EPUB/project import, summary, identification, rewrite, review | Native workbench and shared application services | Same workbench and service contracts | Source/contract comparison and full regression gate; no new live paid model generation claimed |
| Model/prompt management and default bindings | Native credential stores and shared storage | Shared CRUD; standalone host restores credentials from OS storage | Server authentication/export tests, native-format Web import and native import of Web-format export, seven-binding remapping regressions |
| Encrypted configuration import/export | v1/v2 import, v3 import/export | Same format, file picker/upload and browser download; now visible in both management screens | Browser entry/layout checks; user reported successful real configuration import and instructed the agent not to repeat it |
| Credential restart persistence | Native OS adapters | OS store scoped to hosting account/data directory | Actual Windows credential-store write/reopen/delete fixture passed; imported production catalog restart was not performed after the user's stop-testing instruction |
| Reading, TXT/EPUB and illustrated exports | Native save / Android document provider | Browser downloads | Shared paths/contracts reviewed; encrypted-download bridge test; live book export was not run |
| Themes/custom skins | Per-device settings | Per-browser settings and storage | Public HTTPS settings checked; desktop and mobile viewport regression passed |
| Sessions and updates | Local native API; package update/installer | HTTP redirects to HTTPS; login/CSRF required; session-expiry re-login preserves mounted draft; server-managed deployment | Actual HTTPS login and HTTP 308; wrong origin still rejected; browser expired-session/draft preservation regression |
| Offline voices/model downloads | Native speech runtime, downloaded model weights | Native-only limitation; use desktop/Android for offline listening | Explicit bridge limitation; no browser offline-speech claim |
| LAN discovery/pairing and Android foreground service | Native OS/network integration | Cloud workspace shared by browsers at the same origin; explicit local-device synchronization limitation | Web sync screen explains configuration migration and that native data is not automatically uploaded |

Feature parity does not imply automatic replication of native databases into the
cloud. Browsers on the same Web service share its database. Local apps keep their
own databases and use the supported configuration transfer or native LAN sync.

## Root causes and fixes

- TXT preview required a manual click, swallowed errors into an empty list, and
  transferred the whole decoded novel repeatedly. The parser itself already
  handled the supplied UTF-16LE book and its `节` headings. Web now previews on
  entry, coalesces requests, reuses previews and transfers chapter metadata.
  Confirmation resolves validated byte boundaries against the immutable stored
  source, preserving all text. Native full-text DTOs remain supported.
- Configuration controls and import were guarded by native-runtime checks.
  Web now offers the same encrypted format. Server export encrypts before sending
  a response; catalog DTOs never expose keys.
- Web keys used a process-only cache. The standalone executable now persists and
  restores through the OS credential store. Previously lost keys need re-entry.
- A server restart invalidated Web sessions and left the model editor showing a
  raw authentication error. The Web gate now asks for re-login without unmounting
  the workbench; stale 401 responses cannot log out a newly authenticated session.
- The new domain accepted HTTP pages while the application allowed only HTTPS.
  The deployment now redirects HTTP with 308 and keeps exact-origin checks.

## Validation and limits

- Full `npm.cmd run check:ci` passed locally: lint, typecheck, contracts, UI/skin/
  Rust suites and server/UI build. Optional browser tests skipped by that command
  are reported separately; the four new Web browser/auth tests were run with
  Chrome and passed. The OS-keyring fixture was run explicitly and passed.
- Actual public HTTPS Chrome at mobile viewport verified login, configuration
  controls, automatic TXT preview and next-step metadata. The user independently
  confirmed mobile login and configuration import. No duplicate import occurred.
- Native compatibility regressions passed; no native binaries were rebuilt or
  republished for this user-authorized Web-only delivery. Existing installed
  desktop parsing was used as the chapter-count baseline.
- Private screenshots, hashes, logs and deployment receipt are ignored under
  `.codex/acceptance-image/20261030-web-parity/`; early import regression logs are
  under `.codex/acceptance-image/20261030-v1.0.5-txt-import/` (a working directory
  name, not a native 1.0.5 release). No credentials/configuration contents are
  tracked. CI conclusion for the published commit is recorded in the handoff.
- iPhone Safari was tested by the user; agent browser checks used Chrome mobile
  viewports. Offline speech, native LAN and phone upgrade behavior remain native
  platform capabilities, not claimed as Web-equivalent implementations.
