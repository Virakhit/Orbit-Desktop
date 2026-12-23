//! Display-only annotation contracts and in-memory overlay state.
//!
//! This module defines validated annotation data, an in-memory state model,
//! and a test double implementing [`Overlay`]. It does not create an overlay
//! window, render or hit-test annotations, grab focus, register shortcuts,
//! show a floating panel, or inject input. DPI scaling, multi-display placement,
//! click-through behavior, and accessibility remain Windows adapter work that
//! has not been implemented or validated here.

use std::collections::BTreeMap;
use std::fmt;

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

/// Reason an annotation or rectangle was rejected by local validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverlayError {
    /// Text was empty or contained only whitespace.
    EmptyText,
    /// An arrow's tail and head were the same point.
    ZeroLengthArrow,
    /// A rectangle (an annotation bound or a validation region) had zero width
    /// or height.
    EmptyRect,
    /// A rectangle's half-open right or bottom edge falls outside the `i32`
    /// coordinate range.
    BoundsOverflow,
    /// A stroke had fewer than two points.
    TooFewStrokePoints {
        /// Number of points supplied.
        found: usize,
    },
    /// A stroke's points were all identical.
    ZeroLengthStroke,
    /// An annotation or one of its points fell outside the supplied bounds.
    OutOfBounds,
}

impl fmt::Display for OverlayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyText => f.write_str("annotation text is empty"),
            Self::ZeroLengthArrow => f.write_str("arrow endpoints are identical"),
            Self::EmptyRect => f.write_str("annotation rectangle has zero width or height"),
            Self::BoundsOverflow => f.write_str("rectangle edges exceed the i32 coordinate range"),
            Self::TooFewStrokePoints { found } => {
                write!(f, "stroke needs at least two points, found {}", found)
            }
            Self::ZeroLengthStroke => f.write_str("stroke has no distinct points"),
            Self::OutOfBounds => f.write_str("annotation lies outside the permitted bounds"),
        }
    }
}

impl std::error::Error for OverlayError {}

impl Annotation {
    /// Checks that this annotation has visible content and geometry that can
    /// be represented in the shared coordinate range.
    ///
    /// Rules:
    /// - [`Annotation::Text`] must contain at least one non-whitespace character.
    /// - [`Annotation::Arrow`] must have distinct endpoints.
    /// - [`Annotation::Outline`] and [`Annotation::Highlight`] must have
    ///   positive width and height, with their half-open right and bottom
    ///   edges (`x + width`, `y + height`) representable in `i32`.
    /// - [`Annotation::Stroke`] must have at least two points and at least two
    ///   distinct points.
    ///
    /// This checks only the annotation itself. No display list or DPI
    /// information exists here, so it cannot decide whether a point is on a
    /// particular monitor. Use [`Annotation::validate_within`] with a region
    /// supplied by a caller that knows the coordinate space.
    pub fn validate(&self) -> Result<(), OverlayError> {
        match self {
            Self::Text { text, .. } => {
                if text.trim().is_empty() {
                    Err(OverlayError::EmptyText)
                } else {
                    Ok(())
                }
            }
            Self::Arrow { from, to } => {
                if from == to {
                    Err(OverlayError::ZeroLengthArrow)
                } else {
                    Ok(())
                }
            }
            Self::Outline { bounds } | Self::Highlight { bounds } => validate_rect(*bounds),
            Self::Stroke { points } => {
                if points.len() < 2 {
                    Err(OverlayError::TooFewStrokePoints {
                        found: points.len(),
                    })
                } else if points.iter().all(|point| *point == points[0]) {
                    Err(OverlayError::ZeroLengthStroke)
                } else {
                    Ok(())
                }
            }
        }
    }

    /// Checks intrinsic validity and containment in `bounds`.
    ///
    /// `bounds` is a caller-supplied rectangle in the same coordinate space as
    /// the annotation, for example a display or virtual-desktop region. It
    /// covers integer points from `x` up to but excluding `x + width`, and from
    /// `y` up to but excluding `y + height`. Text anchors, arrow endpoints, and
    /// stroke points must lie in that half-open region; a rectangle annotation
    /// must be wholly contained in it.
    ///
    /// The annotation is validated first, then `bounds` using the same
    /// rectangle rules as an outline or highlight. Geometrically valid content
    /// outside `bounds` returns [`OverlayError::OutOfBounds`].
    ///
    /// This validates geometry only. Text metrics, arrowhead extents, stroke
    /// width, antialiasing, shadows, and clipping are not modeled, so rendered
    /// pixels may still extend beyond `bounds`. A bounding rectangle is not a
    /// display list: gaps between monitors, per-display scaling, and window or
    /// work-area placement are not checked here. The caller must supply a
    /// correct coordinate region; no display enumeration or DPI mapping is
    /// performed.
    pub fn validate_within(&self, bounds: Rect) -> Result<(), OverlayError> {
        self.validate()?;
        validate_rect(bounds)?;
        if self.fits_within(bounds) {
            Ok(())
        } else {
            Err(OverlayError::OutOfBounds)
        }
    }

    fn fits_within(&self, bounds: Rect) -> bool {
        match self {
            Self::Text { at, .. } => rect_contains_point(bounds, *at),
            Self::Arrow { from, to } => {
                rect_contains_point(bounds, *from) && rect_contains_point(bounds, *to)
            }
            Self::Outline { bounds: inner } | Self::Highlight { bounds: inner } => {
                rect_contains_rect(bounds, *inner)
            }
            Self::Stroke { points } => points
                .iter()
                .all(|point| rect_contains_point(bounds, *point)),
        }
    }
}

impl OverlayCue {
    /// Checks this cue's annotation. Every [`OverlayId`] value is allowed.
    pub fn validate(&self) -> Result<(), OverlayError> {
        self.annotation.validate()
    }

    /// Checks this cue's annotation and containment in `bounds`.
    ///
    /// See [`Annotation::validate_within`] for the coordinate semantics and
    /// limitations.
    pub fn validate_within(&self, bounds: Rect) -> Result<(), OverlayError> {
        self.annotation.validate_within(bounds)
    }
}

fn validate_rect(rect: Rect) -> Result<(), OverlayError> {
    if rect.width == 0 || rect.height == 0 {
        return Err(OverlayError::EmptyRect);
    }

    let left = i64::from(rect.x);
    let top = i64::from(rect.y);
    let right = left + i64::from(rect.width);
    let bottom = top + i64::from(rect.height);
    let min = i64::from(i32::MIN);
    let max = i64::from(i32::MAX);
    if left < min || top < min || right > max || bottom > max {
        return Err(OverlayError::BoundsOverflow);
    }
    Ok(())
}

fn rect_contains_point(rect: Rect, point: Point) -> bool {
    let left = i64::from(rect.x);
    let top = i64::from(rect.y);
    let right = left + i64::from(rect.width);
    let bottom = top + i64::from(rect.height);
    let x = i64::from(point.x);
    let y = i64::from(point.y);
    x >= left && x < right && y >= top && y < bottom
}

fn rect_contains_rect(outer: Rect, inner: Rect) -> bool {
    let outer_left = i64::from(outer.x);
    let outer_top = i64::from(outer.y);
    let outer_right = outer_left + i64::from(outer.width);
    let outer_bottom = outer_top + i64::from(outer.height);
    let inner_left = i64::from(inner.x);
    let inner_top = i64::from(inner.y);
    let inner_right = inner_left + i64::from(inner.width);
    let inner_bottom = inner_top + i64::from(inner.height);
    inner_left >= outer_left
        && inner_top >= outer_top
        && inner_right <= outer_right
        && inner_bottom <= outer_bottom
}

/// In-memory state for the cues one overlay currently owns.
///
/// This is reference state, not a renderer. Cues are keyed by [`OverlayId`];
/// snapshots are returned in ascending identifier order so tests and adapters
/// can compare them deterministically. No z-order, lifetime, or persistence
/// semantics beyond the [`Overlay`] contract are implied.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverlayState {
    cues: BTreeMap<OverlayId, Annotation>,
}

impl OverlayState {
    /// Creates an empty overlay state.
    pub fn new() -> Self {
        Self {
            cues: BTreeMap::new(),
        }
    }

    /// Adds `cue`, replacing an existing annotation that uses the same id.
    ///
    /// The cue is validated first. If validation fails, the state is left
    /// untouched, including when the invalid cue would replace an existing
    /// cue.
    pub fn show(&mut self, cue: &OverlayCue) -> Result<(), OverlayError> {
        cue.validate()?;
        self.cues.insert(cue.id, cue.annotation.clone());
        Ok(())
    }

    /// Adds or replaces `cue` only if its annotation lies inside `bounds`.
    ///
    /// `bounds` is supplied by the caller and must itself be a valid non-empty
    /// rectangle within the shared coordinate range. On error nothing changes.
    pub fn show_within(&mut self, cue: &OverlayCue, bounds: Rect) -> Result<(), OverlayError> {
        cue.validate_within(bounds)?;
        self.cues.insert(cue.id, cue.annotation.clone());
        Ok(())
    }

    /// Removes the cue using `id`, if present.
    ///
    /// Removing an absent id is not an error.
    pub fn remove(&mut self, id: OverlayId) -> Result<(), OverlayError> {
        self.cues.remove(&id);
        Ok(())
    }

    /// Removes every cue owned by this state.
    pub fn clear(&mut self) -> Result<(), OverlayError> {
        self.cues.clear();
        Ok(())
    }

    /// Returns the annotation stored under `id`, if any.
    pub fn get(&self, id: OverlayId) -> Option<&Annotation> {
        self.cues.get(&id)
    }

    /// Returns whether a cue is stored under `id`.
    pub fn contains(&self, id: OverlayId) -> bool {
        self.cues.contains_key(&id)
    }

    /// Returns the number of stored cues.
    pub fn len(&self) -> usize {
        self.cues.len()
    }

    /// Returns whether no cues are stored.
    pub fn is_empty(&self) -> bool {
        self.cues.is_empty()
    }

    /// Returns snapshots of all cues in ascending [`OverlayId`] order.
    pub fn cues(&self) -> Vec<OverlayCue> {
        self.cues
            .iter()
            .map(|(id, annotation)| OverlayCue {
                id: *id,
                annotation: annotation.clone(),
            })
            .collect()
    }
}

impl Overlay for OverlayState {
    type Error = OverlayError;

    fn show(&mut self, cue: &OverlayCue) -> Result<(), Self::Error> {
        OverlayState::show(self, cue)
    }

    fn remove(&mut self, id: OverlayId) -> Result<(), Self::Error> {
        OverlayState::remove(self, id)
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        OverlayState::clear(self)
    }
}

/// Failure returned by [`MockOverlay`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MockOverlayError {
    /// The cue failed validation and was not stored.
    Invalid(OverlayError),
    /// A test-injected adapter failure occurred; no state was changed.
    Unavailable,
}

impl fmt::Display for MockOverlayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(error) => write!(f, "invalid overlay cue: {}", error),
            Self::Unavailable => f.write_str("overlay adapter is unavailable"),
        }
    }
}

impl std::error::Error for MockOverlayError {}

impl From<OverlayError> for MockOverlayError {
    fn from(error: OverlayError) -> Self {
        Self::Invalid(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MockOperation {
    Show,
    Remove,
    Clear,
}

/// Test double implementing [`Overlay`] entirely in memory.
///
/// It validates cues, keeps the same state transitions as [`OverlayState`],
/// and can simulate an unavailable adapter for a chosen operation. At most one
/// failure is armed at a time; arming another replaces the pending one. The
/// mock never opens a window, draws, changes focus, or sends input and must not
/// be used as evidence that Windows display works.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MockOverlay {
    state: OverlayState,
    fail_next: Option<MockOperation>,
}

impl MockOverlay {
    /// Creates an empty mock overlay with no injected failure.
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes the next `show` return [`MockOverlayError::Unavailable`].
    ///
    /// Other operations do not consume the pending failure.
    pub fn fail_next_show(&mut self) {
        self.fail_next = Some(MockOperation::Show);
    }

    /// Makes the next `remove` return [`MockOverlayError::Unavailable`].
    ///
    /// Other operations do not consume the pending failure.
    pub fn fail_next_remove(&mut self) {
        self.fail_next = Some(MockOperation::Remove);
    }

    /// Makes the next `clear` return [`MockOverlayError::Unavailable`].
    ///
    /// Other operations do not consume the pending failure.
    pub fn fail_next_clear(&mut self) {
        self.fail_next = Some(MockOperation::Clear);
    }

    /// Returns the annotation stored under `id`, if any.
    pub fn get(&self, id: OverlayId) -> Option<&Annotation> {
        self.state.get(id)
    }

    /// Returns whether a cue is stored under `id`.
    pub fn contains(&self, id: OverlayId) -> bool {
        self.state.contains(id)
    }

    /// Returns the number of stored cues.
    pub fn len(&self) -> usize {
        self.state.len()
    }

    /// Returns whether no cues are stored.
    pub fn is_empty(&self) -> bool {
        self.state.is_empty()
    }

    /// Returns snapshots of all stored cues in ascending [`OverlayId`] order.
    pub fn cues(&self) -> Vec<OverlayCue> {
        self.state.cues()
    }

    fn take_failure(&mut self, operation: MockOperation) -> bool {
        if self.fail_next == Some(operation) {
            self.fail_next = None;
            true
        } else {
            false
        }
    }
}

impl Overlay for MockOverlay {
    type Error = MockOverlayError;

    fn show(&mut self, cue: &OverlayCue) -> Result<(), Self::Error> {
        if self.take_failure(MockOperation::Show) {
            return Err(MockOverlayError::Unavailable);
        }
        self.state.show(cue).map_err(MockOverlayError::Invalid)
    }

    fn remove(&mut self, id: OverlayId) -> Result<(), Self::Error> {
        if self.take_failure(MockOperation::Remove) {
            return Err(MockOverlayError::Unavailable);
        }
        self.state.remove(id).map_err(MockOverlayError::Invalid)
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        if self.take_failure(MockOperation::Clear) {
            return Err(MockOverlayError::Unavailable);
        }
        self.state.clear().map_err(MockOverlayError::Invalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::{Point, Rect};

    fn point(x: i32, y: i32) -> Point {
        Point { x, y }
    }

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn cue(id: u64, annotation: Annotation) -> OverlayCue {
        OverlayCue {
            id: OverlayId(id),
            annotation,
        }
    }

    fn text(id: u64, at: Point, value: &str) -> OverlayCue {
        cue(
            id,
            Annotation::Text {
                at,
                text: value.to_owned(),
            },
        )
    }

    fn valid_cue(id: u64) -> OverlayCue {
        cue(
            id,
            Annotation::Outline {
                bounds: rect(10, 10, 20, 20),
            },
        )
    }

    fn exercise_port<O: Overlay>(overlay: &mut O, cue: &OverlayCue) -> Result<(), O::Error> {
        overlay.show(cue)?;
        overlay.remove(cue.id)?;
        overlay.clear()
    }

    #[test]
    fn valid_annotations_pass_intrinsic_validation() {
        let annotations = [
            Annotation::Text {
                at: point(-20, 40),
                text: "hello".to_owned(),
            },
            Annotation::Arrow {
                from: point(-5, -5),
                to: point(5, 5),
            },
            Annotation::Outline {
                bounds: rect(-100, -100, 200, 200),
            },
            Annotation::Highlight {
                bounds: rect(i32::MAX - 2, i32::MIN, 2, 1),
            },
            Annotation::Stroke {
                points: vec![point(0, 0), point(5, 0), point(5, 5)],
            },
            Annotation::Stroke {
                points: vec![point(0, 0), point(0, 0), point(1, 0)],
            },
        ];
        for annotation in &annotations {
            assert_eq!(annotation.validate(), Ok(()));
        }
    }

    #[test]
    fn text_must_contain_non_whitespace() {
        for &value in &["", " ", "\t\n", "\u{2003}\u{00a0}"] {
            let annotation = Annotation::Text {
                at: point(0, 0),
                text: value.to_owned(),
            };
            assert_eq!(
                annotation.validate(),
                Err(OverlayError::EmptyText),
                "text {:?}",
                value
            );
        }
        let annotation = Annotation::Text {
            at: point(0, 0),
            text: " x ".to_owned(),
        };
        assert_eq!(annotation.validate(), Ok(()));
    }

    #[test]
    fn arrow_endpoints_must_differ() {
        let zero = Annotation::Arrow {
            from: point(3, -7),
            to: point(3, -7),
        };
        assert_eq!(zero.validate(), Err(OverlayError::ZeroLengthArrow));

        let real = Annotation::Arrow {
            from: point(3, -7),
            to: point(3, -6),
        };
        assert_eq!(real.validate(), Ok(()));
    }

    #[test]
    fn rectangle_annotations_must_have_area() {
        let annotations = [
            Annotation::Outline {
                bounds: rect(0, 0, 0, 10),
            },
            Annotation::Outline {
                bounds: rect(0, 0, 10, 0),
            },
            Annotation::Highlight {
                bounds: rect(0, 0, 0, 0),
            },
        ];
        for annotation in &annotations {
            assert_eq!(annotation.validate(), Err(OverlayError::EmptyRect));
        }
    }

    #[test]
    fn rectangle_extents_must_remain_within_i32() {
        let at_max = Annotation::Outline {
            bounds: rect(i32::MAX - 2, i32::MAX - 2, 2, 2),
        };
        assert_eq!(at_max.validate(), Ok(()));

        let widest_from_min = Annotation::Highlight {
            bounds: rect(i32::MIN, i32::MIN, u32::MAX, u32::MAX),
        };
        assert_eq!(widest_from_min.validate(), Ok(()));

        let one_past_max = Annotation::Outline {
            bounds: rect(i32::MAX, 0, 1, 1),
        };
        assert_eq!(one_past_max.validate(), Err(OverlayError::BoundsOverflow));

        let one_past_max_y = Annotation::Highlight {
            bounds: rect(0, i32::MAX, 1, 1),
        };
        assert_eq!(one_past_max_y.validate(), Err(OverlayError::BoundsOverflow));

        let unsigned_overflow = Annotation::Outline {
            bounds: rect(0, 0, u32::MAX, 1),
        };
        assert_eq!(
            unsigned_overflow.validate(),
            Err(OverlayError::BoundsOverflow)
        );
    }

    #[test]
    fn stroke_requires_two_points_and_nonzero_length() {
        let empty = Annotation::Stroke { points: Vec::new() };
        assert_eq!(
            empty.validate(),
            Err(OverlayError::TooFewStrokePoints { found: 0 })
        );

        let single = Annotation::Stroke {
            points: vec![point(1, 2)],
        };
        assert_eq!(
            single.validate(),
            Err(OverlayError::TooFewStrokePoints { found: 1 })
        );

        let stationary = Annotation::Stroke {
            points: vec![point(1, 2), point(1, 2), point(1, 2)],
        };
        assert_eq!(stationary.validate(), Err(OverlayError::ZeroLengthStroke));

        let moved = Annotation::Stroke {
            points: vec![point(1, 2), point(1, 2), point(1, 3)],
        };
        assert_eq!(moved.validate(), Ok(()));
    }

    #[test]
    fn cue_validation_delegates_to_annotation() {
        let zero_arrow = cue(
            7,
            Annotation::Arrow {
                from: point(1, 1),
                to: point(1, 1),
            },
        );
        assert_eq!(zero_arrow.validate(), Err(OverlayError::ZeroLengthArrow));

        let inside = valid_cue(8);
        assert_eq!(inside.validate(), Ok(()));
        assert_eq!(inside.validate_within(rect(0, 0, 100, 100)), Ok(()));
        assert_eq!(
            inside.validate_within(rect(0, 0, 15, 100)),
            Err(OverlayError::OutOfBounds)
        );
    }

    #[test]
    fn bounds_validation_accepts_all_geometry_inside() {
        let bounds = rect(0, 0, 800, 600);
        let annotations = [
            Annotation::Text {
                at: point(0, 0),
                text: "top left".to_owned(),
            },
            Annotation::Text {
                at: point(799, 599),
                text: "bottom right".to_owned(),
            },
            Annotation::Arrow {
                from: point(0, 599),
                to: point(799, 0),
            },
            Annotation::Outline {
                bounds: rect(0, 0, 800, 600),
            },
            Annotation::Highlight {
                bounds: rect(100, 100, 50, 50),
            },
            Annotation::Stroke {
                points: vec![point(0, 0), point(400, 300), point(799, 599)],
            },
        ];
        for annotation in &annotations {
            assert_eq!(annotation.validate_within(bounds), Ok(()));
        }
    }

    #[test]
    fn bounds_validation_rejects_points_on_or_beyond_exclusive_edges() {
        let bounds = rect(10, 20, 100, 50);
        for &at in &[point(10, 20), point(109, 69), point(50, 40)] {
            let annotation = Annotation::Text {
                at,
                text: "inside".to_owned(),
            };
            assert_eq!(annotation.validate_within(bounds), Ok(()));
        }
        for &at in &[point(110, 20), point(10, 70), point(9, 20), point(10, 19)] {
            let annotation = Annotation::Text {
                at,
                text: "outside".to_owned(),
            };
            assert_eq!(
                annotation.validate_within(bounds),
                Err(OverlayError::OutOfBounds),
                "point ({}, {})",
                at.x,
                at.y
            );
        }
    }

    #[test]
    fn bounds_validation_handles_negative_origins() {
        let bounds = rect(-100, -50, 200, 100);
        let inside = Annotation::Text {
            at: point(-100, 49),
            text: "ok".to_owned(),
        };
        let outside = Annotation::Text {
            at: point(100, 0),
            text: "out".to_owned(),
        };
        assert_eq!(inside.validate_within(bounds), Ok(()));
        assert_eq!(
            outside.validate_within(bounds),
            Err(OverlayError::OutOfBounds)
        );
    }

    #[test]
    fn bounds_validation_requires_whole_rectangles_inside() {
        let bounds = rect(0, 0, 100, 100);
        let exact = Annotation::Highlight {
            bounds: rect(0, 0, 100, 100),
        };
        let inset = Annotation::Outline {
            bounds: rect(90, 90, 10, 10),
        };
        let right_edge = Annotation::Outline {
            bounds: rect(91, 90, 10, 10),
        };
        let bottom_edge = Annotation::Highlight {
            bounds: rect(0, 91, 10, 10),
        };
        let negative = Annotation::Outline {
            bounds: rect(-1, 0, 10, 10),
        };
        assert_eq!(exact.validate_within(bounds), Ok(()));
        assert_eq!(inset.validate_within(bounds), Ok(()));
        assert_eq!(
            right_edge.validate_within(bounds),
            Err(OverlayError::OutOfBounds)
        );
        assert_eq!(
            bottom_edge.validate_within(bounds),
            Err(OverlayError::OutOfBounds)
        );
        assert_eq!(
            negative.validate_within(bounds),
            Err(OverlayError::OutOfBounds)
        );
    }

    #[test]
    fn bounds_validation_checks_every_arrow_endpoint_and_stroke_point() {
        let bounds = rect(0, 0, 100, 100);
        let bad_tail = Annotation::Arrow {
            from: point(-1, 0),
            to: point(50, 50),
        };
        let bad_head = Annotation::Arrow {
            from: point(50, 50),
            to: point(100, 50),
        };
        let good_arrow = Annotation::Arrow {
            from: point(0, 0),
            to: point(99, 99),
        };
        let bad_stroke = Annotation::Stroke {
            points: vec![point(0, 0), point(50, 50), point(50, 100)],
        };
        let good_stroke = Annotation::Stroke {
            points: vec![point(0, 0), point(50, 50), point(99, 99)],
        };
        assert_eq!(
            bad_tail.validate_within(bounds),
            Err(OverlayError::OutOfBounds)
        );
        assert_eq!(
            bad_head.validate_within(bounds),
            Err(OverlayError::OutOfBounds)
        );
        assert_eq!(good_arrow.validate_within(bounds), Ok(()));
        assert_eq!(
            bad_stroke.validate_within(bounds),
            Err(OverlayError::OutOfBounds)
        );
        assert_eq!(good_stroke.validate_within(bounds), Ok(()));
    }

    #[test]
    fn bounds_validation_checks_annotation_before_the_supplied_bounds() {
        let invalid_text = Annotation::Text {
            at: point(0, 0),
            text: " ".to_owned(),
        };
        let empty_bounds = rect(0, 0, 0, 0);
        assert_eq!(
            invalid_text.validate_within(empty_bounds),
            Err(OverlayError::EmptyText)
        );

        let valid_highlight = Annotation::Highlight {
            bounds: rect(0, 0, 5, 5),
        };
        assert_eq!(
            valid_highlight.validate_within(empty_bounds),
            Err(OverlayError::EmptyRect)
        );
        assert_eq!(
            valid_highlight.validate_within(rect(i32::MAX, 0, 2, 1)),
            Err(OverlayError::BoundsOverflow)
        );
        assert_eq!(
            valid_highlight.validate_within(rect(0, 0, u32::MAX, 1)),
            Err(OverlayError::BoundsOverflow)
        );
    }

    #[test]
    fn bounds_validation_handles_extreme_coordinates_without_wrapping() {
        let huge = rect(i32::MIN, i32::MIN, u32::MAX, u32::MAX);

        let inside = Annotation::Text {
            at: point(i32::MAX - 1, i32::MAX - 1),
            text: "inside".to_owned(),
        };
        let outside = Annotation::Text {
            at: point(i32::MAX, i32::MAX),
            text: "outside".to_owned(),
        };
        assert_eq!(inside.validate_within(huge), Ok(()));
        assert_eq!(
            outside.validate_within(huge),
            Err(OverlayError::OutOfBounds)
        );
    }

    #[test]
    fn state_starts_empty() {
        let state = OverlayState::new();
        assert!(state.is_empty());
        assert_eq!(state.len(), 0);
        assert!(state.cues().is_empty());
        assert_eq!(state.get(OverlayId(1)), None);
        assert!(!state.contains(OverlayId(1)));
        assert_eq!(state, OverlayState::default());
    }

    #[test]
    fn show_adds_cues_and_snapshots_are_sorted_by_id() {
        let mut state = OverlayState::new();
        let third = cue(
            30,
            Annotation::Outline {
                bounds: rect(1, 2, 3, 4),
            },
        );
        let first = text(10, point(5, 6), "first");
        let second = cue(
            20,
            Annotation::Arrow {
                from: point(0, 0),
                to: point(7, 8),
            },
        );

        assert_eq!(state.show(&third), Ok(()));
        assert_eq!(state.show(&first), Ok(()));
        assert_eq!(state.show(&second), Ok(()));

        assert_eq!(state.len(), 3);
        assert!(!state.is_empty());
        assert_eq!(
            state.cues(),
            vec![first.clone(), second.clone(), third.clone()]
        );
        assert_eq!(state.get(OverlayId(20)), Some(&second.annotation));
        assert!(state.contains(OverlayId(30)));
        assert!(!state.contains(OverlayId(40)));
    }

    #[test]
    fn overlay_ids_are_unrestricted_and_sorted_numerically() {
        let mut state = OverlayState::new();
        let highest = cue(
            u64::MAX,
            Annotation::Outline {
                bounds: rect(0, 0, 1, 1),
            },
        );
        let zero = text(0, point(0, 0), "zero");

        assert_eq!(state.show(&highest), Ok(()));
        assert_eq!(state.show(&zero), Ok(()));
        assert_eq!(state.cues(), vec![zero, highest]);
    }

    #[test]
    fn show_replaces_a_cue_with_the_same_id() {
        let mut state = OverlayState::new();
        let original = text(7, point(1, 1), "before");
        let replacement = cue(
            7,
            Annotation::Highlight {
                bounds: rect(10, 20, 30, 40),
            },
        );
        assert_eq!(state.show(&original), Ok(()));
        assert_eq!(state.show(&replacement), Ok(()));
        assert_eq!(state.len(), 1);
        assert_eq!(state.get(OverlayId(7)), Some(&replacement.annotation));
        assert_eq!(state.cues(), vec![replacement]);
    }

    #[test]
    fn rejected_show_leaves_state_unchanged() {
        let mut state = OverlayState::new();
        let existing = text(1, point(10, 10), "keep me");
        assert_eq!(state.show(&existing), Ok(()));

        let invalid_replacement = text(1, point(20, 20), "   ");
        assert_eq!(
            state.show(&invalid_replacement),
            Err(OverlayError::EmptyText)
        );
        assert_eq!(state.len(), 1);
        assert_eq!(state.get(OverlayId(1)), Some(&existing.annotation));

        let invalid_new = text(2, point(20, 20), "");
        assert_eq!(state.show(&invalid_new), Err(OverlayError::EmptyText));
        assert_eq!(state.cues(), vec![existing]);
    }

    #[test]
    fn remove_is_idempotent_and_only_removes_the_named_cue() {
        let mut state = OverlayState::new();
        let one = valid_cue(1);
        let two = valid_cue(2);
        assert_eq!(state.show(&one), Ok(()));
        assert_eq!(state.show(&two), Ok(()));

        assert_eq!(state.remove(OverlayId(1)), Ok(()));
        assert_eq!(state.get(OverlayId(1)), None);
        assert_eq!(state.len(), 1);
        assert_eq!(state.cues(), vec![two.clone()]);

        assert_eq!(state.remove(OverlayId(1)), Ok(()));
        assert_eq!(state.remove(OverlayId(99)), Ok(()));
        assert_eq!(state.cues(), vec![two]);
    }

    #[test]
    fn clear_removes_everything_and_state_can_be_reused() {
        let mut state = OverlayState::new();
        assert_eq!(state.show(&valid_cue(1)), Ok(()));
        assert_eq!(state.show(&valid_cue(2)), Ok(()));

        assert_eq!(state.clear(), Ok(()));
        assert!(state.is_empty());
        assert_eq!(state.len(), 0);
        assert!(state.cues().is_empty());
        assert_eq!(state.clear(), Ok(()));

        let next = text(3, point(4, 5), "again");
        assert_eq!(state.show(&next), Ok(()));
        assert_eq!(state.cues(), vec![next]);
    }

    #[test]
    fn show_within_accepts_only_cues_inside_bounds_and_is_transactional() {
        let mut state = OverlayState::new();
        let bounds = rect(0, 0, 100, 100);
        let first = text(1, point(10, 10), "inside");
        assert_eq!(state.show_within(&first, bounds), Ok(()));

        let outside = text(1, point(100, 10), "outside");
        assert_eq!(
            state.show_within(&outside, bounds),
            Err(OverlayError::OutOfBounds)
        );
        assert_eq!(state.get(OverlayId(1)), Some(&first.annotation));

        let outside_arrow = cue(
            2,
            Annotation::Arrow {
                from: point(0, 0),
                to: point(101, 0),
            },
        );
        assert_eq!(
            state.show_within(&outside_arrow, bounds),
            Err(OverlayError::OutOfBounds)
        );
        assert!(!state.contains(OverlayId(2)));

        let bad_bounds = rect(0, 0, 0, 100);
        assert_eq!(
            state.show_within(&valid_cue(3), bad_bounds),
            Err(OverlayError::EmptyRect)
        );
        assert_eq!(state.len(), 1);

        let replacement = cue(
            1,
            Annotation::Highlight {
                bounds: rect(0, 0, 100, 100),
            },
        );
        assert_eq!(state.show_within(&replacement, bounds), Ok(()));
        assert_eq!(state.cues(), vec![replacement]);
    }

    #[test]
    fn state_and_mock_can_be_used_through_the_overlay_port() {
        let mut state = OverlayState::new();
        let mut mock = MockOverlay::new();
        let sample = valid_cue(5);

        assert_eq!(exercise_port(&mut state, &sample), Ok(()));
        assert!(state.is_empty());

        assert_eq!(exercise_port(&mut mock, &sample), Ok(()));
        assert!(mock.is_empty());
    }

    #[test]
    fn mock_supports_the_full_overlay_contract_in_memory() {
        let mut mock = MockOverlay::new();
        let first = text(10, point(1, 2), "first");
        assert_eq!(mock.show(&first), Ok(()));
        assert_eq!(mock.len(), 1);
        assert_eq!(mock.get(OverlayId(10)), Some(&first.annotation));

        let replacement = cue(
            10,
            Annotation::Highlight {
                bounds: rect(5, 6, 7, 8),
            },
        );
        assert_eq!(mock.show(&replacement), Ok(()));
        assert_eq!(mock.len(), 1);
        assert_eq!(mock.cues(), vec![replacement]);

        let invalid = text(11, point(0, 0), "");
        assert_eq!(
            mock.show(&invalid),
            Err(MockOverlayError::Invalid(OverlayError::EmptyText))
        );
        assert_eq!(mock.len(), 1);

        let second = valid_cue(20);
        assert_eq!(mock.show(&second), Ok(()));
        assert_eq!(mock.len(), 2);
        assert!(mock.contains(OverlayId(20)));

        assert_eq!(mock.remove(OverlayId(10)), Ok(()));
        assert_eq!(mock.len(), 1);
        assert_eq!(mock.cues(), vec![second]);

        assert_eq!(mock.clear(), Ok(()));
        assert!(mock.is_empty());
        assert!(mock.cues().is_empty());
        assert_eq!(mock, MockOverlay::default());
    }

    #[test]
    fn mock_failure_injection_is_targeted_one_shot_and_non_mutating() {
        let mut mock = MockOverlay::new();
        let first = valid_cue(1);

        mock.fail_next_show();
        assert_eq!(mock.show(&first), Err(MockOverlayError::Unavailable));
        assert!(mock.is_empty());
        assert_eq!(mock.show(&first), Ok(()));
        assert_eq!(mock.len(), 1);

        let second = valid_cue(2);
        mock.fail_next_remove();
        assert_eq!(mock.show(&second), Ok(()));
        assert_eq!(
            mock.remove(OverlayId(1)),
            Err(MockOverlayError::Unavailable)
        );
        assert_eq!(mock.cues(), vec![first.clone(), second.clone()]);
        assert_eq!(mock.remove(OverlayId(1)), Ok(()));
        assert_eq!(mock.cues(), vec![second.clone()]);

        mock.fail_next_clear();
        assert_eq!(mock.clear(), Err(MockOverlayError::Unavailable));
        assert_eq!(mock.cues(), vec![second]);
        assert_eq!(mock.clear(), Ok(()));
        assert!(mock.is_empty());
    }

    #[test]
    fn errors_have_actionable_display_text() {
        assert_eq!(
            OverlayError::EmptyText.to_string(),
            "annotation text is empty"
        );
        assert_eq!(
            OverlayError::TooFewStrokePoints { found: 1 }.to_string(),
            "stroke needs at least two points, found 1"
        );
        assert_eq!(
            OverlayError::OutOfBounds.to_string(),
            "annotation lies outside the permitted bounds"
        );
        assert_eq!(
            MockOverlayError::Invalid(OverlayError::OutOfBounds).to_string(),
            "invalid overlay cue: annotation lies outside the permitted bounds"
        );
        assert_eq!(
            MockOverlayError::Unavailable.to_string(),
            "overlay adapter is unavailable"
        );
        let wrapped: MockOverlayError = OverlayError::ZeroLengthArrow.into();
        assert_eq!(
            wrapped,
            MockOverlayError::Invalid(OverlayError::ZeroLengthArrow)
        );
    }
}

/// One validated observation in virtual-screen physical pixels. Marks are local
/// to its window bounds. Callers still verify process identity and freshness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarkScope {
    pub job: u64,
    pub revision: u32,
    pub window: crate::screen::WindowId,
    pub monitor: crate::screen::DisplayId,
    pub dpi: u32,
    pub bounds: Rect,
}

/// Extend drawing without breaking exhaustive matches on the v1 Annotation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    Shape(Annotation),
    Circle(Rect),
}

/// One collection per observation. A mismatched observation retires it even
/// when the old geometry later returns. Start afresh after revalidation.
pub struct ScopedMarks {
    scope: Option<MarkScope>,
    entries: BTreeMap<OverlayId, (Mark, bool)>,
}
impl ScopedMarks {
    pub fn new(scope: MarkScope) -> Result<Self, OverlayError> {
        validate_rect(scope.bounds)?;
        if scope.dpi == 0
            || scope.bounds.width > i32::MAX as u32
            || scope.bounds.height > i32::MAX as u32
        {
            return Err(OverlayError::OutOfBounds);
        }
        Ok(Self {
            scope: Some(scope),
            entries: BTreeMap::new(),
        })
    }
    pub fn put(&mut self, scope: MarkScope, id: OverlayId, mark: Mark) -> Result<(), OverlayError> {
        if self.scope != Some(scope) {
            self.scope = None;
            self.clear();
            return Err(OverlayError::OutOfBounds);
        }
        let clip = Rect {
            x: 0,
            y: 0,
            ..scope.bounds
        };
        match &mark {
            Mark::Shape(a) => a.validate_within(clip)?,
            Mark::Circle(bounds) => {
                Annotation::Outline { bounds: *bounds }.validate_within(clip)?
            }
        }
        self.entries.insert(id, (mark, true));
        Ok(())
    }
    pub fn hide(&mut self, id: OverlayId, hidden: bool) {
        if let Some((_, visible)) = self.entries.get_mut(&id) {
            *visible = !hidden
        }
    }
    pub fn remove(&mut self, id: OverlayId) {
        self.entries.remove(&id);
    }
    pub fn clear(&mut self) {
        self.entries.clear();
    }
    pub fn visible(&self) -> impl Iterator<Item = (OverlayId, &Mark)> {
        self.entries
            .iter()
            .filter_map(|(id, (mark, visible))| visible.then_some((*id, mark)))
    }
}

#[cfg(test)]
mod scope_tests {
    use super::*;
    use crate::screen::{DisplayId, WindowId};
    fn scope() -> MarkScope {
        MarkScope {
            job: 8,
            revision: 1,
            window: WindowId(1),
            monitor: DisplayId(2),
            dpi: 144,
            bounds: Rect {
                x: -1500,
                y: 0,
                width: 800,
                height: 550,
            },
        }
    }
    fn cue(x: i32) -> Mark {
        Mark::Circle(Rect {
            x,
            y: 20,
            width: 30,
            height: 40,
        })
    }
    #[test]
    fn replace_a_with_b_hide_remove_and_clear_independently() {
        let s = scope();
        let mut marks = ScopedMarks::new(s).unwrap();
        marks.put(s, OverlayId(1), cue(10)).unwrap();
        marks.put(s, OverlayId(2), cue(55)).unwrap();
        marks.put(s, OverlayId(1), cue(100)).unwrap();
        assert!(marks.put(s, OverlayId(1), cue(775)).is_err());
        marks.hide(OverlayId(2), true);
        assert_eq!(
            marks.visible().collect::<Vec<_>>(),
            vec![(OverlayId(1), &cue(100))]
        );
        marks.hide(OverlayId(2), false);
        marks.remove(OverlayId(1));
        assert_eq!(marks.visible().count(), 1);
        marks.clear();
        assert_eq!(marks.visible().count(), 0);
    }
    #[test]
    fn move_dpi_revision_job_or_monitor_change_retires_every_id() {
        let s = scope();
        for stale in [
            MarkScope {
                bounds: Rect {
                    x: -1499,
                    ..s.bounds
                },
                ..s
            },
            MarkScope {
                monitor: DisplayId(3),
                ..s
            },
            MarkScope {
                window: WindowId(5),
                ..s
            },
            MarkScope { dpi: 96, ..s },
            MarkScope { revision: 2, ..s },
            MarkScope { job: 9, ..s },
        ] {
            let mut marks = ScopedMarks::new(s).unwrap();
            marks.put(s, OverlayId(0), cue(50)).unwrap();
            assert!(marks.put(stale, OverlayId(1), cue(100)).is_err());
            assert_eq!(marks.visible().count(), 0);
            assert!(marks.put(s, OverlayId(3), cue(40)).is_err());
        }
    }
}
