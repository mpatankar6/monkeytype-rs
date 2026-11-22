//! Port of `components/ui/SlimSelect.tsx` (a wrapper around slim-select
//! 2.9.2): the same DOM, classes and behaviour, so upstream's styles apply.

use std::sync::Arc;

use leptos::{ev, html, prelude::*};
use wasm_bindgen::JsCast;

#[derive(Clone, Debug)]
pub struct SsOption {
    pub text: String,
    pub value: String,
}

impl SsOption {
    /// `{ text: value.replace(/_/g, " "), value }`.
    pub fn underscored(value: &str) -> Self {
        Self { text: value.replace('_', " "), value: value.to_string() }
    }
}

/// Options, optionally grouped (`optionGroups`).
#[derive(Clone, Debug)]
pub enum SsData {
    Flat(Vec<SsOption>),
    Groups(Vec<(String, Vec<SsOption>)>),
}

impl SsData {
    fn all(&self) -> Vec<&SsOption> {
        match self {
            SsData::Flat(o) => o.iter().collect(),
            SsData::Groups(g) => g.iter().flat_map(|(_, o)| o.iter()).collect(),
        }
    }
}

const ARROW_DOWN: &str = "M10,30 L50,70 L90,30";
const ARROW_UP: &str = "M10,70 L50,30 L90,70";
const CROSS: &str = "M10,10 L90,90 M10,90 L90,10";
const CONTENT_HEIGHT: f64 = 300.0;

/// `<SlimSelect>`. `selected` and `on_change` carry one value for a single
/// select and the whole list for `multiple`.
pub fn slim_select(
    data: Arc<SsData>,
    multiple: bool,
    min_selected: usize,
    selected: impl Fn() -> Vec<String> + Copy + Send + Sync + 'static,
    on_change: impl Fn(Vec<String>) + Copy + Send + Sync + 'static,
) -> AnyView {
    slim_select_with(data, multiple, min_selected, None, true, selected, on_change)
}

/// `<SlimSelect>` with `settings.placeholderText` and `settings.showSearch`.
pub fn slim_select_with(
    data: Arc<SsData>,
    multiple: bool,
    min_selected: usize,
    placeholder: Option<&'static str>,
    show_search: bool,
    selected: impl Fn() -> Vec<String> + Copy + Send + Sync + 'static,
    on_change: impl Fn(Vec<String>) + Copy + Send + Sync + 'static,
) -> AnyView {
    slim_select_full(data, multiple, min_selected, placeholder, show_search, SsExtra::default(), selected, on_change)
}

/// Settings of upstream's `SlimSelect.tsx` wrapper for multiple selects.
#[derive(Clone, Copy, Debug, Default)]
pub struct SsExtra {
    /// `maxValuesShown`: more selected values show as "{n} selected".
    pub max_values_shown: Option<usize>,
    /// `addAllOption`: an "all" option that selects (or clears) everything,
    /// shown alone while everything is selected.
    pub add_all_option: bool,
}

/// `<SlimSelect>` with all of the wrapper's settings.
#[allow(clippy::too_many_arguments)]
pub fn slim_select_full(
    data: Arc<SsData>,
    multiple: bool,
    min_selected: usize,
    placeholder: Option<&'static str>,
    show_search: bool,
    extra: SsExtra,
    selected: impl Fn() -> Vec<String> + Copy + Send + Sync + 'static,
    on_change: impl Fn(Vec<String>) + Copy + Send + Sync + 'static,
) -> AnyView {
    let add_all = extra.add_all_option && multiple;
    let all_values: Arc<Vec<String>> = Arc::new(data.all().into_iter().map(|o| o.value.clone()).collect());
    let data = match (&*data, add_all) {
        (SsData::Flat(opts), true) => {
            let mut with_all = vec![SsOption { text: "all".into(), value: "all".into() }];
            with_all.extend(opts.iter().cloned());
            Arc::new(SsData::Flat(with_all))
        }
        _ => data,
    };
    let all_values = StoredValue::new(all_values);
    let everything = move |sel: &[String]| add_all && all_values.with_value(|a| !a.is_empty() && a.iter().all(|v| sel.contains(v)));
    // the "all" option handling (handleAllSelection)
    let user_selected = selected;
    let user_change = on_change;
    let selected = move || -> Vec<String> {
        let sel = user_selected();
        if everything(&sel) {
            std::iter::once("all".to_string()).chain(sel).collect()
        } else {
            sel
        }
    };
    let on_change = move |new: Vec<String>| {
        if !add_all {
            return user_change(new);
        }
        let before = user_selected();
        let had_all = everything(&before);
        let has_all = new.iter().any(|v| v == "all");
        if has_all && !had_all {
            user_change(all_values.with_value(|a| a.as_ref().clone()));
        } else if !has_all && had_all {
            user_change(Vec::new());
        } else {
            user_change(new.into_iter().filter(|v| v != "all").collect());
        }
    };
    // slim-select's store selects the first option when a single select's
    // value matches none of them
    let first_value = data.all().first().map(|o| o.value.clone());
    let known: std::collections::HashSet<String> = data.all().into_iter().map(|o| o.value.clone()).collect();
    let fallback = StoredValue::new((first_value, known));
    let raw_selected = selected;
    let selected = move || -> Vec<String> {
        let sel = raw_selected();
        fallback.with_value(|(first, known)| {
            if multiple || sel.first().is_some_and(|v| known.contains(v)) {
                sel
            } else {
                first.clone().into_iter().collect()
            }
        })
    };
    let open = RwSignal::new(false);
    let above = RwSignal::new(false);
    let search = RwSignal::new(String::new());
    let highlighted = RwSignal::new(None::<String>);
    let container: NodeRef<html::Div> = NodeRef::new();
    let main_ref: NodeRef<html::Div> = NodeRef::new();
    let list_ref: NodeRef<html::Div> = NodeRef::new();
    let search_ref: NodeRef<html::Input> = NodeRef::new();

    let text_of = {
        let data = data.clone();
        move |v: &str| data.all().into_iter().find(|o| o.value == v).map(|o| o.text.clone()).unwrap_or_else(|| v.to_string())
    };

    let close = move || {
        open.set(false);
        search.set(String::new());
        highlighted.set(None);
    };

    let do_open = {
        let data = data.clone();
        move || {
            let Some(main) = main_ref.get_untracked() else { return };
            let rect = main.get_bounding_client_rect();
            let inner_height = web_sys::window().and_then(|w| w.inner_height().ok()).and_then(|h| h.as_f64()).unwrap_or(0.0);
            let rows = data.all().len() as f64 + match &*data { SsData::Groups(g) => g.len() as f64, _ => 0.0 };
            let height = CONTENT_HEIGHT.min(48.0 + rows * 36.0);
            let space_below = inner_height - rect.bottom();
            above.set(space_below < height && rect.top() > space_below);
            open.set(true);
            // focus the search and bring the selected option into view
            let _ = set_timeout(move || {
                if let Some(input) = search_ref.get_untracked() {
                    let _ = input.focus();
                }
                if let Some(list) = list_ref.get_untracked()
                    && let Ok(Some(sel)) = list.query_selector(".ss-option.ss-selected")
                    && let Ok(sel) = sel.dyn_into::<web_sys::HtmlElement>()
                {
                    let top = sel.offset_top() - list.offset_top();
                    if top + sel.offset_height() > list.scroll_top() + list.client_height() {
                        list.set_scroll_top(top);
                    }
                }
            }, std::time::Duration::ZERO);
        }
    };

    let choose = move |value: String| {
        let mut current = selected();
        if multiple {
            if let Some(i) = current.iter().position(|v| *v == value) {
                if current.len() > min_selected {
                    current.remove(i);
                    on_change(current);
                }
            } else {
                current.push(value);
                on_change(current);
            }
        } else {
            close();
            if current.first() != Some(&value) {
                on_change(vec![value]);
            }
            if let Some(m) = main_ref.get_untracked() {
                let _ = m.focus();
            }
        }
    };

    // close when clicking outside (slim-select's documentClick)
    let handle = window_event_listener(ev::mousedown, move |e| {
        if !open.get_untracked() {
            return;
        }
        let Some(c) = container.get_untracked() else { return };
        let target = e.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
        if !c.contains(target.as_ref()) {
            close();
        }
    });
    on_cleanup(move || handle.remove());

    let visible_values = {
        let data = data.clone();
        move || -> Vec<String> {
            let q = search.get().to_lowercase();
            data.all().into_iter().filter(|o| q.is_empty() || o.text.to_lowercase().contains(&q)).map(|o| o.value.clone()).collect()
        }
    };

    let move_highlight = {
        let visible_values = visible_values.clone();
        move |dir: i32| {
            let vals = visible_values();
            if vals.is_empty() {
                return;
            }
            let cur = highlighted.get_untracked().or_else(|| selected().last().cloned());
            let idx = cur.and_then(|c| vals.iter().position(|v| *v == c));
            let next = match idx {
                None => if dir > 0 { 0 } else { vals.len() - 1 },
                Some(i) => (i as i32 + dir).clamp(0, vals.len() as i32 - 1) as usize,
            };
            highlighted.set(Some(vals[next].clone()));
            if let Some(list) = list_ref.get_untracked()
                && let Ok(Some(el)) = list.query_selector(".ss-option.ss-highlighted")
                && let Ok(el) = el.dyn_into::<web_sys::HtmlElement>()
            {
                let top = el.offset_top() - list.offset_top();
                if top < list.scroll_top() {
                    list.set_scroll_top(top);
                } else if top + el.offset_height() > list.scroll_top() + list.client_height() {
                    list.set_scroll_top(top + el.offset_height() - list.client_height());
                }
            }
        }
    };

    let option_view = move |o: SsOption| {
        let value = o.value.clone();
        let v2 = value.clone();
        let v3 = value.clone();
        let v4 = value.clone();
        let text = o.text.clone();
        view! {
            <div class="ss-option"
                class:ss-selected=move || selected().contains(&v2)
                class:ss-highlighted=move || highlighted.get().as_deref() == Some(v3.as_str())
                role="option"
                aria-selected=move || selected().contains(&v4).to_string()
                on:mousedown=|e: ev::MouseEvent| e.prevent_default()
                on:click=move |_| choose(value.clone())
            >{text}</div>
        }
    };

    let list = {
        let data = data.clone();
        move || {
            let q = search.get().to_lowercase();
            let matches = |o: &SsOption| q.is_empty() || o.text.to_lowercase().contains(&q);
            let views: Vec<AnyView> = match &*data {
                SsData::Flat(opts) => opts.iter().filter(|o| matches(o)).cloned().map(|o| option_view(o).into_any()).collect(),
                SsData::Groups(groups) => groups
                    .iter()
                    .filter(|(_, opts)| opts.iter().any(|o| matches(o)))
                    .map(|(label, opts)| {
                        let label = label.clone();
                        let opts: Vec<SsOption> = opts.iter().filter(|o| matches(o)).cloned().collect();
                        view! {
                            <div class="ss-optgroup">
                                <div class="ss-optgroup-label">
                                    <div class="ss-optgroup-label-text">{label}</div>
                                    <div class="ss-optgroup-actions"></div>
                                </div>
                                {opts.into_iter().map(option_view).collect_view()}
                            </div>
                        }
                        .into_any()
                    })
                    .collect(),
            };
            if views.is_empty() {
                view! { <div class="ss-error">"No Results"</div> }.into_any()
            } else {
                views.collect_view().into_any()
            }
        }
    };

    let values = move || {
        let mut sel = selected();
        if multiple && sel.is_empty() && let Some(p) = placeholder {
            return view! { <div class="ss-placeholder">{p}</div> }.into_any();
        }
        if add_all && sel.first().is_some_and(|v| v == "all") {
            sel.truncate(1);
        }
        if multiple && extra.max_values_shown.is_some_and(|max| sel.len() > max) {
            // maxValuesMessage
            return view! {
                <div class="ss-value"><div class="ss-value-text">{format!("{} selected", sel.len())}</div></div>
            }
            .into_any();
        }
        if multiple {
            sel.into_iter()
                .map(|v| {
                    let text = text_of(&v);
                    view! {
                        <div class="ss-value">
                            <div class="ss-value-text">{text}</div>
                            <div class="ss-value-delete" on:click=move |e: ev::MouseEvent| {
                                e.stop_propagation();
                                let mut current = selected();
                                if current.len() > min_selected {
                                    current.retain(|x| *x != v);
                                    on_change(current);
                                }
                            }>
                                <svg viewBox="0 0 100 100"><path d=CROSS></path></svg>
                            </div>
                        </div>
                    }
                    .into_any()
                })
                .collect_view()
                .into_any()
        } else {
            let text = sel.first().map(|v| text_of(v)).unwrap_or_default();
            view! { <div class="ss-single">{text}</div> }.into_any()
        }
    };

    let do_open2 = do_open.clone();
    let move_highlight2 = move_highlight.clone();
    view! {
        <div class="relative" node_ref=container>
            <div class="ss-main" tabindex="0" role="combobox" aria-label="Combobox" aria-haspopup="listbox"
                node_ref=main_ref
                class:ss-open-above=move || open.get() && above.get()
                class:ss-open-below=move || open.get() && !above.get()
                aria-expanded=move || open.get().to_string()
                on:click=move |_| if open.get_untracked() { close() } else { do_open() }
                on:keydown=move |e: ev::KeyboardEvent| {
                    match e.key().as_str() {
                        "Enter" | " " | "ArrowDown" | "ArrowUp" if !open.get_untracked() => {
                            e.prevent_default();
                            do_open2();
                        }
                        "Escape" => close(),
                        _ => {}
                    }
                }
            >
                <div class="ss-values">{values}</div>
                <div class="ss-deselect" class:ss-hide=(!multiple)>
                    <svg viewBox="0 0 100 100"><path d=CROSS></path></svg>
                </div>
                <svg class="ss-arrow" viewBox="0 0 100 100">
                    <path d=move || if open.get() { ARROW_UP } else { ARROW_DOWN }></path>
                </svg>
            </div>
            <div class="ss-content" role="listbox"
                class:ss-open-above=move || open.get() && above.get()
                class:ss-open-below=move || open.get() && !above.get()
            >
                <div class="ss-search" class:ss-hide=(!show_search)>
                    <input type="search" placeholder="Search" tabindex="-1" aria-label="Search"
                        autocapitalize="off" autocomplete="off"
                        node_ref=search_ref
                        prop:value=move || search.get()
                        on:input=move |e| {
                            search.set(event_target_value(&e));
                            highlighted.set(None);
                        }
                        on:keydown=move |e: ev::KeyboardEvent| match e.key().as_str() {
                            "ArrowDown" => { e.prevent_default(); move_highlight2(1) }
                            "ArrowUp" => { e.prevent_default(); move_highlight2(-1) }
                            "Enter" => {
                                e.prevent_default();
                                let pick = highlighted.get_untracked().or_else(|| {
                                    let q = search.get_untracked();
                                    if q.is_empty() { None } else { visible_values().first().cloned() }
                                });
                                if let Some(v) = pick { choose(v) }
                            }
                            "Escape" | "Tab" => {
                                close();
                                if let Some(m) = main_ref.get_untracked() { let _ = m.focus(); }
                            }
                            _ => {}
                        }
                    />
                </div>
                <div class="ss-list" node_ref=list_ref>{list}</div>
            </div>
        </div>
    }
    .into_any()
}
