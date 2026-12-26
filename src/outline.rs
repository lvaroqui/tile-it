//! The closed shape of a room, and the pins constraining it.

use serde::{Deserialize, Serialize};

use crate::geometry::{self, Point, Vector};

/// A closed loop of corners.
///
/// Edge `i` goes from corner `i` to corner `i + 1`, and the last edge goes back
/// to the first corner, so an outline is always closed.
///
/// The positions of the corners are the current geometry. The pins on corners
/// and edges are what the user wants to hold: the positions only satisfy them
/// once [solved](Outline::solve).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Outline {
    pub corners: Vec<Corner>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Corner {
    pub position: Point,
    /// Pinned angle between the previous edge and [`Corner::edge`], in degrees,
    /// measured inside the room: 90 for a square corner, 270 for the inner
    /// corner of an L-shaped room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    /// The edge leaving this corner.
    #[serde(default)]
    pub edge: Edge,
    /// Whether this corner is the anchor of the outline, see
    /// [`Outline::anchor`]. Set it with [`Outline::set_anchor`], which keeps
    /// it on a single corner.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub anchor: bool,
}

impl Corner {
    /// A corner without any pin.
    pub fn at(x: f64, y: f64) -> Self {
        Self {
            position: Point::new(x, y),
            angle: None,
            edge: Edge::default(),
            anchor: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Edge {
    /// Pinned length, in millimeters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    /// Pinned orientation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<Orientation>,
    /// How far from this edge the flooring stops, in millimeters toward the
    /// inside of the room. Negative when it goes past the edge, as under a
    /// piece of furniture. `None` for the gap left along any edge.
    ///
    /// This does not constrain the outline: see [`Outline::floor`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inset: Option<f64>,
    /// Whether a plinth goes along this edge. `None` for what the flooring
    /// tells: see [`Edge::has_plinth`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plinth: Option<bool>,
}

impl Edge {
    /// Whether a plinth goes along this edge: by default, along those the
    /// flooring does not go past, which are walls.
    pub fn has_plinth(&self) -> bool {
        self.plinth.unwrap_or_else(|| self.has_plinth_by_default())
    }

    fn has_plinth_by_default(&self) -> bool {
        self.inset.is_none_or(|inset| inset >= 0.0)
    }

    /// Set whether a plinth goes along this edge. What is the default goes on
    /// following the flooring.
    pub fn set_plinth(&mut self, has_plinth: bool) {
        self.plinth = (has_plinth != self.has_plinth_by_default()).then_some(has_plinth);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Orientation {
    Horizontal,
    Vertical,
}

/// A turn of the whole outline, as seen on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    /// A quarter turn clockwise.
    Clockwise,
    /// A quarter turn counterclockwise.
    Counterclockwise,
    /// A half turn.
    Half,
}

impl Orientation {
    /// The orientation an edge gets by a quarter turn.
    fn turned(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }
}

impl Outline {
    /// An outline with fewer corners does not enclose a room.
    pub const MIN_CORNERS: usize = 3;

    /// Split the edge leaving the corner at `edge` with a new corner at
    /// `position`, and return the index of the new corner.
    ///
    /// Both halves keep the pinned orientation of the edge, but not its pinned
    /// length, which neither of them has.
    ///
    /// # Panics
    ///
    /// If `edge` is out of bounds.
    pub fn insert_corner(&mut self, edge: usize, position: Point) -> usize {
        let split = &mut self.corners[edge].edge;
        split.length = None;
        let corner = Corner {
            position,
            angle: None,
            edge: split.clone(),
            anchor: false,
        };
        self.corners.insert(edge + 1, corner);
        edge + 1
    }

    /// The corner that stays in place when the outline is
    /// [solved](Outline::solve), unless it is the one being moved: without it,
    /// nothing holds the outline where it is, and moving a corner of a room
    /// whose pins leave it no freedom would slide the whole room along.
    ///
    /// It is the first corner as long as none was [set](Outline::set_anchor),
    /// or once the one set was removed.
    pub fn anchor(&self) -> usize {
        (self.corners.iter())
            .position(|corner| corner.anchor)
            .unwrap_or(0)
    }

    /// Make the corner at `index` the [anchor](Outline::anchor).
    ///
    /// # Panics
    ///
    /// If `index` is out of bounds.
    pub fn set_anchor(&mut self, index: usize) {
        for corner in &mut self.corners {
            corner.anchor = false;
        }
        self.corners[index].anchor = true;
    }

    /// Whether [`Outline::remove_corner`] can remove a corner.
    pub fn can_remove_corner(&self) -> bool {
        self.corners.len() > Self::MIN_CORNERS
    }

    /// Remove the corner at `index`, joining its neighbors by a single edge.
    ///
    /// The new edge has no pin, and the neighbors lose their pinned angle, as
    /// the removal changes it.
    ///
    /// Returns `false`, leaving the outline as it is, when it is down to
    /// [`Outline::MIN_CORNERS`].
    ///
    /// # Panics
    ///
    /// If `index` is out of bounds.
    pub fn remove_corner(&mut self, index: usize) -> bool {
        if !self.can_remove_corner() {
            return false;
        }
        let count = self.corners.len();
        let previous = &mut self.corners[(index + count - 1) % count];
        previous.angle = None;
        previous.edge = Edge::default();
        self.corners[(index + 1) % count].angle = None;
        self.corners.remove(index);
        true
    }

    /// Turn the outline around the center of its bounding box.
    ///
    /// The pins follow: a quarter turn makes the horizontal edges vertical and
    /// the other way around, while lengths and angles are left as they are. A
    /// solved outline is therefore still solved once turned.
    ///
    /// The center is rounded to the millimeter, so that corners on whole
    /// millimeters stay on whole millimeters.
    pub fn rotate(&mut self, rotation: Rotation) {
        if self.corners.is_empty() {
            return;
        }
        let positions = || self.corners.iter().map(|corner| corner.position);
        let middle = |values: &mut dyn Iterator<Item = f64>| {
            let (min, max) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), v| {
                (min.min(v), max.max(v))
            });
            ((min + max) / 2.0).round()
        };
        let center = Point::new(
            middle(&mut positions().map(|position| position.x)),
            middle(&mut positions().map(|position| position.y)),
        );

        for corner in &mut self.corners {
            let from_center = corner.position - center;
            corner.position = center
                + match rotation {
                    Rotation::Clockwise => from_center.perpendicular(),
                    Rotation::Counterclockwise => -from_center.perpendicular(),
                    Rotation::Half => -from_center,
                };
            if rotation != Rotation::Half {
                corner.edge.orientation = corner.edge.orientation.map(Orientation::turned);
            }
        }
    }

    /// Position of a corner, with the index wrapping around the loop.
    pub(crate) fn position(&self, index: usize) -> Point {
        self.corners[index % self.corners.len()].position
    }

    /// Current length of the edge leaving the corner at `index`, in millimeters.
    ///
    /// # Panics
    ///
    /// If `index` is out of bounds.
    pub fn edge_length(&self, index: usize) -> f64 {
        self.corners[index]
            .position
            .distance(self.position(index + 1))
    }

    /// Current angle of the corner at `index`, in degrees in `[0, 360)`,
    /// measured inside the room like [`Corner::angle`].
    ///
    /// # Panics
    ///
    /// If `index` is out of bounds.
    pub fn corner_angle(&self, index: usize) -> f64 {
        let corner = self.corners[index].position;
        let to_previous = self.position(index + self.corners.len() - 1) - corner;
        let to_next = self.position(index + 1) - corner;
        let (cross, dot) = (to_next.cross(to_previous), to_next.dot(to_previous));
        // The cross product gives the angle on the left of the path: which side
        // is inside the room depends on the winding.
        let angle = (cross * self.signed_area().signum())
            .atan2(dot)
            .to_degrees();
        angle.rem_euclid(360.0)
    }

    /// The vector of length one across the edge leaving the corner at `index`,
    /// pointing inside the room. An edge without length has none.
    ///
    /// # Panics
    ///
    /// If `index` is out of bounds.
    pub fn edge_inward(&self, index: usize) -> Option<Vector> {
        let along = (self.position(index + 1) - self.corners[index].position).normalized()?;
        Some(along.perpendicular() * self.signed_area().signum())
    }

    /// The vector of length one pointing inside the room from the corner at
    /// `index`, halfway between its two edges. A corner with an edge without
    /// length has none.
    ///
    /// # Panics
    ///
    /// If `index` is out of bounds.
    pub fn corner_inward(&self, index: usize) -> Option<Vector> {
        let corner = self.corners[index].position;
        let to_previous = (self.position(index + self.corners.len() - 1) - corner).normalized()?;
        let to_next = (self.position(index + 1) - corner).normalized()?;
        let inside = self.edge_inward(index)?;
        let bisector = to_previous + to_next;
        Some(match bisector.normalized() {
            // The bisector is outside of the room at a reflex corner.
            Some(unit) if bisector.length() >= 1e-3 && unit.dot(inside) < 0.0 => -unit,
            Some(unit) if bisector.length() >= 1e-3 => unit,
            // The edges are in line.
            _ => inside,
        })
    }

    /// Surface inside the outline, in square millimeters.
    pub fn area(&self) -> f64 {
        self.signed_area().abs()
    }

    /// Area by the shoelace formula, whose sign gives the winding of the loop.
    pub(crate) fn signed_area(&self) -> f64 {
        let positions: Vec<Point> = self.corners.iter().map(|corner| corner.position).collect();
        geometry::signed_area(&positions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l_shape() -> Outline {
        Outline {
            corners: vec![
                Corner::at(0.0, 0.0),
                Corner::at(4000.0, 0.0),
                Corner::at(4000.0, 2000.0),
                Corner::at(2500.0, 2000.0),
                Corner::at(2500.0, 3000.0),
                Corner::at(0.0, 3000.0),
            ],
        }
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-9,
            "{actual} is not {expected}"
        );
    }

    #[test]
    fn edge_lengths() {
        let outline = l_shape();
        let lengths = [4000.0, 2000.0, 1500.0, 1000.0, 2500.0, 3000.0];
        for (index, length) in lengths.into_iter().enumerate() {
            assert_close(outline.edge_length(index), length);
        }
    }

    #[test]
    fn corner_angles_are_measured_inside_the_room() {
        let outline = l_shape();
        let angles = [90.0, 90.0, 90.0, 270.0, 90.0, 90.0];
        for (index, angle) in angles.into_iter().enumerate() {
            assert_close(outline.corner_angle(index), angle);
        }
    }

    #[test]
    fn the_anchor_is_the_first_corner_until_another_is_set() {
        let mut outline = l_shape();
        assert_eq!(outline.anchor(), 0);
        outline.set_anchor(3);
        outline.set_anchor(2);
        assert_eq!(outline.anchor(), 2);
        assert_eq!(
            outline
                .corners
                .iter()
                .filter(|corner| corner.anchor)
                .count(),
            1
        );

        // It follows its corner as others come and go before it.
        outline.insert_corner(0, Point::new(2000.0, 0.0));
        assert_eq!(outline.anchor(), 3);
        outline.remove_corner(0);
        assert_eq!(outline.anchor(), 2);
        outline.remove_corner(2);
        assert_eq!(outline.anchor(), 0);
    }

    #[test]
    fn inward_vectors_point_inside_the_room_whatever_the_winding() {
        let mut outline = l_shape();
        for _ in 0..2 {
            let top = outline
                .corners
                .iter()
                .position(|corner| corner.position == Point::new(0.0, 0.0));
            let reflex = (outline.corners.iter())
                .position(|corner| corner.position == Point::new(2500.0, 2000.0));
            let (top, reflex) = (top.unwrap(), reflex.unwrap());
            let diagonal = 0.5_f64.sqrt();
            let inward = outline.corner_inward(top).unwrap();
            assert_close(inward.x, diagonal);
            assert_close(inward.y, diagonal);
            // Away from the notch, at the corner going around it.
            let inward = outline.corner_inward(reflex).unwrap();
            assert_close(inward.x, -diagonal);
            assert_close(inward.y, -diagonal);
            for index in 0..outline.corners.len() {
                let start = outline.corners[index].position;
                let middle = start + (outline.position(index + 1) - start) * 0.5;
                let inside = middle + outline.edge_inward(index).unwrap() * 100.0;
                assert!((0.0..=4000.0).contains(&inside.x) && (0.0..=3000.0).contains(&inside.y));
                assert!(!(inside.x > 2500.0 && inside.y > 2000.0), "{inside:?}");
            }
            outline.corners.reverse();
        }
    }

    #[test]
    fn the_area_does_not_depend_on_the_winding() {
        let mut outline = l_shape();
        assert_close(outline.area(), 4000.0 * 3000.0 - 1500.0 * 1000.0);
        outline.corners.reverse();
        assert_close(outline.area(), 4000.0 * 3000.0 - 1500.0 * 1000.0);
    }

    #[test]
    fn corner_angles_do_not_depend_on_the_winding() {
        let mut outline = l_shape();
        outline.corners.reverse();
        let angles = [90.0, 90.0, 270.0, 90.0, 90.0, 90.0];
        for (index, angle) in angles.into_iter().enumerate() {
            assert_close(outline.corner_angle(index), angle);
        }
    }

    fn pinned_l_shape() -> Outline {
        let mut outline = l_shape();
        for corner in &mut outline.corners {
            corner.angle = Some(90.0);
            corner.edge = Edge {
                length: Some(1.0),
                orientation: Some(Orientation::Horizontal),
                inset: Some(-50.0),
                plinth: Some(true),
            };
        }
        outline
    }

    fn positions(outline: &Outline) -> Vec<(f64, f64)> {
        let position = |corner: &Corner| (corner.position.x, corner.position.y);
        outline.corners.iter().map(position).collect()
    }

    #[test]
    fn a_quarter_turn_clockwise_takes_the_right_to_the_bottom() {
        // 4000 wide and 3000 high, around (2000, 1500).
        let mut outline = l_shape();
        outline.rotate(Rotation::Clockwise);
        assert_eq!(
            positions(&outline),
            [
                (3500.0, -500.0),
                (3500.0, 3500.0),
                (1500.0, 3500.0),
                (1500.0, 2000.0),
                (500.0, 2000.0),
                (500.0, -500.0),
            ]
        );
    }

    #[test]
    fn turns_add_up() {
        let mut turned = pinned_l_shape();
        turned.rotate(Rotation::Clockwise);
        turned.rotate(Rotation::Clockwise);
        let mut half = pinned_l_shape();
        half.rotate(Rotation::Half);
        assert_eq!(turned, half);

        turned.rotate(Rotation::Clockwise);
        let mut back = pinned_l_shape();
        back.rotate(Rotation::Counterclockwise);
        assert_eq!(turned, back);

        turned.rotate(Rotation::Clockwise);
        assert_eq!(turned, pinned_l_shape());
    }

    #[test]
    fn a_quarter_turn_swaps_the_pinned_orientations() {
        let mut outline = l_shape();
        outline.corners[0].edge.orientation = Some(Orientation::Horizontal);
        outline.corners[1].edge.orientation = Some(Orientation::Vertical);
        outline.corners[1].edge.length = Some(2000.0);
        outline.corners[3].angle = Some(270.0);
        let pinned = outline.clone();

        for rotation in [Rotation::Clockwise, Rotation::Counterclockwise] {
            let mut outline = pinned.clone();
            outline.rotate(rotation);
            assert_eq!(
                outline.corners[0].edge.orientation,
                Some(Orientation::Vertical)
            );
            assert_eq!(
                outline.corners[1].edge.orientation,
                Some(Orientation::Horizontal)
            );
            assert_eq!(outline.corners[2].edge.orientation, None);
            assert_eq!(outline.corners[1].edge.length, Some(2000.0));
            assert_eq!(outline.corners[3].angle, Some(270.0));
        }

        let mut outline = pinned.clone();
        outline.rotate(Rotation::Half);
        assert_eq!(outline.corners[0].edge, pinned.corners[0].edge);
        assert_eq!(outline.corners[1].edge, pinned.corners[1].edge);
    }

    #[test]
    fn a_solved_outline_is_still_solved_once_turned() {
        let mut outline = l_shape();
        for (index, corner) in outline.corners.iter_mut().enumerate() {
            corner.edge.orientation = Some(if index % 2 == 0 {
                Orientation::Horizontal
            } else {
                Orientation::Vertical
            });
        }
        outline.corners[0].edge.length = Some(4000.0);
        outline.solve(&[]).unwrap();

        for rotation in [
            Rotation::Clockwise,
            Rotation::Counterclockwise,
            Rotation::Half,
        ] {
            let mut turned = outline.clone();
            turned.rotate(rotation);
            let mut solved = turned.clone();
            solved.solve(&[]).unwrap();
            for (solved, turned) in positions(&solved).into_iter().zip(positions(&turned)) {
                assert_close(solved.0, turned.0);
                assert_close(solved.1, turned.1);
            }
        }
    }

    #[test]
    fn inserted_corner_splits_the_edge() {
        let mut outline = pinned_l_shape();
        let index = outline.insert_corner(1, Point::new(4000.0, 500.0));

        assert_eq!(index, 2);
        assert_eq!(outline.corners.len(), 7);
        assert_eq!(outline.corners[2].position, Point::new(4000.0, 500.0));
        assert_eq!(outline.corners[2].angle, None);
        for half in [1, 2] {
            let edge = &outline.corners[half].edge;
            assert_eq!(edge.length, None);
            assert_eq!(edge.orientation, Some(Orientation::Horizontal));
        }
        // The rest of the outline keeps its pins.
        assert_eq!(outline.corners[1].angle, Some(90.0));
        assert_eq!(outline.corners[3], pinned_l_shape().corners[2]);
    }

    #[test]
    fn corner_inserted_on_the_last_edge_is_the_last_corner() {
        let mut outline = l_shape();
        let index = outline.insert_corner(5, Point::new(0.0, 1500.0));
        assert_eq!(index, 6);
        assert_close(outline.edge_length(5), 1500.0);
        assert_close(outline.edge_length(6), 1500.0);
    }

    #[test]
    fn removed_corner_joins_its_neighbors() {
        let mut outline = pinned_l_shape();
        assert!(outline.remove_corner(3));

        assert_eq!(outline.corners.len(), 5);
        assert_close(outline.edge_length(2), 1500.0_f64.hypot(1000.0));
        // The joining edge and the angles of both neighbors lose their pins.
        assert_eq!(outline.corners[2].edge, Edge::default());
        assert_eq!(outline.corners[2].angle, None);
        assert_eq!(outline.corners[3].angle, None);
        // The rest of the outline keeps its pins.
        assert_eq!(outline.corners[3].edge, pinned_l_shape().corners[4].edge);
        assert_eq!(outline.corners[1], pinned_l_shape().corners[1]);
    }

    #[test]
    fn removing_the_first_corner_wraps_to_the_last() {
        let mut outline = pinned_l_shape();
        assert!(outline.remove_corner(0));

        assert_eq!(outline.corners.len(), 5);
        assert_eq!(outline.corners[4].edge, Edge::default());
        assert_eq!(outline.corners[4].angle, None);
        assert_eq!(outline.corners[0].angle, None);
    }

    #[test]
    fn an_outline_keeps_three_corners() {
        let mut outline = l_shape();
        while outline.can_remove_corner() {
            assert!(outline.remove_corner(0));
        }
        let triangle = outline.clone();
        assert_eq!(triangle.corners.len(), 3);
        assert!(!outline.remove_corner(0));
        assert_eq!(outline, triangle);
    }

    #[test]
    fn non_square_corner_angle() {
        let outline = Outline {
            corners: vec![
                Corner::at(0.0, 0.0),
                Corner::at(1000.0, 0.0),
                Corner::at(0.0, 1000.0),
            ],
        };
        assert_close(outline.corner_angle(0), 90.0);
        assert_close(outline.corner_angle(1), 45.0);
        assert_close(outline.corner_angle(2), 45.0);
    }
}
