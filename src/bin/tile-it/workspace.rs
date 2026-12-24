//! A floor plan being edited, with the history of its edits.

use eframe::egui;
use history_tree::History;
use serde::{Deserialize, Serialize};
use tile_it::{FloorPlan, Rotation};

use crate::canvas::Canvas;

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
}

/// Largest gap between the flooring and the edges that can be asked for, in
/// millimeters.
const MAX_DEFAULT_INSET: f64 = 100.0;

/// A surface given in square millimeters, as square meters.
fn square_meters(surface: f64) -> String {
    format!("{:.2} m²", surface / 1e6)
}

#[derive(Default)]
pub struct Workspace {
    tab: Section,
    /// The plan as it is being edited, ahead of the history during a gesture.
    plan: FloorPlan,
    history: History<FloorPlan>,
    canvas: Canvas,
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
        self.plan.outline.rotate(rotation);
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
                    // A value being typed is not one yet.
                    let gap = egui::DragValue::new(&mut self.plan.default_inset)
                        .range(0.0..=MAX_DEFAULT_INSET)
                        .speed(0.1)
                        .max_decimals(1)
                        .suffix(" mm")
                        .update_while_editing(false);
                    ui.add(gap);
                });
            }
            Section::Tiling => {
                ui.weak("Nothing to set yet.");
            }
        }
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

        let default_inset = self.plan.default_inset;
        match self.tab {
            Section::RoomShape => self.canvas.ui(ui, &mut self.plan.outline, default_inset),
            Section::Tiling => self.canvas.show(ui, &self.plan.outline, default_inset),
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
        turned.outline.rotate(Rotation::Clockwise);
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
