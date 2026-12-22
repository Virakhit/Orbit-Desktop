//! Speech capture state and in-memory audio contracts.
//!
//! This module contains a synchronous speech-session controller, audio clip
//! validation, and in-memory test doubles. Nothing here opens a microphone,
//! invokes a real transcriber, persists audio, or sends audio over the
//! network. No microphone or transcription backend ships with this crate.

use std::fmt;

/// In-memory mono or interleaved PCM samples from one capture.
///
/// This may contain sensitive audio. It intentionally has no `Debug`
/// implementation, and this crate provides no persistence for it.
#[derive(Clone, PartialEq)]
pub struct AudioClip {
    /// Sample rate in hertz.
    pub sample_rate_hz: u32,
    /// Number of interleaved channels.
    pub channels: u16,
    /// Normalized PCM samples.
    pub samples: Vec<f32>,
}

impl AudioClip {
    /// Checks the clip against the invariants of the normalized PCM format.
    ///
    /// A valid clip has:
    /// - a nonzero sample rate;
    /// - a nonzero channel count;
    /// - at least one sample, with a sample count that is a whole number of
    ///   interleaved frames; and
    /// - only finite samples in the inclusive normalized range
    ///   `[-1.0, 1.0]`.
    ///
    /// This checks format only. It does not judge audio quality, detect
    /// silence, or decide whether speech is intelligible.
    pub fn validate(&self) -> Result<(), AudioValidationError> {
        if self.sample_rate_hz == 0 {
            return Err(AudioValidationError::ZeroSampleRate);
        }
        if self.channels == 0 {
            return Err(AudioValidationError::ZeroChannels);
        }
        if self.samples.is_empty() {
            return Err(AudioValidationError::Empty);
        }

        let channels = self.channels as usize;
        if self.samples.len() % channels != 0 {
            return Err(AudioValidationError::IncompleteFrame {
                sample_count: self.samples.len(),
                channels: self.channels,
            });
        }

        for (index, sample) in self.samples.iter().copied().enumerate() {
            if !sample.is_finite() {
                return Err(AudioValidationError::NonFiniteSample { index });
            }
            if !(-1.0..=1.0).contains(&sample) {
                return Err(AudioValidationError::SampleOutOfRange { index });
            }
        }

        Ok(())
    }
}

/// A reason an [`AudioClip`] does not satisfy the normalized PCM contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioValidationError {
    /// `sample_rate_hz` was zero.
    ZeroSampleRate,
    /// `channels` was zero.
    ZeroChannels,
    /// `samples` contained no frames.
    Empty,
    /// `samples` did not contain a whole number of interleaved frames.
    IncompleteFrame {
        /// Total number of samples in the clip.
        sample_count: usize,
        /// Declared number of interleaved channels.
        channels: u16,
    },
    /// A sample was NaN or infinite.
    NonFiniteSample {
        /// Index of the first non-finite sample in `samples`.
        index: usize,
    },
    /// A finite sample was outside the inclusive range `[-1.0, 1.0]`.
    SampleOutOfRange {
        /// Index of the first out-of-range sample in `samples`.
        index: usize,
    },
}

impl fmt::Display for AudioValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroSampleRate => {
                f.write_str("sample rate must be greater than zero")
            }
            Self::ZeroChannels => {
                f.write_str("channel count must be greater than zero")
            }
            Self::Empty => f.write_str("audio clip contains no samples"),
            Self::IncompleteFrame {
                sample_count,
                channels,
            } => write!(
                f,
                "sample buffer length {} is not a whole number of {}-channel frames",
                sample_count, channels
            ),
            Self::NonFiniteSample { index } => {
                write!(f, "sample at index {} is not finite", index)
            }
            Self::SampleOutOfRange { index } => write!(
                f,
                "sample at index {} is outside the normalized range [-1.0, 1.0]",
                index
            ),
        }
    }
}

impl std::error::Error for AudioValidationError {}

/// Text returned by a speech transcriber.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcription {
    /// Transcribed text to pass into the normal command flow.
    pub text: String,
}

/// Speech-side presentation state.
///
/// [`SpeechController`] performs the transitions between these states.
/// Acting on a job is still represented separately by `JobStatus::Running`;
/// microphone permission prompting is not handled here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpeechState {
    /// Not capturing or transcribing speech.
    Idle,
    /// The controller has an active capture, or cleanup failed after a
    /// capture attempt and another capture may still be active.
    Listening,
    /// A captured clip is being validated or transcribed.
    Transcribing,
}

/// Port for capturing a user-initiated speech clip.
///
/// `start` and `stop` support both push-to-talk and explicitly toggled
/// listening. An adapter must only start after the user explicitly initiates
/// listening, and must not persist audio by default. No adapter ships here.
pub trait MicrophoneCapture {
    /// Adapter-specific failure type.
    type Error;

    /// Starts or prepares a capture for the current listening action.
    fn start(&mut self) -> Result<(), Self::Error>;

    /// Ends capture and returns the clip in memory for transcription.
    fn stop(&mut self) -> Result<AudioClip, Self::Error>;

    /// Abandons the current capture without producing a clip.
    fn cancel(&mut self) -> Result<(), Self::Error>;
}

/// Port for turning a captured clip into command text.
///
/// Local and external transcribers can implement this contract. Sending audio
/// to an external service requires its own user permission and destination
/// disclosure; this trait does not implement or enforce that consent.
pub trait SpeechTranscriber {
    /// Adapter-specific failure type.
    type Error;

    /// Transcribes one in-memory clip.
    fn transcribe(&mut self, clip: &AudioClip) -> Result<Transcription, Self::Error>;
}

/// A speech-controller operation that was rejected by the current state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpeechAction {
    /// Start a new listening capture.
    StartListening,
    /// Finish listening and transcribe the captured clip.
    StopListening,
    /// Abandon listening without producing a clip.
    CancelListening,
}

impl fmt::Display for SpeechAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::StartListening => "start listening",
            Self::StopListening => "stop listening",
            Self::CancelListening => "cancel listening",
        })
    }
}

/// Failure from a [`SpeechController`] operation.
///
/// A capture adapter error is kept as the adapter returned it. When a
/// `start` or `stop` call fails, the controller attempts a cleanup `cancel`.
/// If that cleanup also fails, the error contains both causes and the
/// controller remains in [`SpeechState::Listening`] until a later cancel is
/// confirmed. It never reports [`SpeechState::Idle`] while cleanup is
/// unconfirmed or transcribes an abandoned capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeechError<CaptureError, TranscriberError> {
    /// The requested action is not valid in the current speech state. No
    /// adapter method was called.
    InvalidTransition {
        /// Action that was rejected.
        action: SpeechAction,
        /// State in which the action was requested.
        state: SpeechState,
    },
    /// Capture was abandoned and must be released by retrying cancellation.
    CleanupPending,
    /// Microphone capture failed to start. The cleanup `cancel` succeeded,
    /// so the controller is idle.
    CaptureStart(CaptureError),
    /// Microphone capture failed to start and the cleanup `cancel` also
    /// failed. Further cleanup is required; the controller stays listening.
    CaptureStartCleanup {
        /// Error returned by the capture adapter's `start`.
        cause: CaptureError,
        /// Error returned by the cleanup call to `cancel`.
        cleanup: CaptureError,
    },
    /// Microphone capture failed to stop. The cleanup `cancel` succeeded, so
    /// the controller is idle.
    CaptureStop(CaptureError),
    /// Microphone capture failed to stop and the cleanup `cancel` also
    /// failed. Further cleanup is required; the controller stays listening.
    CaptureStopCleanup {
        /// Error returned by the capture adapter's `stop`.
        cause: CaptureError,
        /// Error returned by the cleanup call to `cancel`.
        cleanup: CaptureError,
    },
    /// Explicitly cancelling microphone capture failed. The controller stays
    /// listening so the caller can retry.
    CaptureCancel(CaptureError),
    /// Capture stopped, but its clip failed validation. Transcription was
    /// not attempted and the controller is idle.
    InvalidClip(AudioValidationError),
    /// The transcriber failed. The clip was already released and the
    /// controller is idle.
    Transcription(TranscriberError),
}

impl<CaptureError, TranscriberError> fmt::Display
    for SpeechError<CaptureError, TranscriberError>
where
    CaptureError: fmt::Display,
    TranscriberError: fmt::Display,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTransition { action, state } => write!(
                f,
                "cannot {} while speech state is {:?}",
                action, state
            ),
            Self::CleanupPending => {
                f.write_str("microphone cleanup is pending; retry cancelling the capture")
            }
            Self::CaptureStart(cause) => {
                write!(f, "could not start microphone capture: {}", cause)
            }
            Self::CaptureStartCleanup { cause, cleanup } => write!(
                f,
                "microphone capture start failed ({}); cleanup cancel failed ({})",
                cause, cleanup
            ),
            Self::CaptureStop(cause) => {
                write!(f, "could not stop microphone capture: {}", cause)
            }
            Self::CaptureStopCleanup { cause, cleanup } => write!(
                f,
                "microphone capture stop failed ({}); cleanup cancel failed ({})",
                cause, cleanup
            ),
            Self::CaptureCancel(cause) => {
                write!(f, "could not cancel microphone capture: {}", cause)
            }
            Self::InvalidClip(error) => {
                write!(f, "captured audio clip is invalid: {}", error)
            }
            Self::Transcription(cause) => {
                write!(f, "speech transcription failed: {}", cause)
            }
        }
    }
}

impl<CaptureError, TranscriberError> std::error::Error
    for SpeechError<CaptureError, TranscriberError>
where
    CaptureError: fmt::Debug + fmt::Display,
    TranscriberError: fmt::Debug + fmt::Display,
{
}

/// Coordinates one microphone capture and its transcription.
///
/// This is a synchronous state machine. The caller must invoke
/// [`start_listening`](Self::start_listening) only in response to an explicit
/// user listening action and after obtaining any required microphone
/// permission. This controller does not prompt for permission or inspect job
/// status.
///
/// The normal transitions are `Idle -> Listening -> Transcribing -> Idle`, or
/// `Idle -> Listening -> Idle` when listening is cancelled. Invalid actions
/// return [`SpeechError::InvalidTransition`] without touching either adapter.
///
/// A failed `start` or `stop` is followed by a cleanup `cancel`. When any
/// cancellation fails, the presentation state remains `Listening` because
/// capture may still be active. The capture is abandoned, and only
/// [`cancel_listening`](Self::cancel_listening) can retry its release.
/// Cancelling while already `Idle` is a no-op that succeeds.
///
/// `stop_listening` is synchronous and returns only after transcription
/// finishes. A blocking [`SpeechTranscriber::transcribe`] call cannot be
/// preempted, and `Transcribing` is not observable from the calling thread
/// while that call is running. Job-stop handling and asynchronous scheduling
/// belong to the runtime, not this controller.
pub struct SpeechController<C, T> {
    capture: C,
    transcriber: T,
    state: SpeechState,
    cleanup_pending: bool,
}

impl<C, T> SpeechController<C, T> {
    /// Creates an idle controller from capture and transcription ports.
    ///
    /// Construction does not start capture or call either adapter.
    pub fn new(capture: C, transcriber: T) -> Self {
        Self {
            capture,
            transcriber,
            state: SpeechState::Idle,
            cleanup_pending: false,
        }
    }

    /// Returns the current speech-side presentation state.
    pub fn state(&self) -> SpeechState {
        self.state
    }

    /// Returns the capture adapter for inspection.
    ///
    /// Callers must not use this reference to start, stop, or cancel capture
    /// behind the controller's back.
    pub fn capture(&self) -> &C {
        &self.capture
    }

    /// Returns the transcription adapter for inspection.
    pub fn transcriber(&self) -> &T {
        &self.transcriber
    }
}

impl<C, T> SpeechController<C, T>
where
    C: MicrophoneCapture,
    T: SpeechTranscriber,
{
    /// Starts listening when idle.
    ///
    /// The controller enters `Listening` before calling the adapter. If
    /// `capture.start` fails, it calls `capture.cancel` as cleanup. A
    /// successful cleanup returns to `Idle` and reports
    /// [`SpeechError::CaptureStart`]. A failed cleanup stays `Listening` and
    /// reports [`SpeechError::CaptureStartCleanup`], because a capture may
    /// still be active.
    pub fn start_listening(&mut self) -> Result<(), SpeechError<C::Error, T::Error>> {
        if self.state != SpeechState::Idle {
            return Err(SpeechError::InvalidTransition {
                action: SpeechAction::StartListening,
                state: self.state,
            });
        }

        self.state = SpeechState::Listening;
        match self.capture.start() {
            Ok(()) => Ok(()),
            Err(cause) => match self.cancel_capture() {
                Ok(()) => Err(SpeechError::CaptureStart(cause)),
                Err(cleanup) => Err(SpeechError::CaptureStartCleanup { cause, cleanup }),
            },
        }
    }

    /// Ends listening, validates the clip, transcribes it, and returns to idle.
    ///
    /// If `capture.stop` fails, the controller calls `capture.cancel` as
    /// cleanup. A successful cleanup returns to `Idle` and reports
    /// [`SpeechError::CaptureStop`]. A failed cleanup stays `Listening` and
    /// reports [`SpeechError::CaptureStopCleanup`]. Subsequent calls while
    /// cleanup is pending return [`SpeechError::CleanupPending`] without
    /// calling either adapter.
    ///
    /// Once capture returns a clip, validation happens before transcription.
    /// An invalid clip reports [`SpeechError::InvalidClip`] without calling
    /// the transcriber. A transcriber failure reports
    /// [`SpeechError::Transcription`]. All three post-capture outcomes end in
    /// `Idle`, and the clip is not retained by the controller.
    pub fn stop_listening(
        &mut self,
    ) -> Result<Transcription, SpeechError<C::Error, T::Error>> {
        if self.cleanup_pending {
            return Err(SpeechError::CleanupPending);
        }
        if self.state != SpeechState::Listening {
            return Err(SpeechError::InvalidTransition {
                action: SpeechAction::StopListening,
                state: self.state,
            });
        }

        let clip = match self.capture.stop() {
            Ok(clip) => clip,
            Err(cause) => {
                return match self.cancel_capture() {
                    Ok(()) => Err(SpeechError::CaptureStop(cause)),
                    Err(cleanup) => Err(SpeechError::CaptureStopCleanup { cause, cleanup }),
                };
            }
        };

        self.state = SpeechState::Transcribing;
        if let Err(error) = clip.validate() {
            self.state = SpeechState::Idle;
            return Err(SpeechError::InvalidClip(error));
        }

        match self.transcriber.transcribe(&clip) {
            Ok(transcription) => {
                self.state = SpeechState::Idle;
                Ok(transcription)
            }
            Err(cause) => {
                self.state = SpeechState::Idle;
                Err(SpeechError::Transcription(cause))
            }
        }
    }

    /// Abandons a capture without producing a clip or transcribing.
    ///
    /// This is a no-op when already `Idle`. If the adapter reports an error,
    /// the controller stays `Listening` and blocks transcription while the
    /// caller retries cancellation. This method cannot interrupt a synchronous
    /// `stop_listening` call in progress.
    pub fn cancel_listening(&mut self) -> Result<(), SpeechError<C::Error, T::Error>> {
        match self.state {
            SpeechState::Idle => Ok(()),
            SpeechState::Listening => {
                self.cancel_capture().map_err(SpeechError::CaptureCancel)
            }
            SpeechState::Transcribing => Err(SpeechError::InvalidTransition {
                action: SpeechAction::CancelListening,
                state: self.state,
            }),
        }
    }

    fn cancel_capture(&mut self) -> Result<(), C::Error> {
        self.cleanup_pending = true;
        self.capture.cancel()?;
        self.state = SpeechState::Idle;
        self.cleanup_pending = false;
        Ok(())
    }
}

/// Failure returned by the in-memory test doubles.
///
/// This is test vocabulary only. It is not an operating-system audio error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MockAudioError(pub &'static str);

impl fmt::Display for MockAudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for MockAudioError {}

/// Calls recorded by [`MockMicrophone`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MockCaptureCall {
    /// A call to [`MicrophoneCapture::start`].
    Start,
    /// A call to [`MicrophoneCapture::stop`].
    Stop,
    /// A call to [`MicrophoneCapture::cancel`].
    Cancel,
}

/// In-memory microphone test double.
///
/// This never accesses microphone hardware. It returns a cloned prerecorded
/// in-memory clip and tracks calls and its logical active state. Each
/// `fail_next_*` script applies to the next call of that kind only. The mock
/// allows `cancel` while inactive, matching the cleanup use in
/// [`SpeechController`].
pub struct MockMicrophone {
    clip: AudioClip,
    capturing: bool,
    next_start_error: Option<MockAudioError>,
    next_stop_error: Option<MockAudioError>,
    next_cancel_error: Option<MockAudioError>,
    calls: Vec<MockCaptureCall>,
}

impl MockMicrophone {
    /// Creates an inactive mock that returns `clip` from its next valid stop.
    pub fn new(clip: AudioClip) -> Self {
        Self {
            clip,
            capturing: false,
            next_start_error: None,
            next_stop_error: None,
            next_cancel_error: None,
            calls: Vec::new(),
        }
    }

    /// Makes the next call to `start` fail with `error`.
    pub fn fail_next_start(&mut self, error: MockAudioError) {
        self.next_start_error = Some(error);
    }

    /// Makes the next call to `stop` fail with `error`.
    pub fn fail_next_stop(&mut self, error: MockAudioError) {
        self.next_stop_error = Some(error);
    }

    /// Makes the next call to `cancel` fail with `error`.
    pub fn fail_next_cancel(&mut self, error: MockAudioError) {
        self.next_cancel_error = Some(error);
    }

    /// Reports whether the mock currently considers a capture active.
    pub fn is_capturing(&self) -> bool {
        self.capturing
    }

    /// Returns every capture call in invocation order.
    pub fn calls(&self) -> &[MockCaptureCall] {
        &self.calls
    }
}

impl MicrophoneCapture for MockMicrophone {
    type Error = MockAudioError;

    fn start(&mut self) -> Result<(), Self::Error> {
        self.calls.push(MockCaptureCall::Start);
        if let Some(error) = self.next_start_error.take() {
            return Err(error);
        }
        if self.capturing {
            return Err(MockAudioError("mock capture is already active"));
        }
        self.capturing = true;
        Ok(())
    }

    fn stop(&mut self) -> Result<AudioClip, Self::Error> {
        self.calls.push(MockCaptureCall::Stop);
        if let Some(error) = self.next_stop_error.take() {
            return Err(error);
        }
        if !self.capturing {
            return Err(MockAudioError("mock capture is not active"));
        }
        self.capturing = false;
        Ok(self.clip.clone())
    }

    fn cancel(&mut self) -> Result<(), Self::Error> {
        self.calls.push(MockCaptureCall::Cancel);
        if let Some(error) = self.next_cancel_error.take() {
            return Err(error);
        }
        self.capturing = false;
        Ok(())
    }
}

/// In-memory transcription test double.
///
/// This never invokes a real transcription backend. It records a clone of
/// each clip it receives for assertions and returns its configured text, or
/// a scripted error for the next call.
pub struct MockTranscriber {
    transcription: Transcription,
    next_error: Option<MockAudioError>,
    received: Vec<AudioClip>,
}

impl MockTranscriber {
    /// Creates a mock that returns `text` unless a failure is scripted.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            transcription: Transcription { text: text.into() },
            next_error: None,
            received: Vec::new(),
        }
    }

    /// Makes the next `transcribe` call fail with `error`.
    pub fn fail_next(&mut self, error: MockAudioError) {
        self.next_error = Some(error);
    }

    /// Returns how many times `transcribe` has been called.
    pub fn calls(&self) -> usize {
        self.received.len()
    }

    /// Returns clones of the clips passed to `transcribe`, in call order.
    pub fn received(&self) -> &[AudioClip] {
        &self.received
    }
}

impl SpeechTranscriber for MockTranscriber {
    type Error = MockAudioError;

    fn transcribe(&mut self, clip: &AudioClip) -> Result<Transcription, Self::Error> {
        self.received.push(clip.clone());
        if let Some(error) = self.next_error.take() {
            return Err(error);
        }
        Ok(self.transcription.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mono_clip(samples: &[f32]) -> AudioClip {
        AudioClip {
            sample_rate_hz: 16_000,
            channels: 1,
            samples: samples.to_vec(),
        }
    }

    fn controller_for(
        clip: AudioClip,
        text: &str,
    ) -> SpeechController<MockMicrophone, MockTranscriber> {
        SpeechController::new(MockMicrophone::new(clip), MockTranscriber::new(text))
    }

    /// Test-only capture adapter whose first `start` activates capture before
    /// reporting failure. Its `cancel` can keep failing while capture remains
    /// active, modeling an adapter that has not yet confirmed cleanup.
    struct PartialStartMicrophone {
        clip: AudioClip,
        capturing: bool,
        start_attempts: usize,
        cancel_failures_remaining: usize,
        calls: Vec<MockCaptureCall>,
    }

    impl PartialStartMicrophone {
        fn new(clip: AudioClip, cancel_failures_remaining: usize) -> Self {
            Self {
                clip,
                capturing: false,
                start_attempts: 0,
                cancel_failures_remaining,
                calls: Vec::new(),
            }
        }

        fn is_capturing(&self) -> bool {
            self.capturing
        }

        fn calls(&self) -> &[MockCaptureCall] {
            &self.calls
        }
    }

    impl MicrophoneCapture for PartialStartMicrophone {
        type Error = MockAudioError;

        fn start(&mut self) -> Result<(), Self::Error> {
            self.calls.push(MockCaptureCall::Start);
            self.start_attempts += 1;
            if self.start_attempts == 1 {
                self.capturing = true;
                return Err(MockAudioError("start failed after activating capture"));
            }
            if self.capturing {
                return Err(MockAudioError("capture is already active"));
            }
            self.capturing = true;
            Ok(())
        }

        fn stop(&mut self) -> Result<AudioClip, Self::Error> {
            self.calls.push(MockCaptureCall::Stop);
            if !self.capturing {
                return Err(MockAudioError("capture is not active"));
            }
            self.capturing = false;
            Ok(self.clip.clone())
        }

        fn cancel(&mut self) -> Result<(), Self::Error> {
            self.calls.push(MockCaptureCall::Cancel);
            if self.cancel_failures_remaining > 0 {
                self.cancel_failures_remaining -= 1;
                return Err(MockAudioError("cleanup cancel failed"));
            }
            self.capturing = false;
            Ok(())
        }
    }

    #[test]
    fn validation_accepts_normalized_audio() {
        let mono = AudioClip {
            sample_rate_hz: 16_000,
            channels: 1,
            samples: vec![-1.0, -0.0, 0.5, 1.0],
        };
        assert_eq!(mono.validate(), Ok(()));

        let stereo = AudioClip {
            sample_rate_hz: 48_000,
            channels: 2,
            samples: vec![-1.0, 1.0, 0.25, -0.25],
        };
        assert_eq!(stereo.validate(), Ok(()));

        let three_channels = AudioClip {
            sample_rate_hz: 8_000,
            channels: 3,
            samples: vec![0.0; 6],
        };
        assert_eq!(three_channels.validate(), Ok(()));
    }

    #[test]
    fn validation_rejects_invalid_clip_shape() {
        let zero_rate = AudioClip {
            sample_rate_hz: 0,
            channels: 1,
            samples: vec![0.0],
        };
        assert_eq!(
            zero_rate.validate(),
            Err(AudioValidationError::ZeroSampleRate)
        );

        let zero_channels = AudioClip {
            sample_rate_hz: 16_000,
            channels: 0,
            samples: vec![0.0],
        };
        assert_eq!(
            zero_channels.validate(),
            Err(AudioValidationError::ZeroChannels)
        );

        let empty = AudioClip {
            sample_rate_hz: 16_000,
            channels: 1,
            samples: Vec::new(),
        };
        assert_eq!(empty.validate(), Err(AudioValidationError::Empty));

        let partial_frame = AudioClip {
            sample_rate_hz: 16_000,
            channels: 2,
            samples: vec![0.0, 0.0, 0.0],
        };
        assert_eq!(
            partial_frame.validate(),
            Err(AudioValidationError::IncompleteFrame {
                sample_count: 3,
                channels: 2,
            })
        );
    }

    #[test]
    fn validation_rejects_non_finite_and_out_of_range_samples() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let clip = mono_clip(&[0.0, bad, 2.0]);
            assert_eq!(
                clip.validate(),
                Err(AudioValidationError::NonFiniteSample { index: 1 })
            );
        }

        for bad in [-1.01_f32, 1.01_f32, f32::MIN, f32::MAX] {
            let clip = mono_clip(&[bad]);
            assert_eq!(
                clip.validate(),
                Err(AudioValidationError::SampleOutOfRange { index: 0 })
            );
        }

        let later_outlier = mono_clip(&[0.0, -1.0, 0.25, 1.0001]);
        assert_eq!(
            later_outlier.validate(),
            Err(AudioValidationError::SampleOutOfRange { index: 3 })
        );

        let ordered = mono_clip(&[2.0, f32::NAN]);
        assert_eq!(
            ordered.validate(),
            Err(AudioValidationError::SampleOutOfRange { index: 0 })
        );
    }

    #[test]
    fn stop_transcribes_valid_clip_and_returns_to_idle() {
        let clip = AudioClip {
            sample_rate_hz: 48_000,
            channels: 2,
            samples: vec![0.1, -0.1, 0.2, -0.2],
        };
        let mut controller = controller_for(clip.clone(), "open display settings");

        assert_eq!(controller.state(), SpeechState::Idle);
        assert_eq!(controller.start_listening(), Ok(()));
        assert_eq!(controller.state(), SpeechState::Listening);
        assert!(controller.capture().is_capturing());

        let expected = Transcription {
            text: "open display settings".to_owned(),
        };
        assert_eq!(controller.stop_listening(), Ok(expected));
        assert_eq!(controller.state(), SpeechState::Idle);
        assert!(!controller.capture().is_capturing());
        assert_eq!(
            controller.capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Stop][..]
        );
        assert_eq!(controller.transcriber().calls(), 1);
        assert!(controller.transcriber().received()[0] == clip);
    }

    #[test]
    fn cancel_discards_capture_without_transcribing() {
        let mut controller =
            controller_for(mono_clip(&[0.5, -0.5]), "should not be produced");

        controller.start_listening().unwrap();
        assert_eq!(controller.cancel_listening(), Ok(()));
        assert_eq!(controller.state(), SpeechState::Idle);
        assert!(!controller.capture().is_capturing());
        assert_eq!(controller.transcriber().calls(), 0);
        assert_eq!(
            controller.capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel][..]
        );

        // Cancelling an idle controller is an idempotent no-op.
        assert_eq!(controller.cancel_listening(), Ok(()));
        assert_eq!(
            controller.capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel][..]
        );
    }

    #[test]
    fn invalid_transitions_do_not_call_adapters() {
        let mut controller = controller_for(mono_clip(&[0.0]), "unused");

        assert_eq!(
            controller.stop_listening(),
            Err(SpeechError::InvalidTransition {
                action: SpeechAction::StopListening,
                state: SpeechState::Idle,
            })
        );
        assert!(controller.capture().calls().is_empty());
        assert_eq!(controller.transcriber().calls(), 0);

        assert_eq!(controller.cancel_listening(), Ok(()));
        assert!(controller.capture().calls().is_empty());

        controller.start_listening().unwrap();
        assert_eq!(
            controller.start_listening(),
            Err(SpeechError::InvalidTransition {
                action: SpeechAction::StartListening,
                state: SpeechState::Listening,
            })
        );
        assert_eq!(
            controller.capture().calls(),
            &[MockCaptureCall::Start][..]
        );
        assert_eq!(controller.transcriber().calls(), 0);
    }

    #[test]
    fn invalid_clip_is_rejected_before_transcription() {
        let mut controller = controller_for(mono_clip(&[0.25, 1.5]), "must not appear");
        controller.start_listening().unwrap();

        assert_eq!(
            controller.stop_listening(),
            Err(SpeechError::InvalidClip(
                AudioValidationError::SampleOutOfRange { index: 1 }
            ))
        );
        assert_eq!(controller.state(), SpeechState::Idle);
        assert!(!controller.capture().is_capturing());
        assert_eq!(controller.transcriber().calls(), 0);
        assert_eq!(
            controller.capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Stop][..]
        );
    }

    #[test]
    fn failed_start_cleans_up_and_returns_to_idle() {
        let mut microphone = MockMicrophone::new(mono_clip(&[0.25]));
        microphone.fail_next_start(MockAudioError("start failed"));
        let mut controller =
            SpeechController::new(microphone, MockTranscriber::new("ready"));

        assert_eq!(
            controller.start_listening(),
            Err(SpeechError::CaptureStart(MockAudioError("start failed")))
        );
        assert_eq!(controller.state(), SpeechState::Idle);
        assert!(!controller.capture().is_capturing());
        assert_eq!(
            controller.capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel][..]
        );

        controller.start_listening().unwrap();
        assert_eq!(controller.state(), SpeechState::Listening);
        assert_eq!(
            controller.stop_listening(),
            Ok(Transcription {
                text: "ready".to_owned(),
            })
        );
        assert_eq!(controller.transcriber().calls(), 1);
        assert_eq!(
            controller.capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Start,
                MockCaptureCall::Stop,
            ][..]
        );
    }

    #[test]
    fn unconfirmed_start_cleanup_keeps_listening_until_cancel_succeeds() {
        let mut microphone = MockMicrophone::new(mono_clip(&[0.25]));
        microphone.fail_next_start(MockAudioError("start failed"));
        microphone.fail_next_cancel(MockAudioError("cleanup failed"));
        let mut controller =
            SpeechController::new(microphone, MockTranscriber::new("unused"));

        let error = controller.start_listening().unwrap_err();
        assert_eq!(
            error,
            SpeechError::CaptureStartCleanup {
                cause: MockAudioError("start failed"),
                cleanup: MockAudioError("cleanup failed"),
            }
        );
        assert_eq!(controller.state(), SpeechState::Listening);
        assert_eq!(
            controller.stop_listening(),
            Err(SpeechError::CleanupPending)
        );
        assert_eq!(
            controller.capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel][..]
        );

        assert_eq!(controller.cancel_listening(), Ok(()));
        assert_eq!(controller.state(), SpeechState::Idle);
        assert_eq!(
            controller.capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
            ][..]
        );
        assert_eq!(controller.transcriber().calls(), 0);
    }

    #[test]
    fn failed_start_with_active_adapter_stays_pending_through_repeated_cancel_failures() {
        let clip = mono_clip(&[0.25, -0.125]);
        let microphone = PartialStartMicrophone::new(clip.clone(), 3);
        let mut controller =
            SpeechController::new(microphone, MockTranscriber::new("fresh transcription"));

        assert_eq!(
            controller.start_listening(),
            Err(SpeechError::CaptureStartCleanup {
                cause: MockAudioError("start failed after activating capture"),
                cleanup: MockAudioError("cleanup cancel failed"),
            })
        );
        assert_eq!(controller.state(), SpeechState::Listening);
        assert!(controller.capture().is_capturing());
        assert_eq!(
            controller.capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel][..]
        );
        assert_eq!(controller.transcriber().calls(), 0);
        assert!(controller.transcriber().received().is_empty());

        let assert_operations_blocked_while_pending =
            |controller: &mut SpeechController<PartialStartMicrophone, MockTranscriber>| {
                let calls_before = controller.capture().calls().len();
                assert_eq!(
                    controller.start_listening(),
                    Err(SpeechError::InvalidTransition {
                        action: SpeechAction::StartListening,
                        state: SpeechState::Listening,
                    })
                );
                assert_eq!(
                    controller.stop_listening(),
                    Err(SpeechError::CleanupPending)
                );
                assert_eq!(controller.state(), SpeechState::Listening);
                assert!(controller.capture().is_capturing());
                assert_eq!(controller.capture().calls().len(), calls_before);
                assert_eq!(controller.transcriber().calls(), 0);
                assert!(controller.transcriber().received().is_empty());
            };

        assert_operations_blocked_while_pending(&mut controller);

        // The failed start consumed one cancel failure. Two more retries fail
        // before a later cancel is confirmed.
        for _ in 0..2 {
            assert_eq!(
                controller.cancel_listening(),
                Err(SpeechError::CaptureCancel(MockAudioError(
                    "cleanup cancel failed"
                )))
            );
            assert_operations_blocked_while_pending(&mut controller);
        }

        assert_eq!(controller.cancel_listening(), Ok(()));
        assert_eq!(controller.state(), SpeechState::Idle);
        assert!(!controller.capture().is_capturing());
        assert_eq!(controller.transcriber().calls(), 0);
        assert!(controller.transcriber().received().is_empty());
        assert_eq!(
            controller.capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
            ][..]
        );

        // Only a new, confirmed capture produces a clip for transcription.
        controller.start_listening().unwrap();
        assert_eq!(controller.state(), SpeechState::Listening);
        assert!(controller.capture().is_capturing());
        assert_eq!(
            controller.stop_listening(),
            Ok(Transcription {
                text: "fresh transcription".to_owned(),
            })
        );
        assert_eq!(controller.state(), SpeechState::Idle);
        assert!(!controller.capture().is_capturing());
        assert_eq!(controller.transcriber().calls(), 1);
        assert!(controller.transcriber().received().len() == 1);
        assert!(controller.transcriber().received()[0] == clip);
        assert_eq!(
            controller.capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
                MockCaptureCall::Start,
                MockCaptureCall::Stop,
            ][..]
        );
    }

    #[test]
    fn failed_stop_cleans_up_and_returns_to_idle() {
        let mut microphone = MockMicrophone::new(mono_clip(&[0.25]));
        microphone.fail_next_stop(MockAudioError("stop failed"));
        let mut controller =
            SpeechController::new(microphone, MockTranscriber::new("ready"));
        controller.start_listening().unwrap();

        assert_eq!(
            controller.stop_listening(),
            Err(SpeechError::CaptureStop(MockAudioError("stop failed")))
        );
        assert_eq!(controller.state(), SpeechState::Idle);
        assert!(!controller.capture().is_capturing());
        assert_eq!(controller.transcriber().calls(), 0);
        assert_eq!(
            controller.capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Stop,
                MockCaptureCall::Cancel,
            ][..]
        );

        controller.start_listening().unwrap();
        assert_eq!(
            controller.stop_listening(),
            Ok(Transcription {
                text: "ready".to_owned(),
            })
        );
        assert_eq!(controller.transcriber().calls(), 1);
    }

    #[test]
    fn unconfirmed_stop_cleanup_blocks_transcription_until_cancel_succeeds() {
        let mut microphone = MockMicrophone::new(mono_clip(&[0.25]));
        microphone.fail_next_stop(MockAudioError("stop failed"));
        microphone.fail_next_cancel(MockAudioError("cleanup failed"));
        let mut controller =
            SpeechController::new(microphone, MockTranscriber::new("fresh command"));
        controller.start_listening().unwrap();

        let error = controller.stop_listening().unwrap_err();
        assert_eq!(
            error,
            SpeechError::CaptureStopCleanup {
                cause: MockAudioError("stop failed"),
                cleanup: MockAudioError("cleanup failed"),
            }
        );
        assert_eq!(controller.state(), SpeechState::Listening);
        assert!(controller.capture().is_capturing());
        assert_eq!(
            controller.stop_listening(),
            Err(SpeechError::CleanupPending)
        );
        assert_eq!(
            controller.start_listening(),
            Err(SpeechError::InvalidTransition {
                action: SpeechAction::StartListening,
                state: SpeechState::Listening,
            })
        );
        assert_eq!(controller.transcriber().calls(), 0);
        assert_eq!(
            controller.capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Stop,
                MockCaptureCall::Cancel,
            ][..]
        );

        controller
            .capture
            .fail_next_cancel(MockAudioError("retry failed"));
        assert_eq!(
            controller.cancel_listening(),
            Err(SpeechError::CaptureCancel(MockAudioError("retry failed")))
        );
        assert_eq!(controller.state(), SpeechState::Listening);
        assert!(controller.capture().is_capturing());
        assert_eq!(
            controller.stop_listening(),
            Err(SpeechError::CleanupPending)
        );
        assert_eq!(controller.transcriber().calls(), 0);

        assert_eq!(controller.cancel_listening(), Ok(()));
        assert_eq!(controller.state(), SpeechState::Idle);
        assert!(!controller.capture().is_capturing());
        assert_eq!(
            controller.capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Stop,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
            ][..]
        );
        assert_eq!(controller.transcriber().calls(), 0);

        controller.start_listening().unwrap();
        assert_eq!(
            controller.stop_listening(),
            Ok(Transcription {
                text: "fresh command".to_owned(),
            })
        );
        assert_eq!(controller.transcriber().calls(), 1);
    }

    #[test]
    fn failed_cancel_keeps_listening_for_retry() {
        let mut microphone = MockMicrophone::new(mono_clip(&[0.25]));
        microphone.fail_next_cancel(MockAudioError("cancel failed"));
        let mut controller =
            SpeechController::new(microphone, MockTranscriber::new("unused"));
        controller.start_listening().unwrap();

        assert_eq!(
            controller.cancel_listening(),
            Err(SpeechError::CaptureCancel(MockAudioError("cancel failed")))
        );
        assert_eq!(controller.state(), SpeechState::Listening);
        assert!(controller.capture().is_capturing());
        assert_eq!(
            controller.stop_listening(),
            Err(SpeechError::CleanupPending)
        );
        assert_eq!(
            controller.capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel][..]
        );

        assert_eq!(controller.cancel_listening(), Ok(()));
        assert_eq!(controller.state(), SpeechState::Idle);
        assert!(!controller.capture().is_capturing());
        assert_eq!(controller.transcriber().calls(), 0);
        assert_eq!(
            controller.capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
            ][..]
        );
    }

    #[test]
    fn repeated_explicit_cancel_failures_keep_capture_pending_without_transcribing() {
        let clip = mono_clip(&[0.5, -0.5]);
        let mut microphone = MockMicrophone::new(clip.clone());
        microphone.fail_next_cancel(MockAudioError("cancel failed once"));
        let mut controller =
            SpeechController::new(microphone, MockTranscriber::new("fresh command"));
        controller.start_listening().unwrap();

        assert_eq!(
            controller.cancel_listening(),
            Err(SpeechError::CaptureCancel(MockAudioError(
                "cancel failed once"
            )))
        );
        assert_eq!(controller.state(), SpeechState::Listening);
        assert!(controller.capture().is_capturing());
        assert_eq!(controller.transcriber().calls(), 0);
        assert!(controller.transcriber().received().is_empty());

        let calls_before = controller.capture().calls().len();
        assert_eq!(
            controller.start_listening(),
            Err(SpeechError::InvalidTransition {
                action: SpeechAction::StartListening,
                state: SpeechState::Listening,
            })
        );
        assert_eq!(
            controller.stop_listening(),
            Err(SpeechError::CleanupPending)
        );
        assert_eq!(controller.capture().calls().len(), calls_before);
        assert_eq!(controller.transcriber().calls(), 0);

        controller
            .capture
            .fail_next_cancel(MockAudioError("cancel failed twice"));
        assert_eq!(
            controller.cancel_listening(),
            Err(SpeechError::CaptureCancel(MockAudioError(
                "cancel failed twice"
            )))
        );
        assert_eq!(controller.state(), SpeechState::Listening);
        assert!(controller.capture().is_capturing());
        assert_eq!(
            controller.stop_listening(),
            Err(SpeechError::CleanupPending)
        );
        assert_eq!(controller.transcriber().calls(), 0);
        assert!(controller.transcriber().received().is_empty());

        assert_eq!(controller.cancel_listening(), Ok(()));
        assert_eq!(controller.state(), SpeechState::Idle);
        assert!(!controller.capture().is_capturing());
        assert_eq!(controller.transcriber().calls(), 0);
        assert_eq!(
            controller.capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
            ][..]
        );

        controller.start_listening().unwrap();
        assert_eq!(
            controller.stop_listening(),
            Ok(Transcription {
                text: "fresh command".to_owned(),
            })
        );
        assert_eq!(controller.transcriber().calls(), 1);
        assert!(controller.transcriber().received().len() == 1);
        assert!(controller.transcriber().received()[0] == clip);
        assert_eq!(
            controller.capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel,
                MockCaptureCall::Start,
                MockCaptureCall::Stop,
            ][..]
        );
    }

    #[test]
    fn transcriber_failure_returns_to_idle_and_allows_another_capture() {
        let clip = mono_clip(&[0.25, -0.25]);
        let mut transcriber = MockTranscriber::new("ready");
        transcriber.fail_next(MockAudioError("transcriber unavailable"));
        let mut controller =
            SpeechController::new(MockMicrophone::new(clip.clone()), transcriber);

        controller.start_listening().unwrap();
        assert_eq!(
            controller.stop_listening(),
            Err(SpeechError::Transcription(MockAudioError(
                "transcriber unavailable"
            )))
        );
        assert_eq!(controller.state(), SpeechState::Idle);
        assert!(!controller.capture().is_capturing());
        assert_eq!(controller.transcriber().calls(), 1);

        controller.start_listening().unwrap();
        assert_eq!(
            controller.stop_listening(),
            Ok(Transcription {
                text: "ready".to_owned(),
            })
        );
        assert_eq!(controller.state(), SpeechState::Idle);
        assert_eq!(controller.transcriber().calls(), 2);
        assert!(controller.transcriber().received()[1] == clip);
    }

    #[test]
    fn error_messages_describe_the_failure() {
        assert_eq!(
            AudioValidationError::IncompleteFrame {
                sample_count: 3,
                channels: 2,
            }
            .to_string(),
            "sample buffer length 3 is not a whole number of 2-channel frames"
        );
        assert_eq!(
            AudioValidationError::NonFiniteSample { index: 4 }.to_string(),
            "sample at index 4 is not finite"
        );
        assert_eq!(
            AudioValidationError::SampleOutOfRange { index: 2 }.to_string(),
            "sample at index 2 is outside the normalized range [-1.0, 1.0]"
        );
        assert_eq!(
            SpeechError::<MockAudioError, MockAudioError>::InvalidTransition {
                action: SpeechAction::StartListening,
                state: SpeechState::Listening,
            }
            .to_string(),
            "cannot start listening while speech state is Listening"
        );
        assert_eq!(
            SpeechError::<MockAudioError, MockAudioError>::CaptureCancel(
                MockAudioError("device busy")
            )
            .to_string(),
            "could not cancel microphone capture: device busy"
        );
        assert_eq!(
            SpeechError::<MockAudioError, MockAudioError>::CaptureStartCleanup {
                cause: MockAudioError("start failed"),
                cleanup: MockAudioError("cancel failed"),
            }
            .to_string(),
            "microphone capture start failed (start failed); cleanup cancel failed (cancel failed)"
        );
    }
}
