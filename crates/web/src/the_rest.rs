//! Port of `TheRestModal.tsx` and the local-only preferences it edits:
//! `states/sarcastic-result-message.ts`, `states/glarses-mode.ts`, the
//! smoothed burst of `states/result.ts` and the fps limit of `anim.ts`.

use leptos::{ev, prelude::*};

use crate::tags::button;

#[derive(Clone, Copy)]
struct Prefs {
    sarcastic: RwSignal<bool>,
    glarses: RwSignal<bool>,
    smoothed_burst: RwSignal<bool>,
    fps_limit: RwSignal<f64>,
    open: RwSignal<bool>,
}

thread_local! {
    static PREFS: std::cell::Cell<Option<Prefs>> = const { std::cell::Cell::new(None) };
}

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

/// `LocalStorageWithSchema.get()`: the stored JSON value, or the fallback.
fn load<T: serde::de::DeserializeOwned>(key: &str, valid: impl Fn(&T) -> bool, fallback: T) -> T {
    storage()
        .and_then(|s| s.get_item(key).ok().flatten())
        .and_then(|v| serde_json::from_str::<T>(&v).ok())
        .filter(valid)
        .unwrap_or(fallback)
}

fn store(key: &str, value: &impl serde::Serialize) {
    if let (Some(s), Ok(v)) = (storage(), serde_json::to_string(value)) {
        let _ = s.set_item(key, &v);
    }
}

fn remove(key: &str) {
    if let Some(s) = storage() {
        let _ = s.remove_item(key);
    }
}

fn valid_fps(v: &f64) -> bool {
    v.fract() == 0.0 && (15.0..=1000.0).contains(v)
}

/// Load the preferences; call once at startup.
pub fn init() {
    let p = Prefs {
        sarcastic: RwSignal::new(load("sarcasticResultMessage", |_: &bool| true, true)),
        glarses: RwSignal::new(load("glarsesMode", |_: &bool| true, false)),
        smoothed_burst: RwSignal::new(load("smoothedBurst", |_: &bool| true, true)),
        fps_limit: RwSignal::new(load("fpsLimit", valid_fps, 1000.0)),
        open: RwSignal::new(false),
    };
    PREFS.with(|x| x.set(Some(p)));
}

fn prefs() -> Option<Prefs> {
    PREFS.with(|p| p.get())
}

/// `getSarcasticResultMessage()`.
pub fn sarcastic_result_message() -> bool {
    prefs().is_some_and(|p| p.sarcastic.get_untracked())
}

/// `getGlarsesMode()`.
pub fn glarses_mode() -> bool {
    prefs().is_some_and(|p| p.glarses.get())
}

/// `getSmoothedBurst()`.
pub fn smoothed_burst() -> bool {
    prefs().is_none_or(|p| p.smoothed_burst.get())
}

/// `showModal("TheRest")`.
pub fn show() {
    if let Some(p) = prefs() {
        p.open.set(true);
    }
}

#[derive(Clone, Copy)]
enum Value {
    Bool(RwSignal<bool>),
    Number(RwSignal<f64>),
}

/// `SettingDefinition`.
struct Setting {
    name: &'static str,
    description: Option<&'static str>,
    key: &'static str,
    value: Value,
}

fn settings(p: Prefs) -> [Setting; 4] {
    [
        Setting {
            name: "sarcastic result message",
            description: Some("When achieving 0 wpm, a sarcastic joke message will be shown."),
            key: "sarcasticResultMessage",
            value: Value::Bool(p.sarcastic),
        },
        Setting {
            name: "glarses mode",
            description: Some("Hides the entire result screen, showing only a checkmark. The stats are logged to the browser console instead."),
            key: "glarsesMode",
            value: Value::Bool(p.glarses),
        },
        Setting {
            name: "smoothed burst",
            description: Some("Smooths out the burst line on the result chart. Turning this off shows the raw per-word burst values."),
            key: "smoothedBurst",
            value: Value::Bool(p.smoothed_burst),
        },
        Setting { name: "animation fps limit", description: None, key: "fpsLimit", value: Value::Number(p.fps_limit) },
    ]
}

fn reset_all(p: Prefs) {
    for key in ["sarcasticResultMessage", "glarsesMode", "smoothedBurst", "fpsLimit"] {
        remove(key);
    }
    p.sarcastic.set(true);
    p.glarses.set(false);
    p.smoothed_burst.set(true);
    p.fps_limit.set(1000.0);
}

fn setting_row(s: Setting) -> impl IntoView {
    let key = s.key;
    let balloon = match s.description {
        Some(d) => view! {
            <div aria-label=d data-balloon-pos="up" data-balloon-break="" data-balloon-length="large" class="text-sub">
                <i class="fas fa-info-circle"></i>
            </div>
        }
        .into_any(),
        None => view! { <div></div> }.into_any(),
    };
    let input = match s.value {
        Value::Bool(v) => {
            let set = move |b: bool| {
                store(key, &b);
                v.set(b);
            };
            view! {
                <div class="grid grid-cols-2 gap-2">
                    {button(Some("off".into()), None, Signal::derive(move || !v.get()), "", move || set(false))}
                    {button(Some("on".into()), None, Signal::derive(move || v.get()), "", move || set(true))}
                </div>
            }
            .into_any()
        }
        Value::Number(v) => {
            let invalid = RwSignal::new(false);
            // a value changed from the outside (a reset) clears the error
            Effect::new(move |_| {
                v.track();
                invalid.set(false);
            });
            let commit = move |text: String| {
                let n = text.trim().parse::<f64>().unwrap_or(f64::NAN);
                if !valid_fps(&n) {
                    invalid.set(true);
                    return;
                }
                invalid.set(false);
                store(key, &(n as i64));
                v.set(n);
            };
            view! {
                <input
                    type="number"
                    class=move || format!(
                        "w-full rounded border-none bg-sub-alt p-[0.5em] text-em-base leading-[1.25em] caret-main outline-none focus-visible:shadow-[0_0_0_0.1rem_var(--bg-color),0_0_0_0.2rem_var(--text-color)]{}",
                        if invalid.get() { " text-error" } else { "" }
                    )
                    prop:value=move || v.get().to_string()
                    on:input=move |_| invalid.set(false)
                    on:blur=move |e| commit(event_target_value(&e))
                    on:keydown=move |e: ev::KeyboardEvent| {
                        if e.key() == "Enter" {
                            let _ = event_target::<web_sys::HtmlElement>(&e).blur();
                        }
                    }
                />
            }
            .into_any()
        }
    };
    view! {
        <div class="grid grid-cols-[auto_1fr_10rem] items-center gap-2">
            <div>{s.name}</div>
            {balloon}
            {input}
        </div>
    }
}

/// `TheRestModal.tsx`.
#[component]
pub fn TheRestModal() -> impl IntoView {
    let p = prefs().expect("the rest prefs");
    let close = move || p.open.set(false);
    let modal = crate::modals::focus_on_mount();
    view! {
        <Show when=move || p.open.get()>
            <div id="TheRest" class="modalWrapper animatedModalWrapper"
                on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
                on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }
            >
                <div node_ref=modal class="modal animatedModal max-w-2xl" tabindex="-1">
                    <div class="flex items-center justify-between gap-4">
                        <div class="text-2xl text-sub">"The rest"</div>
                        {button(Some("reset to default".into()), Some("fa-undo"), Signal::stored(false), "", move || reset_all(p))}
                    </div>
                    <div class="grid gap-4">
                        {settings(p).into_iter().map(setting_row).collect_view()}
                    </div>
                </div>
            </div>
        </Show>
    }
}
