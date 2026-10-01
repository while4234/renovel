# RENovel usage runbook

## First run

1. Start the Rust Web host and Vite UI using the root README. Keep the data
   directory on a backed-up local disk.
2. Initialize the single-user service with a local management password. The
   password is hashed in `web-auth.json`; the browser receives only a session
   cookie and CSRF token.
3. Add a provider model through the model settings. Use the mock provider for
   acceptance checks. A connection test proves only the selected endpoint and
   request shape; it does not prove a provider's billing, quota, or every
   parameter.

## Normal workbench flow

The project wizard saves a draft at every step. Import a TXT file, inspect the
encoding and lossless split preview, enter project metadata, choose a model and
neutral template, set the net-new character target, then confirm the immutable
project snapshot. A source replacement or split change creates a new revision
and leaves prior results in history.

The workbench stages are:

1. **Summary** — process chapters and inspect separate summary and source-scene
   evidence statuses.
2. **Review** — approve, reject, or adjust each evidence anchor. Unconfirmed
   scenes cannot enter a rewrite plan.
3. **Rewrite** — build a source-bound window plan and submit replacement text;
   the service owns byte ranges, hashes, structural checks, and publication.
4. **Retry** — technical failures and quality repairs are separate lanes. A
   retry rebuilds from the immutable original chapter.
5. **Compare** — inspect changed-only or full diffs, source/revision hashes, and
   signed character statistics.
6. **Export** — choose selected chapters or full-book original fallback. The
   export manifest marks incomplete/short chapters and freezes the exact text,
   hashes, and same-scope baseline before rendering.

Use `npm.cmd run test:pr24-flow` to reproduce the complete neutral flow without
an external provider. That test is the acceptance reference for import →
summary → review → rewrite → compare → selected export.

## Export verification

For each downloaded artifact, compare the manifest's byte length and SHA-256
with the file on disk. Selected export statistics use the selected chapters'
original text as the baseline; full-book fallback uses the full original text.
Do not recalculate net growth against a different chapter range.
