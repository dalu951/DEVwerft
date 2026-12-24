// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Unter Windows startet die App abgeschottete Agenten über sich selbst (ADR-0090).
    #[cfg(windows)]
    devwerft_core::sandbox::play_role();
    // Solange es keinen zweiten Thread gibt: Neue Werkzeuge gelten ohne Neustart (ADR-0104).
    if let Some(home) = std::env::home_dir() {
        devwerft_core::toolbox::activate(&home);
    }
    devwerft_lib::run()
}
