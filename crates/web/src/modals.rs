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
    ShareTestSettings,
    SaveCustomText,
    SavedTexts,
    WordFilter,
    CustomGenerator,
}

thread_local! {
    static OPEN: std::cell::Cell<Option<RwSignal<Option<ModalId>>>> = const { std::cell::Cell::new(None) };
    static CHAIN: std::cell::Cell<Option<CustomTextChain>> = const { std::cell::Cell::new(None) };
}

/// `CustomTextIncomingData`: what a chained modal hands back to the custom
/// text modal.
#[derive(Clone, Debug, PartialEq)]
pub struct CtIncoming {
    pub text: Option<String>,
    pub split_text: Option<Vec<String>>,
    pub set: bool,
    pub long: bool,
    pub pipe_delimiter: Option<bool>,
}

/// The custom text modal's chain: its open flag, whether it is being shown
/// again by a closing child modal, the child's data and the text to save.
#[derive(Clone, Copy)]
pub struct CustomTextChain {
    pub open: RwSignal<bool>,
    pub chained: RwSignal<bool>,
    pub incoming: RwSignal<Option<CtIncoming>>,
    pub to_save: RwSignal<(Vec<String>, bool)>,
}

impl CustomTextChain {
    pub fn register(open: RwSignal<bool>) -> Self {
        let chain = Self {
            open,
            chained: RwSignal::new(false),
            incoming: RwSignal::new(None),
            to_save: RwSignal::new((Vec::new(), false)),
        };
        CHAIN.with(|c| c.set(Some(chain)));
        chain
    }

    /// `showModal(child)` from the custom text modal: hides it until the child closes.
    pub fn show_child(&self, id: ModalId) {
        self.open.set(false);
        show(id);
    }
}

fn is_custom_text_child(id: ModalId) -> bool {
    matches!(id, ModalId::SaveCustomText | ModalId::SavedTexts | ModalId::WordFilter | ModalId::CustomGenerator)
}

/// `hideModal(id)`: a chained modal goes back to its parent.
fn close_modal(open: RwSignal<Option<ModalId>>, id: ModalId) {
    open.set(None);
    if is_custom_text_child(id)
        && let Some(chain) = CHAIN.with(|c| c.get())
    {
        chain.chained.set(true);
        chain.open.set(true);
    }
}

/// `showModal(id)`.
pub fn show(id: ModalId) {
    if let Some(s) = OPEN.with(|o| o.get()) {
        s.set(Some(id));
    }
}

/// A modal element that takes focus once mounted, like `dialog.showModal()`,
/// so escape reaches the modal's key handler. A focused input inside the
/// modal keeps its focus. Like a modal dialog, escape still closes it when
/// focus has left it (eg. the focused button was re-rendered): the key goes
/// to the modal instead of the page.
pub(crate) fn focus_on_mount() -> NodeRef<leptos::html::Div> {
    use wasm_bindgen::JsCast;
    let modal = NodeRef::<leptos::html::Div>::new();
    let listener = wasm_bindgen::closure::Closure::<dyn Fn(web_sys::KeyboardEvent)>::new(move |e: web_sys::KeyboardEvent| {
        if e.key() != "Escape" {
            return;
        }
        let Some(el) = modal.get_untracked() else { return };
        let el: web_sys::HtmlElement = el.into();
        if !el.is_connected() {
            return;
        }
        let inside = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.active_element())
            .is_some_and(|a| el.contains(Some(&a)) || el.parent_element().is_some_and(|p| p.is_same_node(Some(&a))));
        if inside {
            return;
        }
        e.prevent_default();
        e.stop_immediate_propagation();
        let _ = el.focus();
        let init = web_sys::KeyboardEventInit::new();
        init.set_key("Escape");
        init.set_bubbles(true);
        if let Ok(ev) = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init) {
            let _ = el.dispatch_event(&ev);
        }
    });
    if let Some(w) = web_sys::window() {
        let _ = w.add_event_listener_with_callback_and_bool("keydown", listener.as_ref().unchecked_ref(), true);
    }
    let listener = StoredValue::new_local(listener);
    on_cleanup(move || {
        if let Some(w) = web_sys::window() {
            listener.try_with_value(|l| {
                let _ = w.remove_event_listener_with_callback_and_bool("keydown", l.as_ref().unchecked_ref(), true);
            });
        }
    });
    Effect::new(move |_| {
        if let Some(el) = modal.get() {
            let inside = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.active_element())
                .is_some_and(|a| el.contains(Some(&a)));
            if !inside {
                let _ = el.focus();
            }
        }
    });
    modal
}

/// The AnimatedModal shell: backdrop, escape / backdrop click to close, title.
fn animated_modal(open: RwSignal<Option<ModalId>>, id: ModalId, dom_id: &'static str, title: &'static str, class: &'static str, children: impl Fn() -> AnyView + Send + Sync + 'static) -> impl IntoView {
    let close = move || close_modal(open, id);
    let modal = focus_on_mount();
    view! {
        <Show when=move || open.get() == Some(id)>
            <div id=dom_id class="modalWrapper animatedModalWrapper"
                on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
                on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }
            >
                <div node_ref=modal class=format!("modal animatedModal {class}") tabindex="-1">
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
    let favorites_only = RwSignal::new(false);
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
        favorites_only.set(false);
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
            let number = |p: &str| crate::simple_modal::SimpleInput { label: None, placeholder: p.into(), init: String::new(), kind: crate::simple_modal::InputKind::Number };
            crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
                title: "Enter minimum and maximum number of words".into(),
                text: None,
                inputs: vec![number("1"), number("100")],
                button_text: "save".into(),
                live: None,
                note_html: None,
                check: None,
                valid: None,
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
        let favorites_only = favorites_only.get();
        let lang = language.get();
        quotes.with(|q| {
            indexes
                .into_iter()
                .filter(|&i| !favorites_only || crate::quotes_ui::is_favorite(&crate::quotes_ui::quote_of(&lang, &q[i])))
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
            <div class="qsHeader">
                <div class="modalTitle">"Quote search"</div>
                <div class="grid gap-2">
                    <Show when=crate::account::is_authenticated>
                        {crate::tags::button(Some("Submit a quote".into()), Some("fa-plus"), Signal::stored(false), "", move || crate::quotes_ui::open_submit(open))}
                    </Show>
                    <Show when=crate::quotes_ui::is_quote_mod>
                        {crate::tags::button(Some("Approve quotes".into()), Some("fa-check"), Signal::stored(false), "", move || crate::quotes_ui::open_approve(open))}
                    </Show>
                </div>
            </div>
            <div class="qsFilters">
                <input class="input qsSearch" type="text" placeholder="filter by text, source or id" autocomplete="off" dir="auto" maxlength="200"
                    node_ref=input_ref prop:value=move || search_text.get() on:input=move |e| search_text.set(event_target_value(&e))/>
                <div class="qsLength">
                    {slim_select_with(length_options, true, 0, Some("filter by length"), false,
                        move || length_filter.get(), move |v| length_filter.set(v))}
                </div>
                <Show when=crate::account::is_authenticated>
                    {crate::tags::button(None, Some("fa-heart fa-fw"), Signal::derive(move || favorites_only.get()), "", move || favorites_only.update(|f| *f = !*f))}
                </Show>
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
                                let full = crate::quotes_ui::quote_of(&language.get_untracked(), &quote);
                                let is_fav = RwSignal::new(crate::account::is_authenticated() && crate::quotes_ui::is_favorite(&full));
                                let (f1, f2) = (full.clone(), full);
                                let balloon_pos = if rtl.get_untracked() { "right" } else { "left" };
                                let hl = |s: &str| engine::search::highlight_matches(&engine::search::escape_html(s), &terms);
                                view! {
                                    <div class="qsItem" on:click=move |_| { open.set(None); controller::apply_quote(id); }>
                                        <div class="qsText" dir="auto" inner_html=hl(&quote.text)></div>
                                        <div class="qsMeta">
                                            <div class="qsField"><div class="qsLabel">"id"</div><span inner_html=hl(&quote.id.to_string())></span></div>
                                            <div class="qsField"><div class="qsLabel">"length"</div>{length_desc(quote.length)}</div>
                                            <div class="qsSource">
                                                <div class="qsField grow"><div class="qsLabel">"source"</div><span inner_html=hl(&quote.source)></span></div>
                                                {crate::account::is_authenticated().then(|| view! {
                                                    <div class="flex shrink">
                                                        <button type="button" class=crate::account_page::button_class(crate::account_page::Variant::Text, false, false, "")
                                                            aria-label="Report quote" data-balloon-pos=balloon_pos
                                                            on:click=move |e: ev::MouseEvent| { e.stop_propagation(); open.set(None); crate::quotes_ui::show_report(f1.clone()); }>
                                                            <i class="fas fa-flag"></i>
                                                        </button>
                                                        <button type="button" class=crate::account_page::button_class(crate::account_page::Variant::Text, false, false, "")
                                                            aria-label="Favorite quote" data-balloon-pos=balloon_pos
                                                            on:click=move |e: ev::MouseEvent| {
                                                                e.stop_propagation();
                                                                let q = f2.clone();
                                                                is_fav.update(|f| *f = !*f);
                                                                leptos::task::spawn_local(async move {
                                                                    if !crate::quotes_ui::toggle_favorite(q).await {
                                                                        is_fav.update(|f| *f = !*f);
                                                                    }
                                                                });
                                                            }>
                                                            <i class=move || format!("{} fa-heart", if is_fav.get() { "fas" } else { "far" })></i>
                                                        </button>
                                                    </div>
                                                })}
                                            </div>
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
                <a href="/account-settings" on:click=move |e: ev::MouseEvent| {
                    e.prevent_default();
                    close_modal(open, ModalId::Contact);
                    crate::controller::show_page(crate::view_model::Page::AccountSettings);
                }>"account settings"</a>" page."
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
    let link = |text: &'static str, icon: &'static str, href: &'static str| view! {
        <a class="button supportButton" href=href target="_blank" rel="noreferrer noopener">
            <i class=format!("{icon} fa-fw") style="font-size: 2em"></i>{text}
        </a>
    };
    animated_modal(open, ModalId::Support, "SupportModal", "Support Monkeytype", "supportModal", move || {
        view! {
            <div>"Thank you so much for thinking about supporting this project. It would not be possible without you and your continued support. "<i class="fa-heart fas"></i></div>
            <div class="supportButtons">
                {link("Donate", "fa-donate fas", "https://ko-fi.com/monkeytype")}
                {link("Join Patreon", "fa-patreon fab", "https://www.patreon.com/monkeytype")}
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
                {mc("share".into(), no, no, std::sync::Arc::new(move |_| show(ModalId::ShareTestSettings)))}
            </div>
        }
        .into_any()
    })
}

/// `ShareTestSettings.tsx`.
fn share_test_settings(open: RwSignal<Option<ModalId>>, ui: Ui) -> impl IntoView {
    use engine::config::Mode;
    use serde_json::{json, Value};
    let cfg = ui.config;
    let [mode, mode2, custom_text, punctuation, numbers, language, difficulty, funbox] = std::array::from_fn::<_, 8, _>(|_| RwSignal::new(false));
    // reset the form whenever it opens
    Effect::new(move |_| {
        if open.get() == Some(ModalId::ShareTestSettings) {
            for s in [mode, mode2, custom_text, punctuation, numbers, language, difficulty, funbox] {
                s.set(false);
            }
        }
    });
    let context = Memo::new(move |_| {
        open.track();
        cfg.track();
        controller::share_context()
    });
    let url = move || {
        let c = cfg.get();
        let (m2, ct) = context.get();
        let mode_str = match c.mode { Mode::Time => "time", Mode::Words => "words", Mode::Quote => "quote", Mode::Zen => "zen", Mode::Custom => "custom" };
        controller::build_share_link([
            mode.get().then(|| json!(mode_str)),
            mode2.get().then(|| json!(m2)),
            custom_text.get().then(|| serde_json::to_value(&ct).unwrap_or(Value::Null)),
            punctuation.get().then(|| json!(c.punctuation)),
            numbers.get().then(|| json!(c.numbers)),
            language.get().then(|| json!(c.language)),
            difficulty.get().then(|| serde_json::to_value(c.difficulty).unwrap_or(Value::Null)),
            funbox.get().then(|| json!(c.funbox)),
        ])
    };
    let capitalize = |s: &str| {
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    let checkbox = move |sig: RwSignal<bool>, title: &'static str, sub: Signal<String>, indent: bool, disabled: Signal<bool>| view! {
        <div>
            <label class="checkboxRow" class:indent=indent class:disabledRow=move || disabled.get()>
                <input type="checkbox" class="hidden" prop:checked=move || sig.get()
                    on:change=move |e| sig.set(event_target_checked(&e))/>
                <div class="checkboxBox"><i class="fa-check fas" class:checked=move || sig.get()></i></div>
                <div>
                    <div>{title}</div>
                    <div class="checkboxSub">{move || sub.get()}</div>
                </div>
            </label>
        </div>
    };
    // unchecking mode clears mode2 and custom text
    Effect::new(move |_| {
        if !mode.get() {
            mode2.set(false);
            custom_text.set(false);
        }
    });
    let no = Signal::derive(|| false);
    animated_modal(open, ModalId::ShareTestSettings, "ShareTestSettingsModal", "Share test settings", "shareModal", move || {
        let mode_sub = Signal::derive(move || {
            capitalize(match cfg.with(|c| c.mode) { Mode::Time => "time", Mode::Words => "words", Mode::Quote => "quote", Mode::Zen => "zen", Mode::Custom => "custom" })
        });
        let mode2_sub = Signal::derive(move || {
            let (m2, _) = context.get();
            let m = cfg.with(|c| c.mode);
            let mut out = if m == Mode::Quote { "Quote ID ".to_string() } else { String::new() };
            out += &capitalize(if m2.is_empty() { "none" } else { &m2 });
            match m {
                Mode::Time => out += " seconds",
                Mode::Words => out += " words",
                _ => {}
            }
            out
        });
        let ct_sub = Signal::derive(move || {
            let (_, ct) = context.get();
            let mode = serde_json::to_value(ct.mode).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            let limit = serde_json::to_value(ct.limit_mode).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            format!("{} {}, {mode} mode, {} {limit} limit", ct.text.len(), if ct.pipe_delimiter { "sections" } else { "words" }, ct.limit_value)
        });
        let not_mode = Signal::derive(move || !mode.get());
        view! {
            {checkbox(mode, "Mode", mode_sub, false, no)}
            <Show when=move || cfg.with(|c| c.mode == Mode::Custom)>
                {checkbox(custom_text, "Custom text", ct_sub, true, not_mode)}
            </Show>
            <Show when=move || cfg.with(|c| c.mode != Mode::Custom && c.mode != Mode::Zen)>
                {checkbox(mode2, "Mode2", mode2_sub, true, not_mode)}
            </Show>
            <Show when=move || cfg.with(|c| c.mode != Mode::Zen)>
                {checkbox(punctuation, "Punctuation", Signal::derive(move || if cfg.with(|c| c.punctuation) { "enabled".into() } else { "disabled".into() }), false, no)}
                {checkbox(numbers, "Numbers", Signal::derive(move || if cfg.with(|c| c.numbers) { "enabled".into() } else { "disabled".into() }), false, no)}
                {checkbox(language, "Language", Signal::derive(move || cfg.with(|c| c.language.clone())), false, no)}
                {checkbox(difficulty, "Difficulty", Signal::derive(move || cfg.with(|c| serde_json::to_value(c.difficulty).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default())), false, no)}
            </Show>
            {checkbox(funbox, "Funbox", Signal::derive(move || cfg.with(|c| if c.funbox.is_empty() { "none".into() } else { c.funbox.join(", ") })), false, no)}
            <textarea class="shareUrl" placeholder="url" readonly prop:value=url
                on:click=move |e: ev::MouseEvent| {
                    use wasm_bindgen::JsCast;
                    if let Some(t) = e.target().and_then(|t| t.dyn_into::<web_sys::HtmlTextAreaElement>().ok()) { t.select() }
                }></textarea>
            <button type="button" class="button" on:click=move |_| {
                let link = url();
                let promise = web_sys::window().map(|w| w.navigator().clipboard().write_text(&link));
                wasm_bindgen_futures::spawn_local(async move {
                    let ok = match promise {
                        Some(p) => wasm_bindgen_futures::JsFuture::from(p).await.is_ok(),
                        None => false,
                    };
                    ui.notify(if ok { "URL copied to clipboard".into() } else { "Failed to copy URL".into() });
                });
            }><i class="fa-copy fas"></i>"copy to clipboard"</button>
            <Show when=(move || url().len() > 2000)>
                <div class="shareWarning"><i class="fa-exclamation-triangle fas"></i><span>"The URL is over 2000 characters long - it might not work"</span></div>
            </Show>
        }
        .into_any()
    })
}

/// `ui/form/Checkbox.tsx`.
fn form_checkbox(sig: RwSignal<bool>, label: &'static str) -> impl IntoView {
    view! {
        <label class="checkboxRow">
            <input type="checkbox" class="hidden" prop:checked=move || sig.get() on:change=move |e| sig.set(event_target_checked(&e))/>
            <div class="checkboxBox"><i class="fa-check fas" class:checked=move || sig.get()></i></div>
            <div>{label}</div>
        </label>
    }
}

/// `ui/form/LabeledField.tsx`.
fn labeled(label: &'static str, children: AnyView) -> impl IntoView {
    view! {
        <div class="labeledField">
            <div class="labeledFieldLabel">{label}</div>
            {children}
        </div>
    }
}

fn text_input(sig: RwSignal<String>, placeholder: &'static str, number: bool, disabled: Signal<bool>) -> impl IntoView {
    view! {
        <input class="input" type=(if number { "number" } else { "text" }) placeholder=placeholder autocomplete="off"
            disabled=move || disabled.get()
            prop:value=move || sig.get() on:input=move |e| sig.set(event_target_value(&e))/>
    }
}

/// `nameSchema` in SaveCustomTextModal.tsx, then the duplicate check.
fn custom_text_name_error(name: &str, long: bool) -> Option<&'static str> {
    if name.is_empty() {
        return Some("Name is required");
    }
    if name.encode_utf16().count() > 32 {
        return Some("Name must be 32 characters or less");
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c.is_whitespace() || c == '-') {
        return Some("Name can only contain letters, numbers, spaces, underscores and hyphens");
    }
    if controller::saved_text_names(long).iter().any(|n| n == name) {
        return Some("Duplicate name");
    }
    None
}

/// `SaveCustomTextModal.tsx`.
fn save_custom_text(open: RwSignal<Option<ModalId>>, ui: Ui) -> impl IntoView {
    let name = RwSignal::new(String::new());
    let is_long = RwSignal::new(false);
    let touched = RwSignal::new(false);
    // beforeShow: form.reset()
    Effect::new(move |_| {
        if open.get() == Some(ModalId::SaveCustomText) {
            name.set(String::new());
            is_long.set(false);
            touched.set(false);
        }
    });
    let error = move || custom_text_name_error(&name.get(), is_long.get());
    animated_modal(open, ModalId::SaveCustomText, "SaveCustomTextModal", "Save custom text", "ctToolModal saveCustomTextModal", move || {
        view! {
            <form class="ctToolForm" on:submit=move |e: ev::SubmitEvent| {
                e.prevent_default();
                if error().is_some() { touched.set(true); return; }
                let Some(chain) = CHAIN.with(|c| c.get()) else { return };
                let (words, pipe) = chain.to_save.get_untracked();
                if words.is_empty() {
                    ui.notify("Custom text can't be empty".into());
                    return;
                }
                let (n, long) = (name.get_untracked(), is_long.get_untracked());
                if controller::saved_text_save(&n, &words, long, pipe) {
                    controller::set_custom_text_indicator(Some((n, long)));
                    ui.notify("Custom text saved".into());
                    close_modal(open, ModalId::SaveCustomText);
                } else {
                    ui.notify_error("Error saving custom text".into());
                }
            }>
                <div class="fieldWithError">
                    <input class="input" type="text" placeholder="name" autocomplete="off" autofocus
                        prop:value=move || name.get() on:input=move |e| { name.set(event_target_value(&e)); touched.set(true); }/>
                    <Show when=move || touched.get() && error().is_some()>
                        <div class="fieldError">{move || error().unwrap_or_default()}</div>
                    </Show>
                </div>
                {form_checkbox(is_long, "Long text (book mode)")}
                <div class="textXsSub">"Disables editing this text but allows you to save progress by pressing shift + enter or bailing out. You can then load this text again to continue where you left off."</div>
                <button type="submit" class="button" disabled=move || error().is_some()>"save"</button>
            </form>
        }
        .into_any()
    })
}

/// SavedTextsModal `getSavedText`.
fn saved_text_string(name: &str, long: bool) -> String {
    let mut words = controller::saved_text_words(name, long);
    if long {
        let progress = controller::saved_text_progress(name).min(words.len());
        words.drain(..progress);
    }
    let pipe = controller::saved_text(name, long).is_some_and(|t| t.is_pipe_delimiter);
    words.join(if pipe { "|" } else { " " })
}

/// `SavedTextsModal.tsx`.
fn saved_texts(open: RwSignal<Option<ModalId>>, ui: Ui) -> impl IntoView {
    let names = RwSignal::new(Vec::<String>::new());
    let long_names = RwSignal::new(Vec::<String>::new());
    let progress_tick = RwSignal::new(0u32);
    let refresh = move || {
        names.set(controller::saved_text_names(false));
        long_names.set(controller::saved_text_names(true));
        progress_tick.update(|t| *t += 1);
    };
    Effect::new(move |_| {
        if open.get() == Some(ModalId::SavedTexts) {
            refresh();
        }
    });
    let pick = move |name: String, long: bool| {
        controller::set_custom_text_indicator(Some((name.clone(), long)));
        let text = saved_text_string(&name, long);
        let pipe = controller::saved_text(&name, long).is_some_and(|t| t.is_pipe_delimiter);
        if let Some(chain) = CHAIN.with(|c| c.get()) {
            chain.incoming.set(Some(CtIncoming { text: Some(text), split_text: None, set: true, long, pipe_delimiter: Some(pipe) }));
        }
        close_modal(open, ModalId::SavedTexts);
    };
    let delete = move |name: String, long: bool| {
        crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
            title: "Delete custom text".into(),
            text: Some(format!("Are you sure you want to delete custom text {name}?")),
            inputs: Vec::new(),
            button_text: "delete".into(),
            live: None,
            note_html: None,
            check: None,
            valid: None,
            on_submit: std::sync::Arc::new(move |_| {
                controller::saved_text_delete(&name, long);
                controller::set_custom_text_indicator(None);
                refresh();
                ui.notify("Custom text deleted".into());
            }),
        });
    };
    let reset = move |name: String| {
        crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
            title: "Reset progress for custom text".into(),
            text: Some(format!("Are you sure you want to reset your progress for custom text {name}?")),
            inputs: Vec::new(),
            button_text: "reset".into(),
            live: None,
            note_html: None,
            check: None,
            valid: None,
            on_submit: std::sync::Arc::new(move |_| {
                controller::reset_long_text_progress(&name);
                refresh();
                ui.notify("Custom text progress reset".into());
            }),
        });
    };
    let download = move |name: String, long: bool| {
        let pipe = controller::saved_text(&name, long).is_some_and(|t| t.is_pipe_delimiter);
        let text = controller::saved_text_words(&name, long).join(if pipe { "|" } else { " " });
        if controller::download_text(&format!("{name}.txt"), &text) {
            ui.notify("custom text downloaded".into());
        } else {
            ui.notify_error("failed to download custom text".into());
        }
    };
    let row = move |name: String, long: bool| {
        let (n1, n2, n3, n4) = (name.clone(), name.clone(), name.clone(), name.clone());
        let has_progress = {
            let n = name.clone();
            move || {
                progress_tick.track();
                controller::saved_text_progress(&n) > 0
            }
        };
        view! {
            <div class="savedTextRow">
                <button type="button" class="button savedTextName" on:click=move |_| pick(n1.clone(), long)>{name}</button>
                {long.then(|| view! {
                    <button type="button" class="button" disabled=move || !has_progress() on:click=move |_| reset(n4.clone())>"reset"</button>
                })}
                <button type="button" class="button" aria-label="download" data-balloon-pos="up" on:click=move |_| download(n2.clone(), long)>
                    <i class="fa-file-download fas fa-fw"></i>
                </button>
                <button type="button" class="button" aria-label="delete" data-balloon-pos="up" on:click=move |_| delete(n3.clone(), long)>
                    <i class="fa-trash fas fa-fw"></i>
                </button>
            </div>
        }
    };
    animated_modal(open, ModalId::SavedTexts, "SavedTextsModal", "Saved texts", "ctToolModal savedTextsModal", move || {
        view! {
            <div class="savedTextList">
                <Show when=move || !names.get().is_empty() fallback=|| view! { <div class="textSub">"No saved custom texts found"</div> }>
                    {move || names.get().into_iter().map(|n| row(n, false)).collect_view()}
                </Show>
            </div>
            <div class="savedTextsLongTitle">"Saved long texts"</div>
            <div class="savedTextList">
                <Show when=move || !long_names.get().is_empty() fallback=|| view! { <div class="textSub">"No saved long custom texts found"</div> }>
                    {move || long_names.get().into_iter().map(|n| row(n, true)).collect_view()}
                </Show>
            </div>
            <div class="separatorLine"></div>
            <div class="savedTextsWarning">"Heads up! These texts are only stored locally. If you switch devices or clear your local browser data they will be lost."</div>
        }
        .into_any()
    })
}

/// `Misc.escapeRegExp`.
fn escape_regexp(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if ".*+?^${}()|[]\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `new RegExp(pattern, flags)`, or the thrown error's message.
fn js_regexp(pattern: &str, flags: &str) -> Result<js_sys::RegExp, String> {
    use wasm_bindgen::JsCast;
    let ctor = js_sys::global().unchecked_into::<js_sys::Object>();
    let ctor = js_sys::Reflect::get(&ctor, &"RegExp".into()).map_err(|_| "RegExp".to_string())?;
    let args = js_sys::Array::of2(&pattern.into(), &flags.into());
    js_sys::Reflect::construct(ctor.unchecked_ref::<js_sys::Function>(), &args)
        .map(|v| v.unchecked_into())
        .map_err(|e| e.dyn_ref::<js_sys::Error>().map(|e| String::from(e.message())).unwrap_or_else(|| "Invalid regular expression".into()))
}

struct FilterForm {
    include: String,
    exclude: String,
    min_length: String,
    max_length: String,
    regex: String,
    exact_match: bool,
}

/// WordFilterModal `filterWordList`.
fn filter_word_list(value: &FilterForm, words: &[String]) -> Result<Vec<String>, String> {
    let exact = value.exact_match;
    // "^/(?<pattern>.*?)/(?<flags>[gimydsuv]*)$"
    let (pattern, flags) = value
        .regex
        .strip_prefix('/')
        .and_then(|rest| {
            let flags_start = rest.trim_end_matches(|c: char| "gimydsuv".contains(c)).len();
            let (body, flags) = rest.split_at(flags_start);
            body.strip_suffix('/').map(|p| (p.to_string(), flags.to_string()))
        })
        .unwrap_or_else(|| (value.regex.clone(), String::new()));
    let reglit = js_regexp(&pattern, &flags)?;
    let ws = |s: &str| s.split_whitespace().collect::<Vec<_>>().join("|");
    let filterin = ws(&escape_regexp(value.include.trim()));
    if exact && filterin.is_empty() {
        return Err("Include field is required for exact match".into());
    }
    let regincl = if exact { js_regexp(&format!("^[{filterin}]+$"), "i")? } else { js_regexp(&filterin, "i")? };
    let filterout = ws(&escape_regexp(value.exclude.trim()));
    let regexcl = js_regexp(&filterout, "i")?;
    let parse = |s: &str, default: f64| if s.is_empty() { default } else { js_sys::Number::parse_int(s, 10) };
    let max = parse(&value.max_length, 999.0);
    let min = parse(&value.min_length, 1.0);
    let mut out = Vec::new();
    for word in words {
        // a /g or /y regex keeps lastIndex between tests, like upstream
        let incl = regincl.test(word);
        let excl = if exact || filterout.is_empty() { false } else { regexcl.test(word) };
        let lit = exact || reglit.test(word);
        let len = word.encode_utf16().count() as f64;
        if incl && !excl && lit && len <= max && len >= min {
            out.push(word.clone());
        }
    }
    Ok(out)
}

/// `WordFilterModal.tsx`.
fn word_filter(open: RwSignal<Option<ModalId>>, ui: Ui) -> impl IntoView {
    use crate::slim_select::{SsData, SsOption, slim_select_with};
    use std::sync::Arc;
    let languages = &*crate::commandline::LANGUAGES;
    let layouts = &*crate::commandline::LAYOUTS;
    let language = RwSignal::new(languages.first().cloned().unwrap_or_default());
    let layout = RwSignal::new(layouts.first().cloned().unwrap_or_default());
    const PRESETS: [(&str, &str); 6] = [
        ("homeKeys", "home keys"),
        ("leftHand", "left hand"),
        ("rightHand", "right hand"),
        ("homeRow", "home row"),
        ("topRow", "top row"),
        ("bottomRow", "bottom row"),
    ];
    let preset = RwSignal::new(PRESETS[0].0.to_string());
    let include = RwSignal::new(String::new());
    let exclude = RwSignal::new(String::new());
    let min_length = RwSignal::new(String::new());
    let max_length = RwSignal::new(String::new());
    let regex = RwSignal::new(String::new());
    let exact = RwSignal::new(false);
    let loading = RwSignal::new(false);
    let language_words = RwSignal::new(None::<(String, Arc<Vec<String>>)>);
    let preview = RwSignal::new(None::<Result<usize, String>>);
    let generation = StoredValue::new(0u32);

    let form = move || FilterForm {
        include: include.get_untracked(),
        exclude: exclude.get_untracked(),
        min_length: min_length.get_untracked(),
        max_length: max_length.get_untracked(),
        regex: regex.get_untracked(),
        exact_match: exact.get_untracked(),
    };
    let load_words = move |lang: String| async move {
        if let Some((l, w)) = language_words.get_untracked()
            && l == lang
        {
            return Some(w);
        }
        let words = Arc::new(controller::language_words(&lang).await?);
        language_words.set(Some((lang, words.clone())));
        Some(words)
    };
    // createResource(language)
    Effect::new(move |_| {
        if open.get() != Some(ModalId::WordFilter) {
            return;
        }
        let lang = language.get();
        leptos::task::spawn_local(async move {
            load_words(lang).await;
        });
    });
    // exact match clears exclude and regex
    Effect::new(move |_| {
        if exact.get() {
            exclude.set(String::new());
            regex.set(String::new());
        }
    });
    // the preview, debounced by 250ms
    Effect::new(move |_| {
        include.track();
        exclude.track();
        min_length.track();
        max_length.track();
        regex.track();
        exact.track();
        let words = language_words.get();
        let generation_now = generation.get_value() + 1;
        generation.set_value(generation_now);
        let _ = set_timeout(
            move || {
                if generation.get_value() != generation_now {
                    return;
                }
                preview.set(words.map(|(_, w)| filter_word_list(&form(), &w).map(|r| r.len())));
            },
            std::time::Duration::from_millis(250),
        );
    });
    let apply_preset = move || {
        let (p, l) = (preset.get_untracked(), layout.get_untracked());
        leptos::task::spawn_local(async move {
            let Some([row2, row3, row4]) = controller::layout_rows(&l).await else { return };
            let slice = |r: &[String], a: usize, b: Option<usize>| -> Vec<String> {
                let b = b.unwrap_or(r.len()).min(r.len());
                r.get(a.min(b)..b).map(|s| s.to_vec()).unwrap_or_default()
            };
            let keys: Vec<String> = match p.as_str() {
                "homeKeys" => [slice(&row3, 0, Some(4)), slice(&row3, 6, Some(10))].concat(),
                "leftHand" => [slice(&row2, 0, Some(5)), slice(&row3, 0, Some(5)), slice(&row4, 0, Some(5))].concat(),
                "rightHand" => [slice(&row2, 5, None), slice(&row3, 5, None), slice(&row4, 4, None)].concat(),
                "homeRow" => row3,
                "topRow" => row2,
                "bottomRow" => row4,
                _ => {
                    ui.notify_error(format!("Preset {p} not found"));
                    return;
                }
            };
            include.set(keys.join(" "));
            exact.set(true);
            exclude.set(String::new());
            regex.set(String::new());
        });
    };
    let submit = move |set: bool| {
        let lang = language.get_untracked();
        loading.set(true);
        leptos::task::spawn_local(async move {
            let words = load_words(lang).await;
            loading.set(false);
            let Some(words) = words else {
                ui.notify_error("Failed to filter language words".into());
                return;
            };
            match filter_word_list(&form(), &words) {
                Err(e) => ui.notify(e),
                Ok(r) if r.is_empty() => ui.notify("No words found".into()),
                Ok(r) => {
                    if let Some(chain) = CHAIN.with(|c| c.get()) {
                        chain.incoming.set(Some(CtIncoming { text: None, split_text: Some(r), set, long: false, pipe_delimiter: None }));
                    }
                    close_modal(open, ModalId::WordFilter);
                }
            }
        });
    };
    let lang_data = Arc::new(SsData::Flat(languages.iter().map(|l| SsOption::underscored(l)).collect()));
    let layout_data = Arc::new(SsData::Flat(layouts.iter().map(|l| SsOption::underscored(l)).collect()));
    let preset_data = Arc::new(SsData::Flat(PRESETS.iter().map(|(v, t)| SsOption { value: v.to_string(), text: t.to_string() }).collect()));
    let no = Signal::derive(|| false);
    let exact_sig = Signal::derive(move || exact.get());
    animated_modal(open, ModalId::WordFilter, "WordFilterModal", "", "ctToolModal wordFilterModal", move || {
        let (lang_data, layout_data, preset_data) = (lang_data.clone(), layout_data.clone(), preset_data.clone());
        view! {
            <form on:submit=move |e: ev::SubmitEvent| e.prevent_default()>
                <fieldset class="ctToolForm" disabled=move || loading.get()>
                    {labeled("language", slim_select_with(lang_data, false, 1, None, true, move || vec![language.get()],
                        move |v| if let Some(l) = v.into_iter().next() { language.set(l) }))}
                    <div class="textXsSub">"You can manually filter words by length, regular expressions, words, or characters (separated by spaces) on the left side. On the right side you can generate filters based on a preset and selected layout."</div>
                    <div class="wfColumns">
                        <div class="ctToolForm wfColumn">
                            <div class="wfLengths">
                                {labeled("min length", text_input(min_length, "", true, no).into_any())}
                                {labeled("max length", text_input(max_length, "", true, no).into_any())}
                            </div>
                            {labeled("regex", text_input(regex, "", false, exact_sig).into_any())}
                            {labeled("include", view! {
                                {text_input(include, "", false, no)}
                                {form_checkbox(exact, "Exact match only")}
                            }.into_any())}
                            {labeled("exclude", text_input(exclude, "", false, exact_sig).into_any())}
                        </div>
                        <div class="separatorLine wfSeparatorV"></div>
                        <div class="separatorLine wfSeparatorH"></div>
                        <div class="ctToolForm wfColumn">
                            {labeled("presets", slim_select_with(preset_data, false, 1, None, true, move || vec![preset.get()],
                                move |v| if let Some(p) = v.into_iter().next() { preset.set(p) }))}
                            {labeled("layout", slim_select_with(layout_data, false, 1, None, true, move || vec![layout.get()],
                                move |v| if let Some(l) = v.into_iter().next() { layout.set(l) }))}
                            <button type="button" class="button" on:click=move |_| apply_preset()>"apply"</button>
                        </div>
                    </div>
                    <div class="wfPreview">{move || match preview.get() {
                        None => "loading words...".to_string(),
                        Some(Err(e)) => e,
                        Some(Ok(n)) => format!("{n} words found"),
                    }}</div>
                    <div class="textXsSub">"\"Set\" replaces the current custom word list with the filter result, \"Add\" appends the filter result to the current custom word list."</div>
                    <div class="ctToolButtons">
                        <button type="button" class="button" on:click=move |_| submit(true)>"set"</button>
                        <button type="button" class="button" on:click=move |_| submit(false)>"add"</button>
                    </div>
                </fieldset>
            </form>
        }
        .into_any()
    })
}

/// `CustomGeneratorModal.tsx`.
fn custom_generator(open: RwSignal<Option<ModalId>>, ui: Ui) -> impl IntoView {
    use crate::slim_select::{SsData, SsOption, slim_select_with};
    use std::sync::Arc;
    const PRESETS: [(&str, &str); 5] = [("alphas", "a-z"), ("numbers", "0-9"), ("special", "symbols"), ("bigrams", "bigrams"), ("trigrams", "trigrams")];
    fn preset_chars(id: &str) -> Vec<String> {
        let chars = |s: &str| s.chars().map(|c| c.to_string()).collect();
        let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        match id {
            "alphas" => chars("abcdefghijklmnopqrstuvwxyz"),
            "numbers" => chars("0123456789"),
            "special" => chars("!@#$%^&*()_+-=[]{}|;:',.<>?/`~"),
            "bigrams" => list(&["th", "he", "in", "er", "an", "re", "on", "at", "en", "nd", "ed", "es", "or", "te", "st", "ar", "ou", "it", "al", "as"]),
            "trigrams" => list(&["the", "and", "ing", "ion", "tio", "ent", "ati", "for", "her", "ter", "ate", "ver", "all", "con", "res", "are", "rea", "int"]),
            _ => Vec::new(),
        }
    }
    let preset = RwSignal::new(PRESETS[0].0.to_string());
    let character_set = RwSignal::new(String::new());
    let min_length = RwSignal::new("2".to_string());
    let max_length = RwSignal::new("5".to_string());
    let word_count = RwSignal::new("100".to_string());
    let submit = move |set: bool| {
        let input = character_set.get_untracked().trim().to_string();
        if input.is_empty() {
            ui.notify("Character set cannot be empty".into());
            return;
        }
        let characters: Vec<&str> = input.split_whitespace().collect();
        let num = |s: RwSignal<String>, d: f64| {
            let v = s.get_untracked();
            if v.trim().is_empty() { d } else { v.trim().parse::<f64>().unwrap_or(d) }
        };
        let (min, max, count) = (num(min_length, 2.0), num(max_length, 5.0), num(word_count, 100.0));
        let mut words = Vec::new();
        let mut i = 0.0;
        while i < count {
            let len = (js_sys::Math::random() * (max - min + 1.0)).floor() + min;
            let mut word = String::new();
            let mut j = 0.0;
            while j < len {
                let k = (js_sys::Math::random() * characters.len() as f64).floor() as usize;
                word.push_str(characters[k.min(characters.len() - 1)]);
                j += 1.0;
            }
            words.push(word);
            i += 1.0;
        }
        if words.is_empty() {
            return;
        }
        if let Some(chain) = CHAIN.with(|c| c.get()) {
            chain.incoming.set(Some(CtIncoming { text: None, split_text: Some(words), set, long: false, pipe_delimiter: None }));
        }
        close_modal(open, ModalId::CustomGenerator);
    };
    let preset_data = Arc::new(SsData::Flat(PRESETS.iter().map(|(v, t)| SsOption { value: v.to_string(), text: t.to_string() }).collect()));
    let no = Signal::derive(|| false);
    animated_modal(open, ModalId::CustomGenerator, "CustomGeneratorModal", "", "ctToolModal customGeneratorModal", move || {
        let preset_data = preset_data.clone();
        view! {
            <form class="ctToolForm" on:submit=move |e: ev::SubmitEvent| e.prevent_default()>
                {labeled("presets", view! {
                    <div class="cgPresetRow">
                        {slim_select_with(preset_data, false, 1, None, true, move || vec![preset.get()],
                            move |v| if let Some(p) = v.into_iter().next() { preset.set(p) })}
                        <button type="button" class="button" on:click=move |_| character_set.set(preset_chars(&preset.get_untracked()).join(" "))>"apply"</button>
                    </div>
                }.into_any())}
                <div class="separatorLine"></div>
                <div class="textXsSub">"Enter characters or strings separated by spaces. Random combinations will be generated using these inputs."</div>
                {labeled("character set", view! {
                    <textarea class="cgCharacterSet" prop:value=move || character_set.get() on:input=move |e| character_set.set(event_target_value(&e))></textarea>
                }.into_any())}
                <div class="cgLengths">
                    {labeled("min length", text_input(min_length, "", true, no).into_any())}
                    {labeled("max length", text_input(max_length, "", true, no).into_any())}
                </div>
                {labeled("word count", text_input(word_count, "", true, no).into_any())}
                <div class="textXsSub">"\"Set\" replaces the current custom text with generated words, \"Add\" appends generated words to the current custom text."</div>
                <div class="ctToolButtons">
                    <button type="button" class="button" disabled=move || character_set.get().trim().is_empty() on:click=move |_| submit(true)>"set"</button>
                    <button type="button" class="button" disabled=move || character_set.get().trim().is_empty() on:click=move |_| submit(false)>"add"</button>
                </div>
            </form>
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
        {share_test_settings(open, ui)}
        {save_custom_text(open, ui)}
        {saved_texts(open, ui)}
        {word_filter(open, ui)}
        {custom_generator(open, ui)}
    }
}
