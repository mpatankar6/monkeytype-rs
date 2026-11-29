#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! The settings page's custom theme editor (`Customs`, `CustomThemeButton`
//! and `Picker` in `custom-setting/Theme.tsx`).

use std::sync::Arc;

use leptos::{ev, html, prelude::*};
use serde_json::json;
use wasm_bindgen::JsCast;

use crate::account_page::{button_class, cn, Variant};
use crate::simple_modal::{InputKind, SimpleInput, SimpleModalConfig};
use crate::theme::{Colors, CustomTheme};
use crate::view_model::Ui;

fn ui() -> Option<Ui> {
    crate::controller::ui()
}

fn notify(level: &str, message: String) {
    if let Some(ui) = ui() {
        match level {
            "success" => ui.notify_success(message),
            "error" => ui.notify_error(message),
            _ => ui.notify(message),
        }
    }
}

/// `/^#([0-9A-Fa-f]{3}){1,2}$/`.
fn is_hex_color(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| (h.len() == 3 || h.len() == 6) && h.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The theme being edited, as `customThemeColors`.
fn current_colors() -> Colors {
    crate::theme::current().get_untracked().colors
}

// ---------------------------------------------------------------------------
// a saved theme

fn show_edit_modal(theme: CustomTheme) {
    let id = theme.id.clone();
    let colors = theme.colors.clone();
    crate::simple_modal::show(SimpleModalConfig {
        title: "Update custom theme".into(),
        text: None,
        inputs: vec![
            SimpleInput { label: None, placeholder: String::new(), init: theme.name.replace('_', " "), kind: InputKind::Text },
            SimpleInput::checkbox("Update custom theme to current colors"),
        ],
        button_text: "update".into(),
        live: None,
        note_html: None,
        check: None,
        valid: Some(Arc::new(|v: &[String]| crate::tags::name_error(&crate::tags::normalize_name(&v[0])).is_none())),
        on_submit: Arc::new(move |v: Vec<String>| {
            let name = crate::tags::normalize_name(&v[0]);
            let colors = if v[1] == "true" { current_colors() } else { colors.clone() };
            let id = id.clone();
            leptos::task::spawn_local(async move {
                match crate::theme::edit_custom_theme(id, name, colors).await {
                    Ok(()) => notify("success", "Updated".into()),
                    Err(e) => notify("error", format!("Failed to update custom theme: {e}")),
                }
            });
        }),
    });
}

fn show_delete_modal(theme: CustomTheme) {
    let name = theme.name.replace('_', " ");
    crate::simple_modal::show(SimpleModalConfig {
        title: "Delete custom theme".into(),
        text: Some(format!("Are you sure you want to delete the custom theme \"{name}\"? This action cannot be undone.")),
        inputs: vec![],
        button_text: "delete".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: Arc::new(move |_| {
            let id = theme.id.clone();
            leptos::task::spawn_local(async move {
                match crate::theme::delete_custom_theme(id).await {
                    Ok(()) => notify("success", "Custom theme deleted".into()),
                    Err(e) => notify("error", format!("Failed to delete custom theme: {e}")),
                }
            });
        }),
    });
}

/// `CustomThemeButton`.
fn custom_theme_button(theme: CustomTheme) -> impl IntoView {
    let c = &theme.colors;
    let style = format!("--bg: {}; --main: {}; --sub: {}; --text: {};", c[0], c[1], c[3], c[5]);
    let side = cn(&[
        "mx-1 p-2",
        "[--themable-button-hover-text:var(--main)] [--themable-button-text:var(--sub)]",
        "opacity-0 group-hover/theme:opacity-100",
    ]);
    let (t1, t2) = (theme.clone(), theme.clone());
    let colors = theme.colors.clone();
    view! {
        <button type="button" style=style data-theme-id=theme.id.clone()
            class=cn(&[
                "group/theme grid grid-cols-[auto_1fr_auto] justify-between p-0 ring-4 ring-transparent",
                "bg-(--bg) text-(--main)",
                "hover:ring-(--main)",
                "transition-[opacity,color,background,box-shadow] duration-125",
            ])
            on:click=move |_| crate::controller::apply_setting("customThemeColors", &json!(colors))>
            <div role="button" tabindex="-1" class=button_class(Variant::Text, false, false, &side) data-ui-variant="text" data-ui-element="button"
                on:click=move |e: ev::MouseEvent| { e.stop_propagation(); show_edit_modal(t1.clone()) }>
                <i class="fa-pen fas fa-fw"></i>
            </div>
            <div>{theme.name.replace('_', " ")}</div>
            <div role="button" tabindex="-1" class=button_class(Variant::Text, false, false, &side) data-ui-variant="text" data-ui-element="button"
                on:click=move |e: ev::MouseEvent| { e.stop_propagation(); show_delete_modal(t2.clone()) }>
                <i class="fa-trash fas fa-fw"></i>
            </div>
        </button>
    }
}

// ---------------------------------------------------------------------------
// color pickers

/// `_classes` in `Picker`: the class names built from the color name, so
/// the Tailwind harvester finds them.
#[allow(dead_code)]
const PICKER_CLASSES: [&str; 10] = [
    "bg-(--picker-bg)",
    "bg-(--picker-main)",
    "bg-(--picker-caret)",
    "bg-(--picker-sub)",
    "bg-(--picker-subAlt)",
    "bg-(--picker-text)",
    "bg-(--picker-error)",
    "bg-(--picker-errorExtra)",
    "bg-(--picker-colorfulError)",
    "bg-(--picker-colorfulErrorExtra)",
];

/// `Picker`: a label, the hex value, and a palette button over a hidden
/// `<input type="color">`.
fn picker(index: usize, label: &'static str) -> impl IntoView {
    let theme = crate::theme::current();
    let value = move || theme.with(|t| t.colors[index].clone());
    let color_input: NodeRef<html::Input> = NodeRef::new();
    let vars = move || {
        theme.with(|t| {
            crate::theme::COLOR_NAMES
                .iter()
                .zip(t.colors.iter())
                .map(|(n, c)| format!("--picker-{n}: {c};"))
                .collect::<String>()
        })
    };
    let name = crate::theme::COLOR_NAMES[index];
    let button_extra = cn(&[
        "col-[1/1] row-[1/1]",
        &format!("bg-(--picker-{name}) text-(--picker-bg)"),
        "hover:bg-(--picker-text)",
        if name == "bg" { "bg-(--picker-subAlt) text-(--picker-text)" } else { "" },
        if name == "subAlt" { "text-(--picker-text)" } else { "" },
    ]);
    // debounce(125) on the color input
    let pending: StoredValue<Option<i32>, LocalStorage> = StoredValue::new_local(None);
    let on_color = move |e: ev::Event| {
        let v = event_target_value(&e);
        let Some(w) = web_sys::window() else { return };
        if let Some(h) = pending.get_value() {
            w.clear_timeout_with_handle(h);
        }
        let cb = wasm_bindgen::closure::Closure::once_into_js(move || crate::theme::update_color(index, v));
        pending.set_value(w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 125).ok());
    };
    view! {
        <div class="grid w-full grid-cols-[1fr_1fr_min-content] items-center gap-2" style=vars>
            <div>{label}</div>
            <input class="w-full" type="text" prop:value=value
                on:change=move |e: ev::Event| {
                    let v = event_target_value(&e);
                    if is_hex_color(&v) {
                        crate::theme::update_color(index, v);
                    } else if let Some(t) = e.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) {
                        t.set_value(&value());
                    }
                }/>
            <div class="grid">
                <input node_ref=color_input type="color" prop:value=value on:input=on_color
                    class="pointer-events-none col-[1/1] row-[1/1] m-0 h-full w-0 p-0 opacity-0"/>
                <button type="button" class=button_class(Variant::Button, false, false, &button_extra) data-ui-variant="button" data-ui-element="button"
                    on:click=move |_| if let Some(i) = color_input.get() { i.click() }>
                    <i class="fa-palette fas fa-fw"></i>
                </button>
            </div>
        </div>
    }
}

// ---------------------------------------------------------------------------
// the panel

fn button(text: &'static str, on_click: impl Fn() + 'static) -> impl IntoView {
    view! {
        <button type="button" class=button_class(Variant::Button, false, false, "") data-ui-variant="button" data-ui-element="button"
            on:click=move |_| on_click()>{text}</button>
    }
}

/// `buildCustomThemeLink`: `?customTheme=` with the base64 JSON.
fn custom_theme_link(include_background: bool) -> String {
    let Some(ui) = ui() else { return String::new() };
    let mut data = json!({ "c": current_colors() });
    if include_background {
        ui.config.with_untracked(|c| {
            data["i"] = json!(c.custom_background);
            data["s"] = json!(c.custom_background_size);
            data["f"] = json!(c.custom_background_filter.iter().map(|v| engine::js::json_number(*v)).collect::<Vec<_>>());
        });
    }
    let encoded = web_sys::window().and_then(|w| w.btoa(&data.to_string()).ok()).unwrap_or_default();
    let origin = web_sys::window().and_then(|w| w.location().origin().ok()).unwrap_or_default();
    format!("{origin}?customTheme={encoded}")
}

fn show_share_modal() {
    crate::simple_modal::show(SimpleModalConfig {
        title: "Share custom theme".into(),
        text: None,
        inputs: vec![SimpleInput::checkbox("Include background link, size and filters")],
        button_text: "copy link to clipboard".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: Arc::new(|v: Vec<String>| {
            let link = custom_theme_link(v[0] == "true");
            let Some(clipboard) = web_sys::window().map(|w| w.navigator().clipboard()) else { return };
            let promise = clipboard.write_text(&link);
            leptos::task::spawn_local(async move {
                if wasm_bindgen_futures::JsFuture::from(promise).await.is_ok() {
                    notify("success", "URL Copied to clipboard".into());
                } else {
                    if let Some(ui) = ui() {
                        ui.notify_with("Looks like we couldn't copy the link straight to your clipboard. Please copy it manually.".into(), 0, None, 5000);
                    }
                    // then the link in a modal to copy by hand
                    let _ = leptos::prelude::set_timeout(move || show_url_modal(link), std::time::Duration::from_millis(250));
                }
            });
        }),
    });
}

/// The share fallback: "Custom theme URL", the link in a textarea.
fn show_url_modal(link: String) {
    crate::simple_modal::show(SimpleModalConfig {
        title: "Custom theme URL".into(),
        text: None,
        inputs: vec![SimpleInput { label: None, placeholder: "URL".into(), init: link, kind: crate::simple_modal::InputKind::Textarea }],
        button_text: String::new(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: Arc::new(|_| {}),
    });
}

/// `Customs`: saved themes, the pickers and the buttons.
pub fn customs() -> AnyView {
    let ui = ui().expect("ui");
    let account = use_context::<crate::account::Account>().unwrap();
    let signed_in = move || account.user.with(Option::is_some);
    view! {
        <div class="grid gap-4">
            <Show when=signed_in>
                <div class="grid grid-cols-[repeat(auto-fill,minmax(17rem,1fr))] gap-2">
                    <For each=crate::theme::custom_themes key=|t| (t.id.clone(), t.name.clone(), t.colors.clone()) let:theme>
                        {custom_theme_button(theme)}
                    </For>
                </div>
            </Show>
            <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
                {picker(0, "background")}
                {picker(1, "main")}
                {picker(3, "sub")}
                {picker(5, "text")}
                {picker(2, "caret")}
                {picker(4, "sub alt")}
                {picker(6, "error")}
                {picker(7, "extra error")}
                <div class="col-span-1 text-sub md:col-span-2">"when colorful mode is enabled:"</div>
                {picker(8, "error")}
                {picker(9, "extra error")}
            </div>
            <div class="grid grid-cols-1 gap-2 sm:grid-cols-3">
                {button("load from preset", move || {
                    let theme = ui.config.with_untracked(|c| c.theme.clone());
                    match crate::theme::preset_colors(&theme) {
                        Some(colors) => crate::theme::set_colors(colors),
                        None => notify("error", "Current preset theme not found. How is this possible?".into()),
                    }
                })}
                {button("share", show_share_modal)}
                <Show when=signed_in fallback=move || button("save", move || {
                    crate::controller::apply_setting("customThemeColors", &json!(current_colors()));
                    notify("success", "Custom theme colors saved".into());
                })>
                    {button("save as new", || {
                        if crate::theme::custom_themes().len() >= 20 {
                            notify("notice", "Custom themes limit reached".into());
                            return;
                        }
                        leptos::task::spawn_local(async {
                            match crate::theme::add_custom_theme("custom".into(), current_colors()).await {
                                Ok(()) => notify("success", "Custom theme saved".into()),
                                Err(e) => notify("error", format!("Failed to save custom theme: {e}")),
                            }
                        });
                    })}
                </Show>
            </div>
        </div>
    }
    .into_any()
}

/// The `?customTheme=` url action (`url-actions/actions/custom-theme.ts`):
/// base64 JSON, `{c, i?, s?, f?}` or the old colors-only array.
pub fn apply_url_action() {
    let Some(w) = web_sys::window() else { return };
    let search = w.location().search().unwrap_or_default();
    let Some(raw) = search.trim_start_matches('?').split('&').find_map(|p| p.strip_prefix("customTheme=")) else { return };
    let raw = String::from(js_sys::decode_uri_component(raw).unwrap_or_else(|_| raw.into()));
    // drop the param, like the router does once an action ran
    let rest: Vec<&str> = search.trim_start_matches('?').split('&').filter(|p| !p.starts_with("customTheme=") && !p.is_empty()).collect();
    let path = w.location().pathname().unwrap_or_default();
    let url = if rest.is_empty() { path } else { format!("{path}?{}", rest.join("&")) };
    if let Ok(h) = w.history() {
        let _ = h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url));
    }
    let data = w.atob(&raw).ok().and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok());
    let valid = |c: &serde_json::Value| crate::theme::colors_from(c).filter(|c| c.iter().all(|x| is_hex_color(x)));
    let (colors, background) = match &data {
        Some(v) if v.is_array() => (valid(v), None),
        Some(v) => {
            let bg = (v["i"].is_string() && v["s"].is_string() && v["f"].is_array()).then(|| (v["i"].clone(), v["s"].clone(), v["f"].clone()));
            (valid(&v["c"]), bg)
        }
        None => (None, None),
    };
    let Some(colors) = colors else {
        notify("error", "Invalid customTheme url: invalid value".into());
        return;
    };
    leptos::task::spawn_local(async move {
        // a signed in user's config arrives with their data
        while crate::account::is_loading() {
            sleep_ms(50).await;
        }
        apply_shared_theme(colors, background);
    });
}

async fn sleep_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

fn apply_shared_theme(colors: Colors, background: Option<(serde_json::Value, serde_json::Value, serde_json::Value)>) {
    crate::controller::apply_setting("customThemeColors", &json!(colors));
    if let Some((image, size, filter)) = background {
        crate::controller::apply_setting("customBackground", &image);
        crate::controller::apply_setting("customBackgroundSize", &size);
        crate::controller::apply_setting("customBackgroundFilter", &filter);
    }
    if ui().is_some_and(|ui| !ui.config.with_untracked(|c| c.custom_theme)) {
        crate::controller::apply_setting("customTheme", &json!(true));
    }
    notify("success", "Custom theme applied".into());
}
