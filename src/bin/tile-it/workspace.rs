//! A floor plan being edited, with the history of its edits.

use std::ops::RangeInclusive;

use eframe::egui;
use history_tree::History;
use serde::{Deserialize, Serialize};
use tile_it::{
    FloorPlan, JointCut, Layout, Pattern, PlinthJoints, PlinthPiece, PlinthSettings, Plinths,
    Rotation, Tiling,
};

use crate::canvas::Canvas;
use crate::cut_list;
use crate::plinth_list;

pub const UNDO: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z);
pub const REDO: egui::KeyboardShortcut = egui::KeyboardShortcut::new(
    egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
    egui::Key::Z,
);
/// The other usual shortcut to redo.
const REDO_WITH_Y: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Y);

/// A part of the work on a plan, each with its section of the side panel.
#[derive(Default, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Section {
    /// The outline of the room, which the canvas edits.
    #[default]
    RoomShape,
    /// The tiling of the floor, over an outline that is only shown.
    Tiling,
    /// The tiles to cut, beside the floor.
    CutList,
    /// The plinths along the walls, and the bars to cut them out of.
    Plinths,
}

/// Width of the lists of what to cut, until they are resized.
const CUT_LIST_WIDTH: f32 = 440.0;

/// Largest gap between the flooring and the edges that can be asked for, in
/// millimeters.
const MAX_DEFAULT_INSET: f64 = 100.0;

/// Width of the names of the settings of the tiling, for the fields of all
/// their groups to line up.
const TILING_NAMES_WIDTH: f32 = 72.0;

/// A surface given in square millimeters, as square meters.
fn square_meters(surface: f64) -> String {
    format!("{:.2} m²", surface / 1e6)
}

/// A field for a length in millimeters.
fn millimeters(value: &mut f64, range: RangeInclusive<f64>, speed: f64) -> egui::DragValue<'_> {
    // A value being typed is not one yet.
    egui::DragValue::new(value)
        .range(range)
        .speed(speed)
        .max_decimals(1)
        .suffix(" mm")
        .update_while_editing(false)
}

/// What is computed from a plan, and takes too long to be at each frame.
trait Computed {
    fn of(plan: &FloorPlan) -> Self;
}

impl Computed for Layout {
    fn of(plan: &FloorPlan) -> Self {
        plan.layout()
    }
}

impl Computed for Plinths {
    fn of(plan: &FloorPlan) -> Self {
        plan.plinths()
    }
}

/// What was computed from the plan, kept as long as it does not change.
#[derive(Default)]
struct Cache<T>(Option<(FloorPlan, T)>);

impl<T: Computed> Cache<T> {
    fn of(&mut self, plan: &FloorPlan) -> &T {
        self.0.take_if(|(from, _)| from != plan);
        let (_, computed) = (self.0).get_or_insert_with(|| (plan.clone(), T::of(plan)));
        computed
    }
}

#[derive(Default)]
pub struct Workspace {
    tab: Section,
    /// The plan as it is being edited, ahead of the history during a gesture.
    plan: FloorPlan,
    history: History<FloorPlan>,
    canvas: Canvas,
    layout: Cache<Layout>,
    plinths: Cache<Plinths>,
}

impl Workspace {
    /// Start editing a plan, from an empty history.
    ///
    /// `saved`: whether the plan is the content of a file.
    pub fn new(plan: FloorPlan, saved: bool) -> Self {
        let mut history = History::new(plan.clone());
        if saved {
            history.mark_saved();
        }
        Self {
            tab: Section::default(),
            plan,
            history,
            canvas: Canvas::default(),
            layout: Cache::default(),
            plinths: Cache::default(),
        }
    }

    pub fn plan(&self) -> &FloorPlan {
        &self.plan
    }

    /// The section unfolded in the side panel.
    pub fn section(&self) -> Section {
        self.tab
    }

    /// Unfold a section of the side panel.
    pub fn open_section(&mut self, section: Section) {
        self.tab = section;
    }

    pub fn zoom_to_fit(&mut self) {
        self.canvas.zoom_to_fit();
    }

    /// Tell that the plan as it is was saved.
    pub fn mark_saved(&mut self) {
        self.history.record(self.plan.clone());
        self.history.mark_saved();
    }

    /// Whether the plan differs from what was last saved.
    pub fn is_modified(&self) -> bool {
        !self.history.is_saved() || &self.plan != self.history.current()
    }

    /// Turn the whole plan, as one step of the history.
    pub fn rotate(&mut self, rotation: Rotation) {
        self.canvas.cancel();
        self.plan.rotate(rotation);
        self.history.record(self.plan.clone());
        // A room turned by a quarter may not fit the view it fitted.
        self.canvas.zoom_to_fit();
    }

    /// Whether closing the plan would lose work: it differs from what was
    /// saved, and for a plan never saved, something was done on it.
    pub fn has_unsaved_work(&self) -> bool {
        let never_saved_nor_edited = self.history.len() == 1 && !self.history.is_saved();
        self.is_modified() && !never_saved_nor_edited
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn undo(&mut self) {
        if let Some(plan) = self.history.undo() {
            self.plan = plan.clone();
            // What was being done was on the plan that is gone.
            self.canvas.cancel();
        }
    }

    pub fn redo(&mut self) {
        if let Some(plan) = self.history.redo() {
            self.plan = plan.clone();
            self.canvas.cancel();
        }
    }

    /// Show the surfaces of the plan, then a section for each part of the
    /// work: the one unfolded is the one the canvas is on.
    pub fn side_panel(&mut self, ui: &mut egui::Ui) {
        let flooring: f64 = self.plan.floor().iter().map(|region| region.area()).sum();
        egui::Grid::new("surfaces").num_columns(2).show(ui, |ui| {
            ui.label("Room");
            ui.label(square_meters(self.plan.outline.area()));
            ui.end_row();
            ui.label("Flooring");
            ui.label(square_meters(flooring));
            ui.end_row();
        });
        ui.separator();

        for (tab, title) in [
            (Section::RoomShape, "Room shape"),
            (Section::Tiling, "Tiling"),
            (Section::CutList, "Cut list"),
            (Section::Plinths, "Plinths"),
        ] {
            let unfolded = self.tab == tab;
            let header = egui::Button::new(egui::RichText::new(title).strong())
                .selected(unfolded)
                .frame_when_inactive(true);
            if ui.add_sized([ui.available_width(), 0.0], header).clicked() {
                self.tab = tab;
            }
            // Folds and unfolds over a few frames.
            let id = ui.make_persistent_id(("section", title));
            let mut folding = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                id,
                unfolded,
            );
            folding.set_open(self.tab == tab);
            folding.show_body_unindented(ui, |ui| {
                ui.add_space(4.0);
                self.section_ui(ui, tab);
                ui.add_space(8.0);
            });
        }
    }

    /// What a section sets.
    fn section_ui(&mut self, ui: &mut egui::Ui, tab: Section) {
        match tab {
            Section::RoomShape => {
                ui.horizontal(|ui| {
                    ui.label("Default gap")
                        .on_hover_text("Left between the flooring and the edges without their own");
                    ui.add(millimeters(
                        &mut self.plan.default_inset,
                        0.0..=MAX_DEFAULT_INSET,
                        0.1,
                    ));
                });
            }
            Section::Tiling => self.tiling_ui(ui),
            Section::CutList => {
                let layout = self.layout.of(&self.plan);
                let pieces: usize = layout.cut.iter().map(|cut| cut.pieces.len()).sum();
                egui::Grid::new("cut list").num_columns(2).show(ui, |ui| {
                    for (name, count) in [
                        ("Tiles to cut", layout.cut.len()),
                        ("Pieces", pieces),
                        ("Tiles left whole", layout.whole_count()),
                    ] {
                        ui.label(name);
                        ui.label(count.to_string());
                        ui.end_row();
                    }
                });
                ui.add_space(4.0);
                ui.weak("Point at a tile of the list to see where its pieces go.");
            }
            Section::Plinths => self.plinths_ui(ui),
        }
    }

    /// The settings of the tiling, and how many tiles it takes.
    fn tiling_ui(&mut self, ui: &mut egui::Ui) {
        let group = |name: &str| {
            egui::Grid::new(name)
                .num_columns(2)
                .min_col_width(TILING_NAMES_WIDTH)
        };
        let tiling = &mut self.plan.tiling;
        group("tiling").show(ui, |ui| {
            let mut row = |name: &str, help: &str, field: egui::DragValue<'_>| {
                let name = ui.label(name).on_hover_text(help);
                ui.add(field).labelled_by(name.id);
                ui.end_row();
            };
            row(
                "Tile length",
                "Side of the tiles along the rows",
                millimeters(&mut tiling.tile.length, Tiling::SIDE_RANGE, 1.0),
            );
            row(
                "Tile width",
                "Side of the tiles across the rows",
                millimeters(&mut tiling.tile.width, Tiling::SIDE_RANGE, 1.0),
            );
            row(
                "Joint",
                "Left between the tiles, but not along the edges",
                millimeters(&mut tiling.joint, Tiling::JOINT_RANGE, 0.1),
            );
            row(
                "Saw width",
                "Lost between two pieces cut out of the same tile",
                millimeters(&mut tiling.saw, Tiling::SAW_RANGE, 0.1),
            );
            row(
                "Angle",
                "Direction of the rows, clockwise from the horizontal",
                egui::DragValue::new(&mut tiling.angle)
                    .range(Tiling::ANGLE_RANGE)
                    .speed(0.5)
                    .max_decimals(1)
                    .suffix("°")
                    .update_while_editing(false),
            );
            let (length_cut_range, width_cut_range) =
                (tiling.length_cut_range(), tiling.width_cut_range());
            row(
                "Length cut",
                "Cut off the length of the first tile, moving all the rows along. \
                 The offcuts pattern only follows it on the first row, and chooses \
                 by itself at 0",
                millimeters(&mut tiling.length_cut, length_cut_range, 1.0),
            );
            row(
                "Width cut",
                "Cut off the width of the first row, moving all the others along",
                millimeters(&mut tiling.width_cut, width_cut_range, 1.0),
            );
        });
        ui.separator();

        let pattern = &mut tiling.pattern;
        group("pattern").show(ui, |ui| {
            let label = ui.label("Pattern");
            let name = |pattern: Pattern| match pattern {
                Pattern::Grid => "Grid",
                Pattern::Offset => "Offset",
                Pattern::Offcuts => "Offcuts",
            };
            egui::ComboBox::from_id_salt("pattern")
                .selected_text(name(pattern.selected))
                .show_ui(ui, |ui| {
                    for choice in [Pattern::Grid, Pattern::Offset, Pattern::Offcuts] {
                        ui.selectable_value(&mut pattern.selected, choice, name(choice));
                    }
                })
                .response
                .labelled_by(label.id);
            ui.end_row();
            match pattern.selected {
                Pattern::Grid => {}
                Pattern::Offset => {
                    let name = (ui.label("Row shift"))
                        .on_hover_text("From a row to the next, relative to a tile and its joint");
                    let field = egui::DragValue::new(&mut pattern.offset.shift)
                        .range(0.0..=100.0)
                        .speed(0.5)
                        .max_decimals(1)
                        .suffix(" %")
                        .update_while_editing(false);
                    ui.add(field).labelled_by(name.id);
                    ui.end_row();
                }
                Pattern::Offcuts => {
                    let targets = &mut pattern.offcuts;
                    for (name, help, target) in [
                        (
                            "Min length",
                            "Aimed for at both ends of each row, along the longest side",
                            &mut targets.min_length,
                        ),
                        (
                            "Min spacing",
                            "Aimed for between the joints of a row and those of the previous one",
                            &mut targets.min_spacing,
                        ),
                    ] {
                        let name = ui.label(name).on_hover_text(help);
                        let field = millimeters(target, 0.0..=*Tiling::SIDE_RANGE.end(), 1.0);
                        ui.add(field).labelled_by(name.id);
                        ui.end_row();
                    }
                }
            }
        });
        ui.separator();

        let layout = self.layout.of(&self.plan);
        group("tiles").show(ui, |ui| {
            ui.strong("Total needed");
            ui.horizontal(|ui| {
                ui.strong(layout.needed.to_string());
                let surface = layout.needed as f64 * self.plan.tiling.tile.area();
                ui.label(format!("({})", square_meters(surface)));
            });
            ui.end_row();
            for (name, count) in [
                ("Whole tiles", layout.whole_count()),
                ("Cut tiles", layout.cut_count()),
            ] {
                ui.label(name);
                ui.label(count.to_string());
                ui.end_row();
            }
        });
    }

    /// The settings of the plinths, and how many bars they take.
    fn plinths_ui(&mut self, ui: &mut egui::Ui) {
        let group = |name: &str| {
            egui::Grid::new(name)
                .num_columns(2)
                .min_col_width(TILING_NAMES_WIDTH)
        };
        let settings = &mut self.plan.plinths;
        group("plinths").show(ui, |ui| {
            let row = |ui: &mut egui::Ui, name: &str, help: &str, field: egui::DragValue<'_>| {
                let name = ui.label(name).on_hover_text(help);
                ui.add(field).labelled_by(name.id);
                ui.end_row();
            };
            row(
                ui,
                "Bar length",
                "Length of the plinths as they are sold",
                millimeters(&mut settings.length, PlinthSettings::LENGTH_RANGE, 1.0),
            );
            row(
                ui,
                "Thickness",
                "How far they come from the wall, for the mitres in the corners",
                millimeters(
                    &mut settings.thickness,
                    PlinthSettings::THICKNESS_RANGE,
                    0.1,
                ),
            );
            row(
                ui,
                "Saw width",
                "Lost between two pieces cut out of the same bar",
                millimeters(&mut settings.saw, PlinthSettings::SAW_RANGE, 0.1),
            );
            let label = (ui.label("Joints")).on_hover_text(
                "Where to join the plinths of a wall longer than a bar. \
                 The fewest bars may take more joints, when this saves one",
            );
            let name = |joints: PlinthJoints| match joints {
                PlinthJoints::FewestBars => "Fewest bars",
                PlinthJoints::WholeFirst => "Whole bars first",
                PlinthJoints::Equal => "Equal pieces",
            };
            egui::ComboBox::from_id_salt("joints")
                .selected_text(name(settings.joints))
                .show_ui(ui, |ui| {
                    for choice in [
                        PlinthJoints::FewestBars,
                        PlinthJoints::WholeFirst,
                        PlinthJoints::Equal,
                    ] {
                        ui.selectable_value(&mut settings.joints, choice, name(choice));
                    }
                })
                .response
                .labelled_by(label.id);
            ui.end_row();
            let label = (ui.label("Joint cut")).on_hover_text(
                "How to cut the pieces where they meet along a wall. \
                 At 45°, the left one goes over the other, which hides the wall \
                 if they move apart",
            );
            let name = |cut: JointCut| match cut {
                JointCut::Overlapping => "45°",
                JointCut::Straight => "Straight",
            };
            egui::ComboBox::from_id_salt("joint_cut")
                .selected_text(name(settings.joint_cut))
                .show_ui(ui, |ui| {
                    for choice in [JointCut::Overlapping, JointCut::Straight] {
                        ui.selectable_value(&mut settings.joint_cut, choice, name(choice));
                    }
                })
                .response
                .labelled_by(label.id);
            ui.end_row();
            // Equal pieces are never short.
            if settings.joints != PlinthJoints::Equal {
                row(
                    ui,
                    "Min length",
                    "Of the pieces of a wall longer than a bar",
                    millimeters(
                        &mut settings.min_length,
                        0.0..=*PlinthSettings::LENGTH_RANGE.end(),
                        1.0,
                    ),
                );
            }
        });
        ui.separator();

        let plinths = self.plinths.of(&self.plan);
        let pieces = || plinths.bars.iter().flat_map(|bar| &bar.pieces);
        let along: f64 = pieces().map(PlinthPiece::back).sum();
        group("bars").show(ui, |ui| {
            ui.strong("Bars needed");
            ui.strong(plinths.bars.len().to_string());
            ui.end_row();
            ui.label("Pieces");
            ui.label(pieces().count().to_string());
            ui.end_row();
            ui.label("Walls");
            ui.label(format!("{:.2} m", along / 1000.0));
            ui.end_row();
        });
        ui.add_space(4.0);
        ui.weak("The menu of an edge, in the room shape, tells if it has a plinth.");
    }

    /// Show the canvas, and undo or redo on their shortcuts.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        // A gesture is not interrupted, and a text being typed has its own
        // undo.
        let pointer_down = ui.input(|input| input.pointer.any_down());
        if !pointer_down && !ui.ctx().text_edit_focused() {
            // Redo first: its shortcut is the one of undo with shift added.
            let redo = ui.input_mut(|input| {
                input.consume_shortcut(&REDO) || input.consume_shortcut(&REDO_WITH_Y)
            });
            if redo {
                self.redo();
            } else if ui.input_mut(|input| input.consume_shortcut(&UNDO)) {
                self.undo();
            }
        }

        match self.tab {
            Section::RoomShape => {
                let default_inset = self.plan.default_inset;
                self.canvas.ui(ui, &mut self.plan.outline, default_inset);
            }
            Section::Tiling => {
                let layout = self.layout.of(&self.plan);
                self.canvas.show(ui, &self.plan, layout, None);
            }
            Section::CutList => {
                let layout = self.layout.of(&self.plan);
                let list = egui::Panel::left("cut_list")
                    .default_size(CUT_LIST_WIDTH)
                    .show(ui, |ui| cut_list::show(ui, self.plan.tiling.tile, layout));
                let listed = list.inner.map(|index| &layout.cut[index]);
                egui::CentralPanel::no_frame()
                    .show(ui, |ui| self.canvas.show(ui, &self.plan, layout, listed));
            }
            Section::Plinths => {
                let plinths = self.plinths.of(&self.plan);
                let list = egui::Panel::left("plinth_list")
                    .default_size(CUT_LIST_WIDTH)
                    .show(ui, |ui| plinth_list::show(ui, &self.plan.plinths, plinths));
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    (self.canvas).show_plinths(ui, &self.plan, plinths, list.inner);
                });
            }
        }

        // A drag changes the plan on each frame but is undone as a whole: the
        // plan is recorded once the pointer is released.
        if !ui.input(|input| input.pointer.any_down()) {
            self.history.record(self.plan.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    use super::*;
    use crate::testing::*;

    /// A workspace on the dummy floor plan, and where it is on screen.
    struct State {
        workspace: Workspace,
        rect: egui::Rect,
    }

    type Tested = Harness<'static, State>;

    fn workspace() -> Tested {
        let state = State {
            workspace: Workspace::new(FloorPlan::dummy(), true),
            rect: egui::Rect::NOTHING,
        };
        harness(state, |ui, state| {
            state.rect = ui.available_rect_before_wrap();
            state.workspace.ui(ui);
        })
    }

    fn plan(tested: &Tested) -> &FloorPlan {
        tested.state().workspace.plan()
    }

    fn steps(tested: &Tested) -> usize {
        tested.state().workspace.history.len() - 1
    }

    /// Offset the wall at the bottom of the notch of the dummy room.
    fn drag_an_edge(tested: &mut Tested, by: f32) {
        let state = tested.state();
        let from =
            (state.workspace.canvas).point_on_edge(&state.workspace.plan.outline, state.rect, 2);
        drag(tested, from, from + egui::vec2(0.0, by));
    }

    /// Lock the length of the wall at the bottom of the dummy room.
    fn lock_a_length(tested: &mut Tested, length: &str) {
        let at = tested.state().workspace.canvas.edge_label_on_screen(4);
        double_click(tested, at);
        type_text(tested, length);
        press_key(tested, egui::Key::Enter);
    }

    #[test]
    fn nothing_is_recorded_while_nothing_is_done() {
        let mut tested = workspace();
        tested.run_steps(10);
        assert_eq!(steps(&tested), 0);
        assert!(!tested.state().workspace.is_modified());
    }

    #[test]
    fn a_drag_is_a_single_step() {
        let mut tested = workspace();
        let before = plan(&tested).clone();
        drag_an_edge(&mut tested, 40.0);
        tested.run_steps(10);
        assert_ne!(plan(&tested), &before);
        assert_eq!(steps(&tested), 1);
        assert!(tested.state().workspace.is_modified());
    }

    #[test]
    fn locking_a_value_is_a_single_step() {
        let mut tested = workspace();
        lock_a_length(&mut tested, "2000");
        tested.run_steps(10);
        assert_eq!(plan(&tested).outline.corners[4].edge.length, Some(2000.0));
        assert_eq!(steps(&tested), 1);
    }

    #[test]
    fn the_shortcuts_undo_and_redo() {
        let mut tested = workspace();
        let before = plan(&tested).clone();
        drag_an_edge(&mut tested, 40.0);
        let after = plan(&tested).clone();

        press_shortcut(&mut tested, UNDO);
        assert_eq!(plan(&tested), &before);
        assert!(!tested.state().workspace.is_modified());

        press_shortcut(&mut tested, REDO);
        assert_eq!(plan(&tested), &after);
        press_shortcut(&mut tested, UNDO);
        press_shortcut(&mut tested, REDO_WITH_Y);
        assert_eq!(plan(&tested), &after);

        // Walking the history records nothing.
        tested.run_steps(10);
        assert_eq!(steps(&tested), 1);
    }

    #[test]
    fn an_edit_after_an_undo_keeps_what_was_undone() {
        let mut tested = workspace();
        drag_an_edge(&mut tested, 40.0);
        let undone = plan(&tested).clone();
        press_shortcut(&mut tested, UNDO);
        lock_a_length(&mut tested, "2000");

        let history = &tested.state().workspace.history;
        assert_eq!(history.len(), 3);
        let branches = history.children(history.root());
        assert_eq!(branches.len(), 2);
        assert_eq!(history.state(branches[0]), &undone);
    }

    #[test]
    fn the_shortcuts_are_left_to_a_text_being_typed() {
        let mut tested = workspace();
        drag_an_edge(&mut tested, 40.0);
        let after = plan(&tested).clone();

        let at = tested.state().workspace.canvas.edge_label_on_screen(4);
        double_click(&mut tested, at);
        press_shortcut(&mut tested, UNDO);
        assert_eq!(plan(&tested), &after);
    }

    #[test]
    fn undoing_closes_the_pin_editor() {
        let mut tested = workspace();
        lock_a_length(&mut tested, "2000");
        press_shortcut(&mut tested, UNDO);
        assert_eq!(plan(&tested), &FloorPlan::dummy());
        assert!(tested.query_by_label("Lock length").is_none());
    }

    #[test]
    fn rotating_is_a_single_step() {
        let mut tested = workspace();
        tested.state_mut().workspace.rotate(Rotation::Clockwise);
        tested.run();
        let mut turned = FloorPlan::dummy();
        turned.rotate(Rotation::Clockwise);
        assert_eq!(plan(&tested), &turned);
        assert_eq!(steps(&tested), 1);

        press_shortcut(&mut tested, UNDO);
        assert_eq!(plan(&tested), &FloorPlan::dummy());
    }

    #[test]
    fn the_tiling_tab_shows_the_plan_without_editing_it() {
        let mut tested = workspace();
        tested.state_mut().workspace.tab = Section::Tiling;
        tested.run();
        drag_an_edge(&mut tested, 40.0);
        lock_a_length(&mut tested, "2000");
        assert_eq!(plan(&tested), &FloorPlan::dummy());
        assert_eq!(steps(&tested), 0);
        assert!(tested.query_by_label("Lock length").is_none());
    }

    /// The workspace with its side panel, on the tiling.
    fn tiling_tab() -> Tested {
        let mut workspace = Workspace::new(FloorPlan::dummy(), true);
        workspace.open_section(Section::Tiling);
        let state = State {
            workspace,
            rect: egui::Rect::NOTHING,
        };
        harness(state, |ui, state| {
            egui::Panel::left("side_panel").show(ui, |ui| state.workspace.side_panel(ui));
            egui::CentralPanel::no_frame().show(ui, |ui| {
                state.rect = ui.available_rect_before_wrap();
                state.workspace.ui(ui);
            });
        })
    }

    #[test]
    fn pointing_at_a_cut_tells_what_shares_its_tile() {
        let mut tested = tiling_tab();
        choose_pattern(&mut tested, "Offset");
        // Leaves some pieces alone in their tile.
        (tested.state_mut().workspace.plan.tiling.pattern.offset).shift = 30.0;
        tested.run();
        let state = tested.state_mut();
        let layout = state.workspace.layout.of(&state.workspace.plan);
        let at = |region: &tile_it::Region| {
            let middle = region.place_for(1.0, 1.0, 0.0).unwrap();
            (state.workspace.canvas).point_on_screen(middle, state.rect)
        };
        let cut = |is_shared: bool| {
            let mut cut = layout.cut.iter();
            cut.find(|cut| (cut.pieces.len() > 1) == is_shared).unwrap()
        };
        let names = crate::canvas::piece_names(cut(true)).join(", ");
        let shared = at(layout.region(&cut(true).pieces[1]));
        let alone = at(layout.region(&cut(false).pieces[0]));
        let whole = layout.tiles.iter().find(|tile| !tile.is_cut).unwrap();
        let whole = at(&whole.pieces[0]);

        for (pos, is_shared, is_alone) in [
            (shared, true, false),
            (alone, false, true),
            (whole, false, false),
        ] {
            tested.event(egui::Event::PointerMoved(pos));
            tested.run_steps(60);
            let shown = |text: &str| tested.query_by_label_contains(text).is_some();
            assert_eq!(shown(&format!("same tile: {names}")), is_shared);
            assert_eq!(shown("its own tile"), is_alone);
        }
    }

    #[test]
    fn the_cut_list_goes_through_all_the_tiles_to_cut() {
        let mut tested = tiling_tab();
        choose_pattern(&mut tested, "Offset");
        choose(&mut tested, "Cut list");
        tested.run_steps(20);
        let workspace = &mut tested.state_mut().workspace;
        assert_eq!(workspace.section(), Section::CutList);
        let layout = workspace.layout.of(&workspace.plan);
        let first = cut_list::title(&layout.cut[0]);
        let last = cut_list::title(layout.cut.last().unwrap());
        assert!(tested.query_by_label(&first).is_some());
        assert!(tested.query_by_label(&last).is_none());

        let over_the_list = tested.get_by_label(&first).rect().center();
        tested.event(egui::Event::PointerMoved(over_the_list));
        for _ in 0..20 {
            tested.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -1000.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            });
            tested.run_steps(10);
        }
        assert!(tested.query_by_label(&last).is_some());
        // Nothing of the plan changed.
        assert_eq!(steps(&tested), 1);
    }

    #[test]
    fn the_plinths_are_listed_and_told_about_on_the_plan() {
        let mut tested = tiling_tab();
        choose(&mut tested, "Plinths");
        tested.run_steps(20);
        let state = tested.state_mut();
        assert_eq!(state.workspace.section(), Section::Plinths);
        let plinths = state.workspace.plinths.of(&state.workspace.plan);
        let titles: Vec<String> = plinths.bars.iter().map(plinth_list::title).collect();
        let piece = plinths.bars[0].pieces[0];
        let middle = piece.start + (piece.end - piece.start) * 0.5;
        let count = |tested: &Tested, title: &str| tested.query_all_by_label(title).count();
        assert_eq!(count(&tested, &titles[0]), 1);

        // The canvas is beside the list.
        let list = tested.get_by_label(&titles[0]).rect();
        let state = tested.state();
        let canvas = state.rect.with_min_x(state.rect.left() + CUT_LIST_WIDTH);
        assert!(canvas.left() > list.right());
        let at = state.workspace.canvas.point_on_screen(middle, canvas);
        tested.event(egui::Event::PointerMoved(at));
        tested.run_steps(60);
        assert_eq!(count(&tested, &titles[0]), 2);
        assert_eq!(steps(&tested), 0);

        // From close, up to the front of the plinth.
        for _ in 0..12 {
            tested.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 60.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            });
            tested.run_steps(5);
        }
        let state = tested.state();
        let on_screen = |across: f64| {
            let point = middle + piece.inward * across;
            state.workspace.canvas.point_on_screen(point, canvas)
        };
        let (front, beyond) = (on_screen(14.0), on_screen(30.0));
        // Further from the wall than what makes up for a thin plinth.
        assert!(front.distance(on_screen(0.0)) > 15.0);
        for (at, expected) in [(front, 2), (beyond, 1)] {
            tested.event(egui::Event::PointerMoved(at));
            tested.run_steps(60);
            assert_eq!(count(&tested, &titles[0]), expected);
        }
    }

    fn choose_pattern(tested: &mut Tested, name: &str) {
        let pattern = (tested.get_by_role(egui::accesskit::Role::ComboBox)).rect();
        click(tested, pattern.center(), egui::PointerButton::Primary);
        tested.run();
        let entry = (tested.get_by_role_and_label(egui::accesskit::Role::Button, name)).rect();
        click(tested, entry.center(), egui::PointerButton::Primary);
        tested.run_steps(10);
    }

    #[test]
    fn choosing_a_pattern_is_a_single_step_and_shows_its_settings() {
        let mut tested = tiling_tab();
        assert!(tested.query_by_label("Row shift").is_none());
        choose_pattern(&mut tested, "Offset");
        assert_eq!(plan(&tested).tiling.pattern.selected, Pattern::Offset);
        assert_eq!(steps(&tested), 1);
        assert!(tested.query_all_by_label("Row shift").count() > 0);

        press_shortcut(&mut tested, UNDO);
        assert_eq!(plan(&tested), &FloorPlan::dummy());
    }

    #[test]
    fn a_pattern_keeps_its_settings_while_another_is_selected() {
        let mut tested = tiling_tab();
        choose_pattern(&mut tested, "Offset");
        (tested.state_mut().workspace.plan.tiling.pattern.offset).shift = 30.0;
        tested.run();
        let before = plan(&tested).clone();
        choose_pattern(&mut tested, "Grid");
        assert_eq!(plan(&tested).tiling.pattern.selected, Pattern::Grid);
        choose_pattern(&mut tested, "Offset");
        assert_eq!(plan(&tested), &before);
    }

    #[test]
    fn the_tiles_are_laid_again_when_the_plan_changes() {
        let mut tested = tiling_tab();
        let count = |tested: &mut Tested| {
            let workspace = &mut tested.state_mut().workspace;
            workspace.layout.of(&workspace.plan).tiles.len()
        };
        let before = count(&mut tested);
        tested.state_mut().workspace.plan.tiling.tile.width = 100.0;
        tested.run();
        assert!(count(&mut tested) > before);
        press_shortcut(&mut tested, UNDO);
        assert_eq!(count(&mut tested), before);
    }

    #[test]
    fn a_plan_has_unsaved_work_once_edited_and_until_saved() {
        let mut tested = workspace();
        assert!(!tested.state().workspace.has_unsaved_work());
        drag_an_edge(&mut tested, 40.0);
        assert!(tested.state().workspace.has_unsaved_work());
        tested.state_mut().workspace.mark_saved();
        assert!(!tested.state().workspace.has_unsaved_work());
        press_shortcut(&mut tested, UNDO);
        assert!(tested.state().workspace.has_unsaved_work());
    }

    #[test]
    fn saving_marks_the_plan_as_unmodified() {
        let mut tested = workspace();
        drag_an_edge(&mut tested, 40.0);
        tested.state_mut().workspace.mark_saved();
        assert!(!tested.state().workspace.is_modified());
        press_shortcut(&mut tested, UNDO);
        assert!(tested.state().workspace.is_modified());
    }
}
