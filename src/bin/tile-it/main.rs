mod canvas;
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
}

/// Key of the path of the last project in the eframe storage.
const LAST_PROJECT_KEY: &str = "last_project";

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
        app
    }

    fn file_dialog() -> rfd::FileDialog {
        rfd::FileDialog::new().add_filter("Floor plan", &["json"])
    }

    fn new_plan(&mut self) {
        self.workspace = Workspace::new(FloorPlan::dummy(), false);
        self.path = None;
        self.status.clear();
    }

    fn open(&mut self) {
        if let Some(path) = Self::file_dialog().pick_file() {
            self.load_from(path);
        }
    }

    fn load_from(&mut self, path: PathBuf) {
        match FloorPlan::load(&path) {
            Ok(plan) => {
                self.workspace = Workspace::new(plan, true);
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
                if ui.button("New").clicked() {
                    self.new_plan();
                }
                if ui.button("Open…").clicked() {
                    self.open();
                }
                if ui.button("Save").clicked() {
                    self.save();
                }
                if ui.button("Save As…").clicked() {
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
        });
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            match &self.path {
                Some(path) => ui.label(path.display().to_string()),
                None => ui.weak("Unsaved"),
            };
            if self.path.is_some() && self.workspace.is_modified() {
                ui.weak("(modified)");
            }
            if !self.status.is_empty() {
                ui.separator();
                ui.label(&self.status);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(
                    "Drag a corner or an edge to move it · Shift+click an edge to add a corner · \
                     Double-click to lock · Right-click for more",
                );
            });
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("menu_bar").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::bottom("status_bar").show(ui, |ui| self.status_bar(ui));
        egui::CentralPanel::no_frame().show(ui, |ui| self.workspace.ui(ui));
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, LAST_PROJECT_KEY, &self.path);
    }
}
