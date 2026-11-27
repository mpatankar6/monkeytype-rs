//! Port of `components/modals/VersionHistoryModal.tsx` and the release
//! fetching in `queries/public.ts` (`fetchVersionHistory`): upstream's GitHub
//! releases, five per page, loaded as the modal scrolls.

use leptos::{ev, prelude::*};
use serde_json::Value;
use wasm_bindgen::JsCast;

use crate::view_model::Ui;

#[derive(Clone, Debug, PartialEq)]
struct Release {
    name: String,
    published_at: String,
    body_html: String,
}

/// The modal's open flag.
#[derive(Clone, Copy)]
pub struct VersionHistory {
    open: RwSignal<bool>,
}

pub fn show() {
    if let Some(v) = STATE.with(|s| s.get()) {
        v.open.set(true);
    }
}

thread_local! {
    static STATE: std::cell::Cell<Option<VersionHistory>> = const { std::cell::Cell::new(None) };
}

/// `body.replace(pattern, replacement)` with a JS regular expression.
fn js_replace(s: &str, pattern: &str, flags: &str, replacement: &str) -> String {
    let re = js_sys::RegExp::new(pattern, flags);
    String::from(js_sys::JsString::from(s).replace_by_pattern(&re, replacement))
}

/// `fetchVersionHistory`'s markdown to HTML.
fn body_html(body: &str) -> String {
    let mut b = js_replace(body, "\\r\\n", "g", "<br>");
    b = js_replace(&b, "### (.*?)<br>", "g", "<h3 class=\"text-sub mb-2 text-xl\">$1</h3>");
    b = js_replace(&b, "<\\/h3><br>", "gi", "</h3>");
    b = js_replace(&b, "^- ", "gm", "");
    b = js_replace(&b, "\\*\\*(.*?)\\*\\*", "g", "<b>$1</b>");
    js_replace(&b, "\\[(.*?)\\]\\((.*?)\\)", "g", "<a href=\"$2\" target=\"_blank\" rel=\"noopener noreferrer\">$1</a>")
}

/// One page of releases (`getReleasesFromGitHub`), drafts and prereleases left out.
async fn fetch_page(page: u32) -> Result<Vec<Release>, String> {
    let url = format!("https://api.github.com/repos/monkeytypegame/monkeytype/releases?per_page=5&page={page}");
    let text = crate::controller::fetch_text(&url).await?;
    let list: Vec<Value> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(list
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false) && !r["prerelease"].as_bool().unwrap_or(false))
        .map(|r| {
            let ms = js_sys::Date::parse(r["published_at"].as_str().unwrap_or(""));
            Release {
                name: r["name"].as_str().unwrap_or("").to_string(),
                published_at: crate::account_page::date_format(ms, "dd MMM yyyy"),
                body_html: body_html(r["body"].as_str().unwrap_or("")),
            }
        })
        .collect())
}

/// Set up the modal's state; call once at startup.
pub fn init() {
    let v = VersionHistory { open: RwSignal::new(false) };
    STATE.with(|s| s.set(Some(v)));
}

#[component]
pub fn VersionHistoryModal() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let v = STATE.with(|s| s.get()).expect("version history state");
    // the infinite query: pages loaded so far, the next page, loading, error
    let releases = RwSignal::new(None::<Vec<Release>>);
    let next_page = RwSignal::new(Some(1u32));
    let fetching = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let fetch_next = move || {
        let Some(page) = next_page.get_untracked() else { return };
        if fetching.get_untracked() {
            return;
        }
        fetching.set(true);
        leptos::task::spawn_local(async move {
            match fetch_page(page).await {
                Ok(list) => {
                    next_page.set((!list.is_empty()).then_some(page + 1));
                    releases.update(|r| r.get_or_insert_with(Vec::new).extend(list));
                }
                Err(e) => {
                    if releases.get_untracked().is_none() {
                        let message = format!("Failed to load version history: {e}");
                        ui.notify_error(message.clone());
                        error.set(Some(message));
                    }
                }
            }
            fetching.set(false);
        });
    };
    // enabled while open; kept after closing (staleTime)
    Effect::new(move |_| {
        if v.open.get() && releases.get_untracked().is_none() {
            error.set(None);
            fetch_next();
        }
    });
    // debounced by 150ms, like LiteDebouncer
    let generation = StoredValue::new(0u32);
    let on_scroll = move |e: ev::Event| {
        let Some(el) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) else { return };
        generation.update_value(|g| *g += 1);
        let mine = generation.get_value();
        let _ = set_timeout(
            move || {
                if generation.get_value() != mine {
                    return;
                }
                let near_bottom = (el.scroll_height() - el.scroll_top() - el.client_height()) < 10;
                if near_bottom && next_page.get_untracked().is_some() && releases.get_untracked().is_some() {
                    fetch_next();
                }
            },
            std::time::Duration::from_millis(150),
        );
    };
    let close = move || v.open.set(false);
    let modal = crate::modals::focus_on_mount();
    view! {
        <Show when=move || v.open.get()>
            <div id="VersionHistoryModal" class="modalWrapper animatedModalWrapper"
                on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
                on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }
            >
                <div node_ref=modal class="modal animatedModal max-w-6xl" tabindex="-1" on:scroll=on_scroll>
                    {move || match (releases.get(), error.get()) {
                        (Some(list), _) => view! {
                            <div class="releases">
                                {list.into_iter().map(|r| view! {
                                    <div class="grid gap-4">
                                        <div class="flex place-items-center justify-between">
                                            <div class="text-4xl text-main">{r.name}</div>
                                            <div class="text-sub">{r.published_at}</div>
                                        </div>
                                        <div inner_html=r.body_html></div>
                                        <div class="mt-4 mb-16 h-1 w-full rounded bg-sub-alt"></div>
                                    </div>
                                }).collect_view()}
                            </div>
                            <div class="mb-8 text-center text-2xl">
                                <Show when=move || fetching.get()>
                                    <div class="preloader grid place-items-center text-sub"><i class="fa-circle-notch fa-fw fa-spin fas"></i></div>
                                </Show>
                            </div>
                        }
                        .into_any(),
                        (None, Some(e)) => view! { <div>{e}</div> }.into_any(),
                        (None, None) => view! {
                            <div class="preloader grid place-items-center text-main p-4 text-center text-2xl"><i class="fa-circle-notch fa-fw fa-spin fas"></i></div>
                        }
                        .into_any(),
                    }}
                </div>
            </div>
        </Show>
    }
}
