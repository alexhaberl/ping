//! App: owns the engine handle and the view state.

use crate::semantics;

/// The application state of the GUI.
#[derive(Default)]
pub struct App {}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            // The app shell replaces this view. It shows the registry for a visual check.
            semantics::gallery(ui);
        });
    }
}
