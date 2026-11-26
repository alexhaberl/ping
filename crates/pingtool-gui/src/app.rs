//! App: owns the engine handle and the view state.

/// The application state of the GUI.
#[derive(Default)]
pub struct App {}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.label("No hosts.");
        });
    }
}
