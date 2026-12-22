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
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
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
        self.plan = FloorPlan::dummy();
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

    /// Draw the outline of the room, scaled to fit the canvas.
    fn canvas(&self, ui: &mut egui::Ui) {
        const MARGIN: f32 = 32.0;

        let (canvas, _response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        let corners: Vec<egui::Pos2> = (self.plan.outline.corners.iter())
            .map(|corner| egui::pos2(corner.position.x as f32, corner.position.y as f32))
            .collect();
        if corners.is_empty() {
            return;
        }

        let bounds = egui::Rect::from_points(&corners);
        let available = (canvas.size() - egui::Vec2::splat(2.0 * MARGIN)).max(egui::Vec2::ZERO);
        let scale = (available.x / bounds.width()).min(available.y / bounds.height());
        // A single corner has no extent to fit.
        let scale = if scale.is_finite() { scale } else { 1.0 };
        let on_canvas: Vec<egui::Pos2> = (corners.iter())
            .map(|&corner| canvas.center() + (corner - bounds.center()) * scale)
            .collect();

        let painter = ui.painter_at(canvas);
        let color = ui.visuals().text_color();
        for &corner in &on_canvas {
            painter.circle_filled(corner, 4.0, color);
        }
        painter.add(egui::Shape::closed_line(on_canvas, (2.0, color)));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("menu_bar").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::bottom("status_bar").show(ui, |ui| self.status_bar(ui));
        egui::CentralPanel::default().show(ui, |ui| self.canvas(ui));
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, LAST_PROJECT_KEY, &self.path);
    }
}
