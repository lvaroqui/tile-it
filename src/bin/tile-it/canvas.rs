//! The canvas the outline of the room is drawn and edited on.

use eframe::egui;
use tile_it::{Edge, Orientation, Outline, Pin, Point};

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
const GRID_MIN_SPACING: f64 = 12.0;
/// One grid line out of this many is a major one.
const GRID_MAJOR_EVERY: i64 = 10;

// The canvas keeps its own dark palette whatever the theme of the app.
const BACKGROUND: egui::Color32 = egui::Color32::from_gray(34);
const GRID_MINOR: egui::Color32 = egui::Color32::from_gray(41);
const GRID_MAJOR: egui::Color32 = egui::Color32::from_gray(50);
const OUTLINE: egui::Color32 = egui::Color32::from_gray(215);
const LABEL: egui::Color32 = egui::Color32::from_gray(170);
/// Color of the pins that hold.
const PIN: egui::Color32 = egui::Color32::from_gray(240);
const ICON_BACKGROUND: egui::Color32 = egui::Color32::from_gray(62);
const HIGHLIGHT: egui::Color32 = egui::Color32::from_rgb(90, 170, 255);
/// Color of the corners and edges whose pins are in conflict.
const CONFLICT: egui::Color32 = egui::Color32::from_rgb(235, 85, 85);

const LABEL_FONT_SIZE: f32 = 13.0;
/// Side of the icon of a pinned orientation.
const ICON_SIZE: f32 = 14.0;
const ICON_GAP: f32 = 4.0;
/// Distance from a corner to the center of the label of its pinned angle.
const ANGLE_LABEL_DISTANCE: f32 = 26.0;
/// Offset between the two layers of a bold text: the fonts of egui have no
/// bold face.
const BOLD_OFFSET: f32 = 0.6;

const EDGE_WIDTH: f32 = 2.0;
/// Width of an edge whose length and direction are both set by the pins.
const CONSTRAINED_EDGE_WIDTH: f32 = 4.0;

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
    /// Corner moved by the pointer on this frame, which the solver moves the
    /// other corners around.
    held_corner: Option<usize>,
    /// The pins in conflict, kept from a frame to the next as long as the
    /// pins do not change: they take long to find.
    conflict: Option<Conflict>,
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

    pub fn ui(&mut self, ui: &mut egui::Ui, outline: &mut Outline) {
        let (canvas, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        // A double click with shift is two corners inserted in a row.
        if response.double_clicked() && !ui.input(|input| input.modifiers.shift) {
            self.zoom_to_fit();
        }
        // The view is not fitted again while the outline is edited: it would
        // move under the pointer.
        if self.fit == Fit::Pending
            || matches!(self.fit, Fit::Fitted(size) if size != canvas.size())
        {
            self.view = View::fit(outline, canvas.size());
            self.fit = Fit::Fitted(canvas.size());
        }
        self.held_corner = None;
        let insertion_preview = self.insert_corners(ui, &response, outline, canvas);
        // The drag that follows an insertion moves the new corner.
        if self.inserted_corner.is_none() {
            self.pan_and_zoom(ui, &response, canvas);
        }
        let view = self.view;

        // The corners are added after the canvas, so they take the pointer
        // over it.
        let active_corner = self
            .edit_corners(ui, outline, view, canvas)
            .or(self.inserted_corner);

        // On a conflict the outline is left as edited, pins not holding.
        if outline.solve(self.held_corner).is_ok() {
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
            let width = match constrained_edges.get(index) {
                Some(true) => CONSTRAINED_EDGE_WIDTH,
                _ => EDGE_WIDTH,
            };
            let color = match conflict {
                Some(conflict) if conflict.has_edge(index) => CONFLICT,
                _ => OUTLINE,
            };
            painter.line_segment([start, end], (width, color));
        }
        // The color of a pin, which is only drawn when set.
        let pin_color = |pin: Pin| match conflict {
            Some(conflict) if conflict.has(pin) => CONFLICT,
            _ => PIN,
        };
        for (index, (&start, &end)) in edges().enumerate() {
            let edge = &outline.corners[index].edge;
            let length = match edge.length {
                Some(pinned) => Text::bold(millimeters(pinned), pin_color(Pin::Length(index))),
                None => Text::plain(millimeters(outline.edge_length(index))),
            };
            let orientation = (edge.orientation)
                .map(|orientation| (orientation, pin_color(Pin::Orientation(index))));
            let middle = start + (end - start) / 2.0;
            edge_label(&painter, middle, orientation, length);
        }
        let inward = inward_directions(&on_screen);
        for (index, corner) in outline.corners.iter().enumerate() {
            if let Some(angle) = corner.angle {
                let center = on_screen[index] + inward[index] * ANGLE_LABEL_DISTANCE;
                let angle = Text::bold(degrees(angle), pin_color(Pin::Angle(index)));
                edge_label(&painter, center, None, angle);
            }
        }

        for (index, &corner) in on_screen.iter().enumerate() {
            if active_corner == Some(index) {
                painter.circle_filled(corner, CORNER_RADIUS + 2.0, HIGHLIGHT);
            } else if conflict.is_some_and(|conflict| conflict.has(Pin::Angle(index))) {
                painter.circle_filled(corner, CORNER_RADIUS + 2.0, CONFLICT);
            } else {
                painter.circle_filled(corner, CORNER_RADIUS, OUTLINE);
            }
        }
        if let Some(preview) = insertion_preview {
            painter.circle_filled(preview, CORNER_RADIUS + 2.0, BACKGROUND);
            painter.circle_stroke(preview, CORNER_RADIUS + 2.0, (2.0, HIGHLIGHT));
        }
    }

    /// Insert a corner on the edge under the pointer when it is pressed with
    /// shift, then let the new corner follow the pointer until it is released.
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
        let (pointer, shift, pressed, down) = ui.input(|input| {
            (
                input.pointer.latest_pos(),
                input.modifiers.shift,
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
            )
        });

        if let Some(index) = self.inserted_corner {
            match outline.corners.get_mut(index) {
                Some(corner) if down => {
                    if let Some(pointer) = pointer {
                        corner.position = snapped(view, pointer + self.grab_offset, canvas);
                        self.held_corner = Some(index);
                    }
                    ui.set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                _ => self.inserted_corner = None,
            }
            return None;
        }

        // The canvas is not hovered when a corner is, which takes the pointer.
        if !shift || !canvas_response.hovered() {
            return None;
        }
        let pointer = pointer?;
        let (edge, on_edge) = closest_edge(outline, view, canvas, pointer)?;
        ui.set_cursor_icon(egui::CursorIcon::Crosshair);
        if pressed {
            let index = outline.insert_corner(edge, snapped(view, on_edge, canvas));
            self.inserted_corner = Some(index);
            self.grab_offset = on_edge - pointer;
            return None;
        }
        Some(on_edge)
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
        let can_remove = outline.can_remove_corner();
        for (index, corner) in outline.corners.iter_mut().enumerate() {
            let on_screen = view.to_screen(corner.position, canvas);
            let grab_area =
                egui::Rect::from_center_size(on_screen, egui::Vec2::splat(CORNER_GRAB_SIZE));
            let id = ui.scope_id().with(("corner", index));
            let response = ui.interact(grab_area, id, egui::Sense::click_and_drag());
            response.context_menu(|ui| {
                let delete = ui.add_enabled(can_remove, egui::Button::new("Delete"));
                if delete.clicked() {
                    removed_corner = Some(index);
                }
            });

            if response.drag_started()
                && let Some(pointer) = response.interact_pointer_pos()
            {
                self.grab_offset = on_screen - pointer;
            }
            if response.dragged_by(egui::PointerButton::Primary)
                && let Some(pointer) = response.interact_pointer_pos()
            {
                corner.position = snapped(view, pointer + self.grab_offset, canvas);
                self.held_corner = Some(index);
                ui.set_cursor_icon(egui::CursorIcon::Grabbing);
                active_corner = Some(index);
            } else if response.hovered() {
                ui.set_cursor_icon(egui::CursorIcon::Grab);
                active_corner = Some(index);
            }
        }
        if let Some(index) = removed_corner {
            outline.remove_corner(index);
            return None;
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

fn millimeters(length: f64) -> String {
    format!("{} mm", rounded(length))
}

fn degrees(angle: f64) -> String {
    format!("{}°", rounded(angle))
}

/// For each corner, the direction pointing inside the room between its two
/// edges, on screen.
fn inward_directions(corners: &[egui::Pos2]) -> Vec<egui::Vec2> {
    let at = |index: usize| corners[index % corners.len()];
    let area: f32 = (0..corners.len())
        .map(|index| at(index).x * at(index + 1).y - at(index + 1).x * at(index).y)
        .sum();
    (0..corners.len())
        .map(|index| {
            let corner = at(index);
            let to_previous = (at(index + corners.len() - 1) - corner).normalized();
            let to_next = (at(index + 1) - corner).normalized();
            // The inside of the room is on this side of the edge leaving the
            // corner.
            let inside = egui::vec2(-to_next.y, to_next.x) * area.signum();
            let bisector = to_previous + to_next;
            if bisector.length() < 1e-3 {
                // The edges are aligned.
                inside
            } else if bisector.dot(inside) < 0.0 {
                // The corner is reflex.
                -bisector.normalized()
            } else {
                bisector.normalized()
            }
        })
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

/// Draw a label centered on `center`, on an opaque background to stay readable
/// over the outline: the icon of a pinned orientation, if any, then a text.
fn edge_label(
    painter: &egui::Painter,
    center: egui::Pos2,
    orientation: Option<(Orientation, egui::Color32)>,
    text: Text,
) {
    let font = egui::FontId::proportional(LABEL_FONT_SIZE);
    let galley = painter.layout_no_wrap(text.text, font, text.color);
    let (icon_width, icon_height) = match orientation {
        Some(_) => (ICON_SIZE + ICON_GAP, ICON_SIZE),
        None => (0.0, 0.0),
    };
    let size = egui::vec2(
        icon_width + galley.size().x,
        galley.size().y.max(icon_height),
    );
    let rect = egui::Rect::from_center_size(center, size);
    painter.rect_filled(rect.expand(3.0), 3.0, BACKGROUND);

    if let Some((orientation, color)) = orientation {
        let icon = egui::Rect::from_center_size(
            egui::pos2(rect.left() + ICON_SIZE / 2.0, center.y),
            egui::Vec2::splat(ICON_SIZE),
        );
        painter.rect_filled(icon, 3.0, ICON_BACKGROUND);
        let half = match orientation {
            Orientation::Horizontal => egui::vec2(ICON_SIZE / 2.0 - 3.0, 0.0),
            Orientation::Vertical => egui::vec2(0.0, ICON_SIZE / 2.0 - 3.0),
        };
        painter.line_segment([icon.center() - half, icon.center() + half], (2.0, color));
    }

    let text_pos = egui::pos2(rect.left() + icon_width, center.y - galley.size().y / 2.0);
    if text.bold {
        let offset = egui::vec2(BOLD_OFFSET, 0.0);
        painter.galley(text_pos + offset, galley.clone(), text.color);
    }
    painter.galley(text_pos, galley, text.color);
}
