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
/// How much a held corner moves compared to the others for a same effect.
const HELD_WEIGHT: f64 = 0.05;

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

/// A pin as an equation over the corners it involves, given by their indices.
enum Pin {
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

/// The pins of an outline, with what stays constant while solving them.
struct System {
    pins: Vec<Pin>,
    /// Sign telling which side of the path is inside the room.
    winding: f64,
    /// Length an angle is multiplied by to compare to the other residuals.
    angle_scale: f64,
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
        let mut pins = Vec::new();
        for (index, corner) in outline.corners.iter().enumerate() {
            let (previous, next) = ((index + count - 1) % count, (index + 1) % count);
            // Two corners are needed for an edge, and three for an angle.
            if count >= 2 {
                if let Some(length) = corner.edge.length {
                    let (start, end) = (index, next);
                    pins.push(Pin::Length { start, end, length });
                }
                if let Some(orientation) = corner.edge.orientation {
                    let (start, end) = (index, next);
                    pins.push(Pin::Orientation {
                        start,
                        end,
                        orientation,
                    });
                }
            }
            if count >= 3
                && let Some(degrees) = corner.angle
            {
                pins.push(Pin::Angle {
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
            pins,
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
            self.pins.len(),
            self.pins.iter().map(|pin| match *pin {
                Pin::Length { start, end, length } => {
                    let (start, end) = (at(start), at(end));
                    (end.x - start.x).hypot(end.y - start.y) - length
                }
                Pin::Orientation {
                    start,
                    end,
                    orientation,
                } => match orientation {
                    Orientation::Horizontal => at(end).y - at(start).y,
                    Orientation::Vertical => at(end).x - at(start).x,
                },
                Pin::Angle {
                    previous,
                    corner,
                    next,
                    radians,
                } => {
                    let (previous, corner, next) = (at(previous), at(corner), at(next));
                    let to_previous = (previous.y - corner.y).atan2(previous.x - corner.x);
                    let to_next = (next.y - corner.y).atan2(next.x - corner.x);
                    let angle = self.winding * (to_previous - to_next);
                    // The shortest way around the circle to the pinned angle.
                    let error = angle - radians;
                    let turn = std::f64::consts::TAU;
                    (error - turn * (error / turn).round()) * self.angle_scale
                }
            }),
        )
    }

    /// The derivatives of the residuals, one row per pin and one column per
    /// coordinate.
    fn jacobian(&self, coordinates: &Coordinates) -> DMatrix<f64> {
        let at = |index| point(coordinates, index);
        let mut jacobian = DMatrix::zeros(self.pins.len(), coordinates.len());
        for (row, pin) in self.pins.iter().enumerate() {
            let mut add = |index: usize, x: f64, y: f64| {
                jacobian[(row, 2 * index)] += x;
                jacobian[(row, 2 * index + 1)] += y;
            };
            match *pin {
                Pin::Length { start, end, .. } => {
                    let (dx, dy) = (at(end).x - at(start).x, at(end).y - at(start).y);
                    let length = dx.hypot(dy);
                    // A zero-length edge has no direction to grow along.
                    if length > 0.0 {
                        add(end, dx / length, dy / length);
                        add(start, -dx / length, -dy / length);
                    }
                }
                Pin::Orientation {
                    start,
                    end,
                    orientation,
                } => {
                    let (x, y) = match orientation {
                        Orientation::Horizontal => (0.0, 1.0),
                        Orientation::Vertical => (1.0, 0.0),
                    };
                    add(end, x, y);
                    add(start, -x, -y);
                }
                Pin::Angle {
                    previous,
                    corner,
                    next,
                    ..
                } => {
                    // The direction of a vector turns, per unit of move of its
                    // end, by its perpendicular over its squared length.
                    let turn_of = |end: usize, sign: f64| {
                        let (dx, dy) = (at(end).x - at(corner).x, at(end).y - at(corner).y);
                        let squared_length = dx * dx + dy * dy;
                        let factor = if squared_length > 0.0 {
                            sign * self.winding * self.angle_scale / squared_length
                        } else {
                            0.0
                        };
                        (-dy * factor, dx * factor)
                    };
                    let (previous_x, previous_y) = turn_of(previous, 1.0);
                    let (next_x, next_y) = turn_of(next, -1.0);
                    add(previous, previous_x, previous_y);
                    add(next, next_x, next_y);
                    add(corner, -previous_x - next_x, -previous_y - next_y);
                }
            }
        }
        jacobian
    }
}

impl Outline {
    /// Move the corners so that every pin holds, as little as possible.
    ///
    /// The corner at `held`, typically the one being dragged, stays in place
    /// as much as the pins allow, the others moving in its stead.
    ///
    /// On a [`Conflict`], the outline is left as it is.
    pub fn solve(&mut self, held: Option<usize>) -> Result<(), Conflict> {
        let system = System::new(self);
        if system.pins.is_empty() {
            return Ok(());
        }

        let mut coordinates = coordinates(self);
        let mut weights = DVector::from_element(coordinates.len(), 1.0);
        if let Some(held) = held.filter(|&held| held < self.corners.len()) {
            weights[2 * held] = HELD_WEIGHT;
            weights[2 * held + 1] = HELD_WEIGHT;
        }

        // Levenberg-Marquardt: each step solves the pins as if they were
        // linear, damped to stay where that holds. Among the steps solving
        // them, the damping picks the smallest one.
        let mut residuals = system.residuals(&coordinates);
        let mut cost = residuals.norm_squared();
        let mut damping = INITIAL_DAMPING;
        for _ in 0..MAX_ITERATIONS {
            if residuals.amax() <= TOLERANCE {
                break;
            }
            let mut jacobian = system.jacobian(&coordinates);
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
                    let step = cholesky.solve(&(-&gradient)).component_mul(&weights);
                    let candidate = &coordinates + step;
                    let candidate_residuals = system.residuals(&candidate);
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
        for (index, corner) in self.corners.iter_mut().enumerate() {
            corner.position = point(&coordinates, index);
        }
        Ok(())
    }

    /// For each edge, whether the pins leave it a single length and a single
    /// direction in the room: it can only move along with the whole room.
    ///
    /// This looks at the outline as it is, so it only makes sense once
    /// [solved](Outline::solve).
    pub fn constrained_edges(&self) -> Vec<bool> {
        let count = self.corners.len();
        let system = System::new(self);
        if system.pins.is_empty() {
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
        assert_eq!(solved.solve(Some(1)), Ok(()));
        assert_eq!(solved, rectangle());
    }

    #[test]
    fn pins_that_hold_leave_the_outline_alone() {
        let mut solved = FloorPlan::dummy().outline;
        assert_eq!(solved.solve(None), Ok(()));
        assert_eq!(solved, FloorPlan::dummy().outline);
    }

    #[test]
    fn a_pinned_length_is_reached() {
        let mut outline = rectangle();
        outline.corners[0].edge.length = Some(3500.0);
        assert_eq!(outline.solve(None), Ok(()));
        assert_pins_hold(&outline);
        // Both ends share the move, and the other corners do not move.
        assert_close(outline.corners[0].position.x, 250.0);
        assert_close(outline.corners[1].position.x, 3750.0);
        assert_eq!(outline.corners[2], rectangle().corners[2]);
    }

    #[test]
    fn a_pinned_orientation_is_reached() {
        let mut outline = outline(&[(0.0, 0.0), (4000.0, 200.0), (4000.0, 3000.0)]);
        outline.corners[0].edge.orientation = Some(Orientation::Horizontal);
        outline.corners[1].edge.orientation = Some(Orientation::Vertical);
        outline.corners[1].position.x = 4100.0;
        assert_eq!(outline.solve(None), Ok(()));
        assert_pins_hold(&outline);
    }

    #[test]
    fn a_pinned_angle_is_reached() {
        let mut outline = outline(&[(0.0, 0.0), (1000.0, 0.0), (0.0, 1000.0)]);
        outline.corners[1].angle = Some(60.0);
        assert_eq!(outline.solve(None), Ok(()));
        assert_pins_hold(&outline);
    }

    #[test]
    fn a_pinned_angle_is_reached_whatever_the_winding() {
        let mut outline = outline(&[(0.0, 1000.0), (1000.0, 0.0), (0.0, 0.0)]);
        outline.corners[1].angle = Some(60.0);
        assert_eq!(outline.solve(None), Ok(()));
        assert_pins_hold(&outline);
    }

    #[test]
    fn a_reflex_angle_stays_reflex() {
        let mut outline = FloorPlan::dummy().outline;
        outline.corners[3].angle = Some(250.0);
        assert_eq!(outline.solve(None), Ok(()));
        assert_pins_hold(&outline);
    }

    #[test]
    fn the_other_corners_follow_a_held_one() {
        let mut outline = FloorPlan::dummy().outline;
        outline.corners[1].position = Point::new(4300.0, 400.0);
        assert_eq!(outline.solve(Some(1)), Ok(()));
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
        assert_eq!(outline.solve(None), Ok(()));
        assert_pins_hold(&outline);
    }

    #[test]
    fn opposite_walls_of_different_lengths_are_a_conflict() {
        let mut conflicting = rectangle();
        for (index, corner) in conflicting.corners.iter_mut().enumerate() {
            corner.edge.orientation = Some(match index % 2 {
                0 => Orientation::Horizontal,
                _ => Orientation::Vertical,
            });
        }
        conflicting.corners[0].edge.length = Some(4000.0);
        conflicting.corners[2].edge.length = Some(3000.0);

        let mut solved = conflicting.clone();
        assert_eq!(solved.solve(None), Err(Conflict));
        assert_eq!(solved, conflicting);
    }

    #[test]
    fn a_triangle_of_right_angles_is_a_conflict() {
        let mut outline = outline(&[(0.0, 0.0), (1000.0, 0.0), (0.0, 1000.0)]);
        for corner in &mut outline.corners {
            corner.angle = Some(90.0);
        }
        assert_eq!(outline.solve(None), Err(Conflict));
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
