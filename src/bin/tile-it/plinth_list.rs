//! The list of the bars of plinth to buy, each with where to cut it.

use eframe::egui;
use tile_it::{Bar, EndCut, PlinthSettings, Plinths};

use crate::canvas::{
    BACKGROUND, CUT_TILE, FLOOR_BORDER, FLOOR_DASHES, HIGHLIGHT, LABEL_FONT_SIZE, OUTLINE, PIN,
    SAME_TILE, degrees, millimeters, numbered_names,
};

/// Largest width of the drawing of a bar.
const DRAWING_WIDTH: f32 = 640.0;
/// Width of the drawing of the bar under the pointer.
pub const TOOLTIP_WIDTH: f32 = 440.0;
/// Height of a bar in its drawing: its thickness would not be visible at the
/// scale of its length.
const BAR_HEIGHT: f32 = 26.0;
const DRAWING_MARGIN: egui::Vec2 = egui::vec2(12.0, 10.0);
/// Width of the columns of the lengths, for those of all the bars to line up.
const COLUMN_WIDTH: f32 = 64.0;

/// The names of the pieces cut out of a bar.
pub fn piece_names(bar: &Bar) -> Vec<String> {
    numbered_names(bar.number, bar.pieces.len())
}

/// The number of a bar, with the names of its pieces when there are several.
pub fn title(bar: &Bar) -> String {
    match bar.pieces.len() {
        1 => format!("Bar {}", bar.number),
        _ => format!("Bar {}: {}", bar.number, piece_names(bar).join(", ")),
    }
}

/// Show the bars in the order of the walls, and return the index of the one
/// under the pointer, if any.
pub fn show(ui: &mut egui::Ui, settings: &PlinthSettings, plinths: &Plinths) -> Option<usize> {
    if plinths.bars.is_empty() {
        ui.weak("No edge has a plinth.");
        return None;
    }
    let mut pointed = None;
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            for (index, bar) in plinths.bars.iter().enumerate() {
                let shown = egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.strong(title(bar));
                    let width = ui.available_width().min(DRAWING_WIDTH);
                    bar_drawing(ui, settings, bar, None, width);
                });
                let rect = shown.response.rect;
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

/// Show where to cut the pieces of a bar, seen from above with the wall at the
/// top, then the lengths and the angles to cut them at.
///
/// `pointed`: the piece under the pointer, if any.
pub fn bar_drawing(
    ui: &mut egui::Ui,
    settings: &PlinthSettings,
    bar: &Bar,
    pointed: Option<usize>,
    width: f32,
) {
    let size = egui::vec2(width, BAR_HEIGHT + 2.0 * DRAWING_MARGIN.y);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, BACKGROUND);
    let whole = rect.shrink2(DRAWING_MARGIN);
    let (dash, gap) = FLOOR_DASHES;
    let around = [
        whole.left_top(),
        whole.right_top(),
        whole.right_bottom(),
        whole.left_bottom(),
        whole.left_top(),
    ];
    painter.extend(egui::Shape::dashed_line(
        &around,
        (1.0, FLOOR_BORDER),
        dash,
        gap,
    ));

    let names = piece_names(bar);
    let scale = f64::from(whole.width()) / settings.length;
    let mut at = 0.0;
    for (index, (piece, name)) in bar.pieces.iter().zip(&names).enumerate() {
        let x = |along: f64| whole.left() + (along * scale) as f32;
        let (left, right) = (x(at), x(at + piece.length()));
        at += piece.length() + settings.saw;
        // As tall as the bar is drawn, the mitres keep their angle.
        let slope = |cut: &EndCut| {
            let run = BAR_HEIGHT * (cut.angle.to_radians().tan() as f32);
            run.min((right - left) / 2.0)
        };
        let [from, to] = &piece.cuts;
        // The shorter side starts and ends further inside.
        let back = [
            left + if from.reach > 0.0 { slope(from) } else { 0.0 },
            right - if to.reach > 0.0 { slope(to) } else { 0.0 },
        ];
        let front = [
            left + if from.reach < 0.0 { slope(from) } else { 0.0 },
            right - if to.reach < 0.0 { slope(to) } else { 0.0 },
        ];
        let corners = vec![
            egui::pos2(back[0], whole.top()),
            egui::pos2(back[1], whole.top()),
            egui::pos2(front[1], whole.bottom()),
            egui::pos2(front[0], whole.bottom()),
        ];
        let border = match pointed == Some(index) {
            true => HIGHLIGHT,
            false => OUTLINE,
        };
        for (fill, stroke) in [(CUT_TILE, 0.0), (SAME_TILE, 1.5)] {
            painter.add(egui::Shape::convex_polygon(
                corners.clone(),
                fill,
                (stroke, border),
            ));
        }
        let font = egui::FontId::proportional(LABEL_FONT_SIZE);
        let text = painter.layout_no_wrap(name.clone(), font, PIN);
        let inside = back[1].min(front[1]) - back[0].max(front[0]);
        if text.size().x < inside {
            let center = egui::pos2((left + right) / 2.0, whole.center().y);
            painter.galley(center - text.size() / 2.0, text, PIN);
        }
    }

    egui::Grid::new(("bar", bar.number, pointed))
        .num_columns(5)
        .min_col_width(COLUMN_WIDTH)
        .striped(true)
        .show(ui, |ui| {
            for name in ["", "At the wall", "In front", "Left cut", "Right cut"] {
                ui.weak(name);
            }
            ui.end_row();
            for (piece, name) in bar.pieces.iter().zip(names) {
                ui.strong(name);
                ui.label(millimeters(piece.back()));
                ui.label(millimeters(piece.front()));
                for cut in piece.cuts {
                    ui.label(match cut.is_straight() {
                        true => "straight".to_owned(),
                        false => degrees(cut.angle),
                    });
                }
                ui.end_row();
            }
        });
}
