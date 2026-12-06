#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if !hostdeck_launcher_lib::maybe_run_update_helper() {
        hostdeck_launcher_lib::run();
    }
}
