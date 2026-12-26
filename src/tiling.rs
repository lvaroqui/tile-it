//! The tiles covering the floor: how they are laid, and where that puts them.

use std::ops::{Range, RangeInclusive};
use std::rc::Rc;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use serde::{Deserialize, Serialize};

use crate::geometry::{Point, Vector, crosses_box, encloses, signed_area};
use crate::{FloorPlan, Region, Rotation};

mod offcuts;

/// How the floor is tiled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tiling {
    pub tile: Tile,
    /// Width of the joint between two tiles, in millimeters. There is none
    /// along the edges of the floor.
    pub joint: f64,
    /// Width of what the saw takes away between two pieces cut out of the same
    /// tile, in millimeters.
    pub saw: f64,
    /// Direction of the rows, in degrees from the horizontal, growing
    /// clockwise on screen.
    pub angle: f64,
    /// How much is cut off the length of the first tile, at the start of the
    /// first row, in millimeters. The other rows move along with it, whatever
    /// the pattern.
    pub length_cut: f64,
    /// How much is cut off the width of the first row, on the side it starts
    /// from, in millimeters. The other rows move along with it, whatever the
    /// pattern.
    pub width_cut: f64,
    pub pattern: PatternSettings,
}

/// The shape of a tile, in millimeters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Tile {
    /// Side along the rows, whether or not it is the longest.
    pub length: f64,
    /// Side across the rows.
    pub width: f64,
}

impl Tile {
    /// Surface of the tile, in square millimeters.
    pub fn area(self) -> f64 {
        self.length * self.width
    }
}

/// The pattern in use, and the settings of every pattern: those of the others
/// are kept for when they are selected again.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PatternSettings {
    #[serde(rename = "type")]
    pub selected: Pattern,
    pub offset: Offset,
    pub offcuts: Offcuts,
}

/// How the tiles are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Pattern {
    /// All rows are aligned.
    #[default]
    Grid,
    /// Each row is shifted from the previous one, always the same way.
    Offset,
    /// Each row starts with what is left of the tile that ended a previous one,
    /// or with a new tile where that would be worse.
    Offcuts,
}

/// Settings of [`Pattern::Offset`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Offset {
    /// From a row to the next, in percents of a tile and its joint.
    pub shift: f64,
}

impl Default for Offset {
    fn default() -> Self {
        Self { shift: 50.0 }
    }
}

/// Settings of [`Pattern::Offcuts`]: what each row aims for, and gets as close
/// to as it can.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Offcuts {
    /// Shortest length of the first and the last piece of a row, along their
    /// longest side, in millimeters.
    pub min_length: f64,
    /// Shortest distance along the rows between the joints of a row and those
    /// of the previous one, in millimeters.
    pub min_spacing: f64,
}

impl Default for Offcuts {
    fn default() -> Self {
        Self {
            min_length: 300.0,
            min_spacing: 200.0,
        }
    }
}

/// Where a pattern puts a tile, in the frame of the rows: `x` along them, `y`
/// across them, and the origin where the tiling starts.
struct Placement {
    /// The corner of the tile with the lowest coordinates.
    at: Point,
    /// The part of the floor to cut the tile to, for a tile that is only for
    /// this part. The others are cut to the whole floor.
    slice: Option<Rc<RowFloor>>,
    /// The placement of the tile it is cut out of, by its index, when the
    /// pattern tells: the same for all those cut out of this tile, itself
    /// included.
    cut_from: Option<usize>,
}

impl PatternSettings {
    /// Where to put the tiles for them to cover the floor. Some may be out of
    /// it.
    ///
    /// `overrun`: the edges of the room the floor goes past.
    fn place(
        self,
        floor: &RowFloor,
        tile: Tile,
        joint: f64,
        saw: f64,
        length_cut: f64,
        overrun: Vec<(Point, Point)>,
    ) -> Vec<Placement> {
        let shifted = |shift: f64| {
            (shifted_rows(floor, tile, joint, shift).into_iter())
                .map(|at| Placement {
                    at,
                    slice: None,
                    cut_from: None,
                })
                .collect()
        };
        match self.selected {
            Pattern::Grid => shifted(0.0),
            Pattern::Offset => shifted(self.offset.shift / 100.0),
            Pattern::Offcuts => offcuts::place(
                floor,
                &offcuts::Rules {
                    tile,
                    joint,
                    saw,
                    length_cut,
                    overrun,
                    targets: self.offcuts,
                },
            ),
        }
    }
}

/// The multiples of `step` to start from to cover from `min` to `max`.
fn steps(min: f64, max: f64, step: f64) -> Range<i64> {
    (min / step).floor() as i64..(max / step).ceil() as i64
}

/// Rows each starting `shift` further than the previous one, as a ratio of a
/// tile and its joint.
fn shifted_rows(floor: &RowFloor, tile: Tile, joint: f64, shift: f64) -> Vec<Point> {
    let (column_step, row_step) = (tile.length + joint, tile.width + joint);
    steps(floor.min.y, floor.max.y, row_step)
        .flat_map(|row| {
            let start = (row as f64 * shift).rem_euclid(1.0) * column_step;
            steps(floor.min.x - start, floor.max.x - start, column_step).map(move |column| {
                Point::new(start + column as f64 * column_step, row as f64 * row_step)
            })
        })
        .collect()
}

impl Default for Tiling {
    fn default() -> Self {
        Self {
            tile: Tile {
                length: 1200.0,
                width: 200.0,
            },
            joint: 0.0,
            saw: 3.0,
            angle: 0.0,
            length_cut: 0.0,
            width_cut: 0.0,
            pattern: PatternSettings::default(),
        }
    }
}

impl Tiling {
    /// Bounds of both sides of a tile: smaller ones would be too many.
    pub const SIDE_RANGE: RangeInclusive<f64> = 50.0..=3000.0;
    pub const JOINT_RANGE: RangeInclusive<f64> = 0.0..=20.0;
    pub const SAW_RANGE: RangeInclusive<f64> = 0.0..=10.0;
    /// The other half turn gives the same rows.
    pub const ANGLE_RANGE: RangeInclusive<f64> = 0.0..=180.0;

    /// Bounds of [`Tiling::length_cut`]: cutting off more is starting with the
    /// next tile.
    pub fn length_cut_range(&self) -> RangeInclusive<f64> {
        0.0..=self.tile.length
    }

    /// Bounds of [`Tiling::width_cut`]: cutting off more is starting with the
    /// next row.
    pub fn width_cut_range(&self) -> RangeInclusive<f64> {
        0.0..=self.tile.width
    }

    /// Turn the rows along with the room.
    pub(crate) fn rotate(&mut self, rotation: Rotation) {
        if rotation != Rotation::Half {
            self.angle = (self.angle + 90.0).rem_euclid(180.0);
        }
    }
}

/// Where the tiles are on the floor.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    /// Where the corner of the first tile is. `None` without any floor.
    pub start: Option<Point>,
    pub tiles: Vec<LaidTile>,
    /// How many tiles it takes, cutting several pieces out of the same tile
    /// where possible.
    ///
    /// No piece is turned, which would put the clips of its sides the wrong way
    /// around. A better choice of the pieces to cut together may exist.
    pub needed: usize,
    /// The tiles to cut, in the order of their first pieces.
    pub cut: Vec<CutTile>,
}

/// A tile to cut.
#[derive(Debug, Clone, PartialEq)]
pub struct CutTile {
    /// From one, in the order of the tiles to cut.
    pub number: usize,
    /// In the order they are laid: along each row, one row after another.
    pub pieces: Vec<CutPiece>,
}

/// A piece cut out of a tile.
#[derive(Debug, Clone, PartialEq)]
pub struct CutPiece {
    /// Index in [`Layout::tiles`] of where it is laid.
    pub tile: usize,
    /// Index in [`LaidTile::pieces`].
    pub piece: usize,
    /// Where to cut it, on a tile seen from above with its length going right
    /// from the origin, and its width down.
    pub in_tile: Region,
}

/// A side of a piece whose length is needed to cut it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measure {
    /// Its ends, in the frame of [`CutPiece::in_tile`].
    pub start: Point,
    pub end: Point,
    /// The vector of length one across the side, going out of the piece.
    pub outward: Vector,
    /// Whether it is along a side of the tile, as opposed to made by the saw.
    pub on_tile_side: bool,
}

impl Measure {
    /// In millimeters.
    pub fn length(&self) -> f64 {
        self.start.distance(self.end)
    }
}

impl CutPiece {
    /// The sides to measure to cut the piece out of `tile`.
    ///
    /// Those going from one side of the tile straight to the other are left
    /// out, being as long as the tile is, and so is one of two opposite sides
    /// when they are the same.
    pub fn measures(&self, tile: Tile) -> Vec<Measure> {
        let same = |a: f64, b: f64| (a - b).abs() < NEGLIGIBLE_LENGTH;
        let region = &self.in_tile;
        let has_opposite_sides = region.boundary.len() == 4 && region.holes.is_empty();
        let mut measures: Vec<Measure> = Vec::new();
        let contours = std::iter::once((&region.boundary, 1.0))
            .chain(region.holes.iter().map(|hole| (hole, -1.0)));
        for (contour, side) in contours {
            // The perpendicular goes inside a loop with a positive area, and
            // inside a hole is out of the piece.
            let outward = -signed_area(contour).signum() * side;
            let ends = contour.iter().cycle().skip(1);
            for (&start, &end) in contour.iter().zip(ends) {
                let Some(along) = (end - start).normalized() else {
                    continue;
                };
                let length = start.distance(end);
                let is_full = (same(start.y, end.y) && same(length, tile.length))
                    || (same(start.x, end.x) && same(length, tile.width));
                let is_repeated = has_opposite_sides
                    && measures.iter().any(|measured| {
                        // The same length, and across the same direction.
                        same(measured.length(), length)
                            && measured.outward.dot(along).abs() * length < NEGLIGIBLE_LENGTH
                    });
                if length < NEGLIGIBLE_LENGTH || is_full || is_repeated {
                    continue;
                }
                let both_at = |a: f64, b: f64, at: f64| same(a, at) && same(b, at);
                measures.push(Measure {
                    start,
                    end,
                    outward: along.perpendicular() * outward,
                    on_tile_side: both_at(start.x, end.x, 0.0)
                        || both_at(start.x, end.x, tile.length)
                        || both_at(start.y, end.y, 0.0)
                        || both_at(start.y, end.y, tile.width),
                });
            }
        }
        measures
    }
}

impl Layout {
    pub fn whole_count(&self) -> usize {
        self.tiles.iter().filter(|tile| !tile.is_cut).count()
    }

    pub fn cut_count(&self) -> usize {
        self.tiles.len() - self.whole_count()
    }

    /// Where a piece is on the floor.
    pub fn region(&self, piece: &CutPiece) -> &Region {
        &self.tiles[piece.tile].pieces[piece.piece]
    }

    /// The cut piece at a point of the floor, if any: the tile it is cut out
    /// of, and its index in the pieces of this tile.
    pub fn cut_at(&self, point: Point) -> Option<(&CutTile, usize)> {
        self.cut.iter().find_map(|cut| {
            let at_point = |piece: &CutPiece| self.region(piece).contains(point);
            Some((cut, cut.pieces.iter().position(at_point)?))
        })
    }
}

/// A tile on the floor.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidTile {
    /// What is left of the tile inside the floor, in several pieces when
    /// something stands across it.
    pub pieces: Vec<Region>,
    pub is_cut: bool,
}

/// The tiles and the floor overlapping by less than this many millimeters only
/// do so from rounding.
const NEGLIGIBLE_OVERLAP: f64 = 1e-3;
/// Lengths closer than this many millimeters are measured as the same.
const NEGLIGIBLE_LENGTH: f64 = 0.05;
/// Pieces and cuts under this many square millimeters are nothing.
const NEGLIGIBLE_AREA: f64 = 1.0;
/// Under this sine, a direction is across another.
const ACROSS_SINE: f64 = 1e-6;

/// The frame of the rows. Its axes go from the corner the tiling starts from
/// toward the inside of the room, so it may be mirrored.
struct Frame {
    origin: Point,
    along: Vector,
    across: Vector,
    /// Whether each axis is the opposite of the one given by the angle.
    flipped: [bool; 2],
}

impl Frame {
    fn new(origin: Point, inward: Vector, angle: f64) -> Self {
        let (sin, cos) = angle.to_radians().sin_cos();
        let along = Vector::new(cos, sin);
        // An axis across the inward direction goes toward the inside no more
        // than its opposite: which one is taken follows the room as it turns.
        let toward_outside = |axis: Vector| {
            let side = match axis.dot(inward) {
                dot if dot.abs() > ACROSS_SINE => dot,
                _ => axis.dot(inward.perpendicular()),
            };
            side < 0.0
        };
        let axes = [along, along.perpendicular()];
        let flipped = axes.map(toward_outside);
        let toward_inside = |axis: usize| match flipped[axis] {
            true => -axes[axis],
            false => axes[axis],
        };
        Self {
            origin,
            along: toward_inside(0),
            across: toward_inside(1),
            flipped,
        }
    }

    /// The same frame with its origin moved back, along the rows and across
    /// them.
    fn moved_back(self, along: f64, across: f64) -> Self {
        Self {
            origin: self.origin - self.along * along - self.across * across,
            ..self
        }
    }

    fn to_rows(&self, point: Point) -> Point {
        let from_origin = point - self.origin;
        Point::new(from_origin.dot(self.along), from_origin.dot(self.across))
    }

    fn to_floor(&self, point: Point) -> Point {
        self.origin + self.along * point.x + self.across * point.y
    }

    /// A loop of points on the floor, turning the same way as in the rows.
    fn contour_to_floor(&self, points: impl IntoIterator<Item = Point>) -> Vec<Point> {
        let mut contour: Vec<Point> = points.into_iter().map(|p| self.to_floor(p)).collect();
        if self.along.cross(self.across) < 0.0 {
            contour.reverse();
        }
        contour
    }
}

/// The floor in the frame of the rows.
struct RowFloor {
    /// The contours of each region, its boundary first.
    regions: Vec<Vec<Vec<[f64; 2]>>>,
    /// Corners of the bounding box.
    min: Point,
    max: Point,
}

impl RowFloor {
    fn new(floor: &[Region], frame: &Frame) -> Self {
        let to_rows = |&point: &Point| {
            let point = frame.to_rows(point);
            [point.x, point.y]
        };
        let regions = (floor.iter())
            .map(|region| {
                (std::iter::once(&region.boundary).chain(&region.holes))
                    .map(|contour| contour.iter().map(to_rows).collect())
                    .collect()
            })
            .collect();
        Self::from_regions(regions)
    }

    fn from_regions(regions: Vec<Vec<Vec<[f64; 2]>>>) -> Self {
        let (mut min, mut max) = (
            Point::new(f64::INFINITY, f64::INFINITY),
            Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY),
        );
        for &[x, y] in regions.iter().flatten().flatten() {
            min = Point::new(min.x.min(x), min.y.min(y));
            max = Point::new(max.x.max(x), max.y.max(y));
        }
        Self { regions, min, max }
    }

    /// The parts of the floor under a row that are apart from each other, along
    /// the row.
    fn slices(&self, top: f64, width: f64) -> Vec<Self> {
        let (left, right, bottom) = (self.min.x - 1.0, self.max.x + 1.0, top + width);
        let row = vec![[left, top], [right, top], [right, bottom], [left, bottom]];
        let inside = row.overlay(&self.regions, OverlayRule::Intersect, FillRule::NonZero);
        let mut slices: Vec<Self> = (inside.into_iter())
            .filter(|shape| {
                shape.first().is_some_and(|boundary| {
                    let points: Vec<Point> =
                        boundary.iter().map(|&[x, y]| Point::new(x, y)).collect();
                    signed_area(&points).abs() > NEGLIGIBLE_AREA
                })
            })
            .map(|shape| Self::from_regions(vec![shape]))
            .collect();
        slices.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        slices
    }

    fn edges(&self) -> impl Iterator<Item = ([f64; 2], [f64; 2])> {
        (self.regions.iter().flatten()).flat_map(|contour| {
            let ends = contour.iter().cycle().skip(1);
            contour.iter().copied().zip(ends.copied())
        })
    }

    /// Whether an edge of the floor goes through a tile.
    fn crosses(&self, at: Point, tile: Tile) -> bool {
        let margin = NEGLIGIBLE_OVERLAP;
        let min = [at.x + margin, at.y + margin];
        let max = [at.x + tile.length - margin, at.y + tile.width - margin];
        (self.edges()).any(|(start, end)| crosses_box(start, end, min, max))
    }

    /// Cut a tile to the floor. `None` when it is out of it.
    fn cut(&self, at: Point, tile: Tile, frame: &Frame) -> Option<LaidTile> {
        let end = Point::new(at.x + tile.length, at.y + tile.width);
        let corners = [[at.x, at.y], [end.x, at.y], [end.x, end.y], [at.x, end.y]];
        let point = |[x, y]: [f64; 2]| Point::new(x, y);
        let whole = || LaidTile {
            pieces: vec![Region {
                boundary: frame.contour_to_floor(corners.map(point)),
                holes: Vec::new(),
            }],
            is_cut: false,
        };

        if !self.crosses(at, tile) {
            // All of the tile is on the same side of the edges of the floor.
            let center = Point::new((at.x + end.x) / 2.0, (at.y + end.y) / 2.0);
            return encloses(self.edges(), center).then(whole);
        }

        let inside =
            (corners.to_vec()).overlay(&self.regions, OverlayRule::Intersect, FillRule::NonZero);
        let pieces: Vec<Region> = (inside.into_iter())
            .filter_map(|shape| {
                let mut contours = (shape.into_iter())
                    .map(|contour| frame.contour_to_floor(contour.into_iter().map(point)));
                let boundary = contours.next()?;
                let holes = contours.collect();
                Some(Region { boundary, holes })
            })
            .filter(|piece| piece.area() > NEGLIGIBLE_AREA)
            .collect();
        let left: f64 = pieces.iter().map(Region::area).sum();
        if pieces.is_empty() {
            None
        } else if signed_area(&corners.map(point)).abs() - left <= NEGLIGIBLE_AREA {
            Some(whole())
        } else {
            Some(LaidTile {
                pieces,
                is_cut: true,
            })
        }
    }
}

/// A piece to cut out of a tile.
struct Piece {
    /// Index of the tile it is laid as, and its index in the pieces of it.
    laid: (usize, usize),
    /// See [`Placement::cut_from`].
    cut_from: Option<usize>,
    /// Its contours in the frame of the rows, from the corner of the tile.
    ///
    /// As a piece is not turned, and its sides that are not cut have to be
    /// sides of the tile it comes from, this is also where to cut it in any
    /// other tile.
    contours: Vec<Vec<[f64; 2]>>,
    min: [f64; 2],
    max: [f64; 2],
    area: f64,
}

impl Piece {
    fn new(region: &Region, laid: (usize, usize), placement: &Placement, frame: &Frame) -> Self {
        let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        let mut to_tile = |&point: &Point| {
            let from_corner = frame.to_rows(point) - placement.at;
            let point = [from_corner.x, from_corner.y];
            for axis in 0..2 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
            point
        };
        let contours = (std::iter::once(&region.boundary).chain(&region.holes))
            .map(|contour| contour.iter().map(&mut to_tile).collect())
            .collect();
        Self {
            laid,
            cut_from: placement.cut_from,
            contours,
            min,
            max,
            area: region.area(),
        }
    }

    fn into_cut(self, tile: Tile, frame: &Frame) -> CutPiece {
        let (laid, piece) = self.laid;
        let [flip_x, flip_y] = frame.flipped;
        // The frame of the rows may be mirrored, which a tile seen from above
        // is not.
        let point = |[x, y]: [f64; 2]| {
            Point::new(
                if flip_x { tile.length - x } else { x },
                if flip_y { tile.width - y } else { y },
            )
        };
        let mut contours = (self.contours.into_iter())
            .map(|contour| contour.into_iter().map(point).collect::<Vec<_>>());
        CutPiece {
            tile: laid,
            piece,
            in_tile: Region {
                boundary: contours.next().unwrap_or_default(),
                holes: contours.collect(),
            },
        }
    }

    /// The segments of its contours.
    fn sides(&self) -> impl Iterator<Item = (Point, Point)> {
        self.contours.iter().flat_map(|contour| {
            let point = |&[x, y]: &[f64; 2]| Point::new(x, y);
            let ends = contour.iter().cycle().skip(1);
            contour.iter().map(point).zip(ends.map(point))
        })
    }

    /// Whether a corner of this piece is closer than `distance` to a side of
    /// the other.
    fn has_corner_near(&self, other: &Self, distance: f64) -> bool {
        self.sides().any(|(corner, _)| {
            (other.sides()).any(|(start, end)| distance_to_segment(corner, start, end) < distance)
        })
    }

    /// Whether both pieces can be cut out of the same tile, by a saw taking
    /// `saw` millimeters away between them.
    fn fits_with(&self, other: &Self, saw: f64) -> bool {
        // Pieces apart by the exact width fit, whatever the rounding.
        let gap = saw - NEGLIGIBLE_OVERLAP;
        let apart = (0..2).any(|axis| {
            self.min[axis].max(other.min[axis]) - self.max[axis].min(other.max[axis]) > gap
        });
        if apart {
            return true;
        }
        // The closest points of two pieces that do not overlap include a corner
        // of either.
        if self.has_corner_near(other, gap) || other.has_corner_near(self, gap) {
            return false;
        }
        let common =
            (self.contours).overlay(&other.contours, OverlayRule::Intersect, FillRule::NonZero);
        let area = |contour: &Vec<[f64; 2]>| {
            let points: Vec<Point> = contour.iter().map(|&[x, y]| Point::new(x, y)).collect();
            signed_area(&points)
        };
        // Holes turn the other way, and take their area away.
        let common: f64 = (common.iter())
            .map(|shape| shape.iter().map(area).sum::<f64>().abs())
            .sum();
        common <= NEGLIGIBLE_AREA
    }
}

fn distance_to_segment(point: Point, start: Point, end: Point) -> f64 {
    let along = end - start;
    let ratio = (point - start).dot(along) / along.dot(along);
    // A segment without length has no direction to project on.
    let ratio = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    point.distance(start + along * ratio)
}

/// The pieces to cut out of each tile, with a saw of a given width.
///
/// The pieces that the pattern cuts out of the same tile come first. Then each
/// of the others, from the largest one, is cut out of the first tile that still
/// has the part it needs.
fn cut_together(mut pieces: Vec<Piece>, tile: Tile, saw: f64) -> Vec<Vec<Piece>> {
    struct Started {
        left: f64,
        cut_from: Option<usize>,
        pieces: Vec<Piece>,
    }
    pieces.sort_by(|a, b| {
        let is_loose = |piece: &Piece| piece.cut_from.is_none();
        (is_loose(a).cmp(&is_loose(b))).then(b.area.total_cmp(&a.area))
    });
    let mut cut_tiles: Vec<Started> = Vec::new();
    for piece in pieces {
        let from = cut_tiles.iter_mut().find(|cut| {
            (piece.cut_from.is_none() || piece.cut_from == cut.cut_from)
                && piece.area <= cut.left + NEGLIGIBLE_AREA
                && cut.pieces.iter().all(|other| piece.fits_with(other, saw))
        });
        match from {
            Some(cut) => {
                cut.left -= piece.area;
                cut.pieces.push(piece);
            }
            None => cut_tiles.push(Started {
                left: tile.area() - piece.area,
                cut_from: piece.cut_from,
                pieces: vec![piece],
            }),
        }
    }
    cut_tiles.into_iter().map(|cut| cut.pieces).collect()
}

impl FloorPlan {
    /// Lay the tiles on the [floor](FloorPlan::floor).
    ///
    /// The first row starts where the floor has its corner at the
    /// [anchor](crate::Outline::anchor) of the outline, and goes from there
    /// toward the inside of the room. Its first tile has a corner there, unless
    /// some of its [length](Tiling::length_cut) or of its
    /// [width](Tiling::width_cut) is cut off.
    pub fn layout(&self) -> Layout {
        let floor = self.floor();
        if floor.is_empty() {
            return Layout::default();
        }
        let corner = (self.outline).floor_corner(self.outline.anchor(), self.default_inset);
        let Some((start, inward)) = corner else {
            return Layout::default();
        };
        let clamped =
            |value: f64, range: RangeInclusive<f64>| value.clamp(*range.start(), *range.end());
        // A file can hold any value, and tiny tiles would never end.
        let tile = Tile {
            length: clamped(self.tiling.tile.length, Tiling::SIDE_RANGE),
            width: clamped(self.tiling.tile.width, Tiling::SIDE_RANGE),
        };
        let joint = clamped(self.tiling.joint, Tiling::JOINT_RANGE);
        let saw = clamped(self.tiling.saw, Tiling::SAW_RANGE);

        let length_cut = clamped(self.tiling.length_cut, 0.0..=tile.length);
        let width_cut = clamped(self.tiling.width_cut, 0.0..=tile.width);
        // The patterns start from the origin, so this moves any of them.
        let frame = Frame::new(start, inward, self.tiling.angle).moved_back(length_cut, width_cut);
        let floor = RowFloor::new(&floor, &frame);
        let overrun = (self.outline.overrun_edges(self.default_inset))
            .map(|(start, end)| (frame.to_rows(start), frame.to_rows(end)))
            .collect();
        let mut tiles = Vec::new();
        let mut cut_pieces = Vec::new();
        let mut whole_count = 0;
        let pattern = self.tiling.pattern;
        for placement in pattern.place(&floor, tile, joint, saw, length_cut, overrun) {
            let cut_to = placement.slice.as_deref().unwrap_or(&floor);
            let Some(laid) = cut_to.cut(placement.at, tile, &frame) else {
                continue;
            };
            if laid.is_cut {
                let pieces = laid.pieces.iter().enumerate();
                cut_pieces.extend(pieces.map(|(index, piece)| {
                    Piece::new(piece, (tiles.len(), index), &placement, &frame)
                }));
            } else {
                whole_count += 1;
            }
            tiles.push(laid);
        }
        let mut cut_tiles = cut_together(cut_pieces, tile, saw);
        let needed = whole_count + cut_tiles.len();
        for pieces in &mut cut_tiles {
            pieces.sort_by_key(|piece| piece.laid);
        }
        cut_tiles.sort_by_key(|pieces| pieces[0].laid);
        let cut = (cut_tiles.into_iter().enumerate())
            .map(|(index, pieces)| CutTile {
                number: index + 1,
                pieces: (pieces.into_iter())
                    .map(|piece| piece.into_cut(tile, &frame))
                    .collect(),
            })
            .collect();
        Layout {
            start: Some(start),
            tiles,
            needed,
            cut,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Corner, Outline};

    fn plan(points: &[(f64, f64)], length: f64, width: f64) -> FloorPlan {
        let corners = points.iter().map(|&(x, y)| Corner::at(x, y)).collect();
        FloorPlan {
            outline: Outline { corners },
            default_inset: 0.0,
            tiling: Tiling {
                tile: Tile { length, width },
                ..Tiling::default()
            },
        }
    }

    fn offset(shift: f64) -> PatternSettings {
        PatternSettings {
            selected: Pattern::Offset,
            offset: Offset { shift },
            ..PatternSettings::default()
        }
    }

    const SQUARE: [(f64, f64); 4] = [(0.0, 0.0), (1000.0, 0.0), (1000.0, 1000.0), (0.0, 1000.0)];

    fn counts(plan: &FloorPlan) -> (usize, usize) {
        let layout = plan.layout();
        (layout.whole_count(), layout.cut_count())
    }

    fn covered(layout: &Layout) -> f64 {
        let pieces = layout.tiles.iter().flat_map(|tile| &tile.pieces);
        pieces.map(Region::area).sum()
    }

    /// Bounding boxes of the tiles, to the millimeter, as left, top, right and
    /// bottom.
    fn boxes(layout: &Layout) -> Vec<[i64; 4]> {
        let mut boxes: Vec<_> = (layout.tiles.iter())
            .map(|tile| {
                let points = || tile.pieces.iter().flat_map(|piece| &piece.boundary);
                let min = |values: &mut dyn Iterator<Item = f64>| {
                    values.fold(f64::INFINITY, f64::min).round() as i64
                };
                [
                    min(&mut points().map(|p| p.x)),
                    min(&mut points().map(|p| p.y)),
                    -min(&mut points().map(|p| -p.x)),
                    -min(&mut points().map(|p| -p.y)),
                ]
            })
            .collect();
        boxes.sort();
        boxes
    }

    #[test]
    fn a_grid_filling_the_floor_exactly_has_no_cut() {
        assert_eq!(counts(&plan(&SQUARE, 500.0, 250.0)), (8, 0));
        assert_eq!(counts(&plan(&SQUARE, 400.0, 250.0)), (8, 4));
    }

    #[test]
    fn the_first_tile_is_whole_from_any_corner() {
        let first = [
            [10, 10, 410, 310],
            [590, 10, 990, 310],
            [590, 690, 990, 990],
            [10, 690, 410, 990],
        ];
        for (anchor, first) in first.into_iter().enumerate() {
            let mut plan = plan(&SQUARE, 400.0, 300.0);
            plan.default_inset = 10.0;
            plan.tiling.joint = 5.0;
            plan.outline.set_anchor(anchor);
            for angle in [0.0, 180.0] {
                plan.tiling.angle = angle;
                assert!(boxes(&plan.layout()).contains(&first), "{anchor} {angle}");
            }
        }
    }

    #[test]
    fn each_row_is_shifted_further() {
        let mut plan = plan(&SQUARE, 300.0, 250.0);
        plan.tiling.pattern = offset(100.0 / 3.0);
        let boxes = boxes(&plan.layout());
        for (row, start) in [0, 100, 200, 0].into_iter().enumerate() {
            let top = 250 * row as i64;
            assert!(boxes.contains(&[start, top, start + 300, top + 250]));
        }
    }

    #[test]
    fn the_shift_counts_the_joint() {
        let mut plan = plan(&SQUARE, 390.0, 240.0);
        plan.tiling.joint = 10.0;
        plan.tiling.pattern = offset(50.0);
        let boxes = boxes(&plan.layout());
        assert!(boxes.contains(&[0, 0, 390, 240]));
        assert!(boxes.contains(&[200, 250, 590, 490]));
        assert!(boxes.contains(&[0, 250, 190, 490]));
    }

    #[test]
    fn the_first_cuts_move_the_rows_of_any_pattern() {
        // First tiles of the first two rows, from the top left corner.
        for (pattern, second) in [
            (PatternSettings::default(), [0, 150, 250, 400]),
            // Starts 200 further than the first row.
            (offset(50.0), [0, 150, 50, 400]),
        ] {
            let mut plan = plan(&SQUARE, 400.0, 250.0);
            plan.tiling.pattern = pattern;
            plan.tiling.length_cut = 150.0;
            plan.tiling.width_cut = 100.0;
            let boxes = boxes(&plan.layout());
            assert!(boxes.contains(&[0, 0, 250, 150]), "{pattern:?}");
            assert!(boxes.contains(&[250, 0, 650, 150]), "{pattern:?}");
            assert!(boxes.contains(&second), "{pattern:?}");
        }
    }

    #[test]
    fn the_first_cuts_are_at_the_anchor() {
        let mut plan = plan(&SQUARE, 400.0, 250.0);
        plan.tiling.length_cut = 150.0;
        plan.tiling.width_cut = 100.0;
        plan.outline.set_anchor(2);
        let layout = plan.layout();
        assert_eq!(layout.start, Some(Point::new(1000.0, 1000.0)));
        assert!(boxes(&layout).contains(&[750, 850, 1000, 1000]));
        // Cutting off the whole tile is starting with the next one.
        plan.tiling.length_cut = 400.0;
        plan.tiling.width_cut = 250.0;
        let whole = boxes(&plan.layout());
        plan.tiling.length_cut = 0.0;
        plan.tiling.width_cut = 0.0;
        assert_eq!(whole, boxes(&plan.layout()));
    }

    #[test]
    fn rows_follow_the_length_even_when_it_is_the_short_side() {
        let boxes = boxes(&plan(&SQUARE, 200.0, 500.0).layout());
        assert_eq!(boxes.len(), 10);
        assert!(boxes.contains(&[0, 0, 200, 500]));
    }

    #[test]
    fn a_tile_split_by_an_obstacle_is_a_single_cut_tile() {
        // A wall 100 wide comes down from the top, over the first row.
        let room = [
            (0.0, 0.0),
            (450.0, 0.0),
            (450.0, 500.0),
            (550.0, 500.0),
            (550.0, 0.0),
            (1000.0, 0.0),
            (1000.0, 1000.0),
            (0.0, 1000.0),
        ];
        let plan = plan(&room, 1000.0, 500.0);
        assert_eq!(counts(&plan), (1, 1));
        let layout = plan.layout();
        let cut = layout.tiles.iter().find(|tile| tile.is_cut).unwrap();
        assert_eq!(cut.pieces.len(), 2);
    }

    #[test]
    fn both_ends_of_a_tile_are_used_but_never_turned() {
        // Every row of a grid ends with the same part of a tile, and the other
        // part would have to be turned to be of use.
        let mut plan = plan(&SQUARE, 400.0, 250.0);
        plan.tiling.saw = 0.0;
        assert_eq!((counts(&plan), plan.layout().needed), ((8, 4), 12));
        // Every other row now starts with the other part.
        plan.tiling.pattern = offset(50.0);
        assert_eq!((counts(&plan), plan.layout().needed), ((8, 4), 10));
        // The start and the end of the rows are longer than a tile together.
        plan.tiling.tile.length = 900.0;
        assert_eq!((counts(&plan), plan.layout().needed), ((2, 6), 6));
    }

    #[test]
    fn cut_tiles_tell_where_to_cut_their_pieces() {
        // From the top right corner, rows go left: the ends of the rows are the
        // right parts of the tiles, and their starts the left ones.
        let mut plan = plan(&SQUARE, 400.0, 250.0);
        plan.tiling.pattern = offset(40.0);
        plan.outline.set_anchor(1);
        let layout = plan.layout();
        assert!(layout.cut.iter().any(|cut| cut.pieces.len() > 1));
        for cut in &layout.cut {
            for (position, piece) in cut.pieces.iter().enumerate() {
                let on_floor = layout.region(piece);
                assert!((on_floor.area() - piece.in_tile.area()).abs() < 1e-3);
                let middle = |region: &Region| region.place_for(1.0, 1.0, 0.0).unwrap();
                assert_eq!(layout.cut_at(middle(on_floor)), Some((cut, position)));
                let x = middle(&piece.in_tile).x;
                match middle(on_floor).x < 500.0 {
                    true => assert!(x > 200.0, "{piece:?}"),
                    false => assert!(x < 200.0, "{piece:?}"),
                }
            }
        }
        // A whole tile is not cut.
        assert_eq!(layout.cut_at(Point::new(800.0, 100.0)), None);
    }

    /// The lengths to measure on the cut pieces of a plan, to the millimeter
    /// and in order, with whether each is along a side of the tile.
    fn measured(plan: &FloorPlan) -> Vec<Vec<(i64, bool)>> {
        let layout = plan.layout();
        let pieces = layout.cut.iter().flat_map(|cut| &cut.pieces);
        pieces
            .map(|piece| {
                let mut lengths: Vec<_> = (piece.measures(plan.tiling.tile).iter())
                    .map(|measure| (measure.length().round() as i64, measure.on_tile_side))
                    .collect();
                lengths.sort();
                lengths
            })
            .collect()
    }

    #[test]
    fn a_straight_cut_is_measured_once() {
        // Across the tiles, then along them.
        let across = plan(&SQUARE, 400.0, 500.0);
        assert_eq!(measured(&across), vec![vec![(200, true)]; 2]);
        let along = plan(&SQUARE, 1000.0, 600.0);
        assert_eq!(measured(&along), [[(400, true)]]);
    }

    #[test]
    fn a_slanted_cut_is_measured_with_both_sides_it_joins() {
        let room = [(0.0, 0.0), (900.0, 0.0), (750.0, 200.0), (0.0, 200.0)];
        for anchor in [0, 3] {
            let mut plan = plan(&room, 1000.0, 200.0);
            plan.outline.set_anchor(anchor);
            assert_eq!(measured(&plan), [[(250, false), (750, true), (900, true)]]);
        }
    }

    #[test]
    fn all_the_sides_of_a_notch_are_measured() {
        let room = [
            (0.0, 0.0),
            (1000.0, 0.0),
            (1000.0, 200.0),
            (700.0, 200.0),
            (700.0, 150.0),
            (400.0, 150.0),
            (400.0, 200.0),
            (0.0, 200.0),
        ];
        let plan = plan(&room, 1000.0, 200.0);
        let notch = [
            (50, false),
            (50, false),
            (300, false),
            (300, true),
            (400, true),
        ];
        assert_eq!(measured(&plan), [notch]);
        // Each points out of the piece.
        let layout = plan.layout();
        let piece = &layout.cut[0].pieces[0];
        for measure in piece.measures(plan.tiling.tile) {
            let middle = measure.start + (measure.end - measure.start) * 0.5;
            assert!(!piece.in_tile.contains(middle + measure.outward));
            assert!(piece.in_tile.contains(middle - measure.outward));
        }
    }

    #[test]
    fn cut_tiles_are_numbered_as_they_are_laid() {
        let mut plan = FloorPlan::from_json(include_str!("../examples/kitchen.json")).unwrap();
        plan.tiling = Tiling::default();
        plan.tiling.pattern = offset(30.0);
        let layout = plan.layout();
        let laid = |piece: &CutPiece| (piece.tile, piece.piece);
        assert!((layout.cut.iter()).all(|cut| cut.pieces.is_sorted_by_key(laid)));
        assert!((layout.cut.iter()).is_sorted_by_key(|cut| laid(&cut.pieces[0])));
        assert_eq!(layout.needed, layout.whole_count() + layout.cut.len());
        assert!((layout.cut.iter().zip(1..)).all(|(cut, number)| cut.number == number));
    }

    #[test]
    fn pieces_sharing_a_tile_leave_the_width_of_the_saw() {
        // Rows start with 200 of a tile or end with 197 of it: 3 are left.
        let room = [(0.0, 0.0), (997.0, 0.0), (997.0, 1000.0), (0.0, 1000.0)];
        let mut plan = plan(&room, 400.0, 250.0);
        plan.tiling.pattern = offset(50.0);
        for (saw, needed) in [(0.0, 10), (3.0, 10), (3.1, 12)] {
            plan.tiling.saw = saw;
            assert_eq!(plan.layout().needed, needed, "{saw}");
        }
    }

    #[test]
    fn the_width_of_the_saw_counts_across_a_slanted_cut() {
        // The slanted sides of the pieces are 10 apart along the rows, which
        // is 7.07 straight across them.
        let room = [(0.0, 0.0), (990.0, 0.0), (1190.0, 200.0), (200.0, 200.0)];
        let mut plan = plan(&room, 500.0, 200.0);
        for (saw, needed) in [(7.0, 2), (7.1, 3)] {
            plan.tiling.saw = saw;
            assert_eq!(plan.layout().needed, needed, "{saw}");
        }
    }

    #[test]
    fn slanted_cuts_share_a_tile_when_they_fit() {
        // The walls on both sides lean the same way: each row ends with what
        // is cut at its start.
        let room = [(0.0, 0.0), (1000.0, 0.0), (1200.0, 200.0), (200.0, 200.0)];
        let mut plan = plan(&room, 500.0, 200.0);
        plan.tiling.saw = 0.0;
        assert_eq!((counts(&plan), plan.layout().needed), ((1, 2), 2));
        // Cut along the same line, they leave nothing to the saw.
        plan.tiling.saw = 1.0;
        assert_eq!(plan.layout().needed, 3);
        // Leaning toward each other, they need the same part of the tiles.
        plan.outline.corners[2].position = Point::new(800.0, 200.0);
        assert_eq!((counts(&plan), plan.layout().needed), ((0, 2), 2));
    }

    #[test]
    fn tiles_cover_the_whole_floor_at_any_angle() {
        let mut plan = FloorPlan::from_json(include_str!("../examples/kitchen.json")).unwrap();
        plan.tiling = Tiling::default();
        let floor: f64 = plan.floor().iter().map(Region::area).sum();
        let offcuts = PatternSettings {
            selected: Pattern::Offcuts,
            ..PatternSettings::default()
        };
        for pattern in [PatternSettings::default(), offset(30.0), offcuts] {
            plan.tiling.pattern = pattern;
            for angle in [0.0, 26.7, 45.0, 90.0, 135.0, 180.0] {
                plan.tiling.angle = angle;
                let layout = plan.layout();
                assert!(
                    (covered(&layout) - floor).abs() < 100.0,
                    "{pattern:?} {angle}"
                );
                assert!(layout.whole_count() > 0);
                let tile = plan.tiling.tile;
                assert!(layout.needed as f64 * tile.length * tile.width >= floor);
                assert!(layout.needed <= layout.tiles.len());
            }
        }
    }

    #[test]
    fn the_layout_turns_with_the_plan() {
        // At 45 degrees, neither side of the corner is more inside.
        for angle in [20.0, 45.0] {
            let mut plan = plan(&SQUARE, 370.0, 130.0);
            plan.tiling.angle = angle;
            plan.tiling.pattern = offset(30.0);
            for _ in 0..4 {
                let before = plan.layout();
                plan.rotate(Rotation::Clockwise);
                let turned =
                    |[left, top, right, bottom]: [i64; 4]| [1000 - bottom, left, 1000 - top, right];
                let mut expected: Vec<_> = boxes(&before).into_iter().map(turned).collect();
                expected.sort();
                let actual = boxes(&plan.layout());
                assert_eq!(actual.len(), expected.len());
                for (actual, expected) in actual.iter().zip(&expected) {
                    // Halves of a millimeter may round either way.
                    let close = actual.iter().zip(expected).all(|(a, b)| (a - b).abs() <= 1);
                    assert!(close, "{angle}: {actual:?} is not {expected:?}");
                }
            }
        }
    }

    #[test]
    fn an_anchor_between_walls_almost_in_line_starts_in_front_of_it() {
        let room = [
            (500.0, 1.0),
            (1000.0, 0.0),
            (1000.0, 1000.0),
            (0.0, 1000.0),
            (0.0, 0.0),
        ];
        let mut plan = plan(&room, 200.0, 100.0);
        plan.default_inset = 10.0;
        plan.outline.corners[0].edge.inset = Some(50.0);
        let start = plan.layout().start.unwrap();
        assert!(start.distance(Point::new(500.0, 51.0)) < 1.0, "{start:?}");
    }

    #[test]
    fn no_floor_has_no_tiles() {
        let mut plan = plan(&SQUARE, 200.0, 100.0);
        plan.default_inset = 600.0;
        assert_eq!(plan.layout(), Layout::default());
        plan.outline.corners.clear();
        assert_eq!(plan.layout(), Layout::default());
    }

    #[test]
    fn the_settings_are_saved() {
        let mut plan = plan(&SQUARE, 300.0, 100.0);
        plan.tiling.joint = 3.0;
        plan.tiling.saw = 2.0;
        plan.tiling.length_cut = 120.0;
        plan.tiling.width_cut = 40.0;
        plan.tiling.angle = 30.0;
        // The settings of a pattern that is not selected are saved too.
        plan.tiling.pattern = offset(20.0);
        plan.tiling.pattern.selected = Pattern::Grid;
        assert_eq!(
            FloorPlan::from_json(&plan.to_json().unwrap()).unwrap(),
            plan
        );
    }
}
