//! The theme controller (`controllers/theme-controller.ts`, `states/theme.ts`):
//! the configured theme (a preset, the custom colors, or the auto switch
//! light/dark pair), random themes, command line previews, the footer's
//! theme indicator, and the user's saved custom themes.

use std::collections::HashMap;

use engine::config::{Config, RandomTheme};
use leptos::prelude::*;
use serde::Deserialize;
use serde_json::{json, Value};
use wasm_bindgen::JsCast;

use crate::view_model::Ui;

/// The ten colors, in `customThemeColors` order.
pub type Colors = [String; 10];

/// `ColorName`s in `customThemeColors` order.
pub const COLOR_NAMES: [&str; 10] =
    ["bg", "main", "caret", "sub", "subAlt", "text", "error", "errorExtra", "colorfulError", "colorfulErrorExtra"];

const CSS_VARS: [&str; 10] = [
    "--bg-color",
    "--main-color",
    "--caret-color",
    "--sub-color",
    "--sub-alt-color",
    "--text-color",
    "--error-color",
    "--error-extra-color",
    "--colorful-error-color",
    "--colorful-error-extra-color",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PresetColors {
    bg: String,
    caret: String,
    main: String,
    sub: String,
    sub_alt: String,
    text: String,
    error: String,
    error_extra: String,
    colorful_error: String,
    colorful_error_extra: String,
    #[serde(default)]
    has_css: bool,
}

thread_local! {
    static PRESETS: HashMap<String, PresetColors> =
        serde_json::from_str(include_str!("../../../web/static/themes.json")).unwrap_or_default();
}

/// A preset's colors.
pub fn preset_colors(name: &str) -> Option<Colors> {
    PRESETS.with(|p| {
        p.get(name).map(|t| {
            [
                t.bg.clone(),
                t.main.clone(),
                t.caret.clone(),
                t.sub.clone(),
                t.sub_alt.clone(),
                t.text.clone(),
                t.error.clone(),
                t.error_extra.clone(),
                t.colorful_error.clone(),
                t.colorful_error_extra.clone(),
            ]
        })
    })
}

fn preset_has_css(name: &str) -> bool {
    PRESETS.with(|p| p.get(name).is_some_and(|t| t.has_css))
}

fn preset_names() -> Vec<String> {
    PRESETS.with(|p| p.keys().cloned().collect())
}

/// `getTheme()`: the colors on the page and the theme they came from.
#[derive(Clone, PartialEq)]
pub struct Theme {
    pub name: String,
    pub colors: Colors,
}

#[derive(Clone, Copy)]
struct State {
    ui: Ui,
    theme: RwSignal<Theme>,
    /// `getRandomTheme()`: shown over the configured theme while set.
    random: RwSignal<Option<(String, Option<Colors>)>>,
    /// `prefers-color-scheme: dark`.
    dark: RwSignal<bool>,
}

thread_local! {
    static STATE: std::cell::Cell<Option<State>> = const { std::cell::Cell::new(None) };
    static RANDOM_LIST: std::cell::RefCell<(Vec<String>, usize)> = const { std::cell::RefCell::new((Vec::new(), 0)) };
    static PREVIEWING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// `randomize` turned the custom theme off: the configured theme effect
    /// that follows (deferred, unlike upstream's) keeps the random theme.
    static KEEP_RANDOM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn state() -> Option<State> {
    STATE.with(|s| s.get())
}

/// `getTheme()`.
pub fn current() -> Signal<Theme> {
    let s = state().expect("theme state");
    s.theme.into()
}

/// `updateThemeColor(key, color)`: the custom theme editor's live colors.
pub fn update_color(index: usize, color: String) {
    if let Some(s) = state() {
        s.theme.update(|t| t.colors[index] = color);
    }
}

/// `setTheme({...colors, name: "custom"})`.
pub fn set_colors(colors: Colors) {
    if let Some(s) = state() {
        s.theme.set(Theme { name: "custom".into(), colors });
    }
}

/// `convertCustomColorsToTheme`, tolerating a malformed list.
pub fn colors_from(value: &Value) -> Option<Colors> {
    let a = value.as_array()?;
    let v: Vec<String> = a.iter().filter_map(|c| c.as_str().map(String::from)).collect();
    v.try_into().ok()
}

fn prefers_dark() -> bool {
    web_sys::window()
        .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten())
        .is_some_and(|m| m.matches())
}

/// `getConfiguredTheme()`: "custom" or a preset name.
fn configured(config: &Config, dark: bool) -> String {
    if config.auto_switch_theme {
        return if dark { config.theme_dark.clone() } else { config.theme_light.clone() };
    }
    if config.custom_theme { "custom".into() } else { config.theme.clone() }
}

/// `apply(themeName, customColorsOverride)`.
fn apply(name: &str, colors_override: Option<Colors>) {
    let Some(s) = state() else { return };
    let colors = if name == "custom" {
        colors_override.unwrap_or_else(|| s.ui.config.with_untracked(|c| c.custom_theme_colors.clone()))
    } else {
        match preset_colors(name).or_else(|| preset_colors("serika_dark")) {
            Some(c) => c,
            None => return,
        }
    };
    s.theme.set(Theme { name: name.to_string(), colors });
}

/// Puts a theme's colors on `<html>` and its extra stylesheet in `<head>`
/// (`Theme.tsx`).
fn write_css(theme: &Theme) {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let Some(root) = doc.document_element().and_then(|r| r.dyn_into::<web_sys::HtmlElement>().ok()) else { return };
    let style = root.style();
    for (var, color) in CSS_VARS.iter().zip(theme.colors.iter()) {
        let _ = style.set_property(var, color);
    }
    let existing = doc.get_element_by_id("currentTheme");
    if theme.name != "custom" && preset_has_css(&theme.name) {
        let link = existing.unwrap_or_else(|| {
            let l = doc.create_element("link").expect("link");
            let _ = l.set_attribute("rel", "stylesheet");
            l.set_id("currentTheme");
            if let Some(head) = doc.head() {
                let _ = head.append_child(&l);
            }
            l
        });
        let href = format!("./themes/{}.css", theme.name);
        if link.get_attribute("href").as_deref() != Some(href.as_str()) {
            let _ = link.set_attribute("href", &href);
            let _ = link.set_attribute("data-name", &theme.name);
        }
    } else if let Some(l) = existing {
        l.remove();
    }
}

/// Sets up the controller's effects; call once at startup.
/// `FavIcon.tsx`'s svg: the logo in the theme's main color on its bg
/// (light on dark when the two are the same).
fn favicon_svg(main: &str, bg: &str) -> String {
    let (main, bg) = if main == bg { ("#eee", "#111") } else { (main, bg) };
    format!(
        r##"
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
      <style>
        #bg{{fill:{bg};}}
        path{{fill:{main};}}
      </style>
      <g>
        <path id="bg" d="M0 16Q0 0 16 0h32q16 0 16 16v32q0 16-16 16H16Q0 64 0 48"/>
        <path d="M9.09 24.1v21.2h5.12V33.1q.256-4.61 4.48-4.61 3.46.384 3.46 3.84v12.9h5.12v-11.5q-.128-5.25 4.48-5.25 3.46.384 3.46 3.84v12.9h5.12v-12.2q0-9.47-7.04-9.47-4.22 0-7.04 3.46-2.18-3.46-6.02-3.46-3.46 0-6.02 2.43v-2.05M47 18.9v5.12h-4.61v5.12H47v16.1h5.12v-16.1h4.61v-5.12h-4.61V18.9"/>
      </g>
    </svg>
    "##
    )
}

/// The `<head>` element with `id`, created by `make` when missing.
fn head_element(id: &str, tag: &str) -> Option<web_sys::Element> {
    let doc = web_sys::window()?.document()?;
    if let Some(el) = doc.get_element_by_id(id) {
        return Some(el);
    }
    let el = doc.create_element(tag).ok()?;
    el.set_id(id);
    doc.head()?.append_child(&el).ok()?;
    Some(el)
}

/// `#metaThemeColor` and `#favicon` for the theme.
fn write_head(main: &str, bg: &str) {
    if let Some(meta) = head_element("metaThemeColor", "meta") {
        let _ = meta.set_attribute("name", "theme-color");
        let _ = meta.set_attribute("content", bg);
    }
    let Some(window) = web_sys::window() else { return };
    let Ok(b64) = window.btoa(&favicon_svg(main, bg)) else { return };
    if let Some(link) = head_element("favicon", "link") {
        let _ = link.set_attribute("rel", "shortcut icon");
        let _ = link.set_attribute("type", "image/svg+xml");
        let _ = link.set_attribute("href", &format!("data:image/svg+xml;base64,{b64}"));
    }
}

pub fn init(ui: Ui) {
    let initial = configured(&ui.config.get_untracked(), prefers_dark());
    let s = State {
        ui,
        theme: RwSignal::new(Theme { name: initial, colors: preset_colors("serika_dark").expect("serika_dark") }),
        random: RwSignal::new(None),
        dark: RwSignal::new(prefers_dark()),
    };
    STATE.with(|st| st.set(Some(s)));

    // the colors on the page follow getTheme()
    Effect::new(move |_| s.theme.with(write_css));
    // Theme.tsx: <meta name="theme-color"> and FavIcon.tsx
    Effect::new(move |_| s.theme.with(|t| write_head(&t.colors[1], &t.colors[0])));

    if let Some(mq) = web_sys::window().and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten()) {
        let mq2 = mq.clone();
        let cb = wasm_bindgen::closure::Closure::<dyn Fn()>::new(move || s.dark.set(mq2.matches()));
        let _ = mq.add_event_listener_with_callback("change", cb.as_ref().unchecked_ref());
        cb.forget();
    }

    // the configured theme: a change drops any random theme and preview
    let configured_theme = Memo::new(move |_| {
        let dark = s.dark.get();
        ui.config.with(|c| (configured(c, dark), c.custom_theme_colors.clone()))
    });
    Effect::new(move |_| {
        let (name, colors) = configured_theme.get();
        PREVIEWING.with(|p| p.set(false));
        if KEEP_RANDOM.with(|k| k.replace(false)) {
            return;
        }
        s.random.set(None);
        apply(&name, (name == "custom").then_some(colors));
    });
    Effect::new(move |prev: Option<()>| {
        let random = s.random.get();
        if prev.is_none() {
            return;
        }
        match random {
            Some((name, colors)) => apply(&name, colors),
            None => {
                let (name, colors) = configured_theme.get_untracked();
                apply(&name, (name == "custom").then_some(colors));
            }
        }
    });
    // a new random theme setting starts a new list
    Effect::new(move |prev: Option<RandomTheme>| {
        let value = ui.config.with(|c| c.random_theme);
        if prev.is_some() {
            RANDOM_LIST.with(|l| *l.borrow_mut() = (Vec::new(), 0));
            if value == RandomTheme::Off {
                s.random.set(None);
            }
        }
        value
    });
}

// ---------------------------------------------------------------------------
// previews (the command line)

/// `preview(themeIdentifier, customColorsOverride)`.
pub fn preview(name: &str, colors: Option<Colors>) {
    PREVIEWING.with(|p| p.set(true));
    apply(name, colors);
}

/// `clearPreview()`.
pub fn clear_preview() {
    if !PREVIEWING.with(|p| p.replace(false)) {
        return;
    }
    let Some(s) = state() else { return };
    match s.random.get_untracked() {
        Some((name, colors)) => apply(&name, colors),
        None => {
            let (name, colors) = s.ui.config.with_untracked(|c| (configured(c, s.dark.get_untracked()), c.custom_theme_colors.clone()));
            apply(&name, (name == "custom").then_some(colors));
        }
    }
}

// ---------------------------------------------------------------------------
// random themes

/// `hexToHSL(hex).lgt`, 0 to 100.
fn lightness(hex: &str) -> f64 {
    let h = hex.trim_start_matches('#');
    let full: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
    let channel = |i: usize| u8::from_str_radix(full.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0) as f64 / 255.0;
    let (r, g, b) = (channel(0), channel(2), channel(4));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    ((max + min) / 2.0 * 100.0 * 10.0).round() / 10.0
}

/// `isColorLight` / `isColorDark`.
fn is_light(hex: &str) -> bool {
    lightness(hex) >= 50.0
}

fn shuffle(list: &mut [String]) {
    for i in (1..list.len()).rev() {
        let j = (js_sys::Math::random() * (i + 1) as f64).floor() as usize;
        list.swap(i, j);
    }
}

/// `changeThemeList()`.
fn change_theme_list(config: &Config) {
    let mut list: Vec<String> = match config.random_theme {
        RandomTheme::Fav if !config.fav_themes.is_empty() => config.fav_themes.clone(),
        RandomTheme::Light => preset_names().into_iter().filter(|n| preset_colors(n).is_some_and(|c| is_light(&c[0]))).collect(),
        RandomTheme::Dark => preset_names().into_iter().filter(|n| preset_colors(n).is_some_and(|c| !is_light(&c[0]))).collect(),
        RandomTheme::On | RandomTheme::Auto => preset_names(),
        RandomTheme::Custom => custom_themes().into_iter().map(|t| t.id).collect(),
        _ => Vec::new(),
    };
    shuffle(&mut list);
    RANDOM_LIST.with(|l| *l.borrow_mut() = (list, 0));
}

/// `randomizeTheme()`: the next theme from the shuffled list.
/// `getRandomTheme()?.name`.
pub fn current_random_theme() -> Option<String> {
    state()?.random.with_untracked(|r| r.as_ref().map(|(n, _)| n.clone()))
}

pub fn randomize() {
    let Some(s) = state() else { return };
    let config = s.ui.config.get_untracked();
    if RANDOM_LIST.with(|l| l.borrow().0.is_empty()) {
        change_theme_list(&config);
        if RANDOM_LIST.with(|l| l.borrow().0.is_empty()) {
            return;
        }
    }
    // before picking: the configured theme effect clears the random theme
    if config.custom_theme {
        KEEP_RANDOM.with(|k| k.set(true));
        crate::controller::set_config_nosave(|c| c.custom_theme = false);
    }
    let mode = config.random_theme;
    let wants_dark = s.dark.get_untracked();
    let custom = mode == RandomTheme::Custom;
    let (picked, wrapped) = RANDOM_LIST.with(|l| {
        let mut l = l.borrow_mut();
        for _ in 0..=l.0.len() * 2 {
            let name = l.0[l.1].clone();
            l.1 += 1;
            if l.1 >= l.0.len() {
                shuffle(&mut l.0);
                l.1 = 0;
            }
            let ok = mode != RandomTheme::Auto
                || preset_colors(&name).is_some_and(|c| if wants_dark { !is_light(&c[0]) } else { is_light(&c[0]) });
            if ok {
                return (Some(name), l.1 == 0);
            }
        }
        (None, false)
    });
    let Some(picked) = picked else { return };
    if custom {
        let theme = custom_themes().into_iter().find(|t| t.id == picked);
        s.random.set(Some(("custom".into(), theme.as_ref().map(|t| t.colors.clone()))));
        if wrapped {
            s.ui.notify(theme.map(|t| t.name).unwrap_or_else(|| "custom".into()).replace('_', " "));
        }
    } else {
        if wrapped {
            s.ui.notify(picked.replace('_', " "));
        }
        s.random.set(Some((picked, None)));
    }
}

// ---------------------------------------------------------------------------
// the footer's indicator (`updateThemeIndicator`)

/// The indicator's text and whether the theme is a favorite.
pub fn indicator() -> (String, bool) {
    let Some(s) = state() else { return (String::new(), false) };
    let random = s.random.get().map(|r| r.0);
    let (custom, theme, colors, favs) = s.ui.config.with(|c| (c.custom_theme, c.theme.clone(), c.custom_theme_colors.clone(), c.fav_themes.clone()));
    let mut text = random.clone().unwrap_or_else(|| theme.clone());
    if custom {
        text = match custom_themes().into_iter().find(|t| t.colors == colors) {
            Some(t) => format!("{} (custom)", t.name),
            None => "custom".into(),
        };
    }
    let current = random.unwrap_or(theme);
    (text.replace('_', " "), !custom && favs.contains(&current))
}

/// The footer button: shift-click toggles the custom theme.
pub fn indicator_click(shift: bool) -> Option<&'static str> {
    let s = state()?;
    let custom = s.ui.config.with_untracked(|c| c.custom_theme);
    if shift {
        if custom {
            crate::controller::apply_setting("customTheme", &json!(false));
            return None;
        }
        if crate::account::is_authenticated() && custom_themes_untracked().is_empty() {
            s.ui.notify("No custom themes!".into());
            return None;
        }
        crate::controller::apply_setting("customTheme", &json!(true));
        return None;
    }
    Some(if custom { "customTheme" } else { "theme" })
}

// ---------------------------------------------------------------------------
// saved custom themes (`queries/custom-themes.ts`): kept in the user data

#[derive(Clone, PartialEq)]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    pub colors: Colors,
}

fn parse_themes(user: &Value) -> Vec<CustomTheme> {
    let mut list: Vec<CustomTheme> = user["customThemes"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|t| {
                    Some(CustomTheme {
                        id: t["_id"].as_str()?.to_string(),
                        name: t["name"].as_str()?.to_string(),
                        colors: colors_from(&t["colors"])?,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

/// `getCustomThemes()`: sorted by name; empty without a user.
pub fn custom_themes() -> Vec<CustomTheme> {
    crate::account::get().and_then(|a| a.user.with(|u| u.as_ref().map(parse_themes))).unwrap_or_default()
}

pub(crate) fn custom_themes_untracked() -> Vec<CustomTheme> {
    crate::account::get().and_then(|a| a.user.with_untracked(|u| u.as_ref().map(parse_themes))).unwrap_or_default()
}

fn update_themes(f: impl FnOnce(&mut Vec<Value>)) {
    if let Some(a) = crate::account::get() {
        a.user.update(|u| {
            if let Some(u) = u {
                if !u["customThemes"].is_array() {
                    u["customThemes"] = json!([]);
                }
                if let Some(t) = u["customThemes"].as_array_mut() {
                    f(t)
                }
            }
        });
    }
}

fn message(body: &Value) -> String {
    body["message"].as_str().unwrap_or("Unknown error").to_string()
}

/// `addCustomTheme({name, colors})`.
pub async fn add_custom_theme(name: String, colors: Colors) -> Result<(), String> {
    let (status, body) = crate::account::call("POST", "/users/customThemes", Some(&json!({ "name": name, "colors": colors }))).await;
    if status != 200 {
        return Err(message(&body));
    }
    let id = body["data"]["_id"].clone();
    update_themes(|t| t.push(json!({ "_id": id, "name": name, "colors": colors })));
    Ok(())
}

/// `editCustomTheme({themeId, name, colors})`.
pub async fn edit_custom_theme(id: String, name: String, colors: Colors) -> Result<(), String> {
    let (status, body) =
        crate::account::call("PATCH", "/users/customThemes", Some(&json!({ "themeId": id, "theme": { "name": name, "colors": colors } }))).await;
    if status != 200 {
        return Err(message(&body));
    }
    update_themes(|t| {
        if let Some(t) = t.iter_mut().find(|t| t["_id"] == id.as_str()) {
            t["name"] = json!(name);
            t["colors"] = json!(colors);
        }
    });
    Ok(())
}

/// `deleteCustomTheme({themeId})`.
pub async fn delete_custom_theme(id: String) -> Result<(), String> {
    let (status, body) = crate::account::call("DELETE", "/users/customThemes", Some(&json!({ "themeId": id }))).await;
    if status != 200 {
        return Err(message(&body));
    }
    update_themes(|t| t.retain(|t| t["_id"] != id.as_str()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favicon_uses_the_theme_colors() {
        let svg = favicon_svg("#e2b714", "#323437");
        assert!(svg.contains("#bg{fill:#323437;}"));
        assert!(svg.contains("path{fill:#e2b714;}"));
        // the same color twice would hide the logo
        let svg = favicon_svg("#000", "#000");
        assert!(svg.contains("#bg{fill:#111;}") && svg.contains("path{fill:#eee;}"));
    }

    #[test]
    fn lightness_like_hex_to_hsl() {
        assert_eq!(lightness("#323437"), 20.6);
        assert_eq!(lightness("#fff"), 100.0);
        assert!(is_light("#e1e1e3"));
        assert!(!is_light("#323437"));
    }
}
