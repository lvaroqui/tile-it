//! The surface the flooring covers, which is not exactly the outline: it stops
//! short of the walls and goes under the furniture.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use i_triangle::float::triangulatable::Triangulatable;

use crate::Outline;
use crate::geometry::{Point, Vector, intersection, signed_area};

/// A piece of floor in one part.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// The loop of points around the region.
    pub boundary: Vec<Point>,
    /// The loops around what is not floor inside the boundary.
    pub holes: Vec<Vec<Point>>,
}

impl Region {
    /// Surface of the region, in square millimeters.
    pub fn area(&self) -> f64 {
        let holes: f64 = (self.holes.iter())
            .map(|hole| signed_area(hole).abs())
            .sum();
        signed_area(&self.boundary).abs() - holes
    }

    /// The region cut in triangles, to draw it: it is not convex in general.
    pub fn triangles(&self) -> Vec<[Point; 3]> {
        let contour = |points: &Vec<Point>| points.iter().map(|point| [point.x, point.y]).collect();
        let shape: Vec<Vec<[f64; 2]>> = std::iter::once(&self.boundary)
            .chain(&self.holes)
            .map(contour)
            .collect();
        let triangulation = shape.triangulate().to_triangulation::<u32>();
        let point = |index: u32| {
            let [x, y] = triangulation.points[index as usize];
            Point::new(x, y)
        };
        (triangulation.indices.as_chunks::<3>().0.iter())
            .map(|triangle| [point(triangle[0]), point(triangle[1]), point(triangle[2])])
            .collect()
    }
}

/// Two edges closer than this to being parallel are not extended up to where
/// they would meet, which gets infinitely far.
const PARALLEL_SINE: f64 = 0.035;
/// Insets and lengths under this many millimeters are nothing.
const NEGLIGIBLE: f64 = 1e-6;

/// An edge of the outline with a length, and where its inset moves it.
#[derive(Clone, Copy)]
struct Moved {
    start: Point,
    end: Point,
    /// Unit vector from `start` to `end`.
    direction: Vector,
    /// From the edge to where it is moved: toward the inside of the room for a
    /// positive inset.
    shift: Vector,
    inset: f64,
}

impl Moved {
    /// The end of the moved edge at `corner`, shared with `neighbor`: where
    /// both moved edges meet, each getting longer or shorter for it.
    ///
    /// When they are in line, the moved edge stops in front of the corner, and
    /// the floor makes a step there if the neighbor is moved otherwise.
    fn end_at(&self, corner: Point, neighbor: &Moved) -> Point {
        let (moved, neighbor_moved) = (corner + self.shift, corner + neighbor.shift);
        let (direction, neighbor_direction) = (self.direction, neighbor.direction);
        intersection(
            moved,
            direction,
            neighbor_moved,
            neighbor_direction,
            PARALLEL_SINE,
        )
        .unwrap_or(moved)
    }

    /// The surface between the edge and where it is moved: what the floor
    /// gains or loses along this edge.
    fn strip(&self, previous: &Moved, next: &Moved) -> Option<Vec<[f64; 2]>> {
        if self.inset.abs() < NEGLIGIBLE {
            return None;
        }
        let moved_start = self.end_at(self.start, previous);
        let moved_end = self.end_at(self.end, next);
        let mut strip = vec![self.start, self.end];
        if (moved_end - moved_start).dot(self.direction) > 0.0 {
            strip.extend([moved_end, moved_start]);
        } else {
            // The neighbors meet before the moved edge, which has no room
            // left: the strip ends where they meet.
            let (side, other_side) = (moved_start - self.start, moved_end - self.end);
            strip.push(intersection(self.start, side, self.end, other_side, 0.0)?);
        }
        // All strips turn the same way, to add up when they overlap.
        if signed_area(&strip) < 0.0 {
            strip.reverse();
        }
        Some(strip.into_iter().map(|point| [point.x, point.y]).collect())
    }
}

impl Outline {
    /// The surface the flooring covers: the inside of the outline, with each
    /// edge moved by its [inset](crate::Edge::inset), or by `default_inset`
    /// when it has none.
    ///
    /// Each corner follows the two edges it joins, which get longer or shorter
    /// to still meet. Between two edges in line with different insets, the
    /// floor makes the step that the outline does not have.
    ///
    /// The result is in several regions when the insets close a passage, and
    /// empty when they leave no floor at all. An edge with no room left for it,
    /// as a small step in a wall the floor goes far under, is not followed.
    pub fn floor(&self, default_inset: f64) -> Vec<Region> {
        let edges = self.moved_edges(default_inset);
        if edges.len() < Self::MIN_CORNERS {
            return Vec::new();
        }
        let (mut gained, mut lost) = (Vec::new(), Vec::new());
        for (index, edge) in edges.iter().enumerate() {
            let previous = &edges[(index + edges.len() - 1) % edges.len()];
            let next = &edges[(index + 1) % edges.len()];
            if let Some(strip) = edge.strip(previous, next) {
                match edge.inset < 0.0 {
                    true => gained.push(strip),
                    false => lost.push(strip),
                }
            }
        }
        let inside: Vec<[f64; 2]> = edges
            .iter()
            .map(|edge| [edge.start.x, edge.start.y])
            .collect();
        let floor = (inside.overlay(&gained, OverlayRule::Union, FillRule::NonZero)).overlay(
            &lost,
            OverlayRule::Difference,
            FillRule::NonZero,
        );

        let point = |[x, y]: [f64; 2]| Point::new(x, y);
        let points = |contour: Vec<[f64; 2]>| contour.into_iter().map(point).collect();
        (floor.into_iter())
            .filter_map(|shape| {
                let mut contours = shape.into_iter().map(points);
                let boundary = contours.next()?;
                let holes = contours.collect();
                Some(Region { boundary, holes })
            })
            .collect()
    }

    /// Where the corner at `index` is once its edges are moved by their insets,
    /// as in [`Outline::floor`], with the vector of length one pointing inside
    /// the room from it.
    ///
    /// When its edges are in line, it is in front of the corner, on the moved
    /// edge that leaves it. `None` when no edge has a length.
    pub(crate) fn floor_corner(&self, index: usize, default_inset: f64) -> Option<(Point, Vector)> {
        let count = self.corners.len();
        // Edges without a length are skipped, as the floor does.
        let (next_index, next) = (index..index + count)
            .map(|edge| edge % count)
            .find_map(|edge| Some((edge, self.moved_edge(edge, default_inset)?)))?;
        let previous = (index..index + count)
            .rev()
            .find_map(|edge| self.moved_edge(edge % count, default_inset))?;
        let inward = (self.corner_inward(index)).or_else(|| self.edge_inward(next_index))?;
        Some((next.end_at(next.start, &previous), inward))
    }

    /// The edges with their insets. Those without a length have no direction,
    /// and are left out.
    fn moved_edges(&self, default_inset: f64) -> Vec<Moved> {
        (0..self.corners.len())
            .filter_map(|index| self.moved_edge(index, default_inset))
            .collect()
    }

    /// An edge with its inset, unless it has no length.
    fn moved_edge(&self, index: usize, default_inset: f64) -> Option<Moved> {
        let (start, end) = (self.position(index), self.position(index + 1));
        if start.distance(end) < NEGLIGIBLE {
            return None;
        }
        let direction = (end - start).normalized()?;
        let inward = self.edge_inward(index)?;
        let inset = self.corners[index].edge.inset.unwrap_or(default_inset);
        Some(Moved {
            start,
            end,
            direction,
            shift: inward * inset,
            inset,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Corner;

    fn outline(points: &[(f64, f64)]) -> Outline {
        let corners = points.iter().map(|&(x, y)| Corner::at(x, y)).collect();
        Outline { corners }
    }

    fn inset(outline: &mut Outline, edges: &[usize], inset: f64) {
        for &edge in edges {
            outline.corners[edge].edge.inset = Some(inset);
        }
    }

    /// The only region of a floor, with its bounding box.
    fn only(floor: &[Region]) -> (&Region, [f64; 4]) {
        assert_eq!(floor.len(), 1, "{floor:?}");
        let region = &floor[0];
        assert!(region.holes.is_empty());
        let bounds = region.boundary.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |[left, top, right, bottom], point| {
                [
                    left.min(point.x),
                    top.min(point.y),
                    right.max(point.x),
                    bottom.max(point.y),
                ]
            },
        );
        (region, bounds)
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-3,
            "{actual} is not {expected}"
        );
    }

    fn assert_bounds(actual: [f64; 4], expected: [f64; 4]) {
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert_close(actual, expected);
        }
    }

    const SQUARE: [(f64, f64); 4] = [(0.0, 0.0), (1000.0, 0.0), (1000.0, 1000.0), (0.0, 1000.0)];

    #[test]
    fn without_insets_the_floor_is_the_inside_of_the_outline() {
        let floor = outline(&SQUARE).floor(0.0);
        let (region, bounds) = only(&floor);
        assert_eq!(region.boundary.len(), 4);
        assert_bounds(bounds, [0.0, 0.0, 1000.0, 1000.0]);
        assert_close(region.area(), 1_000_000.0);
    }

    #[test]
    fn the_default_inset_leaves_a_gap_along_every_edge() {
        let floor = outline(&SQUARE).floor(10.0);
        let (region, bounds) = only(&floor);
        assert_bounds(bounds, [10.0, 10.0, 990.0, 990.0]);
        assert_close(region.area(), 980.0 * 980.0);
    }

    #[test]
    fn the_winding_of_the_outline_does_not_matter() {
        let mut reversed = SQUARE;
        reversed.reverse();
        let mut outline = outline(&reversed);
        // The edge leaving the first corner, at the bottom left, is the bottom one.
        inset(&mut outline, &[0], -50.0);
        let floor = outline.floor(10.0);
        let (_, bounds) = only(&floor);
        assert_bounds(bounds, [10.0, 10.0, 990.0, 1050.0]);
    }

    #[test]
    fn a_negative_inset_takes_the_floor_past_the_edge() {
        let mut outline = outline(&SQUARE);
        inset(&mut outline, &[0], -50.0);
        let floor = outline.floor(0.0);
        let (region, bounds) = only(&floor);
        // The walls on both sides are followed further, under the furniture.
        assert_bounds(bounds, [0.0, -50.0, 1000.0, 1000.0]);
        assert_close(region.area(), 1000.0 * 1050.0);
    }

    #[test]
    fn two_edges_in_line_with_different_insets_are_joined_by_a_step() {
        let mut outline = outline(&[
            (0.0, 0.0),
            (400.0, 0.0),
            (1000.0, 0.0),
            (1000.0, 1000.0),
            (0.0, 1000.0),
        ]);
        inset(&mut outline, &[1], -50.0);
        let floor = outline.floor(0.0);
        let (region, bounds) = only(&floor);
        assert_bounds(bounds, [0.0, -50.0, 1000.0, 1000.0]);
        assert_close(region.area(), 1_000_000.0 + 600.0 * 50.0);
        assert_eq!(region.boundary.len(), 6);
    }

    #[test]
    fn edges_almost_in_line_do_not_meet_far_away() {
        let mut outline = outline(&[
            (0.0, 0.0),
            (400.0, 1.0),
            (1000.0, 0.0),
            (1000.0, 1000.0),
            (0.0, 1000.0),
        ]);
        inset(&mut outline, &[1], -50.0);
        let floor = outline.floor(0.0);
        let (_, bounds) = only(&floor);
        assert!(bounds[0] > -1.0 && bounds[1] > -51.0, "{bounds:?}");
    }

    /// A room of 1000 by 1000 whose left wall steps in by 70, 20 below the top.
    fn lip() -> Outline {
        outline(&[
            (0.0, 0.0),
            (1000.0, 0.0),
            (1000.0, 1000.0),
            (70.0, 1000.0),
            (70.0, 20.0),
            (0.0, 20.0),
        ])
    }

    #[test]
    fn an_edge_with_no_room_left_is_not_followed() {
        // The floor stops 50 from the bottom of the lip, which is 20 high:
        // nothing of it is left.
        let mut outline = lip();
        inset(&mut outline, &[4], 50.0);
        let floor = outline.floor(0.0);
        let (region, bounds) = only(&floor);
        assert_bounds(bounds, [70.0, 0.0, 1000.0, 1000.0]);
        assert_close(region.area(), 930.0 * 1000.0);
        assert_eq!(region.boundary.len(), 4);
    }

    #[test]
    fn the_floor_goes_under_a_lip() {
        let mut outline = lip();
        inset(&mut outline, &[4], -50.0);
        let floor = outline.floor(0.0);
        let (region, bounds) = only(&floor);
        assert_bounds(bounds, [0.0, 0.0, 1000.0, 1000.0]);
        assert_close(region.area(), 930.0 * 1000.0 + 70.0 * 70.0);
    }

    #[test]
    fn a_step_smaller_than_what_the_floor_goes_under_disappears() {
        // A cabinet standing out of the top wall, whose foot is 20 wider on
        // each side: under it by 50, the floor does not follow the foot.
        let mut outline = outline(&[
            (0.0, 0.0),
            (400.0, 0.0),
            (400.0, 480.0),
            (380.0, 480.0),
            (380.0, 500.0),
            (620.0, 500.0),
            (620.0, 480.0),
            (600.0, 480.0),
            (600.0, 0.0),
            (1000.0, 0.0),
            (1000.0, 1000.0),
            (0.0, 1000.0),
        ]);
        inset(&mut outline, &[1, 2, 3, 4, 5, 6, 7], -50.0);
        let floor = outline.floor(0.0);
        let (region, _) = only(&floor);
        // What is left of the cabinet is 100 wide and 450 deep.
        assert_close(region.area(), 1_000_000.0 - 100.0 * 450.0);
        assert_eq!(region.boundary.len(), 8);
    }

    #[test]
    fn insets_closing_a_passage_split_the_floor() {
        // Two rooms of 400 by 400 joined by a passage 100 wide.
        let outline = outline(&[
            (0.0, 0.0),
            (400.0, 0.0),
            (400.0, 150.0),
            (600.0, 150.0),
            (600.0, 0.0),
            (1000.0, 0.0),
            (1000.0, 400.0),
            (600.0, 400.0),
            (600.0, 250.0),
            (400.0, 250.0),
            (400.0, 400.0),
            (0.0, 400.0),
        ]);
        assert_eq!(outline.floor(10.0).len(), 1);
        let floor = outline.floor(60.0);
        assert_eq!(floor.len(), 2, "{floor:?}");
        for region in &floor {
            assert_close(region.area(), 280.0 * 280.0);
        }
    }

    #[test]
    fn the_triangles_of_a_region_cover_it() {
        let mut outline = lip();
        inset(&mut outline, &[4], -50.0);
        for region in outline.floor(10.0) {
            let triangles = region.triangles();
            assert!(triangles.len() >= region.boundary.len() - 2);
            let covered: f64 = (triangles.iter())
                .map(|triangle| signed_area(triangle).abs())
                .sum();
            assert_close(covered, region.area());
        }
    }

    #[test]
    fn insets_leaving_nothing_give_no_floor() {
        assert_eq!(outline(&SQUARE).floor(600.0), []);
        assert_eq!(outline(&SQUARE[..2]).floor(0.0), []);
    }
}
