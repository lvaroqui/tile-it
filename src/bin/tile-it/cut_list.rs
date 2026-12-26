//! The list of the tiles to cut, each with where to cut it.

use eframe::egui;
use tile_it::{CutTile, Layout, Tile};

use crate::canvas::{HIGHLIGHT, cut_drawing, piece_names};

/// Largest size of the drawing of a tile.
const DRAWING_SIZE: egui::Vec2 = egui::vec2(640.0, 260.0);
/// Height given to a tile that was never seen, until it is.
const UNSEEN_HEIGHT: f32 = 180.0;

/// The number of a tile, with the names of its pieces when there are several.
pub fn title(cut: &CutTile) -> String {
    match cut.pieces.len() {
        1 => format!("Tile {}", cut.number),
        _ => format!("Tile {}: {}", cut.number, piece_names(cut).join(", ")),
    }
}

/// Show the tiles to cut in the order they are laid, and return the index of
/// the one under the pointer, if any.
pub fn show(ui: &mut egui::Ui, tile: Tile, layout: &Layout) -> Option<usize> {
    if layout.cut.is_empty() {
        ui.weak("No tile to cut.");
        return None;
    }
    let mut pointed = None;
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            for (index, cut) in layout.cut.iter().enumerate() {
                // There can be hundreds of tiles: those out of view only take the
                // space they had when they were seen.
                let id = ui.scope_id().with(("cut tile", index));
                let height = ui.data(|data| data.get_temp(id)).unwrap_or(UNSEEN_HEIGHT);
                let space = egui::Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(ui.available_width(), height),
                );
                if !ui.is_rect_visible(space) {
                    ui.allocate_space(space.size());
                    continue;
                }
                let shown = egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.strong(title(cut));
                    let width = ui.available_width().min(DRAWING_SIZE.x);
                    cut_drawing(ui, tile, cut, None, egui::vec2(width, DRAWING_SIZE.y));
                });
                let rect = shown.response.rect;
                ui.data_mut(|data| data.insert_temp(id, rect.height()));
                if ui.rect_contains_pointer(rect) {
                    pointed = Some(index);
                    (ui.painter()).rect_stroke(
                        rect,
                        2.0,
                        (1.0, HIGHLIGHT),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        });
    pointed
}
