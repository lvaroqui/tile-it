mod canvas;
mod cut_list;
mod plinth_list;
#[cfg(test)]
mod testing;
mod workspace;

use std::path::PathBuf;

use eframe::egui;
use tile_it::{FloorPlan, Rotation};

use crate::workspace::{REDO, UNDO, Workspace};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1024.0, 768.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Tile It",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

#[derive(Default)]
struct App {
    workspace: Workspace,
    /// File the plan was last saved to or loaded from.
    path: Option<PathBuf>,
    /// Outcome of the last file operation, shown in the status bar.
    status: String,
    /// Whether the help on the controls is unfolded.
    help_open: bool,
    /// Whether the window was asked to close with work not saved, which is
    /// being asked about.
    quitting: bool,
    /// Whether the window may close with work not saved.
    quit_confirmed: bool,
}

const SAVE: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::S);
const SAVE_AS: egui::KeyboardShortcut = egui::KeyboardShortcut::new(
    egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
    egui::Key::S,
);

/// What the controls of the canvas are, by what they do.
fn controls(ctx: &egui::Context) -> Vec<(&'static str, String)> {
    let with = |modifiers: egui::Modifiers, gesture: &str| {
        format!("{}+{gesture}", ctx.format_modifiers(modifiers))
    };
    vec![
        ("Move a corner or a wall", "Drag it".to_owned()),
        (
            "Lock a length or an angle",
            "Double-click an edge or a corner".to_owned(),
        ),
        ("Select an edge", "Click it".to_owned()),
        (
            "Select one more or one less",
            with(egui::Modifiers::COMMAND, "Click"),
        ),
        (
            "Select the edges up to one",
            with(egui::Modifiers::SHIFT, "Click"),
        ),
        ("Add a corner", with(egui::Modifiers::ALT, "Click an edge")),
        (
            "Other actions",
            "Right-click an edge or a corner".to_owned(),
        ),
        ("Pan", "Drag the background".to_owned()),
        ("Zoom", "Scroll".to_owned()),
        ("Zoom to fit", "Double-click the background".to_owned()),
    ]
}

/// Key of the path of the last project in the eframe storage.
const LAST_PROJECT_KEY: &str = "last_project";
/// Key of the section of the side panel last unfolded in the eframe storage.
const SECTION_KEY: &str = "section";

impl App {
    /// Start on the project that was open when the app was last closed, if any.
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self::default();
        let last_project = (cc.storage)
            .and_then(|storage| eframe::get_value::<Option<PathBuf>>(storage, LAST_PROJECT_KEY))
            .flatten();
        if let Some(path) = last_project {
            app.load_from(path);
        }
        let section = (cc.storage).and_then(|storage| eframe::get_value(storage, SECTION_KEY));
        if let Some(section) = section {
            app.workspace.open_section(section);
        }
        app
    }

    fn file_dialog() -> rfd::FileDialog {
        rfd::FileDialog::new().add_filter("Floor plan", &["json"])
    }

    fn new_plan(&mut self) {
        self.replace_plan(FloorPlan::dummy(), false);
        self.path = None;
        self.status.clear();
    }

    /// Start on another plan, on the section the side panel is on.
    fn replace_plan(&mut self, plan: FloorPlan, saved: bool) {
        let section = self.workspace.section();
        self.workspace = Workspace::new(plan, saved);
        self.workspace.open_section(section);
    }

    fn open(&mut self) {
        if let Some(path) = Self::file_dialog().pick_file() {
            self.load_from(path);
        }
    }

    fn load_from(&mut self, path: PathBuf) {
        match FloorPlan::load(&path) {
            Ok(plan) => {
                self.replace_plan(plan, true);
                self.status = format!("Loaded {}", path.display());
                self.path = Some(path);
            }
            Err(err) => self.status = format!("Failed to load {}: {err}", path.display()),
        }
    }

    fn save(&mut self) {
        match self.path.clone() {
            Some(path) => self.save_to(path),
            None => self.save_as(),
        }
    }

    fn save_as(&mut self) {
        let dialog = Self::file_dialog().set_file_name("floor-plan.json");
        if let Some(path) = dialog.save_file() {
            self.save_to(path);
        }
    }

    fn save_to(&mut self, path: PathBuf) {
        match self.workspace.plan().save(&path) {
            Ok(()) => {
                self.workspace.mark_saved();
                self.status = format!("Saved {}", path.display());
                self.path = Some(path);
            }
            Err(err) => self.status = format!("Failed to save {}: {err}", path.display()),
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                let with = |ui: &egui::Ui, name: &str, shortcut| {
                    egui::Button::new(name).shortcut_text(ui.ctx().format_shortcut(shortcut))
                };
                if ui.button("New").clicked() {
                    self.new_plan();
                }
                if ui.button("Open…").clicked() {
                    self.open();
                }
                if ui.add(with(ui, "Save", &SAVE)).clicked() {
                    self.save();
                }
                if ui.add(with(ui, "Save As…", &SAVE_AS)).clicked() {
                    self.save_as();
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                let button = |ui: &mut egui::Ui, name: &str, shortcut, enabled| {
                    let shortcut = ui.ctx().format_shortcut(shortcut);
                    ui.add_enabled(enabled, egui::Button::new(name).shortcut_text(shortcut))
                        .clicked()
                };
                if button(ui, "Undo", &UNDO, self.workspace.can_undo()) {
                    self.workspace.undo();
                }
                if button(ui, "Redo", &REDO, self.workspace.can_redo()) {
                    self.workspace.redo();
                }
                ui.separator();
                ui.menu_button("Rotate", |ui| {
                    let rotations = [
                        ("90° Clockwise", Rotation::Clockwise),
                        ("90° Counterclockwise", Rotation::Counterclockwise),
                        ("180°", Rotation::Half),
                    ];
                    for (name, rotation) in rotations {
                        if ui.button(name).clicked() {
                            self.workspace.rotate(rotation);
                        }
                    }
                });
            });
            ui.menu_button("View", |ui| {
                if ui.button("Zoom to Fit").clicked() {
                    self.workspace.zoom_to_fit();
                }
            });
            ui.separator();
            // The file being edited, cut short when the window is narrow.
            ui.add(egui::Label::new(self.title()).truncate());
        });
    }

    /// The file being edited, with an asterisk when it has changes that are
    /// not saved.
    fn title(&self) -> egui::RichText {
        let modified = match self.workspace.is_modified() {
            true => " *",
            false => "",
        };
        match &self.path {
            Some(path) => egui::RichText::new(format!("{}{modified}", path.display())),
            None => egui::RichText::new(format!("Untitled{modified}")).weak(),
        }
    }

    /// The help on the controls, folded in a button at the top right of the
    /// canvas.
    fn help(&mut self, ui: &egui::Ui, canvas: egui::Rect) {
        let corner = canvas.right_top() + egui::vec2(-8.0, 8.0);
        let area = |name: &str, at: egui::Pos2| {
            egui::Area::new(ui.scope_id().with(name))
                .order(egui::Order::Middle)
                .pivot(egui::Align2::RIGHT_TOP)
                .fixed_pos(at)
        };
        let button = area("help button", corner).show(ui.ctx(), |ui| {
            // A button with a frame, to be seen over the canvas when folded.
            let button = egui::Button::new(" ? ").selected(self.help_open);
            if ui.add(button).on_hover_text("Controls").clicked() {
                self.help_open = !self.help_open;
            }
        });
        if !self.help_open {
            return;
        }
        let below = egui::pos2(corner.x, button.response.rect.bottom() + 4.0);
        area("help", below).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                egui::Grid::new("controls").num_columns(2).show(ui, |ui| {
                    for (action, gesture) in controls(ui.ctx()) {
                        ui.label(action);
                        ui.weak(gesture);
                        ui.end_row();
                    }
                });
            });
        });
    }

    /// Hold the window open when it is asked to close with work not saved,
    /// and ask what to do of that work.
    fn confirm_quit(&mut self, ui: &egui::Ui) {
        let close_requested = ui.input(|input| input.viewport().close_requested());
        if close_requested && !self.quit_confirmed && self.workspace.has_unsaved_work() {
            ui.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.quitting = true;
        }
        if !self.quitting {
            return;
        }
        let mut quit = false;
        let modal = egui::Modal::new(ui.scope_id().with("quit")).show(ui.ctx(), |ui| {
            ui.heading("Save the changes before quitting?");
            ui.label(match &self.path {
                Some(path) => format!("{} has changes that are not saved.", path.display()),
                None => "This plan was never saved.".to_owned(),
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    self.save();
                    // Not when saving failed, or its dialog was dismissed.
                    quit = !self.workspace.has_unsaved_work();
                    self.quitting = quit;
                }
                if ui.button("Quit without saving").clicked() {
                    quit = true;
                }
                if ui.button("Cancel").clicked() {
                    self.quitting = false;
                }
            });
        });
        if modal.should_close() {
            self.quitting = false;
        }
        if quit {
            self.quitting = false;
            self.quit_confirmed = true;
            ui.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// The outcome of the last file operation.
    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.add(egui::Label::new(&self.status).truncate());
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.confirm_quit(ui);
        // Save as first: its shortcut is the one of save with shift added.
        if ui.input_mut(|input| input.consume_shortcut(&SAVE_AS)) {
            self.save_as();
        } else if ui.input_mut(|input| input.consume_shortcut(&SAVE)) {
            self.save();
        }
        egui::Panel::top("menu_bar").show(ui, |ui| self.menu_bar(ui));
        if !self.status.is_empty() {
            egui::Panel::bottom("status_bar").show(ui, |ui| self.status_bar(ui));
        }
        egui::Panel::left("side_panel")
            .resizable(false)
            .show(ui, |ui| self.workspace.side_panel(ui));
        let canvas = egui::CentralPanel::no_frame().show(ui, |ui| {
            let canvas = ui.available_rect_before_wrap();
            self.workspace.ui(ui);
            canvas
        });
        self.help(ui, canvas.inner);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, LAST_PROJECT_KEY, &self.path);
        eframe::set_value(storage, SECTION_KEY, &self.workspace.section());
    }
}
