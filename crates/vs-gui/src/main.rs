// Do not open a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    vs_gui::run(|_| Box::new(vs_core::sample::SampleService::new()))
}
