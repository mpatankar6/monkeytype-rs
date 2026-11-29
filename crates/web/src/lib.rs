//! Browser front end for the Monkeytype port.

mod about;
mod alerts;
mod account;
mod account_page;
mod account_settings;
mod app;
mod badges;
mod banners;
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
mod xp_bar;
mod the_rest;
mod confetti;
mod monkey;
mod quotes_ui;
mod challenges;
mod overlays;
mod monkey_power;
mod last_result;
mod loading_page;

use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::App);
}
mod tts;
