//! The canvas the outline of the room is drawn and edited on.

use eframe::egui;
use tile_it::{
    CutTile, Edge, FloorPlan, Layout, Orientation, Outline, Pin, Plinths, Point, Region, Tile,
    Vector, crosses_box,
};

use crate::plinth_list;

/// Space kept free around the outline when fitting it to the canvas.
const MARGIN: f32 = 48.0;
const CORNER_RADIUS: f32 = 4.0;
/// Side of the square around a corner that grabs it.
const CORNER_GRAB_SIZE: f32 = 16.0;
/// Distance from an edge within which a corner can be inserted on it.
const EDGE_GRAB_DISTANCE: f32 = 8.0;

/// Bounds of the zoom, in screen points per millimeter.
const SCALE_RANGE: (f64, f64) = (0.002, 20.0);
/// Zoom factor per point of scroll, as an exponent.
const SCROLL_ZOOM_SPEED: f32 = 0.005;

/// The grid lines are never closer than this on screen.
const GRID_MIN_SPACING: f64 = 8.0;
/// One grid line out of this many is a major one.
const GRID_MAJOR_EVERY: i64 = 10;

// The canvas keeps its own dark palette whatever the theme of the app.
pub const BACKGROUND: egui::Color32 = egui::Color32::from_gray(34);
const GRID_MINOR: egui::Color32 = egui::Color32::from_gray(41);
const GRID_MAJOR: egui::Color32 = egui::Color32::from_gray(50);
pub const OUTLINE: egui::Color32 = egui::Color32::from_gray(215);
/// Color of an edge whose length and direction are both set by the pins: a
/// muted green, to tell it apart without drawing the eye.
const CONSTRAINED: egui::Color32 = egui::Color32::from_rgb(140, 190, 160);
/// Tint of the surface the flooring covers, over the background and the grid.
const FLOOR: egui::Color32 = egui::Color32::from_rgba_premultiplied(14, 14, 12, 14);
/// Color of the border of the floor, where it is not the outline.
pub const FLOOR_BORDER: egui::Color32 = egui::Color32::from_gray(120);
/// Lengths of the dashes of the border of the floor and of the gaps between
/// them, on screen.
pub const FLOOR_DASHES: (f32, f32) = (6.0, 4.0);
/// Color of the outline of the room over the tiles, where it only tells how far
/// the walls are.
const FAINT_OUTLINE: egui::Color32 = egui::Color32::from_gray(130);
/// Distance between the dots of this outline, and their radius, on screen.
const OUTLINE_DOTS: (f32, f32) = (5.0, 0.8);
const WHOLE_TILE: egui::Color32 = egui::Color32::from_rgb(104, 94, 80);
pub const CUT_TILE: egui::Color32 = egui::Color32::from_rgb(72, 68, 63);
const TILE_BORDER: egui::Color32 = egui::Color32::from_gray(28);
const PLINTH: egui::Color32 = egui::Color32::from_rgb(200, 165, 115);
/// How close to a plinth the pointer is over it, on screen: from far, they are
/// too thin to point at.
const PLINTH_GRAB_DISTANCE: f64 = 4.0;
/// Tint of the pieces cut out of the same tile as the one under the pointer.
pub const SAME_TILE: egui::Color32 = egui::Color32::from_rgba_premultiplied(32, 60, 90, 90);
/// Largest size of the drawing of the tile under the pointer and of where to
/// cut it.
const CUT_TOOLTIP_SIZE: egui::Vec2 = egui::vec2(476.0, 296.0);
/// Space around this drawing for the lengths.
const CUT_DRAWING_MARGIN: egui::Vec2 = egui::vec2(58.0, 38.0);
const LABEL: egui::Color32 = egui::Color32::from_gray(170);
/// Color of the pins that hold.
pub const PIN: egui::Color32 = egui::Color32::from_gray(240);
const ICON_BACKGROUND: egui::Color32 = egui::Color32::from_gray(62);
pub const HIGHLIGHT: egui::Color32 = egui::Color32::from_rgb(90, 170, 255);
/// Color of the corners and edges whose pins are in conflict.
const CONFLICT: egui::Color32 = egui::Color32::from_rgb(235, 85, 85);

pub const LABEL_FONT_SIZE: f32 = 13.0;
/// Side of the icon of a pin.
const ICON_SIZE: f32 = 14.0;
const ICON_GAP: f32 = 4.0;
/// Distance from a corner to the center of the label of its pinned angle.
const ANGLE_LABEL_DISTANCE: f32 = 40.0;
/// Offset between the two layers of a bold text: the fonts of egui have no
/// bold face.
const BOLD_OFFSET: f32 = 0.6;

/// Distance from what a pin editor pins down to the top of the editor.
const EDITOR_OFFSET: f32 = 14.0;
const EDITOR_WIDTH: f32 = 64.0;

/// Padding of the background of a label around its content.
const LABEL_PADDING: f32 = 3.0;
/// Length of an edge that has to stay visible on each side of its label, on
/// screen: a shorter edge gets no label, until it is hovered.
const LABEL_END_GAP: f32 = 4.0;
/// Gap between an edge and its label when it is shown beside it.
const LABEL_ASIDE_GAP: f32 = 10.0;
const EDGE_WIDTH: f32 = 2.0;
/// How much wider an edge is under the pointer.
const HOVERED_EDGE_GROWTH: f32 = 2.0;
/// How much bigger the text or the icon of a label is under the pointer.
const HOVERED_LABEL_GROWTH: f32 = 2.0;

#[derive(Default)]
pub struct Canvas {
    view: View,
    fit: Fit,
    /// Offset from the pointer to the corner being dragged, so that the corner
    /// does not jump under the pointer when grabbed off-center.
    grab_offset: egui::Vec2,
    /// Corner just inserted, following the pointer until the button that
    /// inserted it is released.
    inserted_corner: Option<usize>,
    /// Corners moved by the pointer on this frame, which the solver moves the
    /// other corners around.
    held_corners: Vec<usize>,
    /// The edge being dragged.
    dragged_edge: Option<EdgeDrag>,
    /// The pins in conflict, kept from a frame to the next as long as the
    /// pins do not change: they take long to find.
    conflict: Option<Conflict>,
    /// Where the labels of the edges were drawn on the last frame: they take
    /// the pointer for their edge.
    edge_labels: Vec<Option<egui::Rect>>,
    /// Where the pinned angles were drawn on the last frame, by corner.
    angle_labels: Vec<(usize, egui::Rect)>,
    /// What the context menu of the canvas was opened on.
    menu: Option<Hit>,
    /// Where on the floor it was opened, for the corner it can add.
    menu_at: Option<Point>,
    /// The value being typed.
    editor: Option<Editor>,
    /// The selected edges, the last one selected at the end: what the menu of
    /// an edge acts on.
    selection: Vec<usize>,
    /// The edges that a click would add to the selection as a run, shown
    /// ahead of it.
    previewed: Vec<usize>,
    /// How many corners the outline had when the edges were selected: they are
    /// other edges once corners come or go.
    selected_among: usize,
}

/// An edge following the pointer across its direction.
struct EdgeDrag {
    edge: usize,
    /// Where on the floor the pointer took the edge.
    grabbed: Point,
    /// Where the ends of the edge were then.
    ends: [Point; 2],
    /// The direction the edge moves in, of length one.
    normal: Vector,
}

/// What is under the pointer, corners aside.
#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Edge(usize),
    /// The pinned angle of a corner.
    Angle(usize),
}

/// What a value typed in the editor sets.
#[derive(Clone, PartialEq)]
enum Target {
    /// A pinned length or angle.
    Pin(Pin),
    /// The inset of some edges: how far from them the flooring stops, or how
    /// far past them it goes when `under`.
    Inset { edges: Vec<usize>, under: bool },
}

impl Target {
    /// Above the field, the unit after it, and the button taking the value
    /// away.
    fn texts(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Pin(Pin::Angle(_)) => ("Lock angle", "°", "Unlock"),
            Self::Pin(_) => ("Lock length", "mm", "Unlock"),
            Self::Inset { under: false, .. } => ("Gap to the flooring", "mm", "Default"),
            Self::Inset { under: true, .. } => ("Flooring goes under by", "mm", "Default"),
        }
    }

    /// The insets of the edges, where they still exist.
    fn insets<'a>(
        edges: &'a [usize],
        outline: &'a mut Outline,
    ) -> impl Iterator<Item = &'a mut Option<f64>> {
        (outline.corners.iter_mut().enumerate())
            .filter(|(index, _)| edges.contains(index))
            .map(|(_, corner)| &mut corner.edge.inset)
    }

    /// Whether there is a value to take away.
    fn is_set(&self, outline: &mut Outline) -> bool {
        match self {
            Self::Pin(pin) => pinned_value(outline, *pin).is_some_and(|pinned| pinned.is_some()),
            Self::Inset { edges, .. } => Self::insets(edges, outline).any(|inset| inset.is_some()),
        }
    }

    fn set(&self, outline: &mut Outline, value: Option<f64>) {
        match self {
            Self::Pin(pin) => {
                if let Some(pinned) = pinned_value(outline, *pin) {
                    *pinned = value;
                }
            }
            Self::Inset { edges, under } => {
                // Under an edge is a negative inset, but for no distance at all.
                let value = value.map(|value| match under {
                    true if value > 0.0 => -value,
                    _ => value,
                });
                Self::insets(edges, outline).for_each(|inset| *inset = value);
            }
        }
    }

    /// The value the editor starts from: the one set, or failing that the
    /// current one for a pin, and nothing for insets that are not all the same.
    fn start(&self, outline: &mut Outline) -> Option<f64> {
        match self {
            Self::Pin(pin) => {
                let current = match *pin {
                    Pin::Length(index) => outline.edge_length(index),
                    Pin::Angle(index) => outline.corner_angle(index),
                    Pin::Orientation(_) => return None,
                };
                Some(pinned_value(outline, *pin)?.unwrap_or(current))
            }
            Self::Inset { edges, under } => {
                let mut insets = Self::insets(edges, outline).map(|inset| *inset);
                let first = insets.next()??;
                let same = insets.all(|inset| inset == Some(first));
                let of_this_kind = (first < 0.0) == *under;
                (same && of_this_kind).then_some(first.abs())
            }
        }
    }
}

/// The field a value is typed in.
struct Editor {
    target: Target,
    text: String,
    /// Whether it is yet to be shown, and to take the keyboard.
    opening: bool,
}

impl Editor {
    /// The value typed, if it is one the target can take.
    fn value(&self) -> Option<f64> {
        let value: f64 = self.text.trim().replace(',', ".").parse().ok()?;
        let valid = match self.target {
            Target::Pin(Pin::Angle(_)) => value > 0.0 && value < 360.0,
            Target::Pin(_) => value > 0.0 && value.is_finite(),
            Target::Inset { .. } => value >= 0.0 && value.is_finite(),
        };
        valid.then_some(value)
    }

    /// Set the value typed, if any.
    fn commit(&self, outline: &mut Outline) {
        if let Some(value) = self.value() {
            self.target.set(outline, Some(value));
        }
    }
}

/// The value of a pinned length or angle.
fn pinned_value(outline: &mut Outline, pin: Pin) -> Option<&mut Option<f64>> {
    match pin {
        Pin::Length(index) => {
            (outline.corners.get_mut(index)).map(|corner| &mut corner.edge.length)
        }
        Pin::Angle(index) => (outline.corners.get_mut(index)).map(|corner| &mut corner.angle),
        Pin::Orientation(_) => None,
    }
}

/// The pins of an outline in conflict.
struct Conflict {
    /// The pins of the outline this was found for, by corner.
    pins: Vec<(Option<f64>, Edge)>,
    conflicting: Vec<Pin>,
}

impl Conflict {
    fn pins_of(outline: &Outline) -> Vec<(Option<f64>, Edge)> {
        (outline.corners.iter())
            .map(|corner| (corner.angle, corner.edge.clone()))
            .collect()
    }

    fn of(outline: &Outline) -> Self {
        Self {
            pins: Self::pins_of(outline),
            conflicting: outline.conflicting_pins(),
        }
    }

    /// Whether to draw a pin as in conflict.
    fn has(&self, pin: Pin) -> bool {
        // Pins that conflict but cannot be told apart all show.
        self.conflicting.is_empty() || self.conflicting.contains(&pin)
    }

    /// Whether to draw an edge as in conflict.
    fn has_edge(&self, index: usize) -> bool {
        self.has(Pin::Length(index)) || self.has(Pin::Orientation(index))
    }
}

/// Whether the view follows the outline or the user.
#[derive(Default, Clone, Copy, PartialEq)]
enum Fit {
    /// The outline is to be fitted on the next frame.
    #[default]
    Pending,
    /// The outline was fitted to a canvas of this size, and is fitted again
    /// when the canvas is resized.
    Fitted(egui::Vec2),
    /// The user panned or zoomed: the view is left alone.
    Manual,
}

/// The mapping between the floor, in millimeters, and the screen.
#[derive(Clone, Copy)]
struct View {
    /// Point of the floor shown at the center of the canvas.
    center: Point,
    /// Screen points per millimeter.
    scale: f64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            center: Point::new(0.0, 0.0),
            scale: 1.0,
        }
    }
}

impl View {
    fn fit(outline: &Outline, canvas_size: egui::Vec2) -> Self {
        let positions = || outline.corners.iter().map(|corner| corner.position);
        let min_x = positions().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let max_x = positions().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        let min_y = positions().map(|p| p.y).fold(f64::INFINITY, f64::min);
        let max_y = positions().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);

        let available = (canvas_size - egui::Vec2::splat(2.0 * MARGIN)).max(egui::Vec2::ZERO);
        let scale = (f64::from(available.x) / (max_x - min_x))
            .min(f64::from(available.y) / (max_y - min_y));
        // An outline without extent, or a canvas without room, has no fit.
        if !scale.is_finite() || scale <= 0.0 {
            return Self::default();
        }
        Self {
            center: Point::new((min_x + max_x) / 2.0, (min_y + max_y) / 2.0),
            scale: scale.clamp(SCALE_RANGE.0, SCALE_RANGE.1),
        }
    }

    fn to_screen(self, point: Point, canvas: egui::Rect) -> egui::Pos2 {
        let offset = egui::vec2(
            ((point.x - self.center.x) * self.scale) as f32,
            ((point.y - self.center.y) * self.scale) as f32,
        );
        canvas.center() + offset
    }

    fn to_floor(self, pos: egui::Pos2, canvas: egui::Rect) -> Point {
        let offset = pos - canvas.center();
        Point::new(
            self.center.x + f64::from(offset.x) / self.scale,
            self.center.y + f64::from(offset.y) / self.scale,
        )
    }

    /// Move the floor by an offset on screen.
    fn pan(&mut self, delta: egui::Vec2) {
        self.center.x -= f64::from(delta.x) / self.scale;
        self.center.y -= f64::from(delta.y) / self.scale;
    }

    /// Zoom by `factor`, keeping the point of the floor under `anchor` in place.
    fn zoom(&mut self, factor: f64, anchor: egui::Pos2, canvas: egui::Rect) {
        let anchored = self.to_floor(anchor, canvas);
        self.scale = (self.scale * factor).clamp(SCALE_RANGE.0, SCALE_RANGE.1);
        let offset = anchor - canvas.center();
        self.center = Point::new(
            anchored.x - f64::from(offset.x) / self.scale,
            anchored.y - f64::from(offset.y) / self.scale,
        );
    }
}

impl Canvas {
    /// Fit the outline to the canvas again on the next frame.
    pub fn zoom_to_fit(&mut self) {
        self.fit = Fit::Pending;
    }

    /// Drop what is being done on the outline, which is about to be replaced.
    pub fn cancel(&mut self) {
        self.editor = None;
        self.menu = None;
        self.dragged_edge = None;
        self.inserted_corner = None;
        self.selection.clear();
    }

    /// Show the tiles laid on the floor of a plan, with its outline in the
    /// background: nothing of it can be changed, and nothing tells of its pins.
    ///
    /// `listed`: the tile to cut that is pointed at elsewhere, whose pieces are
    /// highlighted.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        plan: &FloorPlan,
        layout: &Layout,
        listed: Option<&CutTile>,
    ) {
        let outline = &plan.outline;
        let floor = plan.floor();
        let (response, painter) = self.backdrop(ui, outline, &floor);
        let (canvas, view) = (response.rect, self.view);
        tiles(&painter, view, canvas, layout);
        let pointed = (response.hover_pos())
            .filter(|_| !response.dragged())
            .and_then(|pointer| layout.cut_at(view.to_floor(pointer, canvas)));
        if let Some(cut) = pointed.map(|(cut, _)| cut).or(listed) {
            for piece in &cut.pieces {
                highlight(&painter, view, canvas, layout.region(piece), HIGHLIGHT);
            }
        }
        // Under the border of the floor, which hides it where they are the
        // same.
        let corners: Vec<Point> = (outline.corners.iter())
            .map(|corner| corner.position)
            .collect();
        let (spacing, radius) = OUTLINE_DOTS;
        painter.extend(egui::Shape::dotted_line(
            &closed_path(view, canvas, &corners),
            FAINT_OUTLINE,
            spacing,
            radius,
        ));
        for contour in contours(&floor) {
            for ends in closed_path(view, canvas, contour).windows(2) {
                painter.line_segment([ends[0], ends[1]], (EDGE_WIDTH, OUTLINE));
                // Rounds the joint of the edges.
                painter.circle_filled(ends[0], EDGE_WIDTH / 2.0, OUTLINE);
            }
        }
        if let Some(start) = layout.start {
            // A square, as the anchor the tiling starts from.
            let marker = egui::Rect::from_center_size(
                view.to_screen(start, canvas),
                egui::Vec2::splat(2.0 * CORNER_RADIUS + 3.0),
            );
            painter.rect_filled(marker, 1.0, HIGHLIGHT);
        }
        // Along the rows, but never upside down.
        let angle = match plan.tiling.angle {
            angle if angle > 90.0 => angle - 180.0,
            angle => angle,
        };
        for cut in &layout.cut {
            for (piece, name) in cut.pieces.iter().zip(piece_names(cut)) {
                name_piece(&painter, view, canvas, layout.region(piece), angle, name);
            }
        }
        if let Some((cut, piece)) = pointed {
            response.on_hover_ui_at_pointer(|ui| {
                let names = piece_names(cut).join(", ");
                ui.label(match cut.pieces.len() {
                    1 => format!("{names}, cut out of its own tile"),
                    _ => format!("Cut out of the same tile: {names}"),
                });
                cut_drawing(ui, plan.tiling.tile, cut, Some(piece), CUT_TOOLTIP_SIZE);
            });
        }
    }

    /// Start showing a plan that cannot be changed: only the view can. Draws
    /// its floor, for the rest to go over.
    fn backdrop(
        &mut self,
        ui: &mut egui::Ui,
        outline: &Outline,
        floor: &[Region],
    ) -> (egui::Response, egui::Painter) {
        let (canvas, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        self.cancel();
        if response.double_clicked() {
            self.zoom_to_fit();
        }
        self.fit_view(outline, canvas);
        self.pan_and_zoom(ui, &response, canvas);

        let painter = ui.painter_at(canvas);
        painter.rect_filled(canvas, 0.0, BACKGROUND);
        grid(&painter, self.view, canvas);
        fill_floor(&painter, self.view, canvas, floor);
        (response, painter)
    }

    /// Show the plinths along the outline of a plan, which cannot be changed.
    ///
    /// `listed`: the index of the bar that is pointed at elsewhere, whose
    /// pieces are highlighted.
    pub fn show_plinths(
        &mut self,
        ui: &mut egui::Ui,
        plan: &FloorPlan,
        plinths: &Plinths,
        listed: Option<usize>,
    ) {
        let outline = &plan.outline;
        let (response, painter) = self.backdrop(ui, outline, &plan.floor());
        let (canvas, view) = (response.rect, self.view);
        let corners: Vec<Point> = (outline.corners.iter())
            .map(|corner| corner.position)
            .collect();
        for ends in closed_path(view, canvas, &corners).windows(2) {
            painter.line_segment([ends[0], ends[1]], (1.0, FAINT_OUTLINE));
        }

        let pieces = || {
            let bars = plinths.bars.iter().enumerate();
            bars.flat_map(|(bar, cut)| (0..cut.pieces.len()).map(move |piece| (bar, piece)))
        };
        let reach = PLINTH_GRAB_DISTANCE / view.scale;
        let pointed = (response.hover_pos())
            .filter(|_| !response.dragged())
            .and_then(|pointer| {
                let pointer = view.to_floor(pointer, canvas);
                pieces()
                    .map(|(bar, piece)| {
                        let distance = plinths.bars[bar].pieces[piece].distance(pointer);
                        (distance, bar, piece)
                    })
                    .filter(|&(distance, ..)| distance < reach)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            })
            .map(|(_, bar, piece)| (bar, piece));
        let highlighted = pointed.map(|(bar, _)| bar).or(listed);
        for (index, bar) in plinths.bars.iter().enumerate() {
            let color = match highlighted == Some(index) {
                true => HIGHLIGHT,
                false => PLINTH,
            };
            for (piece, name) in bar.pieces.iter().zip(plinth_list::piece_names(bar)) {
                let corners = piece.corners().map(|corner| view.to_screen(corner, canvas));
                painter.add(egui::Shape::convex_polygon(
                    corners.to_vec(),
                    color,
                    egui::Stroke::NONE,
                ));
                // Only the cuts are outlined: from far, borders would hide the
                // plinths.
                let [start, end, front_end, front_start] = corners;
                for cut in [[start, front_start], [end, front_end]] {
                    painter.line_segment(cut, (1.0, TILE_BORDER));
                }

                let font = egui::FontId::proportional(LABEL_FONT_SIZE);
                let name = painter.layout_no_wrap(name, font, PIN);
                let size = name.size();
                if label_fits(end - start, size) {
                    let inward = egui::vec2(piece.inward.x as f32, piece.inward.y as f32);
                    let beside = (piece.thickness * view.scale) as f32
                        + LABEL_PADDING
                        + (size.x * inward.x.abs() + size.y * inward.y.abs()) / 2.0;
                    let center = start + (end - start) / 2.0 + inward * beside;
                    painter.galley(center - size / 2.0, name, PIN);
                }
            }
        }
        if let Some((bar, piece)) = pointed {
            let bar = &plinths.bars[bar];
            response.on_hover_ui_at_pointer(|ui| {
                ui.label(plinth_list::title(bar));
                let width = plinth_list::TOOLTIP_WIDTH;
                plinth_list::bar_drawing(ui, &plan.plinths, bar, Some(piece), width);
            });
        }
    }

    /// Fit the view to the outline when asked to, or when the canvas it was
    /// fitted to is resized.
    fn fit_view(&mut self, outline: &Outline, canvas: egui::Rect) {
        if self.fit == Fit::Pending
            || matches!(self.fit, Fit::Fitted(size) if size != canvas.size())
        {
            self.view = View::fit(outline, canvas.size());
            self.fit = Fit::Fitted(canvas.size());
        }
    }

    /// Show the outline and let it be edited.
    ///
    /// `default_inset`: the gap the flooring leaves along the edges that do
    /// not set their own.
    pub fn ui(&mut self, ui: &mut egui::Ui, outline: &mut Outline, default_inset: f64) {
        let (canvas, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let clicked_on = (response.interact_pointer_pos())
            .and_then(|pointer| self.hit(outline, canvas, pointer));
        let modifiers = ui.input(|input| input.modifiers);
        let inserting = modifiers.alt;
        if self.selected_among != outline.corners.len() {
            self.selection.clear();
            self.selected_among = outline.corners.len();
        }
        if response.clicked() && !inserting {
            self.select(outline, clicked_on, modifiers);
        }
        let escaped = ui.input(|input| input.key_pressed(egui::Key::Escape));
        if escaped && self.editor.is_none() {
            self.selection.clear();
        }
        // A double click with a modifier is two corners inserted or two edges
        // selected in a row.
        if response.double_clicked() && !inserting && !modifiers.shift {
            match clicked_on {
                Some(Hit::Edge(index)) => self.edit(outline, Target::Pin(Pin::Length(index))),
                Some(Hit::Angle(index)) => self.edit(outline, Target::Pin(Pin::Angle(index))),
                None => self.zoom_to_fit(),
            }
        }
        if response.secondary_clicked() {
            self.menu = clicked_on;
            self.menu_at = (response.interact_pointer_pos())
                .map(|pointer| self.view.to_floor(pointer, canvas));
            // The menu of an edge is the one of the selection, which an edge
            // out of it replaces.
            if let Some(Hit::Edge(edge)) = clicked_on
                && !self.selection.contains(&edge)
            {
                self.selection = vec![edge];
            }
        }
        if let Some(hit) = self.menu {
            let mut chosen = None;
            response.context_menu(|ui| chosen = menu(ui, outline, hit, &self.selection));
            match chosen {
                Some(Chosen::Edit(target)) => self.edit(outline, target),
                Some(Chosen::AddCorner(edge)) => {
                    if let Some(at) = self.menu_at {
                        outline.insert_corner(edge, on_edge(outline, edge, at));
                        // The corners after the new one changed index.
                        self.editor = None;
                    }
                }
                None => {}
            }
        }
        // Nothing shows as hovered while panning or inserting a corner.
        let hovered = (response.hover_pos())
            .filter(|_| !response.dragged() && !inserting)
            .and_then(|pointer| self.hit(outline, canvas, pointer));
        if let Some(Hit::Edge(index) | Hit::Angle(index)) = hovered
            && let Some(corner) = outline.corners.get(index)
        {
            ui.set_cursor_icon(egui::CursorIcon::PointingHand);
            let status = match hovered {
                Some(Hit::Edge(_)) => {
                    let lock =
                        lock_status(corner.edge.length, outline.edge_length(index), millimeters);
                    let plinth = match corner.edge.has_plinth() {
                        true => "Has a plinth",
                        false => "No plinth",
                    };
                    match corner.edge.inset.map(inset_status) {
                        Some(inset) => format!("{lock}\n{inset}\n{plinth}"),
                        None => format!("{lock}\n{plinth}"),
                    }
                }
                _ => lock_status(corner.angle, outline.corner_angle(index), degrees),
            };
            response.clone().on_hover_text_at_pointer(status);
        }
        // The view is not fitted again while the outline is edited: it would
        // move under the pointer.
        self.fit_view(outline, canvas);
        self.held_corners.clear();
        let insertion_preview = self.insert_corners(ui, &response, outline, canvas);
        // The drag that follows an insertion moves the new corner.
        if self.inserted_corner.is_none() {
            self.drag_edges(ui, &response, outline, canvas);
        }
        // An edge under the pointer takes the drag from the background.
        if self.inserted_corner.is_none() && self.dragged_edge.is_none() {
            self.pan_and_zoom(ui, &response, canvas);
        }
        // The edge dragged shows as the hovered one does.
        let hovered = match &self.dragged_edge {
            Some(drag) => Some(Hit::Edge(drag.edge)),
            None => hovered,
        };
        // With shift, a click selects the run up to the hovered edge.
        let selects_run = modifiers.shift && !modifiers.command && self.dragged_edge.is_none();
        self.previewed = match (hovered, self.selection.last()) {
            (Some(Hit::Edge(edge)), Some(&from)) if selects_run => run(outline, from, edge),
            _ => Vec::new(),
        };
        let view = self.view;

        // The corners are added after the canvas, so they take the pointer
        // over it.
        let active_corner = self
            .edit_corners(ui, outline, view, canvas)
            .or(self.inserted_corner);

        // On a conflict the outline is left as edited, pins not holding.
        if outline.solve(&self.held_corners).is_ok() {
            self.conflict = None;
        } else if (self.conflict.as_ref())
            .is_none_or(|conflict| conflict.pins != Conflict::pins_of(outline))
        {
            self.conflict = Some(Conflict::of(outline));
        }
        let conflict = self.conflict.as_ref();
        let constrained_edges = match conflict {
            Some(_) => Vec::new(),
            None => outline.constrained_edges(),
        };

        let painter = ui.painter_at(canvas);
        painter.rect_filled(canvas, 0.0, BACKGROUND);
        grid(&painter, view, canvas);
        let floor = outline.floor(default_inset);
        fill_floor(&painter, view, canvas, &floor);
        // Dashed, to tell it from the outline where the insets of the edges
        // move it away.
        for contour in contours(&floor) {
            let (dash, gap) = FLOOR_DASHES;
            painter.extend(egui::Shape::dashed_line(
                &closed_path(view, canvas, contour),
                (1.0, FLOOR_BORDER),
                dash,
                gap,
            ));
        }

        let on_screen: Vec<egui::Pos2> = (outline.corners.iter())
            .map(|corner| view.to_screen(corner.position, canvas))
            .collect();
        let edges = || {
            let ends = on_screen.iter().cycle().skip(1);
            on_screen.iter().zip(ends).take(match on_screen.len() {
                0 | 1 => 0,
                // Two corners are joined by a single visible edge.
                2 => 1,
                count => count,
            })
        };
        // Each edge is its own segment: joined as a path, two edges meeting at
        // a sharp angle would get a miter reaching far beyond their corner.
        for (index, (&start, &end)) in edges().enumerate() {
            let is_constrained = constrained_edges.get(index) == Some(&true);
            // The edges about to be selected show as the hovered one does.
            let is_hovered = hovered == Some(Hit::Edge(index)) || self.previewed.contains(&index);
            let width = match is_hovered {
                true => EDGE_WIDTH + HOVERED_EDGE_GROWTH,
                false => EDGE_WIDTH,
            };
            let color = match conflict {
                _ if is_hovered => HIGHLIGHT,
                _ if self.selection.contains(&index) => HIGHLIGHT,
                Some(conflict) if conflict.has_edge(index) => CONFLICT,
                _ if is_constrained => CONSTRAINED,
                _ => OUTLINE,
            };
            painter.line_segment([start, end], (width, color));
        }
        // The color of a pin, which is only drawn when set.
        let pin_color = |pin: Pin| match conflict {
            Some(conflict) if conflict.has(pin) => CONFLICT,
            _ => PIN,
        };
        let mut edge_labels = Vec::new();
        // The label of a hovered edge too short to hold one, drawn last to be
        // over the others.
        let mut aside = None;
        let center = egui::Rect::from_points(&on_screen).center();
        for (index, (&start, &end)) in edges().enumerate() {
            let edge = &outline.corners[index].edge;
            let length = match edge.length {
                Some(pinned) => Text::bold(millimeters(pinned), pin_color(Pin::Length(index))),
                None => Text::plain(millimeters(outline.edge_length(index))),
            };
            let orientation = (edge.orientation)
                .map(|orientation| (orientation.into(), pin_color(Pin::Orientation(index))));
            let lock = (edge.length).map(|_| (Icon::Lock, pin_color(Pin::Length(index))));
            let icons: Vec<_> = orientation.into_iter().chain(lock).collect();
            let middle = start + (end - start) / 2.0;
            let hovered = hovered == Some(Hit::Edge(index));
            let size = label_size(&painter, &icons, &length, hovered);
            if label_fits(end - start, size) {
                edge_labels.push(Some(label(&painter, middle, &icons, length, hovered)));
                continue;
            }
            // Labels of short edges would pile up on each other and on the
            // edges themselves.
            edge_labels.push(None);
            if hovered {
                let along = (end - start).normalized();
                let across = match along.rot90() {
                    across if across.dot(middle - center) < 0.0 => -across,
                    across => across,
                };
                let reach = (size.x * across.x.abs() + size.y * across.y.abs()) / 2.0;
                let beside = middle + across * (reach + LABEL_ASIDE_GAP);
                aside = Some((beside, icons, length));
            }
        }
        if let Some((beside, icons, length)) = aside {
            // Not kept as a label to act on: it would cover the edges around.
            label(&painter, beside, &icons, length, true);
        }
        self.edge_labels = edge_labels;
        self.angle_labels.clear();
        for (index, corner) in outline.corners.iter().enumerate() {
            if let Some(angle) = corner.angle {
                // The scale aside, directions are the same on the floor and on
                // screen.
                let inward = (outline.corner_inward(index)).map_or(egui::Vec2::ZERO, |inward| {
                    egui::vec2(inward.x as f32, inward.y as f32)
                });
                let center = on_screen[index] + inward * ANGLE_LABEL_DISTANCE;
                let color = pin_color(Pin::Angle(index));
                let angle = Text::bold(degrees(angle), color);
                let hovered = hovered == Some(Hit::Angle(index));
                let drawn = label(&painter, center, &[(Icon::Lock, color)], angle, hovered);
                self.angle_labels.push((index, drawn));
            }
        }

        let anchor = outline.anchor();
        for (index, &corner) in on_screen.iter().enumerate() {
            let (radius, color) = if active_corner == Some(index) {
                (CORNER_RADIUS + 2.0, HIGHLIGHT)
            } else if conflict.is_some_and(|conflict| conflict.has(Pin::Angle(index))) {
                (CORNER_RADIUS + 2.0, CONFLICT)
            } else {
                (CORNER_RADIUS, OUTLINE)
            };
            if index == anchor {
                // The anchor is a square, as something that stays put.
                let square =
                    egui::Rect::from_center_size(corner, egui::Vec2::splat(2.0 * radius + 3.0));
                painter.rect_filled(square, 1.0, color);
            } else {
                painter.circle_filled(corner, radius, color);
            }
        }
        if let Some(preview) = insertion_preview {
            painter.circle_filled(preview, CORNER_RADIUS + 2.0, BACKGROUND);
            painter.circle_stroke(preview, CORNER_RADIUS + 2.0, (2.0, HIGHLIGHT));
        }
        self.show_editor(ui, outline, &on_screen);
    }

    /// What is at `pointer`, on screen.
    fn hit(&self, outline: &Outline, canvas: egui::Rect, pointer: egui::Pos2) -> Option<Hit> {
        let on_angle = (self.angle_labels.iter())
            .find(|(_, rect)| rect.contains(pointer))
            .map(|&(corner, _)| Hit::Angle(corner));
        if on_angle.is_some() {
            return on_angle;
        }
        (self.edge_labels.iter())
            .position(|label| label.is_some_and(|label| label.contains(pointer)))
            .or_else(|| closest_edge(outline, self.view, canvas, pointer).map(|(edge, _)| edge))
            .map(Hit::Edge)
    }

    /// Select what was clicked: an edge alone, or with command one more or
    /// one less, or with shift all those from the last one selected. Anything
    /// else clicked without a modifier selects nothing, and nothing changes
    /// with both modifiers.
    fn select(&mut self, outline: &Outline, clicked_on: Option<Hit>, modifiers: egui::Modifiers) {
        let edge = match clicked_on {
            Some(Hit::Edge(edge)) => Some(edge),
            _ => None,
        };
        match (modifiers.command, modifiers.shift, edge) {
            (false, false, Some(edge)) => self.selection = vec![edge],
            (false, false, None) => self.selection.clear(),
            (true, false, Some(edge)) => {
                match self.selection.iter().position(|&selected| selected == edge) {
                    Some(position) => drop(self.selection.remove(position)),
                    None => self.selection.push(edge),
                }
            }
            (false, true, Some(edge)) => {
                let from = self.selection.last().copied().unwrap_or(edge);
                for edge in run(outline, from, edge) {
                    self.selection.retain(|&selected| selected != edge);
                    self.selection.push(edge);
                }
            }
            _ => {}
        }
    }

    /// Open the editor on a value, starting from the one set if any.
    fn edit(&mut self, outline: &mut Outline, target: Target) {
        // The value being typed elsewhere is kept.
        if let Some(editor) = self.editor.take() {
            editor.commit(outline);
        }
        if matches!(target, Target::Pin(Pin::Orientation(_))) {
            return;
        }
        let text = target.start(outline).map(rounded).unwrap_or_default();
        self.editor = Some(Editor {
            target,
            text,
            opening: true,
        });
    }

    /// Show the editor under what it locks: a field for the value, locked with
    /// enter or by clicking away, and a button to unlock it.
    fn show_editor(&mut self, ui: &egui::Ui, outline: &mut Outline, on_screen: &[egui::Pos2]) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let at = |index: usize| on_screen.get(index % on_screen.len().max(1)).copied();
        let middle = |edge: usize| {
            at(edge)
                .zip(at(edge + 1))
                .map(|(start, end)| start + (end - start) / 2.0)
        };
        let anchor = match &editor.target {
            Target::Pin(Pin::Length(index)) => middle(*index),
            Target::Pin(Pin::Angle(index)) => at(*index),
            Target::Pin(Pin::Orientation(_)) => None,
            // Under the edge the menu was opened on, the last one selected.
            Target::Inset { edges, .. } => edges.last().and_then(|&edge| middle(edge)),
        };
        let (title, unit, erase) = editor.target.texts();
        let is_set = editor.target.is_set(outline);
        let Some(anchor) = anchor else {
            self.editor = None;
            return;
        };

        let mut entered = false;
        let mut erased = false;
        let area = egui::Area::new(ui.scope_id().with("pin editor"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(anchor + egui::vec2(0.0, EDITOR_OFFSET))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    // Entering a value is what locks it.
                    ui.weak(title);
                    ui.horizontal(|ui| {
                        let text_color = match editor.value() {
                            Some(_) => None,
                            None => Some(CONFLICT),
                        };
                        let field = egui::TextEdit::singleline(&mut editor.text)
                            .desired_width(EDITOR_WIDTH)
                            .text_color_opt(text_color)
                            .show(ui);
                        if editor.opening {
                            field.response.request_focus();
                            let mut state = field.state;
                            let all = egui::text::CCursorRange::select_all_str(&editor.text);
                            state.cursor.set_char_range(Some(all));
                            state.store(ui.ctx(), field.response.id);
                        }
                        entered = field.response.lost_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter));
                        ui.label(unit);
                        erased = is_set && ui.button(erase).clicked();
                    });
                });
            });

        let escaped = ui.input(|input| input.key_pressed(egui::Key::Escape));
        // The click that opened the editor is elsewhere too.
        let clicked_away = !editor.opening && area.response.clicked_elsewhere();
        editor.opening = false;
        if erased {
            editor.target.set(outline, None);
        } else if entered && editor.value().is_none() {
            // A value that cannot be pinned is left to be fixed.
            return;
        } else if entered || clicked_away {
            editor.commit(outline);
        } else if !escaped {
            return;
        }
        self.editor = None;
        // The pins changed after the outline was solved and drawn. It is solved
        // again at once for the edit to be whole by the end of the frame, a
        // conflict being found on the next one.
        let _ = outline.solve(&[]);
        ui.ctx().request_repaint();
    }

    /// Insert a corner on the edge under the pointer when it is pressed with
    /// alt, then let the new corner follow the pointer until it is released.
    ///
    /// Returns where a press would insert a corner, on screen, if anywhere.
    fn insert_corners(
        &mut self,
        ui: &egui::Ui,
        canvas_response: &egui::Response,
        outline: &mut Outline,
        canvas: egui::Rect,
    ) -> Option<egui::Pos2> {
        let view = self.view;
        let (pointer, alt, pressed, down) = ui.input(|input| {
            (
                input.pointer.latest_pos(),
                input.modifiers.alt,
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
            )
        });

        if let Some(index) = self.inserted_corner {
            match outline.corners.get_mut(index) {
                Some(corner) if down => {
                    if let Some(pointer) = pointer {
                        corner.position = snapped(view, pointer + self.grab_offset, canvas);
                        self.held_corners.push(index);
                    }
                    ui.set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                _ => self.inserted_corner = None,
            }
            return None;
        }

        // The canvas is not hovered when a corner is, which takes the pointer.
        if !alt || !canvas_response.hovered() {
            return None;
        }
        let pointer = pointer?;
        let (edge, on_edge) = closest_edge(outline, view, canvas, pointer)?;
        ui.set_cursor_icon(egui::CursorIcon::Crosshair);
        if pressed {
            let index = outline.insert_corner(edge, snapped(view, on_edge, canvas));
            // The corners after the new one changed index.
            self.editor = None;
            self.inserted_corner = Some(index);
            self.grab_offset = on_edge - pointer;
            return None;
        }
        Some(on_edge)
    }

    /// Move the edge dragged by the pointer across its direction, which
    /// offsets a wall without turning it.
    fn drag_edges(
        &mut self,
        ui: &egui::Ui,
        canvas_response: &egui::Response,
        outline: &mut Outline,
        canvas: egui::Rect,
    ) {
        let view = self.view;
        let count = outline.corners.len();
        if canvas_response.drag_started_by(egui::PointerButton::Primary) {
            // The drag starts some way from where the button was pressed.
            let pressed_at = ui.input(|input| input.pointer.press_origin());
            self.dragged_edge = pressed_at.and_then(|pressed_at| {
                let Hit::Edge(edge) = self.hit(outline, canvas, pressed_at)? else {
                    return None;
                };
                let ends = [edge, (edge + 1) % count].map(|index| outline.corners[index].position);
                // An edge without length has no direction to move across.
                let along = (ends[1] - ends[0]).normalized()?;
                Some(EdgeDrag {
                    edge,
                    grabbed: view.to_floor(pressed_at, canvas),
                    ends,
                    normal: along.perpendicular(),
                })
            });
        }
        if !canvas_response.dragged_by(egui::PointerButton::Primary) {
            self.dragged_edge = None;
        }
        let Some(drag) = &self.dragged_edge else {
            return;
        };
        ui.set_cursor_icon(egui::CursorIcon::Grabbing);
        let Some(pointer) = canvas_response.interact_pointer_pos() else {
            return;
        };
        let pointer = view.to_floor(pointer, canvas);
        // Snapped to the millimeter, as the corners are.
        let offset = drag.normal * (pointer - drag.grabbed).dot(drag.normal).round();
        for (end, start) in [drag.edge, (drag.edge + 1) % count]
            .into_iter()
            .zip(drag.ends)
        {
            if let Some(corner) = outline.corners.get_mut(end) {
                corner.position = start + offset;
                self.held_corners.push(end);
            }
        }
    }

    /// Pan by dragging the background, zoom around the pointer by scrolling or
    /// pinching.
    fn pan_and_zoom(
        &mut self,
        ui: &egui::Ui,
        canvas_response: &egui::Response,
        canvas: egui::Rect,
    ) {
        if canvas_response.dragged() {
            self.view.pan(canvas_response.drag_delta());
            self.fit = Fit::Manual;
            ui.set_cursor_icon(egui::CursorIcon::Grabbing);
        }

        if !canvas_response.contains_pointer() {
            return;
        }
        let (pointer, scroll, pinch) = ui.input(|input| {
            (
                input.pointer.hover_pos(),
                input.smooth_scroll_delta().y,
                input.zoom_delta(),
            )
        });
        let factor = pinch * (scroll * SCROLL_ZOOM_SPEED).exp();
        if let Some(pointer) = pointer
            && factor != 1.0
        {
            self.view.zoom(f64::from(factor), pointer, canvas);
            self.fit = Fit::Manual;
        }
    }

    /// Move the corners dragged by the pointer, and remove the ones deleted from
    /// their context menu.
    ///
    /// Returns the index of the corner hovered or dragged, if any.
    fn edit_corners(
        &mut self,
        ui: &egui::Ui,
        outline: &mut Outline,
        view: View,
        canvas: egui::Rect,
    ) -> Option<usize> {
        let mut active_corner = None;
        let mut removed_corner = None;
        let mut edited_corner = None;
        let mut anchored_corner = None;
        let anchor = outline.anchor();
        let can_remove = outline.can_remove_corner();
        let angles: Vec<f64> = (0..outline.corners.len())
            .map(|index| outline.corner_angle(index))
            .collect();
        for (index, corner) in outline.corners.iter_mut().enumerate() {
            let on_screen = view.to_screen(corner.position, canvas);
            let grab_area =
                egui::Rect::from_center_size(on_screen, egui::Vec2::splat(CORNER_GRAB_SIZE));
            let id = ui.scope_id().with(("corner", index));
            let response = ui
                .interact(grab_area, id, egui::Sense::click_and_drag())
                .on_hover_text(lock_status(corner.angle, angles[index], degrees));
            let response = match index == anchor {
                true => response.on_hover_text("Anchor: the rest of the room moves around it"),
                false => response,
            };
            let mut unlocked = false;
            response.context_menu(|ui| {
                if edit_button(ui, "Lock angle…") {
                    edited_corner = Some(index);
                }
                if corner.angle.is_some() && ui.button("Unlock angle").clicked() {
                    unlocked = true;
                }
                ui.separator();
                // The anchor is moved to another corner, never taken away.
                let anchor_here = egui::Button::new("Anchor here");
                if ui.add_enabled(index != anchor, anchor_here).clicked() {
                    anchored_corner = Some(index);
                }
                let delete = ui.add_enabled(can_remove, egui::Button::new("Delete corner"));
                if delete.clicked() {
                    removed_corner = Some(index);
                }
            });
            if unlocked {
                corner.angle = None;
            }

            if response.double_clicked() {
                edited_corner = Some(index);
            }
            if response.drag_started()
                && let Some(pointer) = response.interact_pointer_pos()
            {
                self.grab_offset = on_screen - pointer;
            }
            if response.dragged_by(egui::PointerButton::Primary)
                && let Some(pointer) = response.interact_pointer_pos()
            {
                corner.position = snapped(view, pointer + self.grab_offset, canvas);
                self.held_corners.push(index);
                ui.set_cursor_icon(egui::CursorIcon::Grabbing);
                active_corner = Some(index);
            } else if response.hovered() {
                ui.set_cursor_icon(egui::CursorIcon::Grab);
                active_corner = Some(index);
            }
        }
        if let Some(index) = removed_corner {
            outline.remove_corner(index);
            self.editor = None;
            return None;
        }
        if let Some(index) = edited_corner {
            self.edit(outline, Target::Pin(Pin::Angle(index)));
        }
        if let Some(index) = anchored_corner {
            outline.set_anchor(index);
        }
        active_corner
    }
}

/// The point of the floor under `pos`, snapped to the millimeter.
fn snapped(view: View, pos: egui::Pos2, canvas: egui::Rect) -> Point {
    let point = view.to_floor(pos, canvas);
    Point::new(point.x.round(), point.y.round())
}

/// The edge passing the closest to `pointer` within [`EDGE_GRAB_DISTANCE`], as
/// the index of the corner it leaves and the point of it the closest to the
/// pointer, on screen.
fn closest_edge(
    outline: &Outline,
    view: View,
    canvas: egui::Rect,
    pointer: egui::Pos2,
) -> Option<(usize, egui::Pos2)> {
    let on_screen = |index: usize| {
        let corner = &outline.corners[index % outline.corners.len()];
        view.to_screen(corner.position, canvas)
    };
    (0..outline.corners.len())
        .map(|index| {
            let (start, end) = (on_screen(index), on_screen(index + 1));
            let along = end - start;
            let ratio = (pointer - start).dot(along) / along.length_sq();
            // A zero-length edge has no direction to project on.
            let ratio = if ratio.is_finite() {
                ratio.clamp(0.0, 1.0)
            } else {
                0.0
            };
            (index, start + along * ratio)
        })
        .map(|(index, on_edge)| (index, on_edge, on_edge.distance(pointer)))
        .filter(|&(_, _, distance)| distance <= EDGE_GRAB_DISTANCE)
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(index, on_edge, _)| (index, on_edge))
}

/// Draw a grid aligned on the floor, whose step is the smallest power of ten
/// millimeters that keeps the lines apart on screen.
fn grid(painter: &egui::Painter, view: View, canvas: egui::Rect) {
    let step = 10f64.powf((GRID_MIN_SPACING / view.scale).log10().ceil());
    let (min, max) = (
        view.to_floor(canvas.min, canvas),
        view.to_floor(canvas.max, canvas),
    );
    let lines = |from: f64, to: f64| (from / step).ceil() as i64..=(to / step).floor() as i64;
    let color = |index: i64| match index % GRID_MAJOR_EVERY {
        0 => GRID_MAJOR,
        _ => GRID_MINOR,
    };

    for index in lines(min.x, max.x) {
        let x = view
            .to_screen(Point::new(index as f64 * step, 0.0), canvas)
            .x;
        painter.vline(x, canvas.y_range(), (1.0, color(index)));
    }
    for index in lines(min.y, max.y) {
        let y = view
            .to_screen(Point::new(0.0, index as f64 * step), canvas)
            .y;
        painter.hline(canvas.x_range(), y, (1.0, color(index)));
    }
}

/// A value with at most one decimal, shown only when it is not zero.
fn rounded(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    match rounded.fract() == 0.0 {
        true => format!("{rounded:.0}"),
        false => format!("{rounded:.1}"),
    }
}

pub fn millimeters(length: f64) -> String {
    format!("{} mm", rounded(length))
}

pub fn degrees(angle: f64) -> String {
    format!("{}°", rounded(angle))
}

/// Fill a region of the floor with a color.
fn fill(
    mesh: &mut egui::Mesh,
    view: View,
    canvas: egui::Rect,
    region: &Region,
    color: egui::Color32,
) {
    for triangle in region.triangles() {
        let first = mesh.vertices.len() as u32;
        for corner in triangle {
            mesh.colored_vertex(view.to_screen(corner, canvas), color);
        }
        mesh.add_triangle(first, first + 1, first + 2);
    }
}

/// Draw the tiles, those that are cut in another shade.
fn tiles(painter: &egui::Painter, view: View, canvas: egui::Rect, layout: &Layout) {
    let mut mesh = egui::Mesh::default();
    let mut borders = Vec::new();
    for tile in &layout.tiles {
        let color = match tile.is_cut {
            true => CUT_TILE,
            false => WHOLE_TILE,
        };
        for piece in &tile.pieces {
            fill(&mut mesh, view, canvas, piece, color);
            for contour in std::iter::once(&piece.boundary).chain(&piece.holes) {
                let ends = contour.iter().cycle().skip(1);
                borders.extend(contour.iter().zip(ends).map(|(&start, &end)| {
                    let ends = [start, end].map(|point| view.to_screen(point, canvas));
                    egui::Shape::line_segment(ends, (1.0, TILE_BORDER))
                }));
            }
        }
    }
    painter.add(mesh);
    painter.extend(borders);
}

/// Tint a piece of a tile, with a border.
fn highlight(
    painter: &egui::Painter,
    view: View,
    canvas: egui::Rect,
    region: &Region,
    border: egui::Color32,
) {
    let mut mesh = egui::Mesh::default();
    fill(&mut mesh, view, canvas, region, SAME_TILE);
    painter.add(mesh);
    for contour in std::iter::once(&region.boundary).chain(&region.holes) {
        let ends = contour.iter().cycle().skip(1);
        for (&start, &end) in contour.iter().zip(ends) {
            let ends = [start, end].map(|point| view.to_screen(point, canvas));
            painter.line_segment(ends, (2.0, border));
        }
    }
}

/// The names of the pieces cut out of a tile.
pub fn piece_names(cut: &CutTile) -> Vec<String> {
    numbered_names(cut.number, cut.pieces.len())
}

/// The names of some pieces cut out of the same thing: its number, then a
/// letter for each piece when there are several.
pub fn numbered_names(number: usize, count: usize) -> Vec<String> {
    match count {
        1 => vec![number.to_string()],
        count => (0..count)
            .map(|piece| format!("{number}{}", letters(piece)))
            .collect(),
    }
}

fn letters(piece: usize) -> String {
    // After z comes aa, as for the columns of a spreadsheet.
    let mut letters = Vec::new();
    let mut left = piece + 1;
    while left > 0 {
        left -= 1;
        letters.push(char::from(b'a' + (left % 26) as u8));
        left /= 26;
    }
    letters.iter().rev().collect()
}

/// Write the name of a piece in it, turned by an angle in degrees, if it has
/// room for it. Returns where, for a name that is not turned.
fn name_piece(
    painter: &egui::Painter,
    view: View,
    canvas: egui::Rect,
    region: &Region,
    angle: f64,
    name: String,
) -> Option<egui::Rect> {
    let font = egui::FontId::proportional(LABEL_FONT_SIZE);
    let galley = painter.layout_no_wrap(name, font, PIN);
    let size = galley.size() + egui::Vec2::splat(2.0);
    let on_floor = |length: f32| f64::from(length) / view.scale;
    let center = region.place_for(on_floor(size.x), on_floor(size.y), angle)?;
    let center = view.to_screen(center, canvas);
    let angle = angle.to_radians() as f32;
    // A text turns around its corner.
    let to_corner = egui::emath::Rot2::from_angle(angle) * (galley.size() / 2.0);
    let text = egui::epaint::TextShape::new(center - to_corner, galley, PIN);
    painter.add(text.with_angle(angle));
    Some(egui::Rect::from_center_size(center, size))
}

/// Where to write a text of a given size beside a segment on screen, inside
/// `bounds`, away from what is `taken` and not over any of `lines`: the center of
/// the text, and the point of the segment it is beside.
///
/// `sides`: the directions to put it in from the segment, the best one first,
/// with how many lines of text away it may go.
fn place_beside(
    ends: [egui::Pos2; 2],
    sides: &[(egui::Vec2, usize)],
    size: egui::Vec2,
    bounds: egui::Rect,
    taken: &[egui::Rect],
    lines: &[[egui::Pos2; 2]],
) -> Option<(egui::Pos2, egui::Pos2)> {
    let coordinates = |pos: egui::Pos2| [f64::from(pos.x), f64::from(pos.y)];
    const ALONG: [f32; 5] = [0.5, 0.3, 0.7, 0.15, 0.85];
    let candidates = sides.iter().flat_map(|&(side, lines)| {
        let reach = (size.x * side.x.abs() + size.y * side.y.abs()) / 2.0 + LABEL_PADDING;
        (0..lines).flat_map(move |line| {
            ALONG.map(|ratio| {
                let beside = ends[0] + (ends[1] - ends[0]) * ratio;
                (beside + side * (reach + line as f32 * size.y), beside)
            })
        })
    });
    candidates.into_iter().find(|&(center, _)| {
        let rect = egui::Rect::from_center_size(center, size);
        let (min, max) = (coordinates(rect.min), coordinates(rect.max));
        bounds.contains_rect(rect)
            && !taken.iter().any(|other| other.intersects(rect))
            && !(lines.iter())
                .any(|&[start, end]| crosses_box(coordinates(start), coordinates(end), min, max))
    })
}

/// Show where to cut the pieces of a tile, with the lengths to measure, in a
/// drawing of `max_size` at most.
///
/// `pointed`: the piece under the pointer, if any.
pub fn cut_drawing(
    ui: &mut egui::Ui,
    tile: Tile,
    cut: &CutTile,
    pointed: Option<usize>,
    max_size: egui::Vec2,
) {
    let names = piece_names(cut);
    let available = (max_size - 2.0 * CUT_DRAWING_MARGIN).max(egui::Vec2::splat(1.0));
    let scale = (f64::from(available.x) / tile.length).min(f64::from(available.y) / tile.width);
    let size = egui::vec2((tile.length * scale) as f32, (tile.width * scale) as f32);
    let (rect, _) = ui.allocate_exact_size(size + 2.0 * CUT_DRAWING_MARGIN, egui::Sense::hover());
    let view = View {
        center: Point::new(tile.length / 2.0, tile.width / 2.0),
        scale,
    };
    let painter = ui.painter_at(rect);
    let whole = egui::Rect::from_center_size(rect.center(), size);
    // Up to the lengths around the tile, which are in the colors of the canvas.
    painter.rect_filled(rect, 2.0, BACKGROUND);
    let around = [
        whole.left_top(),
        whole.right_top(),
        whole.right_bottom(),
        whole.left_bottom(),
        whole.left_top(),
    ];
    let (dash, gap) = FLOOR_DASHES;
    painter.extend(egui::Shape::dashed_line(
        &around,
        (1.0, FLOOR_BORDER),
        dash,
        gap,
    ));
    for (position, piece) in cut.pieces.iter().enumerate() {
        let mut mesh = egui::Mesh::default();
        fill(&mut mesh, view, rect, &piece.in_tile, CUT_TILE);
        painter.add(mesh);
        if Some(position) != pointed {
            highlight(&painter, view, rect, &piece.in_tile, OUTLINE);
        }
    }
    // Last, for its border to be over the others.
    if let Some(pointed) = pointed {
        let region = &cut.pieces[pointed].in_tile;
        highlight(&painter, view, rect, region, HIGHLIGHT);
    }

    let mut taken: Vec<egui::Rect> = (cut.pieces.iter().zip(&names))
        .filter_map(|(piece, name)| {
            name_piece(&painter, view, rect, &piece.in_tile, 0.0, name.clone())
        })
        .collect();
    let lines: Vec<[egui::Pos2; 2]> = (cut.pieces.iter())
        .flat_map(|piece| contours(std::slice::from_ref(&piece.in_tile)))
        .map(|contour| closed_path(view, rect, contour))
        .chain(std::iter::once(around.to_vec()))
        .flat_map(|path| {
            path.windows(2)
                .map(|ends| [ends[0], ends[1]])
                .collect::<Vec<_>>()
        })
        .collect();
    // Those along the sides of the tile are first to get the room around it,
    // being what is marked on it.
    let mut measures: Vec<_> = (cut.pieces.iter().enumerate())
        .flat_map(|(position, piece)| {
            let measures = piece.measures(tile).into_iter();
            measures.map(move |measure| (position, measure))
        })
        .collect();
    measures.sort_by_key(|(_, measure)| !measure.on_tile_side);
    // The lengths without room in the drawing are told under it.
    let mut left_out = Vec::new();
    for (position, measure) in measures {
        let length = millimeters(measure.length());
        let font = egui::FontId::proportional(LABEL_FONT_SIZE);
        let galley = painter.layout_no_wrap(length.clone(), font, PIN);
        let ends = [measure.start, measure.end].map(|point| view.to_screen(point, rect));
        let outward = egui::vec2(measure.outward.x as f32, measure.outward.y as f32);
        // Around the tile, or for a cut inside of it, in the piece.
        let sides: &[_] = match measure.on_tile_side {
            true => &[(outward, 2)],
            false => &[(-outward, 2), (outward, 2)],
        };
        let place = |lines| place_beside(ends, sides, galley.size(), rect, &taken, lines);
        let clear = place(&lines);
        // Over a line rather than not at all.
        let Some((center, beside)) = clear.or_else(|| place(&[])) else {
            left_out.push(format!("{}: {length}", names[position]));
            continue;
        };
        let at = egui::Rect::from_center_size(center, galley.size());
        // A text further away is tied to its side.
        let edge = at.clamp(beside);
        if edge.distance(beside) > galley.size().y / 2.0 {
            painter.line_segment([beside, edge], (1.0, FLOOR_BORDER));
        }
        taken.push(at);
        if clear.is_none() {
            painter.rect_filled(at, 2.0, BACKGROUND);
        }
        painter.galley(at.min, galley, PIN);
    }
    if !left_out.is_empty() {
        ui.label(format!("Also: {}", left_out.join(", ")));
    }
}

/// Slightly tint the surface the flooring covers.
fn fill_floor(painter: &egui::Painter, view: View, canvas: egui::Rect, floor: &[Region]) {
    let mut mesh = egui::Mesh::default();
    for region in floor {
        fill(&mut mesh, view, canvas, region, FLOOR);
    }
    painter.add(mesh);
}

fn contours(regions: &[Region]) -> impl Iterator<Item = &Vec<Point>> {
    (regions.iter()).flat_map(|region| std::iter::once(&region.boundary).chain(&region.holes))
}

/// A loop of points on screen, closed by coming back to its first point.
fn closed_path(view: View, canvas: egui::Rect, contour: &[Point]) -> Vec<egui::Pos2> {
    (contour.iter().chain(contour.first()))
        .map(|&point| view.to_screen(point, canvas))
        .collect()
}

/// A text of a label.
struct Text {
    text: String,
    color: egui::Color32,
    bold: bool,
}

impl Text {
    fn plain(text: String) -> Self {
        Self {
            text,
            color: LABEL,
            bold: false,
        }
    }

    fn bold(text: String, color: egui::Color32) -> Self {
        Self {
            text,
            color,
            bold: true,
        }
    }
}

/// The icon of a pin, shown before the value it applies to.
#[derive(Clone, Copy)]
enum Icon {
    Horizontal,
    Vertical,
    /// A locked length or angle.
    Lock,
}

impl From<Orientation> for Icon {
    fn from(orientation: Orientation) -> Self {
        match orientation {
            Orientation::Horizontal => Self::Horizontal,
            Orientation::Vertical => Self::Vertical,
        }
    }
}

impl Icon {
    /// Draw the icon in a square.
    fn paint(self, painter: &egui::Painter, square: egui::Rect, color: egui::Color32) {
        painter.rect_filled(square, 3.0, ICON_BACKGROUND);
        let center = square.center();
        // The icons are designed for a square of `ICON_SIZE`.
        let unit = square.width() / ICON_SIZE;
        let at = |x: f32, y: f32| center + egui::vec2(x, y) * unit;
        match self {
            Self::Horizontal => {
                painter.line_segment([at(-4.0, 0.0), at(4.0, 0.0)], (2.0, color));
            }
            Self::Vertical => {
                painter.line_segment([at(0.0, -4.0), at(0.0, 4.0)], (2.0, color));
            }
            Self::Lock => {
                let body = egui::Rect::from_min_max(at(-3.5, -0.5), at(3.5, 4.5));
                painter.rect_filled(body, 1.0, color);
                // The shackle: half a circle over the body, on two legs.
                let (radius, top) = (2.2, -2.2);
                let arc = (0..=8).map(|step| {
                    let angle = std::f32::consts::PI * (1.0 + step as f32 / 8.0);
                    at(radius * angle.cos(), top + radius * angle.sin())
                });
                let shackle: Vec<egui::Pos2> = std::iter::once(at(-radius, -0.5))
                    .chain(arc)
                    .chain(std::iter::once(at(radius, -0.5)))
                    .collect();
                painter.add(egui::Shape::line(shackle, (1.5, color)));
            }
        }
    }
}

/// The size a [`label`] takes, background included.
fn label_size(
    painter: &egui::Painter,
    icons: &[(Icon, egui::Color32)],
    text: &Text,
    hovered: bool,
) -> egui::Vec2 {
    let grown = |size: f32| match hovered {
        true => size + HOVERED_LABEL_GROWTH,
        false => size,
    };
    let font = egui::FontId::proportional(grown(LABEL_FONT_SIZE));
    let galley = painter.layout_no_wrap(text.text.clone(), font, text.color);
    let icon_size = grown(ICON_SIZE);
    let icons_width = icons.len() as f32 * (icon_size + ICON_GAP);
    let icons_height = match icons.is_empty() {
        true => 0.0,
        false => icon_size,
    };
    egui::vec2(
        icons_width + galley.size().x,
        galley.size().y.max(icons_height),
    ) + egui::Vec2::splat(2.0 * LABEL_PADDING)
}

/// Whether a label of `size` centered on an edge leaves enough of it visible
/// on both sides, `edge` going from one end to the other on screen.
fn label_fits(edge: egui::Vec2, size: egui::Vec2) -> bool {
    let length = edge.length();
    if length <= 0.0 {
        return false;
    }
    // The part of the edge under the label: across its width for an edge
    // rather horizontal, across its height for one rather vertical.
    let covered = (size.x * length / edge.x.abs()).min(size.y * length / edge.y.abs());
    length >= covered + 2.0 * LABEL_END_GAP
}

/// Draw a label centered on `center`, on an opaque background to stay readable
/// over the outline: the icons of the pins, if any, then a text.
///
/// Returns where it was drawn.
fn label(
    painter: &egui::Painter,
    center: egui::Pos2,
    icons: &[(Icon, egui::Color32)],
    text: Text,
    hovered: bool,
) -> egui::Rect {
    // A label grows under the pointer, to show that it can be acted on.
    let grown = |size: f32| match hovered {
        true => size + HOVERED_LABEL_GROWTH,
        false => size,
    };
    let font = egui::FontId::proportional(grown(LABEL_FONT_SIZE));
    let galley = painter.layout_no_wrap(text.text, font, text.color);
    let icon_size = grown(ICON_SIZE);
    let icons_width = icons.len() as f32 * (icon_size + ICON_GAP);
    let icons_height = match icons.is_empty() {
        true => 0.0,
        false => icon_size,
    };
    let size = egui::vec2(
        icons_width + galley.size().x,
        galley.size().y.max(icons_height),
    );
    let rect = egui::Rect::from_center_size(center, size);
    let background = rect.expand(LABEL_PADDING);
    painter.rect_filled(background, 3.0, BACKGROUND);
    if hovered {
        painter.rect_stroke(background, 3.0, (1.0, HIGHLIGHT), egui::StrokeKind::Outside);
    }

    for (position, &(icon, color)) in icons.iter().enumerate() {
        let left = rect.left() + position as f32 * (icon_size + ICON_GAP);
        let square = egui::Rect::from_center_size(
            egui::pos2(left + icon_size / 2.0, center.y),
            egui::Vec2::splat(icon_size),
        );
        icon.paint(painter, square, color);
    }

    let text_pos = egui::pos2(rect.left() + icons_width, center.y - galley.size().y / 2.0);
    if text.bold {
        let offset = egui::vec2(BOLD_OFFSET, 0.0);
        painter.galley(text_pos + offset, galley.clone(), text.color);
    }
    painter.galley(text_pos, galley, text.color);
    background
}

/// What the tooltip of a length or an angle tells: whether it is locked, and
/// what a double click does about it.
fn lock_status(locked: Option<f64>, current: f64, format: fn(f64) -> String) -> String {
    match locked {
        Some(locked) => format!("Locked at {} · double-click to change", format(locked)),
        None => format!("{}, not locked · double-click to lock", format(current)),
    }
}

/// A button of a context menu opening a pin editor, which tells that a double
/// click does the same.
fn edit_button(ui: &mut egui::Ui, name: &str) -> bool {
    ui.add(egui::Button::new(name).shortcut_text("Double-click"))
        .clicked()
}

/// What the tooltip of an edge tells of its inset.
fn inset_status(inset: f64) -> String {
    match inset < 0.0 {
        true => format!("Flooring goes under by {}", millimeters(-inset)),
        false => format!("Flooring stops {} away", millimeters(inset)),
    }
}

/// The edges from `from` to `to` around the outline, the shorter way on the
/// floor, ending by `to`.
fn run(outline: &Outline, from: usize, to: usize) -> Vec<usize> {
    let count = outline.corners.len();
    if from >= count || to >= count {
        return Vec::new();
    }
    let forward: Vec<usize> = (0..count)
        .map(|step| (from + step) % count)
        .take((to + count - from) % count + 1)
        .collect();
    let backward: Vec<usize> = (0..count)
        .map(|step| (from + count - step) % count)
        .take((from + count - to) % count + 1)
        .collect();
    let length =
        |edges: &[usize]| -> f64 { edges.iter().map(|&edge| outline.edge_length(edge)).sum() };
    match length(&forward) <= length(&backward) {
        true => forward,
        false => backward,
    }
}

/// What was chosen in a context menu that it does not do itself.
enum Chosen {
    /// Open the editor.
    Edit(Target),
    /// Add a corner on an edge, where the menu was opened.
    AddCorner(usize),
}

/// The point of the edge leaving the corner at `edge` the closest to `point`,
/// snapped to the millimeter.
fn on_edge(outline: &Outline, edge: usize, point: Point) -> Point {
    let start = outline.corners[edge].position;
    let along = outline.corners[(edge + 1) % outline.corners.len()].position - start;
    let ratio = match along.dot(along) {
        length if length > 0.0 => ((point - start).dot(along) / length).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let on_edge = start + along * ratio;
    Point::new(on_edge.x.round(), on_edge.y.round())
}

/// The context menu of what was hit, the one of an edge acting on all the
/// `selection`, which it is part of.
fn menu(ui: &mut egui::Ui, outline: &mut Outline, hit: Hit, selection: &[usize]) -> Option<Chosen> {
    match hit {
        Hit::Edge(edge) => {
            // The edge hit last, for the editor to open under it.
            let edges: Vec<usize> = (selection.iter().copied())
                .filter(|&selected| selected != edge && selected < outline.corners.len())
                .chain((edge < outline.corners.len()).then_some(edge))
                .collect();
            edges_menu(ui, outline, &edges)
        }
        Hit::Angle(index) => {
            let corner = outline.corners.get_mut(index)?;
            if edit_button(ui, "Lock angle…") {
                return Some(Chosen::Edit(Target::Pin(Pin::Angle(index))));
            }
            if ui.button("Unlock angle").clicked() {
                corner.angle = None;
            }
            None
        }
    }
}

/// The context menu of some edges, the last one being the one it was opened
/// on.
fn edges_menu(ui: &mut egui::Ui, outline: &mut Outline, edges: &[usize]) -> Option<Chosen> {
    let &[.., last] = edges else {
        return None;
    };
    let several = edges.len() > 1;
    let all = |outline: &Outline, holds: &dyn Fn(&Edge) -> bool| {
        edges.iter().all(|&edge| holds(&outline.corners[edge].edge))
    };
    if several {
        ui.weak(format!("{} edges", edges.len()));
    } else if edit_button(ui, "Lock length…") {
        return Some(Chosen::Edit(Target::Pin(Pin::Length(last))));
    }
    let unlock = match several {
        true => "Unlock lengths",
        false => "Unlock length",
    };
    if !all(outline, &|edge| edge.length.is_none()) && ui.button(unlock).clicked() {
        for &edge in edges {
            outline.corners[edge].edge.length = None;
        }
    }
    ui.separator();
    for (orientation, name) in [
        (None, "Free"),
        (Some(Orientation::Horizontal), "Horizontal"),
        (Some(Orientation::Vertical), "Vertical"),
    ] {
        let is_set = all(outline, &|edge| edge.orientation == orientation);
        if ui.radio(is_set, name).clicked() {
            for &edge in edges {
                outline.corners[edge].edge.orientation = orientation;
            }
        }
    }
    ui.separator();
    ui.weak("Flooring");
    if (ui.radio(all(outline, &|edge| edge.inset.is_none()), "Default gap")).clicked() {
        for &edge in edges {
            outline.corners[edge].edge.inset = None;
        }
    }
    let insets = |under: bool| Target::Inset {
        edges: edges.to_vec(),
        under,
    };
    let is_gap = all(outline, &|edge| {
        edge.inset.is_some_and(|inset| inset >= 0.0)
    });
    if ui.radio(is_gap, "Gap…").clicked() {
        return Some(Chosen::Edit(insets(false)));
    }
    let is_under = all(outline, &|edge| edge.inset.is_some_and(|inset| inset < 0.0));
    if ui.radio(is_under, "Goes under…").clicked() {
        return Some(Chosen::Edit(insets(true)));
    }
    ui.separator();
    let mut has_plinth = all(outline, &Edge::has_plinth);
    if ui.checkbox(&mut has_plinth, "Plinth").clicked() {
        for &edge in edges {
            outline.corners[edge].edge.set_plinth(has_plinth);
        }
    }
    if !several {
        ui.separator();
        let shortcut = format!("{}+Click", ui.ctx().format_modifiers(egui::Modifiers::ALT));
        if (ui.add(egui::Button::new("Add corner").shortcut_text(shortcut))).clicked() {
            return Some(Chosen::AddCorner(last));
        }
    }
    None
}

/// Where to find things on screen, for the tests driving the canvas.
#[cfg(test)]
impl Canvas {
    /// `rect`: where the canvas is on screen.
    pub fn corner_on_screen(
        &self,
        outline: &Outline,
        rect: egui::Rect,
        index: usize,
    ) -> egui::Pos2 {
        self.view.to_screen(outline.corners[index].position, rect)
    }

    /// A point of an edge away from its label.
    pub fn point_on_edge(&self, outline: &Outline, rect: egui::Rect, index: usize) -> egui::Pos2 {
        let start = self.corner_on_screen(outline, rect, index);
        let end = self.corner_on_screen(outline, rect, (index + 1) % outline.corners.len());
        start + (end - start) * 0.2
    }

    pub fn point_on_screen(&self, point: Point, rect: egui::Rect) -> egui::Pos2 {
        self.view.to_screen(point, rect)
    }

    /// The center of the label of an edge, as of the last frame.
    pub fn edge_label_on_screen(&self, index: usize) -> egui::Pos2 {
        (self.edge_labels[index].expect("the edge is long enough for a label")).center()
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use tile_it::FloorPlan;

    use super::*;
    use crate::testing::*;

    /// A canvas on the dummy floor plan, and where it is on screen.
    struct State {
        canvas: Canvas,
        outline: Outline,
        rect: egui::Rect,
    }

    type Tested = Harness<'static, State>;

    fn canvas() -> Tested {
        let state = State {
            canvas: Canvas::default(),
            outline: FloorPlan::dummy().outline,
            rect: egui::Rect::NOTHING,
        };
        harness(state, |ui, state| {
            state.rect = ui.available_rect_before_wrap();
            state.canvas.ui(ui, &mut state.outline, 0.0);
        })
    }

    fn corner(tested: &Tested, index: usize) -> egui::Pos2 {
        let state = tested.state();
        (state.canvas).corner_on_screen(&state.outline, state.rect, index)
    }

    fn on_edge(tested: &Tested, index: usize) -> egui::Pos2 {
        let state = tested.state();
        (state.canvas).point_on_edge(&state.outline, state.rect, index)
    }

    fn edge_label(tested: &Tested, index: usize) -> egui::Pos2 {
        tested.state().canvas.edge_label_on_screen(index)
    }

    fn angle_label(tested: &Tested, corner: usize) -> egui::Pos2 {
        let labels = &tested.state().canvas.angle_labels;
        let (_, rect) = (labels.iter().find(|(index, _)| *index == corner))
            .expect("the corner has a pinned angle");
        rect.center()
    }

    fn empty_space(tested: &Tested) -> egui::Pos2 {
        tested.state().rect.center()
    }

    /// The pin being edited and the text of its field.
    fn editor(tested: &Tested) -> Option<(Pin, &str)> {
        let editor = tested.state().canvas.editor.as_ref()?;
        match editor.target {
            Target::Pin(pin) => Some((pin, editor.text.as_str())),
            Target::Inset { .. } => None,
        }
    }

    fn outline(tested: &Tested) -> &Outline {
        &tested.state().outline
    }

    #[test]
    fn letters_go_on_after_z() {
        assert_eq!([0, 1, 25, 26, 27].map(letters), ["a", "b", "z", "aa", "ab"]);
    }

    #[test]
    fn double_clicking_an_edge_edits_its_length() {
        let mut tested = canvas();
        let at = on_edge(&tested, 4);
        double_click(&mut tested, at);
        assert_eq!(editor(&tested), Some((Pin::Length(4), "2500")));
    }

    #[test]
    fn a_typed_length_is_pinned_with_enter() {
        let mut tested = canvas();
        let at = edge_label(&tested, 2);
        double_click(&mut tested, at);
        assert_eq!(editor(&tested), Some((Pin::Length(2), "1500")));

        // The value shown is selected, so typing replaces it.
        type_text(&mut tested, "1800");
        press_key(&mut tested, egui::Key::Enter);
        assert_eq!(editor(&tested), None);
        assert_eq!(outline(&tested).corners[2].edge.length, Some(1800.0));
        assert!((outline(&tested).edge_length(2) - 1800.0).abs() < 1e-3);
    }

    #[test]
    fn a_typed_length_is_pinned_by_clicking_away() {
        let mut tested = canvas();
        let at = edge_label(&tested, 2);
        double_click(&mut tested, at);
        type_text(&mut tested, "1700");
        let away = empty_space(&tested);
        click(&mut tested, away, egui::PointerButton::Primary);
        tested.run();
        assert_eq!(editor(&tested), None);
        assert_eq!(outline(&tested).corners[2].edge.length, Some(1700.0));
    }

    #[test]
    fn escape_leaves_the_pin_as_it_was() {
        let mut tested = canvas();
        let at = edge_label(&tested, 2);
        double_click(&mut tested, at);
        type_text(&mut tested, "1800");
        press_key(&mut tested, egui::Key::Escape);
        assert_eq!(editor(&tested), None);
        assert_eq!(outline(&tested).corners[2].edge.length, None);
    }

    #[test]
    fn a_value_that_cannot_be_pinned_keeps_the_editor_open() {
        let mut tested = canvas();
        let at = edge_label(&tested, 2);
        double_click(&mut tested, at);
        type_text(&mut tested, "abc");
        press_key(&mut tested, egui::Key::Enter);
        assert_eq!(editor(&tested), Some((Pin::Length(2), "abc")));
        assert_eq!(outline(&tested).corners[2].edge.length, None);
    }

    #[test]
    fn the_erase_button_removes_a_pinned_length() {
        let mut tested = canvas();
        let at = edge_label(&tested, 0);
        double_click(&mut tested, at);
        assert_eq!(editor(&tested), Some((Pin::Length(0), "4000")));
        choose(&mut tested, "Unlock");
        assert_eq!(editor(&tested), None);
        assert_eq!(outline(&tested).corners[0].edge.length, None);
    }

    #[test]
    fn double_clicking_a_corner_edits_its_angle() {
        let mut tested = canvas();
        let at = corner(&tested, 4);
        double_click(&mut tested, at);
        assert_eq!(editor(&tested), Some((Pin::Angle(4), "90")));
        type_text(&mut tested, "80");
        press_key(&mut tested, egui::Key::Enter);
        assert_eq!(outline(&tested).corners[4].angle, Some(80.0));
        assert!((outline(&tested).corner_angle(4) - 80.0).abs() < 1e-3);
    }

    #[test]
    fn double_clicking_a_pinned_angle_edits_it() {
        let mut tested = canvas();
        let at = angle_label(&tested, 3);
        double_click(&mut tested, at);
        assert_eq!(editor(&tested), Some((Pin::Angle(3), "270")));
    }

    #[test]
    fn double_clicking_empty_space_edits_nothing() {
        let mut tested = canvas();
        let at = empty_space(&tested);
        double_click(&mut tested, at);
        assert_eq!(editor(&tested), None);
    }

    #[test]
    fn the_menu_of_an_edge_pins_its_orientation() {
        let mut tested = canvas();
        let at = on_edge(&tested, 3);
        right_click(&mut tested, at);
        choose(&mut tested, "Vertical");
        let pinned = outline(&tested).corners[3].edge.orientation;
        assert_eq!(pinned, Some(Orientation::Vertical));
        assert!(
            tested.query_by_label("Vertical").is_none(),
            "the menu closed"
        );
    }

    #[test]
    fn the_menu_of_an_edge_edits_its_length() {
        let mut tested = canvas();
        let at = on_edge(&tested, 4);
        right_click(&mut tested, at);
        choose(&mut tested, "Lock length");
        assert_eq!(editor(&tested), Some((Pin::Length(4), "2500")));
    }

    #[test]
    fn the_menu_of_an_edge_removes_its_orientation() {
        let mut tested = canvas();
        let at = edge_label(&tested, 0);
        right_click(&mut tested, at);
        choose(&mut tested, "Free");
        assert_eq!(outline(&tested).corners[0].edge.orientation, None);
    }

    #[test]
    fn the_menus_unlock_what_is_locked() {
        let mut tested = canvas();
        let at = on_edge(&tested, 0);
        right_click(&mut tested, at);
        choose(&mut tested, "Unlock length");
        assert_eq!(outline(&tested).corners[0].edge.length, None);

        let at = corner(&tested, 0);
        right_click(&mut tested, at);
        choose(&mut tested, "Unlock angle");
        assert_eq!(outline(&tested).corners[0].angle, None);

        // What is not locked has nothing to unlock.
        let at = on_edge(&tested, 4);
        right_click(&mut tested, at);
        assert!(tested.query_by_label("Unlock length").is_none());
    }

    #[test]
    fn the_editor_only_unlocks_what_is_locked() {
        let mut tested = canvas();
        let at = edge_label(&tested, 2);
        double_click(&mut tested, at);
        assert!(tested.query_by_label("Lock length").is_some());
        assert!(tested.query_by_label("Unlock").is_none());
    }

    #[test]
    fn the_menu_of_a_corner_edits_its_angle() {
        let mut tested = canvas();
        let at = corner(&tested, 2);
        right_click(&mut tested, at);
        choose(&mut tested, "Lock angle");
        assert_eq!(editor(&tested), Some((Pin::Angle(2), "90")));
    }

    #[test]
    fn the_menu_of_a_pinned_angle_edits_or_removes_it() {
        let mut tested = canvas();
        let at = angle_label(&tested, 3);
        right_click(&mut tested, at);
        choose(&mut tested, "Lock angle");
        assert_eq!(editor(&tested), Some((Pin::Angle(3), "270")));
        press_key(&mut tested, egui::Key::Escape);

        right_click(&mut tested, at);
        choose(&mut tested, "Unlock angle");
        assert_eq!(outline(&tested).corners[3].angle, None);
    }

    #[test]
    fn the_menu_of_a_corner_makes_it_the_anchor() {
        let mut tested = canvas();
        assert_eq!(outline(&tested).anchor(), 0);
        let at = corner(&tested, 4);
        right_click(&mut tested, at);
        choose(&mut tested, "Anchor here");
        assert_eq!(outline(&tested).anchor(), 4);
    }

    #[test]
    fn a_room_that_cannot_change_stays_where_it_is() {
        let mut tested = canvas();
        // Every wall of the room gets its length and its orientation.
        let state = tested.state_mut();
        for index in 0..state.outline.corners.len() {
            let length = state.outline.edge_length(index);
            let orientation = match index % 2 {
                0 => Orientation::Horizontal,
                _ => Orientation::Vertical,
            };
            let edge = &mut state.outline.corners[index].edge;
            (edge.length, edge.orientation) = (Some(length), Some(orientation));
        }
        tested.run();
        let before = outline(&tested).clone();

        let from = on_edge(&tested, 2);
        drag(&mut tested, from, from + egui::vec2(60.0, 0.0));
        let from = corner(&tested, 3);
        drag(&mut tested, from, from + egui::vec2(30.0, 40.0));
        for (corner, before) in outline(&tested).corners.iter().zip(&before.corners) {
            assert!(
                corner.position.distance(before.position) < 0.5,
                "{corner:?}"
            );
        }

        // To the last digit: nothing happened, and nothing is to undo.
        assert_eq!(outline(&tested), &before);

        // The anchor is what takes it somewhere else.
        let from = corner(&tested, 0);
        drag(&mut tested, from, from + egui::vec2(30.0, 40.0));
        let moved = outline(&tested);
        let by = moved.corners[0].position - before.corners[0].position;
        assert!(by.length() > 10.0);
        for (corner, before) in moved.corners.iter().zip(&before.corners) {
            assert!(
                corner.position.distance(before.position + by) < 0.5,
                "{corner:?}"
            );
        }
    }

    fn selection(tested: &Tested) -> Vec<usize> {
        tested.state().canvas.selection.clone()
    }

    fn insets(tested: &Tested) -> Vec<Option<f64>> {
        (outline(tested).corners.iter())
            .map(|corner| corner.edge.inset)
            .collect()
    }

    const COMMAND: egui::Modifiers = egui::Modifiers::COMMAND;
    const ADD: egui::Modifiers = COMMAND;
    const RUN: egui::Modifiers = egui::Modifiers::SHIFT;

    #[test]
    fn clicking_selects_an_edge_and_command_adds_or_removes_one() {
        let mut tested = canvas();
        let edges: Vec<egui::Pos2> = (0..6).map(|index| on_edge(&tested, index)).collect();
        click(&mut tested, edges[2], egui::PointerButton::Primary);
        assert_eq!(selection(&tested), [2]);
        click(&mut tested, edges[4], egui::PointerButton::Primary);
        assert_eq!(selection(&tested), [4]);
        click_with(&mut tested, edges[1], ADD);
        click_with(&mut tested, edges[2], ADD);
        assert_eq!(selection(&tested), [4, 1, 2]);
        click_with(&mut tested, edges[1], ADD);
        assert_eq!(selection(&tested), [4, 2]);

        let nowhere = empty_space(&tested);
        click_with(&mut tested, nowhere, ADD);
        assert_eq!(selection(&tested), [4, 2]);
        click(&mut tested, nowhere, egui::PointerButton::Primary);
        assert_eq!(selection(&tested), [0_usize; 0]);
    }

    #[test]
    fn shift_selects_a_run_of_edges_the_shorter_way() {
        let mut tested = canvas();
        let edges: Vec<egui::Pos2> = (0..6).map(|index| on_edge(&tested, index)).collect();
        click(&mut tested, edges[1], egui::PointerButton::Primary);
        click_with(&mut tested, edges[4], RUN);
        assert_eq!(selection(&tested), [1, 2, 3, 4]);

        // Around the first corner, shorter than through the whole room.
        click(&mut tested, edges[5], egui::PointerButton::Primary);
        click_with(&mut tested, edges[1], RUN);
        assert_eq!(selection(&tested), [5, 0, 1]);

        // Both modifiers together do nothing.
        click_with(&mut tested, edges[3], COMMAND.plus(RUN));
        assert_eq!(selection(&tested), [5, 0, 1]);
    }

    #[test]
    fn shift_shows_the_run_a_click_would_select() {
        let mut tested = canvas();
        let edges: Vec<egui::Pos2> = (0..6).map(|index| on_edge(&tested, index)).collect();
        let previewed = |tested: &Tested| tested.state().canvas.previewed.clone();
        // Nothing to start a run from.
        tested.event(egui::Event::ModifiersChanged(RUN));
        tested.event(egui::Event::PointerMoved(edges[4]));
        tested.run();
        assert_eq!(previewed(&tested), [0_usize; 0]);
        tested.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));

        click(&mut tested, edges[1], egui::PointerButton::Primary);
        tested.event(egui::Event::PointerMoved(edges[4]));
        tested.run();
        assert_eq!(previewed(&tested), [0_usize; 0]);
        tested.event(egui::Event::ModifiersChanged(RUN));
        tested.run();
        assert_eq!(previewed(&tested), [1, 2, 3, 4]);
        tested.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        tested.run();
        assert_eq!(previewed(&tested), [0_usize; 0]);
    }

    #[test]
    fn escape_and_a_change_of_corners_drop_the_selection() {
        let mut tested = canvas();
        let at = on_edge(&tested, 2);
        click(&mut tested, at, egui::PointerButton::Primary);
        press_key(&mut tested, egui::Key::Escape);
        assert_eq!(selection(&tested), [0_usize; 0]);

        click(&mut tested, at, egui::PointerButton::Primary);
        tested.state_mut().outline.remove_corner(5);
        tested.run();
        assert_eq!(selection(&tested), [0_usize; 0]);
    }

    #[test]
    fn the_menu_of_a_selected_edge_acts_on_the_selection() {
        let mut tested = canvas();
        let edges: Vec<egui::Pos2> = (0..6).map(|index| on_edge(&tested, index)).collect();
        click(&mut tested, edges[2], egui::PointerButton::Primary);
        click_with(&mut tested, edges[4], ADD);
        right_click(&mut tested, edges[2]);
        assert!(tested.query_by_label("2 edges").is_some());
        assert!(tested.query_by_label_contains("Lock length").is_none());
        choose(&mut tested, "Horizontal");
        let orientations: Vec<_> = (outline(&tested).corners.iter())
            .map(|corner| corner.edge.orientation)
            .collect();
        let horizontal = Some(Orientation::Horizontal);
        let vertical = Some(Orientation::Vertical);
        assert_eq!(
            orientations,
            [horizontal, vertical, horizontal, None, horizontal, None]
        );
    }

    #[test]
    fn the_menu_of_an_edge_out_of_the_selection_is_its_own() {
        let mut tested = canvas();
        let edges: Vec<egui::Pos2> = (0..6).map(|index| on_edge(&tested, index)).collect();
        click(&mut tested, edges[2], egui::PointerButton::Primary);
        click_with(&mut tested, edges[4], ADD);
        right_click(&mut tested, edges[3]);
        assert_eq!(selection(&tested), [3]);
        assert!(tested.query_by_label_contains("Lock length").is_some());
    }

    #[test]
    fn the_menu_sets_how_far_the_flooring_goes_under_the_selection() {
        let mut tested = canvas();
        let edges: Vec<egui::Pos2> = (0..6).map(|index| on_edge(&tested, index)).collect();
        click(&mut tested, edges[2], egui::PointerButton::Primary);
        click_with(&mut tested, edges[3], ADD);
        right_click(&mut tested, edges[3]);
        choose(&mut tested, "Goes under");
        type_text(&mut tested, "50");
        press_key(&mut tested, egui::Key::Enter);
        let under = Some(-50.0);
        assert_eq!(insets(&tested), [None, None, under, under, None, None]);

        // It starts from the value they share, and gives it up for a gap.
        right_click(&mut tested, edges[3]);
        choose(&mut tested, "Gap");
        type_text(&mut tested, "8");
        press_key(&mut tested, egui::Key::Enter);
        let gap = Some(8.0);
        assert_eq!(insets(&tested), [None, None, gap, gap, None, None]);

        right_click(&mut tested, edges[2]);
        choose(&mut tested, "Default gap");
        assert_eq!(insets(&tested), [None; 6]);
    }

    #[test]
    fn the_menu_sets_which_edges_have_a_plinth() {
        let mut tested = canvas();
        let edges: Vec<egui::Pos2> = (0..6).map(|index| on_edge(&tested, index)).collect();
        let plinths = |tested: &Tested| -> Vec<bool> {
            let corners = outline(tested).corners.iter();
            corners.map(|corner| corner.edge.has_plinth()).collect()
        };
        tested.state_mut().outline.corners[2].edge.inset = Some(-50.0);
        tested.run();
        let by_default = [true, true, false, true, true, true];
        assert_eq!(plinths(&tested), by_default);

        // Not all of them have one: they all get it, then all lose it.
        for expected in [true, false] {
            click(&mut tested, edges[2], egui::PointerButton::Primary);
            click_with(&mut tested, edges[3], ADD);
            right_click(&mut tested, edges[3]);
            choose(&mut tested, "Plinth");
            // Closes the menu, and drops the selection.
            press_key(&mut tested, egui::Key::Escape);
            let mut all = by_default;
            all[2] = expected;
            all[3] = expected;
            assert_eq!(plinths(&tested), all);
        }
    }

    #[test]
    fn the_editor_of_an_inset_starts_from_the_one_set() {
        let mut tested = canvas();
        tested.state_mut().outline.corners[2].edge.inset = Some(-50.0);
        tested.run();
        let at = on_edge(&tested, 2);
        right_click(&mut tested, at);
        choose(&mut tested, "Goes under");
        let text = |tested: &Tested| tested.state().canvas.editor.as_ref().unwrap().text.clone();
        assert_eq!(text(&tested), "50");
        press_key(&mut tested, egui::Key::Escape);

        // Not from the other kind of inset.
        right_click(&mut tested, at);
        choose(&mut tested, "Gap");
        assert_eq!(text(&tested), "");
        choose(&mut tested, "Default");
        assert_eq!(insets(&tested), [None; 6]);
    }

    #[test]
    fn alt_and_a_click_add_a_corner_on_an_edge() {
        let mut tested = canvas();
        let at = on_edge(&tested, 0);
        click_with(&mut tested, at, egui::Modifiers::ALT);
        assert_eq!(outline(&tested).corners.len(), 7);
        assert_eq!(outline(&tested).corners[1].position, Point::new(800.0, 0.0));
        assert_eq!(selection(&tested), [0_usize; 0]);
    }

    #[test]
    fn the_menu_of_an_edge_adds_a_corner_where_it_was_opened() {
        let mut tested = canvas();
        let at = on_edge(&tested, 0);
        right_click(&mut tested, at);
        choose(&mut tested, "Add corner");
        assert_eq!(outline(&tested).corners.len(), 7);
        assert_eq!(outline(&tested).corners[1].position, Point::new(800.0, 0.0));
    }

    #[test]
    fn empty_space_has_no_menu() {
        let mut tested = canvas();
        let at = empty_space(&tested);
        right_click(&mut tested, at);
        assert!(tested.query_by_label_contains("Lock length").is_none());
        assert!(tested.query_by_label("Free").is_none());
    }

    #[test]
    fn dragging_an_edge_moves_it_across_its_direction() {
        let mut tested = canvas();
        let view_center = tested.state().canvas.view.center;
        let scale = tested.state().canvas.view.scale;
        let before = [2, 3].map(|index| outline(&tested).corners[index].position);

        // The edge is horizontal: only the vertical part of the drag counts.
        let from = on_edge(&tested, 2);
        drag(&mut tested, from, from + egui::vec2(30.0, 40.0));
        let moved = (40.0 / scale).round();
        for (index, before) in [2, 3].into_iter().zip(before) {
            let after = outline(&tested).corners[index].position;
            assert!((after.x - before.x).abs() < 1e-3, "{after:?}");
            assert!((after.y - before.y - moved).abs() < 1e-3, "{after:?}");
        }
        assert_eq!(tested.state().canvas.view.center, view_center, "no panning");
        assert!(tested.state().canvas.conflict.is_none());
    }

    #[test]
    fn dragging_empty_space_pans() {
        let mut tested = canvas();
        let view_center = tested.state().canvas.view.center;
        let before = outline(&tested).clone();
        let from = empty_space(&tested);
        drag(&mut tested, from, from + egui::vec2(30.0, 40.0));
        assert_ne!(tested.state().canvas.view.center, view_center);
        assert_eq!(outline(&tested), &before);
    }

    #[test]
    fn a_label_needs_an_edge_longer_than_itself() {
        let size = egui::vec2(100.0, 20.0);
        let needed = 100.0 + 2.0 * LABEL_END_GAP;
        assert!(label_fits(egui::vec2(needed + 1.0, 0.0), size));
        assert!(!label_fits(egui::vec2(needed - 1.0, 0.0), size));
        // Across a vertical edge, only the height of the label counts.
        let needed = 20.0 + 2.0 * LABEL_END_GAP;
        assert!(label_fits(egui::vec2(0.0, -needed - 1.0), size));
        assert!(!label_fits(egui::vec2(0.0, needed - 1.0), size));
        // A slanted edge is crossed over the shortest way.
        assert!(label_fits(egui::vec2(60.0, 60.0), size));
        assert!(!label_fits(egui::vec2(20.0, 20.0), size));
        assert!(!label_fits(egui::Vec2::ZERO, size));
    }

    #[test]
    fn a_short_edge_has_no_label_to_act_on() {
        let mut tested = canvas();
        // A notch of 20 mm in the middle of the first wall.
        let outline = &mut tested.state_mut().outline;
        let (start, end) = (outline.corners[0].position, outline.corners[1].position);
        let along = |ratio: f64, offset: f64| {
            let across = (end - start).normalized().unwrap().perpendicular();
            start + (end - start) * ratio + across * offset
        };
        outline.insert_corner(0, along(0.5, 0.0));
        outline.insert_corner(1, along(0.5, 20.0));
        tested.run();
        let labels = &tested.state().canvas.edge_labels;
        assert!(labels[0].is_some());
        assert!(labels[1].is_none());

        // Hovering it shows its length, beside it.
        let (from, to) = (corner(&tested, 1), corner(&tested, 2));
        tested.event(egui::Event::PointerMoved(from + (to - from) / 2.0));
        tested.run();
        assert!(tested.state().canvas.edge_labels[1].is_none());
    }

    #[test]
    fn a_label_grows_under_the_pointer() {
        let mut tested = canvas();
        let (hovered, other) = (2, 3);
        let width = |tested: &Tested, index: usize| {
            tested.state().canvas.edge_labels[index].unwrap().width()
        };
        let before = (width(&tested, hovered), width(&tested, other));
        let at = edge_label(&tested, hovered);
        tested.event(egui::Event::PointerMoved(at));
        tested.run();
        assert!(width(&tested, hovered) > before.0);
        assert_eq!(width(&tested, other), before.1);
    }
}
