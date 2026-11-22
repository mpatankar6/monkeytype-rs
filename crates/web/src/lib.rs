//! Browser front end for the Monkeytype port.

mod about;
mod app;
mod commandline;
mod controller;
mod keymap;
mod modals;
mod screenshot;
mod settings;
mod simple_modal;
mod slim_select;
mod sound;
mod view_model;

use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::App);
}
