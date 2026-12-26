//! Rows starting with what is left of the tiles that ended the previous ones.

use std::cmp::Ordering;
use std::rc::Rc;

use super::{NEGLIGIBLE_OVERLAP, Offcuts, Placement, RowFloor, Tile, steps};
use crate::geometry::Point;

/// Offcuts shorter than this many millimeters are dust.
const SHORTEST_OFFCUT: f64 = 1.0;

/// How far the joints stay from the edges of the room the floor goes past, in
/// millimeters along the rows: rooms are not exactly as drawn.
const OVERRUN_MARGIN: f64 = 20.0;

/// Missing the targets by less than this over a whole floor, as measured by
/// [`Rules::shortfall`], is not worth a tile: it is about a millimeter out of
/// 300.
const NEGLIGIBLE_SHORTFALL: f64 = 1e-5;

/// What the rows are made with.
pub(super) struct Rules {
    pub tile: Tile,
    pub joint: f64,
    pub saw: f64,
    /// What is cut off the first tile of the first row, when it is imposed.
    pub length_cut: f64,
    /// The edges of the room the floor goes past, which joints should not
    /// cross.
    pub overrun: Vec<(Point, Point)>,
    pub targets: Offcuts,
}

/// The end of a tile whose start was laid at the end of a row, cut straight.
struct Offcut {
    length: f64,
    /// Index of the placement of the start of the tile.
    from: usize,
}

/// What a way to lay some rows costs.
#[derive(Clone, Copy, Default)]
struct Cost {
    /// How far from the targets it is, zero when they are met.
    shortfall: f64,
    /// How many joints cross an edge of the room, or nearly.
    crossings: usize,
    /// How many new tiles it takes.
    opened: usize,
    /// How many ends of the rows are not a whole tile.
    cut_ends: usize,
    /// Length of tiles that nothing can be made of, in millimeters.
    waste: f64,
}

/// What is saved first in each row, once the targets are met with as few new
/// tiles as possible.
#[derive(Clone, Copy)]
enum Saving {
    Cuts,
    Waste,
}

impl Cost {
    /// The targets come first, then the crossings, the tiles, and what to save.
    fn compare(&self, other: &Self, saving: Saving) -> Ordering {
        let rounded = |value: f64, unit: f64| (value / unit).round();
        let cuts = self.cut_ends.cmp(&other.cut_ends);
        let waste = rounded(self.waste, 0.01).total_cmp(&rounded(other.waste, 0.01));
        rounded(self.shortfall, 1e-6)
            .total_cmp(&rounded(other.shortfall, 1e-6))
            .then(self.crossings.cmp(&other.crossings))
            .then(self.opened.cmp(&other.opened))
            .then(match saving {
                Saving::Cuts => cuts.then(waste),
                Saving::Waste => waste.then(cuts),
            })
    }

    fn add(&mut self, other: &Self) {
        self.shortfall += other.shortfall;
        self.crossings += other.crossings;
        self.opened += other.opened;
        self.cut_ends += other.cut_ends;
        self.waste += other.waste;
    }
}

/// A way to lay a slice of a row.
#[derive(Clone, Copy)]
struct Choice {
    /// From the start of the slice to the end of its first tile: more than the
    /// slice when this tile is cut on both sides.
    start: f64,
    /// Index of the offcut to start with, instead of a new tile.
    offcut: Option<usize>,
    cost: Cost,
}

/// How a slice is divided by a given start.
struct Division {
    tiles: usize,
    /// Length of the first piece.
    first: f64,
    /// Length of the last piece, when it is not the first one.
    last: Option<f64>,
}

impl Rules {
    fn step(&self) -> f64 {
        self.tile.length + self.joint
    }

    fn divide(&self, width: f64, start: f64) -> Division {
        let first = start.min(width);
        let rest = width - start - self.joint;
        if rest <= NEGLIGIBLE_OVERLAP {
            return Division {
                tiles: 1,
                first,
                last: None,
            };
        }
        let after_first = ((rest - NEGLIGIBLE_OVERLAP) / self.step()).ceil();
        let last = rest - (after_first - 1.0) * self.step();
        Division {
            tiles: 1 + after_first as usize,
            first,
            // Only a joint may be left along the wall.
            last: Some(last.min(self.tile.length)),
        }
    }

    /// Length of the offcut left by a tile whose start is laid.
    fn offcut_after(&self, laid: f64) -> f64 {
        (self.tile.length - laid - self.saw).max(0.0)
    }

    /// The joints of a slice, as where the tiles before them end.
    fn joints(&self, slice: &RowFloor, start: f64) -> impl Iterator<Item = f64> {
        let (first, step, end) = (slice.min.x + start, self.step(), slice.max.x);
        (0..)
            .map(move |index| first + f64::from(index) * step)
            .take_while(move |&at| at < end - NEGLIGIBLE_OVERLAP)
    }

    /// How far a start is from the targets. Each is counted relative to its
    /// target and squared, for several small misses to be better than a big one.
    ///
    /// `previous`: the joints of the previous row, in order.
    fn shortfall(
        &self,
        slice: &RowFloor,
        start: f64,
        division: &Division,
        previous: &[f64],
    ) -> f64 {
        let miss = |value: f64, target: f64| match target > 0.0 {
            true => ((target - value) / target).max(0.0).powi(2),
            false => 0.0,
        };
        let min_length = self.targets.min_length.min(self.tile.length);
        // Joints cannot be further from those on both sides.
        let min_spacing = self.targets.min_spacing.min(self.step() / 2.0);
        let spacing = (self.joints(slice, start))
            .flat_map(|at| {
                let after = previous.partition_point(|&other| other < at);
                let around = [after.checked_sub(1), Some(after)];
                around.map(|index| {
                    let other = index.and_then(|index| previous.get(index));
                    other.map_or(f64::INFINITY, |other| (other - at).abs())
                })
            })
            .fold(f64::INFINITY, f64::min);
        miss(division.first, min_length)
            + division.last.map_or(0.0, |last| miss(last, min_length))
            + miss(spacing, min_spacing)
    }

    /// The starts worth trying for a slice of a given width: every millimeter,
    /// and the exact lengths that save a cut.
    fn starts(&self, width: f64, offcuts: &[Offcut]) -> Vec<f64> {
        let length = self.tile.length;
        let longest = length.min(width);
        let exact = [
            // Up to the end of the slice, or a whole tile.
            longest,
            // A whole tile at the end.
            (width - length - self.joint).rem_euclid(self.step()),
        ];
        let mut starts: Vec<f64> = (1..=longest.floor() as u32)
            .map(f64::from)
            .chain(exact)
            .chain(offcuts.iter().map(|offcut| offcut.length))
            .filter(|&start| start >= SHORTEST_OFFCUT && start <= longest)
            .collect();
        // The start of a new tile, or a slice too narrow for anything else.
        if starts.is_empty() || width < length {
            starts.push(length);
        }
        starts
    }

    /// Where the joints of a row would cross an edge the floor goes past, or
    /// nearly: from where to where along the row.
    ///
    /// `top`: where the row starts.
    fn overruns(&self, top: f64) -> Vec<(f64, f64)> {
        let (min, max) = (
            top + NEGLIGIBLE_OVERLAP,
            top + self.tile.width - NEGLIGIBLE_OVERLAP,
        );
        (self.overrun.iter())
            .filter(|(start, end)| start.y.min(end.y) < max && start.y.max(end.y) > min)
            .map(|&(start, end)| {
                // The part of the edge in the row.
                let at = |y: f64| start.x + (end.x - start.x) * (y - start.y) / (end.y - start.y);
                let (from, to) = match start.y == end.y {
                    true => (start.x, end.x),
                    false => (at(start.y.clamp(min, max)), at(end.y.clamp(min, max))),
                };
                (from.min(to) - OVERRUN_MARGIN, from.max(to) + OVERRUN_MARGIN)
            })
            .collect()
    }

    /// How many of the first and the last tile of a slice are cut.
    ///
    /// `top`: where its row starts.
    fn cut_ends(&self, slice: &RowFloor, top: f64, start: f64, division: &Division) -> usize {
        let is_cut = |laid: f64, at: f64| {
            laid < self.tile.length - NEGLIGIBLE_OVERLAP
                || slice.crosses(Point::new(at, top), self.tile)
        };
        let first_at = slice.min.x + start - self.tile.length;
        let last_at = first_at + (division.tiles - 1) as f64 * self.step();
        usize::from(is_cut(division.first, first_at))
            + usize::from(division.last.is_some_and(|last| is_cut(last, last_at)))
    }

    /// The least bad way to lay a slice.
    ///
    /// `top`: where its row starts.
    fn choose(
        &self,
        (slice, top): (&RowFloor, f64),
        starts: &[f64],
        previous: &[f64],
        overruns: &[(f64, f64)],
        offcuts: &[Offcut],
        saving: Saving,
    ) -> Choice {
        let width = slice.max.x - slice.min.x;
        let length = self.tile.length;
        let choice = |&start: &f64| {
            let division = self.divide(width, start);
            // The end of a tile, unless it is laid from its own start.
            let offcut = match start < length {
                true => (offcuts.iter().enumerate().rev())
                    .filter(|(_, offcut)| offcut.length >= division.first)
                    .min_by(|(_, a), (_, b)| a.length.total_cmp(&b.length)),
                false => None,
            };
            let cut_from = offcut.map_or(length, |(_, offcut)| offcut.length);
            let mut waste = if start < length {
                cut_from - division.first
            } else {
                0.0
            };
            // Of a tile whose start is laid, the end is kept if it is worth it.
            let laid_from_start = match division.last {
                Some(last) => Some(last),
                None => (start >= length).then_some(division.first),
            };
            let left = laid_from_start.map_or(0.0, |laid| self.offcut_after(laid));
            if left < self.targets.min_length {
                waste += left;
            }
            Choice {
                start,
                offcut: offcut.map(|(index, _)| index),
                cost: Cost {
                    shortfall: self.shortfall(slice, start, &division, previous),
                    crossings: (self.joints(slice, start))
                        .filter(|&at| overruns.iter().any(|&(from, to)| at > from && at < to))
                        .count(),
                    opened: division.tiles - usize::from(offcut.is_some()),
                    cut_ends: self.cut_ends(slice, top, start, &division),
                    waste,
                },
            }
        };
        (starts.iter().map(choice))
            .min_by(|a, b| a.cost.compare(&b.cost, saving))
            .expect("there is always a start to try")
    }

    /// The start that the cut asked for on the first tile imposes to a slice.
    fn imposed_start(&self, slice: &RowFloor) -> f64 {
        // The first tile starts from the origin.
        let from_origin = slice.min.x.rem_euclid(self.step());
        match self.tile.length - from_origin {
            start if start > NEGLIGIBLE_OVERLAP => start,
            // In a joint: it goes along the wall.
            _ => self.tile.length,
        }
    }
}

/// Lay each row, in as many slices as it has parts of floor apart from each
/// other, starting each slice with an offcut of the previous ones when that is
/// the least bad choice.
///
/// Whole tiles at the ends of the rows save cuts, but leave no offcut to start
/// another row with. Whether this takes more tiles in the end only shows once
/// all the rows are laid, so both ways are tried.
pub(super) fn place(floor: &RowFloor, rules: &Rules) -> Vec<Placement> {
    let (fewer_cuts, mut cost) = place_saving(floor, rules, Saving::Cuts);
    let (less_waste, mut other_cost) = place_saving(floor, rules, Saving::Waste);
    for cost in [&mut cost, &mut other_cost] {
        cost.shortfall = (cost.shortfall / NEGLIGIBLE_SHORTFALL).round() * NEGLIGIBLE_SHORTFALL;
    }
    match cost.compare(&other_cost, Saving::Cuts) {
        Ordering::Greater => less_waste,
        _ => fewer_cuts,
    }
}

fn place_saving(floor: &RowFloor, rules: &Rules, saving: Saving) -> (Vec<Placement>, Cost) {
    let mut total = Cost::default();
    let (tile, step) = (rules.tile, rules.step());
    let row_step = tile.width + rules.joint;
    let mut placements: Vec<Placement> = Vec::new();
    let mut offcuts: Vec<Offcut> = Vec::new();
    let mut previous: Vec<f64> = Vec::new();
    for row in steps(floor.min.y, floor.max.y, row_step) {
        let top = row as f64 * row_step;
        let overruns = rules.overruns(top);
        let mut joints = Vec::new();
        for slice in floor.slices(top, tile.width) {
            let (from, to) = (slice.min.x, slice.max.x);
            // The joints across a wall do not matter.
            let around: Vec<f64> = (previous.iter().copied())
                .filter(|&at| at > from && at < to)
                .collect();
            let is_first =
                row == 0 && (from..=to).contains(&(rules.length_cut + NEGLIGIBLE_OVERLAP));
            let starts = match is_first && rules.length_cut > 0.0 {
                true => vec![rules.imposed_start(&slice)],
                false => rules.starts(to - from, &offcuts),
            };
            let Choice {
                start,
                offcut,
                cost,
            } = rules.choose((&slice, top), &starts, &around, &overruns, &offcuts, saving);
            total.add(&cost);
            joints.extend(rules.joints(&slice, start));

            let first = placements.len();
            let slice = Rc::new(slice);
            let mut at = from + start - tile.length;
            while at < to - NEGLIGIBLE_OVERLAP {
                placements.push(Placement {
                    at: Point::new(at, top),
                    slice: Some(Rc::clone(&slice)),
                    cut_from: None,
                });
                at += step;
            }
            if let Some(index) = offcut {
                let from = offcuts.remove(index).from;
                placements[from].cut_from = Some(from);
                placements[first].cut_from = Some(from);
            }
            let last = placements.len() - 1;
            if last > first || start >= tile.length {
                let laid = to - placements[last].at.x;
                let length = rules.offcut_after(laid);
                if length >= SHORTEST_OFFCUT {
                    offcuts.push(Offcut { length, from: last });
                }
            }
        }
        joints.sort_by(f64::total_cmp);
        previous = joints;
    }
    (placements, total)
}

#[cfg(test)]
mod tests {
    use super::super::{Layout, Pattern, PatternSettings, Tiling};
    use super::*;
    use crate::{Corner, FloorPlan, Outline, Region};

    fn plan(points: &[(f64, f64)], length: f64, min_length: f64, min_spacing: f64) -> FloorPlan {
        let corners = points.iter().map(|&(x, y)| Corner::at(x, y)).collect();
        FloorPlan {
            outline: Outline { corners },
            default_inset: 0.0,
            tiling: Tiling {
                tile: Tile {
                    length,
                    width: 100.0,
                },
                saw: 0.0,
                pattern: PatternSettings {
                    selected: Pattern::Offcuts,
                    offcuts: Offcuts {
                        min_length,
                        min_spacing,
                    },
                    ..PatternSettings::default()
                },
                ..Tiling::default()
            },
            ..FloorPlan::default()
        }
    }

    fn rectangle(width: f64, height: f64) -> [(f64, f64); 4] {
        [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)]
    }

    fn extent(region: &Region) -> (f64, f64) {
        let xs = || region.boundary.iter().map(|point| point.x);
        (
            xs().fold(f64::INFINITY, f64::min),
            xs().fold(f64::NEG_INFINITY, f64::max),
        )
    }

    /// The pieces of each row from the left, as where they start and end.
    fn rows(layout: &Layout, count: usize) -> Vec<Vec<(f64, f64)>> {
        let mut rows = vec![Vec::new(); count];
        for piece in layout.tiles.iter().flat_map(|tile| &tile.pieces) {
            let top = (piece.boundary.iter()).fold(f64::INFINITY, |top, point| top.min(point.y));
            rows[(top / 100.0).round() as usize].push(extent(piece));
        }
        for row in &mut rows {
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        rows
    }

    #[test]
    fn a_row_starts_with_what_the_previous_one_left() {
        // Each row ends with half a tile.
        let layout = plan(&rectangle(1000.0, 400.0), 400.0, 0.0, 0.0).layout();
        assert_eq!(layout.needed, 10);
        let rows = rows(&layout, 4);
        let first: Vec<f64> = rows.iter().map(|row| row[0].1.round()).collect();
        assert_eq!(first, [400.0, 200.0, 400.0, 200.0]);
        // The end of a row and the start of the next one are the same tile.
        let shared: Vec<_> = (layout.cut.iter())
            .filter(|cut| cut.pieces.len() > 1)
            .collect();
        assert_eq!(shared.len(), 2);
        for cut in shared {
            let [end, start] = &cut.pieces[..] else {
                panic!("{cut:?}");
            };
            assert_eq!(extent(layout.region(end)).1.round(), 1000.0);
            assert_eq!(extent(layout.region(start)).0.round(), 0.0);
        }
    }

    #[test]
    fn rows_meet_the_targets_when_they_can() {
        // Starting with a whole tile would end the row with 50.
        let layout = plan(&rectangle(2050.0, 1000.0), 1000.0, 300.0, 200.0).layout();
        let rows = rows(&layout, 10);
        for (index, row) in rows.iter().enumerate() {
            for piece in [row[0], row[row.len() - 1]] {
                assert!(piece.1 - piece.0 > 299.9, "{index}: {row:?}");
            }
            let joints = |row: &[(f64, f64)]| -> Vec<f64> {
                row[..row.len() - 1].iter().map(|piece| piece.1).collect()
            };
            if let Some(next) = rows.get(index + 1) {
                for at in joints(row) {
                    for other in joints(next) {
                        assert!((at - other).abs() > 199.9, "{index}: {row:?} {next:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_row_ends_with_a_whole_tile_when_it_can() {
        // The left wall leans, so that the start of each row is always cut.
        let room = [(300.0, 0.0), (2790.0, 0.0), (2790.0, 300.0), (0.0, 300.0)];
        let layout = plan(&room, 1000.0, 300.0, 0.0).layout();
        for row in rows(&layout, 3) {
            let (start, end) = row[row.len() - 1];
            assert_eq!((start.round(), end.round()), (1790.0, 2790.0), "{row:?}");
        }
    }

    #[test]
    fn whole_tiles_at_the_ends_do_not_take_more_tiles() {
        // Ending all the rows with a whole tile would start each of them with a
        // new one, whose other half is lost.
        let room = [(10.0, 0.0), (1400.0, 0.0), (1400.0, 400.0), (0.0, 400.0)];
        let layout = plan(&room, 1000.0, 300.0, 0.0).layout();
        assert_eq!(layout.needed, 6);
    }

    #[test]
    fn joints_do_not_cross_the_edges_the_floor_goes_past() {
        // The second row goes 20 under a piece of furniture, from 500 to 1200.
        let room = [
            (0.0, 0.0),
            (3000.0, 0.0),
            (3000.0, 300.0),
            (1200.0, 300.0),
            (1200.0, 170.0),
            (500.0, 170.0),
            (500.0, 300.0),
            (0.0, 300.0),
        ];
        let mut plan = plan(&room, 1000.0, 300.0, 200.0);
        // Along a wall, nothing keeps the joints away.
        let crosses = |plan: &FloorPlan| {
            (rows(&plan.layout(), 3)[1].iter()).any(|piece| piece.1 > 481.0 && piece.1 < 1219.0)
        };
        assert!(crosses(&plan));
        for corner in &mut plan.outline.corners[3..6] {
            corner.edge.inset = Some(-20.0);
        }
        assert!(!crosses(&plan));
    }

    #[test]
    fn targets_out_of_reach_are_missed_by_as_little_as_possible() {
        // No way to have both ends over 900: they share what there is.
        let layout = plan(&rectangle(1400.0, 100.0), 1000.0, 900.0, 0.0).layout();
        let lengths: Vec<f64> = (rows(&layout, 1)[0].iter())
            .map(|(a, b)| (b - a).round())
            .collect();
        assert_eq!(lengths, [700.0, 700.0]);
    }

    #[test]
    fn the_parts_of_a_row_on_both_sides_of_a_wall_are_on_their_own() {
        // A wall comes up from the bottom, between 1200 and 1300.
        let room = [
            (0.0, 0.0),
            (2500.0, 0.0),
            (2500.0, 300.0),
            (1300.0, 300.0),
            (1300.0, 100.0),
            (1200.0, 100.0),
            (1200.0, 300.0),
            (0.0, 300.0),
        ];
        let layout = plan(&room, 1000.0, 300.0, 200.0).layout();
        for row in &rows(&layout, 3)[1..] {
            let (left, right): (Vec<(f64, f64)>, Vec<_>) =
                row.iter().partition(|piece| piece.0 < 1250.0);
            for side in [left, right] {
                assert_eq!(side.len(), 2);
                assert!(
                    (side.iter()).all(|piece| piece.1 - piece.0 > 299.9),
                    "{side:?}"
                );
            }
        }
    }

    #[test]
    fn a_slanted_end_is_cut_straight_before_it_is_reused() {
        // The right wall leans: rows are from 1500 to 1300 long.
        let room = [(0.0, 0.0), (1500.0, 0.0), (1300.0, 200.0), (0.0, 200.0)];
        let mut plan = plan(&room, 1000.0, 100.0, 100.0);
        plan.tiling.saw = 3.0;
        let layout = plan.layout();
        let shared = (layout.cut.iter())
            .find(|cut| cut.pieces.len() > 1)
            .unwrap();
        let [end, start] = &shared.pieces[..] else {
            panic!("{shared:?}");
        };
        // From the longest side of the end, the first row being laid whole.
        assert_eq!(extent(&end.in_tile).1.round(), 500.0);
        assert!(extent(&start.in_tile).0 >= 502.9);
        assert_eq!(extent(&start.in_tile).1.round(), 1000.0);
    }

    #[test]
    fn a_cut_asked_for_on_the_first_tile_is_followed() {
        let mut plan = plan(&rectangle(2000.0, 200.0), 1000.0, 300.0, 200.0);
        assert_eq!(rows(&plan.layout(), 2)[0][0].1.round(), 1000.0);
        for (cut, first) in [(250.0, 750.0), (900.0, 100.0), (1000.0, 1000.0)] {
            plan.tiling.length_cut = cut;
            assert_eq!(rows(&plan.layout(), 2)[0][0].1.round(), first);
        }
    }
}
