//! Screen observation contracts and geometry shared with other modules.
//!
//! No screen capture, display enumeration, DPI conversion, or Windows API
//! access is implemented here.

/// Identifier assigned by a screen adapter to one display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DisplayId(pub u64);

/// Identifier assigned by a screen adapter to one top-level window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u64);

/// A point in the coordinate space used by an adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    /// Horizontal pixel coordinate.
    pub x: i32,
    /// Vertical pixel coordinate.
    pub y: i32,
}

/// A rectangular region in the coordinate space used by an adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    /// Left pixel coordinate.
    pub x: i32,
    /// Top pixel coordinate.
    pub y: i32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// What a future observer should look at.
///
/// Coordinate mapping for mixed-DPI and multi-display setups is an adapter
/// concern and is not implemented yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaptureTarget {
    /// One complete display.
    Display(DisplayId),
    /// One top-level window.
    Window(WindowId),
    /// A bounded region of one display.
    Region {
        /// Display containing the region.
        display: DisplayId,
        /// Region bounds in that display's coordinate space.
        bounds: Rect,
    },
}

/// One captured image held in memory.
///
/// This may contain sensitive screen content. It intentionally has no `Debug`
/// implementation, and this crate provides no persistence for it.
#[derive(Clone, PartialEq, Eq)]
pub struct ScreenFrame {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Encoding of `bytes`, for example `image/png`.
    pub media_type: String,
    /// Encoded pixel data.
    pub bytes: Vec<u8>,
}

/// A captured frame and the target it came from.
#[derive(Clone, PartialEq, Eq)]
pub struct ScreenObservation {
    /// Target that the adapter was asked to observe.
    pub target: CaptureTarget,
    /// Captured image data.
    pub frame: ScreenFrame,
}

/// Port for observing the screen without sending input.
///
/// Calling this port must be preceded by the required user permission. The
/// caller is also responsible for discarding observations when the job ends,
/// is cancelled, or permission is withdrawn. No such enforcement or capture
/// implementation exists here.
pub trait ScreenObserver {
    /// Adapter-specific failure type.
    type Error;

    /// Captures the requested display, window, or region.
    fn observe(&mut self, target: &CaptureTarget) -> Result<ScreenObservation, Self::Error>;
}
