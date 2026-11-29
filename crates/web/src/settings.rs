#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! The settings page: port of `components/pages/settings/SettingsPage.tsx`,
//! `QuickNav.tsx`, `SettingsSearch.tsx`, `SearchableAutoSetting.tsx` and
//! `components/common/Setting.tsx`, with upstream's order and layout.

use leptos::{ev, prelude::*};
use serde_json::{Map, Value};

use std::sync::Arc;

use crate::{
    slim_select::{slim_select, SsData, SsOption},
    commandline::{self, key_meta, Action},
    controller,
    view_model::Ui,
};

thread_local! {
    static LANGUAGE_OPTIONS: Arc<SsData> = Arc::new(SsData::Groups({
        let groups: Vec<(String, Vec<String>)> =
            serde_json::from_str(include_str!("language_groups.json")).unwrap_or_default();
        groups.into_iter().map(|(g, l)| (g, l.iter().map(|l| SsOption::underscored(l)).collect())).collect()
    }));
    static LAYOUT_OPTIONS: Arc<SsData> =
        Arc::new(SsData::Flat(commandline::LAYOUTS.iter().map(|l| SsOption::underscored(l)).collect()));
    static KEYMAP_LAYOUT_OPTIONS: Arc<SsData> = Arc::new(SsData::Flat(
        std::iter::once(SsOption { text: "emulator sync".into(), value: "overrideSync".into() })
            .chain(commandline::LAYOUTS.iter().map(|l| SsOption::underscored(l)))
            .collect(),
    ));
    static THEME_OPTIONS: Arc<SsData> =
        Arc::new(SsData::Flat(commandline::THEME_NAMES.iter().map(|t| SsOption::underscored(t)).collect()));
}

// built once, like upstream's module-level option arrays
fn language_options() -> Arc<SsData> { LANGUAGE_OPTIONS.with(Arc::clone) }
fn layout_options() -> Arc<SsData> { LAYOUT_OPTIONS.with(Arc::clone) }
fn theme_options() -> Arc<SsData> { THEME_OPTIONS.with(Arc::clone) }
fn keymap_layout_options() -> Arc<SsData> { KEYMAP_LAYOUT_OPTIONS.with(Arc::clone) }

fn meta_str(key: &str, field: &str) -> Option<String> {
    commandline::META.get(key)?.get(field)?.as_str().map(String::from)
}

fn title_of(key: &str) -> String {
    key_meta(key).and_then(|m| m.display).unwrap_or_else(|| key.to_string())
}

fn icon_of(key: &str) -> String {
    meta_str(key, "fa").unwrap_or_else(|| "fa-cog".into())
}

fn description_of(key: &str) -> String {
    meta_str(key, "description").unwrap_or_default()
}

/// `<Fa icon=.. />`.
fn fa(icon: &str) -> impl IntoView + use<> {
    let class = format!("{icon} fas");
    view! { <i class=class></i> }
}

/// `linkToSetting`: the settings page url that highlights `key`.
fn link_to_setting(origin: &str, key: &str) -> String {
    format!("{origin}/settings?highlight={}", engine::strings::encode_uri_component(key))
}

/// The `?highlight=` param of a settings url's search.
fn highlight_param(search: &str) -> Option<String> {
    search.trim_start_matches('?').split('&').find_map(|p| {
        let (k, v) = p.split_once('=')?;
        (k == "highlight" && !v.is_empty())
            .then(|| engine::strings::decode_uri_component(v))
    })
}

/// `DeepLinkButton`: show the setting's link in the url (no history entry)
/// and copy it.
fn copy_setting_link(ui: Ui, key: &str) {
    let Some(w) = web_sys::window() else { return };
    let origin = w.location().origin().unwrap_or_default();
    let link = link_to_setting(&origin, key);
    if let Ok(history) = w.history() {
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&link));
    }
    let promise = w.navigator().clipboard().write_text(&link);
    leptos::task::spawn_local(async move {
        match wasm_bindgen_futures::JsFuture::from(promise).await {
            Ok(_) => ui.notify_success("Link copied to clipboard".into()),
            Err(_) => ui.notify_error("Failed to copy to clipboard".into()),
        }
    });
}

/// The deep linked setting: after the page fades in, scroll it to the
/// middle and flash its ring.
fn highlight_linked_setting() {
    let Some(w) = web_sys::window() else { return };
    let Some(key) = highlight_param(&w.location().search().unwrap_or_default()) else { return };
    let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
        let selector = format!("[data-setting-key=\"{}\"]", key.replace(['"', '\\'], ""));
        if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.query_selector(&selector).ok().flatten()) {
            let opts = web_sys::ScrollIntoViewOptions::new();
            opts.set_block(web_sys::ScrollLogicalPosition::Center);
            el.scroll_into_view_with_scroll_into_view_options(&opts);
            let _ = el.class_list().add_1("settings-highlight");
        }
    });
    use wasm_bindgen::JsCast;
    let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 250);
}

/// Upstream's setting row (`Setting.tsx`): title with icon, then description
/// and inputs side by side, then optional full-width inputs.
#[allow(clippy::too_many_arguments)]
fn setting_row(
    key: String,
    title: String,
    icon: String,
    description: AnyView,
    inputs: Option<AnyView>,
    full_width: Option<AnyView>,
    search: RwSignal<String>,
    haystack: String,
) -> impl IntoView {
    let has_inputs = inputs.is_some();
    let link_key = key.clone();
    let visible = move || {
        let q = search.get().to_lowercase();
        q.trim().is_empty() || q.split_whitespace().all(|w| haystack.contains(w))
    };
    view! {
        <div class="setting" class:hidden=move || !visible() data-setting-key=key>
            <div class="settingTitleRow">
                <h3 class="settingTitle">{fa(&icon)}<span>{title}</span></h3>
                <button type="button" class="textButton deepLink" aria-label="Copy link to this setting"
                    on:click=move |_| {
                        if let Some(ui) = crate::controller::ui() {
                            copy_setting_link(ui, &link_key);
                        }
                    }>
                    <i class="fa-link fas fa-fw"></i>
                </button>
            </div>
            <div class="settingGrid" class:noInputs=!has_inputs>
                <div class="settingDescription">{description}</div>
                {inputs.map(|i| view! { <div class="settingInputs">{i}</div> })}
            </div>
            {full_width}
        </div>
    }
}

#[component]
pub fn SettingsPage() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    highlight_linked_setting();
    let built = Memo::new(move |_| commandline::build(&ui.config.get()));
    let search = RwSignal::new(String::new());
    let searching = move || !search.get().trim().is_empty();

    // option buttons for a config key (`SearchableAutoSetting` options grid)
    // `show_hidden`: the custom setting components show options the metadata hides
    let options_grid_with = move |key: &'static str, wide: bool, show_hidden: bool| -> AnyView {
        view! {
            <div class="optionsGrid" class:wide=wide>
                {move || {
                    let (_, groups) = built.get();
                    let config = ui.config.get();
                    let hidden: Vec<String> = if show_hidden { Vec::new() } else { commandline::META
                        .get(key)
                        .and_then(|m| m.get("hiddenOptions"))
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default() };
                    groups
                        .iter()
                        .find(|g| g.config_key.as_deref() == Some(key))
                        .map(|g| {
                            g.list
                                .iter()
                                .filter(|c| match &c.action {
                                    Action::Set { value, .. } => !hidden.contains(&value.as_str().map(String::from).unwrap_or_else(|| value.to_string())),
                                    Action::ToggleFunbox(_) => true,
                                    _ => false,
                                })
                                .cloned()
                                .map(|cmd| {
                                    let active = commandline::is_active(&cmd, &config);
                                    let label = if key == "blindMode" && cmd.display == "on" { "\u{2002}".to_string() } else { cmd.display.clone() };
                                    view! {
                                        <button class="button" class:active=active on:click=move |_| match cmd.action.clone() {
                                            Action::Set { key, value } => controller::apply_setting(&key, &value),
                                            Action::ToggleFunbox(n) => controller::toggle_funbox(n),
                                            _ => {}
                                        }>{label}</button>
                                    }
                                })
                                .collect_view()
                        })
                }}
            </div>
        }
        .into_any()
    };
    let options_grid = move |key: &'static str, wide: bool| -> AnyView { options_grid_with(key, wide, false) };

    // number input (`SearchableAutoSetting` for numbers)
    let number_input = move |key: &'static str| -> AnyView {
        let placeholder = title_of(key);
        view! {
            <input class="input" type="number" step="any" placeholder=placeholder
                prop:value=move || commandline::current_value_string(&ui.config.get(), key)
                on:change=(move |e: ev::Event| {
                    let v = event_target_value(&e);
                    let v = if v.trim().is_empty() {
                        // resetToDefaultIfEmptyOnBlur
                        commandline::current_value_string(&engine::config::Config::default(), key)
                    } else { v };
                    match commandline::parse_input(key, &v, &ui.config.get_untracked()) {
                        Ok(value) => controller::apply_setting(key, &value),
                        Err(msg) => ui.notify(msg),
                    }
                })/>
        }
        .into_any()
    };

    let haystack_for = |key: &str| format!("{} {}", title_of(key), description_of(key)).to_lowercase();

    // a plain SearchableAutoSetting
    let auto = move |key: &'static str, wide: bool| -> AnyView {
        let is_number = serde_json::to_value(ui.config.get_untracked())
            .ok()
            .and_then(|j| j.get(key).cloned())
            .is_some_and(|v| v.is_number());
        let desc = view! { {description_of(key)} }.into_any();
        let (inputs, full) = if is_number {
            (Some(number_input(key)), None)
        } else if wide {
            (None, Some(options_grid(key, true)))
        } else {
            (Some(options_grid(key, false)), None)
        };
        setting_row(key.into(), title_of(key), icon_of(key), desc, inputs, full, search, haystack_for(key)).into_any()
    };

    // options plus a custom-value input (MinSpeed, MinAcc, MinBurst, PaceCaret)
    // buttons for every schema value of a key (the custom components list all of them)
    let schema_buttons = move |key: &'static str| -> AnyView {
        // PaceCaret.tsx: grid-cols-[repeat(auto-fit,minmax(6rem,1fr))]
        let pace = key == "paceCaret";
        view! {
            <div class="optionsGrid" class:paceGrid=pace class:bgSizeGrid=(key == "customBackgroundSize")>
                {move || {
                    let current = serde_json::to_value(ui.config.get()).ok().and_then(|j| j.get(key).cloned()).unwrap_or(Value::Null);
                    commandline::schema_options(key, &current).unwrap_or_default().into_iter().map(|value| {
                        let active = value == current;
                        let label = match &value {
                            Value::String(s) => commandline::META
                                .get(key)
                                .and_then(|m| m.get("options"))
                                .and_then(|o| o.get(s.as_str()))
                                .and_then(|l| l.as_str())
                                .map(String::from)
                                .unwrap_or_else(|| s.replace('_', " ")),
                            v => v.to_string(),
                        };
                        view! {
                            <button class="button" class:active=active on:click=move |_| controller::apply_setting(key, &value)>{label}</button>
                        }
                    }).collect_view()
                }}
            </div>
        }
        .into_any()
    };

    // MinSpeed.tsx / MinAcc.tsx / MinBurst.tsx: the value input, then the mode buttons
    let with_custom = move |setting_key: &'static str, title: &'static str, key: &'static str, custom_key: &'static str| -> AnyView {
        let desc = view! { {description_of(key)} }.into_any();
        let inputs = view! {
            <div class="customValueGroup">
                {number_input(custom_key)}
                {schema_buttons(key)}
            </div>
        }
        .into_any();
        setting_row(setting_key.into(), title.into(), icon_of(key), desc, Some(inputs), None, search, haystack_for(key)).into_any()
    };

    // Funbox.tsx: every funbox, mirror/upside down styled, incompatible ones disabled
    let funbox_row = move || -> AnyView {
        let grid = view! {
            <div class="optionsGrid wide">
                {engine::funbox::list::get_list().iter().map(|fb| {
                    let name = fb.name;
                    let style = match name {
                        "mirror" => "transform: scaleX(-1);",
                        "upside_down" => "transform: rotate(180deg); z-index: 2;",
                        _ => "",
                    };
                    let text = if name == "underscore_spaces" { name.to_string() } else { name.replace('_', " ") };
                    let active = move || ui.config.with(|c| c.funbox.iter().any(|f| f == name));
                    let disabled = move || {
                        !active() && !ui.config.with(|c| engine::funbox::validation::check_compatibility(&c.funbox, Some(name)))
                    };
                    view! {
                        <div style=style>
                            <button class="button fullWidth" class:active=active disabled=disabled title=fb.description
                                on:click=move |_| controller::toggle_funbox(Some(name.to_string()))>{text}</button>
                        </div>
                    }
                }).collect_view()}
            </div>
        }
        .into_any();
        let desc = view! { {description_of("funbox")} }.into_any();
        setting_row("funbox".into(), "funbox".into(), icon_of("funbox"), desc, None, Some(grid), search, haystack_for("funbox")).into_any()
    };

    // CustomLayoutfluid.tsx / CustomPolyglot.tsx: a multi SlimSelect
    let tag_select_row = move |key: &'static str, title: &'static str, data: Arc<SsData>| -> AnyView {
        let selected = move || -> Vec<String> {
            serde_json::to_value(ui.config.get()).ok().and_then(|j| j.get(key).cloned()).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
        };
        let on_change = move |list: Vec<String>| controller::apply_setting(key, &serde_json::json!(list));
        let inputs = slim_select(data, true, 2, selected, on_change);
        let desc = view! { {description_of(key)} }.into_any();
        setting_row(key.into(), title.into(), icon_of(key), desc, Some(inputs), None, search, haystack_for(key)).into_any()
    };

    // Language.tsx / Layout.tsx / KeymapLayout.tsx: a single SlimSelect
    let slim_row = move |key: &'static str, data: Arc<SsData>| -> AnyView {
        let selected = move || vec![commandline::current_value_string(&ui.config.get(), key)];
        let on_change = move |v: Vec<String>| {
            if let Some(v) = v.into_iter().next() {
                controller::apply_setting(key, &Value::String(v));
            }
        };
        let inputs = slim_select(data, false, 0, selected, on_change);
        let desc = view! { {description_of(key)} }.into_any();
        setting_row(key.into(), title_of(key), icon_of(key), desc, Some(inputs), None, search, haystack_for(key)).into_any()
    };

    // AutoSwitchTheme.tsx: off/on, then light and dark theme selects
    let auto_switch_row = move || -> AnyView {
        let theme_select = move |key: &'static str| {
            let selected = move || vec![commandline::current_value_string(&ui.config.get(), key)];
            let on_change = move |v: Vec<String>| {
                if let Some(v) = v.into_iter().next() {
                    controller::apply_setting(key, &Value::String(v));
                }
            };
            slim_select(theme_options(), false, 0, selected, on_change)
        };
        let inputs = view! {
            <div class="optionsGrid">
                <button class="button" class:active=move || !ui.config.with(|c| c.auto_switch_theme)
                    on:click=move |_| controller::apply_setting("autoSwitchTheme", &Value::Bool(false))>"off"</button>
                <button class="button" class:active=move || ui.config.with(|c| c.auto_switch_theme)
                    on:click=move |_| controller::apply_setting("autoSwitchTheme", &Value::Bool(true))>"on"</button>
            </div>
        }
        .into_any();
        let full = view! {
            <div class="autoSwitchThemes" class:hidden=move || !ui.config.with(|c| c.auto_switch_theme)>
                <div class="themePick"><div>"light"</div>{theme_select("themeLight")}</div>
                <div class="themePick"><div>"dark"</div>{theme_select("themeDark")}</div>
            </div>
        }
        .into_any();
        let desc = view! { {description_of("autoSwitchTheme")} }.into_any();
        setting_row("autoSwitchTheme".into(), title_of("autoSwitchTheme"), icon_of("autoSwitchTheme"), desc, Some(inputs), Some(full), search, haystack_for("autoSwitchTheme"))
            .into_any()
    };

    // ImportExport.tsx
    let import_export_row = move || -> AnyView {
        let inputs = view! {
            <div class="optionsGrid twoCols">
                <button class="button" on:click=move |_| controller::import_config()>"import"</button>
                <button class="button" on:click=move |_| controller::export_config()>"export"</button>
            </div>
        }
        .into_any();
        let desc = view! { "Import or export the settings as JSON." }.into_any();
        setting_row("importExport".into(), "import/export settings".into(), "fa-file-import".into(), desc, Some(inputs), None, search, "import/export settings import or export the settings as json.".into())
            .into_any()
    };

    // SoundVolume.tsx: a Slider (0..1, step 0.1, value shown with toFixed(1))
    let sound_volume_row = move || -> AnyView {
        let inputs = view! {
            <div class="slider">
                <div class="sliderValue">{move || engine::js::to_fixed(ui.config.with(|c| c.sound_volume), 1)}</div>
                <input type="range" min="0" max="1" step="0.1"
                    prop:value=move || ui.config.with(|c| c.sound_volume).to_string()
                    on:change=(move |e: ev::Event| {
                        if let Ok(v) = event_target_value(&e).parse::<f64>() {
                            if v != ui.config.with_untracked(|c| c.sound_volume) {
                                controller::apply_setting("soundVolume", &serde_json::json!(v));
                                controller::preview_click_sound();
                            }
                        }
                    })/>
            </div>
        }
        .into_any();
        let desc = view! { {description_of("soundVolume")} }.into_any();
        setting_row("soundVolume".into(), "sound volume".into(), icon_of("soundVolume"), desc, Some(inputs), None, search, haystack_for("soundVolume"))
            .into_any()
    };


    // KeymapSize.tsx
    let keymap_size_row = move || -> AnyView {
        let inputs = view! {
            <div class="slider">
                <div class="sliderValue">{move || engine::js::to_fixed(ui.config.with(|c| c.keymap_size), 1)}</div>
                <input type="range" min="0.5" max="3.5" step="0.1"
                    prop:value=move || ui.config.with(|c| c.keymap_size).to_string()
                    on:change=(move |e: ev::Event| {
                        if let Ok(v) = event_target_value(&e).parse::<f64>()
                            && v != ui.config.with_untracked(|c| c.keymap_size)
                        {
                            controller::apply_setting("keymapSize", &serde_json::json!(v));
                        }
                    })/>
            </div>
        }
        .into_any();
        let desc = view! { {description_of("keymapSize")} }.into_any();
        setting_row("keymapSize".into(), "keymap size".into(), icon_of("keymapSize"), desc, Some(inputs), None, search, haystack_for("keymapSize"))
            .into_any()
    };

    // SettingsPage.tsx: <Show when={keymapMode !== "off"}>
    let keymap_rows = move || -> AnyView {
        let rows = vec![
            slim_row("keymapLayout", keymap_layout_options()),
            auto("keymapStyle", true),
            auto("keymapLegendStyle", true),
            auto("keymapKeys", true),
            keymap_size_row(),
        ];
        view! {
            <div class="contents" class:hidden=move || ui.config.with(|c| c.keymap_mode == engine::config::KeymapMode::Off)>{rows}</div>
        }
        .into_any()
    };

    let themes: Map<String, Value> =
        serde_json::from_str(include_str!("../../../web/static/themes.json")).unwrap_or_default();

    // Theme.tsx: presets sorted by background lightness, favorites first
    let theme_row = move || -> AnyView {
        let themes = themes.clone();
        let mut sorted: Vec<(String, Value)> = themes.into_iter().collect();
        // sortedThemes: stable sort by hexToHSL(bg).lgt, descending
        sorted.sort_by(|a, b| {
            let l = |v: &Value| hex_lightness(v.get("bg").and_then(Value::as_str).unwrap_or("#000"));
            l(&b.1).partial_cmp(&l(&a.1)).unwrap_or(std::cmp::Ordering::Equal)
        });
        let button = move |name: String, colors: Value| {
            let get = |c: &str| colors.get(c).and_then(Value::as_str).unwrap_or("#000").to_string();
            let style = format!("--bg: {}; --main: {}; --sub: {}; --text: {};", get("bg"), get("main"), get("sub"), get("text"));
            let bubble_style = format!(
                "--bubble-bg: {}; --bubble-main: {}; --bubble-sub: {}; --bubble-text: {};",
                get("bg"), get("main"), get("sub"), get("text")
            );
            let (n_active, n_fav, n_click, n_star) = (name.clone(), name.clone(), name.clone(), name.clone());
            let is_fav = move || ui.config.with(|c| c.fav_themes.contains(&n_fav));
            let fav_class = {
                let is_fav = is_fav.clone();
                move || if is_fav() { "fas fa-star fa-fw" } else { "far fa-star fa-fw" }
            };
            view! {
                <button type="button" class="themeButton" style=style
                    class:active=move || ui.config.with(|c| c.theme == n_active)
                    on:click=move |_| if ui.config.with_untracked(|c| c.theme != n_click) {
                        controller::apply_setting("theme", &Value::String(n_click.clone()))
                    }>
                    <div class="favStar" class:isFav=is_fav on:click=move |e| {
                        e.stop_propagation();
                        let mut favs = ui.config.with_untracked(|c| c.fav_themes.clone());
                        if favs.contains(&n_star) { favs.retain(|t| *t != n_star); } else { favs.push(n_star.clone()); }
                        controller::apply_setting("favThemes", &serde_json::json!(favs));
                    }><i class=fav_class></i></div>
                    <div>{name.replace('_', " ")}</div>
                    <div class="themeBubbles" style=bubble_style></div>
                </button>
            }
        };
        let presets = move || {
        let sorted = sorted.clone();
        let sorted_fav = sorted.clone();
        view! {
            <div class="themePresets">
                <Show when=move || ui.config.with(|c| !c.fav_themes.is_empty())>
                    {
                        let sorted_fav = sorted_fav.clone();
                        view! {
                            <div class="themes">
                                {move || {
                                    let favs = ui.config.with(|c| c.fav_themes.clone());
                                    sorted_fav.iter().filter(|(n, _)| favs.contains(n)).cloned().map(|(n, c)| button(n, c)).collect_view()
                                }}
                            </div>
                            <div class="themeSeparator"></div>
                        }
                    }
                </Show>
                <div class="themes">
                    {move || {
                        let favs = ui.config.with(|c| c.fav_themes.clone());
                        sorted.iter().filter(|(n, _)| !favs.contains(n)).cloned().map(|(n, c)| button(n, c)).collect_view()
                    }}
                </div>
            </div>
        }
        .into_any()
        };
        // AnimeSwitch: the presets or the custom theme editor
        let custom = Memo::new(move |_| ui.config.with(|c| c.custom_theme));
        let grid = view! {
            {move || if custom.get() { crate::custom_theme::customs() } else { presets() }}
        }
        .into_any();
        let tabs = view! {
            <div class="optionsGrid">
                <button class="button" class:active=move || !ui.config.with(|c| c.custom_theme)
                    on:click=move |_| controller::apply_setting("customTheme", &Value::Bool(false))>"preset"</button>
                <button class="button" class:active=move || ui.config.with(|c| c.custom_theme)
                    on:click=move |_| controller::apply_setting("customTheme", &Value::Bool(true))>"custom"</button>
            </div>
        }
        .into_any();
        let desc = view! { {description_of("theme")} }.into_any();
        setting_row("theme".into(), "theme".into(), icon_of("theme"), desc, Some(tabs), Some(grid), search, haystack_for("theme"))
            .into_any()
    };

    // CustomBackground.tsx
    let custom_background_row = move || -> AnyView {
        let has_local = move || ui.local_background.with(|f| f.is_some());
        let desc = view! {
            {description_of("customBackground")}
            <br/>
            <div class="note">"Note: The local image is stored in your browser's local storage and will not be uploaded to the server. This means that if you clear your browser's local storage or use a different browser, the local image will be lost."</div>
        }
        .into_any();
        let inputs = view! {
            <div class="fontFamilyInputs">
                {move || if has_local() {
                    view! {
                        <button class="button" on:click=move |_| controller::file_store(ui, controller::LOCAL_BACKGROUND_KEY, None)>
                            <i class="fa-trash fas"></i>"remove local background"
                        </button>
                    }.into_any()
                } else {
                    view! {
                        <input type="file" id="customBackgroundUploadSolid" accept="image/*" class="hidden"
                            on:change=move |e: ev::Event| {
                                use wasm_bindgen::JsCast;
                                if let Some(input) = e.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) {
                                    controller::file_upload(ui, controller::LOCAL_BACKGROUND_KEY, input);
                                }
                            }/>
                        <label for="customBackgroundUploadSolid" class="button fullWidth">
                            <i class="fa-file-import fas fa-fw"></i>"use local image"
                        </label>
                        <div class="separator"><div class="line"></div><div>"or"</div><div class="line"></div></div>
                        <input class="input" type="text" placeholder="image url"
                            prop:value=move || ui.config.with(|c| c.custom_background.clone())
                            on:change=(move |e: ev::Event| controller::apply_setting("customBackground", &Value::String(event_target_value(&e))))/>
                    }.into_any()
                }}
                {schema_buttons("customBackgroundSize")}
            </div>
        }
        .into_any();
        setting_row(
            "customBackground".into(),
            title_of("customBackground"),
            icon_of("customBackground"),
            desc,
            Some(inputs),
            None,
            search,
            haystack_for("customBackground"),
        )
        .into_any()
    };

    let background_filters_row = move || -> AnyView {
        let labels = [("blur", 0.0, 5.0, 0.1), ("brightness", 0.0, 2.0, 0.1), ("saturate", 0.0, 2.0, 0.1), ("opacity", 0.0, 1.0, 0.1)];
        let inputs = view! {
            <div class="filters">
                {labels.into_iter().enumerate().map(|(i, (label, min, max, step))| view! {
                    <div class="filter">
                        <div class="title">{label}</div>
                        <input type="range" min=min max=max step=step
                            prop:value=move || ui.config.with(|c| c.custom_background_filter[i]).to_string()
                            on:change=(move |e: ev::Event| {
                                if let Ok(v) = event_target_value(&e).parse::<f64>() {
                                    let mut f = ui.config.with_untracked(|c| c.custom_background_filter);
                                    f[i] = v;
                                    controller::apply_setting("customBackgroundFilter", &serde_json::json!(f));
                                }
                            })/>
                        <div class="value">{move || ui.config.with(|c| c.custom_background_filter[i]).to_string()}</div>
                    </div>
                }).collect_view()}
            </div>
        }
        .into_any();
        let desc = view! { {description_of("customBackgroundFilter")} }.into_any();
        let row = setting_row(
            "customBackgroundFilter".into(),
            title_of("customBackgroundFilter"),
            icon_of("customBackgroundFilter"),
            desc,
            Some(inputs),
            None,
            search,
            haystack_for("customBackgroundFilter"),
        );
        // shown only once a custom background is loaded
        view! { <div class:hidden=move || !ui.custom_background_loaded.get()>{row}</div> }.into_any()
    };

    // FontFamily.tsx
    let font_family_row = move || -> AnyView {
        // getOptions(ConfigSchema.shape.fontFamily)?.sort(): code unit order
        let mut options: Vec<String> = commandline::FONTS.iter().map(|(name, _)| name.clone()).collect();
        options.sort();
        let has_local = move || ui.local_font.with(|f| f.is_some());
        let is_custom = move || ui.config.with(|c| !commandline::FONTS.iter().any(|(n, _)| *n == c.font_family));
        let inputs = view! {
            <div class="fontFamilyInputs">
                {move || if has_local() {
                    view! {
                        <button class="button" on:click=move |_| controller::file_store(ui, controller::LOCAL_FONT_KEY, None)>
                            <i class="fa-trash fas"></i>"remove local font"
                        </button>
                    }.into_any()
                } else {
                    view! {
                        <input type="file" id="customFontUploadSolid" accept="font/woff,font/woff2,font/ttf,font/otf" class="hidden"
                            on:change=move |e: ev::Event| {
                                use wasm_bindgen::JsCast;
                                if let Some(input) = e.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) {
                                    controller::file_upload(ui, controller::LOCAL_FONT_KEY, input);
                                }
                            }/>
                        <label for="customFontUploadSolid" class="button fullWidth">
                            <i class="fa-file-import fas"></i>"use local font"
                        </label>
                        <div class="separator"><div class="line"></div><div>"or"</div><div class="line"></div></div>
                    }.into_any()
                }}
            </div>
        }
        .into_any();
        let grid = view! {
            <div class="optionsGrid wide" class:hidden=has_local>
                {options.into_iter().map(|option| {
                    let display = if option == "Comic_Sans_MS" { "Helvetica".to_string() } else { option.replace('_', " ") };
                    let family = if option == "Comic_Sans_MS" { "Comic Sans MS".to_string() } else { format!("{} Preview", option.replace('_', " ")) };
                    let o2 = option.clone();
                    view! {
                        <div style:font-family=family>
                            <button class="button fullWidth" class:active=move || ui.config.with(|c| c.font_family == o2)
                                on:click=move |_| {
                                    if ui.config.with_untracked(|c| c.font_family != option) {
                                        controller::apply_setting("fontFamily", &Value::String(option.clone()));
                                    }
                                }>{display}</button>
                        </div>
                    }
                }).collect_view()}
                <button class="button fullWidth" class:active=is_custom on:click=move |_| controller::custom_font_prompt(ui)>
                    {move || if is_custom() {
                        format!("custom ({})", ui.config.with(|c| c.font_family.replace('_', " ")))
                    } else {
                        "custom".to_string()
                    }}
                </button>
            </div>
        }
        .into_any();
        let desc = view! {
            {description_of("fontFamily")}
            <br/>
            <div class="note">"Note: Local fonts are not sent to the server and will not persist across devices."</div>
        }
        .into_any();
        setting_row("fontFamily".into(), title_of("fontFamily"), icon_of("fontFamily"), desc, Some(inputs), Some(grid), search, haystack_for("fontFamily"))
            .into_any()
    };

    let danger_row = move |key: &'static str, title: &'static str, icon: &'static str, desc: &'static str, label: &'static str, f: fn(Ui)| {
        let inputs = view! { <button class="button wideButton" on:click=move |_| f(ui)>{label}</button> }.into_any();
        let desc_view = view! { {desc} }.into_any();
        setting_row(key.into(), title.into(), icon.into(), desc_view, Some(inputs), None, search, format!("{title} {desc}").to_lowercase())
            .into_any()
    };

    // `<Show when={isAuthenticated()}>`: Tags.tsx and Presets.tsx
    let account = use_context::<crate::account::Account>().unwrap();
    let signed_in = move || account.user.with(Option::is_some);
    let account_row = move |key: &'static str, title: &'static str, icon: &'static str, desc: &'static str, inputs: fn() -> AnyView| {
        view! {
            <Show when=signed_in>
                {setting_row(key.into(), title.into(), icon.into(), view! { {desc} }.into_any(), Some(inputs()), None, search,
                    format!("{title} {desc}").to_lowercase())}
            </Show>
        }
        .into_any()
    };

    // SettingsPage.tsx: the reset settings SearchableSetting
    let reset_row = move || -> AnyView {
        let desc = view! {
            <div>
                "Resets settings to the default (but doesn't touch your tags and presets)."
                <br/>
                <div class="textError">"You can't undo this!"</div>
            </div>
        }
        .into_any();
        let inputs = view! {
            <button class="button danger fullWidth" on:click=move |_| {
                crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
                    title: "Are you sure?".into(),
                    text: None,
                    inputs: vec![],
                    button_text: "reset".into(),
                    live: None,
                    note_html: None,
                    check: None,
                    valid: None,
                    on_submit: std::sync::Arc::new(|_| controller::reset_settings()),
                });
            }>"reset settings"</button>
        }
        .into_any();
        setting_row("resetSettings".into(), "reset settings".into(), "fa-undo".into(), desc, Some(inputs), None, search,
            "reset settings resets settings to the default (but doesn't touch your tags and presets). you can't undo this!".into())
            .into_any()
    };

    // AccountSettingsNotice (shown above and below the sections)
    let notice_dismissed = RwSignal::new(
        web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .and_then(|s| s.get_item("accountSettingsMessageDismissed").ok().flatten())
            .is_some_and(|v| v == "true"),
    );
    let account_notice = move || {
        view! {
            <Show when=move || !notice_dismissed.get()>
                <div class="accountNotice" class:hidden=searching>
                    <i class="fa-user-cog fas"></i>
                    <div>"Account settings have moved. You can now access them by hovering over the account button in the top right corner, then clicking \"Account settings\"."</div>
                    <button class="button" on:click=move |_| {
                        notice_dismissed.set(true);
                        if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
                            let _ = s.set_item("accountSettingsMessageDismissed", "true");
                        }
                        controller::show_page(crate::view_model::Page::AccountSettings);
                    }>"go to account settings"</button>
                </div>
            </Show>
        }
    };

    let section = move |title: &'static str, id: &'static str, rows: Vec<AnyView>| {
        let open = RwSignal::new(true);
        view! {
            <div class="section" id=format!("group_{id}")>
                <button class="sectionTitle textButton" class:hidden=searching on:click=move |_| open.update(|o| *o = !*o)>
                    <i class="fas fa-chevron-down" class:collapsed=move || !open.get()></i>
                    {title}
                </button>
                <div class="sectionContent" class:hidden=move || !open.get() && !searching()>
                    {rows}
                    <div class="spacer" class:hidden=searching></div>
                </div>
            </div>
        }
    };

    let is_mac = web_sys::window().and_then(|w| w.navigator().user_agent().ok()).is_some_and(|ua| ua.contains("Mac"));

    view! {
        <div id="pageSettings" class="page pageSettings">
            <div class="quickNav" class:hidden=searching>
                {[("behavior", "behavior", "fa-tools"), ("input", "input", "fa-keyboard"), ("sound", "sound", "fa-volume-up"),
                  ("caret", "caret", "fa-i-cursor"), ("appearance", "appearance", "fa-palette"), ("theme", "theme", "fa-brush"),
                  ("hideElements", "hide elements", "fa-eye-slash"), ("dangerZone", "danger zone", "fa-exclamation-triangle")]
                    .into_iter().map(|(id, label, icon)| view! {
                        <a class="textButton" href=format!("#group_{id}")>{fa(icon)}{label}</a>
                    }).collect_view()}
            </div>
            <Show when=move || ui.config.with(|c| c.show_key_tips) && !searching()>
                <div class="tip">
                    "tip: You can also change all these settings quickly using the command line"
                    <br/>"( "
                    {move || (ui.config.with(|c| c.quick_restart != engine::config::QuickRestart::Esc)).then(|| view! { <kbd>"escape"</kbd>" or " })}
                    <kbd>{if is_mac { "shift + cmd + p" } else { "ctrl + shift + p" }}</kbd>" )"
                </div>
            </Show>
            {account_notice()}
            <div class="settingsSearch">
                <i class="fas fa-search"></i>
                <input type="text" placeholder="search settings"
                    prop:value=move || search.get()
                    on:input=(move |e: ev::Event| search.set(event_target_value(&e)))/>
            </div>
            <div class="sections" class:searching=searching>
                {section("behavior", "behavior", vec![
                    account_row("tags", "tags", "fa-tags",
                        "With tags, you can compare how fast you're typing in different situations. You can see your active tags above the test words. They will remain active until you deactivate them, or refresh the page.",
                        || crate::tags::tags_setting_inputs().into_any()),
                    account_row("presets", "presets", "fa-sliders-h",
                        "Create settings presets that can be applied with one click. Remember to edit your preset if you make any changes - they don't save on their own.",
                        || crate::tags::presets_setting_inputs().into_any()),
                    view! { <Show when=signed_in>{auto("resultSaving", false)}</Show> }.into_any(),
                    auto("difficulty", false), auto("quickRestart", false), auto("repeatQuotes", false), auto("blindMode", false),
                    auto("alwaysShowWordsHistory", false), auto("singleListCommandLine", false),
                    with_custom("minSpeed", "min speed", "minWpm", "minWpmCustomSpeed"),
                    with_custom("minAcc", "min accuracy", "minAcc", "minAccCustom"),
                    with_custom("minBurst", "min word burst", "minBurst", "minBurstCustomSpeed"), auto("britishEnglish", false),
                    slim_row("language", language_options()), funbox_row(),
                    tag_select_row("customLayoutfluid", "custom layoutfluid", layout_options()),
                    tag_select_row("customPolyglot", "polyglot languages", language_options()),
                ])}
                {section("input", "input", vec![
                    auto("freedomMode", false), auto("strictSpace", false), auto("oppositeShiftMode", false), auto("stopOnError", false),
                    auto("deleteOnError", false), auto("confidenceMode", false), auto("quickEnd", false), auto("indicateTypos", false),
                    auto("hideExtraLetters", false), auto("compositionDisplay", false), auto("lazyMode", false), slim_row("layout", layout_options()),
                    auto("codeUnindentOnBackspace", false),
                ])}
                {section("sound", "sound", vec![
                    sound_volume_row(), auto("playSoundOnClick", true), auto("playSoundOnError", true), auto("playTimeWarning", true),
                ])}
                {section("caret", "caret", vec![
                    auto("smoothCaret", false), auto("caretStyle", true), with_custom("paceCaret", "pace caret", "paceCaret", "paceCaretCustomSpeed"),
                    auto("repeatedPace", false), auto("paceCaretStyle", true),
                ])}
                {section("appearance", "appearance", vec![
                    auto("timerStyle", true), auto("liveSpeedStyle", false), auto("liveAccStyle", false), auto("liveBurstStyle", false),
                    auto("timerColor", false), auto("timerOpacity", false), auto("highlightMode", true), auto("typedEffect", false),
                    auto("tapeMode", false), auto("tapeMargin", false), auto("smoothLineScroll", false), auto("showAllLines", false),
                    auto("alwaysShowDecimalPlaces", false), auto("typingSpeedUnit", false), auto("startGraphsAtZero", false),
                    auto("maxLineWidth", false), auto("fontSize", false), font_family_row(), auto("keymapMode", false),
                    keymap_rows(),
                ])}
                {section("theme", "theme", vec![
                    auto("flipTestColors", false), auto("colorfulMode", false), custom_background_row(),
                    background_filters_row(), auto_switch_row(), auto("randomTheme", true), theme_row(),
                ])}
                {section("hide elements", "hideElements", vec![
                    auto("showKeyTips", false), auto("showOutOfFocusWarning", false), auto("capsLockWarning", false),
                    auto("showAverage", false),
                ])}
                {section("danger zone", "dangerZone", vec![
                    import_export_row(),
                    danger_row("cookies", "update cookie preferences", "fa-cookie-bite",
                        "If you changed your mind about which cookies you consent to, you can change your preferences here.",
                        "open", |ui| ui.notify("This port sets no cookies".into())),
                    danger_row("theRest", "the rest", "fa-sliders-h",
                        "Niche settings that only affect minor functionality. Most people will never need to touch these.",
                        "open", |_| crate::the_rest::show()),
                    reset_row(),
                ])}
            </div>
            {account_notice()}
        </div>
    }
}

/// `hexToHSL(hex).lgt` from `utils/colors.ts`: lightness in percent, rounded
/// with `+(l * 100).toFixed(1)`.
fn hex_lightness(hex: &str) -> f64 {
    let h = hex.trim_start_matches('#');
    let p = |s: &str| u8::from_str_radix(s, 16).unwrap_or(0) as f64;
    let (r, g, b) = match h.len() {
        3 | 4 => {
            let d = |i: usize| p(&h[i..i + 1].repeat(2));
            (d(0), d(1), d(2))
        }
        6 | 8 => (p(&h[0..2]), p(&h[2..4]), p(&h[4..6])),
        _ => (0.0, 0.0, 0.0),
    };
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let l = (r.max(g).max(b) + r.min(g).min(b)) / 2.0;
    engine::js::to_fixed(l * 100.0, 1).parse().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_links_round_trip() {
        let link = link_to_setting("https://monkeytype.com", "paceCaret");
        assert_eq!(link, "https://monkeytype.com/settings?highlight=paceCaret");
        assert_eq!(highlight_param("?highlight=paceCaret").as_deref(), Some("paceCaret"));
        assert_eq!(highlight_param("?a=1&highlight=custom%20x").as_deref(), Some("custom x"));
        assert_eq!(highlight_param("?highlight="), None);
        assert_eq!(highlight_param(""), None);
    }
}
