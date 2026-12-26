//! The plinths along the walls: how they are joined, and the bars to cut them
//! out of.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::FloorPlan;
use crate::geometry::{Point, Vector, distance_to_segment, encloses};

/// Lengths under this many millimeters are nothing.
const NEGLIGIBLE_LENGTH: f64 = 1e-3;
/// Edges turning by less than this, in radians, are a single wall: about half
/// a degree.
const IN_LINE: f64 = 0.01;
/// The sharpest turn the mitres follow, in radians: beyond, they would get
/// infinitely long.
const SHARPEST_TURN: f64 = 2.6;
/// How many ways to share the bars are tried while looking for where to put
/// the joints, then once they are chosen.
const QUICK_SEARCH: usize = 500;
const THOROUGH_SEARCH: usize = 100_000;

/// The plinths to put along the edges that [have one](crate::Edge::has_plinth).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlinthSettings {
    /// Length of the bars as they are sold, in millimeters.
    pub length: f64,
    /// How far the plinths come from the walls, in millimeters: they get
    /// longer around the corners that stick out.
    pub thickness: f64,
    /// What is lost between two pieces cut out of the same bar, in
    /// millimeters.
    pub saw: f64,
    pub joints: PlinthJoints,
    pub joint_cut: JointCut,
    /// Shortest piece to put on a wall longer than a bar, in millimeters.
    /// [`PlinthJoints::Equal`] does not need it.
    pub min_length: f64,
}

/// Where to put the joints of a wall longer than a bar. There are as few of them
/// as possible, but for [`PlinthJoints::FewestBars`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlinthJoints {
    /// Where it takes the fewest bars, with more joints when what the other walls
    /// leave saves one.
    #[default]
    FewestBars,
    /// Whole bars, then what is left of the wall.
    WholeFirst,
    /// Pieces of the same length.
    Equal,
}

/// How to cut the two pieces that meet at a joint of a wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum JointCut {
    Straight,
    /// At 45 degrees, for a piece to go over the other: a joint that opens does
    /// not show the wall. This takes one more thickness of plinth.
    #[default]
    Overlapping,
}

impl Default for PlinthSettings {
    fn default() -> Self {
        Self {
            length: 2400.0,
            thickness: 15.0,
            saw: 3.0,
            joints: PlinthJoints::default(),
            joint_cut: JointCut::default(),
            min_length: 300.0,
        }
    }
}

impl PlinthSettings {
    pub const LENGTH_RANGE: RangeInclusive<f64> = 500.0..=10_000.0;
    pub const THICKNESS_RANGE: RangeInclusive<f64> = 1.0..=50.0;
    pub const SAW_RANGE: RangeInclusive<f64> = 0.0..=10.0;

    /// The same settings within their bounds: a file can hold any value.
    fn clamped(self) -> Self {
        let clamped =
            |value: f64, range: RangeInclusive<f64>| value.clamp(*range.start(), *range.end());
        let length = clamped(self.length, Self::LENGTH_RANGE);
        let thickness = clamped(self.thickness, Self::THICKNESS_RANGE);
        Self {
            length,
            thickness,
            saw: clamped(self.saw, Self::SAW_RANGE),
            joints: self.joints,
            joint_cut: self.joint_cut,
            // Long enough to hold a mitre and an overlapping joint, and short
            // enough to always be possible: equal pieces are over half a bar.
            min_length: self.min_length.max(5.0 * thickness).min(length / 2.0),
        }
    }
}

/// The bars to buy, each with the pieces to cut out of it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plinths {
    /// In the order of their first piece along the walls.
    pub bars: Vec<Bar>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// What the bar is called: from one, in order.
    pub number: usize,
    pub pieces: Vec<PlinthPiece>,
}

/// A piece of plinth, from the left to the right as seen facing its wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlinthPiece {
    /// Its ends along the wall.
    pub start: Point,
    pub end: Point,
    /// The vector of length one going from the wall to the room.
    pub inward: Vector,
    /// How far it comes from the wall, in millimeters.
    pub thickness: f64,
    /// How each end is cut.
    pub cuts: [EndCut; 2],
}

/// How an end of a piece of plinth is cut.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EndCut {
    /// How much further the front goes than the back, in millimeters. Negative
    /// in the corners of the room, and zero for a straight cut.
    pub reach: f64,
    /// How far from a straight cut to turn the saw, in degrees.
    pub angle: f64,
}

impl EndCut {
    /// The mitre between two plinths, for a turn from a wall to the next one:
    /// positive in a corner of the room, and negative around one that sticks
    /// out.
    fn mitre(turn: f64, thickness: f64) -> Self {
        let half = turn.clamp(-SHARPEST_TURN, SHARPEST_TURN) / 2.0;
        Self {
            reach: -thickness * half.tan(),
            angle: half.abs().to_degrees(),
        }
    }

    /// The ends that meet at a joint, on its left then on its right. The left
    /// one goes over the other when they overlap.
    fn joint(cut: JointCut, thickness: f64) -> [Self; 2] {
        match cut {
            JointCut::Straight => [Self::default(); 2],
            JointCut::Overlapping => {
                [thickness, -thickness].map(|reach| Self { reach, angle: 45.0 })
            }
        }
    }

    pub fn is_straight(&self) -> bool {
        self.angle == 0.0
    }
}

impl PlinthPiece {
    /// Length of the side against the wall.
    pub fn back(&self) -> f64 {
        self.start.distance(self.end)
    }

    /// Length of the side seen from the room.
    pub fn front(&self) -> f64 {
        (self.back() + self.cuts[0].reach + self.cuts[1].reach).max(0.0)
    }

    /// How far a point of the floor is from it: zero over it.
    pub fn distance(&self, point: Point) -> f64 {
        let corners = self.corners();
        let sides = || (0..4).map(|side| (corners[side], corners[(side + 1) % 4]));
        if encloses(sides().map(|(a, b)| ([a.x, a.y], [b.x, b.y])), point) {
            return 0.0;
        }
        (sides().map(|(start, end)| distance_to_segment(point, start, end)))
            .fold(f64::INFINITY, f64::min)
    }

    /// Its corners on the floor: the two against the wall from the left, then
    /// those in front of them from the right.
    pub fn corners(&self) -> [Point; 4] {
        let along = (self.end - self.start).normalized();
        let front = |end: Point, reach: f64| {
            end + self.inward * self.thickness + along.map_or(self.inward * 0.0, |a| a * reach)
        };
        [
            self.start,
            self.end,
            front(self.end, self.cuts[1].reach),
            front(self.start, -self.cuts[0].reach),
        ]
    }

    /// Length of bar it takes, from the furthest point to the other.
    pub fn length(&self) -> f64 {
        self.back() + self.cuts[0].reach.max(0.0) + self.cuts[1].reach.max(0.0)
    }
}

/// A straight wall with a plinth.
struct Wall {
    start: Point,
    end: Point,
    inward: Vector,
    thickness: f64,
    cuts: [EndCut; 2],
}

impl Wall {
    /// Length of plinth it takes, see [`PlinthPiece::length`].
    fn length(&self) -> f64 {
        self.whole().length()
    }

    /// Its plinth in a single piece.
    fn whole(&self) -> PlinthPiece {
        PlinthPiece {
            start: self.start,
            end: self.end,
            inward: self.inward,
            thickness: self.thickness,
            cuts: self.cuts,
        }
    }

    /// Its plinth in pieces of the lengths told by a [`Joiner`], with the ends
    /// that meet at each joint.
    fn pieces(&self, lengths: &[f64], joint: [EndCut; 2]) -> Vec<PlinthPiece> {
        let mut whole = self.whole();
        let Some(along) = (self.end - self.start).normalized() else {
            return Vec::new();
        };
        let mut pieces = Vec::new();
        let (last, others) = lengths.split_last().expect("a wall has a piece");
        for length in others {
            let end = whole.start + along * (length - whole.cuts[0].reach.max(0.0));
            pieces.push(PlinthPiece {
                end,
                cuts: [whole.cuts[0], joint[0]],
                ..whole
            });
            whole.start = end;
            whole.cuts[0] = joint[1];
        }
        debug_assert!(
            (whole.length() - joint[0].reach - last).abs() < 1.0,
            "{lengths:?}"
        );
        pieces.push(whole);
        pieces
    }
}

/// How a wall is divided in pieces no longer than a bar.
///
/// All its lengths, those of the walls included, are without the overlap of a
/// joint: this way, the pieces of a wall add up to it however they are joined.
/// The overlap is lost with each piece cut out of a bar, as what the saw takes.
struct Joiner {
    bar: f64,
    /// Lost between two pieces of a bar: the width of the saw and the overlap.
    saw: f64,
    min_length: f64,
}

impl Joiner {
    fn new(settings: &PlinthSettings, overlap: f64) -> Self {
        Self {
            bar: settings.length - overlap,
            saw: settings.saw + overlap,
            min_length: settings.min_length - overlap,
        }
    }

    /// The fewest pieces a wall can be made of.
    fn count(&self, wall: f64) -> usize {
        (((wall - NEGLIGIBLE_LENGTH) / self.bar).ceil() as usize).max(1)
    }

    fn equal(&self, wall: f64) -> Vec<f64> {
        let count = self.count(wall);
        vec![wall / count as f64; count]
    }

    /// Pieces starting with those of the lengths given, then whole bars, then
    /// what is left. A piece that would be too short takes some length from the
    /// one before.
    ///
    /// `None` when this does not make pieces of an allowed length.
    fn starting_with(&self, first: &[f64], wall: f64) -> Option<Vec<f64>> {
        let rest = wall - first.iter().sum::<f64>();
        let mut pieces = first.to_vec();
        if rest > NEGLIGIBLE_LENGTH || pieces.is_empty() {
            let whole = self.count(rest) - 1;
            pieces.extend(std::iter::repeat_n(self.bar, whole));
            pieces.push(rest - whole as f64 * self.bar);
        }
        if let [.., before, last] = &mut pieces[..] {
            let missing = (self.min_length - *last).max(0.0);
            *before -= missing;
            *last += missing;
        }
        let allowed = self.min_length - NEGLIGIBLE_LENGTH..=self.bar + NEGLIGIBLE_LENGTH;
        let is_allowed = rest > -NEGLIGIBLE_LENGTH
            && (pieces.len() == 1 || pieces.iter().all(|piece| allowed.contains(piece)));
        is_allowed.then_some(pieces)
    }

    fn whole_first(&self, wall: f64) -> Vec<f64> {
        (self.starting_with(&[], wall)).unwrap_or_else(|| self.equal(wall))
    }

    /// Divide walls to take as few bars as possible.
    ///
    /// With no more joints than needed, nothing takes fewer bars than starting
    /// with whole ones. So more joints are only added to save a bar, by filling
    /// what the other walls leave in theirs: each wall longer than a bar is
    /// tried in turn, as long as this gets better.
    fn fewest_bars(&self, walls: &[f64]) -> Vec<Vec<f64>> {
        let cost = |divided: &[Vec<f64>]| {
            let pieces = divided.concat();
            (self.pack(&pieces, QUICK_SEARCH).len(), pieces.len())
        };
        let mut best: Vec<_> = walls.iter().map(|&wall| self.whole_first(wall)).collect();
        let mut best_cost = cost(&best);
        let fewest = (walls.iter().sum::<f64>() / self.bar).ceil() as usize;
        loop {
            let before = best_cost;
            for (index, &wall) in walls.iter().enumerate() {
                if best_cost.0 <= fewest {
                    return best;
                }
                if self.count(wall) == 1 {
                    continue;
                }
                let mut divided = best.clone();
                divided[index].clear();
                for start in self.fillings(&divided.concat()) {
                    let Some(pieces) = self.starting_with(&start, wall) else {
                        continue;
                    };
                    divided[index] = pieces;
                    let cost = cost(&divided);
                    if cost < best_cost {
                        (best, best_cost) = (divided.clone(), cost);
                    }
                }
            }
            if best_cost == before {
                return best;
            }
        }
    }

    /// Pieces filling what is left of the bars of some others: all the choices
    /// of one, two or three of them.
    fn fillings(&self, others: &[f64]) -> Vec<Vec<f64>> {
        let gaps: Vec<f64> = (self.pack(others, QUICK_SEARCH).iter())
            .map(|bar| {
                let used: f64 = bar.iter().map(|&piece| others[piece] + self.saw).sum();
                // Whole millimeters are easier to mark.
                (self.bar - used).floor()
            })
            .filter(|&gap| gap >= self.min_length)
            .collect();
        let mut fillings = Vec::new();
        for (a, &first) in gaps.iter().enumerate() {
            fillings.push(vec![first]);
            for (b, &second) in gaps.iter().enumerate().skip(a + 1) {
                fillings.push(vec![first, second]);
                let thirds = gaps[b + 1..].iter();
                fillings.extend(thirds.map(|&third| vec![first, second, third]));
            }
        }
        fillings
    }

    /// Share pieces between as few bars as possible: for each bar, the indexes
    /// of its pieces.
    ///
    /// `tries`: how many ways to try at most. The first one, each piece from
    /// the longest in the first bar with room for it, is rarely far from the
    /// best.
    fn pack(&self, pieces: &[f64], tries: usize) -> Vec<Vec<usize>> {
        // Each piece takes a cut with it, the last one going past the end of
        // the bar.
        let room = self.bar + self.saw + NEGLIGIBLE_LENGTH;
        let taken: Vec<f64> = pieces.iter().map(|piece| piece + self.saw).collect();
        let mut order: Vec<usize> = (0..pieces.len()).collect();
        order.sort_by(|&a, &b| pieces[b].total_cmp(&pieces[a]));
        let mut packing = Packing {
            room,
            fewest: (taken.iter().sum::<f64>() / room).ceil() as usize,
            taken,
            bars: Vec::new(),
            best: None,
            tries,
        };
        packing.search(&order);
        packing.best.unwrap_or_default()
    }
}

/// The search of [`Joiner::pack`].
struct Packing {
    room: f64,
    /// No way takes fewer bars than this.
    fewest: usize,
    taken: Vec<f64>,
    /// What is left of each bar started, and its pieces.
    bars: Vec<(f64, Vec<usize>)>,
    best: Option<Vec<Vec<usize>>>,
    tries: usize,
}

impl Packing {
    /// Put the pieces left in the bars, in all the ways worth trying.
    fn search(&mut self, left: &[usize]) {
        let best = self.best.as_ref().map_or(usize::MAX, Vec::len);
        if self.bars.len() >= best || best <= self.fewest {
            return;
        }
        let Some((&piece, left)) = left.split_first() else {
            self.best = Some(self.bars.iter().map(|(_, bar)| bar.clone()).collect());
            return;
        };
        let taken = self.taken[piece];
        for index in 0..self.bars.len() {
            let room = self.bars[index].0;
            // Bars with the same room are the same choice.
            let is_new = (self.bars[..index].iter())
                .all(|(other, _)| (other - room).abs() > NEGLIGIBLE_LENGTH);
            if room < taken || !is_new {
                continue;
            }
            self.bars[index].0 -= taken;
            self.bars[index].1.push(piece);
            self.search(left);
            self.bars[index].0 = room;
            self.bars[index].1.pop();
            if self.tries == 0 {
                return;
            }
            self.tries -= 1;
        }
        self.bars.push((self.room - taken, vec![piece]));
        self.search(left);
        self.bars.pop();
    }
}

impl FloorPlan {
    /// The straight walls with a plinth, in the order of the outline.
    fn plinth_walls(&self, thickness: f64) -> Vec<Wall> {
        struct Side {
            start: Point,
            end: Point,
            along: Vector,
            inward: Vector,
            has_plinth: bool,
        }
        let outline = &self.outline;
        let sides: Vec<Side> = (outline.corners.iter().enumerate())
            .filter_map(|(index, corner)| {
                let (start, end) = (corner.position, outline.position(index + 1));
                (start.distance(end) > NEGLIGIBLE_LENGTH).then_some(())?;
                Some(Side {
                    start,
                    end,
                    along: (end - start).normalized()?,
                    inward: outline.edge_inward(index)?,
                    has_plinth: corner.edge.has_plinth(),
                })
            })
            .collect();
        let count = sides.len();
        let winding = outline.signed_area().signum();
        // How much the outline turns before a side, toward the inside.
        let turn = |index: usize| {
            let (before, after) = (sides[(index + count - 1) % count].along, sides[index].along);
            (before.cross(after) * winding).atan2(before.dot(after))
        };
        // Whether a side goes on with the plinth of the previous one.
        let goes_on = |index: usize| {
            sides[(index + count - 1) % count].has_plinth
                && sides[index].has_plinth
                && turn(index).abs() < IN_LINE
        };
        let cut = |index: usize| match sides[(index + count - 1) % count].has_plinth
            && sides[index].has_plinth
        {
            true => EndCut::mitre(turn(index), thickness),
            false => EndCut::default(),
        };
        (0..count)
            .filter(|&first| sides[first].has_plinth && !goes_on(first))
            .map(|first| {
                let last = (first..first + count)
                    .take_while(|&index| index == first || goes_on(index % count))
                    .last()
                    .unwrap_or(first);
                let mut wall = Wall {
                    start: sides[first].start,
                    end: sides[last % count].end,
                    inward: sides[first].inward,
                    thickness,
                    cuts: [cut(first), cut((last + 1) % count)],
                };
                // Facing the walls, the outline may go to the left.
                if winding < 0.0 {
                    std::mem::swap(&mut wall.start, &mut wall.end);
                    wall.cuts.reverse();
                }
                wall
            })
            .collect()
    }

    /// Cut the plinths of the edges that [have one](crate::Edge::has_plinth).
    ///
    /// A plinth goes from a corner to the next one, in a single piece when a
    /// bar is long enough. Two of them meet with a mitre, and one that ends
    /// where there is none is cut straight.
    pub fn plinths(&self) -> Plinths {
        let settings = self.plinths.clamped();
        let joint = EndCut::joint(settings.joint_cut, settings.thickness);
        let overlap = joint[0].reach;
        let joiner = Joiner::new(&settings, overlap);
        let walls = self.plinth_walls(settings.thickness);
        let lengths: Vec<f64> = walls.iter().map(|wall| wall.length() - overlap).collect();
        let divided = match settings.joints {
            PlinthJoints::FewestBars => joiner.fewest_bars(&lengths),
            PlinthJoints::WholeFirst => lengths.iter().map(|&l| joiner.whole_first(l)).collect(),
            PlinthJoints::Equal => lengths.iter().map(|&l| joiner.equal(l)).collect(),
        };
        let pieces: Vec<PlinthPiece> = (walls.iter().zip(&divided))
            .flat_map(|(wall, lengths)| wall.pieces(lengths, joint))
            .collect();
        let mut packed = joiner.pack(&divided.concat(), THOROUGH_SEARCH);
        for bar in &mut packed {
            bar.sort_unstable();
        }
        packed.sort_unstable();
        let bars = (packed.into_iter().enumerate())
            .map(|(index, bar)| Bar {
                number: index + 1,
                pieces: bar.into_iter().map(|piece| pieces[piece]).collect(),
            })
            .collect();
        Plinths { bars }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Corner, Outline};

    fn plan(points: &[(f64, f64)], joints: PlinthJoints) -> FloorPlan {
        FloorPlan {
            outline: Outline {
                corners: points.iter().map(|&(x, y)| Corner::at(x, y)).collect(),
            },
            plinths: PlinthSettings {
                joints,
                ..PlinthSettings::default()
            },
            ..FloorPlan::default()
        }
    }

    fn rectangle(width: f64, height: f64) -> [(f64, f64); 4] {
        [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)]
    }

    /// Only the first edge keeps its plinth.
    fn only_the_first(mut plan: FloorPlan) -> FloorPlan {
        for corner in &mut plan.outline.corners[1..] {
            corner.edge.plinth = Some(false);
        }
        plan
    }

    fn pieces(plan: &FloorPlan) -> Vec<PlinthPiece> {
        let bars = plan.plinths().bars.into_iter();
        bars.flat_map(|bar| bar.pieces).collect()
    }

    /// Lengths of the pieces, to the millimeter, from the left.
    fn lengths(plan: &FloorPlan) -> Vec<f64> {
        let mut pieces = pieces(plan);
        pieces.sort_by(|a, b| a.start.x.total_cmp(&b.start.x));
        pieces.iter().map(|piece| piece.length().round()).collect()
    }

    #[test]
    fn plinths_get_shorter_in_corners_and_longer_around_them() {
        // The corner at (1000, 1000) sticks out in the room.
        let room = [
            (0.0, 0.0),
            (2000.0, 0.0),
            (2000.0, 1000.0),
            (1000.0, 1000.0),
            (1000.0, 2000.0),
            (0.0, 2000.0),
        ];
        let mut plan = plan(&room, PlinthJoints::default());
        for _ in 0..2 {
            let pieces = pieces(&plan);
            assert_eq!(pieces.len(), 6);
            let top = pieces.iter().find(|piece| piece.inward.y > 0.5).unwrap();
            assert_eq!((top.back(), top.front().round()), (2000.0, 1970.0));
            assert_eq!(top.length(), 2000.0);
            assert!(top.start.x < top.end.x);
            // The side of the corner: one end goes around, the other does not.
            let side = (pieces.iter())
                .find(|piece| piece.start.x == 1000.0 && piece.end.x == 1000.0)
                .unwrap();
            assert_eq!((side.back(), side.front().round()), (1000.0, 1000.0));
            assert_eq!(side.length().round(), 1015.0);
            // Facing it, the corner that sticks out is on the left.
            assert!(side.cuts[0].reach > 0.0 && side.cuts[1].reach < 0.0);
            assert!((side.cuts[0].angle - 45.0).abs() < 1e-9);
            plan.outline.corners.reverse();
        }
    }

    #[test]
    fn plinths_meet_along_their_mitres() {
        // Corners of all kinds, one of them sticking out.
        let room = [
            (0.0, 0.0),
            (2000.0, 0.0),
            (2300.0, 1000.0),
            (1000.0, 1100.0),
            (900.0, 2000.0),
            (0.0, 2000.0),
        ];
        let pieces = pieces(&plan(&room, PlinthJoints::default()));
        assert_eq!(pieces.len(), 6);
        for piece in &pieces {
            let [_, back, front, _] = piece.corners();
            let next = (pieces.iter())
                .find(|next| next.start.distance(back) < 1e-6)
                .unwrap();
            assert!(
                next.corners()[3].distance(front) < 1e-6,
                "{piece:?} {next:?}"
            );
            let front = piece.corners()[2].distance(piece.corners()[3]);
            assert!((front - piece.front()).abs() < 1e-6);
        }
    }

    #[test]
    fn a_point_over_a_plinth_is_at_no_distance() {
        let pieces = pieces(&plan(&rectangle(2000.0, 1000.0), PlinthJoints::default()));
        let top = pieces.iter().find(|piece| piece.inward.y > 0.5).unwrap();
        let distance = |x, y| top.distance(Point::new(x, y));
        // From the wall to the front, 15 further.
        assert_eq!(distance(1000.0, 1.0), 0.0);
        assert_eq!(distance(1000.0, 14.0), 0.0);
        assert_eq!(distance(1000.0, 20.0), 5.0);
        assert_eq!(distance(1000.0, -5.0), 5.0);
        // On both sides of the mitre.
        assert_eq!(distance(10.0, 5.0), 0.0);
        assert!(distance(5.0, 10.0) > 0.0);
    }

    #[test]
    fn a_plinth_is_cut_straight_where_the_next_edge_has_none() {
        let plan = only_the_first(plan(&rectangle(2000.0, 1000.0), PlinthJoints::default()));
        let pieces = pieces(&plan);
        assert_eq!(pieces.len(), 1);
        assert!(pieces[0].cuts.iter().all(EndCut::is_straight));
        assert_eq!(pieces[0].front(), 2000.0);
    }

    #[test]
    fn edges_the_floor_goes_past_have_no_plinth_unless_asked_for() {
        let mut plan = plan(&rectangle(2000.0, 1000.0), PlinthJoints::default());
        plan.outline.corners[1].edge.inset = Some(-40.0);
        plan.outline.corners[2].edge.inset = Some(5.0);
        assert_eq!(pieces(&plan).len(), 3);
        plan.outline.corners[1].edge.plinth = Some(true);
        assert_eq!(pieces(&plan).len(), 4);
    }

    #[test]
    fn edges_in_line_are_a_single_wall() {
        let mut plan = plan(
            &[
                (1000.0, 0.0),
                (2000.0, 0.0),
                (2000.0, 1000.0),
                (0.0, 1000.0),
                (0.0, 0.0),
            ],
            PlinthJoints::default(),
        );
        assert_eq!(pieces(&plan).len(), 4);
        plan.outline.corners[0].edge.plinth = Some(false);
        assert_eq!(pieces(&plan).len(), 4);
    }

    #[test]
    fn each_strategy_joins_a_long_wall_in_its_way() {
        // Each joint that overlaps takes 15 more.
        for (joint_cut, overlap) in [(JointCut::Straight, 0.0), (JointCut::Overlapping, 15.0)] {
            let lengths = |wall: f64, joints| {
                let mut plan = only_the_first(plan(&rectangle(wall, 1000.0), joints));
                plan.plinths.joint_cut = joint_cut;
                lengths(&plan)
            };
            let twice = 2.0 * overlap;
            for joints in [PlinthJoints::WholeFirst, PlinthJoints::FewestBars] {
                assert_eq!(lengths(6000.0, joints), [2400.0, 2400.0, 1200.0 + twice]);
                // Not a piece of 100.
                assert_eq!(lengths(4900.0, joints), [2400.0, 2200.0 + twice, 300.0]);
                assert_eq!(lengths(2400.0, joints), [2400.0]);
            }
            let equal = PlinthJoints::Equal;
            assert_eq!(lengths(6000.0, equal), [2000.0 + twice / 3.0; 3]);
            assert_eq!(lengths(2400.0, equal), [2400.0]);
        }
    }

    #[test]
    fn the_left_piece_of_a_joint_goes_over_the_right_one() {
        let mut plan = only_the_first(plan(&rectangle(4000.0, 1000.0), PlinthJoints::WholeFirst));
        for _ in 0..2 {
            let pieces = pieces(&plan);
            let [left, right] = &pieces[..] else {
                panic!("{pieces:?}");
            };
            // The front goes to the end of the bar, the back stops before.
            assert_eq!((left.back(), left.front()), (2385.0, 2400.0));
            assert_eq!((right.back(), right.front()), (1615.0, 1600.0));
            assert_eq!([left.cuts[1].angle, right.cuts[0].angle], [45.0; 2]);
            assert!(left.cuts[0].is_straight() && right.cuts[1].is_straight());
            assert!(left.corners()[1].distance(right.corners()[0]) < 1e-6);
            assert!(left.corners()[2].distance(right.corners()[3]) < 1e-6);
            // The same wall, drawn the other way around.
            plan.outline.corners.reverse();
            for (index, corner) in plan.outline.corners.iter_mut().enumerate() {
                corner.edge.plinth = Some(index == 2);
            }
        }
    }

    #[test]
    fn a_wall_as_short_as_an_overlap_has_its_plinth() {
        for joints in [
            PlinthJoints::FewestBars,
            PlinthJoints::WholeFirst,
            PlinthJoints::Equal,
        ] {
            for wall in [5.0, 15.0, 20.0] {
                let plan = only_the_first(plan(&rectangle(wall, 1000.0), joints));
                assert_eq!(lengths(&plan), [wall]);
            }
        }
    }

    #[test]
    fn joints_go_where_the_other_walls_leave_enough_of_a_bar() {
        // Each side leaves 1097 of its bar, which make the top with a whole bar.
        let count = |joints| {
            let mut plan = plan(&rectangle(4500.0, 1300.0), joints);
            plan.outline.corners[2].edge.plinth = Some(false);
            plan.plinths().bars.len()
        };
        assert_eq!(count(PlinthJoints::WholeFirst), 4);
        assert_eq!(count(PlinthJoints::Equal), 4);
        assert_eq!(count(PlinthJoints::FewestBars), 3);
    }

    #[test]
    fn what_is_left_of_a_bar_is_used_unless_the_saw_takes_too_much() {
        let mut plan = plan(&rectangle(1199.0, 500.0), PlinthJoints::default());
        for corner in [1, 3] {
            plan.outline.corners[corner].edge.plinth = Some(false);
        }
        plan.plinths.saw = 2.0;
        assert_eq!(plan.plinths().bars.len(), 1);
        plan.plinths.saw = 3.0;
        assert_eq!(plan.plinths().bars.len(), 2);
    }

    #[test]
    fn the_pieces_cover_the_walls_and_fit_in_their_bars() {
        for step in 0..80 {
            let size = 700.0 + f64::from(step / 2) * 187.0;
            let joint_cut = [JointCut::Straight, JointCut::Overlapping][step as usize % 2];
            let room = [
                (0.0, 0.0),
                (size, 0.0),
                (size * 1.3, size),
                (size * 0.6, size * 0.8),
                (0.0, size * 1.1),
            ];
            let mut bars = Vec::new();
            for joints in [
                PlinthJoints::FewestBars,
                PlinthJoints::WholeFirst,
                PlinthJoints::Equal,
            ] {
                let mut plan = plan(&room, joints);
                plan.plinths.joint_cut = joint_cut;
                let plinths = plan.plinths();
                let covered: f64 = pieces(&plan).iter().map(PlinthPiece::back).sum();
                let around: f64 = (0..5).map(|edge| plan.outline.edge_length(edge)).sum();
                assert!((covered - around).abs() < 0.01, "{covered} {around}");
                for bar in &plinths.bars {
                    let cuts = (bar.pieces.len() - 1) as f64 * 3.0;
                    let taken: f64 = bar.pieces.iter().map(PlinthPiece::length).sum();
                    assert!(taken + cuts < 2400.01, "{bar:?}");
                    assert!(bar.pieces.iter().all(|piece| piece.length() > 299.9));
                }
                bars.push(plinths.bars.len());
            }
            assert!(bars[0] <= bars[1].min(bars[2]), "{size}: {bars:?}");
        }
    }

    #[test]
    fn a_room_without_corners_has_no_plinth() {
        assert_eq!(plan(&[], PlinthJoints::default()).plinths().bars, []);
    }
}
