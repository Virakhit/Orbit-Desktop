//! Opt-in live voice control plane: cancellable capture, transcription and
//! speech output with bounded in-memory buffers and typed events.
//!
//! This module is transport-neutral. Native Windows adapters live in
//! `desktop::voice`; tests use in-memory fakes. It never writes audio,
//! transcripts or responses to disk, never starts a microphone on its own and
//! never submits a job or dispatches an input action. Partial transcripts are
//! display/preparation data only; final transcripts are emitted as data for
//! the session coordinator to review.
//!
//! A default engine is a staged pipeline: capture -> bounded utterance ->
//! local or explicitly consented remote ASR -> event; speech output is a
//! separate interruptible operation. Continuous listening is only available
//! after an explicit live-session open, microphone consent and listen start.
//! Local chunked partials are clearly heuristic when the ASR does not declare
//! native streaming.

use crate::audio::{AudioClip, AudioValidationError};
use crate::job::JobId;
use crate::runtime::StopToken;
use std::{
    fmt,
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError, TrySendError},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Session/job/intent binding carried by every live voice event.
///
/// Mirrors the v2 coordinator stamp fields so the integrator can map it to
/// `desktop::core_live::Stamp` without changing this crate's public library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioStamp {
    /// Session identifier (maps to `SessionId.0`).
    pub session: u64,
    /// Job identifier the utterance/playback belongs to.
    pub job: JobId,
    /// Intent revision.
    pub intent: u64,
    /// Observation revision current when the command was issued.
    pub observation: u64,
    /// Monotonic epoch, used to reject superseded results.
    pub epoch: u64,
}

impl AudioStamp {
    /// Creates a stamp from explicit coordinator fields.
    pub const fn new(session: u64, job: JobId, intent: u64, observation: u64, epoch: u64) -> Self {
        Self {
            session,
            job,
            intent,
            observation,
            epoch,
        }
    }
}

impl Default for AudioStamp {
    fn default() -> Self {
        Self::new(0, JobId(0), 0, 0, 0)
    }
}

/// Presentation state of the live audio lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioState {
    /// No live session is open; microphone and playback are inactive.
    Stopped,
    /// Live session is open but capture is not active (standby or processing).
    Ready,
    /// Microphone capture is active.
    Listening,
    /// Captured audio is being transcribed (and capture is not active).
    Transcribing,
    /// Speech output is active.
    Speaking,
    /// Termination is waiting for verified cleanup of an in-flight worker.
    Stopping,
    /// Cleanup or capture failed unconfirmed; admission is locked.
    Error,
}

/// How listening was initiated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListenMode {
    /// Held push-to-talk: finishes on explicit stop/release.
    PushToTalk,
    /// Accessible toggle: explicit start, explicit stop.
    Toggle,
    /// Continuous within a live session, segmented by voice activity.
    Continuous,
}

/// Voice-activity boundary emitted for an utterance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VoiceActivity {
    /// Voiced audio began an utterance.
    SpeechStart,
    /// The utterance ended (explicit finish or endpoint silence).
    SpeechEnd,
}

/// Why a cleanup attempt was requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CleanupCause {
    /// Normal end of an utterance released the microphone.
    UtteranceEnd,
    /// Central Stop cancelled voice activity.
    Stop,
    /// Mute paused capture.
    Mute,
    /// Live session was closed.
    SessionClosed,
    /// Microphone consent was revoked.
    MicRevoked,
    /// An error or overflow ended capture.
    Error,
    /// Continuous listening paused itself after configured inactivity.
    IdleTimeout,
    /// The UI asked to retry unconfirmed cleanup.
    Retry,
}

/// Confirmed or unconfirmed cleanup outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CleanupResult {
    /// True only when every requested release was confirmed.
    pub confirmed: bool,
    /// Microphone is inactive and its release was confirmed (or never held).
    pub microphone: bool,
    /// Playback is inactive and its release was confirmed (or never held).
    pub playback: bool,
    /// In-flight transcription settled and late output was discarded.
    pub transcription: bool,
    /// Reason this cleanup was requested.
    pub cause: CleanupCause,
}

/// Presentation state of speech output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlaybackState {
    /// Not speaking (not normally emitted).
    Idle,
    /// Speech output is active.
    Speaking,
    /// Speech output finished normally.
    Completed,
    /// Speech output was cancelled (barge-in, Stop, mute/session or supersede).
    Cancelled,
    /// Speech output failed after it was admitted.
    Failed,
    /// Speech output was rejected before calling the adapter.
    Denied,
    /// Playback release could not be confirmed; admission is locked.
    CleanupUnconfirmed,
}

/// Reason a microphone could not start or had to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MicUnavailableReason {
    /// No live session is open; microphone is never started automatically.
    LiveSessionRequired,
    /// The user has not granted microphone consent for this live session.
    MicConsentRequired,
    /// The user muted capture.
    Muted,
    /// Cleanup is unconfirmed or pending; central admission is locked.
    CleanupPending,
    /// A listening operation is already active.
    AlreadyListening,
    /// Another process or the driver reports the device busy.
    Busy,
    /// No capture device is present.
    NoDevice,
    /// The device was unplugged or invalidated while capturing.
    Disconnected,
    /// The device or chunk format does not match the fixed PCM contract.
    UnsupportedFormat,
    /// Windows or the driver denied capture.
    PermissionDenied,
    /// Driver-level failure not covered by a more specific reason.
    DriverFailure,
    /// Capture release could not be confirmed.
    CleanupUnconfirmed,
}

/// Why an utterance was discarded without a final transcript.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscardReason {
    /// No voiced audio above the configured threshold.
    Silence,
    /// Voiced audio was shorter than `cfg.min_speech_ms`.
    TooShort,
    /// Bounded utterance buffer overflowed; audio was discarded.
    BufferOverflow,
    /// A bounded transcription slot was already occupied.
    AsrBusy,
    /// Transcriber reported unavailable with this stable reason code.
    AsrUnavailable(&'static str),
    /// Remote audio destination was not consented or consent was revoked.
    RemoteAudioDenied,
    /// Transcriber returned empty, invalid or unclear text.
    Unclear,
    /// Microphone capture failed; no abandoned clip was transcribed.
    CaptureFailed,
    /// Cleanup, mute or session end cancelled the utterance.
    Cancelled,
}

/// Outcome reported by a speaker adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlaybackOutcome {
    /// All queued speech was rendered.
    Completed,
    /// The adapter observed cancellation and purged playback.
    Cancelled,
    /// The adapter could not render speech.
    Failed,
}

/// Result returned by [`LiveSpeaker::speak`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackReport {
    /// What the adapter observed.
    pub outcome: PlaybackOutcome,
    /// True only when playback is inactive and its resources were released.
    pub cleanup_confirmed: bool,
    /// Optional stable failure code (never raw text or credentials).
    pub reason: Option<&'static str>,
}

impl PlaybackReport {
    /// Successful completion with confirmed cleanup.
    pub const fn completed() -> Self {
        Self {
            outcome: PlaybackOutcome::Completed,
            cleanup_confirmed: true,
            reason: None,
        }
    }

    /// Cancelled playback with confirmed purge.
    pub const fn cancelled() -> Self {
        Self {
            outcome: PlaybackOutcome::Cancelled,
            cleanup_confirmed: true,
            reason: None,
        }
    }

    /// Failed playback; `cleanup_confirmed` reports resource release.
    pub const fn failed(reason: &'static str, cleanup_confirmed: bool) -> Self {
        Self {
            outcome: PlaybackOutcome::Failed,
            cleanup_confirmed,
            reason: Some(reason),
        }
    }
}

/// Stable failure returned by a transcriber adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TranscribeError {
    /// Machine-readable reason code; never includes audio or credentials.
    pub code: &'static str,
}

impl TranscribeError {
    /// Creates an error with a stable code.
    pub const fn new(code: &'static str) -> Self {
        Self { code }
    }
}

impl fmt::Display for TranscribeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code)
    }
}

impl std::error::Error for TranscribeError {}

/// Failure returned by a capture adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CaptureFailure {
    /// Typed reason surfaced in [`AudioEvent::MicUnavailable`].
    pub reason: MicUnavailableReason,
}

impl CaptureFailure {
    /// Creates a capture failure with a typed reason.
    pub const fn new(reason: MicUnavailableReason) -> Self {
        Self { reason }
    }
}

impl fmt::Display for CaptureFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "capture failure: {:?}", self.reason)
    }
}

impl std::error::Error for CaptureFailure {}

/// Destination of captured audio or speech output.
///
/// Remote variants are only called after an exact, separately granted
/// [`VoiceCommand::ConsentRemoteAudio`] for this value. No adapter may change
/// its destination silently; the engine compares the exact route before every
/// transcription or playback job.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AudioRoute {
    /// Owner-configured loopback whisper.cpp server (`/inference`).
    LocalWhisper {
        /// Exact loopback endpoint.
        endpoint: String,
    },
    /// Optional OpenAI transcription endpoint with exact model.
    RemoteOpenAiTranscription {
        /// Exact fixed HTTPS endpoint.
        endpoint: String,
        /// Exact model ID.
        model: String,
    },
    /// Local SAPI speech output with optional UI-selected voice/language.
    LocalSapi {
        /// UI-selected SAPI voice name, if any.
        voice: Option<String>,
        /// UI-selected language/LCID hint, if any.
        language: Option<String>,
    },
    /// Optional remote TTS; requires separate destination/cost consent.
    RemoteTts {
        /// Exact HTTPS endpoint.
        endpoint: String,
        /// Exact model ID.
        model: String,
        /// UI-selected voice, if any.
        voice: Option<String>,
        /// UI-selected language, if any.
        language: Option<String>,
    },
}

impl AudioRoute {
    /// Whether this route leaves the machine and needs separate consent.
    pub fn is_remote(&self) -> bool {
        matches!(
            self,
            Self::RemoteOpenAiTranscription { .. } | Self::RemoteTts { .. }
        )
    }
}

/// UI-selected speech-output controls passed to the speaker adapter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlaybackControls {
    /// Configured voice name/description (SAPI token name or ID).
    pub voice: Option<String>,
    /// Configured language hint (e.g. `th-TH`, `en-US`, or SAPI LCID hex).
    pub language: Option<String>,
    /// Optional speaking rate (-10..=10 for SAPI).
    pub rate: Option<i32>,
    /// Optional output volume (0..=100).
    pub volume: Option<u8>,
}

/// Static backend identity exposed by a [`LiveSpeaker`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeakerBackend {
    /// Local Windows SAPI voice.
    LocalSapi,
    /// Optional remote TTS with fixed endpoint/model.
    RemoteTts {
        /// Exact HTTPS endpoint.
        endpoint: String,
        /// Exact model ID.
        model: String,
    },
}

/// Readiness result of a transcriber adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsrReadiness {
    /// Adapter can accept audio; `streaming` is true only for official
    /// incremental streaming support.
    Ready {
        /// Native partial/final streaming capability.
        streaming: bool,
    },
    /// Adapter cannot transcribe now; stable reason code.
    Unavailable(&'static str),
}

/// Bounded event emitted by the live voice engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioEvent {
    /// Audio presentation state changed.
    AudioState {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Current state.
        state: AudioState,
        /// Mute flag.
        muted: bool,
        /// Whether microphone capture is active.
        mic_active: bool,
    },
    /// Display/preparation-only partial text; never dispatch a job from this.
    PartialTranscript {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Utterance ordinal.
        utterance: u64,
        /// Partial text.
        text: String,
    },
    /// Final transcript data for the session coordinator to review.
    FinalTranscript {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Utterance ordinal.
        utterance: u64,
        /// Final text (trimmed/cleaned, bounded).
        text: String,
    },
    /// Voice activity boundary for an utterance.
    VoiceActivity {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Utterance ordinal.
        utterance: u64,
        /// Boundary kind.
        activity: VoiceActivity,
    },
    /// User speech/start interrupted speech output. Emitted once per playback
    /// generation; it never creates or submits a new job.
    BargeIn {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Playback generation that was interrupted.
        playback: u64,
        /// Upcoming utterance ordinal.
        utterance: u64,
    },
    /// Microphone could not start or stopped unexpectedly.
    MicUnavailable {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Typed reason.
        reason: MicUnavailableReason,
    },
    /// Optional destination readiness/consent problem discovered before
    /// capture starts. No audio was captured or sent.
    RecognitionUnavailable {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Stable reason code (e.g. `remote_audio_not_consented`).
        reason: &'static str,
    },
    /// Speech output state changed.
    PlaybackState {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Playback generation.
        playback: u64,
        /// Playback state.
        state: PlaybackState,
        /// Optional stable failure/denial code.
        reason: Option<&'static str>,
    },
    /// Cleanup outcome (confirmed or unconfirmed).
    CleanupResult {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Cleanup outcome.
        result: CleanupResult,
    },
    /// Utterance was discarded with no final transcript.
    UtteranceDiscarded {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Utterance ordinal.
        utterance: u64,
        /// Why it was discarded.
        reason: DiscardReason,
    },
}

/// Bounded live voice configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceConfig {
    /// Expected sample rate; native capture fixes 16 kHz.
    pub sample_rate_hz: u32,
    /// Expected interleaved channels; native capture fixes mono.
    pub channels: u16,
    /// Maximum utterance duration before overflow discard.
    pub max_utterance_ms: u32,
    /// Minimum voiced duration required for an utterance.
    pub min_speech_ms: u32,
    /// Trailing silence that auto-ends a continuous utterance.
    pub trailing_silence_ms: u32,
    /// RMS threshold in normalized samples (`[0, 1]`).
    pub speech_rms_threshold: f32,
    /// Largest chunk accepted from a capture adapter.
    pub max_chunk_ms: u32,
    /// Leading pre-roll kept before speech onset.
    pub pre_roll_ms: u32,
    /// Maximum final transcript characters after cleanup.
    pub max_transcript_chars: usize,
    /// Maximum partial transcript characters emitted.
    pub max_partial_chars: usize,
    /// Maximum speech-output characters accepted.
    pub max_speak_chars: usize,
    /// Heuristic chunk stride for non-streaming local ASR; zero disables.
    pub partial_chunk_stride_ms: u32,
    /// Window of most recent audio sent for a heuristic partial.
    pub partial_window_ms: u32,
    /// Grace before reporting in-flight cancellation cleanup unconfirmed.
    pub cleanup_grace_ms: u64,
    /// Silent continuous listening pauses and releases the mic after this
    /// many milliseconds without voiced audio; zero keeps listening until the
    /// user stops, mutes or closes the session.
    pub continuous_idle_pause_ms: u64,
    /// Maximum wait for one capture poll.
    pub poll_interval_ms: u64,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 16_000,
            channels: 1,
            max_utterance_ms: 20_000,
            min_speech_ms: 120,
            trailing_silence_ms: 650,
            speech_rms_threshold: 0.01,
            max_chunk_ms: 250,
            pre_roll_ms: 200,
            max_transcript_chars: 2_000,
            max_partial_chars: 500,
            max_speak_chars: 4_000,
            partial_chunk_stride_ms: 2_500,
            partial_window_ms: 6_000,
            cleanup_grace_ms: 2_000,
            continuous_idle_pause_ms: 120_000,
            poll_interval_ms: 10,
        }
    }
}

impl VoiceConfig {
    /// Validates bounded configuration invariants.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.sample_rate_hz == 0 || self.channels == 0 {
            return Err(ConfigError("sample rate and channels must be nonzero"));
        }
        if self.max_utterance_ms == 0 || self.min_speech_ms == 0 || self.max_chunk_ms == 0 {
            return Err(ConfigError("audio limits must be nonzero"));
        }
        if self.min_speech_ms > self.max_utterance_ms
            || self.trailing_silence_ms > self.max_utterance_ms
            || self.pre_roll_ms > self.max_utterance_ms
            || self.max_chunk_ms > self.max_utterance_ms
        {
            return Err(ConfigError("speech timing exceeds utterance cap"));
        }
        if !self.speech_rms_threshold.is_finite()
            || self.speech_rms_threshold <= 0.0
            || self.speech_rms_threshold > 1.0
        {
            return Err(ConfigError("RMS threshold must be finite in (0, 1]"));
        }
        if self.max_transcript_chars == 0
            || self.max_partial_chars == 0
            || self.max_speak_chars == 0
            || self.poll_interval_ms == 0
        {
            return Err(ConfigError("text/poll limits must be nonzero"));
        }
        if self.partial_chunk_stride_ms > 0
            && (self.partial_window_ms == 0
                || self.partial_window_ms > self.max_utterance_ms
                || self.partial_chunk_stride_ms > self.max_utterance_ms)
        {
            return Err(ConfigError("partial chunking exceeds utterance cap"));
        }
        if self.continuous_idle_pause_ms > 0
            && self.continuous_idle_pause_ms < u64::from(self.trailing_silence_ms)
        {
            return Err(ConfigError(
                "continuous idle pause must not precede trailing silence",
            ));
        }
        let _ = self.max_samples();
        Ok(())
    }

    fn samples_for_ms(&self, ms: u32) -> usize {
        let rate = self.sample_rate_hz as usize;
        let channels = self.channels as usize;
        rate.saturating_mul(channels).saturating_mul(ms as usize) / 1_000
    }

    fn max_samples(&self) -> usize {
        self.samples_for_ms(self.max_utterance_ms).max(1)
    }

    fn min_speech_samples(&self) -> usize {
        self.samples_for_ms(self.min_speech_ms).max(1)
    }

    fn trailing_silence_samples(&self) -> usize {
        self.samples_for_ms(self.trailing_silence_ms)
    }

    fn pre_roll_samples(&self) -> usize {
        self.samples_for_ms(self.pre_roll_ms)
    }

    fn max_chunk_samples(&self) -> usize {
        self.samples_for_ms(self.max_chunk_ms).max(1)
    }

    fn partial_window_samples(&self) -> usize {
        self.samples_for_ms(self.partial_window_ms).max(1)
    }

    fn partial_stride_samples(&self) -> usize {
        self.samples_for_ms(self.partial_chunk_stride_ms).max(1)
    }
}

/// Invalid engine configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigError(pub &'static str);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ConfigError {}

/// Non-blocking command/event handle failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandError {
    /// Bounded command queue is full; retry after processing events.
    Busy,
    /// Engine worker has exited.
    Closed,
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Busy => "voice control queue is full",
            Self::Closed => "voice engine is closed",
        })
    }
}

impl std::error::Error for CommandError {}

/// Snapshot of the live voice lane for UI state and admission checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceSnapshot {
    /// Current presentation state.
    pub state: AudioState,
    /// Live session open.
    pub live: bool,
    /// Microphone muted by the user.
    pub muted: bool,
    /// Microphone consent currently granted for this session.
    pub mic_consent: bool,
    /// Microphone capture is active.
    pub mic_active: bool,
    /// Cleanup/admission lock is engaged (no new work until retry/unlock).
    pub cleanup_locked: bool,
    /// Speech output is active.
    pub speaking: bool,
    /// Transcription is in flight (including while continuous capture stays on).
    pub transcribing: bool,
    /// Termination cleanup is waiting for worker confirmation.
    pub cleanup_pending: bool,
}

/// Monotonic clock in milliseconds used only for cleanup grace deadlines.
pub trait MonotonicClock: Send + Sync {
    /// Milliseconds from an arbitrary monotonic origin.
    fn now_ms(&self) -> u64;
}

/// System monotonic clock.
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    /// Creates a clock anchored at process start.
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl MonotonicClock for SystemClock {
    fn now_ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }
}

/// Port for native or fake live microphone capture.
///
/// `start` must only be called by the engine after explicit opt-in checks.
/// Adapters never persist audio. `cancel` and `stop` must return `Ok(())` only
/// after the driver no longer owns any pinned buffer; an adapter that cannot
/// confirm release must keep its buffers alive and return an error.
pub trait LiveCapture: Send {
    /// Starts device capture with the fixed normalized 16 kHz mono contract.
    fn start(&mut self) -> Result<(), CaptureFailure>;
    /// Returns one in-memory chunk or `None` on timeout; never blocks longer
    /// than `wait` plus bounded driver work.
    fn poll_chunk(&mut self, wait: Duration) -> Result<Option<AudioClip>, CaptureFailure>;
    /// Stops normal capture and confirms release of device/buffers.
    fn stop(&mut self) -> Result<(), CaptureFailure>;
    /// Abandons capture and confirms release of device/buffers.
    fn cancel(&mut self) -> Result<(), CaptureFailure>;
}

/// Port for local or explicitly consented remote transcription.
///
/// Implementations call `on_text(text, is_final)`: partial calls use `false`;
/// `true` is only for the final transcript and must not be followed by another
/// final. A return of `Err` invalidates any final queued by callback.
pub trait LiveTranscriber: Send {
    /// Stable destination of audio sent by this adapter.
    fn route(&self) -> AudioRoute;
    /// Reports endpoint/runtime/language readiness; must be bounded and must
    /// not send recorded audio.
    fn readiness(&mut self) -> AsrReadiness;
    /// Transcribes one in-memory clip. Must observe `cancel` promptly.
    fn transcribe(
        &mut self,
        clip: &AudioClip,
        cancel: &StopToken,
        on_text: &mut dyn FnMut(&str, bool) -> Result<(), &'static str>,
    ) -> Result<(), TranscribeError>;
}

/// Port for local or explicitly consented remote speech output.
pub trait LiveSpeaker: Send {
    /// Stable backend identity; remote variants still require exact route
    /// consent including controls before `speak` is called.
    fn backend(&self) -> SpeakerBackend;
    /// Renders bounded text. Must observe `cancel`, purge promptly and report
    /// whether cleanup was confirmed.
    fn speak(
        &mut self,
        text: &str,
        controls: &PlaybackControls,
        cancel: &StopToken,
    ) -> PlaybackReport;
    /// Optional retry for a previously unconfirmed playback purge.
    fn retry_cleanup(&mut self) -> bool {
        false
    }
}

/// Commands accepted by the engine worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceCommand {
    /// Explicitly opens a user-started live session; does not start the mic.
    OpenSession {
        /// Coordinator binding.
        stamp: AudioStamp,
    },
    /// Ends the live session and cancels all voice workers.
    CloseSession {
        /// Coordinator binding.
        stamp: AudioStamp,
    },
    /// Grants or revokes microphone consent separately from remote audio.
    GrantMic {
        /// True for explicit consent, false to revoke.
        granted: bool,
    },
    /// Grants or revokes explicit remote audio consent for one exact route.
    ConsentRemoteAudio {
        /// Exact destination including model/voice controls.
        route: AudioRoute,
        /// True for consent, false to revoke.
        granted: bool,
    },
    /// Starts explicit push-to-talk, toggle or continuous listening.
    StartListening {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Listening gesture mode.
        mode: ListenMode,
    },
    /// Ends listening: finishes capture, releases mic and transcribes.
    StopListening {
        /// Coordinator binding.
        stamp: AudioStamp,
    },
    /// Accessible toggle: start if idle, finish if capturing.
    ToggleListening {
        /// Coordinator binding.
        stamp: AudioStamp,
    },
    /// Mutes (releases mic) or unmutes (resumes only previously continuous
    /// or toggle listening; push-to-talk always needs a fresh press).
    SetMuted {
        /// Desired mute state.
        muted: bool,
    },
    /// Central Stop: cancels capture, ASR and playback, then reports cleanup.
    StopAll {
        /// Coordinator binding.
        stamp: AudioStamp,
    },
    /// Renders speech with UI-selected controls; supersedes older playback.
    Speak {
        /// Coordinator binding.
        stamp: AudioStamp,
        /// Bounded response text; text companion remains UI-owned.
        text: String,
        /// Voice/language/rate/volume from UI.
        controls: PlaybackControls,
    },
    /// Explicitly cancels speech output without a barge-in event.
    InterruptPlayback {
        /// Coordinator binding.
        stamp: AudioStamp,
    },
    /// Retries unconfirmed capture/playback cleanup and unlocks when verified.
    RetryCleanup {
        /// Coordinator binding.
        stamp: AudioStamp,
    },
    /// Stops the engine worker after best-effort cancellation.
    Shutdown,
}

/// Cloneable control handle to a bounded live voice worker thread.
#[derive(Clone)]
pub struct VoiceEngine {
    tx: SyncSender<VoiceCommand>,
    snapshot: Arc<Mutex<VoiceSnapshot>>,
}

impl VoiceEngine {
    /// Spawns the engine on its own thread with the system monotonic clock.
    pub fn spawn<C, A, P, E>(
        capture: C,
        transcriber: A,
        speaker: P,
        config: VoiceConfig,
        on_event: E,
    ) -> Result<Self, ConfigError>
    where
        C: LiveCapture + 'static,
        A: LiveTranscriber + 'static,
        P: LiveSpeaker + 'static,
        E: FnMut(AudioEvent) + Send + 'static,
    {
        Self::spawn_with_clock(
            capture,
            transcriber,
            speaker,
            config,
            on_event,
            Arc::new(SystemClock::new()),
        )
    }

    /// Spawns the engine with an injected monotonic clock (tests/embedding).
    pub fn spawn_with_clock<C, A, P, E>(
        capture: C,
        transcriber: A,
        speaker: P,
        config: VoiceConfig,
        on_event: E,
        clock: Arc<dyn MonotonicClock>,
    ) -> Result<Self, ConfigError>
    where
        C: LiveCapture + 'static,
        A: LiveTranscriber + 'static,
        P: LiveSpeaker + 'static,
        E: FnMut(AudioEvent) + Send + 'static,
    {
        Self::spawn_bound(
            capture,
            transcriber,
            speaker,
            config,
            on_event,
            clock,
            StopToken::default(),
        )
    }

    /// One coordinator intent. A cancelled parent cannot be rearmed by
    /// queued commands. Close the session and await positive release as usual.
    pub fn spawn_bound<C, A, P, E>(
        capture: C,
        transcriber: A,
        speaker: P,
        config: VoiceConfig,
        on_event: E,
        clock: Arc<dyn MonotonicClock>,
        parent: StopToken,
    ) -> Result<Self, ConfigError>
    where
        C: LiveCapture + 'static,
        A: LiveTranscriber + 'static,
        P: LiveSpeaker + 'static,
        E: FnMut(AudioEvent) + Send + 'static,
    {
        config.validate()?;
        let (tx, rx) = mpsc::sync_channel(64);
        let snapshot = Arc::new(Mutex::new(VoiceSnapshot {
            state: AudioState::Stopped,
            live: false,
            muted: false,
            mic_consent: false,
            mic_active: false,
            cleanup_locked: false,
            speaking: false,
            transcribing: false,
            cleanup_pending: false,
        }));
        let worker_snapshot = Arc::clone(&snapshot);
        thread::Builder::new()
            .name("orbit-voice".to_owned())
            .spawn(move || {
                let mut worker = Worker::new(
                    capture,
                    transcriber,
                    speaker,
                    config,
                    on_event,
                    clock,
                    rx,
                    worker_snapshot,
                );
                worker.parent = parent;
                worker.run();
            })
            .map_err(|_| ConfigError("voice worker thread could not start"))?;
        Ok(Self { tx, snapshot })
    }

    /// Current snapshot.
    pub fn snapshot(&self) -> VoiceSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    /// Enqueues one command without blocking.
    pub fn command(&self, command: VoiceCommand) -> Result<(), CommandError> {
        self.tx.try_send(command).map_err(|error| match error {
            TrySendError::Full(_) => CommandError::Busy,
            TrySendError::Disconnected(_) => CommandError::Closed,
        })
    }

    /// Opens a live session without starting the microphone.
    pub fn open_session(&self, stamp: AudioStamp) -> Result<(), CommandError> {
        self.command(VoiceCommand::OpenSession { stamp })
    }

    /// Ends the live session and cancels voice workers.
    pub fn close_session(&self, stamp: AudioStamp) -> Result<(), CommandError> {
        self.command(VoiceCommand::CloseSession { stamp })
    }

    /// Grants/revokes microphone consent without starting capture.
    pub fn grant_mic(&self, granted: bool) -> Result<(), CommandError> {
        self.command(VoiceCommand::GrantMic { granted })
    }

    /// Grants/revokes remote audio consent for an exact route.
    pub fn consent_remote_audio(
        &self,
        route: AudioRoute,
        granted: bool,
    ) -> Result<(), CommandError> {
        self.command(VoiceCommand::ConsentRemoteAudio { route, granted })
    }

    /// Starts listening in the given mode after consent checks.
    pub fn start_listening(&self, stamp: AudioStamp, mode: ListenMode) -> Result<(), CommandError> {
        self.command(VoiceCommand::StartListening { stamp, mode })
    }

    /// Ends capture, transcribes the bounded utterance and releases the mic.
    pub fn stop_listening(&self, stamp: AudioStamp) -> Result<(), CommandError> {
        self.command(VoiceCommand::StopListening { stamp })
    }

    /// Accessible start/stop listening toggle.
    pub fn toggle_listening(&self, stamp: AudioStamp) -> Result<(), CommandError> {
        self.command(VoiceCommand::ToggleListening { stamp })
    }

    /// Mutes/unmutes capture without ending the live session.
    pub fn set_muted(&self, muted: bool) -> Result<(), CommandError> {
        self.command(VoiceCommand::SetMuted { muted })
    }

    /// Cancels all voice activity and reports cleanup.
    pub fn stop_all(&self, stamp: AudioStamp) -> Result<(), CommandError> {
        self.command(VoiceCommand::StopAll { stamp })
    }

    /// Queues interruptible speech output with UI-selected controls.
    pub fn speak(
        &self,
        stamp: AudioStamp,
        text: impl Into<String>,
        controls: PlaybackControls,
    ) -> Result<(), CommandError> {
        self.command(VoiceCommand::Speak {
            stamp,
            text: text.into(),
            controls,
        })
    }

    /// Cancels playback without emitting a barge-in event.
    pub fn interrupt_playback(&self, stamp: AudioStamp) -> Result<(), CommandError> {
        self.command(VoiceCommand::InterruptPlayback { stamp })
    }

    /// Retries unconfirmed cleanup.
    pub fn retry_cleanup(&self, stamp: AudioStamp) -> Result<(), CommandError> {
        self.command(VoiceCommand::RetryCleanup { stamp })
    }

    /// Requests graceful shutdown.
    pub fn shutdown(&self) -> Result<(), CommandError> {
        self.command(VoiceCommand::Shutdown)
    }
}

// ---------------------------------------------------------------------------
// Worker implementation
// ---------------------------------------------------------------------------

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct LockFlags {
    microphone: bool,
    transcription: bool,
    playback: bool,
}

impl LockFlags {
    fn any(self) -> bool {
        self.microphone || self.transcription || self.playback
    }
}

struct PendingCleanup {
    stamp: AudioStamp,
    cause: CleanupCause,
    wait_asr: bool,
    wait_playback: bool,
    hard_failure: bool,
    started_ms: u64,
    reported_unconfirmed: bool,
}

struct Utterance {
    id: u64,
    stamp: AudioStamp,
    samples: Vec<f32>,
    voiced_samples: usize,
    trailing_silence_samples: usize,
    next_partial_at: usize,
}

struct PendingFinal {
    utterance: u64,
    stamp: AudioStamp,
    clip: AudioClip,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AsrJobKind {
    Partial,
    Final,
}

struct ActiveAsr {
    job_id: u64,
    kind: AsrJobKind,
    utterance: u64,
    stamp: AudioStamp,
    cancel: StopToken,
    cancel_requested: bool,
    thread: Option<JoinHandle<()>>,
}

struct AsrPartial {
    job_id: u64,
    text: String,
}

struct AsrDone {
    job_id: u64,
    result: Result<Option<String>, TranscribeError>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlaybackCancel {
    Stop,
    BargeIn,
    Superseded,
    Interrupt,
    ConsentRevoked,
}

struct Speaking {
    generation: u64,
    stamp: AudioStamp,
    route: AudioRoute,
    cancel: StopToken,
    cancel_requested: bool,
    cancel_reason: Option<PlaybackCancel>,
    cancel_since_ms: Option<u64>,
    barge_in_emitted: bool,
    unconfirmed_emitted: bool,
    thread: Option<JoinHandle<()>>,
}

struct PlaybackDone {
    generation: u64,
    report: PlaybackReport,
}

struct QueuedSpeak {
    generation: u64,
    stamp: AudioStamp,
    text: String,
    controls: PlaybackControls,
    route: AudioRoute,
}

struct Worker<C, A, P, E> {
    parent: StopToken,
    capture: C,
    transcriber: Arc<Mutex<A>>,
    speaker: Arc<Mutex<P>>,
    config: VoiceConfig,
    emit: E,
    clock: Arc<dyn MonotonicClock>,
    commands: Receiver<VoiceCommand>,
    snapshot: Arc<Mutex<VoiceSnapshot>>,
    last_stamp: AudioStamp,
    last_voice_ms: u64,
    live: bool,
    mic_consent: bool,
    muted: bool,
    consents: Vec<AudioRoute>,
    listen_mode: Option<ListenMode>,
    listen_stamp: Option<AudioStamp>,
    paused_listen: Option<ListenMode>,
    capture_active: bool,
    capture_needs_cleanup: bool,
    pre_roll: Vec<f32>,
    current: Option<Utterance>,
    utterance_counter: u64,
    asr_route: AudioRoute,
    asr_streaming: bool,
    asr_ready: bool,
    asr_job_seq: u64,
    asr_job: Option<ActiveAsr>,
    asr_partial_rx: Receiver<AsrPartial>,
    asr_partial_tx: SyncSender<AsrPartial>,
    asr_done_rx: Receiver<AsrDone>,
    asr_done_tx: Sender<AsrDone>,
    pending_final: Option<PendingFinal>,
    speaker_backend: SpeakerBackend,
    playback_generation: u64,
    speaking: Option<Speaking>,
    playback_done_rx: Receiver<PlaybackDone>,
    playback_done_tx: Sender<PlaybackDone>,
    queued_speak: Option<QueuedSpeak>,
    locks: LockFlags,
    pending_cleanup: Option<PendingCleanup>,
    last_emitted_state: Option<(AudioState, bool, bool)>,
}

impl<C, A, P, E> Worker<C, A, P, E>
where
    C: LiveCapture + 'static,
    A: LiveTranscriber + 'static,
    P: LiveSpeaker + 'static,
    E: FnMut(AudioEvent) + Send + 'static,
{
    #[allow(clippy::too_many_arguments)]
    fn new(
        capture: C,
        transcriber: A,
        speaker: P,
        config: VoiceConfig,
        emit: E,
        clock: Arc<dyn MonotonicClock>,
        commands: Receiver<VoiceCommand>,
        snapshot: Arc<Mutex<VoiceSnapshot>>,
    ) -> Self {
        let asr_route = transcriber.route();
        let speaker_backend = speaker.backend();
        let (partial_tx, partial_rx) = mpsc::sync_channel(16);
        let (done_tx, done_rx) = mpsc::channel();
        let (play_tx, play_rx) = mpsc::channel();
        let mut worker = Self {
            parent: StopToken::default(),
            capture,
            transcriber: Arc::new(Mutex::new(transcriber)),
            speaker: Arc::new(Mutex::new(speaker)),
            config,
            emit,
            clock,
            commands,
            snapshot,
            last_stamp: AudioStamp::default(),
            last_voice_ms: 0,
            live: false,
            mic_consent: false,
            muted: false,
            consents: Vec::new(),
            listen_mode: None,
            listen_stamp: None,
            paused_listen: None,
            capture_active: false,
            capture_needs_cleanup: false,
            pre_roll: Vec::new(),
            current: None,
            utterance_counter: 0,
            asr_route,
            asr_streaming: false,
            asr_ready: false,
            asr_job_seq: 0,
            asr_job: None,
            asr_partial_rx: partial_rx,
            asr_partial_tx: partial_tx,
            asr_done_rx: done_rx,
            asr_done_tx: done_tx,
            pending_final: None,
            speaker_backend,
            playback_generation: 0,
            speaking: None,
            playback_done_rx: play_rx,
            playback_done_tx: play_tx,
            queued_speak: None,
            locks: LockFlags::default(),
            pending_cleanup: None,
            last_emitted_state: None,
        };
        worker.pre_roll.reserve(worker.config.pre_roll_samples());
        worker.publish(true);
        worker
    }

    // A Stop may be enqueued by a consumer of a partial transcript while
    // the worker is already draining ASR results. Recheck the command FIFO
    // after dequeuing each result, before admitting its effects.
    fn drain_commands(&mut self) -> bool {
        loop {
            match self.commands.try_recv() {
                Ok(command) => {
                    if self.handle_command(command) {
                        return true;
                    }
                }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => return true,
            }
        }
    }
    fn run(&mut self) {
        loop {
            let now = self.now();
            self.check_continuous_idle(now);
            self.settle_cleanup();
            if self.drain_commands() || self.drain_async() {
                self.shutdown();
                return;
            }
            self.settle_cleanup();
            if self.parent.cancelled() && self.capture_active && !self.capture_needs_cleanup {
                self.listen_mode = None;
                self.clear_utterance();
                self.begin_termination(CleanupCause::Stop, self.last_stamp, true, true);
            }
            if self.capture_active && !self.capture_needs_cleanup {
                let wait = Duration::from_millis(self.config.poll_interval_ms);
                match self.capture.poll_chunk(wait) {
                    Ok(Some(chunk)) => {
                        self.handle_chunk(chunk);
                        if self.drain_async() {
                            self.shutdown();
                            return;
                        }
                    }
                    Ok(None) => {}
                    Err(failure) => self.handle_capture_failure(failure),
                }
            } else {
                if self.asr_job.is_none()
                    && self.speaking.is_none()
                    && self.pending_cleanup.is_none()
                {
                    // Fully idle: block on commands without periodic wakeups.
                    // Publish first so asynchronous completions processed above
                    // are visible before this thread sleeps.
                    self.publish(false);
                    match self.commands.recv() {
                        Ok(command) => {
                            if self.handle_command(command) {
                                self.shutdown();
                                return;
                            }
                        }
                        Err(_) => {
                            self.shutdown();
                            return;
                        }
                    }
                } else {
                    match self
                        .commands
                        .recv_timeout(Duration::from_millis(self.config.poll_interval_ms))
                    {
                        Ok(command) => {
                            if self.handle_command(command) {
                                self.shutdown();
                                return;
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => {
                            self.shutdown();
                            return;
                        }
                    }
                }
            }
            self.check_continuous_idle(self.now());
            self.settle_cleanup();
            self.publish(false);
        }
    }

    fn emit(&mut self, event: AudioEvent) {
        // Consumers can request another operation before the callback
        // returns. Publish settled locks and mic state first, including on
        // failed start and retry. UtteranceEnd is only a capture receipt:
        // stop_listening still has to choose the next transcription state.
        if matches!(&event, AudioEvent::CleanupResult { result, .. }
            if result.cause != CleanupCause::UtteranceEnd || !result.confirmed)
        {
            self.publish(false);
        }
        (self.emit)(event);
    }

    fn event_stamp(&self) -> AudioStamp {
        if let Some(utt) = &self.current {
            utt.stamp
        } else if let Some(stamp) = self.listen_stamp {
            stamp
        } else if let Some(job) = &self.asr_job {
            job.stamp
        } else if let Some(speaking) = &self.speaking {
            speaking.stamp
        } else if let Some(pending) = &self.pending_cleanup {
            pending.stamp
        } else {
            self.last_stamp
        }
    }

    fn presented_state(&self) -> AudioState {
        if self.locks.any() {
            return AudioState::Error;
        }
        if self.pending_cleanup.is_some() {
            return AudioState::Stopping;
        }
        if self.capture_active {
            return AudioState::Listening;
        }
        if self.speaking.is_some() {
            return AudioState::Speaking;
        }
        if self.asr_job.is_some() || self.pending_final.is_some() {
            return AudioState::Transcribing;
        }
        if self.live {
            AudioState::Ready
        } else {
            AudioState::Stopped
        }
    }

    fn publish(&mut self, force: bool) {
        let state = self.presented_state();
        let snapshot = VoiceSnapshot {
            state,
            live: self.live,
            muted: self.muted,
            mic_consent: self.mic_consent,
            mic_active: self.capture_active && !self.capture_needs_cleanup,
            cleanup_locked: self.locks.any(),
            speaking: self.speaking.is_some(),
            transcribing: self.asr_job.is_some() || self.pending_final.is_some(),
            cleanup_pending: self.pending_cleanup.is_some(),
        };
        let mic_active = snapshot.mic_active;
        let key = (state, self.muted, mic_active);
        *self
            .snapshot
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = snapshot;
        if force || self.last_emitted_state != Some(key) {
            self.last_emitted_state = Some(key);
            let stamp = self.event_stamp();
            (self.emit)(AudioEvent::AudioState {
                stamp,
                state,
                muted: self.muted,
                mic_active,
            });
        }
    }

    fn now(&self) -> u64 {
        self.clock.now_ms()
    }

    fn route_is_consented(&self, route: &AudioRoute) -> bool {
        !route.is_remote() || self.consents.contains(route)
    }

    fn clear_utterance(&mut self) {
        self.current = None;
        self.pre_roll.clear();
        self.pending_final = None;
    }

    // -----------------------------------------------------------------------
    // Command handling
    // -----------------------------------------------------------------------

    /// Returns true when the worker should shut down.
    fn handle_command(&mut self, command: VoiceCommand) -> bool {
        match command {
            VoiceCommand::OpenSession { stamp } => {
                self.last_stamp = stamp;
                if self.locks.any() {
                    self.emit(AudioEvent::MicUnavailable {
                        stamp,
                        reason: MicUnavailableReason::CleanupPending,
                    });
                    return false;
                }
                if self.live
                    && (self.capture_active
                        || self.capture_needs_cleanup
                        || self.asr_job.is_some()
                        || self.speaking.is_some()
                        || self.pending_cleanup.is_some()
                        || self.queued_speak.is_some())
                {
                    // Reopening an already-active live session supersedes old
                    // audio/transcripts; release workers before starting fresh.
                    self.listen_mode = None;
                    self.listen_stamp = None;
                    self.paused_listen = None;
                    self.clear_utterance();
                    self.cancel_queued_speak();
                    self.begin_termination(CleanupCause::SessionClosed, stamp, true, true);
                    if self.locks.any() {
                        self.live = false;
                        self.publish(false);
                        return false;
                    }
                }
                self.live = true;
                self.mic_consent = false;
                self.consents.clear();
                self.listen_mode = None;
                self.listen_stamp = None;
                self.paused_listen = None;
                self.clear_utterance();
                self.publish(false);
            }
            VoiceCommand::CloseSession { stamp } => {
                self.last_stamp = stamp;
                self.live = false;
                self.mic_consent = false;
                self.consents.clear();
                self.listen_mode = None;
                self.listen_stamp = None;
                self.paused_listen = None;
                self.clear_utterance();
                self.cancel_queued_speak();
                self.begin_termination(CleanupCause::SessionClosed, stamp, true, true);
                self.publish(false);
            }
            VoiceCommand::GrantMic { granted } => {
                if granted {
                    if !self.locks.any() {
                        self.mic_consent = true;
                        self.publish(false);
                    }
                } else {
                    self.mic_consent = false;
                    self.paused_listen = None;
                    let had_activity = self.capture_active
                        || self.capture_needs_cleanup
                        || self.asr_job.is_some()
                        || self.current.is_some();
                    self.listen_mode = None;
                    self.listen_stamp = None;
                    self.clear_utterance();
                    if had_activity {
                        self.begin_termination(
                            CleanupCause::MicRevoked,
                            self.last_stamp,
                            true,
                            false,
                        );
                    }
                    self.publish(false);
                }
            }
            VoiceCommand::ConsentRemoteAudio { route, granted } => {
                if granted {
                    if !self.consents.contains(&route) {
                        self.consents.push(route);
                    }
                } else {
                    self.consents.retain(|allowed| allowed != &route);
                    let asr_matches = self
                        .asr_job
                        .as_ref()
                        .is_some_and(|_| self.asr_route == route);
                    if asr_matches {
                        self.cancel_asr_for_consent_revoke();
                    }
                    if self
                        .pending_final
                        .as_ref()
                        .is_some_and(|pending| self.pending_final_route_matches(&route, pending))
                    {
                        self.pending_final = None;
                    }
                    let playback_matches = self
                        .speaking
                        .as_ref()
                        .is_some_and(|speaking| speaking.route == route);
                    if playback_matches {
                        self.cancel_playback(PlaybackCancel::ConsentRevoked);
                    }
                    let queued_matches = self
                        .queued_speak
                        .as_ref()
                        .is_some_and(|queued| queued.route == route);
                    if queued_matches {
                        self.cancel_queued_speak();
                    }
                }
                self.publish(false);
            }
            VoiceCommand::StartListening { stamp, mode } => {
                self.last_stamp = stamp;
                self.start_listening(stamp, mode);
                self.publish(false);
            }
            VoiceCommand::StopListening { stamp } => {
                self.last_stamp = stamp;
                self.stop_listening(stamp);
                self.publish(false);
            }
            VoiceCommand::ToggleListening { stamp } => {
                self.last_stamp = stamp;
                if self.capture_active && !self.capture_needs_cleanup {
                    self.stop_listening(stamp);
                } else {
                    self.start_listening(stamp, ListenMode::Toggle);
                }
                self.publish(false);
            }
            VoiceCommand::SetMuted { muted } => {
                self.set_muted(muted);
                self.publish(false);
            }
            VoiceCommand::StopAll { stamp } => {
                self.last_stamp = stamp;
                self.listen_mode = None;
                self.listen_stamp = None;
                self.paused_listen = None;
                self.clear_utterance();
                self.cancel_queued_speak();
                self.begin_termination(CleanupCause::Stop, stamp, true, true);
                self.publish(false);
            }
            VoiceCommand::Speak {
                stamp,
                text,
                controls,
            } => {
                self.last_stamp = stamp;
                self.request_speak(stamp, text, controls);
                self.publish(false);
            }
            VoiceCommand::InterruptPlayback { stamp } => {
                self.last_stamp = stamp;
                self.cancel_queued_speak();
                self.cancel_playback(PlaybackCancel::Interrupt);
                self.publish(false);
            }
            VoiceCommand::RetryCleanup { stamp } => {
                self.last_stamp = stamp;
                self.retry_cleanup(stamp);
                self.publish(false);
            }
            VoiceCommand::Shutdown => return true,
        }
        false
    }

    fn pending_final_route_matches(&self, route: &AudioRoute, _pending: &PendingFinal) -> bool {
        self.asr_route == *route
    }

    fn cancel_queued_speak(&mut self) {
        if let Some(queued) = self.queued_speak.take() {
            self.emit(AudioEvent::PlaybackState {
                stamp: queued.stamp,
                playback: queued.generation,
                state: PlaybackState::Cancelled,
                reason: Some("superseded"),
            });
        }
    }

    fn cancel_playback(&mut self, reason: PlaybackCancel) {
        let now = self.now();
        if let Some(speaking) = &mut self.speaking {
            speaking.cancel.request_stop();
            if !speaking.cancel_requested {
                speaking.cancel_requested = true;
                speaking.cancel_reason = Some(reason);
                speaking.cancel_since_ms = Some(now);
            }
        }
    }

    fn cancel_asr(&mut self) {
        self.pending_final = None;
        if let Some(job) = &mut self.asr_job {
            job.cancel.request_stop();
            job.cancel_requested = true;
        }
    }

    fn cancel_asr_for_consent_revoke(&mut self) {
        self.cancel_asr();
    }

    fn start_listening(&mut self, stamp: AudioStamp, mode: ListenMode) {
        if self.parent.cancelled() {
            return;
        }
        if self.locks.any() || self.capture_needs_cleanup || self.pending_cleanup.is_some() {
            self.emit(AudioEvent::MicUnavailable {
                stamp,
                reason: MicUnavailableReason::CleanupPending,
            });
            return;
        }
        if !self.live {
            self.emit(AudioEvent::MicUnavailable {
                stamp,
                reason: MicUnavailableReason::LiveSessionRequired,
            });
            return;
        }
        if self.muted {
            self.emit(AudioEvent::MicUnavailable {
                stamp,
                reason: MicUnavailableReason::Muted,
            });
            return;
        }
        if !self.mic_consent {
            self.emit(AudioEvent::MicUnavailable {
                stamp,
                reason: MicUnavailableReason::MicConsentRequired,
            });
            return;
        }
        if self.capture_active {
            self.emit(AudioEvent::MicUnavailable {
                stamp,
                reason: MicUnavailableReason::AlreadyListening,
            });
            return;
        }
        // A new utterance bound to a different session/job/intent/epoch
        // supersedes any older in-flight transcription; its late result is
        // dropped rather than emitted under the new binding.
        if let Some(job) = &self.asr_job {
            if job.stamp != stamp {
                self.cancel_asr();
            }
        }
        // Destination readiness is checked before the microphone is opened so
        // a missing service yields typed UI guidance without capturing audio.
        if self.asr_job.is_none() {
            self.refresh_asr_route();
            let route = self.asr_route.clone();
            if !self.route_is_consented(&route) {
                self.emit(AudioEvent::RecognitionUnavailable {
                    stamp,
                    reason: "remote_audio_not_consented",
                });
                return;
            }
            let readiness = {
                match self.transcriber.try_lock() {
                    Ok(mut guard) => Ok(guard.readiness()),
                    Err(_) => Err(()),
                }
            };
            let readiness = match readiness {
                Ok(readiness) => readiness,
                Err(()) => {
                    self.emit(AudioEvent::RecognitionUnavailable {
                        stamp,
                        reason: "transcriber_busy",
                    });
                    return;
                }
            };
            match readiness {
                AsrReadiness::Ready { streaming } => {
                    self.asr_streaming = streaming;
                    self.asr_ready = true;
                }
                AsrReadiness::Unavailable(reason) => {
                    self.asr_ready = false;
                    self.emit(AudioEvent::RecognitionUnavailable { stamp, reason });
                    return;
                }
            }
        }
        if self.speaking.is_some() {
            let upcoming = self.utterance_counter.saturating_add(1);
            self.emit_barge_in_once(stamp, upcoming);
        }
        if self.parent.cancelled() {
            return;
        }
        match self.capture.start() {
            Ok(()) => {
                self.capture_active = true;
                self.capture_needs_cleanup = false;
                self.listen_mode = Some(mode);
                self.listen_stamp = Some(stamp);
                self.pre_roll.clear();
                self.current = None;
                self.pending_final = None;
                self.last_voice_ms = self.now();
            }
            Err(failure) => {
                // A failed start may still have activated the device: always
                // attempt release and never report Ready while unconfirmed.
                match self.capture.cancel() {
                    Ok(()) => {
                        self.capture_active = false;
                        self.capture_needs_cleanup = false;
                    }
                    Err(_) => {
                        self.capture_active = false;
                        self.capture_needs_cleanup = true;
                        self.engage_lock(LockFlags {
                            microphone: true,
                            ..LockFlags::default()
                        });
                        self.emit(AudioEvent::CleanupResult {
                            stamp,
                            result: CleanupResult {
                                confirmed: false,
                                microphone: false,
                                playback: !self.locks.playback,
                                transcription: !self.locks.transcription,
                                cause: CleanupCause::Error,
                            },
                        });
                    }
                }
                self.emit(AudioEvent::MicUnavailable {
                    stamp,
                    reason: failure.reason,
                });
            }
        }
    }

    fn refresh_asr_route(&mut self) {
        if let Ok(guard) = self.transcriber.try_lock() {
            self.asr_route = guard.route();
        }
    }

    fn stop_listening(&mut self, stamp: AudioStamp) {
        self.paused_listen = None;
        if !self.capture_active || self.capture_needs_cleanup {
            self.listen_mode = None;
            self.listen_stamp = None;
            return;
        }
        // Drain an already completed chunk before releasing the device.
        for _ in 0..4 {
            match self.capture.poll_chunk(Duration::ZERO) {
                Ok(Some(chunk)) => self.handle_chunk(chunk),
                Ok(None) => break,
                Err(failure) => {
                    self.handle_capture_failure(failure);
                    return;
                }
            }
        }
        if !self.capture_active || self.capture_needs_cleanup {
            return;
        }
        match self.capture.stop() {
            Ok(()) => {
                self.capture_active = false;
                self.emit_cleanup(stamp, CleanupCause::UtteranceEnd, true);
            }
            Err(_) => {
                let failed_utterance = self.current.take();
                match self.capture.cancel() {
                    Ok(()) => {
                        self.capture_active = false;
                        self.listen_mode = None;
                        self.listen_stamp = None;
                        self.clear_utterance();
                        if let Some(utt) = failed_utterance {
                            self.emit(AudioEvent::VoiceActivity {
                                stamp: utt.stamp,
                                utterance: utt.id,
                                activity: VoiceActivity::SpeechEnd,
                            });
                            self.emit(AudioEvent::UtteranceDiscarded {
                                stamp: utt.stamp,
                                utterance: utt.id,
                                reason: DiscardReason::CaptureFailed,
                            });
                        }
                        self.emit_cleanup(stamp, CleanupCause::UtteranceEnd, true);
                        let next = self.utterance_counter.saturating_add(1);
                        self.emit(AudioEvent::UtteranceDiscarded {
                            stamp,
                            utterance: next,
                            reason: DiscardReason::CaptureFailed,
                        });
                        self.emit(AudioEvent::MicUnavailable {
                            stamp,
                            reason: MicUnavailableReason::DriverFailure,
                        });
                    }
                    Err(_) => {
                        self.capture_active = false;
                        self.capture_needs_cleanup = true;
                        self.listen_mode = None;
                        self.listen_stamp = None;
                        self.clear_utterance();
                        self.engage_lock(LockFlags {
                            microphone: true,
                            ..LockFlags::default()
                        });
                        self.emit(AudioEvent::CleanupResult {
                            stamp,
                            result: CleanupResult {
                                confirmed: false,
                                microphone: false,
                                playback: !self.locks.playback,
                                transcription: !self.locks.transcription,
                                cause: CleanupCause::UtteranceEnd,
                            },
                        });
                    }
                }
                return;
            }
        }
        self.listen_mode = None;
        self.listen_stamp = None;
        if let Some(utt) = self.current.take() {
            self.finalize_utterance(utt);
        } else {
            let next = self.utterance_counter.saturating_add(1);
            self.utterance_counter = next;
            self.emit(AudioEvent::UtteranceDiscarded {
                stamp,
                utterance: next,
                reason: DiscardReason::Silence,
            });
        }
    }

    fn handle_capture_failure(&mut self, failure: CaptureFailure) {
        let stamp = self.event_stamp();
        if let Some(utt) = self.current.take() {
            self.emit(AudioEvent::VoiceActivity {
                stamp: utt.stamp,
                utterance: utt.id,
                activity: VoiceActivity::SpeechEnd,
            });
            self.emit(AudioEvent::UtteranceDiscarded {
                stamp: utt.stamp,
                utterance: utt.id,
                reason: DiscardReason::CaptureFailed,
            });
        }
        self.listen_mode = None;
        self.listen_stamp = None;
        self.paused_listen = None;
        self.clear_utterance();
        self.cancel_asr();
        if self.capture_active || self.capture_needs_cleanup {
            match self.capture.cancel() {
                Ok(()) => {
                    self.capture_active = false;
                    self.capture_needs_cleanup = false;
                    self.emit_cleanup(stamp, CleanupCause::Error, true);
                }
                Err(_) => {
                    self.capture_active = false;
                    self.capture_needs_cleanup = true;
                    self.engage_lock(LockFlags {
                        microphone: true,
                        ..LockFlags::default()
                    });
                    self.emit(AudioEvent::CleanupResult {
                        stamp,
                        result: CleanupResult {
                            confirmed: !(self.locks.transcription || self.locks.playback),
                            microphone: false,
                            playback: !self.locks.playback,
                            transcription: !self.locks.transcription,
                            cause: CleanupCause::Error,
                        },
                    });
                }
            }
        }
        self.emit(AudioEvent::MicUnavailable {
            stamp,
            reason: failure.reason,
        });
    }

    fn set_muted(&mut self, muted: bool) {
        if muted == self.muted {
            return;
        }
        if muted {
            self.muted = true;
            self.paused_listen = match self.listen_mode {
                Some(ListenMode::Continuous) | Some(ListenMode::Toggle) => self.listen_mode,
                _ => None,
            };
            let had_mic_activity = self.capture_active
                || self.capture_needs_cleanup
                || self.asr_job.is_some()
                || self.current.is_some();
            self.listen_mode = None;
            self.listen_stamp = None;
            self.clear_utterance();
            if had_mic_activity && !self.locks.any() {
                self.begin_mic_cancel_with_asr(CleanupCause::Mute, self.last_stamp);
            } else {
                self.cancel_asr();
            }
        } else {
            self.muted = false;
            if let Some(mode) = self.paused_listen.take() {
                if self.live && self.mic_consent && !self.locks.any() && self.asr_job.is_none() {
                    let stamp = self.last_stamp;
                    self.start_listening(stamp, mode);
                }
            }
        }
    }

    fn begin_mic_cancel_with_asr(&mut self, cause: CleanupCause, stamp: AudioStamp) {
        self.cancel_asr();
        let mut hard_failure = false;
        if self.capture_active || self.capture_needs_cleanup {
            match self.capture.cancel() {
                Ok(()) => {
                    self.capture_active = false;
                    self.capture_needs_cleanup = false;
                }
                Err(_) => {
                    self.capture_active = false;
                    self.capture_needs_cleanup = true;
                    hard_failure = true;
                    self.locks.microphone = true;
                    self.live = false;
                }
            }
        }
        let wait_asr = self.asr_job.is_some();
        self.merge_pending_cleanup(PendingCleanup {
            stamp,
            cause,
            wait_asr,
            wait_playback: false,
            hard_failure,
            started_ms: self.now(),
            reported_unconfirmed: false,
        });
    }

    fn begin_termination(
        &mut self,
        cause: CleanupCause,
        stamp: AudioStamp,
        cancel_asr: bool,
        cancel_playback: bool,
    ) {
        if cancel_asr {
            self.cancel_asr();
        }
        if cancel_playback {
            self.cancel_playback(PlaybackCancel::Stop);
        }
        let mut hard_failure = false;
        if self.capture_active || self.capture_needs_cleanup {
            match self.capture.cancel() {
                Ok(()) => {
                    self.capture_active = false;
                    self.capture_needs_cleanup = false;
                }
                Err(_) => {
                    self.capture_active = false;
                    self.capture_needs_cleanup = true;
                    hard_failure = true;
                    self.locks.microphone = true;
                    self.live = false;
                }
            }
        }
        let wait_asr = cancel_asr && self.asr_job.is_some();
        let wait_playback = cancel_playback && self.speaking.is_some();
        self.merge_pending_cleanup(PendingCleanup {
            stamp,
            cause,
            wait_asr,
            wait_playback,
            hard_failure,
            started_ms: self.now(),
            reported_unconfirmed: false,
        });
    }

    fn merge_pending_cleanup(&mut self, new_pending: PendingCleanup) {
        if let Some(existing) = &mut self.pending_cleanup {
            existing.wait_asr = existing.wait_asr || new_pending.wait_asr;
            existing.wait_playback = existing.wait_playback || new_pending.wait_playback;
            existing.hard_failure = existing.hard_failure || new_pending.hard_failure;
            existing.cause = new_pending.cause;
            existing.stamp = new_pending.stamp;
            if new_pending.started_ms > existing.started_ms && !existing.reported_unconfirmed {
                existing.started_ms = new_pending.started_ms;
            }
        } else {
            self.pending_cleanup = Some(new_pending);
        }
        self.settle_cleanup();
    }

    fn engage_lock(&mut self, flags: LockFlags) {
        self.locks.microphone |= flags.microphone;
        self.locks.transcription |= flags.transcription;
        self.locks.playback |= flags.playback;
        if self.locks.any() {
            self.live = false;
            self.queued_speak = None;
        }
    }

    fn emit_cleanup(&mut self, stamp: AudioStamp, cause: CleanupCause, confirmed: bool) {
        self.emit(AudioEvent::CleanupResult {
            stamp,
            result: CleanupResult {
                confirmed,
                microphone: !self.locks.microphone && !self.capture_needs_cleanup,
                playback: !self.locks.playback,
                transcription: !self.locks.transcription,
                cause,
            },
        });
    }

    fn check_continuous_idle(&mut self, now: u64) {
        if self.locks.any()
            || self.pending_cleanup.is_some()
            || !self.capture_active
            || self.capture_needs_cleanup
            || self.listen_mode != Some(ListenMode::Continuous)
            || self.current.is_some()
            || self.config.continuous_idle_pause_ms == 0
            || now.saturating_sub(self.last_voice_ms) < self.config.continuous_idle_pause_ms
        {
            return;
        }
        let stamp = self.listen_stamp.unwrap_or(self.last_stamp);
        self.listen_mode = None;
        self.listen_stamp = None;
        self.pre_roll.clear();
        self.pending_final = None;
        let mut cleanup_failed = self.capture.stop().is_err();
        if cleanup_failed {
            cleanup_failed = self.capture.cancel().is_err();
        }
        self.capture_active = false;
        if cleanup_failed {
            self.capture_needs_cleanup = true;
            self.engage_lock(LockFlags {
                microphone: true,
                ..LockFlags::default()
            });
            self.emit(AudioEvent::CleanupResult {
                stamp,
                result: CleanupResult {
                    confirmed: false,
                    microphone: false,
                    playback: !self.locks.playback,
                    transcription: !self.locks.transcription,
                    cause: CleanupCause::IdleTimeout,
                },
            });
        } else {
            self.emit_cleanup(stamp, CleanupCause::IdleTimeout, true);
        }
    }

    fn settle_cleanup(&mut self) {
        let now = self.now();
        // Independent playback-cancel timeout (e.g. barge-in without StopAll).
        let mut playback_timeout: Option<(AudioStamp, u64)> = None;
        if let Some(speaking) = &mut self.speaking {
            if speaking.cancel_requested && !speaking.unconfirmed_emitted {
                if let Some(since) = speaking.cancel_since_ms {
                    if now.saturating_sub(since) >= self.config.cleanup_grace_ms {
                        speaking.unconfirmed_emitted = true;
                        playback_timeout = Some((speaking.stamp, speaking.generation));
                    }
                }
            }
        }
        if let Some((stamp, generation)) = playback_timeout {
            self.emit(AudioEvent::PlaybackState {
                stamp,
                playback: generation,
                state: PlaybackState::CleanupUnconfirmed,
                reason: Some("playback_cleanup_unconfirmed"),
            });
            self.locks.playback = true;
            self.live = false;
            if self.pending_cleanup.is_none() {
                self.emit_cleanup(stamp, CleanupCause::Stop, false);
            }
        }
        let Some(mut pending) = self.pending_cleanup.take() else {
            return;
        };
        if pending.wait_asr && self.asr_job.is_none() {
            // ASR settled after cancellation/timeout; late output was dropped.
            pending.wait_asr = false;
            if !pending.hard_failure {
                self.locks.transcription = false;
            }
        }
        if pending.wait_playback && self.speaking.is_none() {
            pending.wait_playback = false;
            if !pending.hard_failure {
                self.locks.playback = false;
            }
        }
        let any_wait = pending.wait_asr || pending.wait_playback;
        let elapsed = now.saturating_sub(pending.started_ms) >= self.config.cleanup_grace_ms;
        let mut emit_event: Option<(AudioStamp, CleanupResult)> = None;
        let mut clear_pending = false;
        if pending.hard_failure {
            if !pending.reported_unconfirmed {
                pending.reported_unconfirmed = true;
                emit_event = Some((
                    pending.stamp,
                    CleanupResult {
                        confirmed: false,
                        microphone: !self.locks.microphone,
                        playback: !self.locks.playback,
                        transcription: !self.locks.transcription,
                        cause: pending.cause,
                    },
                ));
            }
            if !any_wait {
                clear_pending = true;
            }
        } else if any_wait {
            if elapsed && !pending.reported_unconfirmed {
                pending.reported_unconfirmed = true;
                if pending.wait_asr {
                    self.locks.transcription = true;
                }
                if pending.wait_playback {
                    self.locks.playback = true;
                    if let Some(speaking) = &mut self.speaking {
                        speaking.unconfirmed_emitted = true;
                    }
                }
                self.live = false;
                emit_event = Some((
                    pending.stamp,
                    CleanupResult {
                        confirmed: false,
                        microphone: !self.locks.microphone,
                        playback: !self.locks.playback,
                        transcription: !self.locks.transcription,
                        cause: pending.cause,
                    },
                ));
            }
        } else {
            // No hard failure and every requested worker settled.
            emit_event = Some((
                pending.stamp,
                CleanupResult {
                    confirmed: true,
                    microphone: !self.locks.microphone && !self.capture_needs_cleanup,
                    playback: !self.locks.playback,
                    transcription: !self.locks.transcription,
                    cause: pending.cause,
                },
            ));
            // Clear locks created solely by a resolved timeout.
            self.locks.transcription = false;
            self.locks.playback = false;
            clear_pending = true;
        }
        if !clear_pending {
            self.pending_cleanup = Some(pending);
        }
        if let Some((stamp, result)) = emit_event {
            self.emit(AudioEvent::CleanupResult { stamp, result });
        }
    }

    fn retry_cleanup(&mut self, stamp: AudioStamp) {
        if !self.locks.any() && self.pending_cleanup.is_none() && !self.capture_needs_cleanup {
            self.emit_cleanup(stamp, CleanupCause::Retry, true);
            return;
        }
        if (self.locks.microphone || self.capture_needs_cleanup) && self.capture.cancel().is_ok() {
            self.locks.microphone = false;
            self.capture_needs_cleanup = false;
            self.capture_active = false;
        }
        if self.locks.playback && self.speaking.is_none() {
            let cleaned = self
                .speaker
                .try_lock()
                .map(|mut speaker| speaker.retry_cleanup())
                .unwrap_or(false);
            if cleaned {
                self.locks.playback = false;
            }
        }
        if self.locks.transcription && self.asr_job.is_none() {
            self.locks.transcription = false;
        }
        if let Some(pending) = &self.pending_cleanup {
            if !pending.reported_unconfirmed && !self.locks.any() {
                return;
            }
        }
        let confirmed = !self.locks.any() && self.pending_cleanup.is_none();
        self.emit_cleanup(stamp, CleanupCause::Retry, confirmed);
    }

    // -----------------------------------------------------------------------
    // Capture processing
    // -----------------------------------------------------------------------

    fn handle_chunk(&mut self, chunk: AudioClip) {
        if !self.capture_active || self.capture_needs_cleanup {
            return;
        }
        if chunk.sample_rate_hz != self.config.sample_rate_hz
            || chunk.channels != self.config.channels
            || chunk.samples.len() > self.config.max_chunk_samples()
            || chunk.samples.len() > self.config.max_samples()
        {
            self.handle_capture_failure(CaptureFailure::new(
                MicUnavailableReason::UnsupportedFormat,
            ));
            return;
        }
        if let Err(AudioValidationError::Empty) = chunk.validate() {
            // An empty device chunk is ignored; malformed content is rejected.
            return;
        }
        if chunk.validate().is_err() {
            self.handle_capture_failure(CaptureFailure::new(
                MicUnavailableReason::UnsupportedFormat,
            ));
            return;
        }
        let stamp = self
            .listen_stamp
            .unwrap_or_else(|| self.current.as_ref().map_or(self.last_stamp, |u| u.stamp));
        let voiced = rms(&chunk.samples) >= self.config.speech_rms_threshold;
        if voiced {
            self.last_voice_ms = self.now();
        }
        let continuous = self.listen_mode == Some(ListenMode::Continuous);
        let chunk_len = chunk.samples.len();

        if self.current.is_none() {
            if voiced {
                if self.speaking.is_some() {
                    let upcoming = self.utterance_counter.saturating_add(1);
                    self.emit_barge_in_once(stamp, upcoming);
                }
                self.utterance_counter = self.utterance_counter.saturating_add(1);
                let id = self.utterance_counter;
                let mut samples = std::mem::take(&mut self.pre_roll);
                let overflow = samples.len().saturating_add(chunk_len) > self.config.max_samples();
                if overflow {
                    self.handle_overflow(stamp, id);
                    return;
                }
                samples.extend_from_slice(&chunk.samples);
                let next_partial_at = self.config.partial_stride_samples();
                self.current = Some(Utterance {
                    id,
                    stamp,
                    samples,
                    voiced_samples: chunk_len,
                    trailing_silence_samples: 0,
                    next_partial_at,
                });
                self.emit(AudioEvent::VoiceActivity {
                    stamp,
                    utterance: id,
                    activity: VoiceActivity::SpeechStart,
                });
                self.maybe_start_partial();
            } else {
                // Keep bounded leading pre-roll for the next voiced chunk.
                if self.pre_roll.len().saturating_add(chunk_len) > self.config.pre_roll_samples() {
                    let keep = self.config.pre_roll_samples().saturating_sub(chunk_len);
                    let drop = self.pre_roll.len().saturating_sub(keep);
                    self.pre_roll.drain(..drop);
                }
                if chunk_len <= self.config.pre_roll_samples() {
                    self.pre_roll.extend_from_slice(&chunk.samples);
                }
            }
            return;
        }

        // Append to the active utterance, keeping the hard byte/sample bound.
        let max_samples = self.config.max_samples();
        let mut overflow_id = None;
        let mut endpoint = false;
        let mut utt_stamp = stamp;
        if let Some(utt) = &mut self.current {
            utt_stamp = utt.stamp;
            if voiced {
                if utt.samples.len().saturating_add(chunk_len) > max_samples {
                    overflow_id = Some(utt.id);
                } else {
                    utt.samples.extend_from_slice(&chunk.samples);
                    utt.voiced_samples = utt.voiced_samples.saturating_add(chunk_len);
                    utt.trailing_silence_samples = 0;
                }
            } else {
                // Keep a bounded trailing-silence tail; never exceed the cap.
                let budget = max_samples.saturating_sub(utt.samples.len());
                let take = chunk_len.min(budget);
                utt.samples.extend_from_slice(&chunk.samples[..take]);
                utt.trailing_silence_samples =
                    utt.trailing_silence_samples.saturating_add(chunk_len);
                if continuous
                    && utt.trailing_silence_samples >= self.config.trailing_silence_samples()
                {
                    endpoint = true;
                }
            }
        }
        if let Some(id) = overflow_id {
            self.handle_overflow(utt_stamp, id);
            return;
        }
        if endpoint {
            if let Some(utt) = self.current.take() {
                if utt.voiced_samples < self.config.min_speech_samples() {
                    self.emit(AudioEvent::VoiceActivity {
                        stamp: utt.stamp,
                        utterance: utt.id,
                        activity: VoiceActivity::SpeechEnd,
                    });
                    self.emit(AudioEvent::UtteranceDiscarded {
                        stamp: utt.stamp,
                        utterance: utt.id,
                        reason: DiscardReason::TooShort,
                    });
                } else {
                    self.finalize_utterance(utt);
                }
            }
            return;
        }
        self.maybe_start_partial();
    }

    fn handle_overflow(&mut self, stamp: AudioStamp, utterance: u64) {
        self.listen_mode = None;
        self.listen_stamp = None;
        self.paused_listen = None;
        self.current = None;
        self.pre_roll.clear();
        self.pending_final = None;
        let mut hard_failure = false;
        if self.capture_active || self.capture_needs_cleanup {
            match self.capture.cancel() {
                Ok(()) => {
                    self.capture_active = false;
                    self.capture_needs_cleanup = false;
                }
                Err(_) => {
                    self.capture_active = false;
                    self.capture_needs_cleanup = true;
                    hard_failure = true;
                    self.locks.microphone = true;
                    self.live = false;
                }
            }
        }
        self.emit(AudioEvent::VoiceActivity {
            stamp,
            utterance,
            activity: VoiceActivity::SpeechEnd,
        });
        self.emit(AudioEvent::UtteranceDiscarded {
            stamp,
            utterance,
            reason: DiscardReason::BufferOverflow,
        });
        if hard_failure {
            self.emit(AudioEvent::CleanupResult {
                stamp,
                result: CleanupResult {
                    confirmed: false,
                    microphone: false,
                    playback: !self.locks.playback,
                    transcription: !self.locks.transcription,
                    cause: CleanupCause::Error,
                },
            });
        } else {
            self.emit_cleanup(stamp, CleanupCause::Error, true);
        }
    }

    fn finalize_utterance(&mut self, utt: Utterance) {
        self.emit(AudioEvent::VoiceActivity {
            stamp: utt.stamp,
            utterance: utt.id,
            activity: VoiceActivity::SpeechEnd,
        });
        if utt.voiced_samples < self.config.min_speech_samples() {
            self.emit(AudioEvent::UtteranceDiscarded {
                stamp: utt.stamp,
                utterance: utt.id,
                reason: if utt.voiced_samples == 0 {
                    DiscardReason::Silence
                } else {
                    DiscardReason::TooShort
                },
            });
            return;
        }
        let clip = AudioClip {
            sample_rate_hz: self.config.sample_rate_hz,
            channels: self.config.channels,
            samples: utt.samples,
        };
        if clip.validate().is_err() {
            self.emit(AudioEvent::UtteranceDiscarded {
                stamp: utt.stamp,
                utterance: utt.id,
                reason: DiscardReason::Unclear,
            });
            return;
        }
        let pending = PendingFinal {
            utterance: utt.id,
            stamp: utt.stamp,
            clip,
        };
        if self.asr_job.is_some() {
            if self.pending_final.is_some() {
                self.emit(AudioEvent::UtteranceDiscarded {
                    stamp: pending.stamp,
                    utterance: pending.utterance,
                    reason: DiscardReason::AsrBusy,
                });
            } else {
                self.pending_final = Some(pending);
                if let Some(job) = &mut self.asr_job {
                    if job.kind == AsrJobKind::Partial {
                        job.cancel.request_stop();
                        job.cancel_requested = true;
                    }
                }
            }
        } else {
            self.start_final_job(pending);
        }
    }

    fn maybe_start_partial(&mut self) {
        if self.config.partial_chunk_stride_ms == 0
            || self.asr_streaming
            || self.asr_route.is_remote()
            || self.asr_job.is_some()
            || self.pending_final.is_some()
            || self.locks.any()
        {
            return;
        }
        let Some(utt) = &self.current else {
            return;
        };
        if utt.voiced_samples < utt.next_partial_at {
            return;
        }
        let window = self.config.partial_window_samples().min(utt.samples.len());
        let start = utt.samples.len() - window;
        let clip = AudioClip {
            sample_rate_hz: self.config.sample_rate_hz,
            channels: self.config.channels,
            samples: utt.samples[start..].to_vec(),
        };
        let id = utt.id;
        let stamp = utt.stamp;
        let next_at = utt
            .voiced_samples
            .saturating_add(self.config.partial_stride_samples());
        match self.start_asr_job(AsrJobKind::Partial, id, stamp, clip) {
            Ok(()) => {
                if let Some(utt) = &mut self.current {
                    utt.next_partial_at = next_at;
                }
            }
            Err(_) => {
                // Partial preparation is best-effort; final path still reports
                // the typed destination/readiness problem.
                if let Some(utt) = &mut self.current {
                    utt.next_partial_at = next_at;
                }
            }
        }
    }

    fn readiness_for_job(&mut self, partial: bool) -> Option<AudioRoute> {
        if self.asr_job.is_none() {
            self.refresh_asr_route();
            let route = self.asr_route.clone();
            if !self.route_is_consented(&route) {
                return None;
            }
            let readiness = {
                let mut guard = match self.transcriber.try_lock() {
                    Ok(guard) => guard,
                    Err(_) if partial => return None,
                    Err(_) => return Some(route),
                };
                guard.readiness()
            };
            match readiness {
                AsrReadiness::Ready { streaming } => {
                    self.asr_streaming = streaming;
                    self.asr_ready = true;
                    Some(route)
                }
                AsrReadiness::Unavailable(_) => {
                    self.asr_ready = false;
                    None
                }
            }
        } else {
            let route = self.asr_route.clone();
            if self.route_is_consented(&route) {
                Some(route)
            } else {
                None
            }
        }
    }

    fn readiness_reason(&mut self) -> &'static str {
        let readiness = self
            .transcriber
            .try_lock()
            .map(|mut guard| guard.readiness());
        match readiness {
            Ok(AsrReadiness::Unavailable(reason)) => reason,
            _ => "transcriber_unavailable",
        }
    }

    fn start_final_job(&mut self, pending: PendingFinal) {
        let consent_ok = self.readiness_for_job(false).is_some();
        if !consent_ok {
            let route = self.asr_route.clone();
            let reason = if !self.route_is_consented(&route) {
                DiscardReason::RemoteAudioDenied
            } else {
                DiscardReason::AsrUnavailable(self.readiness_reason())
            };
            self.emit(AudioEvent::UtteranceDiscarded {
                stamp: pending.stamp,
                utterance: pending.utterance,
                reason,
            });
            return;
        }
        if self
            .start_asr_job(
                AsrJobKind::Final,
                pending.utterance,
                pending.stamp,
                pending.clip,
            )
            .is_err()
        {
            self.emit(AudioEvent::UtteranceDiscarded {
                stamp: pending.stamp,
                utterance: pending.utterance,
                reason: DiscardReason::AsrUnavailable("transcriber_busy"),
            });
        }
    }

    fn start_asr_job(
        &mut self,
        kind: AsrJobKind,
        utterance: u64,
        stamp: AudioStamp,
        clip: AudioClip,
    ) -> Result<(), ()> {
        if self.asr_job.is_some() {
            return Err(());
        }
        if kind == AsrJobKind::Partial
            && (self.config.partial_chunk_stride_ms == 0
                || self.asr_streaming
                || self.asr_route.is_remote())
        {
            return Err(());
        }
        if !self.route_is_consented(&self.asr_route) {
            return Err(());
        }
        self.asr_job_seq = self.asr_job_seq.saturating_add(1);
        let job_id = self.asr_job_seq;
        let cancel = self.parent.child();
        let thread_cancel = cancel.clone();
        let transcriber = Arc::clone(&self.transcriber);
        let partial_tx = self.asr_partial_tx.clone();
        let done_tx = self.asr_done_tx.clone();
        let thread = thread::Builder::new()
            .name("orbit-asr".to_owned())
            .spawn(move || {
                let mut final_text: Option<String> = None;
                let result = {
                    let mut guard = transcriber
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    let mut callback = |text: &str, is_final: bool| -> Result<(), &'static str> {
                        if thread_cancel.cancelled() {
                            return Err("cancelled");
                        }
                        let bounded = bound_adapter_text(text, 4_096);
                        if bounded.is_empty() {
                            return Ok(());
                        }
                        if kind == AsrJobKind::Partial || !is_final {
                            let _ = partial_tx.try_send(AsrPartial {
                                job_id,
                                text: bounded,
                            });
                        } else if final_text.is_none() {
                            final_text = Some(bounded);
                        }
                        Ok(())
                    };
                    guard.transcribe(&clip, &thread_cancel, &mut callback)
                };
                let outcome = result.map(|()| final_text);
                // `clip` is dropped here; its samples are never persisted.
                drop(clip);
                let _ = done_tx.send(AsrDone {
                    job_id,
                    result: outcome,
                });
            })
            .map_err(|_| ())?;
        self.asr_job = Some(ActiveAsr {
            job_id,
            kind,
            utterance,
            stamp,
            cancel,
            cancel_requested: false,
            thread: Some(thread),
        });
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Playback
    // -----------------------------------------------------------------------

    fn route_for_controls(&self, controls: &PlaybackControls) -> AudioRoute {
        match &self.speaker_backend {
            SpeakerBackend::LocalSapi => AudioRoute::LocalSapi {
                voice: controls.voice.clone(),
                language: controls.language.clone(),
            },
            SpeakerBackend::RemoteTts { endpoint, model } => AudioRoute::RemoteTts {
                endpoint: endpoint.clone(),
                model: model.clone(),
                voice: controls.voice.clone(),
                language: controls.language.clone(),
            },
        }
    }

    fn request_speak(&mut self, stamp: AudioStamp, text: String, controls: PlaybackControls) {
        self.playback_generation = self.playback_generation.saturating_add(1);
        let generation = self.playback_generation;
        if self.locks.any() {
            self.emit(AudioEvent::PlaybackState {
                stamp,
                playback: generation,
                state: PlaybackState::Denied,
                reason: Some("cleanup_pending"),
            });
            return;
        }
        let Some(text) = clean_speak_text(&text, self.config.max_speak_chars) else {
            self.emit(AudioEvent::PlaybackState {
                stamp,
                playback: generation,
                state: PlaybackState::Failed,
                reason: Some("invalid_or_oversized_text"),
            });
            return;
        };
        let route = self.route_for_controls(&controls);
        let queued = QueuedSpeak {
            generation,
            stamp,
            text,
            controls,
            route,
        };
        if let Some(speaking) = &self.speaking {
            // New speech supersedes the old generation; keep only one bound queue slot.
            let _ = speaking;
            if let Some(replaced) = self.queued_speak.replace(queued) {
                self.emit(AudioEvent::PlaybackState {
                    stamp: replaced.stamp,
                    playback: replaced.generation,
                    state: PlaybackState::Cancelled,
                    reason: Some("superseded"),
                });
            }
            self.cancel_playback(PlaybackCancel::Superseded);
            return;
        }
        self.start_speaking(queued);
    }

    fn start_speaking(&mut self, queued: QueuedSpeak) {
        if !self.route_is_consented(&queued.route) {
            self.emit(AudioEvent::PlaybackState {
                stamp: queued.stamp,
                playback: queued.generation,
                state: PlaybackState::Denied,
                reason: Some("remote_audio_not_consented"),
            });
            return;
        }
        let cancel = self.parent.child();
        let thread_cancel = cancel.clone();
        let speaker = Arc::clone(&self.speaker);
        let done_tx = self.playback_done_tx.clone();
        let generation = queued.generation;
        let text = queued.text.clone();
        let controls = queued.controls.clone();
        let spawned = thread::Builder::new()
            .name("orbit-tts".to_owned())
            .spawn(move || {
                let report = {
                    let mut guard = speaker.lock().unwrap_or_else(|poison| poison.into_inner());
                    let mut report = guard.speak(&text, &controls, &thread_cancel);
                    if report.outcome == PlaybackOutcome::Completed && thread_cancel.cancelled() {
                        // Cancellation wins if it was requested before completion was reported.
                        report.outcome = PlaybackOutcome::Cancelled;
                    }
                    report
                };
                drop(text);
                let _ = done_tx.send(PlaybackDone { generation, report });
            });
        match spawned {
            Ok(handle) => {
                let stamp = queued.stamp;
                self.speaking = Some(Speaking {
                    generation,
                    stamp,
                    route: queued.route,
                    cancel,
                    cancel_requested: false,
                    cancel_reason: None,
                    cancel_since_ms: None,
                    barge_in_emitted: false,
                    unconfirmed_emitted: false,
                    thread: Some(handle),
                });
                self.emit(AudioEvent::PlaybackState {
                    stamp,
                    playback: generation,
                    state: PlaybackState::Speaking,
                    reason: None,
                });
            }
            Err(_) => {
                self.emit(AudioEvent::PlaybackState {
                    stamp: queued.stamp,
                    playback: generation,
                    state: PlaybackState::Failed,
                    reason: Some("playback_worker_unavailable"),
                });
            }
        }
    }

    fn emit_barge_in_once(&mut self, stamp: AudioStamp, upcoming_utterance: u64) {
        let mut barge: Option<(u64, AudioStamp)> = None;
        let now = self.now();
        if let Some(speaking) = &mut self.speaking {
            if !speaking.barge_in_emitted && !speaking.cancel_requested {
                speaking.barge_in_emitted = true;
                speaking.cancel_requested = true;
                speaking.cancel_reason = Some(PlaybackCancel::BargeIn);
                speaking.cancel_since_ms = Some(now);
                speaking.cancel.request_stop();
                barge = Some((speaking.generation, speaking.stamp));
            }
        }
        if let Some((playback, playback_stamp)) = barge {
            let _ = playback_stamp;
            self.emit(AudioEvent::BargeIn {
                stamp,
                playback,
                utterance: upcoming_utterance,
            });
        }
    }

    // -----------------------------------------------------------------------
    // Async worker results
    // -----------------------------------------------------------------------

    /// True means a shutdown or disconnect was observed.
    fn drain_async(&mut self) -> bool {
        loop {
            match self.asr_partial_rx.try_recv() {
                Ok(partial) => {
                    if self.drain_commands() {
                        return true;
                    }
                    self.handle_asr_partial(partial)
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        loop {
            match self.asr_done_rx.try_recv() {
                Ok(done) => {
                    if self.drain_commands() {
                        return true;
                    }
                    self.handle_asr_done(done)
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        loop {
            match self.playback_done_rx.try_recv() {
                Ok(done) => {
                    if self.drain_commands() {
                        return true;
                    }
                    self.handle_playback_done(done)
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        self.settle_cleanup();
        false
    }

    fn handle_asr_partial(&mut self, partial: AsrPartial) {
        let Some(job) = &self.asr_job else {
            return;
        };
        if job.job_id != partial.job_id || job.cancel_requested || job.cancel.cancelled() {
            return;
        }
        match job.kind {
            AsrJobKind::Partial => {
                let Some(current) = &self.current else {
                    return;
                };
                if current.id != job.utterance || current.stamp != job.stamp {
                    return;
                }
            }
            AsrJobKind::Final => {
                if self
                    .pending_final
                    .as_ref()
                    .is_some_and(|p| p.utterance == job.utterance)
                    || self.locks.any()
                {
                    return;
                }
            }
        }
        let stamp = job.stamp;
        let utterance = job.utterance;
        let Some(text) = clean_partial_text(&partial.text, self.config.max_partial_chars) else {
            return;
        };
        self.emit(AudioEvent::PartialTranscript {
            stamp,
            utterance,
            text,
        });
    }

    fn handle_asr_done(&mut self, done: AsrDone) {
        let Some(job) = self.asr_job.as_ref() else {
            return;
        };
        if job.job_id != done.job_id {
            return;
        }
        let job = self.asr_job.take().expect("checked active job");
        if let Some(handle) = job.thread {
            let _ = handle.join();
        }
        let cancelled = job.cancel_requested || job.cancel.cancelled();
        if cancelled {
            // Late result after Stop/mute/revoke/supersede is dropped completely.
            if !self.locks.any() {
                self.try_resume_pending_final();
            }
            return;
        }
        match job.kind {
            AsrJobKind::Partial => {
                self.try_resume_pending_final();
            }
            AsrJobKind::Final => match done.result {
                Err(error) => {
                    self.emit(AudioEvent::UtteranceDiscarded {
                        stamp: job.stamp,
                        utterance: job.utterance,
                        reason: DiscardReason::AsrUnavailable(error.code),
                    });
                }
                Ok(None) => {
                    self.emit(AudioEvent::UtteranceDiscarded {
                        stamp: job.stamp,
                        utterance: job.utterance,
                        reason: DiscardReason::Unclear,
                    });
                }
                Ok(Some(raw)) => match clean_final_text(&raw, self.config.max_transcript_chars) {
                    Some(text) => {
                        self.emit(AudioEvent::FinalTranscript {
                            stamp: job.stamp,
                            utterance: job.utterance,
                            text,
                        });
                    }
                    None => {
                        self.emit(AudioEvent::UtteranceDiscarded {
                            stamp: job.stamp,
                            utterance: job.utterance,
                            reason: DiscardReason::Unclear,
                        });
                    }
                },
            },
        }
        self.try_resume_pending_final();
    }

    fn try_resume_pending_final(&mut self) {
        if self.asr_job.is_some() || self.locks.any() || self.pending_cleanup.is_some() {
            return;
        }
        if let Some(pending) = self.pending_final.take() {
            self.start_final_job(pending);
        }
    }

    fn handle_playback_done(&mut self, done: PlaybackDone) {
        let Some(speaking) = self.speaking.as_ref() else {
            return;
        };
        if speaking.generation != done.generation {
            return;
        }
        let speaking = self.speaking.take().expect("checked speaking");
        if let Some(handle) = speaking.thread {
            let _ = handle.join();
        }
        let report = done.report;
        let cancelled = speaking.cancel_requested || speaking.cancel.cancelled();
        if !report.cleanup_confirmed {
            self.locks.playback = true;
            self.live = false;
            if let Some(pending) = &mut self.pending_cleanup {
                pending.hard_failure = true;
            }
            self.emit(AudioEvent::PlaybackState {
                stamp: speaking.stamp,
                playback: speaking.generation,
                state: PlaybackState::CleanupUnconfirmed,
                reason: report.reason.or(Some("playback_cleanup_unconfirmed")),
            });
            if self.pending_cleanup.is_none() {
                self.emit_cleanup(speaking.stamp, CleanupCause::Error, false);
            }
            self.settle_cleanup();
            return;
        }
        if speaking.unconfirmed_emitted {
            // A previously timed-out cancel finally settled with confirmed purge.
            if !self.locks.microphone && !self.locks.transcription {
                self.locks.playback = false;
            }
            self.emit(AudioEvent::PlaybackState {
                stamp: speaking.stamp,
                playback: speaking.generation,
                state: if cancelled {
                    PlaybackState::Cancelled
                } else {
                    match report.outcome {
                        PlaybackOutcome::Completed => PlaybackState::Completed,
                        PlaybackOutcome::Cancelled => PlaybackState::Cancelled,
                        PlaybackOutcome::Failed => PlaybackState::Failed,
                    }
                },
                reason: report.reason,
            });
            if self.pending_cleanup.is_none() && !self.locks.any() {
                self.emit_cleanup(speaking.stamp, CleanupCause::Retry, true);
            }
        } else {
            let state = if cancelled {
                PlaybackState::Cancelled
            } else {
                match report.outcome {
                    PlaybackOutcome::Completed => PlaybackState::Completed,
                    PlaybackOutcome::Cancelled => PlaybackState::Cancelled,
                    PlaybackOutcome::Failed => PlaybackState::Failed,
                }
            };
            let reason = if cancelled && report.outcome == PlaybackOutcome::Completed {
                Some("cancelled")
            } else {
                report.reason
            };
            self.emit(AudioEvent::PlaybackState {
                stamp: speaking.stamp,
                playback: speaking.generation,
                state,
                reason,
            });
        }
        self.settle_cleanup();
        if !self.locks.any() && self.pending_cleanup.is_none() {
            if let Some(queued) = self.queued_speak.take() {
                self.start_speaking(queued);
            }
        } else {
            self.cancel_queued_speak();
        }
    }

    fn shutdown(&mut self) {
        self.live = false;
        self.listen_mode = None;
        self.listen_stamp = None;
        self.paused_listen = None;
        self.clear_utterance();
        self.queued_speak = None;
        self.cancel_asr();
        self.cancel_playback(PlaybackCancel::Stop);
        let mut capture_ok = true;
        if self.capture_active || self.capture_needs_cleanup {
            capture_ok = self.capture.cancel().is_ok();
            self.capture_active = false;
            if !capture_ok {
                self.capture_needs_cleanup = true;
                self.locks.microphone = true;
            }
        }
        let confirmed =
            capture_ok && self.asr_job.is_none() && self.speaking.is_none() && !self.locks.any();
        self.publish(true);
        self.emit(AudioEvent::CleanupResult {
            stamp: self.last_stamp,
            result: CleanupResult {
                confirmed,
                microphone: capture_ok && !self.locks.microphone,
                playback: self.speaking.is_none() && !self.locks.playback,
                transcription: self.asr_job.is_none() && !self.locks.transcription,
                cause: CleanupCause::SessionClosed,
            },
        });
    }
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let energy: f64 = samples
        .iter()
        .map(|sample| {
            let value = f64::from(*sample);
            value * value
        })
        .sum();
    let mean = energy / samples.len() as f64;
    if !mean.is_finite() || mean <= 0.0 {
        0.0
    } else {
        (mean.sqrt() as f32).min(1.0)
    }
}

fn bound_adapter_text(text: &str, max_chars: usize) -> String {
    text.chars()
        .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\r' | '\t'))
        .take(max_chars)
        .collect()
}

fn clean_partial_text(text: &str, max_chars: usize) -> Option<String> {
    let mut cleaned = String::new();
    let mut last_space = true;
    for ch in text.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !last_space {
                cleaned.push(' ');
                last_space = true;
            }
        } else {
            cleaned.push(ch);
            last_space = false;
            if cleaned.chars().count() >= max_chars.saturating_add(1) {
                break;
            }
        }
    }
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.chars().take(max_chars).collect())
    }
}

fn clean_final_text(text: &str, max_chars: usize) -> Option<String> {
    let cleaned = clean_partial_text(text, max_chars.saturating_add(1))?;
    if cleaned.is_empty() || cleaned.chars().count() > max_chars {
        return None;
    }
    if !cleaned.chars().any(|ch| ch.is_alphanumeric()) {
        return None;
    }
    // Reject embedded replacement/control artifacts after cleanup.
    if cleaned.contains('\u{fffd}') {
        return None;
    }
    Some(cleaned)
}

#[cfg(test)]
mod tests;

fn clean_speak_text(text: &str, max_chars: usize) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().count() > max_chars {
        return None;
    }
    if trimmed.contains('\0')
        || trimmed
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return None;
    }
    Some(trimmed.to_owned())
}
