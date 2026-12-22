//! The canvas the outline of the room is drawn and edited on.

use eframe::egui;
use tile_it::{Outline, Point};

/// Space kept free around the outline when fitting it to the canvas.
const MARGIN: f32 = 48.0;
const CORNER_RADIUS: f32 = 4.0;
/// Side of the square around a corner that grabs it.
const CORNER_GRAB_SIZE: f32 = 16.0;

#[derive(Default)]
pub struct Canvas {
    /// `None` until the first frame, and to ask for a new fit.
    view: Option<View>,
    /// Offset from the pointer to the corner being dragged, so that the corner
    /// does not jump under the pointer when grabbed off-center.
    grab_offset: egui::Vec2,
}

/// The mapping between the floor, in millimeters, and the screen.
#[derive(Clone, Copy)]
struct View {
    /// Size of the canvas this view was fitted to.
    canvas_size: egui::Vec2,
    /// Point of the floor shown at the center of the canvas.
    center: Point,
    /// Screen points per millimeter.
    scale: f64,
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
        let fits = scale.is_finite() && scale > 0.0;
        Self {
            canvas_size,
            center: if fits {
                Point::new((min_x + max_x) / 2.0, (min_y + max_y) / 2.0)
            } else {
                Point::new(0.0, 0.0)
            },
            scale: if fits { scale } else { 1.0 },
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
}

impl Canvas {
    /// Fit the outline to the canvas again on the next frame.
    pub fn zoom_to_fit(&mut self) {
        self.view = None;
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, outline: &mut Outline) {
        let (canvas, _response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        // The view is not fitted again while the outline is edited: it would
        // move under the pointer.
        let view = match self.view {
            Some(view) if view.canvas_size == canvas.size() => view,
            _ => View::fit(outline, canvas.size()),
        };
        self.view = Some(view);

        let active_corner = self.drag_corners(ui, outline, view, canvas);

        let painter = ui.painter_at(canvas);
        let color = ui.visuals().text_color();
        let on_screen: Vec<egui::Pos2> = (outline.corners.iter())
            .map(|corner| view.to_screen(corner.position, canvas))
            .collect();
        painter.add(egui::Shape::closed_line(on_screen.clone(), (2.0, color)));

        if on_screen.len() > 1 {
            for (index, &start) in on_screen.iter().enumerate() {
                let end = on_screen[(index + 1) % on_screen.len()];
                let middle = start + (end - start) / 2.0;
                let length = format!("{:.0} mm", outline.edge_length(index));
                length_label(ui, &painter, middle, length);
            }
        }

        for (index, &corner) in on_screen.iter().enumerate() {
            if active_corner == Some(index) {
                let highlight = ui.visuals().selection.bg_fill;
                painter.circle_filled(corner, CORNER_RADIUS + 2.0, highlight);
            } else {
                painter.circle_filled(corner, CORNER_RADIUS, color);
            }
        }
    }

    /// Move the corners dragged by the pointer, snapping them to the millimeter.
    ///
    /// Returns the index of the corner hovered or dragged, if any.
    fn drag_corners(
        &mut self,
        ui: &egui::Ui,
        outline: &mut Outline,
        view: View,
        canvas: egui::Rect,
    ) -> Option<usize> {
        let mut active_corner = None;
        for (index, corner) in outline.corners.iter_mut().enumerate() {
            let on_screen = view.to_screen(corner.position, canvas);
            let grab_area =
                egui::Rect::from_center_size(on_screen, egui::Vec2::splat(CORNER_GRAB_SIZE));
            let id = ui.scope_id().with(("corner", index));
            let response = ui.interact(grab_area, id, egui::Sense::drag());

            if response.drag_started()
                && let Some(pointer) = response.interact_pointer_pos()
            {
                self.grab_offset = on_screen - pointer;
            }
            if response.dragged()
                && let Some(pointer) = response.interact_pointer_pos()
            {
                let position = view.to_floor(pointer + self.grab_offset, canvas);
                corner.position = Point::new(position.x.round(), position.y.round());
                ui.set_cursor_icon(egui::CursorIcon::Grabbing);
                active_corner = Some(index);
            } else if response.hovered() {
                ui.set_cursor_icon(egui::CursorIcon::Grab);
                active_corner = Some(index);
            }
        }
        active_corner
    }
}

/// Draw the length of an edge centered on `center`, on an opaque background to
/// stay readable over the edge.
fn length_label(ui: &egui::Ui, painter: &egui::Painter, center: egui::Pos2, length: String) {
    let color = ui.visuals().text_color();
    let galley = painter.layout_no_wrap(length, egui::FontId::proportional(13.0), color);
    let rect = egui::Rect::from_center_size(center, galley.size());
    painter.rect_filled(rect.expand(3.0), 3.0, ui.visuals().panel_fill);
    painter.galley(rect.min, galley, color);
}
