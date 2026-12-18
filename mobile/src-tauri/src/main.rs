// Startpunkt für Desktop-Builds (Entwicklung und Tests). Auf dem Handy startet
// `devwerft_mobile_lib::run` über den Mobile-Einstiegspunkt.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    devwerft_mobile_lib::run()
}
