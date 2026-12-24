//! Solves the pins of an outline: moves its corners so that every pin holds.
//!
//! The coordinates of the corners are the unknowns, and each pin is an
//! equation over them: a residual that is zero when the pin holds. The
//! residuals are all lengths in millimeters, so that they compare.

use nalgebra::{DMatrix, DVector};

use crate::{Orientation, Outline, Point};

/// Largest residual, in millimeters, at which the solver stops improving.
const TOLERANCE: f64 = 1e-8;
/// Largest residual, in millimeters, at which the pins are held to be solved.
const CONFLICT_TOLERANCE: f64 = 1e-4;
const MAX_ITERATIONS: usize = 100;
const INITIAL_DAMPING: f64 = 1e-3;
const DAMPING_RANGE: (f64, f64) = (1e-12, 1e12);
/// What the solved positions are rounded to, in millimeters: well under what
/// can be measured, well over the noise of the computation.
const ROUNDING: f64 = 1e-6;
/// How much a held corner moves compared to the others for a same effect.
const HELD_WEIGHT: f64 = 0.05;
/// How many times a failed solve is tried again from a shaken start.
const SHAKEN_RETRIES: usize = 2;
/// How far a retry shakes each coordinate, as a part of the mean edge length.
const SHAKE: f64 = 0.01;
/// An edge shrunk to less than this part of its length has collapsed.
const COLLAPSE: f64 = 1e-3;

/// Relative eigenvalue under which a direction is left free by the pins.
const FREE_EIGENVALUE: f64 = 1e-10;
/// Largest move of an edge, for a unit move of the outline along a free
/// direction, at which the edge is held not to move.
const FIXED_EDGE_TOLERANCE: f64 = 1e-6;
/// Largest effect of a rotation on a pin of unit gradient at which the pin is
/// held not to care about it.
const FREE_ROTATION_TOLERANCE: f64 = 1e-9;

/// The pins of an outline cannot all hold at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the pins of the outline are in conflict")]
pub struct Conflict;

/// A pin of an outline, by the index of the corner or of the edge it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pin {
    /// [`Corner::angle`](crate::Corner::angle).
    Angle(usize),
    /// [`Edge::length`](crate::Edge::length).
    Length(usize),
    /// [`Edge::orientation`](crate::Edge::orientation).
    Orientation(usize),
}

/// A pin as an equation over the corners it involves, given by their indices.
#[derive(Clone, Copy)]
enum Equation {
    Length {
        start: usize,
        end: usize,
        length: f64,
    },
    Orientation {
        start: usize,
        end: usize,
        orientation: Orientation,
    },
    Angle {
        previous: usize,
        corner: usize,
        next: usize,
        radians: f64,
    },
}

impl Equation {
    fn pin(self) -> Pin {
        match self {
            Self::Length { start, .. } => Pin::Length(start),
            Self::Orientation { start, .. } => Pin::Orientation(start),
            Self::Angle { corner, .. } => Pin::Angle(corner),
        }
    }
}

/// The pins of an outline, with what stays constant while solving them.
struct System {
    equations: Vec<Equation>,
    /// Sign telling which side of the path is inside the room.
    winding: f64,
    /// Length an angle is multiplied by to compare to the other residuals.
    angle_scale: f64,
}

/// Direction of an edge of this orientation, in radians.
fn pinned_direction(orientation: Orientation) -> f64 {
    match orientation {
        Orientation::Horizontal => 0.0,
        Orientation::Vertical => std::f64::consts::FRAC_PI_2,
    }
}

/// The coordinates of the corners: `x` then `y` of each, in order.
type Coordinates = DVector<f64>;

fn coordinates(outline: &Outline) -> Coordinates {
    let positions = outline.corners.iter().map(|corner| corner.position);
    DVector::from_iterator(
        2 * outline.corners.len(),
        positions.flat_map(|position| [position.x, position.y]),
    )
}

fn point(coordinates: &Coordinates, index: usize) -> Point {
    Point::new(coordinates[2 * index], coordinates[2 * index + 1])
}

impl System {
    fn new(outline: &Outline) -> Self {
        let count = outline.corners.len();
        let mut equations = Vec::new();
        for (index, corner) in outline.corners.iter().enumerate() {
            let (previous, next) = ((index + count - 1) % count, (index + 1) % count);
            // Two corners are needed for an edge, and three for an angle.
            if count >= 2 {
                if let Some(length) = corner.edge.length {
                    let (start, end) = (index, next);
                    equations.push(Equation::Length { start, end, length });
                }
                if let Some(orientation) = corner.edge.orientation {
                    let (start, end) = (index, next);
                    equations.push(Equation::Orientation {
                        start,
                        end,
                        orientation,
                    });
                }
            }
            if count >= 3
                && let Some(degrees) = corner.angle
            {
                equations.push(Equation::Angle {
                    previous,
                    corner: index,
                    next,
                    radians: degrees.to_radians(),
                });
            }
        }

        let perimeter: f64 = (0..count).map(|index| outline.edge_length(index)).sum();
        let mean_edge_length = perimeter / count as f64;
        Self {
            equations,
            winding: outline.signed_area().signum(),
            angle_scale: if mean_edge_length > 0.0 {
                mean_edge_length
            } else {
                1.0
            },
        }
    }

    fn residuals(&self, coordinates: &Coordinates) -> DVector<f64> {
        let at = |index| point(coordinates, index);
        DVector::from_iterator(
            self.equations.len(),
            self.equations.iter().map(|pin| match *pin {
                Equation::Length { start, end, length } => at(start).distance(at(end)) - length,
                Equation::Orientation {
                    start,
                    end,
                    orientation,
                } => {
                    // How far the edge has to turn, and not how far its ends
                    // are from being level: closing that distance would
                    // rather flatten an edge far from its orientation than
                    // turn it.
                    let direction = (at(end) - at(start)).angle();
                    let error = direction - pinned_direction(orientation);
                    // Either way along the orientation is as good.
                    let half_turn = std::f64::consts::PI;
                    (error - half_turn * (error / half_turn).round()) * self.angle_scale
                }
                Equation::Angle {
                    previous,
                    corner,
                    next,
                    radians,
                } => {
                    let (previous, corner, next) = (at(previous), at(corner), at(next));
                    let to_previous = (previous - corner).angle();
                    let to_next = (next - corner).angle();
                    let angle = self.winding * (to_previous - to_next);
                    // The shortest way around the circle to the pinned angle.
                    let error = angle - radians;
                    let turn = std::f64::consts::TAU;
                    (error - turn * (error / turn).round()) * self.angle_scale
                }
            }),
        )
    }

    /// The same system, keeping only some of its pins.
    fn with(&self, equations: Vec<Equation>) -> Self {
        Self { equations, ..*self }
    }

    /// Move `start` to where every pin holds, as little as possible given the
    /// `weights`: how much each coordinate moves compared to the others for a
    /// same effect.
    fn solve(&self, start: Coordinates, weights: &DVector<f64>) -> Result<Coordinates, Conflict> {
        // The descent stays stuck on a start from which no small move helps,
        // as on a symmetric one where moving either way is as good: when it
        // fails, it is tried again from a start shaken out of such a spot.
        (0..=SHAKEN_RETRIES)
            .filter_map(|attempt| {
                let shaken = start.map_with_location(|index, _, coordinate| {
                    let noise = ((index * attempt) as f64 * 12.9898).sin();
                    // What does not move is not shaken either.
                    let moves = if weights[index] > 0.0 { 1.0 } else { 0.0 };
                    coordinate + noise * SHAKE * self.angle_scale * moves
                });
                self.descend(shaken, weights).ok()
            })
            .find(|solved| !self.collapses(&start, solved))
            .ok_or(Conflict)
    }

    /// Whether an edge all but disappears from `start` to `solved`.
    ///
    /// Pins that cannot hold may still be solved by shrinking an edge to
    /// nothing, the pins on it then holding whatever they are: that is no
    /// solution.
    fn collapses(&self, start: &Coordinates, solved: &Coordinates) -> bool {
        let count = start.len() / 2;
        let length = |coordinates: &Coordinates, index: usize| {
            point(coordinates, index).distance(point(coordinates, (index + 1) % count))
        };
        (0..count).any(|index| length(solved, index) < COLLAPSE * length(start, index))
    }

    /// Move `coordinates` down the error of the pins until they hold.
    fn descend(
        &self,
        mut coordinates: Coordinates,
        weights: &DVector<f64>,
    ) -> Result<Coordinates, Conflict> {
        // Levenberg-Marquardt: each step solves the pins as if they were
        // linear, damped to stay where that holds. Among the steps solving
        // them, the damping picks the smallest one.
        let mut residuals = self.residuals(&coordinates);
        let mut cost = residuals.norm_squared();
        let mut damping = INITIAL_DAMPING;
        for _ in 0..MAX_ITERATIONS {
            if residuals.amax() <= TOLERANCE {
                break;
            }
            let mut jacobian = self.jacobian(&coordinates);
            for (mut column, &weight) in jacobian.column_iter_mut().zip(weights.iter()) {
                column *= weight;
            }
            let gradient = jacobian.transpose() * &residuals;
            let normal = jacobian.transpose() * &jacobian;

            let mut improved = false;
            while damping <= DAMPING_RANGE.1 {
                let mut damped = normal.clone();
                for index in 0..damped.nrows() {
                    damped[(index, index)] += damping;
                }
                if let Some(cholesky) = damped.cholesky() {
                    let step = cholesky.solve(&(-&gradient)).component_mul(weights);
                    let candidate = &coordinates + step;
                    let candidate_residuals = self.residuals(&candidate);
                    let candidate_cost = candidate_residuals.norm_squared();
                    if candidate_cost < cost {
                        coordinates = candidate;
                        residuals = candidate_residuals;
                        cost = candidate_cost;
                        damping = (damping / 3.0).max(DAMPING_RANGE.0);
                        improved = true;
                        break;
                    }
                }
                damping *= 4.0;
            }
            if !improved {
                break;
            }
        }

        // A residual that is not a number is not solved either.
        let solved = residuals.amax() <= CONFLICT_TOLERANCE;
        if !solved {
            return Err(Conflict);
        }
        Ok(coordinates)
    }

    /// The derivatives of the residuals, one row per pin and one column per
    /// coordinate.
    fn jacobian(&self, coordinates: &Coordinates) -> DMatrix<f64> {
        let at = |index| point(coordinates, index);
        let mut jacobian = DMatrix::zeros(self.equations.len(), coordinates.len());
        for (row, pin) in self.equations.iter().enumerate() {
            let mut add = |index: usize, x: f64, y: f64| {
                jacobian[(row, 2 * index)] += x;
                jacobian[(row, 2 * index + 1)] += y;
            };
            match *pin {
                Equation::Length { start, end, .. } => {
                    // A zero-length edge has no direction to grow along.
                    if let Some(along) = (at(end) - at(start)).normalized() {
                        add(end, along.x, along.y);
                        add(start, -along.x, -along.y);
                    }
                }
                Equation::Orientation { start, end, .. } => {
                    let along = at(end) - at(start);
                    let squared_length = along.dot(along);
                    // A zero-length edge has no direction to turn.
                    if squared_length > 0.0 {
                        let turn = along.perpendicular() * (self.angle_scale / squared_length);
                        add(end, turn.x, turn.y);
                        add(start, -turn.x, -turn.y);
                    }
                }
                Equation::Angle {
                    previous,
                    corner,
                    next,
                    ..
                } => {
                    // The direction of a vector turns, per unit of move of its
                    // end, by its perpendicular over its squared length.
                    let turn_of = |end: usize, sign: f64| {
                        let along = at(end) - at(corner);
                        let squared_length = along.dot(along);
                        let factor = if squared_length > 0.0 {
                            sign * self.winding * self.angle_scale / squared_length
                        } else {
                            0.0
                        };
                        along.perpendicular() * factor
                    };
                    let (previous_turn, next_turn) = (turn_of(previous, 1.0), turn_of(next, -1.0));
                    let corner_turn = -(previous_turn + next_turn);
                    add(previous, previous_turn.x, previous_turn.y);
                    add(next, next_turn.x, next_turn.y);
                    add(corner, corner_turn.x, corner_turn.y);
                }
            }
        }
        jacobian
    }
}

impl Outline {
    /// Move the corners so that every pin holds, as little as possible.
    ///
    /// The corners at `held`, typically the ones being dragged, stay in place
    /// as much as the pins allow, the others moving in their stead. The
    /// [anchor](Outline::anchor) does not move at all, unless it is held: a
    /// held corner that the pins do not let go where it was put comes back,
    /// instead of taking the whole outline along.
    ///
    /// On a [`Conflict`], the outline is left as it is.
    pub fn solve(&mut self, held: &[usize]) -> Result<(), Conflict> {
        let system = System::new(self);
        if system.equations.is_empty() {
            return Ok(());
        }

        let coordinates = coordinates(self);
        let mut weights = DVector::from_element(coordinates.len(), 1.0);
        let anchor = self.anchor();
        weights[2 * anchor] = 0.0;
        weights[2 * anchor + 1] = 0.0;
        for &held in held.iter().filter(|&&held| held < self.corners.len()) {
            weights[2 * held] = HELD_WEIGHT;
            weights[2 * held + 1] = HELD_WEIGHT;
        }

        let coordinates = system.solve(coordinates, &weights)?;
        // Without the noise of the computation, corners coming back to where
        // they were are exactly there, and the outline is the same.
        let rounded = |coordinate: f64| (coordinate / ROUNDING).round() * ROUNDING;
        let solved: Vec<Point> = (0..self.corners.len())
            .map(|index| point(&coordinates, index))
            .collect();
        // An outline whose pins already hold is left as it is, even off the
        // positions that the rounding gives.
        let moved = (self.corners.iter().zip(&solved))
            .any(|(corner, solved)| corner.position.distance(*solved) > ROUNDING);
        if moved {
            for (corner, solved) in self.corners.iter_mut().zip(solved) {
                corner.position = Point::new(rounded(solved.x), rounded(solved.y));
            }
        }
        Ok(())
    }

    /// The pins that take part in a conflict, none when the pins can all hold.
    ///
    /// A pin takes part in a conflict when the conflict goes away without it.
    /// A pin that another one repeats is thus not found, as the other one
    /// still stands in for it once it is removed.
    ///
    /// This does not depend on where the corners are, only on the pins. It
    /// takes many solves, so it is not to be called on each frame.
    pub fn conflicting_pins(&self) -> Vec<Pin> {
        let system = System::new(self);
        let weights = DVector::from_element(2 * self.corners.len(), 1.0);

        // With several conflicts at once, removing a single pin never makes
        // all of them go away. So first set aside the pins that cannot hold
        // with the ones before them: this leaves one pin aside per conflict,
        // and pins that all hold together.
        let mut coordinates = coordinates(self);
        let mut holding = Vec::new();
        let mut set_aside = Vec::new();
        for &equation in &system.equations {
            let mut candidates = holding.clone();
            candidates.push(equation);
            match system.with(candidates).solve(coordinates.clone(), &weights) {
                Ok(solved) => {
                    coordinates = solved;
                    holding.push(equation);
                }
                Err(Conflict) => set_aside.push(equation),
            }
        }

        // Then each pin set aside is alone in conflict with the ones holding:
        // the ones it is in conflict with are those it can hold without.
        let mut conflicting = vec![false; holding.len()];
        for &equation in &set_aside {
            for removed in 0..holding.len() {
                let mut candidates = holding.clone();
                candidates[removed] = equation;
                let solved = system.with(candidates).solve(coordinates.clone(), &weights);
                conflicting[removed] |= solved.is_ok();
            }
        }

        let conflicting = (holding.iter().zip(conflicting))
            .filter(|&(_, conflicting)| conflicting)
            .map(|(equation, _)| equation);
        conflicting
            .chain(&set_aside)
            .map(|equation| equation.pin())
            .collect()
    }

    /// For each edge, whether the pins leave it a single length and a single
    /// direction in the room: it can only move along with the whole room.
    ///
    /// This looks at the outline as it is, so it only makes sense once
    /// [solved](Outline::solve).
    pub fn constrained_edges(&self) -> Vec<bool> {
        let count = self.corners.len();
        let system = System::new(self);
        if system.equations.is_empty() {
            return vec![false; count];
        }

        // The gradient of each pin is a direction the corners cannot move
        // along. The directions orthogonal to all of them are left free.
        let coordinates = coordinates(self);
        let jacobian = system.jacobian(&coordinates);
        let mut blocked: Vec<DVector<f64>> = (jacobian.row_iter())
            .filter_map(|row| row.transpose().try_normalize(0.0))
            .collect();

        // Without a pinned orientation, the room is free to turn as a whole,
        // which changes the direction of every edge but not its direction in
        // the room: this freedom does not count.
        let center = coordinates.len() as f64 / 2.0;
        let center = Point::new(
            coordinates.iter().step_by(2).sum::<f64>() / center,
            coordinates.iter().skip(1).step_by(2).sum::<f64>() / center,
        );
        let rotation = DVector::from_iterator(
            coordinates.len(),
            (0..count).flat_map(|index| {
                let position = point(&coordinates, index);
                [-(position.y - center.y), position.x - center.x]
            }),
        );
        if let Some(rotation) = rotation.try_normalize(0.0)
            && (blocked.iter()).all(|pin| pin.dot(&rotation).abs() < FREE_ROTATION_TOLERANCE)
        {
            blocked.push(rotation);
        }

        let mut normal = DMatrix::zeros(coordinates.len(), coordinates.len());
        for direction in &blocked {
            normal += direction * direction.transpose();
        }
        let eigen = normal.symmetric_eigen();
        let threshold = eigen.eigenvalues.max() * FREE_EIGENVALUE;
        let free: Vec<_> = (eigen.eigenvalues.iter())
            .zip(eigen.eigenvectors.column_iter())
            .filter(|&(&eigenvalue, _)| eigenvalue <= threshold)
            .map(|(_, direction)| direction)
            .collect();

        (0..count)
            .map(|start| {
                let end = (start + 1) % count;
                free.iter().all(|direction| {
                    let dx = direction[2 * end] - direction[2 * start];
                    let dy = direction[2 * end + 1] - direction[2 * start + 1];
                    dx.hypot(dy) < FIXED_EDGE_TOLERANCE
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Corner, FloorPlan};

    fn outline(corners: &[(f64, f64)]) -> Outline {
        Outline {
            corners: corners.iter().map(|&(x, y)| Corner::at(x, y)).collect(),
        }
    }

    fn rectangle() -> Outline {
        outline(&[(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0)])
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-3,
            "{actual} is not {expected}"
        );
    }

    /// Check every pin of the outline against its geometry.
    fn assert_pins_hold(outline: &Outline) {
        for (index, corner) in outline.corners.iter().enumerate() {
            let next = outline.corners[(index + 1) % outline.corners.len()].position;
            if let Some(length) = corner.edge.length {
                assert_close(outline.edge_length(index), length);
            }
            match corner.edge.orientation {
                Some(Orientation::Horizontal) => assert_close(next.y, corner.position.y),
                Some(Orientation::Vertical) => assert_close(next.x, corner.position.x),
                None => {}
            }
            if let Some(angle) = corner.angle {
                assert_close(outline.corner_angle(index), angle);
            }
        }
    }

    #[test]
    fn an_outline_without_pins_is_left_alone() {
        let mut solved = rectangle();
        assert_eq!(solved.solve(&[1]), Ok(()));
        assert_eq!(solved, rectangle());
    }

    #[test]
    fn pins_that_hold_leave_the_outline_alone() {
        let mut solved = FloorPlan::dummy().outline;
        assert_eq!(solved.solve(&[]), Ok(()));
        assert_eq!(solved, FloorPlan::dummy().outline);
    }

    #[test]
    fn a_pinned_length_is_reached() {
        let mut outline = rectangle();
        outline.set_anchor(3);
        outline.corners[0].edge.length = Some(3500.0);
        assert_eq!(outline.solve(&[]), Ok(()));
        assert_pins_hold(&outline);
        // Both ends share the move, and the other corners do not move.
        assert_close(outline.corners[0].position.x, 250.0);
        assert_close(outline.corners[1].position.x, 3750.0);
        assert_eq!(outline.corners[2], rectangle().corners[2]);
    }

    #[test]
    fn pins_that_hold_leave_the_outline_alone_to_the_last_digit() {
        let mut outline = rigid_rectangle();
        for corner in &mut outline.corners {
            corner.position = corner.position + crate::Vector::new(0.123456789, 0.987654321);
        }
        let start = outline.clone();
        assert_eq!(outline.solve(&[]), Ok(()));
        assert_eq!(outline, start);
    }

    #[test]
    fn the_anchor_does_not_move() {
        let mut outline = rectangle();
        outline.corners[0].edge.length = Some(3500.0);
        assert_eq!(outline.solve(&[]), Ok(()));
        assert_pins_hold(&outline);
        // The other end of the edge takes the whole move.
        assert_eq!(outline.corners[0].position, Point::new(0.0, 0.0));
        assert_close(outline.corners[1].position.x, 3500.0);
    }

    /// A rectangle that its pins leave no freedom but to be somewhere else.
    fn rigid_rectangle() -> Outline {
        let mut outline = rectangle();
        for (index, corner) in outline.corners.iter_mut().enumerate() {
            corner.edge.length = Some([4000.0, 3000.0][index % 2]);
            corner.edge.orientation =
                Some([Orientation::Horizontal, Orientation::Vertical][index % 2]);
        }
        outline
    }

    #[test]
    fn a_held_corner_does_not_take_a_rigid_outline_along() {
        let mut outline = rigid_rectangle();
        outline.corners[2].position = Point::new(4300.0, 3400.0);
        assert_eq!(outline.solve(&[2]), Ok(()));
        for (corner, start) in outline.corners.iter().zip(rectangle().corners) {
            assert!(
                corner.position.distance(start.position) < 1e-3,
                "{corner:?}"
            );
        }
    }

    #[test]
    fn a_held_anchor_takes_a_rigid_outline_along() {
        let mut outline = rigid_rectangle();
        outline.corners[0].position = Point::new(300.0, 400.0);
        assert_eq!(outline.solve(&[0]), Ok(()));
        assert_pins_hold(&outline);
        // All but where it was put: the held corner shares a little of the
        // move with the others.
        let anchor = outline.corners[0].position;
        assert!(
            anchor.distance(Point::new(300.0, 400.0)) < 30.0,
            "{anchor:?}"
        );
    }

    #[test]
    fn a_pinned_orientation_is_reached() {
        let mut outline = outline(&[(0.0, 0.0), (4000.0, 200.0), (4000.0, 3000.0)]);
        outline.corners[0].edge.orientation = Some(Orientation::Horizontal);
        outline.corners[1].edge.orientation = Some(Orientation::Vertical);
        outline.corners[1].position.x = 4100.0;
        assert_eq!(outline.solve(&[]), Ok(()));
        assert_pins_hold(&outline);
    }

    #[test]
    fn a_pinned_angle_is_reached() {
        let mut outline = outline(&[(0.0, 0.0), (1000.0, 0.0), (0.0, 1000.0)]);
        outline.corners[1].angle = Some(60.0);
        assert_eq!(outline.solve(&[]), Ok(()));
        assert_pins_hold(&outline);
    }

    #[test]
    fn a_pinned_angle_is_reached_whatever_the_winding() {
        let mut outline = outline(&[(0.0, 1000.0), (1000.0, 0.0), (0.0, 0.0)]);
        outline.corners[1].angle = Some(60.0);
        assert_eq!(outline.solve(&[]), Ok(()));
        assert_pins_hold(&outline);
    }

    #[test]
    fn a_reflex_angle_stays_reflex() {
        let mut outline = FloorPlan::dummy().outline;
        outline.corners[3].angle = Some(250.0);
        assert_eq!(outline.solve(&[]), Ok(()));
        assert_pins_hold(&outline);
    }

    #[test]
    fn the_other_corners_follow_a_held_one() {
        let mut outline = FloorPlan::dummy().outline;
        outline.set_anchor(4);
        outline.corners[1].position = Point::new(4300.0, 400.0);
        assert_eq!(outline.solve(&[1]), Ok(()));
        assert_pins_hold(&outline);
        // The held corner is where it was put, give or take what it shares of
        // the move with the corners that follow it.
        let held = outline.corners[1].position;
        assert!((held.x - 4300.0).abs() < 5.0, "{held:?}");
        assert!((held.y - 400.0).abs() < 5.0, "{held:?}");
    }

    #[test]
    fn redundant_pins_are_not_a_conflict() {
        let mut outline = rectangle();
        for corner in &mut outline.corners {
            corner.angle = Some(90.0);
        }
        outline.corners[2].position = Point::new(4200.0, 3100.0);
        assert_eq!(outline.solve(&[]), Ok(()));
        assert_pins_hold(&outline);
    }

    #[test]
    fn opposite_walls_of_different_lengths_are_a_conflict() {
        let conflicting = opposite_walls_of_different_lengths();

        let mut solved = conflicting.clone();
        assert_eq!(solved.solve(&[]), Err(Conflict));
        assert_eq!(solved, conflicting);
    }

    #[test]
    fn a_triangle_of_right_angles_is_a_conflict() {
        let mut outline = outline(&[(0.0, 0.0), (1000.0, 0.0), (0.0, 1000.0)]);
        for corner in &mut outline.corners {
            corner.angle = Some(90.0);
        }
        assert_eq!(outline.solve(&[]), Err(Conflict));
    }

    fn opposite_walls_of_different_lengths() -> Outline {
        let mut outline = rectangle();
        for (index, corner) in outline.corners.iter_mut().enumerate() {
            corner.edge.orientation = Some(match index % 2 {
                0 => Orientation::Horizontal,
                _ => Orientation::Vertical,
            });
        }
        outline.corners[0].edge.length = Some(4000.0);
        outline.corners[2].edge.length = Some(3000.0);
        outline
    }

    /// Compare pins whatever their order.
    fn assert_same_pins(mut actual: Vec<Pin>, expected: &[Pin]) {
        let key = |pin: &Pin| format!("{pin:?}");
        let mut expected = expected.to_vec();
        actual.sort_by_key(key);
        expected.sort_by_key(key);
        assert_eq!(actual, expected);
    }

    #[test]
    fn pins_that_hold_are_not_conflicting() {
        assert_eq!(rectangle().conflicting_pins(), []);
        assert_eq!(FloorPlan::dummy().outline.conflicting_pins(), []);
    }

    #[test]
    fn every_pin_of_a_conflict_is_conflicting() {
        // Without either length, the others hold as a rectangle. Without an
        // orientation, they hold as a trapezoid, or with the long wall
        // slanting between the sides. But the short wall cannot slant to
        // reach both sides: its orientation is no part of the conflict.
        assert_same_pins(
            opposite_walls_of_different_lengths().conflicting_pins(),
            &[
                Pin::Length(0),
                Pin::Orientation(0),
                Pin::Orientation(1),
                Pin::Length(2),
                Pin::Orientation(3),
            ],
        );
    }

    #[test]
    fn an_edge_far_from_its_pinned_orientation_turns() {
        let mut outline = rectangle();
        outline.corners[1].edge.orientation = Some(Orientation::Horizontal);
        assert_eq!(outline.solve(&[]), Ok(()));
        assert_pins_hold(&outline);
        // It does not flatten, though turning it that far stretches it.
        assert!(outline.edge_length(1) >= 3000.0);
    }

    #[test]
    fn a_conflict_needing_two_removals_is_found() {
        // No two of these angles can hold together.
        let mut outline = outline(&[(0.0, 0.0), (1000.0, 0.0), (0.0, 1000.0)]);
        for corner in &mut outline.corners {
            corner.angle = Some(90.0);
        }
        assert_same_pins(
            outline.conflicting_pins(),
            &[Pin::Angle(0), Pin::Angle(1), Pin::Angle(2)],
        );
    }

    #[test]
    fn several_conflicts_are_all_found() {
        // Twice two edges pinned to the same orientation, around a corner
        // pinned to a right angle: neither conflict goes away with a pin of
        // the other removed.
        let mut outline = FloorPlan::dummy().outline;
        for corner in &mut outline.corners {
            *corner = Corner::at(corner.position.x, corner.position.y);
        }
        outline.corners[0].edge.orientation = Some(Orientation::Horizontal);
        outline.corners[1].edge.orientation = Some(Orientation::Horizontal);
        outline.corners[1].angle = Some(90.0);
        outline.corners[3].edge.orientation = Some(Orientation::Vertical);
        outline.corners[4].edge.orientation = Some(Orientation::Vertical);
        outline.corners[4].angle = Some(90.0);
        // And a pin out of both.
        outline.corners[2].edge.length = Some(1500.0);

        assert_eq!(outline.clone().solve(&[]), Err(Conflict));
        assert_same_pins(
            outline.conflicting_pins(),
            &[
                Pin::Orientation(0),
                Pin::Orientation(1),
                Pin::Angle(1),
                Pin::Orientation(3),
                Pin::Orientation(4),
                Pin::Angle(4),
            ],
        );
    }

    #[test]
    fn no_edge_is_constrained_without_pins() {
        assert_eq!(rectangle().constrained_edges(), [false; 4]);
    }

    #[test]
    fn an_edge_needs_its_length_and_its_direction() {
        // Of the dummy, only the first edge has both: the second is vertical
        // but of any length.
        let constrained = FloorPlan::dummy().outline.constrained_edges();
        assert_eq!(constrained, [true, false, false, false, false, false]);
    }

    #[test]
    fn angles_alone_constrain_no_edge() {
        let mut outline = rectangle();
        for corner in &mut outline.corners {
            corner.angle = Some(90.0);
        }
        assert_eq!(outline.constrained_edges(), [false; 4]);
    }

    #[test]
    fn a_room_free_to_turn_can_be_fully_constrained() {
        let mut outline = rectangle();
        for corner in &mut outline.corners {
            corner.angle = Some(90.0);
        }
        outline.corners[0].edge.length = Some(4000.0);
        assert_eq!(outline.constrained_edges(), [true, false, true, false]);
        outline.corners[1].edge.length = Some(3000.0);
        assert_eq!(outline.constrained_edges(), [true; 4]);
    }
}
