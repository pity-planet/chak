//! The same app in a desktop window, for development and tests. Phones start at `run` in the library.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    operating_layer_remote::run();
}
