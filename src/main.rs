use std::path::PathBuf;

use eframe::egui;
use tile_it::FloorPlan;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1024.0, 768.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Tile It",
        options,
        Box::new(|_cc| Ok(Box::new(App::default()))),
    )
}

#[derive(Default)]
struct App {
    plan: FloorPlan,
    /// File the plan was last saved to or loaded from.
    path: Option<PathBuf>,
    /// Outcome of the last file operation, shown in the status bar.
    status: String,
}

impl App {
    fn file_dialog() -> rfd::FileDialog {
        rfd::FileDialog::new().add_filter("Floor plan", &["json"])
    }

    fn new_plan(&mut self) {
        self.plan = FloorPlan::dummy();
        self.path = None;
        self.status.clear();
    }

    fn open(&mut self) {
        let Some(path) = Self::file_dialog().pick_file() else {
            return;
        };
        match FloorPlan::load(&path) {
            Ok(plan) => {
                self.plan = plan;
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
        match self.plan.save(&path) {
            Ok(()) => {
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
            ui.separator();
            ui.label("Description:");
            ui.text_edit_singleline(&mut self.plan.description);
        });
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            match &self.path {
                Some(path) => ui.label(path.display().to_string()),
                None => ui.weak("Unsaved"),
            };
            if !self.status.is_empty() {
                ui.separator();
                ui.label(&self.status);
            }
        });
    }

    fn canvas(&self, ui: &mut egui::Ui) {
        let (rect, _response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        ui.painter_at(rect).text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            &self.plan.description,
            egui::FontId::proportional(24.0),
            ui.visuals().text_color(),
        );
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("menu_bar").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::bottom("status_bar").show(ui, |ui| self.status_bar(ui));
        egui::CentralPanel::default().show(ui, |ui| self.canvas(ui));
    }
}
