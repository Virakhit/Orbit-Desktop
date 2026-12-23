//! Offline contract tests for the public, pure-model overlay API.
//!
//! Requirement anchors in `REQUIREMENTS.md`:
//! - "แผงลอยและการแสดงผล" (lines 107-112): floating panel/status, stop access,
//!   multi-display and focus behavior, and not presenting sensitive information
//!   on a display the user did not intend to use.
//! - "การวาดคำอธิบายบนหน้าจอ" (lines 139-144): Text, Arrow, Outline/circle,
//!   Highlight and Stroke annotations; readable styling; display-only marks
//!   separate from input and source documents; hide/delete and stale-mark
//!   cleanup; cross-display placement and scaling.
//!
//! What the public pure model in `src/overlay.rs` actually provides:
//! `Annotation`, `OverlayCue`, `OverlayId`, `OverlayError`, `OverlayState`,
//! `MockOverlay`, `MockOverlayError` and the `Overlay` port. The tests below
//! exercise intrinsic/bounded validation, the show/replace/remove/clear
//! lifecycle, snapshot ordering, transactional failures, the `Overlay` port,
//! one-shot mock failures, and caller-supplied per-display containment using
//! `DisplayTopology` geometry from `src/screen.rs`.
//!
//! Limits of this evidence:
//! These tests use no window, renderer, OS display API, DPI query, input
//! injector or focus observer. A pass proves only in-memory model behavior and
//! rectangle arithmetic. It is not evidence of Windows rendering, click-through,
//! non-activation/focus behavior, accessibility, or mixed-DPI placement.
//!
//! Known requirement-to-API gaps (not representable as passing model tests):
//! - No circle/ellipse annotation variant exists (only a rectangular Outline
//!   and a sampled polyline Stroke).
//! - Annotations carry no color, stroke width, font size, text metrics,
//!   arrowhead extents, or readability checks.
//! - There is no visibility/hide state separate from removal, no move/update
//!   operation, and no automatic invalidation when screen content changes.
//! - No cue carries a `DisplayId`, display-ownership policy, coordinate-space
//!   tag or DPI scale. `Overlay::show` has no bounds parameter; only
//!   `OverlayState::show_within` checks a caller-chosen rectangle, and
//!   `MockOverlay` exposes no bounded show at all.
//! - No window, hit-test, z-order, floating-panel, stop-button layout or
//!   accessibility surface exists. `Runtime` only calls `Overlay::clear`
//!   during cleanup; it has no show/replace/remove orchestration.
//!
//! Proposed adapter-level tests for those gaps are listed in the handoff
//! report; mocking them here would not prove the Windows behaviors.

use orbit_desktop::overlay::{
    Annotation, MockOverlay, MockOverlayError, Overlay, OverlayCue, OverlayError, OverlayId,
    OverlayState,
};
use orbit_desktop::screen::{DisplayId, DisplayInfo, DisplayScale, DisplayTopology, Point, Rect};

fn point(x: i32, y: i32) -> Point {
    Point::new(x, y)
}

fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
    Rect::new(x, y, width, height)
}

fn cue(id: u64, annotation: Annotation) -> OverlayCue {
    OverlayCue {
        id: OverlayId(id),
        annotation,
    }
}

fn text_cue(id: u64, at: Point, value: &str) -> OverlayCue {
    cue(
        id,
        Annotation::Text {
            at,
            text: value.to_owned(),
        },
    )
}

fn outline_cue(id: u64, bounds: Rect) -> OverlayCue {
    cue(id, Annotation::Outline { bounds })
}

fn display_info(id: u64, bounds: Rect, is_primary: bool) -> DisplayInfo {
    DisplayInfo {
        id: DisplayId(id),
        bounds,
        work_area: bounds,
        // Display-isolation fixtures intentionally use one scale (96 DPI) so
        // the tests exercise only virtual-screen physical-pixel geometry.
        scale: DisplayScale::DEFAULT,
        is_primary,
    }
}

fn exercise_port<O: Overlay>(overlay: &mut O, cue: &OverlayCue) -> Result<(), O::Error> {
    overlay.show(cue)?;
    overlay.remove(cue.id)?;
    overlay.clear()
}

#[test]
fn all_annotation_kinds_round_trip_through_state_snapshots() {
    let annotations = [
        (
            1,
            Annotation::Text {
                at: point(-20, 40),
                text: "hello".to_owned(),
            },
        ),
        (
            2,
            Annotation::Arrow {
                from: point(-5, -5),
                to: point(5, 5),
            },
        ),
        (
            3,
            Annotation::Outline {
                bounds: rect(-100, -100, 200, 200),
            },
        ),
        (
            4,
            Annotation::Highlight {
                bounds: rect(10, 20, 30, 40),
            },
        ),
        (
            5,
            Annotation::Stroke {
                points: vec![point(0, 0), point(5, 0), point(5, 5)],
            },
        ),
    ];
    let mut state = OverlayState::new();
    let mut expected = Vec::new();

    for (id, annotation) in annotations {
        let sample = cue(id, annotation);
        assert_eq!(sample.validate(), Ok(()), "cue {}", id);
        assert_eq!(state.show(&sample), Ok(()), "show cue {}", id);
        expected.push(sample);
    }

    assert_eq!(state.len(), 5);
    assert!(!state.is_empty());
    for sample in &expected {
        assert!(state.contains(sample.id));
        assert_eq!(state.get(sample.id), Some(&sample.annotation));
    }
    assert_eq!(state.cues(), expected);
}

#[test]
fn text_validation_requires_non_whitespace_and_preserves_original_text() {
    for value in ["", " ", "\t\n", "\u{00a0}", "\u{2003}\u{2003}"] {
        let invalid = Annotation::Text {
            at: point(0, 0),
            text: value.to_owned(),
        };
        assert_eq!(
            invalid.validate(),
            Err(OverlayError::EmptyText),
            "text {:?}",
            value
        );
    }

    let padded = Annotation::Text {
        at: point(1, 2),
        text: "  keep me  ".to_owned(),
    };
    assert_eq!(padded.validate(), Ok(()));

    let mut state = OverlayState::new();
    let sample = cue(1, padded.clone());
    assert_eq!(state.show(&sample), Ok(()));
    assert_eq!(
        state.get(OverlayId(1)),
        Some(&padded),
        "stored text must not be trimmed or rewritten"
    );
}

#[test]
fn arrow_endpoints_must_be_distinct() {
    let zero_length = Annotation::Arrow {
        from: point(3, -7),
        to: point(3, -7),
    };
    assert_eq!(zero_length.validate(), Err(OverlayError::ZeroLengthArrow));

    let adjacent = Annotation::Arrow {
        from: point(3, -7),
        to: point(3, -6),
    };
    assert_eq!(adjacent.validate(), Ok(()));
}

#[test]
fn rectangle_annotations_require_positive_area_and_i32_representable_edges() {
    let empty_annotations = [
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
    for annotation in &empty_annotations {
        assert_eq!(annotation.validate(), Err(OverlayError::EmptyRect));
    }

    let fits_max = Annotation::Outline {
        bounds: rect(i32::MAX - 2, i32::MAX - 2, 2, 2),
    };
    assert_eq!(fits_max.validate(), Ok(()));

    let widest_representable = Annotation::Highlight {
        bounds: rect(i32::MIN, i32::MIN, u32::MAX, u32::MAX),
    };
    assert_eq!(widest_representable.validate(), Ok(()));

    let past_right = Annotation::Outline {
        bounds: rect(i32::MAX, 0, 1, 1),
    };
    assert_eq!(past_right.validate(), Err(OverlayError::BoundsOverflow));

    let past_bottom = Annotation::Highlight {
        bounds: rect(0, i32::MAX, 1, 1),
    };
    assert_eq!(past_bottom.validate(), Err(OverlayError::BoundsOverflow));

    let unsigned_width_overflow = Annotation::Outline {
        bounds: rect(0, 0, u32::MAX, 1),
    };
    assert_eq!(
        unsigned_width_overflow.validate(),
        Err(OverlayError::BoundsOverflow)
    );

    let negative_origin_overflow = Annotation::Highlight {
        bounds: rect(-1, 0, u32::MAX, 1),
    };
    assert_eq!(
        negative_origin_overflow.validate(),
        Err(OverlayError::BoundsOverflow)
    );
}

#[test]
fn stroke_requires_two_points_and_two_distinct_points() {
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

    let moved_at_end = Annotation::Stroke {
        points: vec![point(1, 2), point(1, 2), point(1, 3)],
    };
    assert_eq!(moved_at_end.validate(), Ok(()));

    let retraced = Annotation::Stroke {
        points: vec![point(1, 2), point(4, 2), point(1, 2)],
    };
    assert_eq!(retraced.validate(), Ok(()));
}

#[test]
fn cue_validation_delegates_to_its_annotation() {
    let invalid = text_cue(99, point(0, 0), " ");
    assert_eq!(invalid.validate(), Err(OverlayError::EmptyText));
    assert_eq!(
        invalid.validate_within(rect(0, 0, 100, 100)),
        Err(OverlayError::EmptyText),
        "annotation validation runs before region validation"
    );

    let inside = cue(
        1,
        Annotation::Arrow {
            from: point(0, 0),
            to: point(99, 99),
        },
    );
    assert_eq!(inside.validate(), Ok(()));
    assert_eq!(inside.validate_within(rect(0, 0, 100, 100)), Ok(()));
    assert_eq!(
        inside.validate_within(rect(0, 0, 99, 100)),
        Err(OverlayError::OutOfBounds)
    );
}

#[test]
fn point_annotations_use_half_open_bounds_including_negative_origins() {
    let region = rect(-100, -50, 200, 100);

    for at in [point(-100, -50), point(0, 0), point(99, 49)] {
        let inside = text_cue(1, at, "inside");
        assert_eq!(
            inside.validate_within(region),
            Ok(()),
            "point ({}, {})",
            at.x,
            at.y
        );
    }

    for at in [
        point(100, -50),
        point(-100, 50),
        point(100, 50),
        point(-101, 0),
        point(0, -51),
    ] {
        let outside = text_cue(1, at, "outside");
        assert_eq!(
            outside.validate_within(region),
            Err(OverlayError::OutOfBounds),
            "point ({}, {})",
            at.x,
            at.y
        );
    }
}

#[test]
fn rectangles_must_be_wholly_contained_in_the_supplied_region() {
    let region = rect(0, 0, 100, 100);

    let exact = Annotation::Highlight { bounds: region };
    let inset = Annotation::Outline {
        bounds: rect(90, 90, 10, 10),
    };
    assert_eq!(exact.validate_within(region), Ok(()));
    assert_eq!(inset.validate_within(region), Ok(()));

    let right_overhang = Annotation::Outline {
        bounds: rect(91, 90, 10, 10),
    };
    let bottom_overhang = Annotation::Highlight {
        bounds: rect(0, 91, 10, 10),
    };
    let negative_origin = Annotation::Outline {
        bounds: rect(-1, 0, 10, 10),
    };
    assert_eq!(
        right_overhang.validate_within(region),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(
        bottom_overhang.validate_within(region),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(
        negative_origin.validate_within(region),
        Err(OverlayError::OutOfBounds)
    );
}

#[test]
fn arrows_and_strokes_validate_every_point_in_the_supplied_region() {
    let region = rect(0, 0, 100, 100);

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
    assert_eq!(
        bad_tail.validate_within(region),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(
        bad_head.validate_within(region),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(good_arrow.validate_within(region), Ok(()));

    let bad_last_point = Annotation::Stroke {
        points: vec![point(0, 0), point(50, 50), point(50, 100)],
    };
    let bad_middle_point = Annotation::Stroke {
        points: vec![point(0, 0), point(100, 10), point(99, 99)],
    };
    let good_stroke = Annotation::Stroke {
        points: vec![point(0, 0), point(50, 50), point(99, 99)],
    };
    assert_eq!(
        bad_last_point.validate_within(region),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(
        bad_middle_point.validate_within(region),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(good_stroke.validate_within(region), Ok(()));
}

#[test]
fn validate_within_checks_annotation_then_region_and_avoids_overflow() {
    let invalid_text = Annotation::Text {
        at: point(0, 0),
        text: " ".to_owned(),
    };
    assert_eq!(
        invalid_text.validate_within(rect(0, 0, 0, 0)),
        Err(OverlayError::EmptyText)
    );

    let valid_highlight = Annotation::Highlight {
        bounds: rect(0, 0, 5, 5),
    };
    assert_eq!(
        valid_highlight.validate_within(rect(0, 0, 0, 0)),
        Err(OverlayError::EmptyRect)
    );
    assert_eq!(
        valid_highlight.validate_within(rect(0, 0, 5, 0)),
        Err(OverlayError::EmptyRect)
    );
    assert_eq!(
        valid_highlight.validate_within(rect(i32::MAX, 0, 2, 1)),
        Err(OverlayError::BoundsOverflow)
    );
    assert_eq!(
        valid_highlight.validate_within(rect(0, i32::MAX, 1, 2)),
        Err(OverlayError::BoundsOverflow)
    );
    assert_eq!(
        valid_highlight.validate_within(rect(0, 0, u32::MAX, 1)),
        Err(OverlayError::BoundsOverflow)
    );

    let full_range = rect(i32::MIN, i32::MIN, u32::MAX, u32::MAX);
    let at_min = text_cue(1, point(i32::MIN, i32::MIN), "min");
    let at_max_interior = text_cue(2, point(i32::MAX - 1, i32::MAX - 1), "max");
    let past_right = text_cue(3, point(i32::MAX, 0), "past");
    let past_bottom = text_cue(4, point(0, i32::MAX), "past");
    assert_eq!(at_min.validate_within(full_range), Ok(()));
    assert_eq!(at_max_interior.validate_within(full_range), Ok(()));
    assert_eq!(
        past_right.validate_within(full_range),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(
        past_bottom.validate_within(full_range),
        Err(OverlayError::OutOfBounds)
    );
}

#[test]
fn state_starts_empty_and_snapshots_are_sorted_by_numeric_id() {
    let mut state = OverlayState::new();
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
    assert!(state.cues().is_empty());
    assert_eq!(state.get(OverlayId(1)), None);
    assert!(!state.contains(OverlayId(1)));
    assert_eq!(state, OverlayState::default());

    let highest = outline_cue(u64::MAX, rect(0, 0, 1, 1));
    let middle = text_cue(30, point(5, 6), "middle");
    let zero = text_cue(0, point(0, 0), "zero");
    let low = outline_cue(10, rect(1, 2, 3, 4));

    assert_eq!(state.show(&highest), Ok(()));
    assert_eq!(state.show(&middle), Ok(()));
    assert_eq!(state.show(&zero), Ok(()));
    assert_eq!(state.show(&low), Ok(()));

    assert_eq!(state.len(), 4);
    assert!(!state.is_empty());
    assert_eq!(
        state.cues(),
        vec![zero.clone(), low.clone(), middle.clone(), highest.clone()]
    );
    assert_eq!(state.get(OverlayId(0)), Some(&zero.annotation));
    assert_eq!(state.get(OverlayId(u64::MAX)), Some(&highest.annotation));
    assert!(state.contains(OverlayId(10)));
    assert!(!state.contains(OverlayId(11)));
}

#[test]
fn show_with_same_id_replaces_annotation_without_duplicating() {
    let mut state = OverlayState::new();
    let keep = outline_cue(3, rect(0, 0, 10, 10));
    let original = text_cue(7, point(1, 1), "before");
    let replacement = cue(
        7,
        Annotation::Highlight {
            bounds: rect(10, 20, 30, 40),
        },
    );

    assert_eq!(state.show(&keep), Ok(()));
    assert_eq!(state.show(&original), Ok(()));
    assert_eq!(state.show(&replacement), Ok(()));

    assert_eq!(state.len(), 2);
    assert_eq!(state.get(OverlayId(7)), Some(&replacement.annotation));
    assert_eq!(state.get(OverlayId(3)), Some(&keep.annotation));
    assert_eq!(state.cues(), vec![keep, replacement]);
}

#[test]
fn rejected_show_leaves_state_unchanged() {
    let mut state = OverlayState::new();
    let existing = text_cue(1, point(10, 10), "keep me");
    assert_eq!(state.show(&existing), Ok(()));
    let snapshot = state.clone();

    let invalid_replacement = text_cue(1, point(20, 20), " \t\u{00a0}");
    assert_eq!(
        state.show(&invalid_replacement),
        Err(OverlayError::EmptyText)
    );
    assert_eq!(state, snapshot);
    assert_eq!(state.get(OverlayId(1)), Some(&existing.annotation));

    let invalid_new = cue(
        2,
        Annotation::Arrow {
            from: point(5, 5),
            to: point(5, 5),
        },
    );
    assert_eq!(state.show(&invalid_new), Err(OverlayError::ZeroLengthArrow));
    assert_eq!(state, snapshot);
    assert!(!state.contains(OverlayId(2)));
}

#[test]
fn remove_is_idempotent_and_only_removes_the_named_cue() {
    let mut state = OverlayState::new();
    let one = outline_cue(1, rect(10, 10, 20, 20));
    let two = text_cue(2, point(5, 5), "two");
    let three = cue(
        3,
        Annotation::Stroke {
            points: vec![point(0, 0), point(1, 1)],
        },
    );
    assert_eq!(state.show(&one), Ok(()));
    assert_eq!(state.show(&two), Ok(()));
    assert_eq!(state.show(&three), Ok(()));

    assert_eq!(state.remove(OverlayId(2)), Ok(()));
    assert_eq!(state.len(), 2);
    assert_eq!(state.get(OverlayId(2)), None);
    assert!(!state.contains(OverlayId(2)));
    assert_eq!(state.cues(), vec![one.clone(), three.clone()]);

    assert_eq!(state.remove(OverlayId(2)), Ok(()));
    assert_eq!(state.remove(OverlayId(0)), Ok(()));
    assert_eq!(state.remove(OverlayId(99)), Ok(()));
    assert_eq!(state.cues(), vec![one, three]);
}

#[test]
fn clear_removes_everything_and_state_can_be_reused() {
    let mut state = OverlayState::new();
    assert_eq!(state.show(&outline_cue(1, rect(0, 0, 2, 2))), Ok(()));
    assert_eq!(state.show(&text_cue(2, point(1, 1), "two")), Ok(()));
    assert_eq!(
        state.show(&cue(
            3,
            Annotation::Arrow {
                from: point(0, 0),
                to: point(3, 3),
            },
        )),
        Ok(())
    );

    assert_eq!(state.clear(), Ok(()));
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
    assert!(state.cues().is_empty());
    for id in 1..=3 {
        assert_eq!(state.get(OverlayId(id)), None);
        assert!(!state.contains(OverlayId(id)));
    }
    assert_eq!(state, OverlayState::new());
    assert_eq!(state.clear(), Ok(()));

    let next = text_cue(3, point(4, 5), "again");
    assert_eq!(state.show(&next), Ok(()));
    assert_eq!(state.cues(), vec![next]);
}

#[test]
fn independent_state_instances_do_not_share_storage() {
    let mut first = OverlayState::new();
    let mut second = OverlayState::new();
    let a = text_cue(1, point(1, 1), "first");
    let b = text_cue(2, point(2, 2), "second");

    assert_eq!(first.show(&a), Ok(()));
    assert_eq!(second.show(&b), Ok(()));
    assert_eq!(first.cues(), vec![a.clone()]);
    assert_eq!(second.cues(), vec![b.clone()]);

    assert_eq!(first.remove(OverlayId(2)), Ok(()));
    assert_eq!(second.cues(), vec![b.clone()]);

    assert_eq!(first.clear(), Ok(()));
    assert_eq!(second.cues(), vec![b]);
    assert_eq!(first.get(OverlayId(1)), None);
}

#[test]
fn show_within_is_transactional_and_rejects_outside_cues() {
    let mut state = OverlayState::new();
    let region = rect(0, 0, 100, 100);
    let first = text_cue(1, point(10, 10), "inside");
    assert_eq!(state.show_within(&first, region), Ok(()));

    let outside_new = outline_cue(2, rect(95, 95, 10, 10));
    assert_eq!(
        state.show_within(&outside_new, region),
        Err(OverlayError::OutOfBounds)
    );
    assert!(!state.contains(OverlayId(2)));

    let snapshot = state.clone();
    let outside_replacement = cue(
        1,
        Annotation::Arrow {
            from: point(0, 0),
            to: point(100, 0),
        },
    );
    assert_eq!(
        state.show_within(&outside_replacement, region),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(state, snapshot);
    assert_eq!(state.get(OverlayId(1)), Some(&first.annotation));

    let empty_region = rect(0, 0, 0, 100);
    let other = outline_cue(3, rect(5, 5, 1, 1));
    assert_eq!(
        state.show_within(&other, empty_region),
        Err(OverlayError::EmptyRect)
    );
    assert_eq!(state, snapshot);

    let invalid_cue = text_cue(4, point(200, 200), "   ");
    assert_eq!(
        state.show_within(&invalid_cue, empty_region),
        Err(OverlayError::EmptyText),
        "annotation validation runs before caller region validation"
    );
    assert_eq!(state, snapshot);

    let replacement = cue(
        1,
        Annotation::Highlight {
            bounds: rect(0, 0, 100, 100),
        },
    );
    assert_eq!(state.show_within(&replacement, region), Ok(()));
    assert_eq!(state.cues(), vec![replacement]);
}

#[test]
fn both_state_and_mock_implement_the_overlay_port_generically() {
    let sample = outline_cue(5, rect(0, 0, 10, 10));

    let mut state = OverlayState::new();
    let state_result: Result<(), OverlayError> = exercise_port(&mut state, &sample);
    assert_eq!(state_result, Ok(()));
    assert!(state.is_empty());

    let mut mock = MockOverlay::new();
    let mock_result: Result<(), MockOverlayError> = exercise_port(&mut mock, &sample);
    assert_eq!(mock_result, Ok(()));
    assert!(mock.is_empty());

    let mut state = OverlayState::new();
    assert_eq!(Overlay::show(&mut state, &sample), Ok(()));
    assert_eq!(state.len(), 1);
    assert_eq!(Overlay::remove(&mut state, sample.id), Ok(()));
    assert!(state.is_empty());
    assert_eq!(Overlay::clear(&mut state), Ok(()));

    let mut mock = MockOverlay::new();
    assert_eq!(Overlay::show(&mut mock, &sample), Ok(()));
    assert_eq!(mock.len(), 1);
    assert_eq!(Overlay::remove(&mut mock, sample.id), Ok(()));
    assert!(mock.is_empty());
    assert_eq!(Overlay::clear(&mut mock), Ok(()));
}

#[test]
fn mock_matches_state_lifecycle_semantics() {
    let mut mock = MockOverlay::new();
    let mut state = OverlayState::new();
    assert!(mock.is_empty());
    assert_eq!(mock.len(), 0);
    assert!(mock.cues().is_empty());
    assert_eq!(mock.get(OverlayId(7)), None);
    assert_eq!(mock, MockOverlay::default());

    let first = outline_cue(7, rect(0, 0, 4, 4));
    assert_eq!(mock.show(&first), Ok(()));
    assert_eq!(state.show(&first), Ok(()));
    assert_eq!(mock.cues(), state.cues());
    assert!(mock.contains(OverlayId(7)));

    let replacement = cue(
        7,
        Annotation::Stroke {
            points: vec![point(0, 0), point(10, 10)],
        },
    );
    assert_eq!(mock.show(&replacement), Ok(()));
    assert_eq!(state.show(&replacement), Ok(()));
    assert_eq!(mock.len(), 1);
    assert_eq!(mock.get(OverlayId(7)), Some(&replacement.annotation));
    assert_eq!(mock.cues(), vec![replacement.clone()]);
    assert_eq!(mock.cues(), state.cues());

    let invalid = text_cue(8, point(0, 0), " ");
    assert_eq!(
        mock.show(&invalid),
        Err(MockOverlayError::Invalid(OverlayError::EmptyText))
    );
    assert_eq!(mock.len(), 1);
    assert!(!mock.contains(OverlayId(8)));

    let second = outline_cue(20, rect(2, 2, 3, 3));
    assert_eq!(mock.show(&second), Ok(()));
    assert_eq!(state.show(&second), Ok(()));
    assert_eq!(mock.len(), 2);
    assert!(mock.contains(OverlayId(20)));
    assert_eq!(mock.cues(), state.cues());

    assert_eq!(mock.remove(OverlayId(7)), Ok(()));
    assert_eq!(state.remove(OverlayId(7)), Ok(()));
    assert_eq!(mock.cues(), state.cues());
    assert_eq!(mock.remove(OverlayId(7)), Ok(()));
    assert_eq!(mock.remove(OverlayId(555)), Ok(()));
    assert_eq!(state.remove(OverlayId(555)), Ok(()));
    assert_eq!(mock.cues(), state.cues());

    assert_eq!(mock.clear(), Ok(()));
    assert_eq!(state.clear(), Ok(()));
    assert!(mock.is_empty());
    assert_eq!(mock.len(), 0);
    assert_eq!(mock.cues(), state.cues());
    assert_eq!(mock, MockOverlay::default());
}

#[test]
fn mock_failure_injection_is_targeted_one_shot_and_non_mutating() {
    let mut mock = MockOverlay::new();
    let first = outline_cue(1, rect(0, 0, 10, 10));
    let second = outline_cue(2, rect(2, 2, 4, 4));
    let third = outline_cue(3, rect(3, 3, 4, 4));
    assert_eq!(mock.show(&first), Ok(()));
    let before = mock.clone();

    mock.fail_next_show();
    assert_eq!(mock.show(&second), Err(MockOverlayError::Unavailable));
    assert_eq!(
        mock, before,
        "failed show must consume its failure and leave stored cues untouched"
    );
    assert_eq!(mock.show(&second), Ok(()));

    mock.fail_next_remove();
    assert_eq!(
        mock.show(&third),
        Ok(()),
        "a show must not consume a remove failure"
    );
    assert_eq!(
        mock.remove(OverlayId(1)),
        Err(MockOverlayError::Unavailable)
    );
    assert_eq!(
        mock.cues(),
        vec![first.clone(), second.clone(), third.clone()]
    );
    assert_eq!(mock.remove(OverlayId(1)), Ok(()));
    assert_eq!(mock.cues(), vec![second.clone(), third.clone()]);

    mock.fail_next_clear();
    assert_eq!(mock.remove(OverlayId(2)), Ok(()));
    assert_eq!(mock.show(&first), Ok(()));
    assert_eq!(mock.clear(), Err(MockOverlayError::Unavailable));
    assert_eq!(mock.cues(), vec![first.clone(), third.clone()]);
    assert_eq!(mock.clear(), Ok(()));
    assert!(mock.is_empty());
    assert_eq!(mock, MockOverlay::default());

    let mut replaced = MockOverlay::new();
    replaced.fail_next_show();
    replaced.fail_next_remove();
    assert_eq!(replaced.show(&first), Ok(()));
    assert_eq!(
        replaced.remove(OverlayId(1)),
        Err(MockOverlayError::Unavailable)
    );
    assert_eq!(replaced.cues(), vec![first]);
    assert_eq!(replaced.remove(OverlayId(1)), Ok(()));
    assert!(replaced.is_empty());

    let mut ordering = MockOverlay::new();
    ordering.fail_next_show();
    assert_eq!(
        ordering.show(&text_cue(9, point(0, 0), " ")),
        Err(MockOverlayError::Unavailable)
    );
    assert_eq!(
        ordering.show(&text_cue(9, point(0, 0), " ")),
        Err(MockOverlayError::Invalid(OverlayError::EmptyText))
    );
    assert!(ordering.is_empty());
}

#[test]
fn caller_supplied_display_regions_separate_point_cues_by_display_geometry() {
    // Display 2 is to the left of primary display 1, so its virtual-screen
    // physical-pixel origin is negative and its right edge at x = 0 is
    // exclusive; the topology's half-open geometry must agree with
    // `OverlayState::show_within` when the caller supplies that display region.
    let topology = DisplayTopology::new(vec![
        display_info(2, rect(-1024, 0, 1024, 768), false),
        display_info(1, rect(0, 0, 800, 600), true),
    ])
    .expect("two touching displays form a valid topology");
    assert_eq!(topology.displays().len(), 2);
    assert_eq!(topology.primary().id, DisplayId(1));
    let primary = topology.display(DisplayId(1)).expect("primary display");
    let secondary = topology.display(DisplayId(2)).expect("secondary display");
    assert_eq!(primary.bounds, rect(0, 0, 800, 600));
    assert_eq!(secondary.bounds, rect(-1024, 0, 1024, 768));

    let mut state = OverlayState::new();
    let on_primary = text_cue(10, point(10, 10), "primary");
    assert_eq!(state.show_within(&on_primary, primary.bounds), Ok(()));
    let snapshot = state.clone();
    assert_eq!(
        state.show_within(&cue(11, on_primary.annotation.clone()), secondary.bounds),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(state, snapshot);
    assert!(!state.contains(OverlayId(11)));

    let on_secondary = text_cue(12, point(-10, 700), "secondary");
    assert_eq!(state.show_within(&on_secondary, secondary.bounds), Ok(()));
    assert_eq!(
        state.show_within(&cue(13, on_secondary.annotation.clone()), primary.bounds),
        Err(OverlayError::OutOfBounds)
    );
    assert!(!state.contains(OverlayId(13)));

    let touching_point = point(0, 10);
    assert_eq!(
        topology
            .display_at(touching_point)
            .map(|display| display.id),
        Some(DisplayId(1))
    );
    let left_of_touch = point(-1, 10);
    assert_eq!(
        topology.display_at(left_of_touch).map(|display| display.id),
        Some(DisplayId(2))
    );

    let edge_cue = text_cue(20, touching_point, "on the shared edge");
    assert_eq!(state.show_within(&edge_cue, primary.bounds), Ok(()));
    assert_eq!(
        state.show_within(&cue(21, edge_cue.annotation.clone()), secondary.bounds),
        Err(OverlayError::OutOfBounds)
    );
    assert!(!state.contains(OverlayId(21)));

    let outside_both = text_cue(22, point(900, 700), "outside both displays");
    assert_eq!(topology.display_at(point(900, 700)), None);
    assert_eq!(
        state.show_within(&outside_both, primary.bounds),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(
        state.show_within(&outside_both, secondary.bounds),
        Err(OverlayError::OutOfBounds)
    );
    assert!(!state.contains(OverlayId(22)));
}

#[test]
fn gaps_and_cross_display_rectangles_fail_per_display_containment() {
    let topology = DisplayTopology::new(vec![
        display_info(1, rect(0, 0, 800, 600), true),
        display_info(2, rect(1000, 0, 800, 600), false),
    ])
    .expect("displays separated by a gap form a valid topology");
    let left = topology.display(DisplayId(1)).expect("left display").bounds;
    let right = topology
        .display(DisplayId(2))
        .expect("right display")
        .bounds;
    let mut state = OverlayState::new();

    let in_gap = text_cue(30, point(900, 100), "in the display gap");
    assert_eq!(topology.display_at(point(900, 100)), None);
    assert_eq!(
        topology.display_containing_rect(rect(890, 90, 20, 20)),
        None
    );
    assert_eq!(
        state.show_within(&in_gap, left),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(
        state.show_within(&in_gap, right),
        Err(OverlayError::OutOfBounds)
    );
    assert!(state.is_empty());

    let last_pixel_rect = rect(790, 590, 10, 10);
    let anchored_rect = outline_cue(31, last_pixel_rect);
    assert_eq!(
        topology
            .display_containing_rect(last_pixel_rect)
            .map(|display| display.id),
        Some(DisplayId(1))
    );
    assert_eq!(state.show_within(&anchored_rect, left), Ok(()));
    assert_eq!(
        state.show_within(&cue(32, anchored_rect.annotation.clone()), right),
        Err(OverlayError::OutOfBounds)
    );

    let spilling_over_left = rect(790, 100, 30, 30);
    let spilling = outline_cue(33, spilling_over_left);
    assert_eq!(topology.display_containing_rect(spilling_over_left), None);
    assert_eq!(
        state.show_within(&spilling, left),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(
        state.show_within(&spilling, right),
        Err(OverlayError::OutOfBounds)
    );
    assert!(!state.contains(OverlayId(33)));

    let touching = DisplayTopology::new(vec![
        display_info(1, rect(0, 0, 800, 600), true),
        display_info(2, rect(800, 0, 800, 600), false),
    ])
    .expect("touching displays form a valid topology");
    let touching_bounds = rect(790, 100, 20, 20);
    let spanning = outline_cue(40, touching_bounds);
    assert_eq!(touching.display_containing_rect(touching_bounds), None);
    let left_touching = touching.display(DisplayId(1)).expect("display 1").bounds;
    let right_touching = touching.display(DisplayId(2)).expect("display 2").bounds;
    assert_eq!(
        state.show_within(&spanning, left_touching),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(
        state.show_within(&spanning, right_touching),
        Err(OverlayError::OutOfBounds)
    );
    assert!(!state.contains(OverlayId(40)));
    assert_eq!(state.cues(), vec![anchored_rect]);
}

#[test]
fn characterization_unbounded_port_show_accepts_a_cue_outside_every_display() {
    // Characterization of the current contract boundary, not desired display
    // isolation: the unbounded `show` entry points have no display/bounds
    // argument and accept a gap point. Only callers that opt into
    // `OverlayState::show_within` get per-display containment, and `MockOverlay`
    // has no bounded-show method.
    let topology = DisplayTopology::new(vec![
        display_info(1, rect(0, 0, 800, 600), true),
        display_info(2, rect(1000, 0, 800, 600), false),
    ])
    .expect("gapped display topology is valid");
    let regions: Vec<Rect> = topology
        .displays()
        .iter()
        .map(|display| display.bounds)
        .collect();
    let gap_cue = text_cue(50, point(900, 100), "not on any display");
    assert_eq!(topology.display_at(point(900, 100)), None);

    let mut state = OverlayState::new();
    assert_eq!(
        state.show_within(&gap_cue, regions[0]),
        Err(OverlayError::OutOfBounds)
    );
    assert_eq!(
        state.show_within(&gap_cue, regions[1]),
        Err(OverlayError::OutOfBounds)
    );
    assert!(state.is_empty());

    assert_eq!(state.show(&gap_cue), Ok(()));
    assert_eq!(state.get(OverlayId(50)), Some(&gap_cue.annotation));

    let mut mock = MockOverlay::new();
    assert_eq!(Overlay::show(&mut mock, &gap_cue), Ok(()));
    assert_eq!(mock.cues(), vec![gap_cue]);
}
