// no console next to the app; debug builds keep it for the log
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    zooslick_desktop::run();
}
