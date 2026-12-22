//! Display-only annotation contracts.
//!
//! No overlay window, rendering, hit testing, keyboard shortcut, or floating
//! panel is implemented here.

use crate::screen::{Point, Rect};

/// Identifies one annotation so it can later be replaced or removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OverlayId(pub u64);

/// Initial vocabulary for simple annotations shown above other windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Annotation {
    /// Short text at a screen point.
    Text {
        /// Anchor point.
        at: Point,
        /// Text to draw.
        text: String,
    },
    /// Arrow from one screen point to another.
    Arrow {
        /// Tail of the arrow.
        from: Point,
        /// Head of the arrow.
        to: Point,
    },
    /// Unfilled outline around a rectangle.
    Outline {
        /// Rectangle to outline.
        bounds: Rect,
    },
    /// Highlight over a rectangle.
    Highlight {
        /// Rectangle to highlight.
        bounds: Rect,
    },
    /// Simple line through a sequence of screen points.
    Stroke {
        /// Points along the line.
        points: Vec<Point>,
    },
}

/// One annotation to display under an identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayCue {
    /// Identifier used to replace or remove this cue later.
    pub id: OverlayId,
    /// Visible annotation content.
    pub annotation: Annotation,
}

/// Port for display-only annotations above other windows.
///
/// Overlay output must remain separate from input injection: calling this port
/// must never click, type, or activate the overlay. The port does not model the
/// floating panel, accessibility behavior, or non-activating window creation;
/// those require Windows-specific work and validation later.
pub trait Overlay {
    /// Adapter-specific failure type.
    type Error;

    /// Shows a cue, or replaces the cue already using the same id.
    fn show(&mut self, cue: &OverlayCue) -> Result<(), Self::Error>;

    /// Removes the cue with this id, if present.
    fn remove(&mut self, id: OverlayId) -> Result<(), Self::Error>;

    /// Removes all annotations owned by this overlay.
    fn clear(&mut self) -> Result<(), Self::Error>;
}
