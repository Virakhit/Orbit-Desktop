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
                    return Err(TopologyError::MultiplePrimaries {
                        first,
                        second: id,
                    });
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
            CaptureTarget::Window(id) => {
                Err(CaptureTargetError::WindowGeometryUnavailable(id))
            }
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
        assert_eq!(
            DisplayScale::DEFAULT.dip_rect_to_pixel_rect(local),
            None
        );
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
            topology.display(DisplayId(3)).map(|display| display.scale.dpi()),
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

        for bounds in [
            Rect::new(0, 0, 0, 10),
            Rect::new(0, 0, 10, 0),
        ] {
            assert_eq!(
                topology.resolve_capture_target(&CaptureTarget::Region {
                    display: display_id,
                    bounds,
                }),
                Err(CaptureTargetError::EmptyRegion { display: display_id })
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
            expect_mock_error(
                &mut observer,
                CaptureTarget::Display(DisplayId(99))
            ),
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
