//! Screen observation contracts, display metadata, and coordinate geometry.
//!
//! This module contains platform-neutral validation and arithmetic for
//! virtual-screen physical pixels, display-local physical pixels, and local
//! device-independent pixels (DIPs). It does not call Windows APIs, enumerate
//! real displays, query DPI, capture pixels, or encode images.
//!
//! [`MockDisplayProvider`] and [`MockScreenObserver`] are deterministic test
//! doubles only. A real Windows backend still has to implement the ports and
//! be validated on real hardware.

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
/// Coordinate mapping for mixed-DPI and multi-display setups is provided by
/// [`DisplayInfo`] and [`DisplayTopology`]. A region's `bounds` are in its
/// display's local physical-pixel coordinates, with `(0, 0)` at that display's
/// top-left corner.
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

impl Point {
    /// Creates a point from signed screen coordinates.
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

impl Rect {
    /// Creates a rectangle from its top-left corner and pixel dimensions.
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Returns `true` when either dimension is zero.
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Tests a point using half-open bounds.
    ///
    /// The left and top edges are included; the right and bottom edges are
    /// excluded, so a display's right edge belongs to the next display rather
    /// than to both.
    pub fn contains(self, point: Point) -> bool {
        let px = i64::from(point.x);
        let py = i64::from(point.y);
        let left = i64::from(self.x);
        let top = i64::from(self.y);
        px >= left
            && py >= top
            && px < left + i64::from(self.width)
            && py < top + i64::from(self.height)
    }

    /// Returns `true` when every edge of `other` lies within this rectangle.
    ///
    /// Arithmetic is performed in `i64`, so oversized rectangles do not wrap.
    pub fn contains_rect(self, other: Rect) -> bool {
        let self_left = i64::from(self.x);
        let self_top = i64::from(self.y);
        let self_right = self_left + i64::from(self.width);
        let self_bottom = self_top + i64::from(self.height);
        let other_left = i64::from(other.x);
        let other_top = i64::from(other.y);
        let other_right = other_left + i64::from(other.width);
        let other_bottom = other_top + i64::from(other.height);

        other_left >= self_left
            && other_top >= self_top
            && other_right <= self_right
            && other_bottom <= self_bottom
    }

    /// Returns `true` when two non-empty rectangles share at least one pixel.
    ///
    /// Rectangles that only touch at an edge or corner do not intersect.
    pub fn intersects(self, other: Rect) -> bool {
        if self.is_empty() || other.is_empty() {
            return false;
        }

        let self_left = i64::from(self.x);
        let self_top = i64::from(self.y);
        let self_right = self_left + i64::from(self.width);
        let self_bottom = self_top + i64::from(self.height);
        let other_left = i64::from(other.x);
        let other_top = i64::from(other.y);
        let other_right = other_left + i64::from(other.width);
        let other_bottom = other_top + i64::from(other.height);

        self_left < other_right
            && other_left < self_right
            && self_top < other_bottom
            && other_top < self_bottom
    }
}

fn round_div_half_away_from_zero(numerator: i128, denominator: i128) -> i128 {
    debug_assert!(denominator > 0);
    if numerator >= 0 {
        (numerator + denominator / 2) / denominator
    } else {
        -((-numerator + denominator / 2) / denominator)
    }
}

fn rect_edges(rect: Rect) -> (i128, i128, i128, i128) {
    let left = i128::from(rect.x);
    let top = i128::from(rect.y);
    (
        left,
        top,
        left + i128::from(rect.width),
        top + i128::from(rect.height),
    )
}

/// Builds a `Rect` only when all four edges fit in `i32`.
///
/// `Rect` stores a signed origin and unsigned dimensions, so validating only
/// the origin and dimensions would accept a rectangle whose right or bottom
/// edge lies beyond `i32::MAX`. Inverted edges are rejected; zero-sized
/// rectangles remain representable.
fn rect_from_edges(left: i128, top: i128, right: i128, bottom: i128) -> Option<Rect> {
    if right < left || bottom < top {
        return None;
    }

    let x = i32::try_from(left).ok()?;
    let y = i32::try_from(top).ok()?;
    i32::try_from(right).ok()?;
    i32::try_from(bottom).ok()?;
    let width = u32::try_from(right - left).ok()?;
    let height = u32::try_from(bottom - top).ok()?;
    Some(Rect {
        x,
        y,
        width,
        height,
    })
}

fn rect_edges_fit_i32(rect: Rect) -> bool {
    let (left, top, right, bottom) = rect_edges(rect);
    left >= i128::from(i32::MIN)
        && top >= i128::from(i32::MIN)
        && right <= i128::from(i32::MAX)
        && bottom <= i128::from(i32::MAX)
}

/// Effective display scaling expressed as an integral DPI value.
///
/// Windows reports DPI relative to 96 DPI at 100% scale: 120 DPI is 125% and
/// 144 DPI is 150%. This type stores the scale without querying the operating
/// system. All DIP conversions are local to a display whose origin is `(0, 0)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DisplayScale {
    dpi: u32,
}

impl DisplayScale {
    /// DPI value corresponding to 100% scaling.
    pub const BASE_DPI: u32 = 96;

    /// 100% scaling (96 DPI).
    pub const DEFAULT: Self = Self {
        dpi: Self::BASE_DPI,
    };

    /// Creates a scale from a non-zero effective DPI value.
    pub const fn from_dpi(dpi: u32) -> Option<Self> {
        if dpi == 0 {
            None
        } else {
            Some(Self { dpi })
        }
    }

    /// Creates a scale from a whole percentage, rounded to the nearest DPI.
    ///
    /// For example, 125% maps to 120 DPI and 150% maps to 144 DPI. Returns
    /// `None` for zero percent. Prefer [`DisplayScale::from_dpi`] when the
    /// exact DPI reported by the platform is available.
    pub fn from_percent(percent: u32) -> Option<Self> {
        if percent == 0 {
            return None;
        }

        let rounded = (u64::from(percent) * u64::from(Self::BASE_DPI) + 50) / 100;
        Self::from_dpi(u32::try_from(rounded).ok()?)
    }

    /// Returns the effective DPI value.
    pub const fn dpi(self) -> u32 {
        self.dpi
    }

    /// Returns this scale as a percentage, which may be fractional.
    pub fn percent(self) -> f64 {
        f64::from(self.dpi) * 100.0 / f64::from(Self::BASE_DPI)
    }

    /// Converts one local DIP coordinate to a local physical pixel coordinate.
    ///
    /// The result is rounded to the nearest integer, with exact halves rounded
    /// away from zero. Returns `None` when the result does not fit in `i32`.
    pub fn dip_to_pixels(self, dip: i32) -> Option<i32> {
        let numerator = i128::from(dip) * i128::from(self.dpi);
        let rounded = round_div_half_away_from_zero(numerator, i128::from(Self::BASE_DPI));
        i32::try_from(rounded).ok()
    }

    /// Converts one local physical pixel coordinate to a local DIP coordinate.
    ///
    /// Rounding follows [`DisplayScale::dip_to_pixels`]. Converting a value
    /// there and back is not guaranteed to be lossless because both directions
    /// quantize to whole units. Returns `None` when the result does not fit in
    /// `i32`.
    pub fn pixels_to_dip(self, pixels: i32) -> Option<i32> {
        let numerator = i128::from(pixels) * i128::from(Self::BASE_DPI);
        let rounded = round_div_half_away_from_zero(numerator, i128::from(self.dpi));
        i32::try_from(rounded).ok()
    }

    /// Converts a rectangle in local DIPs to local physical pixels.
    ///
    /// Each of the four edges is scaled and rounded independently. This keeps
    /// the right and bottom edges aligned with their scaled positions, but a
    /// very thin rectangle can collapse to zero width or height at low scales.
    /// Returns `None` if an edge does not fit in the destination coordinate
    /// range.
    pub fn dip_rect_to_pixel_rect(self, rect: Rect) -> Option<Rect> {
        let (left, top, right, bottom) = rect_edges(rect);
        let dpi = i128::from(self.dpi);
        let base = i128::from(Self::BASE_DPI);
        rect_from_edges(
            round_div_half_away_from_zero(left * dpi, base),
            round_div_half_away_from_zero(top * dpi, base),
            round_div_half_away_from_zero(right * dpi, base),
            round_div_half_away_from_zero(bottom * dpi, base),
        )
    }

    /// Converts a rectangle in local physical pixels to local DIPs.
    ///
    /// Each of the four edges is scaled and rounded independently. See
    /// [`DisplayScale::dip_rect_to_pixel_rect`] for rounding and collapse
    /// caveats.
    pub fn pixel_rect_to_dip_rect(self, rect: Rect) -> Option<Rect> {
        let (left, top, right, bottom) = rect_edges(rect);
        let dpi = i128::from(self.dpi);
        let base = i128::from(Self::BASE_DPI);
        rect_from_edges(
            round_div_half_away_from_zero(left * base, dpi),
            round_div_half_away_from_zero(top * base, dpi),
            round_div_half_away_from_zero(right * base, dpi),
            round_div_half_away_from_zero(bottom * base, dpi),
        )
    }
}

impl Default for DisplayScale {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Validated metadata for one display.
///
/// `bounds` and `work_area` are in the virtual-screen physical-pixel space, so
/// a display to the left of or above the primary display has negative
/// coordinates. `work_area` is the part available to ordinary application
/// windows and excludes reserved areas such as the taskbar.
///
/// Constructing this value does not validate it. Pass displays through
/// [`DisplayTopology::new`] before relying on their geometry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayInfo {
    /// Stable identifier assigned by the display provider.
    pub id: DisplayId,
    /// Full display bounds in virtual-screen physical pixels.
    pub bounds: Rect,
    /// Usable application area in virtual-screen physical pixels.
    pub work_area: Rect,
    /// Effective scaling between local DIPs and physical pixels.
    pub scale: DisplayScale,
    /// Whether Windows designates this display as the primary display.
    pub is_primary: bool,
}

impl DisplayInfo {
    /// Translates a display-local physical-pixel point into virtual-screen pixels.
    ///
    /// The point is not required to lie inside the display. Returns `None` on
    /// signed 32-bit overflow.
    pub fn local_to_virtual(&self, local_pixels: Point) -> Option<Point> {
        Some(Point {
            x: self.bounds.x.checked_add(local_pixels.x)?,
            y: self.bounds.y.checked_add(local_pixels.y)?,
        })
    }

    /// Translates a virtual-screen physical-pixel point into display-local pixels.
    ///
    /// The point is not required to lie inside the display. Returns `None` on
    /// signed 32-bit overflow.
    pub fn virtual_to_local(&self, virtual_pixels: Point) -> Option<Point> {
        Some(Point {
            x: virtual_pixels.x.checked_sub(self.bounds.x)?,
            y: virtual_pixels.y.checked_sub(self.bounds.y)?,
        })
    }

    /// Translates a display-local physical-pixel rectangle into virtual-screen pixels.
    ///
    /// Returns `None` if either endpoint does not fit in `i32`.
    pub fn local_rect_to_virtual(&self, local_pixels: Rect) -> Option<Rect> {
        let (left, top, right, bottom) = rect_edges(local_pixels);
        let origin_x = i128::from(self.bounds.x);
        let origin_y = i128::from(self.bounds.y);
        rect_from_edges(
            left + origin_x,
            top + origin_y,
            right + origin_x,
            bottom + origin_y,
        )
    }

    /// Translates a virtual-screen physical-pixel rectangle into display-local pixels.
    ///
    /// Returns `None` if either endpoint does not fit in `i32`.
    pub fn virtual_rect_to_local(&self, virtual_pixels: Rect) -> Option<Rect> {
        let (left, top, right, bottom) = rect_edges(virtual_pixels);
        let origin_x = i128::from(self.bounds.x);
        let origin_y = i128::from(self.bounds.y);
        rect_from_edges(
            left - origin_x,
            top - origin_y,
            right - origin_x,
            bottom - origin_y,
        )
    }

    /// Converts a display-local DIP point directly to virtual-screen physical pixels.
    ///
    /// The DIP origin is this display's top-left corner. Rounding follows
    /// [`DisplayScale::dip_to_pixels`].
    pub fn local_dip_to_virtual(&self, local_dip: Point) -> Option<Point> {
        let local_pixels = Point::new(
            self.scale.dip_to_pixels(local_dip.x)?,
            self.scale.dip_to_pixels(local_dip.y)?,
        );
        self.local_to_virtual(local_pixels)
    }

    /// Converts a virtual-screen physical-pixel point to display-local DIPs.
    ///
    /// Rounding follows [`DisplayScale::pixels_to_dip`]; the result is relative
    /// to this display's top-left corner and is not guaranteed to round-trip
    /// losslessly.
    pub fn virtual_to_local_dip(&self, virtual_pixels: Point) -> Option<Point> {
        let local_pixels = self.virtual_to_local(virtual_pixels)?;
        Some(Point::new(
            self.scale.pixels_to_dip(local_pixels.x)?,
            self.scale.pixels_to_dip(local_pixels.y)?,
        ))
    }

    /// Converts a display-local DIP rectangle directly to virtual-screen physical pixels.
    ///
    /// Rectangle edges are scaled and rounded independently as described in
    /// [`DisplayScale::dip_rect_to_pixel_rect`]. Returns `None` if an endpoint
    /// does not fit in `i32`.
    pub fn local_dip_rect_to_virtual(&self, local_dip: Rect) -> Option<Rect> {
        let local_pixels = self.scale.dip_rect_to_pixel_rect(local_dip)?;
        self.local_rect_to_virtual(local_pixels)
    }

    /// Converts a virtual-screen physical-pixel rectangle to display-local DIPs.
    ///
    /// Rectangle edges are scaled and rounded independently as described in
    /// [`DisplayScale::pixel_rect_to_dip_rect`]. Returns `None` if an endpoint
    /// does not fit in `i32`.
    pub fn virtual_rect_to_local_dip(&self, virtual_pixels: Rect) -> Option<Rect> {
        let local_pixels = self.virtual_rect_to_local(virtual_pixels)?;
        self.scale.pixel_rect_to_dip_rect(local_pixels)
    }
}

/// Reason a set of display descriptors cannot form a validated topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TopologyError {
    /// No displays were supplied.
    Empty,
    /// Two displays use the same identifier.
    DuplicateDisplay(DisplayId),
    /// Display bounds are empty or their right/bottom edge exceeds `i32`.
    InvalidBounds(DisplayId),
    /// Work-area bounds are empty or their right/bottom edge exceeds `i32`.
    InvalidWorkArea(DisplayId),
    /// The work area is not fully contained in the display bounds.
    WorkAreaOutsideDisplay(DisplayId),
    /// Two display rectangles share at least one pixel.
    OverlappingDisplays {
        /// Display with the lower identifier.
        first: DisplayId,
        /// Display with the higher identifier.
        second: DisplayId,
    },
    /// No display is marked as primary.
    MissingPrimary,
    /// More than one display is marked as primary.
    MultiplePrimaries {
        /// First primary encountered in identifier order.
        first: DisplayId,
        /// Second primary encountered in identifier order.
        second: DisplayId,
    },
}

/// A validated snapshot of all displays visible to a provider.
///
/// Displays must have unique identifiers, non-empty bounds, non-empty work
/// areas inside those bounds, and exactly one primary display. Displays may be
/// separated by gaps but must not overlap. Overlapping clone/duplicate-desktop
/// outputs are deliberately rejected because a single virtual-screen point
/// would otherwise resolve ambiguously. Displays are stored in identifier
/// order for deterministic iteration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayTopology {
    displays: Vec<DisplayInfo>,
    primary: DisplayId,
}

impl DisplayTopology {
    /// Validates display descriptors and builds an immutable snapshot.
    pub fn new(mut displays: Vec<DisplayInfo>) -> Result<Self, TopologyError> {
        if displays.is_empty() {
            return Err(TopologyError::Empty);
        }

        displays.sort_by_key(|display| display.id);
        let mut primary = None;

        for (index, display) in displays.iter().enumerate() {
            let id = display.id;

            if index > 0 && displays[index - 1].id == id {
                return Err(TopologyError::DuplicateDisplay(id));
            }
            if display.bounds.is_empty() || !rect_edges_fit_i32(display.bounds) {
                return Err(TopologyError::InvalidBounds(id));
            }
            if display.work_area.is_empty() || !rect_edges_fit_i32(display.work_area) {
                return Err(TopologyError::InvalidWorkArea(id));
            }
            if !display.bounds.contains_rect(display.work_area) {
                return Err(TopologyError::WorkAreaOutsideDisplay(id));
            }

            for previous in &displays[..index] {
                if previous.bounds.intersects(display.bounds) {
                    return Err(TopologyError::OverlappingDisplays {
                        first: previous.id,
                        second: id,
                    });
                }
            }

            if display.is_primary {
                if let Some(first) = primary {
                    return Err(TopologyError::MultiplePrimaries { first, second: id });
                }
                primary = Some(id);
            }
        }

        let primary = primary.ok_or(TopologyError::MissingPrimary)?;
        Ok(Self { displays, primary })
    }

    /// Returns all displays ordered by [`DisplayId`].
    pub fn displays(&self) -> &[DisplayInfo] {
        &self.displays
    }

    /// Looks up one display by identifier.
    pub fn display(&self, id: DisplayId) -> Option<&DisplayInfo> {
        let index = self
            .displays
            .binary_search_by_key(&id, |display| display.id)
            .ok()?;
        self.displays.get(index)
    }

    /// Returns the unique primary display.
    pub fn primary(&self) -> &DisplayInfo {
        self.display(self.primary)
            .expect("validated display topology always contains its primary display")
    }

    /// Finds the display containing a virtual-screen physical-pixel point.
    ///
    /// Membership uses half-open bounds. A point in a gap between displays, or
    /// on the outer right/bottom edge of a display, returns `None`.
    pub fn display_at(&self, virtual_pixels: Point) -> Option<&DisplayInfo> {
        self.displays
            .iter()
            .find(|display| display.bounds.contains(virtual_pixels))
    }

    /// Finds the display that fully contains a non-empty virtual-screen rectangle.
    ///
    /// Returns `None` for an empty rectangle or for a rectangle crossing a
    /// display boundary.
    pub fn display_containing_rect(&self, virtual_pixels: Rect) -> Option<&DisplayInfo> {
        if virtual_pixels.is_empty() {
            return None;
        }
        self.displays
            .iter()
            .find(|display| display.bounds.contains_rect(virtual_pixels))
    }

    /// Resolves a display or display-region capture target to physical pixels.
    ///
    /// A region is interpreted in display-local physical pixels, so `(0, 0)` is
    /// the display's top-left corner. The result includes both the local
    /// rectangle and its translated virtual-screen rectangle.
    ///
    /// Window targets cannot be resolved from display metadata alone and
    /// return [`CaptureTargetError::WindowGeometryUnavailable`].
    pub fn resolve_capture_target(
        &self,
        target: &CaptureTarget,
    ) -> Result<ResolvedDisplayCapture, CaptureTargetError> {
        match *target {
            CaptureTarget::Display(id) => {
                let display = self
                    .display(id)
                    .ok_or(CaptureTargetError::UnknownDisplay(id))?;
                Ok(ResolvedDisplayCapture {
                    display: id,
                    scale: display.scale,
                    local_pixels: Rect::new(0, 0, display.bounds.width, display.bounds.height),
                    virtual_pixels: display.bounds,
                })
            }
            CaptureTarget::Region {
                display: id,
                bounds,
            } => {
                let display = self
                    .display(id)
                    .ok_or(CaptureTargetError::UnknownDisplay(id))?;
                if bounds.is_empty() {
                    return Err(CaptureTargetError::EmptyRegion { display: id });
                }

                let display_local = Rect::new(0, 0, display.bounds.width, display.bounds.height);
                if !display_local.contains_rect(bounds) {
                    return Err(CaptureTargetError::RegionOutsideDisplay {
                        display: id,
                        bounds,
                    });
                }

                let virtual_pixels = display.local_rect_to_virtual(bounds).ok_or(
                    CaptureTargetError::RegionOutsideDisplay {
                        display: id,
                        bounds,
                    },
                )?;
                Ok(ResolvedDisplayCapture {
                    display: id,
                    scale: display.scale,
                    local_pixels: bounds,
                    virtual_pixels,
                })
            }
            CaptureTarget::Window(id) => Err(CaptureTargetError::WindowGeometryUnavailable(id)),
        }
    }
}

/// A display capture area resolved into physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedDisplayCapture {
    /// Display that owns the capture area.
    pub display: DisplayId,
    /// Effective scale of that display.
    pub scale: DisplayScale,
    /// Area in display-local physical pixels.
    pub local_pixels: Rect,
    /// The same area translated into virtual-screen physical pixels.
    pub virtual_pixels: Rect,
}

/// Reason a capture target cannot be resolved from display metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureTargetError {
    /// The target names a display absent from the topology.
    UnknownDisplay(DisplayId),
    /// A region has zero width or zero height.
    EmptyRegion {
        /// Display named by the region.
        display: DisplayId,
    },
    /// A region extends outside its display's local physical-pixel bounds.
    RegionOutsideDisplay {
        /// Display named by the region.
        display: DisplayId,
        /// Rejected region bounds.
        bounds: Rect,
    },
    /// Display metadata alone cannot determine a top-level window's geometry.
    WindowGeometryUnavailable(WindowId),
}

/// Port for obtaining a validated snapshot of the current displays.
///
/// No Windows implementation is supplied. A future platform adapter must query
/// the operating system with the required DPI-awareness context and convert
/// failures into its own error type. The mock provider in this module is only
/// for deterministic offline tests.
pub trait DisplayProvider {
    /// Adapter-specific failure type.
    type Error;

    /// Returns the provider's current validated display topology.
    fn display_topology(&mut self) -> Result<DisplayTopology, Self::Error>;
}

/// Deterministic in-memory [`DisplayProvider`] for tests and fixtures.
///
/// It never queries Windows. Construction validates the fixture with
/// [`DisplayTopology::new`], and each call returns an independent snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockDisplayProvider {
    topology: DisplayTopology,
}

impl MockDisplayProvider {
    /// Validates fixture displays and creates a provider for them.
    pub fn new(displays: Vec<DisplayInfo>) -> Result<Self, TopologyError> {
        Ok(Self {
            topology: DisplayTopology::new(displays)?,
        })
    }

    /// Creates a provider from an already validated topology.
    pub fn from_topology(topology: DisplayTopology) -> Self {
        Self { topology }
    }

    /// Borrows the configured fixture topology.
    pub fn topology(&self) -> &DisplayTopology {
        &self.topology
    }
}

impl DisplayProvider for MockDisplayProvider {
    type Error = std::convert::Infallible;

    fn display_topology(&mut self) -> Result<DisplayTopology, Self::Error> {
        Ok(self.topology.clone())
    }
}

/// Sentinel media type used by [`MockScreenObserver`] for metadata-only frames.
pub const MOCK_SCREEN_MEDIA_TYPE: &str = "application/vnd.orbit.mock";

/// Deterministic, non-capturing [`ScreenObserver`] for tests and fixtures.
///
/// Display and region targets produce frames containing only the resolved
/// dimensions, an empty byte buffer, and [`MOCK_SCREEN_MEDIA_TYPE`]. They are
/// placeholders, not images or evidence of Windows capture. Window targets
/// return [`CaptureTargetError::WindowGeometryUnavailable`]. Like every
/// `ScreenObserver`, this mock performs no permission checks; callers remain
/// responsible for consent and data handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockScreenObserver {
    topology: DisplayTopology,
}

impl MockScreenObserver {
    /// Creates a mock observer backed by a validated display topology.
    pub fn new(topology: DisplayTopology) -> Self {
        Self { topology }
    }

    /// Validates fixture displays and creates a mock observer for them.
    pub fn from_displays(displays: Vec<DisplayInfo>) -> Result<Self, TopologyError> {
        Ok(Self {
            topology: DisplayTopology::new(displays)?,
        })
    }

    /// Borrows the topology used to resolve targets.
    pub fn topology(&self) -> &DisplayTopology {
        &self.topology
    }
}

impl ScreenObserver for MockScreenObserver {
    type Error = CaptureTargetError;

    fn observe(&mut self, target: &CaptureTarget) -> Result<ScreenObservation, Self::Error> {
        let resolved = self.topology.resolve_capture_target(target)?;
        Ok(ScreenObservation {
            target: *target,
            frame: ScreenFrame {
                width: resolved.local_pixels.width,
                height: resolved.local_pixels.height,
                media_type: String::from(MOCK_SCREEN_MEDIA_TYPE),
                bytes: Vec::new(),
            },
        })
    }
}

// ---------------------------------------------------------------------------
// v2 additive observation primitives.
//
// Everything below is platform-neutral validation and bookkeeping. Nothing in
// this section calls Windows, captures pixels, or grants permission. Native
// adapters fill these records from verified OS observations; the core owns
// consent, destination binding, and transmission.
// ---------------------------------------------------------------------------

use std::collections::VecDeque;
use std::fmt;
use std::time::Instant;

/// Monotonic timestamp in milliseconds from an adapter-chosen origin.
///
/// Adapters using [`ObservationClock`] compare timestamps from one process.
/// Synthetic fixtures may supply any monotonically non-decreasing values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ObservationTime(pub u64);

/// Revision issued by an observer session for each accepted observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ObservationRevision(pub u64);

/// Fingerprint of a validated display topology snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct TopologyRevision(pub u64);

/// Stable identity of an observed top-level window.
///
/// A window handle alone is never an identity: Windows can reuse an HWND and
/// a PID. `created_at` is the process creation time in 100 ns FILETIME ticks,
/// as returned by `GetProcessTimes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowIdentity {
    /// Top-level window handle value.
    pub window: WindowId,
    /// Owning process identifier.
    pub pid: u32,
    /// Owning process creation time.
    pub created_at: u64,
}

impl WindowIdentity {
    /// Creates a window identity from already queried OS facts.
    pub const fn new(window: WindowId, pid: u32, created_at: u64) -> Self {
        Self {
            window,
            pid,
            created_at,
        }
    }

    /// Returns `true` only when every identity component matches.
    pub const fn matches(&self, window: WindowId, pid: u32, created_at: u64) -> bool {
        self.window.0 == window.0 && self.pid == pid && self.created_at == created_at
    }
}

/// Process-local monotonic clock for adapter timestamps.
#[derive(Debug, Clone)]
pub struct ObservationClock {
    origin: Instant,
}

impl ObservationClock {
    /// Starts a clock whose zero is now.
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }

    /// Returns elapsed milliseconds since this clock started.
    pub fn now(&self) -> ObservationTime {
        let millis = self.origin.elapsed().as_millis();
        ObservationTime(u64::try_from(millis).unwrap_or(u64::MAX))
    }
}

impl Default for ObservationClock {
    fn default() -> Self {
        Self::new()
    }
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv_bytes(mut state: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        state ^= u64::from(byte);
        state = state.wrapping_mul(FNV_PRIME);
    }
    state
}

fn fnv_u64(state: u64, value: u64) -> u64 {
    fnv_bytes(state, &value.to_le_bytes())
}

fn fnv_rect(state: u64, rect: Rect) -> u64 {
    let state = fnv_u64(state, u64::from(rect.x as u32));
    let state = fnv_u64(state, u64::from(rect.y as u32));
    let state = fnv_u64(state, u64::from(rect.width));
    fnv_u64(state, u64::from(rect.height))
}

/// Whether a display is the primary display or a secondary one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisplayRole {
    /// The single primary display.
    Primary,
    /// Any other display.
    Secondary,
}

/// What changed between two validated topology snapshots.
///
/// Any non-empty difference invalidates observations, mappings, and pending
/// actions bound to the older topology revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyDiff {
    /// Displays present only in the newer topology.
    pub added: Vec<DisplayId>,
    /// Displays present only in the older topology.
    pub removed: Vec<DisplayId>,
    /// Displays present in both with changed bounds, work area, scale, or role.
    pub changed: Vec<DisplayId>,
    /// True when the primary display identifier changed.
    pub primary_changed: bool,
}

impl TopologyDiff {
    /// Returns `true` when the two snapshots are equivalent.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.changed.is_empty()
            && !self.primary_changed
    }

    /// Returns `true` when observations bound to the older topology are stale.
    pub fn invalidates_observations(&self) -> bool {
        !self.is_empty()
    }
}

impl DisplayTopology {
    /// Returns the primary or secondary role of a known display.
    pub fn role(&self, id: DisplayId) -> Option<DisplayRole> {
        self.display(id).map(|display| {
            if display.is_primary {
                DisplayRole::Primary
            } else {
                DisplayRole::Secondary
            }
        })
    }

    /// Computes a deterministic fingerprint of the complete geometry, scaling,
    /// identifiers, and primary designation of this topology.
    pub fn revision(&self) -> TopologyRevision {
        let mut state = fnv_bytes(FNV_OFFSET, b"orbit-topology-v1");
        state = fnv_u64(state, self.displays.len() as u64);
        for display in &self.displays {
            state = fnv_u64(state, display.id.0);
            state = fnv_rect(state, display.bounds);
            state = fnv_rect(state, display.work_area);
            state = fnv_u64(state, u64::from(display.scale.dpi()));
            state = fnv_u64(state, u64::from(display.is_primary));
        }
        TopologyRevision(state)
    }

    /// Describes how `newer` differs from `self`.
    pub fn diff(&self, newer: &DisplayTopology) -> TopologyDiff {
        let mut diff = TopologyDiff {
            added: Vec::new(),
            removed: Vec::new(),
            changed: Vec::new(),
            primary_changed: self.primary().id != newer.primary().id,
        };
        for display in &self.displays {
            match newer.display(display.id) {
                Some(next) if next == display => {}
                Some(_) => diff.changed.push(display.id),
                None => diff.removed.push(display.id),
            }
        }
        for display in &newer.displays {
            if self.display(display.id).is_none() {
                diff.added.push(display.id);
            }
        }
        diff
    }
}

/// A validated topology paired with its revision and sampling time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologySnapshot {
    /// Validated display snapshot.
    pub topology: DisplayTopology,
    /// Fingerprint of `topology`.
    pub revision: TopologyRevision,
    /// Time the operating system was sampled.
    pub observed_at: ObservationTime,
}

impl TopologySnapshot {
    /// Stamps a validated topology with its revision.
    pub fn new(topology: DisplayTopology, observed_at: ObservationTime) -> Self {
        let revision = topology.revision();
        Self {
            topology,
            revision,
            observed_at,
        }
    }
}

/// Result of feeding a newer topology into [`TopologyTracker`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopologyUpdate {
    /// First snapshot recorded by the tracker.
    Initial(TopologyRevision),
    /// Topology identical to the previous snapshot.
    Unchanged(TopologyRevision),
    /// Layout, scaling, display membership, or primary changed.
    Changed {
        /// Revision previously recorded.
        previous: TopologyRevision,
        /// Revision of the new snapshot.
        current: TopologyRevision,
        /// Detailed differences that invalidate old mappings.
        diff: TopologyDiff,
    },
}

/// Tracks topology revisions so hot-plug, layout, or DPI changes are visible.
#[derive(Debug, Clone, Default)]
pub struct TopologyTracker {
    current: Option<TopologySnapshot>,
}

impl TopologyTracker {
    /// Creates an empty tracker.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the most recent snapshot, if any.
    pub fn current(&self) -> Option<&TopologySnapshot> {
        self.current.as_ref()
    }

    /// Records a new topology observation and reports whether it changed.
    pub fn update(
        &mut self,
        topology: DisplayTopology,
        observed_at: ObservationTime,
    ) -> TopologyUpdate {
        let next = TopologySnapshot::new(topology, observed_at);
        match &self.current {
            None => {
                let revision = next.revision;
                self.current = Some(next);
                TopologyUpdate::Initial(revision)
            }
            Some(previous) if previous.topology == next.topology => {
                let revision = previous.revision;
                self.current = Some(TopologySnapshot {
                    observed_at,
                    ..next
                });
                TopologyUpdate::Unchanged(revision)
            }
            Some(previous) => {
                let previous_revision = previous.revision;
                let diff = previous.topology.diff(&next.topology);
                let current = next.revision;
                self.current = Some(next);
                TopologyUpdate::Changed {
                    previous: previous_revision,
                    current,
                    diff,
                }
            }
        }
    }
}

/// Why an observation or capture could not be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObservationIssue {
    /// UAC, secure desktop, elevated process, password field, or blocked app.
    ProtectedSurface,
    /// Capture was empty, failed, or a single uniform color.
    BlankCapture,
    /// The point or region is covered by another window.
    Occluded,
    /// Foreground, active, or focused window is not the approved target.
    FocusLost,
    /// Window geometry changed and old pixel mappings are stale.
    TargetChanged,
    /// HWND/PID were reused by a different process creation.
    IdentityReused,
    /// Display layout or scaling changed.
    TopologyChanged,
    /// Monitor-to-window association is ambiguous.
    AmbiguousTopology,
    /// Requested area lies outside the approved target or scope.
    OutsideApprovedScope,
    /// Stop, revoke, or cancellation closed admission.
    ScopeRevoked,
    /// Access was denied by policy or the operating system.
    Denied,
    /// The requested observation kind is not supported for this target.
    Unsupported,
    /// No trustworthy answer is available.
    Unknown,
    /// Frame dimensions or byte length do not match the requested bounds.
    GeometryMismatch,
}

impl fmt::Display for ObservationIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ProtectedSurface => "protected, elevated, or secure surface",
            Self::BlankCapture => "blank or empty capture",
            Self::Occluded => "target is covered by another window",
            Self::FocusLost => "foreground or focus is not the target",
            Self::TargetChanged => "target geometry changed",
            Self::IdentityReused => "window identity changed or was reused",
            Self::TopologyChanged => "display topology or scaling changed",
            Self::AmbiguousTopology => "monitor association is ambiguous",
            Self::OutsideApprovedScope => "observation is outside the approved scope",
            Self::ScopeRevoked => "observation permission was revoked or cancelled",
            Self::Denied => "observation was denied",
            Self::Unsupported => "observation kind is unsupported for this target",
            Self::Unknown => "observation result is unknown",
            Self::GeometryMismatch => "frame geometry does not match its declared bounds",
        })
    }
}

/// Metadata that accompanies every accepted observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservationMeta {
    /// Observer-issued revision for this record.
    pub revision: ObservationRevision,
    /// What was observed.
    pub target: CaptureTarget,
    /// Topology revision against which coordinates were resolved.
    pub topology_revision: TopologyRevision,
    /// Root window identity (HWND, PID, creation time) when the target is a window.
    pub window: Option<WindowIdentity>,
    /// Display containing the target, when it could be resolved unambiguously.
    pub monitor: Option<DisplayId>,
    /// Full target bounds in virtual-screen physical pixels.
    pub bounds: Rect,
    /// Effective scale of the owning display, when known.
    pub scale: Option<DisplayScale>,
    /// Monotonic sampling time in milliseconds.
    pub captured_at: ObservationTime,
}

/// Validated pixel buffer scoped to a rectangle of the virtual screen.
///
/// No `Debug` implementation prints pixel bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct ScopedPixels {
    /// Captured image. For `image/bgra`, dimensions equal `bounds` and bytes
    /// are top-down 32-bit BGRA.
    pub frame: ScreenFrame,
    /// Rectangle of the capture in virtual-screen physical pixels.
    pub bounds: Rect,
}

impl ScopedPixels {
    /// Validates the frame geometry and rejects uniform blank captures.
    ///
    /// Returns the frame signature when valid. The caller remains responsible
    /// for checking that `bounds` lies within the approved scope.
    pub fn validate(&self) -> Result<FrameSignature, ObservationIssue> {
        validate_frame(&self.frame, self.bounds)
    }
}

impl fmt::Debug for ScopedPixels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScopedPixels")
            .field("bounds", &self.bounds)
            .field("width", &self.frame.width)
            .field("height", &self.frame.height)
            .field("media_type", &self.frame.media_type)
            .field("bytes", &"<redacted>")
            .finish()
    }
}

/// Coarse UIA control role used for typed observations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiRole {
    /// Button control.
    Button,
    /// Check box.
    CheckBox,
    /// Radio button.
    RadioButton,
    /// Tab item.
    TabItem,
    /// List item.
    ListItem,
    /// Menu item.
    MenuItem,
    /// Hyperlink.
    Hyperlink,
    /// Edit control.
    Edit,
    /// Document.
    Document,
    /// Static text.
    Text,
    /// Combo box.
    ComboBox,
    /// Tree item.
    TreeItem,
    /// Slider.
    Slider,
    /// Spinner.
    Spinner,
    /// Window.
    Window,
    /// Pane or grouping.
    Pane,
    /// Any control type not mapped above, carrying the raw UIA control type id.
    Other(u32),
}

/// Bit set naming UIA patterns present on an observed element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct UiPatternSet(u32);

impl UiPatternSet {
    /// `InvokePattern`.
    pub const INVOKE: Self = Self(1 << 0);
    /// `SelectionItemPattern`.
    pub const SELECTION_ITEM: Self = Self(1 << 1);
    /// `SelectionPattern`.
    pub const SELECTION: Self = Self(1 << 2);
    /// `TogglePattern`.
    pub const TOGGLE: Self = Self(1 << 3);
    /// `ExpandCollapsePattern`.
    pub const EXPAND_COLLAPSE: Self = Self(1 << 4);
    /// `ValuePattern`.
    pub const VALUE: Self = Self(1 << 5);
    /// `ScrollPattern`.
    pub const SCROLL: Self = Self(1 << 6);
    /// `ScrollItemPattern`.
    pub const SCROLL_ITEM: Self = Self(1 << 7);
    /// `TextPattern`.
    pub const TEXT: Self = Self(1 << 8);
    /// `WindowPattern`.
    pub const WINDOW: Self = Self(1 << 9);

    /// Empty pattern set.
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Union of two pattern sets.
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns `true` when every pattern in `other` is present in `self`.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Returns `true` when no pattern is present.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Raw bits, for diagnostics and round-tripping.
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Builds a set from raw bits.
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }
}

impl std::ops::BitOr for UiPatternSet {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

/// One bounded UIA element observation.
///
/// `Debug` deliberately omits the element name because visible UI text can be
/// sensitive. Names are kept only in memory for the core's authorized use.
#[derive(Clone, PartialEq, Eq)]
pub struct UiElement {
    /// Coarse role.
    pub role: UiRole,
    /// Accessible name read from UIA.
    pub name: String,
    /// Bounding rectangle in virtual-screen physical pixels.
    pub bounds: Rect,
    /// Whether the element reports itself enabled.
    pub enabled: bool,
    /// Whether UIA flags the element as offscreen.
    pub offscreen: bool,
    /// Whether the element currently has keyboard focus.
    pub focused: bool,
    /// Whether UIA flags the element as a password control.
    pub password: bool,
    /// Selection item state when readable.
    pub selected: Option<bool>,
    /// Toggle state when readable (`Some(true)` = On, `Some(false)` = Off).
    pub toggled: Option<bool>,
    /// Expand/collapse state when readable (`Some(true)` = Expanded,
    /// `Some(false)` = Collapsed or PartiallyExpanded, `None` = leaf/unknown).
    pub expanded: Option<bool>,
    /// Patterns reported by `GetCurrentPatternAs`.
    pub patterns: UiPatternSet,
}

impl fmt::Debug for UiElement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UiElement")
            .field("role", &self.role)
            .field("name", &"<redacted>")
            .field("bounds", &self.bounds)
            .field("enabled", &self.enabled)
            .field("offscreen", &self.offscreen)
            .field("focused", &self.focused)
            .field("password", &self.password)
            .field("selected", &self.selected)
            .field("toggled", &self.toggled)
            .field("expanded", &self.expanded)
            .field("patterns", &self.patterns)
            .finish()
    }
}

/// Bounded UIA observation of one authorized window.
#[derive(Clone, PartialEq, Eq)]
pub struct UiObservation {
    /// Elements in tree order, capped by the adapter.
    pub elements: Vec<UiElement>,
    /// True when the adapter stopped before enumerating the entire tree.
    pub truncated: bool,
}

impl fmt::Debug for UiObservation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UiObservation")
            .field("elements", &"<redacted>")
            .field("count", &self.elements.len())
            .field("truncated", &self.truncated)
            .finish()
    }
}

/// Status of one observation channel inside a record.
#[derive(Clone, PartialEq, Eq)]
pub enum ChannelState<T> {
    /// Channel was not requested for this observation.
    NotRequested,
    /// Channel produced an observation.
    Observed(T),
    /// Channel cannot observe this target kind.
    Unsupported(ObservationIssue),
    /// Channel failed or cannot be trusted; carries the reason code.
    Unavailable(ObservationIssue),
}

impl<T> ChannelState<T> {
    /// Returns the observed value, if any.
    pub fn observed(&self) -> Option<&T> {
        match self {
            Self::Observed(value) => Some(value),
            _ => None,
        }
    }

    /// Returns `true` for [`ChannelState::Observed`].
    pub fn is_observed(&self) -> bool {
        matches!(self, Self::Observed(_))
    }

    /// Returns the issue code for unavailable or unsupported channels.
    pub fn issue(&self) -> Option<ObservationIssue> {
        match self {
            Self::Unsupported(issue) | Self::Unavailable(issue) => Some(*issue),
            _ => None,
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for ChannelState<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRequested => f.write_str("NotRequested"),
            Self::Observed(value) => f.debug_tuple("Observed").field(value).finish(),
            Self::Unsupported(issue) => f.debug_tuple("Unsupported").field(issue).finish(),
            Self::Unavailable(issue) => f.debug_tuple("Unavailable").field(issue).finish(),
        }
    }
}

/// One observation record: provenance metadata plus labeled UIA and/or pixel data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservationRecord {
    /// Provenance, identity, geometry, and timestamps.
    pub meta: ObservationMeta,
    /// Scoped pixels when requested and available.
    pub pixels: ChannelState<ScopedPixels>,
    /// UIA elements when requested and available.
    pub ui: ChannelState<UiObservation>,
}

/// Result of asking a desktop adapter to observe a target.
///
/// `Unsupported` and `Unknown` are distinct from each other and from a
/// successful record. `Denied` covers protected surfaces, lost focus, revoked
/// scope, and policy refusals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObservationOutcome {
    /// At least one channel was observed and passed validation.
    Observed(Box<ObservationRecord>),
    /// The adapter does not support this target or channel combination.
    Unsupported(ObservationIssue),
    /// The adapter could not determine a trustworthy observation.
    Unknown(ObservationIssue),
    /// Access was refused; carries the specific reason code.
    Denied(ObservationIssue),
}

impl ObservationOutcome {
    /// Returns the trust-preserving record only for [`ObservationOutcome::Observed`].
    pub fn record(&self) -> Option<&ObservationRecord> {
        match self {
            Self::Observed(record) => Some(record.as_ref()),
            _ => None,
        }
    }

    /// Returns the reason code for non-observed outcomes.
    pub fn issue(&self) -> Option<ObservationIssue> {
        match self {
            Self::Observed(_) => None,
            Self::Unsupported(issue) | Self::Unknown(issue) | Self::Denied(issue) => Some(*issue),
        }
    }

    /// Returns `true` only for an observed record with at least one channel.
    pub fn is_observed(&self) -> bool {
        self.record()
            .is_some_and(|record| record.pixels.is_observed() || record.ui.is_observed())
    }
}

/// Compact content fingerprint used for change detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameSignature {
    /// Frame width.
    pub width: u32,
    /// Frame height.
    pub height: u32,
    /// FNV-1a 64-bit digest over media type, dimensions, and bytes.
    pub hash: u64,
}

impl ScreenFrame {
    /// Computes the content fingerprint used for change detection.
    pub fn signature(&self) -> FrameSignature {
        let mut state = fnv_bytes(FNV_OFFSET, b"orbit-frame-v1");
        state = fnv_bytes(state, self.media_type.as_bytes());
        state = fnv_u64(state, u64::from(self.width));
        state = fnv_u64(state, u64::from(self.height));
        state = fnv_bytes(state, &self.bytes);
        FrameSignature {
            width: self.width,
            height: self.height,
            hash: state,
        }
    }
}

/// Validates frame geometry and rejects blank captures without reading them
/// as trustworthy content.
///
/// For `image/bgra` frames the byte length must equal `width * height * 4`, and
/// a frame whose first three channels are identical in every pixel is treated
/// as blank. Other media types require non-empty bytes and matching
/// dimensions.
pub fn validate_frame(
    frame: &ScreenFrame,
    bounds: Rect,
) -> Result<FrameSignature, ObservationIssue> {
    if bounds.is_empty() || frame.width != bounds.width || frame.height != bounds.height {
        return Err(ObservationIssue::GeometryMismatch);
    }
    let pixels = usize::try_from(bounds.width)
        .ok()
        .and_then(|w| {
            usize::try_from(bounds.height)
                .ok()
                .and_then(|h| w.checked_mul(h))
        })
        .ok_or(ObservationIssue::GeometryMismatch)?;
    if frame.media_type == "image/bgra" {
        let expected = pixels
            .checked_mul(4)
            .ok_or(ObservationIssue::GeometryMismatch)?;
        if frame.bytes.len() != expected {
            return Err(ObservationIssue::GeometryMismatch);
        }
        let chunks = frame.bytes.as_chunks::<4>().0;
        if chunks.iter().all(|pixel| pixel[..3] == chunks[0][..3]) {
            return Err(ObservationIssue::BlankCapture);
        }
    } else if frame.bytes.is_empty() {
        return Err(ObservationIssue::BlankCapture);
    }
    Ok(frame.signature())
}

/// Sampling schedule bounds for adaptive local observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CadencePolicy {
    /// Fast interval used immediately after an observed change.
    pub active_ms: u32,
    /// Idle interval reached after the first stable sample.
    pub idle_ms: u32,
    /// Upper bound after repeated stable samples.
    pub max_ms: u32,
    /// Amount added per stable sample once idle has been reached.
    pub backoff_step_ms: u32,
}

impl CadencePolicy {
    /// Recommended local policy: 250 ms after change, 1 s when stable,
    /// backing off by 500 ms to a 4 s ceiling.
    pub const DEFAULT: Self = Self {
        active_ms: 250,
        idle_ms: 1_000,
        max_ms: 4_000,
        backoff_step_ms: 500,
    };

    /// Returns `true` when the intervals are ordered, non-zero, and bounded.
    pub const fn is_valid(&self) -> bool {
        self.active_ms >= 1
            && self.active_ms <= self.idle_ms
            && self.idle_ms <= self.max_ms
            && self.max_ms <= 60_000
            && self.backoff_step_ms >= 1
    }
}

impl Default for CadencePolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Adaptive sampling clock for a local observation loop.
///
/// The loop calls [`AdaptiveCadence::record`] with the result of each sample
/// and only samples when [`AdaptiveCadence::is_due`] is true. It never sleeps,
/// spawns, or queues frames itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdaptiveCadence {
    policy: CadencePolicy,
    interval_ms: u32,
    next_due_ms: Option<u64>,
}

impl AdaptiveCadence {
    /// Creates a cadence for a valid policy, or `None` for an invalid policy.
    pub fn new(policy: CadencePolicy) -> Option<Self> {
        policy.is_valid().then_some(Self {
            policy,
            interval_ms: policy.active_ms,
            next_due_ms: None,
        })
    }

    /// Returns the configured policy.
    pub fn policy(&self) -> CadencePolicy {
        self.policy
    }

    /// Returns the interval that will follow the most recent sample.
    pub fn interval_ms(&self) -> u32 {
        self.interval_ms
    }

    /// Returns when the next sample becomes due.
    pub fn next_due_ms(&self) -> Option<u64> {
        self.next_due_ms
    }

    /// Returns `true` when the loop may sample at `now_ms`.
    pub fn is_due(&self, now_ms: u64) -> bool {
        self.next_due_ms.is_none_or(|due| now_ms >= due)
    }

    /// Records one completed sample and schedules the next due time.
    ///
    /// A change returns to `active_ms`; consecutive unchanged samples move to
    /// `idle_ms` and then add `backoff_step_ms` until `max_ms`.
    pub fn record(&mut self, now_ms: u64, changed: bool) -> u64 {
        self.interval_ms = if changed {
            self.policy.active_ms
        } else if self.interval_ms < self.policy.idle_ms {
            self.policy.idle_ms
        } else {
            self.interval_ms
                .saturating_add(self.policy.backoff_step_ms)
                .min(self.policy.max_ms)
        };
        let due = now_ms.saturating_add(u64::from(self.interval_ms));
        self.next_due_ms = Some(due);
        due
    }

    /// Clears the scheduled time so the next [`AdaptiveCadence::is_due`] is true.
    pub fn reset(&mut self) {
        self.interval_ms = self.policy.active_ms;
        self.next_due_ms = None;
    }
}

/// Maximum number of observation records retained per live session.
pub const MAX_OBSERVATION_RECORDS: usize = 8;

/// State of one local live-observation session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LiveObservationState {
    /// Sampling and accepting new observations.
    Active,
    /// Temporarily not accepting observations; buffered records are kept.
    Paused,
    /// Target geometry, monitor, identity, or topology changed; old mapping
    /// is discarded and a fresh authorized observation is required.
    Invalidated,
    /// Permission was withdrawn or Stop requested; terminal for this session.
    Revoked,
    /// The session was cancelled; terminal for this session.
    Cancelled,
}

impl LiveObservationState {
    /// Returns `true` only for [`LiveObservationState::Active`].
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }
}

/// Why a live-observation session refused a sample or lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObservationReject {
    /// Session state does not accept this operation.
    NotActive(LiveObservationState),
    /// Sample names a different target than the session scope.
    TargetMismatch,
    /// Sample bounds lie outside the approved region.
    OutsideApprovedScope,
    /// Geometry differs from the bound mapping; session is now invalidated.
    GeometryMismatch,
    /// Frame was empty or uniform.
    BlankCapture,
    /// Sample timestamp is older than the latest accepted sample.
    StaleTimestamp,
    /// Window identity (HWND/PID/creation time) differs; invalidated.
    IdentityChanged,
    /// Monitor association differs; invalidated.
    MonitorChanged,
    /// Display topology revision differs; invalidated.
    TopologyChanged,
    /// Neither pixel nor UI data was supplied.
    EmptyObservation,
    /// Lookup revision is not in the bounded buffer.
    UnknownRevision,
    /// Lookup record is older than the allowed age.
    Expired,
}

impl fmt::Display for ObservationReject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotActive(state) => write!(f, "observation session is {:?}", state),
            Self::TargetMismatch => f.write_str("observation target does not match session scope"),
            Self::OutsideApprovedScope => {
                f.write_str("observation bounds are outside approved scope")
            }
            Self::GeometryMismatch => f.write_str("target geometry changed"),
            Self::BlankCapture => f.write_str("blank or empty capture"),
            Self::StaleTimestamp => {
                f.write_str("sample timestamp is older than the latest observation")
            }
            Self::IdentityChanged => f.write_str("window identity changed"),
            Self::MonitorChanged => f.write_str("target monitor changed"),
            Self::TopologyChanged => f.write_str("display topology changed"),
            Self::EmptyObservation => f.write_str("no observation data supplied"),
            Self::UnknownRevision => f.write_str("observation revision is not retained"),
            Self::Expired => f.write_str("observation is older than the allowed age"),
        }
    }
}

/// Caller-supplied facts for one candidate sample.
///
/// Supplying these values is not authorization; the core must already have
/// consent for the target, and the adapter must have observed the facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewObservation {
    /// Observed target.
    pub target: CaptureTarget,
    /// Topology revision the adapter resolved against.
    pub topology_revision: TopologyRevision,
    /// Window identity for window targets.
    pub window: Option<WindowIdentity>,
    /// Monitor containing the target, when known.
    pub monitor: Option<DisplayId>,
    /// Target bounds in virtual-screen physical pixels.
    pub bounds: Rect,
    /// Effective scale of the owning monitor.
    pub scale: Option<DisplayScale>,
    /// Monotonic sampling time from the same clock as the cadence.
    pub captured_at: ObservationTime,
    /// Scoped pixels, when captured.
    pub pixels: Option<ScopedPixels>,
    /// UIA observation, when captured.
    pub ui: Option<UiObservation>,
}

/// Result of accepting a sample into a live-observation session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservationAdvance {
    /// Revision assigned to the accepted record.
    pub revision: ObservationRevision,
    /// Monotonic revision of the geometry/topology binding.
    pub epoch: u64,
    /// `true` when the pixels differ from the previously accepted sample (or
    /// this is the first sample).
    pub changed: bool,
    /// `true` for the first accepted sample.
    pub first: bool,
    /// Interval selected for the next sample.
    pub interval_ms: u32,
    /// Time at which the next sample becomes due.
    pub next_due_ms: u64,
}

/// Bounded, change-detecting local observation session.
///
/// This type owns no capture, no network, and no permission state. The core
/// asks its native adapter for a sample, passes the observed facts here, and
/// sends nothing anywhere unless its own consent and destination binding
/// allow it. Frames are kept only in this bounded in-memory ring.
#[derive(Debug)]
pub struct LiveObservation {
    target: CaptureTarget,
    identity: Option<WindowIdentity>,
    topology_revision: TopologyRevision,
    monitor: Option<DisplayId>,
    bounds: Rect,
    allowed: Option<Rect>,
    state: LiveObservationState,
    cadence: AdaptiveCadence,
    records: VecDeque<ObservationRecord>,
    capacity: usize,
    next_revision: u64,
    epoch: u64,
    last_signature: Option<FrameSignature>,
    last_captured_at: Option<ObservationTime>,
}

impl LiveObservation {
    /// Creates an active session bound to a target, topology revision, and
    /// observed bounds. Returns `None` for an invalid cadence policy or when
    /// `allowed` does not fully contain `bounds`.
    ///
    /// Window targets require a [`WindowIdentity`]; its identity is compared on
    /// every sample. `capacity` is clamped to `1..=MAX_OBSERVATION_RECORDS`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        target: CaptureTarget,
        identity: Option<WindowIdentity>,
        topology_revision: TopologyRevision,
        monitor: Option<DisplayId>,
        bounds: Rect,
        allowed: Option<Rect>,
        policy: CadencePolicy,
        capacity: usize,
    ) -> Option<Self> {
        if bounds.is_empty() {
            return None;
        }
        if matches!(target, CaptureTarget::Window(_)) && identity.is_none() {
            return None;
        }
        if identity.is_some() && !matches!(target, CaptureTarget::Window(_)) {
            return None;
        }
        if allowed.is_some_and(|allowed| !allowed.contains_rect(bounds)) {
            return None;
        }
        let cadence = AdaptiveCadence::new(policy)?;
        Some(Self {
            target,
            identity,
            topology_revision,
            monitor,
            bounds,
            allowed,
            state: LiveObservationState::Active,
            cadence,
            records: VecDeque::with_capacity(capacity.clamp(1, MAX_OBSERVATION_RECORDS)),
            capacity: capacity.clamp(1, MAX_OBSERVATION_RECORDS),
            next_revision: 0,
            epoch: 1,
            last_signature: None,
            last_captured_at: None,
        })
    }

    /// Target this session is bound to.
    pub fn target(&self) -> CaptureTarget {
        self.target
    }

    /// Bound geometry in virtual-screen physical pixels.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Topology revision bound at creation.
    pub fn topology_revision(&self) -> TopologyRevision {
        self.topology_revision
    }

    /// Current lifecycle state.
    pub fn state(&self) -> LiveObservationState {
        self.state
    }

    /// Returns `true` while samples are accepted.
    pub fn is_active(&self) -> bool {
        self.state.is_active()
    }

    /// Current geometry/topology epoch; increments on each recorded mapping change.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Configured buffer capacity.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Number of retained records.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Returns `true` when no records are retained.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Borrows the adaptive cadence.
    pub fn cadence(&self) -> &AdaptiveCadence {
        &self.cadence
    }

    /// Returns `true` when the cadence allows the next sample at `now_ms`.
    pub fn is_due(&self, now_ms: u64) -> bool {
        self.is_active() && self.cadence.is_due(now_ms)
    }

    /// Returns the most recently accepted record.
    pub fn latest(&self) -> Option<&ObservationRecord> {
        self.records.back()
    }

    /// Returns retained records from oldest to newest.
    pub fn records(&self) -> impl Iterator<Item = &ObservationRecord> {
        self.records.iter()
    }

    fn discard(&mut self) {
        self.records.clear();
        self.last_signature = None;
        self.last_captured_at = None;
    }

    fn invalidate(
        &mut self,
        reject: ObservationReject,
    ) -> Result<ObservationAdvance, ObservationReject> {
        self.state = LiveObservationState::Invalidated;
        self.discard();
        self.epoch = self.epoch.saturating_add(1);
        Err(reject)
    }

    /// Validates and accepts one sample, assigning a monotonic revision.
    ///
    /// Identity, topology, monitor, or geometry changes invalidate the session
    /// and discard every buffered frame so an old coordinate mapping cannot be
    /// reused. Non-active sessions reject samples. On success the oldest
    /// record is evicted when the ring is full, the cadence records whether
    /// pixels changed, and the next due time is returned.
    pub fn accept(
        &mut self,
        sample: NewObservation,
    ) -> Result<ObservationAdvance, ObservationReject> {
        if !self.state.is_active() {
            return Err(ObservationReject::NotActive(self.state));
        }
        if sample.target != self.target {
            return Err(ObservationReject::TargetMismatch);
        }
        if sample.topology_revision != self.topology_revision {
            return self.invalidate(ObservationReject::TopologyChanged);
        }
        if sample.window != self.identity {
            return self.invalidate(ObservationReject::IdentityChanged);
        }
        if sample.monitor != self.monitor {
            return self.invalidate(ObservationReject::MonitorChanged);
        }
        if sample.bounds != self.bounds {
            return self.invalidate(ObservationReject::GeometryMismatch);
        }
        if self
            .allowed
            .is_some_and(|allowed| !allowed.contains_rect(sample.bounds))
        {
            return Err(ObservationReject::OutsideApprovedScope);
        }
        if self
            .last_captured_at
            .is_some_and(|last| sample.captured_at < last)
        {
            return Err(ObservationReject::StaleTimestamp);
        }
        if sample.pixels.is_none() && sample.ui.is_none() {
            return Err(ObservationReject::EmptyObservation);
        }
        let signature = match &sample.pixels {
            Some(pixels) => match pixels.validate() {
                Ok(signature) => Some(signature),
                Err(ObservationIssue::BlankCapture) => return Err(ObservationReject::BlankCapture),
                Err(_) => return Err(ObservationReject::GeometryMismatch),
            },
            None => None,
        };
        let first = self.records.is_empty();
        let changed = match signature {
            Some(signature) => self.last_signature != Some(signature),
            None => true,
        };
        self.next_revision = self.next_revision.saturating_add(1);
        let revision = ObservationRevision(self.next_revision);
        let record = ObservationRecord {
            meta: ObservationMeta {
                revision,
                target: sample.target,
                topology_revision: sample.topology_revision,
                window: sample.window,
                monitor: sample.monitor,
                bounds: sample.bounds,
                scale: sample.scale,
                captured_at: sample.captured_at,
            },
            pixels: match sample.pixels {
                Some(pixels) => ChannelState::Observed(pixels),
                None => ChannelState::NotRequested,
            },
            ui: match sample.ui {
                Some(ui) => ChannelState::Observed(ui),
                None => ChannelState::NotRequested,
            },
        };
        if self.records.len() >= self.capacity {
            self.records.pop_front();
        }
        self.records.push_back(record);
        if let Some(signature) = signature {
            self.last_signature = Some(signature);
        }
        self.last_captured_at = Some(sample.captured_at);
        let next_due_ms = self.cadence.record(sample.captured_at.0, changed);
        Ok(ObservationAdvance {
            revision,
            epoch: self.epoch,
            changed,
            first,
            interval_ms: self.cadence.interval_ms(),
            next_due_ms,
        })
    }

    /// Pauses acceptance, keeping buffered records available for inspection.
    ///
    /// Pausing an already paused session is harmless. Terminal or invalidated
    /// sessions cannot be paused.
    pub fn pause(&mut self) -> Result<(), ObservationReject> {
        match self.state {
            LiveObservationState::Active => {
                self.state = LiveObservationState::Paused;
                Ok(())
            }
            LiveObservationState::Paused => Ok(()),
            other => Err(ObservationReject::NotActive(other)),
        }
    }

    /// Resumes a paused session. Revoked, cancelled, and invalidated sessions
    /// cannot be resumed in place.
    pub fn resume(&mut self) -> Result<(), ObservationReject> {
        match self.state {
            LiveObservationState::Paused => {
                self.state = LiveObservationState::Active;
                self.cadence.reset();
                Ok(())
            }
            LiveObservationState::Active => Ok(()),
            other => Err(ObservationReject::NotActive(other)),
        }
    }

    /// Revokes permission: terminal, clears all buffered frames immediately.
    pub fn revoke(&mut self) {
        self.state = LiveObservationState::Revoked;
        self.discard();
        self.epoch = self.epoch.saturating_add(1);
    }

    /// Cancels the session: terminal, clears all buffered frames immediately.
    pub fn cancel(&mut self) {
        self.state = LiveObservationState::Cancelled;
        self.discard();
        self.epoch = self.epoch.saturating_add(1);
    }

    /// Returns a retained record only when it is still fresh and the session
    /// has not been revoked or cancelled.
    ///
    /// `max_age_ms` is an inclusive upper bound measured from the record's
    /// sampling timestamp to `now_ms` on the same clock.
    pub fn fresh(
        &self,
        revision: ObservationRevision,
        now_ms: u64,
        max_age_ms: u64,
    ) -> Result<&ObservationRecord, ObservationReject> {
        if matches!(
            self.state,
            LiveObservationState::Revoked
                | LiveObservationState::Cancelled
                | LiveObservationState::Invalidated
        ) {
            return Err(ObservationReject::NotActive(self.state));
        }
        let record = self
            .records
            .iter()
            .find(|record| record.meta.revision == revision)
            .ok_or(ObservationReject::UnknownRevision)?;
        if now_ms.saturating_sub(record.meta.captured_at.0) > max_age_ms {
            return Err(ObservationReject::Expired);
        }
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale(dpi: u32) -> DisplayScale {
        DisplayScale::from_dpi(dpi).expect("test DPI must be non-zero")
    }

    fn display(
        id: u64,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        dpi: u32,
        is_primary: bool,
    ) -> DisplayInfo {
        DisplayInfo {
            id: DisplayId(id),
            bounds: Rect::new(x, y, width, height),
            work_area: Rect::new(x, y, width, height),
            scale: scale(dpi),
            is_primary,
        }
    }

    fn topology_fixture() -> DisplayTopology {
        let primary = DisplayInfo {
            work_area: Rect::new(0, 0, 2560, 1400),
            ..display(2, 0, 0, 2560, 1440, 144, true)
        };

        DisplayTopology::new(vec![
            primary,
            display(1, -1920, 120, 1920, 1080, 96, false),
            display(3, 2560, 0, 1280, 1024, 192, false),
        ])
        .expect("fixture topology should be valid")
    }

    fn expect_mock_error(
        observer: &mut MockScreenObserver,
        target: CaptureTarget,
    ) -> CaptureTargetError {
        match observer.observe(&target) {
            Ok(_) => panic!("mock observation unexpectedly succeeded"),
            Err(error) => error,
        }
    }

    #[test]
    fn rect_bounds_are_half_open_and_overflow_safe() {
        let rect = Rect::new(-10, -20, 30, 40);

        assert!(rect.contains(Point::new(-10, -20)));
        assert!(rect.contains(Point::new(19, 19)));
        assert!(!rect.contains(Point::new(20, 19)));
        assert!(!rect.contains(Point::new(19, 20)));
        assert!(!rect.contains(Point::new(-11, -20)));

        assert!(rect.contains_rect(Rect::new(-5, -5, 10, 10)));
        assert!(!rect.contains_rect(Rect::new(19, -20, 2, 10)));
        assert!(rect.intersects(Rect::new(19, 19, 2, 2)));
        assert!(!rect.intersects(Rect::new(20, -20, 5, 40)));

        let empty = Rect::new(0, 0, 0, 10);
        assert!(empty.is_empty());
        assert!(!empty.contains(Point::new(0, 0)));
        assert!(!rect.intersects(empty));

        let oversized = Rect::new(i32::MAX - 1, i32::MAX - 1, u32::MAX, u32::MAX);
        assert!(oversized.contains(Point::new(i32::MAX, i32::MAX)));
        assert!(!oversized.contains(Point::new(i32::MIN, i32::MIN)));
    }

    #[test]
    fn rect_overlap_is_half_open_for_touching_and_partial_edges() {
        let base = Rect::new(0, 0, 100, 100);
        let touching_right = Rect::new(100, 0, 50, 100);
        let touching_bottom = Rect::new(0, 100, 100, 50);
        let touching_corner = Rect::new(100, 100, 10, 10);
        let partial_right = Rect::new(99, 25, 10, 10);
        let partial_bottom = Rect::new(25, 99, 10, 10);
        let one_pixel_overlap = Rect::new(99, 99, 1, 1);
        let contained_at_far_edge = Rect::new(90, 90, 10, 10);

        assert!(!base.intersects(touching_right));
        assert!(!touching_right.intersects(base));
        assert!(!base.intersects(touching_bottom));
        assert!(!touching_bottom.intersects(base));
        assert!(!base.intersects(touching_corner));
        assert!(!touching_corner.intersects(base));

        assert!(base.intersects(partial_right));
        assert!(partial_right.intersects(base));
        assert!(base.intersects(partial_bottom));
        assert!(partial_bottom.intersects(base));
        assert!(base.intersects(one_pixel_overlap));
        assert!(one_pixel_overlap.intersects(base));

        assert!(base.contains_rect(base));
        assert!(base.contains_rect(contained_at_far_edge));
        assert!(!base.contains_rect(touching_right));
        assert!(!base.contains_rect(partial_right));
        assert!(!partial_right.contains_rect(base));
        assert!(!base.contains_rect(partial_bottom));
        assert!(!partial_bottom.contains_rect(base));
    }

    #[test]
    fn contains_rect_characterizes_empty_rectangle_behavior() {
        let outer = Rect::new(0, 0, 10, 10);
        let empty_inside = Rect::new(5, 5, 0, 0);
        let zero_width_at_right_edge = Rect::new(10, 0, 0, 10);
        let empty_at_bottom_right_corner = Rect::new(10, 10, 0, 0);
        let empty_outside = Rect::new(11, 5, 0, 0);

        // Characterization of the current contract gap: `contains` and
        // `intersects` exclude empty rectangles and right/bottom edges, while
        // `contains_rect` neither rejects empty operands nor applies the
        // half-open right/bottom boundary to a zero-area operand.
        assert!(empty_inside.is_empty());
        assert!(zero_width_at_right_edge.is_empty());
        assert!(empty_at_bottom_right_corner.is_empty());
        assert!(outer.contains_rect(empty_inside));
        assert!(outer.contains_rect(zero_width_at_right_edge));
        assert!(outer.contains_rect(empty_at_bottom_right_corner));
        assert!(!outer.contains_rect(empty_outside));
        assert!(empty_inside.contains_rect(empty_inside));
        assert!(!empty_inside.contains(Point::new(5, 5)));
        assert!(!outer.intersects(empty_inside));
        assert!(!outer.contains(Point::new(10, 0)));
        assert!(!outer.contains(Point::new(10, 10)));
    }

    #[test]
    fn display_scale_validates_and_reports_percentages() {
        assert_eq!(DisplayScale::default(), DisplayScale::DEFAULT);
        assert_eq!(DisplayScale::DEFAULT.dpi(), 96);
        assert_eq!(DisplayScale::DEFAULT.percent(), 100.0);
        assert_eq!(scale(120).percent(), 125.0);
        assert_eq!(scale(144).percent(), 150.0);
        assert_eq!(scale(192).percent(), 200.0);

        assert!(DisplayScale::from_dpi(0).is_none());
        assert!(DisplayScale::from_percent(0).is_none());
        assert_eq!(DisplayScale::from_percent(125), Some(scale(120)));
        assert_eq!(DisplayScale::from_percent(150), Some(scale(144)));
        assert_eq!(DisplayScale::from_percent(175), Some(scale(168)));
        assert_eq!(DisplayScale::from_percent(200), Some(scale(192)));
        assert_eq!(DisplayScale::from_percent(110), Some(scale(106)));
    }

    #[test]
    fn point_scale_conversion_rounds_halves_away_from_zero() {
        let base = DisplayScale::DEFAULT;
        for value in [i32::MIN, -1921, -1, 0, 1, 1921, i32::MAX] {
            assert_eq!(base.dip_to_pixels(value), Some(value));
            assert_eq!(base.pixels_to_dip(value), Some(value));
        }

        let s125 = scale(120);
        assert_eq!(s125.dip_to_pixels(2), Some(3));
        assert_eq!(s125.dip_to_pixels(-2), Some(-3));
        assert_eq!(s125.dip_to_pixels(1), Some(1));
        assert_eq!(s125.dip_to_pixels(-1), Some(-1));
        assert_eq!(s125.dip_to_pixels(3), Some(4));
        assert_eq!(s125.dip_to_pixels(-3), Some(-4));
        assert_eq!(s125.dip_to_pixels(0), Some(0));

        assert_eq!(s125.pixels_to_dip(120), Some(96));
        assert_eq!(s125.pixels_to_dip(1), Some(1));
        assert_eq!(s125.pixels_to_dip(-1), Some(-1));
        assert_eq!(s125.pixels_to_dip(2), Some(2));
        assert_eq!(s125.pixels_to_dip(-2), Some(-2));

        let double = scale(192);
        assert_eq!(double.pixels_to_dip(1), Some(1));
        assert_eq!(double.pixels_to_dip(-1), Some(-1));
        assert_eq!(double.pixels_to_dip(3), Some(2));
        assert_eq!(double.pixels_to_dip(-3), Some(-2));

        // Rounding is deliberately not a lossless bijection.
        assert_eq!(double.pixels_to_dip(1), Some(1));
        assert_eq!(double.dip_to_pixels(1), Some(2));
    }

    #[test]
    fn scale_conversion_reports_overflow() {
        let double = scale(192);
        assert_eq!(double.dip_to_pixels(i32::MAX), None);
        assert_eq!(double.dip_to_pixels(i32::MIN), None);
        assert_eq!(scale(1).pixels_to_dip(i32::MAX), None);
        assert_eq!(scale(1).pixels_to_dip(i32::MIN), None);
    }

    #[test]
    fn rect_scale_conversion_rounds_each_edge() {
        let s150 = scale(144);
        assert_eq!(
            s150.dip_rect_to_pixel_rect(Rect::new(10, 20, 30, 40)),
            Some(Rect::new(15, 30, 45, 60))
        );
        assert_eq!(
            s150.pixel_rect_to_dip_rect(Rect::new(15, 30, 45, 60)),
            Some(Rect::new(10, 20, 30, 40))
        );

        let s125 = scale(120);
        assert_eq!(
            s125.dip_rect_to_pixel_rect(Rect::new(1, 1, 1, 1)),
            Some(Rect::new(1, 1, 2, 2))
        );

        // A one-pixel rectangle can collapse when converted to DIPs.
        assert_eq!(
            scale(288).pixel_rect_to_dip_rect(Rect::new(0, 0, 1, 1)),
            Some(Rect::new(0, 0, 0, 0))
        );
        assert_eq!(
            scale(192).dip_rect_to_pixel_rect(Rect::new(i32::MAX - 1, 0, 10, 10)),
            None
        );
    }

    #[test]
    fn rect_edge_conversion_rejects_edges_beyond_i32_and_preserves_boundaries() {
        let max_plus_one = i128::from(i32::MAX) + 1;
        assert_eq!(rect_from_edges(0, 0, max_plus_one, 1), None);
        assert_eq!(rect_from_edges(0, 0, 1, max_plus_one), None);
        assert_eq!(rect_from_edges(i128::from(i32::MIN) - 1, 0, 0, 0), None);
        assert_eq!(rect_from_edges(1, 0, 0, 1), None);
        assert_eq!(rect_from_edges(0, 1, 1, 0), None);
        assert_eq!(
            rect_from_edges(
                i128::from(i32::MAX),
                i128::from(i32::MAX),
                i128::from(i32::MAX),
                i128::from(i32::MAX)
            ),
            Some(Rect::new(i32::MAX, i32::MAX, 0, 0))
        );

        let identity = DisplayScale::DEFAULT;
        let full_i32_span = Rect::new(i32::MIN, i32::MIN, u32::MAX, u32::MAX);
        assert_eq!(
            identity.dip_rect_to_pixel_rect(full_i32_span),
            Some(full_i32_span)
        );
        assert_eq!(
            identity.pixel_rect_to_dip_rect(full_i32_span),
            Some(full_i32_span)
        );

        let largest_fitting_origin = Rect::new(i32::MAX - 1, i32::MAX - 1, 1, 1);
        assert_eq!(
            identity.dip_rect_to_pixel_rect(largest_fitting_origin),
            Some(largest_fitting_origin)
        );
        assert_eq!(
            identity.pixel_rect_to_dip_rect(largest_fitting_origin),
            Some(largest_fitting_origin)
        );

        let right_overflows = Rect::new(i32::MAX, 0, 1, 1);
        let bottom_overflows = Rect::new(0, i32::MAX, 1, 1);
        assert_eq!(identity.dip_rect_to_pixel_rect(right_overflows), None);
        assert_eq!(identity.dip_rect_to_pixel_rect(bottom_overflows), None);
        assert_eq!(identity.pixel_rect_to_dip_rect(right_overflows), None);
        assert_eq!(identity.pixel_rect_to_dip_rect(bottom_overflows), None);
        assert_eq!(
            identity.dip_rect_to_pixel_rect(Rect::new(0, 0, u32::MAX, 1)),
            None
        );
        assert_eq!(
            identity.pixel_rect_to_dip_rect(Rect::new(0, 0, 1, u32::MAX)),
            None
        );

        // The scaled origin fits in i32, but rounding the far edge does not.
        assert_eq!(
            scale(192).dip_rect_to_pixel_rect(Rect::new(i32::MAX / 2, 0, 1, 1)),
            None
        );
        assert_eq!(
            scale(1).pixel_rect_to_dip_rect(Rect::new(i32::MAX / 96, 0, 1, 1)),
            None
        );
    }

    #[test]
    fn wide_local_extent_characterizes_topology_and_conversion_divergence() {
        let width = 2_147_484_647_u32;
        let bounds = Rect::new(-1000, 0, width, 1);
        let wide_display = DisplayInfo {
            id: DisplayId(1),
            bounds,
            work_area: bounds,
            scale: DisplayScale::DEFAULT,
            is_primary: true,
        };

        // Characterization of the current contract gap: topology validation
        // accepts a display whose virtual edges fit i32, even though its
        // local extent is wider than i32::MAX. The edge-checked conversion
        // helpers then disagree about the same display-local rectangle.
        assert_eq!(
            i64::from(bounds.x) + i64::from(bounds.width),
            i64::from(i32::MAX)
        );
        let topology = DisplayTopology::new(vec![wide_display])
            .expect("virtual edges fit i32 even though the local right edge does not");
        let display = topology
            .display(DisplayId(1))
            .expect("fixture display is present");
        let local = Rect::new(0, 0, width, 1);
        assert!(
            i64::from(local.x) + i64::from(local.width) > i64::from(i32::MAX),
            "fixture local extent must exceed i32::MAX"
        );

        let resolved = topology
            .resolve_capture_target(&CaptureTarget::Display(DisplayId(1)))
            .expect("mock/control-plane display target resolves");
        assert_eq!(resolved.local_pixels, local);
        assert_eq!(resolved.virtual_pixels, bounds);
        assert_eq!(display.local_rect_to_virtual(local), Some(bounds));
        assert_eq!(
            display.local_dip_rect_to_virtual(local),
            None,
            "100% scaling still fails because the intermediate local pixel edge exceeds i32"
        );
        assert_eq!(DisplayScale::DEFAULT.dip_rect_to_pixel_rect(local), None);
        assert_eq!(display.virtual_rect_to_local(bounds), None);
        assert_eq!(display.virtual_rect_to_local_dip(bounds), None);
    }

    #[test]
    fn rect_translation_rejects_far_edge_overflow() {
        let positive_origin = display(10, 1, 1, 10, 10, 96, true);
        let right_overflow =
            positive_origin.local_rect_to_virtual(Rect::new(i32::MAX - 1, 0, 1, 1));
        assert_eq!(right_overflow, None);
        assert_eq!(
            positive_origin.local_rect_to_virtual(Rect::new(0, i32::MAX - 1, 1, 1)),
            None
        );

        let negative_origin = display(11, -1, -1, 10, 10, 96, false);
        assert_eq!(
            negative_origin.virtual_rect_to_local(Rect::new(i32::MAX - 1, 0, 1, 1)),
            None
        );
        assert_eq!(
            negative_origin.virtual_rect_to_local(Rect::new(0, i32::MAX - 1, 1, 1)),
            None
        );
    }

    #[test]
    fn display_converts_between_local_dip_local_pixel_and_virtual_pixel() {
        let left = display(1, -1920, 0, 1920, 1080, 96, false);
        assert_eq!(
            left.local_dip_to_virtual(Point::new(100, 50)),
            Some(Point::new(-1820, 50))
        );
        assert_eq!(
            left.virtual_to_local_dip(Point::new(-1820, 50)),
            Some(Point::new(100, 50))
        );
        assert_eq!(
            left.local_rect_to_virtual(Rect::new(10, 20, 30, 40)),
            Some(Rect::new(-1910, 20, 30, 40))
        );
        assert_eq!(
            left.virtual_rect_to_local(Rect::new(-1910, 20, 30, 40)),
            Some(Rect::new(10, 20, 30, 40))
        );

        let double = display(2, 0, 0, 2560, 1440, 192, true);
        assert_eq!(
            double.local_dip_to_virtual(Point::new(101, 50)),
            Some(Point::new(202, 100))
        );
        assert_eq!(
            double.virtual_to_local_dip(Point::new(202, 100)),
            Some(Point::new(101, 50))
        );
        assert_eq!(
            double.local_dip_rect_to_virtual(Rect::new(10, 20, 30, 40)),
            Some(Rect::new(20, 40, 60, 80))
        );
        assert_eq!(
            double.virtual_rect_to_local_dip(Rect::new(20, 40, 60, 80)),
            Some(Rect::new(10, 20, 30, 40))
        );

        let right = display(3, 2560, 0, 1280, 1024, 144, false);
        assert_eq!(
            right.local_dip_rect_to_virtual(Rect::new(10, 20, 30, 40)),
            Some(Rect::new(2575, 30, 45, 60))
        );
        assert_eq!(
            right.virtual_rect_to_local_dip(Rect::new(2575, 30, 45, 60)),
            Some(Rect::new(10, 20, 30, 40))
        );
    }

    #[test]
    fn display_translation_is_checked_at_i32_limits() {
        let edge = display(9, i32::MAX - 10, 0, 10, 10, 96, true);
        assert_eq!(
            edge.local_to_virtual(Point::new(9, 0)),
            Some(Point::new(i32::MAX - 1, 0))
        );
        assert_eq!(edge.local_to_virtual(Point::new(11, 0)), None);
        assert_eq!(edge.local_rect_to_virtual(Rect::new(9, 0, 2, 1)), None);
        assert_eq!(edge.virtual_to_local(Point::new(i32::MIN, 0)), None);
    }

    #[test]
    fn topology_sorts_ids_and_resolves_mixed_dpi_virtual_screen_positions() {
        let topology = topology_fixture();

        assert_eq!(
            topology
                .displays()
                .iter()
                .map(|display| display.id)
                .collect::<Vec<_>>(),
            vec![DisplayId(1), DisplayId(2), DisplayId(3)]
        );
        assert_eq!(topology.primary().id, DisplayId(2));
        assert_eq!(topology.primary().work_area, Rect::new(0, 0, 2560, 1400));
        assert_eq!(
            topology
                .display(DisplayId(3))
                .map(|display| display.scale.dpi()),
            Some(192)
        );
        assert!(topology.display(DisplayId(99)).is_none());

        assert_eq!(
            topology
                .display_at(Point::new(-1920, 120))
                .map(|display| display.id),
            Some(DisplayId(1))
        );
        assert_eq!(
            topology
                .display_at(Point::new(0, 0))
                .map(|display| display.id),
            Some(DisplayId(2))
        );
        assert_eq!(
            topology
                .display_at(Point::new(2559, 1439))
                .map(|display| display.id),
            Some(DisplayId(2))
        );
        assert_eq!(
            topology
                .display_at(Point::new(2560, 0))
                .map(|display| display.id),
            Some(DisplayId(3))
        );
        assert!(topology.display_at(Point::new(-1, 0)).is_none());
        assert!(topology.display_at(Point::new(-1920, 1200)).is_none());
        assert!(topology.display_at(Point::new(2560, 1439)).is_none());
        assert!(topology.display_at(Point::new(3840, 0)).is_none());

        assert_eq!(
            topology
                .display_containing_rect(Rect::new(0, 0, 2560, 1440))
                .map(|display| display.id),
            Some(DisplayId(2))
        );
        assert_eq!(
            topology
                .display_containing_rect(Rect::new(2560, 0, 1280, 1024))
                .map(|display| display.id),
            Some(DisplayId(3))
        );
        assert!(topology
            .display_containing_rect(Rect::new(2559, 0, 2, 1))
            .is_none());
        assert!(topology
            .display_containing_rect(Rect::new(0, 0, 0, 10))
            .is_none());
    }

    #[test]
    fn topology_rejects_malformed_display_descriptors() {
        assert_eq!(DisplayTopology::new(Vec::new()), Err(TopologyError::Empty));

        let duplicate = vec![
            display(1, 0, 0, 800, 600, 96, false),
            display(1, 800, 0, 800, 600, 96, true),
        ];
        assert_eq!(
            DisplayTopology::new(duplicate),
            Err(TopologyError::DuplicateDisplay(DisplayId(1)))
        );

        assert_eq!(
            DisplayTopology::new(vec![display(1, 0, 0, 0, 600, 96, true)]),
            Err(TopologyError::InvalidBounds(DisplayId(1)))
        );

        let mut invalid_bounds = display(2, 0, 0, 800, 600, 96, true);
        invalid_bounds.bounds = Rect::new(i32::MAX, 0, 1, 600);
        assert_eq!(
            DisplayTopology::new(vec![invalid_bounds]),
            Err(TopologyError::InvalidBounds(DisplayId(2)))
        );

        let mut zero_work_area = display(3, 0, 0, 800, 600, 96, true);
        zero_work_area.work_area = Rect::new(0, 0, 800, 0);
        assert_eq!(
            DisplayTopology::new(vec![zero_work_area]),
            Err(TopologyError::InvalidWorkArea(DisplayId(3)))
        );

        let mut oversized_work_area = display(4, 0, 0, 800, 600, 96, true);
        oversized_work_area.work_area = Rect::new(0, 0, u32::MAX, 600);
        assert_eq!(
            DisplayTopology::new(vec![oversized_work_area]),
            Err(TopologyError::InvalidWorkArea(DisplayId(4)))
        );

        let mut outside_work_area = display(5, 0, 0, 800, 600, 96, true);
        outside_work_area.work_area = Rect::new(1, 0, 800, 600);
        assert_eq!(
            DisplayTopology::new(vec![outside_work_area]),
            Err(TopologyError::WorkAreaOutsideDisplay(DisplayId(5)))
        );

        assert_eq!(
            DisplayTopology::new(vec![display(6, 0, 0, 800, 600, 96, false)]),
            Err(TopologyError::MissingPrimary)
        );

        let multiple_primaries = vec![
            display(4, 800, 0, 800, 600, 96, true),
            display(2, 0, 0, 800, 600, 96, true),
        ];
        assert_eq!(
            DisplayTopology::new(multiple_primaries),
            Err(TopologyError::MultiplePrimaries {
                first: DisplayId(2),
                second: DisplayId(4),
            })
        );

        let overlapping = vec![
            display(1, 0, 0, 800, 600, 96, true),
            display(2, 799, 0, 100, 100, 96, false),
        ];
        assert_eq!(
            DisplayTopology::new(overlapping),
            Err(TopologyError::OverlappingDisplays {
                first: DisplayId(1),
                second: DisplayId(2),
            })
        );
    }

    #[test]
    fn topology_accepts_displays_that_only_touch_at_an_edge() {
        let topology = DisplayTopology::new(vec![
            display(1, 0, 0, 800, 600, 96, true),
            display(2, 800, 0, 800, 600, 96, false),
            display(3, 0, 600, 800, 200, 96, false),
        ])
        .expect("edge-adjacent displays do not overlap");

        assert_eq!(topology.displays().len(), 3);
        assert_eq!(
            topology
                .display_at(Point::new(799, 599))
                .map(|display| display.id),
            Some(DisplayId(1))
        );
        assert_eq!(
            topology
                .display_at(Point::new(800, 0))
                .map(|display| display.id),
            Some(DisplayId(2))
        );
        assert_eq!(
            topology
                .display_at(Point::new(0, 600))
                .map(|display| display.id),
            Some(DisplayId(3))
        );
    }

    #[test]
    fn capture_targets_resolve_to_local_and_virtual_pixels() {
        let topology = topology_fixture();

        assert_eq!(
            topology.resolve_capture_target(&CaptureTarget::Display(DisplayId(2))),
            Ok(ResolvedDisplayCapture {
                display: DisplayId(2),
                scale: scale(144),
                local_pixels: Rect::new(0, 0, 2560, 1440),
                virtual_pixels: Rect::new(0, 0, 2560, 1440),
            })
        );

        let left = topology
            .resolve_capture_target(&CaptureTarget::Display(DisplayId(1)))
            .expect("left display exists");
        assert_eq!(left.scale, scale(96));
        assert_eq!(left.local_pixels, Rect::new(0, 0, 1920, 1080));
        assert_eq!(left.virtual_pixels, Rect::new(-1920, 120, 1920, 1080));

        let region = CaptureTarget::Region {
            display: DisplayId(2),
            bounds: Rect::new(10, 20, 300, 200),
        };
        assert_eq!(
            topology.resolve_capture_target(&region),
            Ok(ResolvedDisplayCapture {
                display: DisplayId(2),
                scale: scale(144),
                local_pixels: Rect::new(10, 20, 300, 200),
                virtual_pixels: Rect::new(10, 20, 300, 200),
            })
        );

        let left_region = CaptureTarget::Region {
            display: DisplayId(1),
            bounds: Rect::new(100, 50, 640, 480),
        };
        assert_eq!(
            topology.resolve_capture_target(&left_region),
            Ok(ResolvedDisplayCapture {
                display: DisplayId(1),
                scale: scale(96),
                local_pixels: Rect::new(100, 50, 640, 480),
                virtual_pixels: Rect::new(-1820, 170, 640, 480),
            })
        );

        let far_right = CaptureTarget::Region {
            display: DisplayId(3),
            bounds: Rect::new(10, 20, 100, 50),
        };
        assert_eq!(
            topology
                .resolve_capture_target(&far_right)
                .expect("right display exists")
                .virtual_pixels,
            Rect::new(2570, 20, 100, 50)
        );

        let last_pixel = CaptureTarget::Region {
            display: DisplayId(2),
            bounds: Rect::new(2559, 1439, 1, 1),
        };
        assert_eq!(
            topology
                .resolve_capture_target(&last_pixel)
                .expect("last pixel is inside the display")
                .virtual_pixels,
            Rect::new(2559, 1439, 1, 1)
        );

        let full_as_region = CaptureTarget::Region {
            display: DisplayId(2),
            bounds: Rect::new(0, 0, 2560, 1440),
        };
        assert!(topology.resolve_capture_target(&full_as_region).is_ok());
    }

    #[test]
    fn capture_targets_reject_unknown_empty_and_out_of_bounds_regions() {
        let topology = topology_fixture();
        let display_id = DisplayId(2);

        assert_eq!(
            topology.resolve_capture_target(&CaptureTarget::Display(DisplayId(99))),
            Err(CaptureTargetError::UnknownDisplay(DisplayId(99)))
        );
        assert_eq!(
            topology.resolve_capture_target(&CaptureTarget::Region {
                display: DisplayId(99),
                bounds: Rect::new(0, 0, 0, 10),
            }),
            Err(CaptureTargetError::UnknownDisplay(DisplayId(99)))
        );

        for bounds in [Rect::new(0, 0, 0, 10), Rect::new(0, 0, 10, 0)] {
            assert_eq!(
                topology.resolve_capture_target(&CaptureTarget::Region {
                    display: display_id,
                    bounds,
                }),
                Err(CaptureTargetError::EmptyRegion {
                    display: display_id
                })
            );
        }

        for bounds in [
            Rect::new(-1, 0, 10, 10),
            Rect::new(2551, 0, 10, 10),
            Rect::new(0, 1431, 10, 10),
            Rect::new(2560, 0, 1, 1),
            Rect::new(0, 0, 2561, 10),
        ] {
            assert_eq!(
                topology.resolve_capture_target(&CaptureTarget::Region {
                    display: display_id,
                    bounds,
                }),
                Err(CaptureTargetError::RegionOutsideDisplay {
                    display: display_id,
                    bounds,
                })
            );
        }

        assert_eq!(
            topology.resolve_capture_target(&CaptureTarget::Window(WindowId(5))),
            Err(CaptureTargetError::WindowGeometryUnavailable(WindowId(5)))
        );
    }

    #[test]
    fn mock_display_provider_returns_validated_snapshots() {
        let topology = topology_fixture();
        let mut provider = MockDisplayProvider::from_topology(topology.clone());

        assert_eq!(provider.topology(), &topology);
        assert_eq!(
            provider
                .display_topology()
                .expect("mock provider cannot fail"),
            topology
        );

        let mut rebuilt = MockDisplayProvider::new(vec![
            display(20, 1920, 0, 1920, 1080, 120, false),
            display(10, 0, 0, 1920, 1080, 144, true),
        ])
        .expect("mock fixture should validate");
        let snapshot = rebuilt
            .display_topology()
            .expect("mock provider cannot fail");
        assert_eq!(
            snapshot
                .displays()
                .iter()
                .map(|display| display.id)
                .collect::<Vec<_>>(),
            vec![DisplayId(10), DisplayId(20)]
        );
        assert_eq!(snapshot.primary().id, DisplayId(10));

        assert_eq!(
            MockDisplayProvider::new(vec![display(1, 0, 0, 100, 100, 96, false)]),
            Err(TopologyError::MissingPrimary)
        );
    }

    #[test]
    fn mock_screen_observer_reports_metadata_only_frames() {
        let topology = topology_fixture();
        let mut observer = MockScreenObserver::new(topology.clone());
        assert_eq!(observer.topology(), &topology);

        let target = CaptureTarget::Region {
            display: DisplayId(1),
            bounds: Rect::new(100, 50, 640, 480),
        };
        let observation = observer
            .observe(&target)
            .expect("valid mock region should resolve");
        assert_eq!(observation.target, target);
        assert_eq!(observation.frame.width, 640);
        assert_eq!(observation.frame.height, 480);
        assert_eq!(
            observation.frame.media_type.as_str(),
            MOCK_SCREEN_MEDIA_TYPE
        );
        assert!(observation.frame.bytes.is_empty());

        let display_observation = observer
            .observe(&CaptureTarget::Display(DisplayId(3)))
            .expect("valid mock display should resolve");
        assert_eq!(display_observation.frame.width, 1280);
        assert_eq!(display_observation.frame.height, 1024);
        assert_eq!(
            display_observation.frame.media_type.as_str(),
            MOCK_SCREEN_MEDIA_TYPE
        );

        assert_eq!(
            expect_mock_error(&mut observer, CaptureTarget::Display(DisplayId(99))),
            CaptureTargetError::UnknownDisplay(DisplayId(99))
        );
        assert_eq!(
            expect_mock_error(&mut observer, CaptureTarget::Window(WindowId(4))),
            CaptureTargetError::WindowGeometryUnavailable(WindowId(4))
        );
        assert_eq!(
            expect_mock_error(
                &mut observer,
                CaptureTarget::Region {
                    display: DisplayId(2),
                    bounds: Rect::new(0, 0, 0, 10),
                }
            ),
            CaptureTargetError::EmptyRegion {
                display: DisplayId(2)
            }
        );

        assert_eq!(
            MockScreenObserver::from_displays(vec![display(1, 0, 0, 100, 100, 96, false)]),
            Err(TopologyError::MissingPrimary)
        );
    }
}

#[cfg(test)]
mod observation_v2_tests {
    use super::*;

    fn display(
        id: u64,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        dpi: u32,
        is_primary: bool,
    ) -> DisplayInfo {
        let bounds = Rect::new(x, y, width, height);
        DisplayInfo {
            id: DisplayId(id),
            bounds,
            work_area: bounds,
            scale: DisplayScale::from_dpi(dpi).unwrap(),
            is_primary,
        }
    }

    fn single_topology() -> DisplayTopology {
        DisplayTopology::new(vec![display(1, 0, 0, 1920, 1080, 96, true)]).unwrap()
    }

    fn mixed_topology() -> DisplayTopology {
        DisplayTopology::new(vec![
            display(1, 0, 0, 1920, 1080, 96, true),
            display(2, -2560, -360, 2560, 1440, 144, false),
        ])
        .unwrap()
    }

    fn frame_with(seed: u8) -> ScreenFrame {
        ScreenFrame {
            width: 2,
            height: 2,
            media_type: "image/bgra".into(),
            bytes: vec![seed, 1, 2, 255, 3, 4, 5, 255, 6, 7, 8, 255, 9, 0, 11, 255],
        }
    }

    fn pixels_at(rect: Rect, seed: u8) -> ScopedPixels {
        ScopedPixels {
            frame: frame_with(seed),
            bounds: rect,
        }
    }

    fn window_sample(
        topology_revision: TopologyRevision,
        identity: WindowIdentity,
        bounds: Rect,
        at: u64,
        seed: u8,
    ) -> NewObservation {
        NewObservation {
            target: CaptureTarget::Window(identity.window),
            topology_revision,
            window: Some(identity),
            monitor: Some(DisplayId(1)),
            bounds,
            scale: Some(DisplayScale::default()),
            captured_at: ObservationTime(at),
            pixels: Some(pixels_at(bounds, seed)),
            ui: None,
        }
    }

    fn identity() -> WindowIdentity {
        WindowIdentity::new(WindowId(0x100), 4242, 987_654_321)
    }

    fn session() -> LiveObservation {
        let bounds = Rect::new(100, 100, 2, 2);
        LiveObservation::new(
            CaptureTarget::Window(WindowId(0x100)),
            Some(identity()),
            TopologyRevision(7),
            Some(DisplayId(1)),
            bounds,
            Some(Rect::new(0, 0, 1920, 1080)),
            CadencePolicy::DEFAULT,
            2,
        )
        .unwrap()
    }

    #[test]
    fn identity_requires_every_component() {
        let id = identity();
        assert!(id.matches(WindowId(0x100), 4242, 987_654_321));
        assert!(!id.matches(WindowId(0x101), 4242, 987_654_321));
        assert!(!id.matches(WindowId(0x100), 4243, 987_654_321));
        assert!(!id.matches(WindowId(0x100), 4242, 987_654_322));
        assert!(!id.matches(WindowId(0x100), 4242, 0));
    }

    #[test]
    fn topology_revision_is_stable_and_sensitive_to_layout_and_scale() {
        let base = single_topology();
        let again = single_topology();
        assert_eq!(base.revision(), again.revision());

        let moved = DisplayTopology::new(vec![display(1, 1, 0, 1920, 1080, 96, true)]).unwrap();
        assert_ne!(base.revision(), moved.revision());

        let scaled = DisplayTopology::new(vec![display(1, 0, 0, 1920, 1080, 120, true)]).unwrap();
        assert_ne!(base.revision(), scaled.revision());

        let wider = DisplayTopology::new(vec![display(1, 0, 0, 1921, 1080, 96, true)]).unwrap();
        assert_ne!(base.revision(), wider.revision());

        let mixed = mixed_topology();
        assert_ne!(base.revision(), mixed.revision());
        assert_eq!(mixed.revision(), mixed_topology().revision());
    }

    #[test]
    fn topology_role_and_diff_report_membership_geometry_and_primary() {
        let base = mixed_topology();
        assert_eq!(base.role(DisplayId(1)), Some(DisplayRole::Primary));
        assert_eq!(base.role(DisplayId(2)), Some(DisplayRole::Secondary));
        assert_eq!(base.role(DisplayId(9)), None);
        assert!(base.diff(&mixed_topology()).is_empty());
        assert!(!base.diff(&mixed_topology()).invalidates_observations());

        // Secondary monitor moved and re-scaled.
        let moved = DisplayTopology::new(vec![
            display(1, 0, 0, 1920, 1080, 96, true),
            display(2, -2560, 0, 2560, 1440, 120, false),
        ])
        .unwrap();
        let diff = base.diff(&moved);
        assert_eq!(diff.changed, vec![DisplayId(2)]);
        assert!(diff.added.is_empty() && diff.removed.is_empty());
        assert!(!diff.primary_changed);
        assert!(diff.invalidates_observations());

        // Hot unplug of the secondary monitor.
        let unplugged = single_topology();
        let diff = base.diff(&unplugged);
        assert_eq!(diff.removed, vec![DisplayId(2)]);
        assert!(diff.changed.is_empty() && diff.added.is_empty());
        assert!(!diff.primary_changed);

        // Hot plug of a third display.
        let mut three = mixed_topology();
        let mut displays = three.displays().to_vec();
        displays.push(display(3, 1920, 0, 1280, 1024, 96, false));
        three = DisplayTopology::new(displays).unwrap();
        let diff = base.diff(&three);
        assert_eq!(diff.added, vec![DisplayId(3)]);

        // Primary changed to the other display.
        let new_primary = DisplayTopology::new(vec![
            display(1, 0, 0, 1920, 1080, 96, false),
            display(2, -2560, -360, 2560, 1440, 144, true),
        ])
        .unwrap();
        let diff = base.diff(&new_primary);
        assert!(diff.primary_changed);
        assert_eq!(diff.changed, vec![DisplayId(1), DisplayId(2)]);
        assert!(diff.invalidates_observations());
    }

    #[test]
    fn topology_tracker_reports_initial_unchanged_changed_and_hotplug() {
        let mut tracker = TopologyTracker::new();
        assert!(tracker.current().is_none());
        let base = mixed_topology();
        let revision = base.revision();
        assert_eq!(
            tracker.update(base.clone(), ObservationTime(10)),
            TopologyUpdate::Initial(revision)
        );
        assert_eq!(tracker.current().unwrap().observed_at, ObservationTime(10));
        assert_eq!(
            tracker.update(base.clone(), ObservationTime(20)),
            TopologyUpdate::Unchanged(revision)
        );
        assert_eq!(tracker.current().unwrap().observed_at, ObservationTime(20));

        let changed = DisplayTopology::new(vec![
            display(1, 0, 0, 1920, 1080, 120, true),
            display(2, -2560, -360, 2560, 1440, 144, false),
        ])
        .unwrap();
        match tracker.update(changed.clone(), ObservationTime(30)) {
            TopologyUpdate::Changed {
                previous,
                current,
                diff,
            } => {
                assert_eq!(previous, revision);
                assert_eq!(current, changed.revision());
                assert_eq!(diff.changed, vec![DisplayId(1)]);
                assert!(diff.invalidates_observations());
            }
            other => panic!("expected change, got {other:?}"),
        }

        let removed = single_topology();
        match tracker.update(removed, ObservationTime(40)) {
            TopologyUpdate::Changed { diff, .. } => {
                assert_eq!(diff.removed, vec![DisplayId(2)])
            }
            other => panic!("expected hot-unplug change, got {other:?}"),
        }
    }

    #[test]
    fn frame_validation_rejects_geometry_mismatch_and_blank_captures() {
        let bounds = Rect::new(10, 20, 2, 2);
        let ok = frame_with(1);
        let sig = validate_frame(&ok, bounds).unwrap();
        assert_eq!(sig, ok.signature());
        assert_ne!(sig, frame_with(2).signature());

        let wrong_bounds = Rect::new(10, 20, 3, 2);
        assert_eq!(
            validate_frame(&ok, wrong_bounds),
            Err(ObservationIssue::GeometryMismatch)
        );
        assert_eq!(
            validate_frame(&ok, Rect::new(10, 20, 0, 0)),
            Err(ObservationIssue::GeometryMismatch)
        );

        let mut short = ok.clone();
        short.bytes.pop();
        assert_eq!(
            validate_frame(&short, bounds),
            Err(ObservationIssue::GeometryMismatch)
        );

        let blank = ScreenFrame {
            width: 2,
            height: 2,
            media_type: "image/bgra".into(),
            bytes: vec![9; 16],
        };
        assert_eq!(
            validate_frame(&blank, bounds),
            Err(ObservationIssue::BlankCapture)
        );

        // Alpha-only differences are still blank: the hidden RGB content is uniform.
        let mut alpha_only = ScreenFrame {
            width: 2,
            height: 2,
            media_type: "image/bgra".into(),
            bytes: vec![0; 16],
        };
        alpha_only.bytes[3] = 255;
        alpha_only.bytes[15] = 128;
        assert_eq!(
            validate_frame(&alpha_only, bounds),
            Err(ObservationIssue::BlankCapture)
        );

        let empty = ScreenFrame {
            width: 2,
            height: 2,
            media_type: "image/png".into(),
            bytes: Vec::new(),
        };
        assert_eq!(
            validate_frame(&empty, bounds),
            Err(ObservationIssue::BlankCapture)
        );
    }

    #[test]
    fn debug_output_never_contains_pixels_or_ui_text() {
        let pixels = pixels_at(Rect::new(0, 0, 2, 2), 77);
        let debug = format!("{pixels:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("77"));

        let element = UiElement {
            role: UiRole::Button,
            name: "secret-canary-123".into(),
            bounds: Rect::new(1, 2, 30, 40),
            enabled: true,
            offscreen: false,
            focused: false,
            password: false,
            selected: None,
            toggled: None,
            expanded: None,
            patterns: UiPatternSet::INVOKE,
        };
        let debug = format!("{element:?}");
        assert!(debug.contains("Button"));
        assert!(!debug.contains("secret-canary-123"));
        assert!(UiPatternSet::INVOKE
            .union(UiPatternSet::TOGGLE)
            .contains(UiPatternSet::TOGGLE));
        assert!(!UiPatternSet::INVOKE.contains(UiPatternSet::TOGGLE));
        assert!(UiPatternSet::empty().is_empty());
        assert_eq!(UiPatternSet::from_bits(5).bits(), 5);
        assert_eq!(
            UiPatternSet::INVOKE | UiPatternSet::SCROLL,
            UiPatternSet::from_bits(1 | 64)
        );
        let op = ObservationOutcome::Unknown(ObservationIssue::BlankCapture);
        assert!(op.record().is_none());
        assert_eq!(op.issue(), Some(ObservationIssue::BlankCapture));
        assert!(!op.is_observed());
        assert!(ObservationIssue::ProtectedSurface
            .to_string()
            .contains("protected"));
    }

    #[test]
    fn cadence_validates_bounds_and_backs_off_to_maximum() {
        assert!(CadencePolicy::DEFAULT.is_valid());
        assert!(AdaptiveCadence::new(CadencePolicy {
            active_ms: 0,
            ..CadencePolicy::DEFAULT
        })
        .is_none());
        assert!(AdaptiveCadence::new(CadencePolicy {
            active_ms: 2000,
            idle_ms: 1000,
            ..CadencePolicy::DEFAULT
        })
        .is_none());
        assert!(AdaptiveCadence::new(CadencePolicy {
            max_ms: 60_001,
            ..CadencePolicy::DEFAULT
        })
        .is_none());
        assert!(AdaptiveCadence::new(CadencePolicy {
            backoff_step_ms: 0,
            ..CadencePolicy::DEFAULT
        })
        .is_none());

        let mut cadence = AdaptiveCadence::new(CadencePolicy::DEFAULT).unwrap();
        assert!(cadence.is_due(0));
        assert_eq!(cadence.record(100, true), 350);
        assert_eq!(cadence.interval_ms(), 250);
        assert!(!cadence.is_due(349));
        assert!(cadence.is_due(350));
        assert_eq!(cadence.record(350, false), 1350);
        assert_eq!(cadence.interval_ms(), 1000);
        assert_eq!(cadence.record(1350, false), 2850);
        assert_eq!(cadence.interval_ms(), 1500);
        assert_eq!(cadence.record(2850, false), 4850);
        assert_eq!(cadence.interval_ms(), 2000);
        assert_eq!(cadence.record(4850, false), 7350);
        assert_eq!(cadence.interval_ms(), 2500);
        assert_eq!(cadence.record(7350, false), 10350);
        assert_eq!(cadence.interval_ms(), 3000);
        assert_eq!(cadence.record(10350, false), 13850);
        assert_eq!(cadence.interval_ms(), 3500);
        assert_eq!(cadence.record(13850, false), 17850);
        assert_eq!(cadence.interval_ms(), 4000);
        assert_eq!(cadence.record(17850, false), 21850);
        assert_eq!(cadence.record(21850, false), 25850);
        // A change returns to the active interval immediately.
        assert_eq!(cadence.record(25850, true), 26100);
        assert_eq!(cadence.interval_ms(), 250);
        cadence.reset();
        assert!(cadence.is_due(0));
        assert_eq!(cadence.next_due_ms(), None);
    }

    #[test]
    fn live_session_assigns_revisions_detects_changes_and_bounds_buffer() {
        let mut live = session();
        assert_eq!(live.capacity(), 2);
        assert!(live.is_active());
        assert!(live.is_empty());
        assert!(live.is_due(0));
        let bounds = live.bounds();
        let id = identity();

        let first = live
            .accept(window_sample(TopologyRevision(7), id, bounds, 100, 1))
            .unwrap();
        assert_eq!(first.revision, ObservationRevision(1));
        assert!(first.first && first.changed);
        assert_eq!(first.interval_ms, 250);
        assert_eq!(first.next_due_ms, 350);
        let latest = live.latest().unwrap();
        assert_eq!(latest.meta.revision, ObservationRevision(1));
        assert_eq!(latest.meta.window, Some(id));
        assert_eq!(latest.meta.monitor, Some(DisplayId(1)));
        assert_eq!(latest.meta.topology_revision, TopologyRevision(7));
        assert_eq!(latest.meta.bounds, bounds);
        assert_eq!(latest.meta.captured_at, ObservationTime(100));
        assert!(latest.pixels.is_observed() && latest.ui.issue().is_none());
        assert!(matches!(latest.ui, ChannelState::NotRequested));
        assert!(!live.is_due(349));
        assert!(live.is_due(350));

        // Identical pixels: not a change, cadence goes idle.
        let same = live
            .accept(window_sample(TopologyRevision(7), id, bounds, 350, 1))
            .unwrap();
        assert_eq!(same.revision, ObservationRevision(2));
        assert!(!same.changed && !same.first);
        assert_eq!(same.interval_ms, 1000);
        assert_eq!(same.next_due_ms, 1350);

        // Changed pixels and bounded ring: oldest record is evicted.
        let changed = live
            .accept(window_sample(TopologyRevision(7), id, bounds, 1400, 2))
            .unwrap();
        assert_eq!(changed.revision, ObservationRevision(3));
        assert!(changed.changed);
        assert_eq!(changed.interval_ms, 250);
        assert_eq!(live.len(), 2);
        assert_eq!(live.latest().unwrap().meta.revision, ObservationRevision(3));
        let revisions: Vec<u64> = live.records().map(|r| r.meta.revision.0).collect();
        assert_eq!(revisions, vec![2, 3]);
        assert_eq!(
            live.fresh(ObservationRevision(1), 1500, 5000).unwrap_err(),
            ObservationReject::UnknownRevision
        );
        assert!(live.fresh(ObservationRevision(3), 1500, 100).is_ok());
        assert_eq!(
            live.fresh(ObservationRevision(3), 1600, 100).unwrap_err(),
            ObservationReject::Expired
        );
    }

    #[test]
    fn live_session_rejects_stale_blank_scope_and_target_mismatches() {
        let mut live = session();
        let bounds = live.bounds();
        let id = identity();
        live.accept(window_sample(TopologyRevision(7), id, bounds, 500, 1))
            .unwrap();

        // Older timestamp than the last accepted sample is stale.
        assert_eq!(
            live.accept(window_sample(TopologyRevision(7), id, bounds, 499, 2))
                .unwrap_err(),
            ObservationReject::StaleTimestamp
        );
        assert!(live.is_active());
        assert_eq!(live.len(), 1);

        // Uniform blank frame is rejected without changing the session.
        let mut sample = window_sample(TopologyRevision(7), id, bounds, 600, 1);
        sample.pixels = Some(ScopedPixels {
            frame: ScreenFrame {
                width: 2,
                height: 2,
                media_type: "image/bgra".into(),
                bytes: vec![1; 16],
            },
            bounds,
        });
        assert_eq!(
            live.accept(sample).unwrap_err(),
            ObservationReject::BlankCapture
        );
        assert!(live.is_active());

        // Frame geometry must match declared bounds.
        let mut sample = window_sample(TopologyRevision(7), id, bounds, 600, 1);
        sample.pixels = Some(ScopedPixels {
            frame: frame_with(1),
            bounds: Rect::new(100, 100, 3, 2),
        });
        assert_eq!(
            live.accept(sample).unwrap_err(),
            ObservationReject::GeometryMismatch
        );
        assert!(live.is_active());

        // No channels at all.
        let mut sample = window_sample(TopologyRevision(7), id, bounds, 600, 1);
        sample.pixels = None;
        assert_eq!(
            live.accept(sample).unwrap_err(),
            ObservationReject::EmptyObservation
        );

        // Different target.
        let mut sample = window_sample(TopologyRevision(7), id, bounds, 600, 2);
        sample.target = CaptureTarget::Window(WindowId(0x999));
        assert_eq!(
            live.accept(sample).unwrap_err(),
            ObservationReject::TargetMismatch
        );
        assert!(live.is_active());

        // UI-only observation is accepted and counts as changed.
        let mut sample = window_sample(TopologyRevision(7), id, bounds, 700, 1);
        sample.pixels = None;
        sample.ui = Some(UiObservation {
            elements: vec![UiElement {
                role: UiRole::Text,
                name: "sample".into(),
                bounds,
                enabled: true,
                offscreen: false,
                focused: false,
                password: false,
                selected: None,
                toggled: None,
                expanded: None,
                patterns: UiPatternSet::TEXT,
            }],
            truncated: false,
        });
        let advance = live.accept(sample).unwrap();
        assert!(advance.changed);
        let latest = live.latest().unwrap();
        assert!(latest.ui.is_observed());
        assert!(matches!(latest.pixels, ChannelState::NotRequested));
    }

    #[test]
    fn live_session_rejects_outside_scope_without_invalidating() {
        let mut live = session();
        let id = identity();
        // Allowed region does not contain the bound sample bounds.
        let live_ok = session();
        assert!(live_ok.is_active());
        // Craft a session whose allowed region is narrower than the bound area.
        let narrow = LiveObservation::new(
            CaptureTarget::Window(WindowId(0x100)),
            Some(id),
            TopologyRevision(7),
            Some(DisplayId(1)),
            Rect::new(100, 100, 2, 2),
            None,
            CadencePolicy::DEFAULT,
            2,
        )
        .unwrap();
        assert!(narrow.is_active());
        let outside = window_sample(TopologyRevision(7), id, Rect::new(100, 100, 2, 2), 10, 1);
        // Changing allowed bounds after creation is impossible; creation itself
        // rejects an allowed rectangle that does not contain the bound area.
        assert!(LiveObservation::new(
            CaptureTarget::Window(WindowId(0x100)),
            Some(id),
            TopologyRevision(7),
            Some(DisplayId(1)),
            Rect::new(100, 100, 2, 2),
            Some(Rect::new(0, 0, 50, 50)),
            CadencePolicy::DEFAULT,
            2,
        )
        .is_none());
        // A sample with target outside scope is rejected by target mismatch.
        let mut sample = outside.clone();
        sample.target = CaptureTarget::Window(WindowId(0x101));
        assert_eq!(
            live.accept(sample).unwrap_err(),
            ObservationReject::TargetMismatch
        );
        assert!(live.is_active());

        // Window targets require an identity; non-window targets reject one.
        assert!(LiveObservation::new(
            CaptureTarget::Window(WindowId(1)),
            None,
            TopologyRevision(7),
            None,
            Rect::new(0, 0, 2, 2),
            None,
            CadencePolicy::DEFAULT,
            1,
        )
        .is_none());
        assert!(LiveObservation::new(
            CaptureTarget::Region {
                display: DisplayId(1),
                bounds: Rect::new(0, 0, 2, 2),
            },
            Some(identity()),
            TopologyRevision(7),
            Some(DisplayId(1)),
            Rect::new(0, 0, 2, 2),
            None,
            CadencePolicy::DEFAULT,
            1,
        )
        .is_none());
        // Capacity is clamped to the hard bound and zero is never stored.
        let region = CaptureTarget::Region {
            display: DisplayId(1),
            bounds: Rect::new(0, 0, 2, 2),
        };
        let capped = LiveObservation::new(
            region,
            None,
            TopologyRevision(7),
            Some(DisplayId(1)),
            Rect::new(0, 0, 2, 2),
            None,
            CadencePolicy::DEFAULT,
            usize::MAX,
        )
        .unwrap();
        assert_eq!(capped.capacity(), MAX_OBSERVATION_RECORDS);
        let minimum = LiveObservation::new(
            region,
            None,
            TopologyRevision(7),
            Some(DisplayId(1)),
            Rect::new(0, 0, 2, 2),
            None,
            CadencePolicy::DEFAULT,
            0,
        )
        .unwrap();
        assert_eq!(minimum.capacity(), 1);
    }

    #[test]
    fn identity_reuse_geometry_topology_and_monitor_changes_invalidate_mapping() {
        let bounds = Rect::new(100, 100, 2, 2);

        // Reused HWND/PID with a different creation time invalidates and clears.
        let mut live = session();
        live.accept(window_sample(
            TopologyRevision(7),
            identity(),
            bounds,
            100,
            1,
        ))
        .unwrap();
        let reused = WindowIdentity::new(WindowId(0x100), 4242, 111);
        assert_eq!(
            live.accept(window_sample(TopologyRevision(7), reused, bounds, 200, 2))
                .unwrap_err(),
            ObservationReject::IdentityChanged
        );
        assert_eq!(live.state(), LiveObservationState::Invalidated);
        assert!(live.is_empty());
        assert_eq!(live.epoch(), 2);
        assert_eq!(
            live.fresh(ObservationRevision(1), 200, 1000).unwrap_err(),
            ObservationReject::NotActive(LiveObservationState::Invalidated)
        );
        // Invalidated sessions need a new authorized observation.
        assert_eq!(
            live.accept(window_sample(TopologyRevision(7), reused, bounds, 200, 2))
                .unwrap_err(),
            ObservationReject::NotActive(LiveObservationState::Invalidated)
        );
        assert!(live.resume().is_err());

        // Geometry change: old mapping is dropped and cannot be reused.
        let mut live = session();
        live.accept(window_sample(
            TopologyRevision(7),
            identity(),
            bounds,
            100,
            1,
        ))
        .unwrap();
        let moved = Rect::new(300, 300, 2, 2);
        let mut sample = window_sample(TopologyRevision(7), identity(), moved, 200, 2);
        sample.target = CaptureTarget::Window(WindowId(0x100));
        assert_eq!(
            live.accept(sample).unwrap_err(),
            ObservationReject::GeometryMismatch
        );
        assert_eq!(live.state(), LiveObservationState::Invalidated);
        assert!(live.is_empty());
        assert!(live.latest().is_none());

        // Topology revision change invalidates.
        let mut live = session();
        live.accept(window_sample(
            TopologyRevision(7),
            identity(),
            bounds,
            100,
            1,
        ))
        .unwrap();
        assert_eq!(
            live.accept(window_sample(
                TopologyRevision(8),
                identity(),
                bounds,
                200,
                2
            ))
            .unwrap_err(),
            ObservationReject::TopologyChanged
        );
        assert_eq!(live.state(), LiveObservationState::Invalidated);
        assert!(live.is_empty());

        // Monitor reassociation invalidates.
        let mut live = session();
        live.accept(window_sample(
            TopologyRevision(7),
            identity(),
            bounds,
            100,
            1,
        ))
        .unwrap();
        let mut sample = window_sample(TopologyRevision(7), identity(), bounds, 200, 2);
        sample.monitor = Some(DisplayId(2));
        assert_eq!(
            live.accept(sample).unwrap_err(),
            ObservationReject::MonitorChanged
        );
        assert_eq!(live.state(), LiveObservationState::Invalidated);
        assert!(live.is_empty());
    }

    #[test]
    fn pause_resume_revoke_cancel_close_admission_and_clear_frames() {
        let bounds = Rect::new(100, 100, 2, 2);
        let mut live = session();
        live.accept(window_sample(
            TopologyRevision(7),
            identity(),
            bounds,
            100,
            1,
        ))
        .unwrap();

        live.pause().unwrap();
        assert_eq!(live.state(), LiveObservationState::Paused);
        assert_eq!(live.len(), 1, "pause keeps buffered frames for inspection");
        assert!(!live.is_due(1000));
        assert_eq!(
            live.accept(window_sample(
                TopologyRevision(7),
                identity(),
                bounds,
                200,
                2
            ))
            .unwrap_err(),
            ObservationReject::NotActive(LiveObservationState::Paused)
        );
        // A paused session's fresh record remains inspectable.
        assert!(live.fresh(ObservationRevision(1), 200, 1000).is_ok());
        live.pause().unwrap();
        live.resume().unwrap();
        assert!(live.is_active());
        assert!(
            live.is_due(0),
            "resume resets cadence so sampling can restart"
        );
        assert_eq!(
            live.accept(window_sample(
                TopologyRevision(7),
                identity(),
                bounds,
                200,
                2
            ))
            .unwrap()
            .revision,
            ObservationRevision(2)
        );

        live.revoke();
        assert_eq!(live.state(), LiveObservationState::Revoked);
        assert!(live.is_empty());
        assert_eq!(
            live.accept(window_sample(
                TopologyRevision(7),
                identity(),
                bounds,
                300,
                1
            ))
            .unwrap_err(),
            ObservationReject::NotActive(LiveObservationState::Revoked)
        );
        assert!(live.resume().is_err());
        live.revoke();
        live.cancel();
        assert_eq!(live.state(), LiveObservationState::Cancelled);

        let mut live = session();
        live.accept(window_sample(
            TopologyRevision(7),
            identity(),
            bounds,
            100,
            1,
        ))
        .unwrap();
        live.cancel();
        assert_eq!(live.state(), LiveObservationState::Cancelled);
        assert!(live.is_empty());
        assert_eq!(
            live.fresh(ObservationRevision(1), 100, 1000).unwrap_err(),
            ObservationReject::NotActive(LiveObservationState::Cancelled)
        );
        assert_eq!(
            live.accept(window_sample(
                TopologyRevision(7),
                identity(),
                bounds,
                200,
                1
            ))
            .unwrap_err(),
            ObservationReject::NotActive(LiveObservationState::Cancelled)
        );
        assert!(live.pause().is_err());
    }

    #[test]
    fn clock_is_monotonic() {
        let clock = ObservationClock::new();
        let a = clock.now();
        let b = clock.now();
        assert!(b >= a);
        assert!(ObservationTime(5) > ObservationTime(4));
    }
}
