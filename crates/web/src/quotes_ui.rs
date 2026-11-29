#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! Ports of the quote parts of the result screen and their modals:
//! `QuoteSource`/`QuoteButtons` in `ResultSecondaryStats.tsx`,
//! `states/quote-rate.ts`, `states/quote-report.ts`, `QuoteRateModal.tsx`,
//! `QuoteReportModal.tsx` (without its captcha) and the favorite quote parts
//! of `quotes-controller.ts`.

use leptos::{ev, prelude::*};
use serde_json::{json, Value};

use crate::account::call;
use crate::account_page::{button_class, Variant};
use engine::words::data::Quote;

#[derive(Clone, Copy)]
struct State {
    /// `quoteStats()`: `None` before it loads, `Some(Err)` when it failed.
    stats: RwSignal<Option<Result<Value, ()>>>,
    /// `selectedQuote()` while the rate modal is open.
    rate: RwSignal<Option<Quote>>,
    /// The quote being reported.
    report: RwSignal<Option<Quote>>,
    submit: RwSignal<bool>,
    approve: RwSignal<bool>,
}

thread_local! {
    static STATE: std::cell::Cell<Option<State>> = const { std::cell::Cell::new(None) };
}

fn state() -> Option<State> {
    STATE.with(|s| s.get())
}

fn ui() -> Option<crate::view_model::Ui> {
    crate::controller::ui()
}

/// Set up the state, and keep the test's favorite quotes in sync with the user.
pub fn init() {
    let s = State { stats: RwSignal::new(None), rate: RwSignal::new(None), report: RwSignal::new(None), submit: RwSignal::new(false), approve: RwSignal::new(false) };
    STATE.with(|x| x.set(Some(s)));
    if let Some(account) = crate::account::get() {
        Effect::new(move |_| {
            let favorites = account.user.with(|u| favorites_of(u.as_ref()));
            crate::controller::set_favorite_quotes(favorites);
        });
    }
}

/// The user's `favoriteQuotes` as (language, ids).
fn favorites_of(user: Option<&Value>) -> Vec<(String, Vec<String>)> {
    user.and_then(|u| u["favoriteQuotes"].as_object())
        .map(|m| {
            m.iter()
                .map(|(lang, ids)| {
                    let ids = ids.as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
                    (lang.clone(), ids)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `QuotesController.isQuoteFavorite`.
pub fn is_favorite(quote: &Quote) -> bool {
    let Some(account) = crate::account::get() else { return false };
    let favorites = account.user.with(|u| u.as_ref().map(|u| favorites_of(Some(u))));
    engine::words::data::QuotesController::is_quote_favorite(quote, favorites.as_deref())
}

/// The user's rating of a quote, if any.
fn user_rating(quote: &Quote) -> Option<i64> {
    crate::account::get()?.user.with(|u| u.as_ref()?["quoteRatings"][&quote.language][quote.id.to_string()].as_i64())
}

/// `getRatingAverage`.
fn rating_average(stats: &Value) -> f64 {
    let (ratings, total) = (stats["ratings"].as_f64().unwrap_or(0.0), stats["totalRating"].as_f64().unwrap_or(0.0));
    if ratings > 0.0 && total > 0.0 { (total / ratings * 10.0).round() / 10.0 } else { 0.0 }
}

/// `getQuoteStats(quote)`.
fn load_stats(s: State, quote: Quote) {
    s.stats.set(None);
    leptos::task::spawn_local(async move {
        let path = format!("/quotes/rating?quoteId={}&language={}", quote.id, quote.language);
        let (status, body) = call("GET", &path, None).await;
        if status != 200 {
            if let Some(ui) = ui() {
                ui.notify_error(format!("Failed to get quote ratings: {}", body["message"].as_str().unwrap_or("Unknown error")));
            }
            s.stats.set(Some(Err(())));
            return;
        }
        // no ratings yet: no average either
        let mut stats = body["data"].clone();
        if stats.is_null() {
            stats = json!({});
        } else if stats["average"].is_null() {
            stats["average"] = json!(rating_average(&stats));
        }
        s.stats.set(Some(Ok(stats)));
    });
}

/// `QuotesController.setQuoteFavorite`, then the user's favorites updated.
async fn set_favorite(quote: &Quote, favorite: bool) -> Result<(), String> {
    let body = json!({ "language": quote.language, "quoteId": quote.id.to_string() });
    crate::overlays::loader(true);
    let (status, resp) = call(if favorite { "POST" } else { "DELETE" }, "/users/favoriteQuotes", Some(&body)).await;
    crate::overlays::loader(false);
    if status != 200 {
        return Err(resp["message"].as_str().unwrap_or("Unknown error").to_string());
    }
    if let Some(account) = crate::account::get() {
        let (lang, id) = (quote.language.clone(), quote.id.to_string());
        account.user.update(|u| {
            let Some(u) = u else { return };
            if !u["favoriteQuotes"].is_object() {
                u["favoriteQuotes"] = json!({});
            }
            if !u["favoriteQuotes"][&lang].is_array() {
                u["favoriteQuotes"][&lang] = json!([]);
            }
            if let Some(list) = u["favoriteQuotes"][&lang].as_array_mut() {
                list.retain(|q| q.as_str() != Some(id.as_str()));
                if favorite {
                    list.push(json!(id));
                }
            }
        });
    }
    Ok(())
}

fn text_button(balloon: &'static str, icon: impl Fn() -> String + Send + Sync + 'static, text: impl Fn() -> String + Send + Sync + 'static, on_click: impl Fn() + 'static) -> impl IntoView {
    view! {
        <button type="button" class=button_class(Variant::Text, false, false, "-my-1 p-1") aria-label=balloon data-balloon-pos="up" on:click=move |_| on_click()>
            <i class=icon></i>
            {move || { let t = text(); (!t.is_empty()).then_some(t) }}
        </button>
    }
}

/// `QuoteSource`: the result screen's source stat, with the report, favorite
/// and rate buttons when signed in.
pub fn quote_source(quote: Quote) -> impl IntoView {
    let Some(s) = state() else { return ().into_any() };
    let signed_in = crate::account::is_authenticated();
    let buttons = signed_in.then(|| {
        load_stats(s, quote.clone());
        let (q1, q2, q3, q4, q5) = (quote.clone(), quote.clone(), quote.clone(), quote.clone(), quote.clone());
        let rating = move || match s.stats.get() {
            Some(Err(())) => "?".to_string(),
            Some(Ok(v)) => v["average"].as_f64().map(|a| engine::js::to_fixed(a, 1)).unwrap_or_default(),
            None => String::new(),
        };
        view! {
            {text_button("Report quote", || "fas fa-flag fa-fw".into(), String::new, move || s.report.set(Some(q1.clone())))}
            {text_button(
                "Favorite quote",
                move || format!("{} fa-heart fa-fw", if is_favorite(&q2) { "fas" } else { "far" }),
                String::new,
                move || {
                    let q = q3.clone();
                    leptos::task::spawn_local(async move {
                        let remove = is_favorite(&q);
                        let result = set_favorite(&q, !remove).await;
                        let Some(ui) = ui() else { return };
                        match result {
                            Err(m) => ui.notify_error(m),
                            Ok(()) => ui.notify_success(if remove { "Quote removed from favorites" } else { "Quote added to favorites" }.into()),
                        }
                    });
                },
            )}
            {text_button(
                "Rate quote",
                move || format!("{} fa-star fa-fw", if user_rating(&q4).is_some() { "fas" } else { "far" }),
                rating,
                move || s.rate.set(Some(q5.clone())),
            )}
        }
    });
    view! {
        <div class="resultStat secondary max-w-120">
            <div class="label flex items-center"><span class="mr-2">"source"</span>{buttons}</div>
            <div class="text">{quote.source.clone()}</div>
        </div>
    }
    .into_any()
}

fn modal_shell(dom_id: &'static str, class: &'static str, close: impl Fn() + Copy + Send + Sync + 'static, title: Option<&'static str>, children: AnyView) -> impl IntoView {
    view! {
        <div id=dom_id class="modalWrapper animatedModalWrapper"
            on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
            on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }>
            <div node_ref=crate::modals::focus_on_mount() class=format!("modal animatedModal {class}") tabindex="-1">
                {title.map(|t| view! { <div class="modalTitle">{t}</div> })}
                {children}
            </div>
        </div>
    }
}

fn separator() -> impl IntoView {
    view! { <div class="h-1 w-full rounded bg-sub-alt"></div> }
}

/// `QuoteRateModal.tsx`.
#[component]
pub fn QuoteRateModal() -> impl IntoView {
    let Some(s) = state() else { return ().into_any() };
    (move || {
        let Some(quote) = s.rate.get() else { return ().into_any() };
        let close = move || s.rate.set(None);
        // beforeShow
        let rating = RwSignal::new(user_rating(&quote).unwrap_or(0));
        let hover = RwSignal::new(0);
        if !matches!(s.stats.get_untracked(), Some(Ok(_))) {
            load_stats(s, quote.clone());
        }
        let shown = move || if hover.get() > 0 { hover.get() } else { rating.get() };
        let length = ["short", "medium", "long", "thicc"].get(quote.group).copied().unwrap_or("-");
        let q = quote.clone();
        let submit = move || {
            if rating.get_untracked() == 0 {
                if let Some(ui) = ui() {
                    ui.notify("Please select a rating".into());
                }
                return;
            }
            let quote = q.clone();
            let new = rating.get_untracked();
            close();
            let old = user_rating(&quote);
            leptos::task::spawn_local(async move {
                let body = json!({ "quoteId": quote.id, "language": quote.language, "rating": new });
                crate::overlays::loader(true);
                let (status, resp) = call("POST", "/quotes/rating", Some(&body)).await;
                crate::overlays::loader(false);
                let Some(ui) = ui() else { return };
                if status != 200 {
                    ui.notify_error(format!("Failed to submit quote rating: {}", resp["message"].as_str().unwrap_or("Unknown error")));
                    return;
                }
                // the user's rating, as the server now has it
                if let Some(account) = crate::account::get() {
                    let (lang, id) = (quote.language.clone(), quote.id.to_string());
                    account.user.update(|u| {
                        let Some(u) = u else { return };
                        if !u["quoteRatings"].is_object() {
                            u["quoteRatings"] = json!({});
                        }
                        if !u["quoteRatings"][&lang].is_object() {
                            u["quoteRatings"][&lang] = json!({});
                        }
                        u["quoteRatings"][&lang][&id] = json!(new);
                    });
                }
                let stats = match s.stats.get_untracked() {
                    Some(Ok(v)) => v,
                    _ => json!({}),
                };
                let ratings = stats["ratings"].as_f64();
                let total = stats["totalRating"].as_f64();
                let mut next = match old {
                    Some(old) => {
                        ui.notify_success("Rating updated".into());
                        json!({ "ratings": stats["ratings"], "totalRating": total.unwrap_or(0.0) + (new - old) as f64 })
                    }
                    None => {
                        ui.notify_success("Rating submitted".into());
                        match (ratings, total) {
                            (Some(r), Some(t)) => json!({ "ratings": r + 1.0, "totalRating": t + new as f64 }),
                            _ => json!({ "ratings": 1, "totalRating": new }),
                        }
                    }
                };
                next["quoteId"] = json!(quote.id);
                next["language"] = json!(quote.language);
                next["average"] = json!(rating_average(&next));
                s.stats.set(Some(Ok(next)));
            });
        };
        let submit = StoredValue::new(submit);
        let stat = move |key: &'static str| {
            s.stats.with(|st| match st {
                Some(Ok(v)) if key == "average" => v["average"].as_f64().map(|a| engine::js::to_fixed(a, 1)).unwrap_or("-".into()),
                Some(Ok(v)) => v["ratings"].as_f64().map(engine::format::js_number_to_string).unwrap_or("0".into()),
                _ if key == "average" => "-".into(),
                _ => "0".into(),
            })
        };
        let small = |label: &'static str, value: String| view! {
            <div class="text-xs text-sub"><div class="text-sub opacity-50">{label}</div>{value}</div>
        };
        let body = view! {
            <div class="text-text">
                "If you find a grammatical error or the quote has inappropriate language - "
                <span class="text-error">"don't give it a low rating!"</span>
                " Please report it instead. You can do so by closing this popup and clicking the "
                <i class="fas fa-flag text-sub"></i>
                " flag icon."
            </div>
            {separator()}
            <div class="grid gap-2">
                <div class="text-xl text-text" dir="auto">{quote.text.clone()}</div>
                <div class="grid grid-cols-[1fr_1fr_3fr] gap-2">
                    {small("id", quote.id.to_string())}
                    {small("length", length.to_string())}
                    {small("source", quote.source.clone())}
                </div>
            </div>
            {separator()}
            <div class="flex items-center gap-4">
                <div class="grid flex-1 grid-cols-4 gap-4">
                    <div><div class="text-sub">"ratings"</div><div class="text-4xl text-text">{move || stat("ratings")}</div></div>
                    <div><div class="text-sub">"average"</div><div class="text-4xl text-text">{move || stat("average")}</div></div>
                    <div>
                        <div class="text-sub">"your rating"</div>
                        <div class="flex gap-1 text-2xl">
                            {(1..=5).map(|star| view! {
                                <button type="button"
                                    class=move || button_class(Variant::Text, false, false, if shown() >= star { "p-0 text-2xl [--themable-button-text:var(--main-color)]" } else { "p-0 text-2xl" })
                                    on:click=move |_| rating.set(star)
                                    on:mouseenter=move |_| hover.set(star)
                                    on:mouseleave=move |_| hover.set(0)>
                                    <i class="fas fa-star fa-fw"></i>
                                </button>
                            }).collect_view()}
                        </div>
                    </div>
                </div>
                <button type="button" class=button_class(Variant::Text, false, false, "text-3xl") on:click=move |_| submit.with_value(|f| f())>
                    <i class="fas fa-chevron-right"></i>
                </button>
            </div>
        };
        modal_shell("QuoteRate", "max-w-[800px] overflow-visible", close, None, body.into_any()).into_any()
    })
    .into_any()
}

/// `ReportQuoteRequestSchema`'s comment: no `/`, `<` or `>`, at most 250 characters.
fn comment_valid(c: &str) -> bool {
    c.encode_utf16().count() <= 250 && !c.contains(['/', '<', '>'])
}

/// `QuoteReportModal.tsx` (the captcha is not available on this server).
#[component]
pub fn QuoteReportModal() -> impl IntoView {
    let Some(s) = state() else { return ().into_any() };
    (move || {
        let Some(quote) = s.report.get() else { return ().into_any() };
        let close = move || s.report.set(None);
        let reason = RwSignal::new("Grammatical error".to_string());
        let comment = RwSignal::new(String::new());
        let options: Vec<crate::slim_select::SsOption> =
            ["Grammatical error", "Duplicate quote", "Inappropriate content", "Low quality content", "Incorrect source"]
                .iter()
                .map(|r| crate::slim_select::SsOption { text: r.to_string(), value: r.to_string() })
                .collect();
        let select = crate::slim_select::slim_select_with(
            std::sync::Arc::new(crate::slim_select::SsData::Flat(options)),
            false,
            0,
            None,
            false,
            move || vec![reason.get()],
            move |v| {
                if let Some(r) = v.into_iter().next() {
                    reason.set(r)
                }
            },
        );
        let valid = move || comment.with(|c| !c.is_empty() && comment_valid(c));
        let (id, language) = (quote.id, engine::text::remove_language_size(&quote.language));
        let submit = move || {
            let Some(ui) = ui() else { return };
            if !valid() {
                ui.notify("Please fill in all fields".into());
                return;
            }
            let over = comment.with_untracked(|c| c.encode_utf16().count() as i64) - 250;
            if over > 0 {
                ui.notify(format!("Report comment is {over} character(s) too long"));
                return;
            }
            let body = json!({
                "quoteId": id.to_string(),
                "quoteLanguage": language,
                "reason": reason.get_untracked(),
                "comment": comment.get_untracked(),
                "captcha": "",
            });
            leptos::task::spawn_local(async move {
                crate::overlays::loader(true);
                let (status, resp) = call("POST", "/quotes/report", Some(&body)).await;
                crate::overlays::loader(false);
                let Some(ui) = crate::controller::ui() else { return };
                if status != 200 {
                    ui.notify_error(format!("Failed to report quote: {}", resp["message"].as_str().unwrap_or("Unknown error")));
                    return;
                }
                ui.notify_success("Report submitted. Thank you!".into());
                s.report.set(None);
            });
        };
        let submit = StoredValue::new(submit);
        let label = |t: &'static str| view! { <label class="mb-[0.25em] block text-sub">{t}</label> };
        let body = view! {
            <form class="grid gap-4" on:submit=move |e: ev::SubmitEvent| { e.prevent_default(); e.stop_propagation(); submit.with_value(|f| f()); }>
                <div>
                    "Please report quotes responsibly - misuse may result in you losing access to this feature."
                    <br/>
                    <span class="text-error">"Please add comments in English only."</span>
                </div>
                {separator()}
                <div>{label("quote")}<div class="text-xl text-text" dir="auto">{quote.text.clone()}</div></div>
                <div>{label("reason")}{select}</div>
                <div>
                    {label("comment")}
                    <div class="relative">
                        <textarea autocomplete="off"
                            class="min-h-50 w-full resize-y rounded border-none bg-sub-alt p-2 text-em-base leading-[1.25em] text-text caret-main outline-none focus-visible:shadow-[0_0_0_0.1rem_var(--bg-color),0_0_0_0.2rem_var(--text-color)]"
                            prop:value=move || comment.get()
                            on:input=move |e| comment.set(event_target_value(&e))></textarea>
                        <div class=move || {
                            let left = 250 - comment.with(|c| c.encode_utf16().count() as i64);
                            format!("absolute right-2 bottom-2 text-xs {}", if left < 0 { "text-error" } else { "text-sub" })
                        }>{move || 250 - comment.with(|c| c.encode_utf16().count() as i64)}</div>
                    </div>
                </div>
                <button type="submit" class=move || button_class(Variant::Button, false, !valid(), "w-full") disabled=move || !valid()>"report"</button>
            </form>
        };
        modal_shell("QuoteReport", "w-full max-w-[750px]", close, Some("Report a quote"), body.into_any()).into_any()
    })
    .into_any()
}

/// A quote of the quote search's list.
pub fn quote_of(language: &str, row: &crate::controller::QuoteRow) -> Quote {
    Quote {
        text: row.text.clone(),
        british_text: None,
        source: row.source.clone(),
        length: row.length,
        id: row.id,
        language: language.to_string(),
        group: row.group,
        text_split: None,
    }
}

/// `showQuoteReportModal`.
pub fn show_report(quote: Quote) {
    if let Some(s) = state() {
        s.report.set(Some(quote));
    }
}

/// The quote search's `toggleFavorite`: true when it worked.
pub async fn toggle_favorite(quote: Quote) -> bool {
    let already = is_favorite(&quote);
    match set_favorite(&quote, !already).await {
        Ok(()) => true,
        Err(m) => {
            if let Some(ui) = ui() {
                let what = if already { "Failed to remove quote from favorites" } else { "Failed to add quote to favorites" };
                ui.notify_error(format!("{what}: {m}"));
            }
            false
        }
    }
}

/// The command line's add/remove current quote favorite commands.
pub fn set_current_quote_favorite(favorite: bool) {
    let Some(quote) = crate::controller::current_quote() else { return };
    leptos::task::spawn_local(async move {
        let result = set_favorite(&quote, favorite).await;
        let Some(ui) = ui() else { return };
        match (result, favorite) {
            (Ok(()), true) => ui.notify_success("Quote added to favorites".into()),
            (Ok(()), false) => ui.notify_success("Quote removed from favorites".into()),
            (Err(m), true) => ui.notify_error(format!("Failed to add quote to favorites: {m}")),
            (Err(m), false) => ui.notify_error(format!("Failed to remove quote from favorites: {m}")),
        }
    });
}

/// The quote search's "Submit a quote": only while submissions are open.
pub fn open_submit(search: RwSignal<Option<crate::modals::ModalId>>) {
    let Some(s) = state() else { return };
    leptos::task::spawn_local(async move {
        crate::overlays::loader(true);
        let (status, body) = call("GET", "/quotes/isSubmissionEnabled", None).await;
        crate::overlays::loader(false);
        if !(status == 200 && body["data"]["isEnabled"] == true) {
            if let Some(ui) = ui() {
                ui.notify_with("Quote submission is disabled temporarily due to a large submission queue.".into(), 0, None, 5000);
            }
            return;
        }
        search.set(None);
        s.submit.set(true);
    });
}

/// `QuoteSubmitModal.tsx` (the captcha is not available on this server).
#[component]
pub fn QuoteSubmitModal() -> impl IntoView {
    let Some(s) = state() else { return ().into_any() };
    (move || {
        if !s.submit.get() {
            return ().into_any();
        }
        let close = move || s.submit.set(false);
        let text = RwSignal::new(String::new());
        let source = RwSignal::new(String::new());
        let current = crate::controller::ui().map(|u| u.config.with_untracked(|c| c.language.clone())).unwrap_or_default();
        let language = RwSignal::new(engine::text::remove_language_size(&current));
        let groups: Vec<(String, Vec<String>)> = serde_json::from_str(include_str!("language_groups.json")).unwrap_or_default();
        let options: Vec<crate::slim_select::SsOption> = groups
            .into_iter()
            .map(|(g, _)| g)
            .filter(|g| g != "swiss_german")
            .map(|g| crate::slim_select::SsOption { text: g.replace('_', " "), value: g })
            .collect();
        let select = crate::slim_select::slim_select_with(
            std::sync::Arc::new(crate::slim_select::SsData::Flat(options)),
            false,
            0,
            None,
            true,
            move || vec![language.get()],
            move |v| {
                if let Some(l) = v.into_iter().next() {
                    language.set(l)
                }
            },
        );
        let valid = move || text.with(|t| t.encode_utf16().count() >= 60) && source.with(|s| !s.is_empty());
        let submit = move || {
            let Some(ui) = ui() else { return };
            if !valid() {
                ui.notify("Please fill in all fields".into());
                return;
            }
            let body = json!({ "text": text.get_untracked(), "source": source.get_untracked(), "language": language.get_untracked(), "captcha": "" });
            leptos::task::spawn_local(async move {
                crate::overlays::loader(true);
                let (status, resp) = call("POST", "/quotes", Some(&body)).await;
                crate::overlays::loader(false);
                let Some(ui) = crate::controller::ui() else { return };
                if status != 200 {
                    ui.notify_error(format!("Failed to submit quote: {}", resp["message"].as_str().unwrap_or("Unknown error")));
                    return;
                }
                ui.notify_success("Quote submitted.".into());
                s.submit.set(false);
            });
        };
        let submit = StoredValue::new(submit);
        let label = |t: &'static str| view! { <label class="mb-[0.25em] block text-sub">{t}</label> };
        let field = "w-full rounded border-none bg-sub-alt p-2 text-em-base leading-[1.25em] text-text caret-main outline-none focus-visible:shadow-[0_0_0_0.1rem_var(--bg-color),0_0_0_0.2rem_var(--text-color)]";
        let body = view! {
            <form class="grid gap-4" on:submit=move |e: ev::SubmitEvent| { e.prevent_default(); e.stop_propagation(); submit.with_value(|f| f()); }>
                <ul class="list-disc pl-4 text-sm text-sub">
                    <li>"Do not include content that contains any libelous or otherwise unlawful, abusive or obscene text."</li>
                    <li>"Verify quotes added aren't duplicates of any already present"</li>
                    <li>"Please do not add extremely short quotes (less than 60 characters)"</li>
                    <li><b>"Submitting low quality quotes or misusing this form will cause you to lose access to this feature"</b></li>
                </ul>
                <div>
                    {label("quote")}
                    <div class="relative">
                        <textarea autocomplete="off" class=format!("min-h-50 resize-y {field}")
                            prop:value=move || text.get() on:input=move |e| text.set(event_target_value(&e))></textarea>
                        <div class=move || {
                            let left = 250 - text.with(|c| c.encode_utf16().count() as i64);
                            format!("absolute right-2 bottom-2 text-xs {}", if left < 0 { "text-error" } else { "text-sub" })
                        }>{move || 250 - text.with(|c| c.encode_utf16().count() as i64)}</div>
                    </div>
                </div>
                <div>
                    {label("source")}
                    <input type="text" autocomplete="off" class=field prop:value=move || source.get() on:input=move |e| source.set(event_target_value(&e))/>
                </div>
                <div>{label("language")}{select}</div>
                <button type="submit" class=move || button_class(Variant::Button, false, !valid(), "w-full") disabled=move || !valid()>"submit"</button>
            </form>
        };
        modal_shell("QuoteSubmit", "", close, Some("Submit a quote"), body.into_any()).into_any()
    })
    .into_any()
}

/// `isQuoteMod()`: the user's `quoteMod` is true or a language.
pub fn is_quote_mod() -> bool {
    crate::account::get().is_some_and(|a| {
        a.user.with(|u| u.as_ref().is_some_and(|u| u["quoteMod"] == true || u["quoteMod"].as_str().is_some_and(|l| !l.is_empty())))
    })
}

/// The quote search's "Approve quotes".
pub fn open_approve(search: RwSignal<Option<crate::modals::ModalId>>) {
    if let Some(s) = state() {
        search.set(None);
        s.approve.set(true);
    }
}

fn confirm() -> bool {
    window().confirm_with_message("Are you sure?").unwrap_or(false)
}

/// `QuoteApproveItem`.
fn approve_item(quote: Value, remove: impl Fn() + Copy + Send + Sync + 'static) -> impl IntoView {
    let id = quote["_id"].as_str().unwrap_or_default().to_string();
    let (orig_text, orig_source) = (quote["text"].as_str().unwrap_or_default().to_string(), quote["source"].as_str().unwrap_or_default().to_string());
    let text = RwSignal::new(orig_text.clone());
    let source = RwSignal::new(orig_source.clone());
    let disabled = RwSignal::new(false);
    let originals = StoredValue::new((orig_text, orig_source));
    let edited = move || originals.with_value(|(t, s)| text.with(|x| x != t) || source.with(|x| x != s));
    let id = StoredValue::new(id);
    // approve, edit and approve, or refuse
    let act = move |kind: &'static str| {
        if !confirm() {
            return;
        }
        disabled.set(true);
        let body = match kind {
            "edit" => json!({ "quoteId": id.get_value(), "editText": text.get_untracked(), "editSource": source.get_untracked() }),
            _ => json!({ "quoteId": id.get_value() }),
        };
        let path = if kind == "refuse" { "/quotes/reject" } else { "/quotes/approve" };
        leptos::task::spawn_local(async move {
            crate::overlays::loader(true);
            let (status, resp) = call("POST", path, Some(&body)).await;
            crate::overlays::loader(false);
            let Some(ui) = ui() else { return };
            if status != 200 {
                disabled.set(false);
                let what = if kind == "refuse" { "refuse" } else { "approve" };
                ui.notify_error(format!("Failed to {what} quote: {}", resp["message"].as_str().unwrap_or("Unknown error")));
                return;
            }
            let message = resp["message"].as_str().unwrap_or_default();
            ui.notify_success(match kind {
                "refuse" => "Quote refused.".to_string(),
                "edit" => format!("Quote edited and approved. {message}"),
                _ => format!("Quote approved. {message}"),
            });
            remove();
        });
    };
    let icon_button = move |icon: &'static str, balloon: &'static str, off: Box<dyn Fn() -> bool + Send + Sync>, f: Box<dyn Fn() + Send + Sync>| {
        let off = std::sync::Arc::new(off);
        let off2 = off.clone();
        view! {
        <button type="button" class=move || button_class(Variant::Text, false, off(), "") disabled=move || off2()
            aria-label=balloon data-balloon-pos="left" on:click=move |_| f()>
            <i class=format!("fas {icon} fa-fw")></i>
        </button>
        }
    };
    let ts = quote["timestamp"].as_f64().unwrap_or(0.0);
    let date = format!("{} {}", crate::account_page::date_format(ts, "dd MMM yyyy"), crate::account_page::date_format(ts, "HH:mm"));
    let language = quote["language"].as_str().unwrap_or_default().to_string();
    view! {
        <div class="bg-bg-secondary grid gap-2 rounded p-3">
            <textarea class="w-full rounded bg-bg p-2 text-text" prop:value=move || text.get()
                on:input=move |e| text.set(event_target_value(&e)) disabled=move || disabled.get()></textarea>
            <input type="text" class="w-full rounded bg-bg p-2 text-text" placeholder="Source" prop:value=move || source.get()
                on:input=move |e| source.set(event_target_value(&e)) disabled=move || disabled.get()/>
            <div class="flex gap-2">
                {icon_button("fa-undo-alt", "Undo changes", Box::new(move || disabled.get() || !edited()), Box::new(move || originals.with_value(|(t, s)| { text.set(t.clone()); source.set(s.clone()); })))}
                {icon_button("fa-times", "Refuse quote", Box::new(move || disabled.get()), Box::new(move || act("refuse")))}
                <Show when=move || !edited()>
                    {icon_button("fa-check", "Approve quote", Box::new(move || disabled.get()), Box::new(move || act("approve")))}
                </Show>
                <Show when=edited>
                    {icon_button("fa-pen", "Edit and approve quote", Box::new(move || disabled.get()), Box::new(move || act("edit")))}
                </Show>
            </div>
            <div class="flex gap-4 text-xs text-sub">
                <div class=move || if text.with(|t| t.encode_utf16().count() < 60) { "text-error" } else { "" }>
                    <i class="fas fa-ruler fa-fw"></i>" "{move || text.with(|t| t.encode_utf16().count())}
                </div>
                <div><i class="fas fa-globe-americas fa-fw"></i>" "{language}</div>
                <div><i class="fas fa-calendar fa-fw"></i>" "{date}</div>
            </div>
        </div>
    }
}

/// `QuoteApproveModal.tsx`.
#[component]
pub fn QuoteApproveModal() -> impl IntoView {
    let Some(s) = state() else { return ().into_any() };
    let quotes = RwSignal::new(Vec::<(u64, Value)>::new());
    let next = StoredValue::new(0u64);
    let fetch = move || {
        quotes.set(Vec::new());
        leptos::task::spawn_local(async move {
            crate::overlays::loader(true);
            let (status, body) = call("GET", "/quotes", None).await;
            crate::overlays::loader(false);
            if status != 200 {
                if let Some(ui) = ui() {
                    ui.notify_error(format!("Failed to get new quotes: {}", body["message"].as_str().unwrap_or("Unknown error")));
                }
                return;
            }
            let list = body["data"].as_array().cloned().unwrap_or_default();
            quotes.set(
                list.into_iter()
                    .map(|q| {
                        let k = next.get_value();
                        next.set_value(k + 1);
                        (k, q)
                    })
                    .collect(),
            );
        });
    };
    // beforeShow
    Effect::new(move |_| {
        if s.approve.get() {
            fetch();
        }
    });
    (move || {
        if !s.approve.get() {
            return ().into_any();
        }
        let close = move || s.approve.set(false);
        let body = view! {
            <div class="flex items-center justify-end">
                <button type="button" class=button_class(Variant::Text, false, false, "") on:click=move |_| fetch()>
                    <i class="fas fa-sync-alt"></i>"Refresh list"
                </button>
            </div>
            <div class="grid gap-2">
                <For each=move || quotes.get() key=|(k, _)| *k let:item>
                    {
                        let k = item.0;
                        approve_item(item.1, move || quotes.update(|q| q.retain(|(i, _)| *i != k)))
                    }
                </For>
            </div>
        };
        modal_shell("QuoteApprove", "max-w-4xl", close, Some("Approve quotes"), body.into_any()).into_any()
    })
    .into_any()
}
