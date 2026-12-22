//! Microphone capture and speech transcription contracts.
//!
//! Nothing here opens a microphone, invokes a transcriber, or sends audio over
//! the network.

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

/// Text returned by a speech transcriber.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcription {
    /// Transcribed text to pass into the normal command flow.
    pub text: String,
}

/// Speech-side presentation state.
///
/// Acting on a job is represented separately by `JobStatus::Running`. No state
/// transitions or microphone permission handling are implemented here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpeechState {
    /// Not capturing or transcribing speech.
    Idle,
    /// The microphone is being captured.
    Listening,
    /// A captured clip is being transcribed.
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
