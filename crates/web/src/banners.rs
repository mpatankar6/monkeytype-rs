//! Port of `states/banners.ts`, `components/layout/overlays/Banners.tsx`,
//! the banner parts of `elements/psa.tsx` and the offline banner of
//! `states/connection.ts`. Upstream's merch banner is left out of this remake.

use std::sync::Arc;

use leptos::{ev, prelude::*};
use wasm_bindgen::{closure::Closure, JsCast};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Notice,
    Success,
}

/// The banner's text, or markup of its own (`customContent`).
#[derive(Clone)]
pub enum Content {
    Text(String),
    Custom(ViewFn),
}

#[derive(Clone)]
pub struct Banner {
    pub level: Level,
    pub icon: &'static str,
    pub image_path: Option<&'static str>,
    pub important: bool,
    pub content: Content,
    pub on_close: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Banner {
    pub fn new(level: Level, icon: &'static str, content: Content) -> Self {
        Self { level, icon, image_path: None, important: false, content, on_close: None }
    }
}

#[derive(Clone, Copy)]
struct State {
    banners: RwSignal<Vec<(u64, Banner)>>,
    next_id: StoredValue<u64>,
    /// `getGlobalOffsetTop()`: the banners' height.
    offset_top: RwSignal<f64>,
}

thread_local! {
    static STATE: std::cell::Cell<Option<State>> = const { std::cell::Cell::new(None) };
    /// `states/connection.ts`: the offline banner and whether it was closed.
    static OFFLINE: std::cell::Cell<(Option<u64>, bool)> = const { std::cell::Cell::new((None, false)) };
}

fn state() -> Option<State> {
    STATE.with(|s| s.get())
}

/// Set up the banner state; call once at startup, before `Banners` mounts.
pub fn init() {
    let s = State {
        banners: RwSignal::new(Vec::new()),
        next_id: StoredValue::new(0),
        offset_top: RwSignal::new(0.0),
    };
    STATE.with(|x| x.set(Some(s)));
}

/// `addBanner`: returns the banner's id.
pub fn add(banner: Banner) -> u64 {
    let Some(s) = state() else { return 0 };
    let id = s.next_id.get_value();
    s.next_id.set_value(id + 1);
    s.banners.update(|b| b.push((id, banner)));
    id
}

/// `removeBanner`: runs its `onClose`.
pub fn remove(id: u64) {
    let Some(s) = state() else { return };
    let on_close = s.banners.with_untracked(|b| b.iter().find(|(i, _)| *i == id).and_then(|(_, b)| b.on_close.clone()));
    if let Some(f) = on_close {
        f();
    }
    s.banners.update(|b| b.retain(|(i, _)| *i != id));
}

/// `getGlobalOffsetTop()`.
pub fn offset_top() -> f64 {
    state().map(|s| s.offset_top.get()).unwrap_or(0.0)
}

fn local_get(key: &str) -> Option<String> {
    window().local_storage().ok().flatten()?.get_item(key).ok().flatten()
}

fn local_set(key: &str, value: &str) {
    if let Some(s) = window().local_storage().ok().flatten() {
        let _ = s.set_item(key, value);
    }
}

// ---------------------------------------------------------------------------
// psa.tsx

/// `confirmedPSAs`.
fn confirmed_psas() -> Vec<String> {
    local_get("confirmedPSAs").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// `getLatest()`'s banners when the server is down.
pub fn show_server_down(status: u16) {
    let status_link = |text: &'static str| view! { <a target="_blank" href="https://monkeytype.instatus.com/">{text}</a> };
    if status == 503 {
        add(Banner::new(
            Level::Error,
            "fas fa-bullhorn",
            Content::Custom(ViewFn::from(move || view! {
                "Server is currently under maintenance. " {status_link("Check the status page")} " for more info."
            })),
        ));
    } else {
        add(Banner::new(
            Level::Error,
            "fas fa-exclamation-triangle",
            Content::Custom(ViewFn::from(move || view! {
                "Looks like the server is experiencing unexpected down time."
                <br/>
                "Check the " {status_link("status page")} " for more information."
            })),
        ));
    }
}

/// `show()`'s banners: one per PSA not confirmed before (sticky ones always).
/// `psas` is (id, message, level, sticky).
pub fn show_psas(psas: &[(String, String, i64, bool)]) {
    if psas.is_empty() {
        local_set("confirmedPSAs", "[]");
        return;
    }
    let memory = confirmed_psas();
    for (id, message, level, sticky) in psas {
        if !psa_shown(id, *sticky, &memory) {
            continue;
        }
        let level = psa_level(*level);
        let id = id.clone();
        add(Banner {
            important: *sticky,
            on_close: Some(Arc::new(move || {
                let mut list = confirmed_psas();
                list.push(id.clone());
                local_set("confirmedPSAs", &serde_json::to_string(&list).unwrap_or_default());
            })),
            ..Banner::new(level, "fas fa-bullhorn", Content::Text(message.clone()))
        });
    }
}

/// A PSA shows unless it was closed before; sticky ones always show.
fn psa_shown(id: &str, sticky: bool, confirmed: &[String]) -> bool {
    sticky || !confirmed.iter().any(|c| c == id)
}

fn psa_level(level: i64) -> Level {
    match level {
        -1 => Level::Error,
        1 => Level::Success,
        _ => Level::Notice,
    }
}

// ---------------------------------------------------------------------------
// connection.ts

fn is_online() -> bool {
    window().navigator().on_line()
}

/// `showOfflineBanner()`.
pub fn show_offline_banner() {
    let (id, closed) = OFFLINE.with(|o| o.get());
    if closed || id.is_some() {
        return;
    }
    let id = add(Banner {
        on_close: Some(Arc::new(|| OFFLINE.with(|o| o.set((None, true))))),
        ..Banner::new(Level::Notice, "fas fa-exclamation-triangle", Content::Text("No internet connection".into()))
    });
    OFFLINE.with(|o| o.set((Some(id), closed)));
}

/// `throttledHandleState`: 5 seconds after the last change.
fn handle_connection_state() {
    if is_online() {
        let (id, _) = OFFLINE.with(|o| o.get());
        if let Some(id) = id {
            if let Some(ui) = crate::controller::ui() {
                ui.notify_success("You're back online".into());
            }
            remove(id);
        }
        OFFLINE.with(|o| o.set((None, false)));
    } else if !crate::controller::ui().is_some_and(|ui| ui.test_active.get_untracked()) {
        show_offline_banner();
    }
}

/// `initConnection()`.
pub fn init_connection() {
    let timer = StoredValue::new(None::<i32>);
    let debounced = move || {
        let w = window();
        if let Some(t) = timer.get_value() {
            w.clear_timeout_with_handle(t);
        }
        let cb = Closure::once_into_js(handle_connection_state);
        timer.set_value(w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 5000).ok());
    };
    let _ = window_event_listener(ev::online, move |_| debounced());
    let _ = window_event_listener(ev::offline, move |_| debounced());
    if !is_online() {
        show_offline_banner();
    }
}

/// `test-ui.ts` restart: the offline banner comes back while offline.
pub fn on_restart() {
    if !is_online() {
        show_offline_banner();
    }
}

// ---------------------------------------------------------------------------
// Banners.tsx

#[component]
fn BannerView(id: u64, banner: Banner) -> impl IntoView {
    let icon = if banner.icon.is_empty() { "fa fa-fw fa-bullhorn" } else { banner.icon };
    let bg = match banner.level {
        Level::Error => "bg-error",
        Level::Notice => "bg-sub",
        Level::Success => "bg-main",
    };
    let class = format!("content-grid w-full text-bg [&_a]:text-bg [&_a]:underline [&_a]:hover:text-text {bg}");
    let content = match banner.content {
        Content::Text(t) => t.into_any(),
        Content::Custom(f) => f.run(),
    };
    view! {
        <div class=class>
            <div class="flex w-full justify-between gap-2">
                {match banner.image_path {
                    Some(src) => view! {
                        <img src=src alt="Banner Image" class="tw-hidden aspect-6/1 h-full max-h-9 self-center xl:block"/>
                        <i class=format!("self-center {icon} xl:hidden")></i>
                    }.into_any(),
                    None => view! { <i class=format!("self-center {icon}")></i> }.into_any(),
                }}
                <div class="self-center p-2">{content}</div>
                {if banner.important {
                    view! { <i class=format!("self-center {icon}")></i> }.into_any()
                } else {
                    view! {
                        <button type="button" class="text -mr-2 self-center text-bg hover:text-text" on:click=move |_| remove(id)>
                            <i class="fas fa-fw fa-times"></i>
                        </button>
                    }.into_any()
                }}
            </div>
        </div>
    }
}

#[component]
pub fn Banners() -> impl IntoView {
    let s = state().expect("banner state");
    let el: NodeRef<leptos::html::Div> = NodeRef::new();
    let measure = move || {
        let height = el.get_untracked().map(|e| e.offset_height() as f64).unwrap_or(0.0);
        s.offset_top.set(height);
    };
    // the height once the banners rendered
    Effect::new(move |_| {
        s.banners.with(Vec::len);
        let cb = Closure::once_into_js(measure);
        let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 0);
    });
    // debounce(100) on resize
    let timer = StoredValue::new(None::<i32>);
    let _ = window_event_listener(ev::resize, move |_| {
        let w = window();
        if let Some(t) = timer.get_value() {
            w.clear_timeout_with_handle(t);
        }
        let cb = Closure::once_into_js(measure);
        timer.set_value(w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 100).ok());
    });
    // "You need to update your account name." once the user data asks for it
    if let Some(account) = crate::account::get() {
        let added = StoredValue::new(false);
        Effect::new(move |_| {
            let needs = account.user.with(|u| u.as_ref().is_some_and(|u| u["needsToChangeName"] == true));
            if needs && !added.get_value() {
                added.set_value(true);
                add(Banner {
                    important: true,
                    ..Banner::new(
                        Level::Error,
                        "fas fa-exclamation-triangle",
                        Content::Custom(ViewFn::from(|| view! {
                            "You need to update your account name. "
                            <button type="button" class="px-2 py-1" on:click=|_| crate::account_settings::show_update_name_modal()>"Click here"</button>
                            " to change it and learn more about why."
                        })),
                    )
                });
            }
        });
    }
    view! {
        <div node_ref=el class="fixed top-0 left-0 z-1000 w-full">
            <For each=move || s.banners.get() key=|(id, _)| *id let:b>
                <BannerView id=b.0 banner=b.1/>
            </For>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_psas_stay_closed_unless_sticky() {
        let confirmed = vec!["a".to_string()];
        assert!(!psa_shown("a", false, &confirmed));
        assert!(psa_shown("a", true, &confirmed));
        assert!(psa_shown("b", false, &confirmed));
    }

    #[test]
    fn psa_levels() {
        assert!(matches!(psa_level(-1), Level::Error));
        assert!(matches!(psa_level(0), Level::Notice));
        assert!(matches!(psa_level(1), Level::Success));
        assert!(matches!(psa_level(7), Level::Notice));
    }
}
