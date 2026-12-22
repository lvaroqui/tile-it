//! A floor plan being edited, with the history of its edits.

use eframe::egui;
use history_tree::History;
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

#[derive(Default)]
pub struct Workspace {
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
            plan,
            history,
            canvas: Canvas::default(),
        }
    }

    pub fn plan(&self) -> &FloorPlan {
        &self.plan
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

        self.canvas.ui(ui, &mut self.plan.outline);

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
    fn saving_marks_the_plan_as_unmodified() {
        let mut tested = workspace();
        drag_an_edge(&mut tested, 40.0);
        tested.state_mut().workspace.mark_saved();
        assert!(!tested.state().workspace.is_modified());
        press_shortcut(&mut tested, UNDO);
        assert!(tested.state().workspace.is_modified());
    }
}
