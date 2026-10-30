# 中文离线听书

## Accepted scope

Windows and Android use sherpa-onnx 2.0.1 for offline Chinese female narration. Reading and listening share the merged chapter projection (rewrite when available, otherwise original), sentence offsets, and one native session. Controls cover pause/resume, chapters, sentence seeking, speech speed, model/voice selection and read-along. Android owns background playback in a MediaSessionService. Timers, voice cloning, audio export and progress synchronization between devices are out of scope.

## Release policy

From 1.0.0, all production installers and application updates are lightweight: they include the speech runtime but no model weights. Users choose and download AISHELL3, Kokoro int8/standard, or MeloTTS inside the app. Model weights and listening progress remain in persistent application data. Updating the app must not download, overwrite or remove installed models. Full packages are only for explicitly requested local validation and must not enter stable releases.

## Playback and buffering

The Rust session owns playback independently of the reader/player view. From 1.0.3, Kokoro INT8 and standard models synthesize up to two segments concurrently on devices exposing at least four CPUs; AISHELL3, MeloTTS and smaller devices use one lane. Scoped workers share one resident model instance with two inference threads, using the pinned sherpa-onnx 2.0.1 `OfflineTts: Sync` API. A completed lane can immediately take another segment without waiting for a slower lane.

The configurable **提前合成段数** controls pending plus ready segments (1–8, default 3), without creating additional model instances. Results may finish out of order but playback follows the original chapter and sentence order. With at least two segments configured, Kokoro prepares the current and following segment before starting or recovering from an underrun; auditions and the final segment start without this reserve. Continuous playback never pauses just to refill the reserve. Changing this setting does not restart the audible segment. The preference survives restart. A slower-than-realtime model can still exhaust any finite buffer, especially at higher speech speeds.

Text is segmented at Chinese punctuation and paragraph boundaries. The first fragment is limited to 28 grapheme clusters and later fragments to 56, preferring clause boundaries after 20. Every visible range keeps its original UTF-16 offsets, including emoji, repeated text and closing quotation marks. The reader continues to display the original paragraphs; fragments only bound synthesis latency. Numeric pronunciation normalization happens inside the speech engine. Highlighting follows actual native playback, never synthesis completion or estimated reading speed.

The session stores internal ready/pending information and the last model-load/synthesis/audio durations for diagnostics. **These counts, character lengths and waiting times are not displayed in the UI**, as requested by the user. Instrumentation must not log manuscript text. Generation tokens discard every late result after seek, voice, speed or project changes. Model switches and validation wait for all active inference calls before releasing the model. Temporary audio stays under a 64 MiB limit; idle model resources are released after five minutes.

## Models and voice selection

The catalogue pins archive SHA-256, download size, installation whitelist and speaker IDs. Installations validate the complete archive, all required files and a real synthesis before atomically replacing an existing model. Cancel, resumable download when supported, retry and repair preserve the previous installation. Normal app upgrades do not install or update models already present with a valid receipt.

- Default AISHELL3 speaker 57 maps to `SSB0534`; the upstream metadata identifies a female speaker from the northern dialect region. No unverified style labels are assigned.
- Kokoro v1.1 Chinese female speakers use IDs 3–57. Their official `zf_*` names are **not consecutive**. The catalogue follows the upstream export order, for example speaker 11 is `zf_017`. INT8 and standard precision share these identities.
- MeloTTS uses the official `vits-melo-tts-zh_en` export (MIT, one female voice, runtime speaker 0 / original `ZH`, 44.1 kHz). The pinned archive is 167,006,755 bytes with SHA-256 `e58351ed7149f290a54534538badd4077cdbe6fddc964b24d0bee870415d1514`; installation reserves 200,000,000 bytes. The VITS loader supplies its included Chinese segmentation dictionary. English words must exist in the export's lexicon; this is not unrestricted English pronunciation. The original three models and default selection are unchanged. Model files are downloaded only on request and remain outside production installers. Source: [sherpa-onnx MeloTTS guide](https://k2-fsa.github.io/sherpa/onnx/tts/pretrained_models/vits.html#vits-melo-tts-zh-en-chinese-english-1-speaker).
- The chooser supports same-text auditions, previous/next audition, favorites, search and personal notes. Favorites and notes use official identities so they carry between precision variants. Notes describe the user's own impressions, not purported official descriptions.
- Switching voices within one model keeps the engine warm. A model change unloads the old engine before loading its replacement. Audition pauses narration and returns to its saved position without automatic playback.
- Official introductions use a catalogue-restricted native command to open the system browser. Android uses an external `ACTION_VIEW`; Windows uses the default URL handler. The app WebView must never navigate to the documentation site.

Sources: [AISHELL3 dataset and license](https://www.openslr.org/93/), [sherpa AISHELL3 guide](https://k2-fsa.github.io/sherpa/onnx/tts/pretrained_models/vits.html#aishell3-chinese-multi-speaker-174-speakers), [Kokoro model card and official voices](https://huggingface.co/hexgrad/Kokoro-82M-v1.1-zh), [export mapping](https://github.com/k2-fsa/sherpa-onnx/blob/ac6a9b8c61fb30aa5cd8eb4677710aac7acc6963/scripts/kokoro/v1.1-zh/generate_voices_bin.py). Runtime/model notices are bundled at `apps/ui/public/licenses/listening.txt`. sherpa-onnx 2.0.1 uses the Chinese lexicons directly; neither espeak-ng data nor the removed piper dependency is installed.

## Native behavior

Windows uses a Rust audio sink and continues when minimized. Android uses a Media3 `MediaSessionService` and ExoPlayer, with process-owned Rust state and JNI position reports. System previous/next actions map to chapters. Audio-focus loss and unplugging headphones pause playback. The service is not sticky and must not spontaneously speak after a force stop. Reader and player switches do not create a new session. Manual browsing disables auto-follow until the user returns to the playing position.

Listening history is stored separately from ordinary reading history. Restart offers continuation without auto-play. Content hashes prevent stale text offsets from highlighting a changed rewrite. Empty chapters are skipped, the final chapter completes and stops, and errors preserve a recoverable position.

## Validation

The installed Windows application has passed playback, pause/seek, chapter transitions, final completion, repeated player/read-along switching and restart without auto-play. The full-to-lite upgrade preserved all 29 sampled model/progress files byte-for-byte. The revised chooser and player were captured in 47 native WebView2 screenshots covering the five desktop CSS sizes, four themes and 320×280 text-input dialogs; additional phone-width captures are Windows-only layout evidence, not Android screenshots. The host window remained maximized while its actual WebView2 controller bounds changed; no browser emulation was used.

On this Windows workstation, the default model's measured cold start to advancing audio was 1.266 seconds, with native process peak memory growth of about 145 MiB in the short sample. A previous 30-minute continuous-play run had no sampled persistent buffering/errors. Kokoro INT8 auditions measured about 4.5 seconds on this machine; switching the speaker within the model recorded zero model reload time. These are observed desktop results, not Android performance guarantees. Official cached archive data completed the INT8 installation after real download cancellation/resumption testing; this was not an uninterrupted fresh-network download.

The user confirmed speech works on their physical Android phone and requested no further emulator speech testing. API35/37 x86 emulators fail in ONNX Runtime's ARM translation initialization before UI startup. Non-speech Android layout is now checked using the explicit emulator UI-only build described in AGENTS.md. Handset synthesis latency, lock-screen, long-background, focus/headphone and call behavior still require physical-phone testing. Initial listening build and CI evidence lives under the ignored `.codex/acceptance-image/20261028-offline-listening/` tree.

Follow AGENTS.md for serial native builds, installed UI matrices, Windows functional smoke, complete `check:ci`, release verification and exact-commit CI. Do not label unmeasured device latency, memory, long-background playback or timing targets as passed.

## 1.0.3 throughput verification

`cargo run --release -p renovel-listening --example tts_throughput -- MODEL_ID INSTALLED_MODELS_DIRECTORY` benchmarks fixed public sample sentences without writing audio or manuscript text. On this Ryzen AI 9 HX 370 workstation, the same roughly 26.2 seconds of Kokoro INT8 audio took 21.58/21.99 seconds serially and 13.08/13.08 seconds with two concurrent calls on the same engine: approximately 40% less synthesis wall time. This is a desktop throughput measurement, not an Android latency guarantee. Standard Kokoro shares the scheduling path but was not separately benchmarked. Inference API source: [pinned sherpa-onnx Rust TTS](https://docs.rs/sherpa-onnx/2.0.1/src/sherpa_onnx/tts.rs.html).

The installed 1.0.3 Windows package played 21 consecutive segments over 84 seconds using Kokoro INT8. First advancing audio took 6.20 seconds; one 3.97-second buffering interval occurred after playback began. Pause, seek, resume, speed changes, switching to AISHELL3 during pending synthesis, and restart without auto-play passed. This verifies improved scheduling, not a guarantee of gap-free playback. Receipts and screenshots are under `.codex/acceptance-image/20261029-v1.0.3-default-image/`.
