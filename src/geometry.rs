//! Points and vectors of the floor, and what is computed from them.

use std::ops::{Add, Mul, Neg, Sub};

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

    pub fn distance(self, other: Point) -> f64 {
        (other - self).length()
    }
}

/// A move on the floor, from a [`Point`] to another, in millimeters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vector {
    pub x: f64,
    pub y: f64,
}

impl Vector {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }

    pub fn dot(self, other: Vector) -> f64 {
        self.x * other.x + self.y * other.y
    }

    /// The area of the parallelogram on both vectors, positive when `other`
    /// is clockwise of `self` on screen.
    pub fn cross(self, other: Vector) -> f64 {
        self.x * other.y - self.y * other.x
    }

    /// The vector of length one in the same direction, which a vector without
    /// length does not have.
    pub fn normalized(self) -> Option<Vector> {
        let length = self.length();
        (length > 0.0).then(|| Vector::new(self.x / length, self.y / length))
    }

    /// The vector turned by a quarter turn, clockwise on screen.
    pub fn perpendicular(self) -> Vector {
        Vector::new(-self.y, self.x)
    }

    /// The direction of the vector, in radians from the `x` axis, growing
    /// clockwise on screen.
    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }
}

impl Sub for Point {
    type Output = Vector;

    fn sub(self, other: Point) -> Vector {
        Vector::new(self.x - other.x, self.y - other.y)
    }
}

impl Add<Vector> for Point {
    type Output = Point;

    fn add(self, vector: Vector) -> Point {
        Point::new(self.x + vector.x, self.y + vector.y)
    }
}

impl Sub<Vector> for Point {
    type Output = Point;

    fn sub(self, vector: Vector) -> Point {
        self + -vector
    }
}

impl Add for Vector {
    type Output = Vector;

    fn add(self, other: Vector) -> Vector {
        Vector::new(self.x + other.x, self.y + other.y)
    }
}

impl Neg for Vector {
    type Output = Vector;

    fn neg(self) -> Vector {
        Vector::new(-self.x, -self.y)
    }
}

impl Mul<f64> for Vector {
    type Output = Vector;

    fn mul(self, factor: f64) -> Vector {
        Vector::new(self.x * factor, self.y * factor)
    }
}

/// Area inside a closed loop of points by the shoelace formula, positive when
/// the loop turns clockwise on screen.
pub fn signed_area(points: &[Point]) -> f64 {
    let origin = Point::new(0.0, 0.0);
    let doubled: f64 = (0..points.len())
        .map(|index| {
            let (start, end) = (points[index], points[(index + 1) % points.len()]);
            (start - origin).cross(end - origin)
        })
        .sum();
    doubled / 2.0
}

pub fn distance_to_segment(point: Point, start: Point, end: Point) -> f64 {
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

/// Where the line through `a` along `a_direction` meets the one through `b`
/// along `b_direction`.
///
/// `None` when the sine of the angle between the lines is under
/// `parallel_sine`: lines close to parallel meet far away, if at all.
pub fn intersection(
    a: Point,
    a_direction: Vector,
    b: Point,
    b_direction: Vector,
    parallel_sine: f64,
) -> Option<Point> {
    let (a_unit, b_unit) = (a_direction.normalized()?, b_direction.normalized()?);
    let turn = a_unit.cross(b_unit);
    if turn.abs() <= parallel_sine {
        return None;
    }
    Some(a + a_unit * ((b - a).cross(b_unit) / turn))
}

/// Whether a point is inside the loops made by some segments.
pub fn encloses(sides: impl Iterator<Item = ([f64; 2], [f64; 2])>, point: Point) -> bool {
    // A ray from a point inside, to the right, leaves the loops one time more
    // than it enters them.
    let crossed = sides.filter(|&([ax, ay], [bx, by])| {
        (ay > point.y) != (by > point.y) && point.x < ax + (point.y - ay) / (by - ay) * (bx - ax)
    });
    crossed.count() % 2 == 1
}

/// Whether a segment goes through the inside of the box from `min` to `max`.
pub fn crosses_box(start: [f64; 2], end: [f64; 2], min: [f64; 2], max: [f64; 2]) -> bool {
    // The part of the segment inside the box, as ratios of its length.
    let (mut enter, mut exit) = (0.0_f64, 1.0_f64);
    for axis in 0..2 {
        let (from, length) = (start[axis], end[axis] - start[axis]);
        if length == 0.0 {
            if from <= min[axis] || from >= max[axis] {
                return false;
            }
            continue;
        }
        let (a, b) = ((min[axis] - from) / length, (max[axis] - from) / length);
        enter = enter.max(a.min(b));
        exit = exit.min(a.max(b));
    }
    enter < exit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_and_vectors_add_up() {
        let (a, b) = (Point::new(1.0, 2.0), Point::new(4.0, 6.0));
        assert_eq!(b - a, Vector::new(3.0, 4.0));
        assert_eq!(a + (b - a), b);
        assert_eq!(b - (b - a), a);
        assert_eq!(a.distance(b), 5.0);
        assert_eq!((b - a).normalized(), Some(Vector::new(0.6, 0.8)));
        assert_eq!(Vector::new(0.0, 0.0).normalized(), None);
    }

    #[test]
    fn a_perpendicular_is_a_quarter_turn_clockwise_on_screen() {
        let right = Vector::new(1.0, 0.0);
        let down = Vector::new(0.0, 1.0);
        assert_eq!(right.perpendicular(), down);
        assert!(right.cross(down) > 0.0);
        assert_eq!(right.dot(down), 0.0);
        assert_eq!(down.angle(), std::f64::consts::FRAC_PI_2);
    }

    #[test]
    fn the_sign_of_an_area_is_the_winding() {
        let mut square = [
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(2.0, 2.0),
            Point::new(0.0, 2.0),
        ];
        assert_eq!(signed_area(&square), 4.0);
        square.reverse();
        assert_eq!(signed_area(&square), -4.0);
    }

    #[test]
    fn lines_meet_unless_parallel() {
        let (right, down) = (Vector::new(5.0, 0.0), Vector::new(0.0, 2.0));
        let (a, b) = (Point::new(0.0, 1.0), Point::new(3.0, -4.0));
        assert_eq!(
            intersection(a, right, b, down, 0.0),
            Some(Point::new(3.0, 1.0))
        );
        assert_eq!(intersection(a, right, b, -right, 0.0), None);
        let slanted = Vector::new(100.0, 1.0);
        assert!(intersection(a, right, b, slanted, 0.0).is_some());
        assert_eq!(intersection(a, right, b, slanted, 0.1), None);
    }
}
