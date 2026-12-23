# D3 voice lane result · live voice, ASR, TTS and interruption

**Lane:** DEEPSEEK 3 · **Branch:** `orbit/v2-d3-voice` · **Worktree:** sibling `../orbit-v2-d3-voice`

- Common parent/base: `a3e2201521d4ae8c7c6306e5f600ad5cc9e3e753` (REQUIREMENTS v2; implementation ancestor `f4e37f1122369abc03e4154d1392888388142435`).
- Local source commit: `542a3bf84b7ef9d03ef29b90cc74b2052aa5ded7` (`Add opt-in interruptible live voice engine and native adapters`). This handoff doc is committed separately on the same branch; that doc-only commit does not change source or tests.
- No push, merge, shared-file edit, dependency change, Cargo feature change, real microphone/SAPI/network/Windows interactive test, paid call, or secret use was performed by this lane.
- Status vocabulary used below: **IMPLEMENTED + UNIT/MOCK VERIFIED** = compiles and deterministic fake-adapter tests pass; **IMPLEMENTED, REAL WINDOWS UNVERIFIED** = native code compiles but no real device/service was exercised; **PENDING INTEGRATION** = outside my file ownership; **NOT IMPLEMENTED / BLOCKED** = absent or needs a serialized owner-authorized Windows/live run.

## 1. Files changed (only owned paths)

| File | Change |
|---|---|
| `src/audio.rs` | Added only `pub mod live;`; existing `AudioClip`, validation, `SpeechController`, mocks and all existing tests are unchanged. |
| `src/audio/live.rs` | New platform-independent opt-in live voice engine, typed events/commands/ports, bounded capture/utterance/partial/transcript/speech logic, cancellation and cleanup locks. `src/audio/live/tests.rs` is its private test module. |
| `src/audio/live/tests.rs` | 27 deterministic fake-capture/ASR/speaker/clock unit tests (no hardware, network, files except an empty temp-dir check). |
| `src/desktop/voice.rs` | Kept `LOCAL`, `REMOTE`, `devices()`, `listen()`, `speak()`, `wav_contract()` and their signatures. Added additive native `NativeMicrophone` (WinMM pinned buffers + quarantine), `LocalWhisper`, `OpenAiTranscriber`, `SapiSpeaker`/voice controls, `spawn_live_voice[_with_config]`, `live_asr_readiness`; added 3 pure helper tests (4 voice tests total). New native items carry `#![allow(dead_code)]` until C1 wires them; no warning is hidden in the library engine. |

No edits to `REQUIREMENTS.md`, `docs/ACCEPTANCE.md`, `docs/TEST_PLAN.md`, `docs/REQUIREMENT_STATUS.md`, `lib.rs`, `main.rs`, `desktop/mod.rs`, `ui.rs`, `session.rs`, `worker.rs`, `runtime.rs`, `services.rs`, `Cargo.toml`, or `Cargo.lock`.

## 2. What the audio lane now does

`orbit_desktop::audio::live::VoiceEngine` is a bounded, non-blocking command actor on its own thread (and uses short-lived ASR/playback threads so a blocking transcriber or SAPI call cannot stall commands). A caller starts in `AudioState::Stopped`; construction opens no device. `OpenSession` only allows a live lane; `GrantMic(true)` records microphone consent without starting capture; `StartListening`/`ToggleListening` are the only paths that call `capture.start`, after checking live session, mute, microphone consent, ASR route/readiness and no cleanup lock/pending. `Continuous` additionally requires the same explicit start and is segmented by RMS voice activity with trailing-silence endpointing; silent continuous listening pauses automatically after `continuous_idle_pause_ms` (default 120 s, configurable; zero disables that auto-pause).

Capture is bounded end to end: `max_utterance_ms` (default 20 s), `max_chunk_ms`, `pre_roll_ms`, partial window (`partial_window_ms`), one in-flight ASR job plus one pending final, a 64-command bounded queue, and a 16-slot bounded partial channel where full channels drop display-only partials. Overflow cancels capture, discards all samples for that utterance and emits `UtteranceDiscarded{BufferOverflow}`; it never transcribes truncated data. Silence and sub-`min_speech_ms` audio never reach ASR. Every chunk is checked for rate/channels/finite normalized samples; a format mismatch cancels capture and emits `MicUnavailable{UnsupportedFormat}`.

ASR exchange: a final utterance is copied once into an in-memory `AudioClip` for the adapter and dropped by the ASR thread after the call. Partial/final callback semantics follow the C1 contract signature `&mut dyn FnMut(&str, bool) -> Result<(), &'static str>` (true only for final). A streaming adapter can therefore deliver incremental partials during one final job; the shipped local whisper.cpp adapter reports `streaming: false` and calls the callback once with final text. For that non-streaming local route the engine can issue a bounded trailing-window snapshot every `partial_chunk_stride_ms` (default 2.5 s, window 6 s) as a separate heuristic partial call, emitted only as `PartialTranscript` (display/preparation data). This is explicitly **not native streaming**; remote ASR never gets implicit chunk calls (extra cost/calls are avoided), and heuristic partials stop at the final dispatch. Empty, punctuation-only, oversized, invalid or failed final text produces `UtteranceDiscarded`, never `FinalTranscript`. The engine never submits a job or executes anything; final text is an event for coordinator review.

Interruption: `StopAll`, `CloseSession`, `GrantMic(false)`, `SetMuted(true)`, a new binding on `StartListening` with a different `AudioStamp`, and `OpenSession` while active all cancel or supersede old transcription so late results are dropped by job id/token/epoch checks. `BargeIn` is emitted exactly once per playback generation when user speech (continuous VAD) or an explicit listen/PTT start interrupts active speech output; it cancels the playback token and does not create any job. `StopAll` and `InterruptPlayback` cancel playback without emitting `BargeIn`. Each playback/ASR operation has a clean `StopToken`; cancellation requests are separate from one another. Cancelled cleanup confirmation waits up to `cleanup_grace_ms` (default 2 s); when a worker has not confirmed within that grace, `CleanupResult{confirmed:false}` (and `PlaybackState::CleanupUnconfirmed` for playback) is emitted, admission locks (`cleanup_locked`, `AudioState::Error`, session invalidated) and new start/speak commands are refused. Late ASR/playback settlement is still drained and dropped, and timeout-only locks clear with a confirmed cleanup result; hard cleanup failures keep the lock until `RetryCleanup` is confirmed (or, for native WinMM buffers, permanently, see below).

Speech output: `Speak{stamp,text,controls}` validates/bounds text (4000 chars default), checks exact route consent for remote TTS backends, and starts playback off the engine thread. A new `Speak` supersedes the current output and keeps at most one queued generation. UI controls (`voice`, `language`, `rate -10..=10`, `volume 0..=100`) are forwarded unchanged to the adapter; SAPI applies them or fails closed with `voice_not_found`/`unsupported_language_control` rather than picking a different voice/language. The text companion is UI-owned; the engine only sends typed `PlaybackState`/`BargeIn` events and never removes the UI text.

Native adapters (`desktop::voice`):
- `NativeMicrophone`: WinMM `waveInOpen` with `CALLBACK_EVENT`, fixed 16 kHz/mono/16-bit PCM, four boxed/pinned 100 ms `WAVEHDR` buffers. Avoids a callback-function pointer into movable Rust memory. Completed buffers are copied to normalized f32 chunks and re-queued after unprepare/prepare. `stop`/`cancel` call `waveInReset`, `waveInUnprepareHeader` and `waveInClose` with bounded retries. If release is not confirmed, the device handle/event/all boxed headers and sample buffers are moved into a never-dropped process-lifetime quarantine (so the driver never points at freed memory), `cancel` returns `CleanupUnconfirmed`, and the engine reports false and locks admission. `waveInGetPosition` is initialized with `TIME_SAMPLES`. Pending converted chunks are capped at four (oldest dropped under consumer stall).
- `LocalWhisper`: fixed `LOCAL = http://127.0.0.1:8080/inference`, POST multipart with in-memory WAV (`wave()` + f32→i16 PCM), fields `response_format=json` and `language=auto|th|en`. `readiness()` only performs a 120 ms loopback TCP connect to `127.0.0.1:8080`; it does not send audio and cannot prove a whisper.cpp model is loaded or that Thai/English works. No installs, downloads, endpoint changes, or Windows audio configuration changes.
- `OpenAiTranscriber`: fixed `REMOTE = https://api.openai.com/v1/audio/transcriptions`, model `gpt-transcribe`, in-memory multipart, bearer key read from the existing `Service::OpenAI` Credential Manager entry only at transcribe time; existing `services::request` supplies no-proxy/no-redirect/no-retry/35 s timeout and cancellation. `readiness()` only checks that a credential exists. `language` is included when not `Auto`; actual API acceptance/quality for that parameter is unverified.
- `SapiSpeaker`: per-call `CoInitializeEx(MTA)`/`CoUninitialize` guard, `SpVoice` COM instance, optional `SetRate`/`SetVolume`, SAPI token enumeration under `SPCAT_VOICES` with exact-ish voice name/ID match and LCID attribute match (`th-TH`→0x041E, `en-US`→0x0409, `en-GB`→0x0809, or hex LCID; unknown language control fails closed). Async `Speak`, 20 ms status polling, 120 s safety timeout, cancellation via `SPF_PURGEBEFORESPEAK` plus bounded status confirmation. Unconfirmed purge reports `cleanup_confirmed:false`; `retry_cleanup` is not implemented for SAPI (`false`), so that lock is terminal for the process/session.
- Remote TTS: the engine/ports support an optional `SpeakerBackend::RemoteTts` with exact route consent and it is exercised with a fake; **no native remote TTS adapter is implemented** and no remote audio is sent by default.

## 3. Additive API delivered (preserve existing public signatures)

### Library: `orbit_desktop::audio::live` (`src/audio/live.rs`)

```rust
pub struct AudioStamp { pub session: u64, pub job: JobId, pub intent: u64, pub observation: u64, pub epoch: u64 }
impl AudioStamp { pub const fn new(session: u64, job: JobId, intent: u64, observation: u64, epoch: u64) -> Self; }
pub enum AudioState { Stopped, Ready, Listening, Transcribing, Speaking, Stopping, Error }
pub enum ListenMode { PushToTalk, Toggle, Continuous }
pub enum VoiceActivity { SpeechStart, SpeechEnd }
pub enum CleanupCause { UtteranceEnd, Stop, Mute, SessionClosed, MicRevoked, Error, IdleTimeout, Retry }
pub struct CleanupResult { pub confirmed: bool, pub microphone: bool, pub playback: bool, pub transcription: bool, pub cause: CleanupCause }
pub enum PlaybackState { Idle, Speaking, Completed, Cancelled, Failed, Denied, CleanupUnconfirmed }
pub enum MicUnavailableReason { LiveSessionRequired, MicConsentRequired, Muted, CleanupPending, AlreadyListening, Busy, NoDevice, Disconnected, UnsupportedFormat, PermissionDenied, DriverFailure, CleanupUnconfirmed }
pub enum DiscardReason { Silence, TooShort, BufferOverflow, AsrBusy, AsrUnavailable(&'static str), RemoteAudioDenied, Unclear, CaptureFailed, Cancelled }
pub enum PlaybackOutcome { Completed, Cancelled, Failed }
pub struct PlaybackReport { pub outcome: PlaybackOutcome, pub cleanup_confirmed: bool, pub reason: Option<&'static str> } // completed(), cancelled(), failed(...)
pub struct TranscribeError { pub code: &'static str } // new(code)
pub struct CaptureFailure { pub reason: MicUnavailableReason } // new(reason)
pub enum AudioRoute {
    LocalWhisper { endpoint: String },
    RemoteOpenAiTranscription { endpoint: String, model: String },
    RemoteTts { endpoint: String, model: String, voice: Option<String>, language: Option<String> },
    LocalSapi { voice: Option<String>, language: Option<String> } } // is_remote()
pub struct PlaybackControls { pub voice: Option<String>, pub language: Option<String>, pub rate: Option<i32>, pub volume: Option<u8> }
pub enum SpeakerBackend { LocalSapi, RemoteTts { endpoint: String, model: String } }
pub enum AsrReadiness { Ready { streaming: bool }, Unavailable(&'static str) }
pub enum AudioEvent {
    AudioState { stamp: AudioStamp, state: AudioState, muted: bool, mic_active: bool },
    PartialTranscript { stamp: AudioStamp, utterance: u64, text: String },
    FinalTranscript { stamp: AudioStamp, utterance: u64, text: String },
    VoiceActivity { stamp: AudioStamp, utterance: u64, activity: VoiceActivity },
    BargeIn { stamp: AudioStamp, playback: u64, utterance: u64 },
    MicUnavailable { stamp: AudioStamp, reason: MicUnavailableReason },
    RecognitionUnavailable { stamp: AudioStamp, reason: &'static str },
    PlaybackState { stamp: AudioStamp, playback: u64, state: PlaybackState, reason: Option<&'static str> },
    CleanupResult { stamp: AudioStamp, result: CleanupResult },
    UtteranceDiscarded { stamp: AudioStamp, utterance: u64, reason: DiscardReason } }
pub struct VoiceConfig { pub sample_rate_hz: u32, pub channels: u16, pub max_utterance_ms: u32, pub min_speech_ms: u32, pub trailing_silence_ms: u32, pub speech_rms_threshold: f32, pub max_chunk_ms: u32, pub pre_roll_ms: u32, pub max_transcript_chars: usize, pub max_partial_chars: usize, pub max_speak_chars: usize, pub partial_chunk_stride_ms: u32, pub partial_window_ms: u32, pub cleanup_grace_ms: u64, pub continuous_idle_pause_ms: u64, pub poll_interval_ms: u64 } // Default + validate()
pub struct ConfigError(pub &'static str); pub enum CommandError { Busy, Closed }
pub struct VoiceSnapshot { pub state: AudioState, pub live: bool, pub muted: bool, pub mic_consent: bool, pub mic_active: bool, pub cleanup_locked: bool, pub speaking: bool, pub transcribing: bool, pub cleanup_pending: bool }
pub trait MonotonicClock: Send + Sync { fn now_ms(&self) -> u64; } pub struct SystemClock;
pub trait LiveCapture: Send { fn start(&mut self)->Result<(),CaptureFailure>; fn poll_chunk(&mut self, wait: Duration)->Result<Option<AudioClip>,CaptureFailure>; fn stop(&mut self)->Result<(),CaptureFailure>; fn cancel(&mut self)->Result<(),CaptureFailure>; }
pub trait LiveTranscriber: Send { fn route(&self)->AudioRoute; fn readiness(&mut self)->AsrReadiness; fn transcribe(&mut self, clip:&AudioClip, cancel:&StopToken, on_text:&mut dyn FnMut(&str,bool)->Result<(),&'static str>)->Result<(),TranscribeError>; }
pub trait LiveSpeaker: Send { fn backend(&self)->SpeakerBackend; fn speak(&mut self,text:&str,controls:&PlaybackControls,cancel:&StopToken)->PlaybackReport; fn retry_cleanup(&mut self)->bool { false } }
pub enum VoiceCommand { OpenSession{stamp}, CloseSession{stamp}, GrantMic{granted}, ConsentRemoteAudio{route,granted}, StartListening{stamp,mode}, StopListening{stamp}, ToggleListening{stamp}, SetMuted{muted}, StopAll{stamp}, Speak{stamp,text,controls}, InterruptPlayback{stamp}, RetryCleanup{stamp}, Shutdown }
impl VoiceEngine {
  pub fn spawn<C: LiveCapture+'static, A: LiveTranscriber+'static, P: LiveSpeaker+'static, E: FnMut(AudioEvent)+Send+'static>(capture:C, transcriber:A, speaker:P, config:VoiceConfig, on_event:E) -> Result<Self,ConfigError>;
  pub fn spawn_with_clock<...same + clock: Arc<dyn MonotonicClock>>(...) -> Result<Self,ConfigError>;
  pub fn snapshot(&self)->VoiceSnapshot;
  pub fn command(&self, command:VoiceCommand)->Result<(),CommandError>;
  pub fn open_session(&self, stamp:AudioStamp)->Result<(),CommandError>;
  pub fn close_session(&self, stamp:AudioStamp)->Result<(),CommandError>;
  pub fn grant_mic(&self, granted:bool)->Result<(),CommandError>;
  pub fn consent_remote_audio(&self, route:AudioRoute, granted:bool)->Result<(),CommandError>;
  pub fn start_listening(&self, stamp:AudioStamp, mode:ListenMode)->Result<(),CommandError>;
  pub fn stop_listening(&self, stamp:AudioStamp)->Result<(),CommandError>;
  pub fn toggle_listening(&self, stamp:AudioStamp)->Result<(),CommandError>;
  pub fn set_muted(&self, muted:bool)->Result<(),CommandError>;
  pub fn stop_all(&self, stamp:AudioStamp)->Result<(),CommandError>;
  pub fn speak(&self, stamp:AudioStamp, text:impl Into<String>, controls:PlaybackControls)->Result<(),CommandError>;
  pub fn interrupt_playback(&self, stamp:AudioStamp)->Result<(),CommandError>;
  pub fn retry_cleanup(&self, stamp:AudioStamp)->Result<(),CommandError>;
  pub fn shutdown(&self)->Result<(),CommandError>; }
```

`VoiceEngine` is `Clone` (cheap sender + snapshot handle). `CommandError::Busy` is returned if the 64-entry queue is full; `Closed` after worker exit. The event callback runs only on the engine worker thread; it must not block or call back into the same engine (forward to a channel/coordinator instead). `shutdown()` is best-effort (cancels and emits a truthful `CleanupResult` for what is confirmed at exit); it does not wait for in-flight ASR/playback threads, so call `stop_all`/`close_session` and await a confirmed `CleanupResult` before ending/restarting the engine.

### Binary: `desktop::voice` additive items (`src/desktop/voice.rs`)

```rust
pub struct NativeMicrophone; // Default + LiveCapture; new()
pub enum AsrLanguage { Auto, Thai, English } // code() -> "auto"|"th"|"en"
pub struct LocalWhisper; // new(language), LiveTranscriber
pub struct OpenAiTranscriber; // new(language), LiveTranscriber
pub struct SapiSpeaker; // LiveSpeaker, LocalSapi backend
pub fn spawn_live_voice(language: AsrLanguage, remote_asr: bool, on_event: impl FnMut(AudioEvent)+Send+'static) -> Result<VoiceEngine, ConfigError>;
pub fn spawn_live_voice_with_config(language: AsrLanguage, remote_asr: bool, config: VoiceConfig, on_event: impl FnMut(AudioEvent)+Send+'static) -> Result<VoiceEngine, ConfigError>;
pub fn live_asr_readiness(remote_asr: bool, language: AsrLanguage) -> AsrReadiness;
```

Existing `voice::listen(ui, finish, remote) -> Fallible<String>`, `voice::speak(text, stop) -> Fallible<()>` and `voice::devices()` remain byte-signature compatible and are still the baseline UI's single-utterance path. `listen`/`speak` were not rewired to the live engine (C1/C2 own UI/session); `ui.rs` still uses them until the integration below.

## 4. Requests to Codex 1 / integrator (I did not edit these)

### Dependencies, features, module registration
- **No new Cargo dependencies.** All native code uses the existing `windows` and `std`; no `Cargo.toml`/`Cargo.lock` change is requested or required.
- **No new Cargo features.** Used features are already present in the existing `[target.'cfg(all(windows, target_arch = "x86_64"))'.dependencies]` entry: `Win32_Foundation`, `Win32_Media_Audio`, `Win32_Media_Speech`, `Win32_System_Com`, `Win32_System_Threading` (and existing `Win32_System_Variant`/`Win32_System_Ole` for the crate's existing build). If a future C1 refactor changes windows feature sets, retain those five for this file.
- **No root/module edit needed from C1 for the new module:** `src/audio.rs` already declares `pub mod live;`; `src/desktop/voice.rs` was already registered in `desktop/mod.rs`. `src/audio/live.rs` compiles as library module and `src/audio/live/tests.rs` as its cfg(test) child. C1 only needs to wire callers/events/UI.
- No shared types were modified; all types above are additive to `orbit_desktop::audio::live` / `desktop::voice`.

### Coordinator / central contract mapping (`desktop::core_live`)
1. **Stamp binding:** convert `AudioStamp` to `core_live::Stamp` by `Stamp { session: SessionId(a.session), job: a.job, intent: a.intent, observation: a.observation, epoch: a.epoch }`. Store the same `AudioStamp` used to issue each `StartListening`/`Speak`; events echo it. `utterance` and `playback` fields are engine-local monotonically increasing ordinals for correlation; do not reuse them as `JobId`.
2. **Event forwarding:** send every `AudioEvent` through the coordinator's existing event channel (the callback must be non-blocking). Map:
   - `PartialTranscript` → `Event::PartialTranscript(text)`; keep `utterance`/stamp for grouping; treat as display/preparation-only; never turn into a proposal or dispatch.
   - `FinalTranscript` → `Event::FinalTranscript(text)`; stamp+utterance attached; route through normal final-request review/authorization; engine never submits.
   - `AudioState` → `State::Listening`/`Transcribing`/`Stopping`/`Stopped`/`Failed` (`Error`); `Ready` maps to `Idle` only when the coordinator is otherwise idle (do not overwrite `Waiting`/`Approval`/`Executing`), and `Speaking` should be represented by `PlaybackState` or a new `State::Speaking` variant (requested additive central field if C1 wants one state enum).
   - `BargeIn` → add/route a central `Event::BargeIn { playback, utterance }` or `UserTakeover`-style field; it must not create a job. `PlaybackState` → new central `Event::PlaybackState { playback, state, reason }` or equivalent UI event; `MicUnavailable` → `Event::MicUnavailable { reason }`; `RecognitionUnavailable` → `Event::RecognitionUnavailable { reason }`; `UtteranceDiscarded` → optional diagnostic event with reason (no action). `CleanupResult` → existing `Event::CleanupResult(result.confirmed)` plus detail fields for UI.
   - **Central fields requested for typed voice events:** `utterance: u64`, `playback: u64`, `reason: Option<&'static str>`/typed reason, `CleanupResult` detail (`microphone/playback/transcription/cause`), `muted`, `mic_active`. If C1 prefers single `Event::Voice(AudioEvent)` envelope, attach `Stamp` from `AudioStamp` and keep the engine-local IDs. All are additive; no v1 variants need changing.
3. **Admission lock:** when `CleanupResult.confirmed == false` or `snapshot.cleanup_locked == true`, set the coordinator's central admission lock before doing anything else. Do not admit new StartListening/Speak or new job dispatch; show Error/cleanup-unconfirmed. `RetryCleanup` is the only voice operation to offer. A timeout-only lock can clear with a later confirmed result; native capture quarantine or SAPI hard failure may stay locked for the process/session. `StopAll`/`CloseSession`/global Stop should be issued, then wait for `CleanupResult{confirmed:true}` (or observe the lock) before reporting Stopped or reusing the session.
4. **Remote audio consent:** use/reuse `Capability::RemoteAudio` (separate from `Microphone`, screen, task model). Before granting, UI must display destination (`AudioRoute` endpoint/model), purpose (ASR vs speech output), cost/unknown-cost status, and retention uncertainty. Store the exact `AudioRoute` value passed to `consent_remote_audio(route, true)`; any change of endpoint/model/voice/language needs a new consent. Revoke with `false`; engine cancels matching in-flight/queued work and never silently falls back to another destination or local substitution for the same intent. Local whisper.cpp still requires microphone consent and readiness; local-service retention cannot be proven by Orbit.
5. **Stop/priority:** connect the existing global Stop token/button/path to `engine.stop_all(stamp)` immediately (the engine responds within its ~10 ms poll interval in mock tests; real benchmark unmeasured). `StopAll` is not `CloseSession` and not `Shutdown`: StopAll keeps the live session open (Ready after confirmed cleanup) so a fresh explicit request is needed; CloseSession ends the session, clears consent and requires reopen; Shutdown stops the engine after best-effort cleanup. Mute is distinct from both. For app Quit, call StopAll/CloseSession and wait for confirmed cleanup, then Shutdown; do not auto-resume audio on restart.
6. **Threading/lifecycle:** keep `VoiceEngine` on a persistent owner/controller (not the UI message pump; not inside the single `Pending` job worker slot). `spawn_live_voice` can be called once and shared as a Clone handle; the engine runs alongside desktop jobs. UI reads `snapshot()` for indicator/mute/mic/cleanup flags and consumes events for transcript/playback rows. Never call blocking engine methods from the event callback.
7. **ASR readiness/cost:** before starting capture, engine calls `recognizer.readiness()`. For local whisper.cpp this only tests loopback listener reachability; if `local_asr_unreachable` is shown, offer typing and keep provider selection unchanged. For remote ASR it checks only stored credential presence; sending still waits for exact consent. If unavailable, engine emits `RecognitionUnavailable` and leaves the mic off. Display that the engine uses staged capture→ASR→coordinator→TTS; do not label chunked partials as native streaming.

### Requested UI controls and observable states (C1/C2; all currently absent from owned files)
- **Live Session:** explicit Start/End Live Session control; `OpenSession` only on that action (never on app launch, panel open, provider selection, or `devices()`). Show live/ready state and a persistent listening indicator whenever `snapshot.mic_active` is true.
- **Microphone consent:** separate explicit toggle/prompt for the current live session → `grant_mic(true/false)`; a revoke button clears consent and cancels capture. Opening a session clears prior mic consent and remote route consents. Do not reuse the legacy one-clip ARM checkbox for the live lane without making the session scope clear. No capture while muted/not live/not consented.
- **PTT:** Hold-to-talk/Finish control wired to pointer/key down → `start_listening(stamp, ListenMode::PushToTalk)` and up/cancel/leave → `stop_listening(stamp)`. Keyboard accessibility: Hold can also use key down/up with focus; visible Finish while held.
- **Accessible toggle:** a keyboard-focusable Listen/Finish button (`Space`/`Enter`, screen-reader name/state) → `toggle_listening(stamp)`; first call starts Toggle, second stops; visibly announces Listening→Transcribing→Ready/Speaking/Stopped/Error via live region/labels. Never rely only on a global hotkey.
- **Continuous listening:** a separate explicit “Listen continuously within this live session” toggle (or mode selection) that starts `ListenMode::Continuous` only inside an opened, consented live session; it keeps listening across utterances/desktop work and stops on explicit Finish/toggle, mute, revoke, Stop, session end, device failure or idle auto-pause. Do not add wake-word/always-on default.
- **Mute/Unmute:** accessible toggle → `set_muted`; stops capture immediately and shows muted indicator; unmute restores capture for continuous (and paused toggle) only, never auto-restarts held PTT (requires fresh press). Mute does not equal Stop or End Session; it does not cancel unrelated TTS playback in the engine.
- **Finish / Stop / Stop Speaking:** separate labels and actions: Finish (`stop_listening`) ends capture and transcribes; Stop (`stop_all`) cancels capture/ASR/playback and reports cleanup; Stop Speaking (`interrupt_playback`) cancels output without barge-in; End Session (`close_session`) clears session/consent. Show Stopping until a confirmed `CleanupResult`; never show Stopped on an unconfirmed cleanup. On Error/cleanup lock, show unconfirmed reason plus Retry button (`retry_cleanup`) and keep new work blocked.
- **Transcripts:** partial transcript row labeled “updating/display only, not executed”; final transcript row separate, reviewable/editable before any job submit; show empty/unclear/no-speech/mic/recognition failure reason and suggest typing or fixing device/consent/service. Thai and English text must render as Unicode; no auto-submit from partial or final text.
- **Speech output:** text companion must stay visible alongside playback; selector for SAPI voice name/ID, language (`th-TH`, `en-US`, `en-GB`, or LCID), rate (-10..10) and volume (0..100) passed in `PlaybackControls` via `speak(stamp,text,controls)`. If a selected voice/language is missing, show its typed failure and offer another selection; do not silently use a different voice. Barge-in: a visible/announced “interrupted” state on `BargeIn`/`PlaybackState::Cancelled`; pressing Hold/Toggle while speaking cancels output and starts the new utterance. Optional remote TTS must remain off/unimplemented in UI until a separately consented destination/provider is wired; do not present it as available by default.
- **Recovery/restart:** after unconfirmed cleanup or Error, require explicit Retry and/or fresh Live Session + mic consent; after app restart show Idle/Stopped with mic inactive and no automatic listening; do not resurrect a prior live session. Provide fallback typed-input path when ASR/device/SAPI is absent.

## 5. Tests and verification actually run

Unique target directory used for all commands: `C:\Users\verak\Desktop\orbit-v2-d3-voice\target` (worktree-specific; not shared with other agents).

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0 (only owned files were formatted with `rustfmt --edition 2021`; no repo-wide reformat) |
| `cargo clippy --locked --offline --all-targets -- -D warnings` | exit 0, no warnings |
| `cargo test --locked --offline` | exit 0: **336 passed, 0 failed, 6 ignored** across lib/bin/integration/doctest: lib 194 (including 27 new `audio::live::tests`), binary 21 passed + 6 pre-existing ignored interactive tests, integration 120 (including untouched `audio_contract.rs` 9/9), doctest 1 |
| `cargo build --release --locked --offline` | exit 0; release profile compiled commit `542a3bf` (2,829,824-byte local binary, SHA-256 `B884AE238F3C209B4653C2C84CDFBD0F26186138C783D49B0FEEAC8514257E12`); this is a compile artifact only, not Windows interaction evidence |
| `git diff --check` | no whitespace errors |

All 27 new engine tests live in `src/audio/live/tests.rs` and use in-memory `FakeCapture`/`FakeAsr`/`FakeSpeaker`/`ManualClock`; no live socket/microphone/SAPI call is made. They cover:
- `microphone_stays_off_until_explicit_opt_in_and_cleanup_ends_it` (app/live open/grant/mute/consent/revoke/close/restart never auto-starts; missing live/consent/muted typed errors)
- `push_to_talk_captures_only_after_start_and_transcribes_after_stop`
- `continuous_listening_uses_bounded_utterances_and_requires_explicit_stop`
- `silence_noise_and_short_blips_never_reach_asr_or_emit_final_text`
- `thai_and_english_synthetic_utterances_preserve_text_and_stamp` (fake ASR returns synthetic Thai/English strings; this does **not** measure ASR accuracy)
- `chunked_local_partials_are_heuristic_and_negation_only_reaches_final_transcript` (partial “click” then final “do not click delete at all”; only final is final; no job events exist)
- `native_streaming_callbacks_are_forwarded_and_cancel_drops_late_final`
- `remote_asr_requires_separate_exact_consent_and_revocation_cancels_in_flight`
- `missing_asr_readiness_refuses_capture_and_transcription_errors_are_typed`
- `buffer_overflow_stops_capture_and_discards_samples_without_transcription`
- `busy_missing_format_mismatch_and_unplugged_devices_are_reported_and_cleaned`
- `capture_stop_failure_discards_capture_and_unconfirmed_cancel_locks_until_retry`
- `mute_releases_mic_cancels_utterance_and_only_continuous_or_toggle_resumes`
- `stop_while_capturing_cancels_mic_and_never_transcribes`
- `stop_during_transcription_obeys_cancel_and_drops_late_result`
- `stalled_transcription_reports_unconfirmed_cleanup_then_late_result_is_dropped` (ManualClock advances cleanup grace; late release drops text and confirmed cleanup requires reopen)
- `barge_in_cancels_playback_once_without_creating_a_job`
- `explicit_ptt_speaks_over_playback_and_stop_or_interrupt_do_not_emit_barge_in`
- `speech_output_forwards_voice_and_language_controls_and_remote_tts_needs_consent`
- `playback_cleanup_failure_locks_admission_until_retry_confirms`
- `stalled_playback_cancel_reports_unconfirmed_then_settles_when_released`
- `toggle_listening_and_repeated_start_stop_remain_bounded`
- `start_while_active_is_rejected_without_second_capture_and_closed_handle_is_bounded`
- `engine_never_persists_audio_or_transcripts_to_disk` (engine has no filesystem APIs; test checks an empty isolated temp directory stays empty and events contain text/typed metadata only; this is structural, not an OS forensic audit)
- `ptt_mute_via_hold_and_toggle_exposes_clear_controls_and_config_validation`
- `superseding_binding_drops_old_transcript_and_session_reopen_cancels_voice`
- `silent_continuous_listening_pauses_on_idle_timeout`

Native-helper tests (`cargo test --bin orbit-desktop --locked --offline voice::` = 4 passed): existing `wav_contract`; `clip_to_wav_and_multipart_contract_without_persisting_audio`; `configured_voice_and_language_controls_match_only_exact_tokens`; `native_error_mapping_and_language_codes_are_stable`. No native test opens a device, reads a real voice token, accesses a key, or opens a socket.

## 6. Requirement mapping (honest status)

| Requirements | Implemented + unit/mock verified in this lane | Pending / unverified / blocked |
|---|---|---|
| **VOI-001** mic off by default, PTT + accessible toggle, separate consent | Engine starts Stopped with zero capture calls; open/grant/mute/consent checks; PTT/Toggle/Continuous modes; close/revoke clears consent; tests above | Real Windows microphone default-off and UI controls/accessible names/focus are C1/C2; REAL WINDOWS UNVERIFIED |
| **VOI-002** real capture/state/bounds/cancel/cleanup | Bounded utterance/chunk/pre-roll/partial channels/queues; Stop/mute/overflow cancel and cleanup lock; 27 fakes; WinMM pinned-buffer adapter + quarantine compiles | Real WinMM capture/cleanup/unplug behavior UNVERIFIED (no interactive run); central admission lock wiring PENDING INTEGRATION |
| **VOI-003** local ASR preference/readiness/no silent cloud | Local default route `LocalWhisper`; readiness check before capture + final dispatch; typed unavailable; no automatic fallback; in-memory WAV; synthetic Thai/English text handling tests | Local readiness only proves loopback listener; model/language loading unverified; real Thai/English ASR accuracy/latency BLOCKED on owner-configured service and W-AUDIO-01; native request path untested live |
| **VOI-004** cloud opt-in separate, destination/cost consent, deny no egress | Exact `AudioRoute` consent required; deny prevents capture/transcription/speech; revoke cancels in-flight/queued; remote TTS fake denial/match/exact controls tests; keys not logged | UI consent disclosure/cost display PENDING INTEGRATION; real OpenAI ASR egress/quality/retention BLOCKED/unverified; no native remote TTS adapter |
| **VOI-005** live-session continuous listening, mute/unmute, indicator, auto-pause | Explicit session+consent+start required; continuous VAD endpointing; mute releases mic, unmute resumes Continuous/Toggle only; idle auto-pause configurable; session/revoke clears; mock tests | UI indicator/status/control wiring PENDING INTEGRATION; real permission-loss/Windows privacy prompts and actual timeout UX unverified |
| **VOI-006** streaming partials when supported; endpointing; corrections | Streaming callback path tested with fake; non-streaming local heuristic bounded chunk partials tested (partial then negation); display-only; exact stamp/utterance; new stamp cancels old ASR; late drops | Native whisper.cpp has no official streaming in this adapter; heuristic quality/latency unmeasured; RPC/streaming provider compatibility, UI incremental rendering and coordinator correction semantics PENDING/BLOCKED |
| **VOI-007** two-way speech, controls, text companion, barge-in | Interruptible speaker port; controls forwarded; SAPI `SetVoice`/language/rate/volume implemented and fail-closed; BargeIn exactly once; Stop/Interrupt cancel without BargeIn; playback cleanup lock; mocks | Real SAPI playback/voice selection/purge timing UNVERIFIED; text companion & Barge-in visuals PENDING INTEGRATION; no acoustic echo cancellation verified |
| **VOI-008** verified full-duplex only, else honest staged pipeline | Staged capture→ASR→(coordinator/model)→TTS pipeline; no full-duplex claim; independent cancel paths; streaming=false for shipped ASR | Full-duplex realtime provider NOT IMPLEMENTED; latency comparison NOT MEASURED; continuous capture during speaking is not proof of echo-safe full duplex |
| **VOI-009** review/clarify unclear; no default persistence | Partial display-only; final data only; silence/short/overlap/unclear/empty final discarded; no auto-submit/execute; late/superseded drop; engine in-memory only; no fs/log APIs | Downstream clarification/negation/ambiguity UX is C1/C2; real Thai/English misrecognition and provider/OS retention UNVERIFIED; temp/log/storage audit needs Windows run |
| **CMD-005** interruption/barge-in during provider/screen/typing/wait; intent revision; no stale dispatch | Audio side: BargeIn once, cancel tokens, stamp supersession, late drop, StopAll cancels playback/ASR/capture without creating a job | Coordinated action cancellation/replanning and intent revision commit are C1/worker owned; full E2E with provider BLOCKED |
| **CMD-006** partial transcripts as safe preparation only; final before dispatch | Partials are separate events; final only after adapter success+cleaning; partial-then-negation test; no job API in engine | Coordinator/gate that turns final into job/plan and rechecks intent is PENDING INTEGRATION |
| **CMD-007** validate unclear/silence/negative/mis-language | RMS VAD, min speech, silence/too-short/overflow/unclear/error discard; text normalization/bounds; negative phrase preserved verbatim for final (not executed) | Semantic ambiguity/mis-language model behavior and clarification UI are downstream; no claim of real ASR validation |
| **SES-001..007** app/session lifetime/states/switching/quit/shortcuts | Audio side contributes: starts Stopped; session Open/Close; StopAll vs CloseSession vs Shutdown; explicit start; truthful Stopping/Error/Stopped order; cleanup result; no auto-resume; no wake word; mock tests | App/pane/tray/shortcut/UI state machine and restart prompts are C1/C2 PENDING INTEGRATION; real Windows lifecycle UNVERIFIED |
| **SAF-001, 002, 004 (audio part)** Stop/priority/stale | Per-operation cancel tokens + independent worker thread; StopAll cancels capture/ASR/playback even while ASR/playback stalled (mock/ManualClock tests); stamp rebind/reopen cancels old; lock blocks new work | Central StopToken/emergency thread binding, focus/target invalidation and stuck-OS/provider stress are C1/integration; real STA/COM/WinMM stalls UNVERIFIED |
| **SAF-005** unconfirmed cleanup lock | `CleanupResult{confirmed:false}`, `cleanup_locked`, `AudioState::Error`, refusal of new start/speak, `RetryCleanup`; capture quarantine for native buffers; mock timeout/hard-failure tests | Central admission lock enforcement and UI messaging PENDING INTEGRATION; real quarantined native cleanup only provable on Windows; no claim cleanup succeeds if OS hangs |
| **SAF-006** Pause vs Stop vs Mute | Mute distinct from StopAll/CloseSession; no auto unmute/re-arm PTT; TTS not cancelled by mute; no rollback claims | No dedicated audio Pause command (coordinator can mute/stop as policy); audio pause semantics PENDING design in C1 |
| **QAL-001/002/003/004/008 (voice parts)** latency/metrics/clear errors | Typed stable reason codes on all failure/unavailable/cleanup events; 10 ms poll default; idle loop blocks without periodic wakeups; no raw audio/key logs; immediate async cancellation in mocks | No p50/p95 latency measurements, first-partial timing, stop latency benchmark, native real-device timings, or user-facing localized error copy in this lane; QAL metrics hooks/UI PENDING C1; performance unverified |
| **QAL-006/007** bounded/no busy loop/stability | All engine buffers/channels/caps bounded; idle blocks on command queue; repeated start/stop; backpressure/drop rules for partials/pending final; queue capacity; mock tests | 30-minute live stability and real memory/CPU/GPU baseline NOT RUN; owner-authorized serialized Windows test required |

## 7. Known limitations and privacy/retention notes

- **No real Windows/live evidence in this lane.** Native adapters compile under the pinned MSVC toolchain but were never executed against a microphone, speaker, SAPI voice catalog, whisper.cpp server, or OpenAI. Treat WinMM event/position/cleanup behavior, SAPI token enumeration/purge timing, and HTTP responses as unverified until C1's serialized Windows test window with owner consent. In particular, SAPI voice token attribute formatting (`Name`, `Language`) is standard SAPI but untested on this host; if it differs, configured voice selection fails closed with `voice_not_found`/`voice_catalog_unavailable`.
- **Readiness honesty.** Local whisper.cpp readiness only proves something answers at `127.0.0.1:8080`; it cannot verify that the process is whisper.cpp, which model is loaded, its Thai/English accuracy, or its retention/logging. OpenAI readiness only checks a stored credential, not account entitlement/region/model availability; it makes no request. Actual Thai/English ASR quality and latency are unmeasured and not claimed.
- **No native streaming claim.** Shipped ASR adapters set `streaming:false`. The heuristic chunked partials are short trailing-window re-transcriptions (default 2.5 s stride, 6 s window) emitted as display-only events; they may flicker, omit context, duplicate words, or differ from the final full-utterance transcript. They are disabled for remote ASR to avoid unauthorized extra calls/cost. A future officially streaming adapter can use the `on_text(text,false)` callback path and set `streaming:true`; that path is tested only with a fake.
- **Barge-in/echo.** Continuous mode keeps capture active while speech output is playing so VAD can detect user speech and emit one `BargeIn` per playback generation. There is no verified acoustic echo cancellation; SAPI output through speakers can trigger VAD barge-in on its own voice. PTT/Toggle users do not have this issue; C1/owner should choose microphone/headset/PTT or add AEC before relying on speaker barge-in in real rooms. `BargeIn` never creates a job; new utterance still produces only transcript events.
- **Memory-only by design.** Engine keeps at most one bounded utterance, one pending final clip, one partial snapshot, one in-flight ASR call and one bounded speech request per generation in RAM; it writes no files, logs or history. Native HTTP builds WAV/multipart in memory. It makes no memory-zeroization claim (Rust/allocator/OS copies, crash dumps, WinMM capture buffers, SAPI internals, OS audio stack, local whisper.cpp server logs/retention and OpenAI/provider retention are outside Orbit's control). The legacy `listen` path likewise uses memory only. C1/C2 must not log raw `AudioEvent` text/transcripts/keys or persist them by default; PER-010/PER-011 evidence still requires the Windows storage/log audit.
- **Cleanup realities.** An ASR or speaker adapter that ignores its `StopToken` is reported unconfirmed after the grace period and admission locks; the worker keeps draining/joins only when the result arrives, and the engine never frees WinMM-pinned buffers after an unconfirmed release (process-lifetime quarantine). A permanently hung native call cannot be preempted by Rust; the lock and user recovery message are the honest outcome. SAPI `retry_cleanup` is not implemented. Shutdown is best-effort; callers must not treat it as a confirmed cleanup barrier. `stop_listening` discards pending native buffer tail audio up to ~100 ms when releasing WinMM; no claim of sample-exact tail capture.
- **Format/features.** Fixed 16 kHz mono 16-bit PCM; no resampling/channel mixing/device selection/loopback capture (WAME_MAPPER default device only). Format mismatch reports `UnsupportedFormat` and suggests typing. No wake-word, always-on, background listening, remote TTS adapter, native provider/model selection, full-duplex transport, or AEC is implemented. Legacy `listen` still has its 20 s hard limit and old UI one-clip flow until C1/C2 switch callers; the live engine's 20 s `max_utterance_ms` is a safety cap, not an automatic utterance submit.
- **Native dead-code allow.** `desktop/voice.rs` carries `#![allow(dead_code)]` because its additive adapters have no baseline binary caller yet. Remove/keep once C1 wires the live UI; library engine has no such allow and passes clippy `-D warnings`.

## 8. Suggested integration order

1. C1 merges/reviews `542a3bf` (owned files only), confirms no shared contract collision (`audio::live` additive; legacy `audio_contract` 9/9 still passes), and adds coordinator mapping for `AudioStamp`/`AudioEvent` in its own files.
2. C1/C2 wire a single shared `VoiceEngine` (native `spawn_live_voice` for local SAPI/whisper.cpp; remote flag only after explicit UI selection) beside the job runtime, with non-blocking event forwarding and snapshot-driven indicators. Keep the legacy single-utterance fallback intact until the live path is tested end-to-end.
3. Serialized owner-authorized Windows tests (single interactive desktop): no mic on launch/session open; PTT/toggle/continuous; mute/unmute; local whisper.cpp readiness + real Thai/English microphone with synthetic/known utterances (record actual results and do not claim quality if unverified); SAPI voice/language controls/purge/barge-in (headset/PTT first); unplug/busy/format/cleanup-failure fault injection where feasible; storage/log/temp audit; then optional remote ASR/TTS only under separate paid/destination consent probes.
4. Only after those gates pass consider enabling remote audio UI or continuous speaker-mode barge-in; compare measured latency/quality against text fallback and report limitations in `docs/REQUIREMENT_STATUS.md`/acceptance via C1 (I did not edit those files).

## 9. Release build result

`cargo build --release --locked --offline` exited 0 for source commit `542a3bf` using the lane's unique target dir (`Finished release profile [optimized] target(s) in 56.68s`). Local artifact: `target/release/orbit-desktop.exe`, 2,829,824 bytes, SHA-256 `B884AE238F3C209B4653C2C84CDFBD0F26186138C783D49B0FEEAC8514257E12`. This only proves the release profile compiles; the artifact was not launched, signed, distributed or used to exercise any microphone/SAPI/network path. Debug `cargo check`/test/clippy/fmt results above are from the same source commit with the lane's unique target dir.
