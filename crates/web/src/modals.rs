#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! Ports of the smaller upstream modals in `components/modals/`.

use leptos::{ev, prelude::*};

use crate::{controller, view_model::Ui};

/// Which of these modals is open (`showModal(id)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalId {
    PractiseWords,
    QuoteSearch,
    Contact,
    Support,
    MobileTestConfig,
}

thread_local! {
    static OPEN: std::cell::Cell<Option<RwSignal<Option<ModalId>>>> = const { std::cell::Cell::new(None) };
}

/// `showModal(id)`.
pub fn show(id: ModalId) {
    if let Some(s) = OPEN.with(|o| o.get()) {
        s.set(Some(id));
    }
}

/// The AnimatedModal shell: backdrop, escape / backdrop click to close, title.
fn animated_modal(open: RwSignal<Option<ModalId>>, id: ModalId, dom_id: &'static str, title: &'static str, class: &'static str, children: impl Fn() -> AnyView + Send + Sync + 'static) -> impl IntoView {
    let close = move || open.set(None);
    view! {
        <Show when=move || open.get() == Some(id)>
            <div id=dom_id class="modalWrapper animatedModalWrapper"
                on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
                on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }
            >
                <div class=format!("modal animatedModal {class}") tabindex="-1">
                    {(!title.is_empty()).then(|| view! { <div class="modalTitle">{title}</div> })}
                    {children()}
                </div>
            </div>
        </Show>
    }
}

/// `PractiseWordsModal.tsx`.
fn practise_words(open: RwSignal<Option<ModalId>>) -> impl IntoView {
    use engine::practise_words::Missed;
    let missed = RwSignal::new(Missed::Words);
    let slow = RwSignal::new(false);
    let can_start = move || missed.get() != Missed::Off || slow.get();
    let group = |title: &'static str, icon: &'static str, description: &'static str, buttons: AnyView| view! {
        <div class="pwGroup">
            <h3 class="pwTitle"><i class=format!("{icon} fas")></i>{title}</h3>
            <div>{description}</div>
            <div class="pwButtons">{buttons}</div>
        </div>
    };
    let missed_button = move |label: &'static str, m: Missed| view! {
        <button type="button" class="button grow" class:active=move || missed.get() == m on:click=move |_| missed.set(m)>{label}</button>
    };
    animated_modal(open, ModalId::PractiseWords, "PractiseWordsModal", "Practice words", "practiseWordsModal", move || {
        view! {
            <form class="pwForm" on:submit=move |e: ev::SubmitEvent| {
                e.prevent_default();
                if !can_start() { return; }
                open.set(None);
                controller::start_practise(missed.get_untracked(), slow.get_untracked());
            }>
                {group("missed", "fa-times", "Include missed words or biwords (which include the previous word).", view! {
                    {missed_button("off", Missed::Off)}
                    {missed_button("words", Missed::Words)}
                    {missed_button("biwords", Missed::Biwords)}
                }.into_any())}
                {group("slow", "fa-tachometer-alt", "Include words which you typed slower than others.", view! {
                    <button type="button" class="button grow" class:active=move || !slow.get() on:click=move |_| slow.set(false)>"off"</button>
                    <button type="button" class="button grow" class:active=move || slow.get() on:click=move |_| slow.set(true)>"on"</button>
                }.into_any())}
                <button type="submit" class="button" disabled=move || !can_start()>"start"</button>
            </form>
        }
        .into_any()
    })
}

const PAGE_SIZE: usize = 100;

/// `getLengthDesc`.
fn length_desc(length: u32) -> &'static str {
    if length < 101 {
        "short"
    } else if length < 301 {
        "medium"
    } else if length < 601 {
        "long"
    } else {
        "thicc"
    }
}

thread_local! {
    /// `searchServiceCache`, per language.
    static SEARCH_CACHE: std::cell::RefCell<std::collections::HashMap<String, std::rc::Rc<engine::search::SearchService>>> =
        Default::default();
}

/// `QuoteSearchModal.tsx` `performSearch`: quote indexes and matched terms.
fn perform_search(language: &str, quotes: &[controller::QuoteRow], text: &str) -> (Vec<usize>, Vec<String>) {
    use engine::search::{escape_html, exact_search, split_exact_queries, SearchService};
    if quotes.is_empty() {
        return (Vec::new(), Vec::new());
    }
    if text.is_empty() {
        return ((0..quotes.len()).collect(), Vec::new());
    }
    let (exact_queries, removed) = split_exact_queries(text);
    let (mut exact_matches, mut exact_terms) = (Vec::new(), Vec::new());
    if !exact_queries.is_empty() {
        let texts: Vec<String> = quotes.iter().map(|q| format!("{}{}", q.text, q.source)).collect();
        (exact_matches, exact_terms) = exact_search(&texts, &exact_queries);
    }
    let service = SEARCH_CACHE.with(|c| {
        c.borrow_mut()
            .entry(language.to_string())
            .or_insert_with(|| {
                let texts: Vec<String> = quotes.iter().map(|q| format!("{} {} {}", q.text, q.id, q.source)).collect();
                let ids: Vec<i64> = quotes.iter().map(|q| q.id).collect();
                std::rc::Rc::new(SearchService::new(&texts, &ids))
            })
            .clone()
    });
    let mut matches = Vec::new();
    let mut terms = Vec::new();
    if !exact_matches.is_empty() || removed == text {
        let ids: Vec<i64> = exact_matches.iter().map(|i: &usize| quotes[*i].id).collect();
        let r = service.query(&removed, &ids);
        matches = r.results;
        for m in exact_matches {
            if !matches.contains(&m) {
                matches.push(m);
            }
        }
        terms = exact_terms.iter().map(|t| escape_regexp_literal(t)).chain(r.matched_terms).collect();
    }
    (matches, terms.iter().map(|t| escape_html(t)).collect())
}

/// Exact terms are regex-escaped upstream; highlighting here matches literally.
fn escape_regexp_literal(s: &str) -> String {
    s.to_string()
}

/// `QuoteSearchModal.tsx`.
fn quote_search(open: RwSignal<Option<ModalId>>, ui: Ui) -> impl IntoView {
    use crate::slim_select::{slim_select_with, SsData, SsOption};
    let quotes = RwSignal::new(Vec::<controller::QuoteRow>::new());
    let language = RwSignal::new(String::new());
    let rtl = RwSignal::new(false);
    let search_text = RwSignal::new(String::new());
    let debounced = RwSignal::new(String::new());
    let page = RwSignal::new(1usize);
    let length_filter = RwSignal::new(Vec::<String>::new());
    let custom = RwSignal::new(None::<(u32, u32)>);
    let results = RwSignal::new((Vec::<usize>::new(), Vec::<String>::new()));
    let input_ref: NodeRef<leptos::html::Input> = NodeRef::new();

    // beforeShow / afterShow
    Effect::new(move |_| {
        if open.get() != Some(ModalId::QuoteSearch) {
            return;
        }
        search_text.set(String::new());
        debounced.set(String::new());
        page.set(1);
        length_filter.set(Vec::new());
        custom.set(None);
        let _ = set_timeout(move || if let Some(i) = input_ref.get_untracked() { let _ = i.focus(); }, std::time::Duration::ZERO);
        wasm_bindgen_futures::spawn_local(async move {
            if let Some((lang, rows, is_rtl)) = controller::quote_search_data().await {
                language.set(lang);
                rtl.set(is_rtl);
                quotes.set(rows);
                let r = quotes.with_untracked(|q| perform_search(&language.get_untracked(), q, &debounced.get_untracked()));
                results.set(r);
            }
        });
    });
    // createDebouncedEffectOn(250, searchText)
    Effect::new(move |prev: Option<()>| {
        let text = search_text.get();
        if prev.is_none() {
            return;
        }
        let _ = set_timeout(
            move || {
                if search_text.get_untracked() == text {
                    debounced.set(text.clone());
                    page.set(1);
                    let r = quotes.with_untracked(|q| perform_search(&language.get_untracked(), q, &text));
                    results.set(r);
                }
            },
            std::time::Duration::from_millis(250),
        );
    });
    // selecting "custom" asks for the word range
    Effect::new(move |_| {
        let lengths = length_filter.get();
        if !lengths.iter().any(|l| l == "4") {
            custom.set(None);
        } else if custom.get_untracked().is_none() {
            let number = |p: &str| crate::simple_modal::SimpleInput { label: None, placeholder: p.into(), init: String::new(), number: true };
            crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
                title: "Enter minimum and maximum number of words".into(),
                text: None,
                inputs: vec![number("1"), number("100")],
                button_text: "save".into(),
                live: None,
                note_html: None,
                on_submit: std::sync::Arc::new(move |v: Vec<String>| {
                    let parse = |s: &String| s.trim().parse::<u32>().ok().filter(|n| *n > 0);
                    if let (Some(min), Some(max)) = (v.first().and_then(parse), v.get(1).and_then(parse)) {
                        custom.set(Some((min, max)));
                    }
                }),
            });
        }
    });

    let filtered = Memo::new(move |_| {
        let (indexes, _) = results.get();
        let lengths = length_filter.get();
        let custom = custom.get();
        quotes.with(|q| {
            indexes
                .into_iter()
                .filter(|&i| {
                    if lengths.is_empty() {
                        return true;
                    }
                    let quote = &q[i];
                    let groups: Vec<usize> = lengths.iter().filter(|l| *l != "4").filter_map(|l| l.parse().ok()).collect();
                    groups.contains(&quote.group)
                        || (lengths.iter().any(|l| l == "4") && custom.is_some_and(|(min, max)| quote.length >= min && quote.length <= max))
                })
                .collect::<Vec<usize>>()
        })
    });
    let total_pages = move || filtered.with(|f| f.len().div_ceil(PAGE_SIZE).max(1));
    let page_info = move || {
        let n = filtered.with(Vec::len);
        if n == 0 {
            return "No search results".to_string();
        }
        let start = (page.get() - 1) * PAGE_SIZE + 1;
        let end = (page.get() * PAGE_SIZE).min(n);
        format!("{start} - {end} of {n}")
    };
    let length_options = std::sync::Arc::new(SsData::Flat(
        [("0", "short"), ("1", "medium"), ("2", "long"), ("3", "thicc"), ("4", "custom")]
            .into_iter()
            .map(|(v, t)| SsOption { text: t.into(), value: v.into() })
            .collect(),
    ));
    let _ = ui;

    animated_modal(open, ModalId::QuoteSearch, "QuoteSearchModal", "", "quoteSearchModal", move || {
        let length_options = length_options.clone();
        view! {
            <div class="qsHeader"><div class="modalTitle">"Quote search"</div></div>
            <div class="qsFilters">
                <input class="input qsSearch" type="text" placeholder="filter by text, source or id" autocomplete="off" dir="auto" maxlength="200"
                    node_ref=input_ref prop:value=move || search_text.get() on:input=move |e| search_text.set(event_target_value(&e))/>
                <div class="qsLength">
                    {slim_select_with(length_options, true, 0, Some("filter by length"), false,
                        move || length_filter.get(), move |v| length_filter.set(v))}
                </div>
            </div>
            <div class="qsList" dir=move || rtl.get().then_some("rtl")>
                {move || {
                    let terms = results.with(|r| r.1.clone());
                    let start = (page.get() - 1) * PAGE_SIZE;
                    let indexes: Vec<usize> = filtered.with(|f| f.iter().skip(start).take(PAGE_SIZE).copied().collect());
                    quotes.with(|q| {
                        indexes
                            .into_iter()
                            .map(|i| {
                                let quote = q[i].clone();
                                let id = quote.id;
                                let hl = |s: &str| engine::search::highlight_matches(&engine::search::escape_html(s), &terms);
                                view! {
                                    <div class="qsItem" on:click=move |_| { open.set(None); controller::apply_quote(id); }>
                                        <div class="qsText" dir="auto" inner_html=hl(&quote.text)></div>
                                        <div class="qsMeta">
                                            <div class="qsField"><div class="qsLabel">"id"</div><span inner_html=hl(&quote.id.to_string())></span></div>
                                            <div class="qsField"><div class="qsLabel">"length"</div>{length_desc(quote.length)}</div>
                                            <div class="qsSource"><div class="qsField grow"><div class="qsLabel">"source"</div><span inner_html=hl(&quote.source)></span></div></div>
                                        </div>
                                    </div>
                                }
                            })
                            .collect_view()
                    })
                }}
            </div>
            <div class="qsPager">
                <button type="button" class="button qsPrev" disabled=(move || page.get() <= 1) on:click=move |_| page.update(|p| *p -= 1)>
                    <i class="fa-chevron-left fas fa-fw"></i>
                </button>
                <div class="qsInfo">{page_info}</div>
                <button type="button" class="button qsNext" disabled=(move || page.get() >= total_pages()) on:click=move |_| page.update(|p| *p += 1)>
                    <i class="fa-chevron-right fas fa-fw"></i>
                </button>
            </div>
        }
        .into_any()
    })
}

/// `ContactModal.tsx`.
fn contact(open: RwSignal<Option<ModalId>>) -> impl IntoView {
    let mail = |text: &'static str, icon: &'static str, href: &'static str| view! {
        <a class="button contactButton" href=href><i class=format!("{icon} fas fa-fw")></i>{text}</a>
    };
    animated_modal(open, ModalId::Contact, "ContactModal", "Contact", "contactModal", move || {
        view! {
            <div>
                "Feel free to send an email to contact@monkeytype.com. For business inquiries, email jack@monkeytype.com (the buttons below will open the default mail client)."
                <br/><br/>
                "Please "<span class="textError">"do not send"</span>" requests to delete account, update email, update name or clear personal bests - you can do that in the "
                <a href="#" on:click=move |e: ev::MouseEvent| e.prevent_default()>"account settings"</a>" page."
            </div>
            <div class="contactButtons">
                {mail("Question", "fa-question-circle", "mailto:contact@monkeytype.com?subject=[Question] ")}
                {mail("Feedback", "fa-comment-dots", "mailto:contact@monkeytype.com?subject=[Feedback] ")}
                {mail("Bug Report", "fa-bug", "mailto:support@monkeytype.com?subject=[Bug] ")}
                {mail("Account Help", "fa-user-circle", "mailto:support@monkeytype.com?subject=[Account] ")}
                {mail("Business Inquiry", "fa-briefcase", "mailto:jack@monkeytype.com?subject=[Business] ")}
                {mail("Other", "fa-ellipsis-h", "mailto:contact@monkeytype.com?subject=[Other] ")}
            </div>
        }
        .into_any()
    })
}

/// `SupportModal.tsx`.
fn support(open: RwSignal<Option<ModalId>>) -> impl IntoView {
    let opener = StoredValue::new(use_context::<crate::app::CommandLineOpener>());
    let link = |text: &'static str, icon: &'static str, href: &'static str| view! {
        <a class="button supportButton" href=href target="_blank" rel="noreferrer noopener">
            <i class=format!("{icon} fa-fw") style="font-size: 2em"></i>{text}
        </a>
    };
    animated_modal(open, ModalId::Support, "SupportModal", "Support Monkeytype", "supportModal", move || {
        view! {
            <div>"Thank you so much for thinking about supporting this project. It would not be possible without you and your continued support. "<i class="fa-heart fas"></i></div>
            <div class="supportButtons">
                <button type="button" class="button supportButton" on:click=move |_| {
                    open.set(None);
                    if let Some(o) = opener.get_value() { (o.0)("ads") }
                }>
                    <i class="fa-ad fas fa-fw" style="font-size: 2em"></i>"Enable Ads"
                </button>
                {link("Donate", "fa-donate fas", "https://ko-fi.com/monkeytype")}
                {link("Join Patreon", "fa-patreon fab", "https://www.patreon.com/monkeytype")}
                {link("Buy Merch", "fa-tshirt fas", "https://monkeytype.store")}
            </div>
        }
        .into_any()
    })
}

/// `MobileTestConfigModal.tsx`.
fn mobile_test_config(open: RwSignal<Option<ModalId>>, ui: Ui) -> impl IntoView {
    use engine::config::Mode;
    let cfg = ui.config;
    let custom_open = use_context::<crate::app::CustomTextOpen>().map(|c| c.0);
    let punct_disabled = move || cfg.with(|c| matches!(c.mode, Mode::Quote | Mode::Zen));
    let mc = move |text: String, active: Signal<bool>, disabled: Signal<bool>, f: std::sync::Arc<dyn Fn(ev::MouseEvent) + Send + Sync>| view! {
        <button type="button" class="button" class:active=move || active.get() disabled=move || disabled.get() on:click=move |e| f(e)>{text}</button>
    };
    let no = Signal::derive(|| false);
    animated_modal(open, ModalId::MobileTestConfig, "MobileTestConfigModal", "", "mobileTestConfigModal", move || {
        let quote_lengths: [(&'static str, &'static str); 6] =
            [("all", "all"), ("0", "short"), ("1", "medium"), ("2", "long"), ("3", "thicc"), ("-2", "search")];
        view! {
            <div class="mcGroup">
                {mc("punctuation".into(), Signal::derive(move || cfg.with(|c| c.punctuation) && !punct_disabled()), Signal::derive(punct_disabled),
                    std::sync::Arc::new(|_| controller::set_config(|c| c.punctuation = !c.punctuation)))}
                {mc("numbers".into(), Signal::derive(move || cfg.with(|c| c.numbers) && !punct_disabled()), Signal::derive(punct_disabled),
                    std::sync::Arc::new(|_| controller::set_config(|c| c.numbers = !c.numbers)))}
            </div>
            <div class="separatorLine"></div>
            <div class="mcGroup">
                {[(Mode::Time, "time"), (Mode::Words, "words"), (Mode::Quote, "quote"), (Mode::Zen, "zen"), (Mode::Custom, "custom")].into_iter().map(|(m, label)| {
                    mc(label.into(), Signal::derive(move || cfg.with(|c| c.mode == m)), no, std::sync::Arc::new(move |_| {
                        if cfg.with_untracked(|c| c.mode != m) {
                            controller::set_config(move |c| c.set_with_overrides("mode", |c| c.mode = m));
                        }
                    }))
                }).collect_view()}
            </div>
            <div class="separatorLine"></div>
            <Show when=move || cfg.with(|c| c.mode != Mode::Zen)>
                <div class="mcGroup">
                    <Show when=move || cfg.with(|c| c.mode == Mode::Time)>
                        {[15u32, 30, 60, 120].into_iter().map(|t| mc(t.to_string(), Signal::derive(move || cfg.with(|c| c.time == t)), no,
                            std::sync::Arc::new(move |_| controller::set_config(move |c| c.time = t)))).collect_view()}
                        {mc("custom".into(), no, no, std::sync::Arc::new(|_| controller::show_test_duration_modal()))}
                    </Show>
                    <Show when=move || cfg.with(|c| c.mode == Mode::Words)>
                        {[10u32, 25, 50, 100].into_iter().map(|w| mc(w.to_string(), Signal::derive(move || cfg.with(|c| c.words == w)), no,
                            std::sync::Arc::new(move |_| controller::set_config(move |c| c.words = w)))).collect_view()}
                        {mc("custom".into(), no, no, std::sync::Arc::new(|_| controller::show_word_amount_modal()))}
                    </Show>
                    <Show when=move || cfg.with(|c| c.mode == Mode::Quote)>
                        {quote_lengths.into_iter().map(|(value, label)| {
                            let active = Signal::derive(move || cfg.with(|c| {
                                let mut q = c.quote_length.clone();
                                q.sort();
                                match value {
                                    "all" => q == vec![0, 1, 2, 3],
                                    "-2" => q == vec![-2],
                                    v => v.parse::<i32>().is_ok_and(|n| c.quote_length.contains(&n)),
                                }
                            }));
                            mc(label.into(), active, no, std::sync::Arc::new(move |e: ev::MouseEvent| match value {
                                "all" => controller::set_config(|c| c.quote_length = vec![0, 1, 2, 3]),
                                "-2" => show(ModalId::QuoteSearch),
                                v => {
                                    let len: i32 = v.parse().unwrap_or(0);
                                    let shift = e.shift_key();
                                    controller::set_config(move |c| {
                                        if shift { c.quote_length.push(len) } else { c.quote_length = vec![len] }
                                    });
                                }
                            }))
                        }).collect_view()}
                    </Show>
                    <Show when=move || cfg.with(|c| c.mode == Mode::Custom)>
                        {mc("change".into(), no, no, std::sync::Arc::new(move |_| {
                            open.set(None);
                            if let Some(c) = custom_open { c.set(true) }
                        }))}
                    </Show>
                </div>
                <div class="separatorLine"></div>
            </Show>
            <div class="mcGroup">
                {mc("share".into(), no, no, std::sync::Arc::new(move |_| ui.notify("Sharing test settings is not ported yet".into())))}
            </div>
        }
        .into_any()
    })
}

/// All modals in this file.
#[component]
pub fn Modals() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let open = RwSignal::new(None::<ModalId>);
    OPEN.with(|o| o.set(Some(open)));
    view! {
        {practise_words(open)}
        {quote_search(open, ui)}
        {contact(open)}
        {support(open)}
        {mobile_test_config(open, ui)}
    }
}
