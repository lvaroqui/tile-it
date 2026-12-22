//! The closed shape of a room, and the pins constraining it.

use serde::{Deserialize, Serialize};

/// A position on the floor, in millimeters.
///
/// `x` grows to the right and `y` downward, as on screen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// A closed loop of corners.
///
/// Edge `i` goes from corner `i` to corner `i + 1`, and the last edge goes back
/// to the first corner, so an outline is always closed.
///
/// The positions of the corners are the current geometry. The pins on corners
/// and edges are what the user wants to hold: nothing here guarantees that
/// the positions satisfy them.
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
}

impl Corner {
    /// A corner without any pin.
    pub fn at(x: f64, y: f64) -> Self {
        Self {
            position: Point::new(x, y),
            angle: None,
            edge: Edge::default(),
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Orientation {
    Horizontal,
    Vertical,
}

impl Outline {
    /// Position of a corner, with the index wrapping around the loop.
    fn position(&self, index: usize) -> Point {
        self.corners[index % self.corners.len()].position
    }

    /// Current length of the edge leaving the corner at `index`, in millimeters.
    ///
    /// # Panics
    ///
    /// If `index` is out of bounds.
    pub fn edge_length(&self, index: usize) -> f64 {
        let start = self.corners[index].position;
        let end = self.position(index + 1);
        (end.x - start.x).hypot(end.y - start.y)
    }

    /// Current angle of the corner at `index`, in degrees in `[0, 360)`,
    /// measured inside the room like [`Corner::angle`].
    ///
    /// # Panics
    ///
    /// If `index` is out of bounds.
    pub fn corner_angle(&self, index: usize) -> f64 {
        let corner = self.corners[index].position;
        let previous = self.position(index + self.corners.len() - 1);
        let next = self.position(index + 1);
        let (to_previous_x, to_previous_y) = (previous.x - corner.x, previous.y - corner.y);
        let (to_next_x, to_next_y) = (next.x - corner.x, next.y - corner.y);
        let cross = to_next_x * to_previous_y - to_next_y * to_previous_x;
        let dot = to_next_x * to_previous_x + to_next_y * to_previous_y;
        // The cross product gives the angle on the left of the path: which side
        // is inside the room depends on the winding.
        let angle = (cross * self.signed_area().signum())
            .atan2(dot)
            .to_degrees();
        angle.rem_euclid(360.0)
    }

    /// Area by the shoelace formula, whose sign gives the winding of the loop.
    fn signed_area(&self) -> f64 {
        let doubled: f64 = (0..self.corners.len())
            .map(|index| {
                let (start, end) = (self.position(index), self.position(index + 1));
                start.x * end.y - end.x * start.y
            })
            .sum();
        doubled / 2.0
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
    fn corner_angles_do_not_depend_on_the_winding() {
        let mut outline = l_shape();
        outline.corners.reverse();
        let angles = [90.0, 90.0, 270.0, 90.0, 90.0, 90.0];
        for (index, angle) in angles.into_iter().enumerate() {
            assert_close(outline.corner_angle(index), angle);
        }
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
