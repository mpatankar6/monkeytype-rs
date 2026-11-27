//! Browser front end for the Monkeytype port.

mod about;
mod alerts;
mod account;
mod account_page;
mod account_settings;
mod app;
mod badges;
mod commandline;
mod connections;
mod controller;
mod custom_theme;
mod friends;
mod keymap;
mod leaderboards;
mod modals;
mod profile;
mod screenshot;
mod settings;
mod simple_modal;
mod slim_select;
mod sound;
mod tags;
mod theme;
mod version_history;
mod view_model;

use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::App);
}
