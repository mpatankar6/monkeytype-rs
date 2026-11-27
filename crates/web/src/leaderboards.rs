#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! The leaderboards page (`components/pages/leaderboard/`,
//! `states/leaderboard-selection.ts`, `queries/leaderboards.ts`).
//!
//! The selection and page live in the url (`?type=allTime&mode=time&...`),
//! and the last selection in localStorage, like upstream.

use leptos::{ev, prelude::*};
use serde_json::{json, Value};

use crate::account::call;
use crate::account_page::{button_class, cn, date_format, fmt, format_xp, Variant};
use crate::view_model::Ui;

const PAGE_SIZE: usize = 50;

/// A sidebar button's "is selected" test and click handler.
type IsActive = Box<dyn Fn(&Selection) -> bool + Send + Sync>;
type OnClick = Box<dyn Fn() + Send + Sync>;
const SELECTION_KEY: &str = "leaderboardSelector";

/// `Selection`: `kind` is "allTime", "weekly" or "daily".
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub kind: String,
    pub mode: String,
    pub mode2: String,
    pub language: String,
    pub friends_only: bool,
    pub previous: bool,
}

impl Default for Selection {
    fn default() -> Self {
        Self { kind: "allTime".into(), mode: "time".into(), mode2: "15".into(), language: "english".into(), friends_only: false, previous: false }
    }
}

impl Selection {
    fn weekly(&self) -> bool {
        self.kind == "weekly"
    }

    fn to_json(&self) -> Value {
        if self.weekly() {
            json!({ "type": "weekly", "friendsOnly": self.friends_only, "previous": self.previous })
        } else {
            json!({ "type": self.kind, "mode": self.mode, "mode2": self.mode2, "language": self.language,
                "friendsOnly": self.friends_only, "previous": self.previous })
        }
    }

    fn from_json(v: &Value) -> Option<Self> {
        let kind = v["type"].as_str()?.to_string();
        if !matches!(kind.as_str(), "allTime" | "weekly" | "daily") {
            return None;
        }
        let d = Self::default();
        let s = |k: &str, d: &str| v[k].as_str().unwrap_or(d).to_string();
        Some(Self {
            mode: s("mode", &d.mode),
            mode2: s("mode2", &d.mode2),
            language: s("language", &d.language),
            friends_only: v["friendsOnly"].as_bool().unwrap_or(false),
            // migrate: lastWeek / yesterday
            previous: v["previous"].as_bool().unwrap_or(false) || v.get("lastWeek").is_some() || v.get("yesterday").is_some(),
            kind,
        })
    }
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn last_selection() -> Selection {
    storage()
        .and_then(|s| s.get_item(SELECTION_KEY).ok().flatten())
        .and_then(|j| serde_json::from_str::<Value>(&j).ok())
        .and_then(|v| Selection::from_json(&v))
        .unwrap_or_default()
}

fn query_params() -> Vec<(String, String)> {
    let search = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
    search
        .trim_start_matches('?')
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            let dec = |s: &str| js_sys::decode_uri_component(s).ok().and_then(|s| s.as_string()).unwrap_or_else(|| s.to_string());
            (dec(k), dec(v))
        })
        .collect()
}

/// `toSelection(search)` and the 0-based page, from the url.
fn from_url(signed_in: bool) -> (Selection, usize, bool) {
    let q = query_params();
    let get = |k: &str| q.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
    let flag = |k: &str| get(k).is_some_and(|v| v.is_empty() || v == "true");
    let page = get("page").and_then(|p| p.parse::<usize>().ok()).filter(|p| *p >= 1).map_or(0, |p| p - 1);
    let go_to_user = flag("goToUserPage");
    let kind = get("type").filter(|t| matches!(t.as_str(), "allTime" | "daily" | "weekly"));
    let Some(kind) = kind else { return (last_selection(), page, go_to_user) };
    // only signed-in users have friends
    let friends_only = signed_in && flag("friendsOnly");
    if kind == "weekly" {
        return (Selection { kind, friends_only, previous: flag("lastWeek"), ..Selection::default() }, page, go_to_user);
    }
    let previous = kind == "daily" && flag("yesterday");
    let d = Selection::default();
    let sel = Selection {
        mode: get("mode").filter(|m| matches!(m.as_str(), "time" | "words" | "quote" | "zen" | "custom")).unwrap_or(d.mode),
        mode2: get("mode2").unwrap_or(d.mode2),
        language: get("language").unwrap_or(d.language),
        kind,
        friends_only,
        previous,
    };
    (sel, page, go_to_user)
}

/// `toLeaderboardSearch(selection, page)` as a query string.
fn to_search(s: &Selection, page: usize) -> String {
    let mut parts = vec![format!("type={}", s.kind)];
    if !s.weekly() {
        parts.push(format!("mode={}", s.mode));
        parts.push(format!("mode2={}", s.mode2));
        parts.push(format!("language={}", s.language));
    }
    if s.previous {
        parts.push(if s.weekly() { "lastWeek=true".into() } else { "yesterday=true".into() });
    }
    if s.friends_only {
        parts.push("friendsOnly=true".into());
    }
    parts.push(format!("page={}", page + 1));
    format!("?{}", parts.join("&"))
}

/// `getValidLeaderboards`: `(mode, mode2, languages)` for a type.
fn valid_leaderboards(kind: &str, rules: &[Value]) -> Vec<(String, String, Vec<String>)> {
    let split = |r: &str| -> Vec<String> {
        if r.starts_with('(') { r[1..r.len() - 1].split('|').map(String::from).collect() } else { vec![r.to_string()] }
    };
    match kind {
        "allTime" => vec![("time".into(), "15".into(), vec!["english".into()]), ("time".into(), "60".into(), vec!["english".into()])],
        "daily" => {
            let mut out: Vec<(String, String, Vec<String>)> = vec![];
            for r in rules {
                let mode = r["mode"].as_str().unwrap_or_default().to_string();
                let languages = split(r["language"].as_str().unwrap_or_default());
                for mode2 in split(r["mode2"].as_str().unwrap_or_default()) {
                    match out.iter_mut().find(|(m, m2, _)| *m == mode && *m2 == mode2) {
                        Some(e) => e.2.extend(languages.iter().cloned()),
                        None => out.push((mode.clone(), mode2, languages.clone())),
                    }
                }
            }
            out
        }
        _ => vec![],
    }
}

/// `normalizeSelection`.
fn normalize(mut s: Selection, rules: &[Value]) -> Selection {
    if s.weekly() {
        s.previous = false;
        return s;
    }
    let valid = valid_leaderboards(&s.kind, rules);
    if valid.is_empty() {
        return s;
    }
    if !valid.iter().any(|(m, _, _)| *m == s.mode) {
        let mut modes: Vec<&String> = valid.iter().map(|(m, _, _)| m).collect();
        modes.sort();
        s.mode = modes[0].clone();
    }
    if !valid.iter().any(|(m, m2, _)| *m == s.mode && *m2 == s.mode2) {
        let mut m2s: Vec<&String> = valid.iter().filter(|(m, _, _)| *m == s.mode).map(|(_, m2, _)| m2).collect();
        m2s.sort_by_key(|m| m.parse::<i64>().unwrap_or(0));
        s.mode2 = m2s[0].clone();
    }
    let mut langs = valid.iter().find(|(m, m2, _)| *m == s.mode && *m2 == s.mode2).map(|(_, _, l)| l.clone()).unwrap_or_default();
    if !langs.contains(&s.language) {
        langs.sort();
        if let Some(l) = langs.first() {
            s.language = l.clone();
        }
    }
    s
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The title (`Title.tsx`).
fn title(s: &Selection) -> String {
    let kind = match s.kind.as_str() {
        "allTime" => "All-time",
        "weekly" => "Weekly XP",
        _ => "Daily",
    };
    let friend = if s.friends_only { "Friends " } else { "" };
    let (language, mode) =
        if s.weekly() { (String::new(), String::new()) } else { (capitalize(&s.language), format!(" {} {}", capitalize(&s.mode), s.mode2)) };
    format!("{kind} {language} {mode} {friend}Leaderboard")
}

const DAY: f64 = 86_400_000.0;
const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn ordinal(n: u32) -> String {
    let suffix = match (n % 10, n % 100) {
        (1, 11) | (2, 12) | (3, 13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// `EEEE, do MMMM yyyy` (in UTC when `utc`), plus ` HH:mm` when `time`.
fn long_date(ms: f64, utc: bool, time: bool) -> String {
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms));
    let (wd, day, month, year, h, m) = if utc {
        (d.get_utc_day(), d.get_utc_date(), d.get_utc_month(), d.get_utc_full_year(), d.get_utc_hours(), d.get_utc_minutes())
    } else {
        (d.get_day(), d.get_date(), d.get_month(), d.get_full_year(), d.get_hours(), d.get_minutes())
    };
    let mut s = format!("{}, {} {} {}", WEEKDAYS[wd as usize], ordinal(day), MONTHS[month as usize], year);
    if time {
        s += &format!(" {h:02}:{m:02}");
    }
    s
}

/// The subtitle: `(dateString, localString, buttonText)`.
fn subtitle(s: &Selection) -> Option<(String, String, &'static str)> {
    let now = js_sys::Date::now();
    let today = now - now.rem_euclid(DAY);
    // the local strings show the UTC times shifted by the local offset
    let offset = js_sys::Date::new_0().get_timezone_offset() * 60_000.0;
    let local = |start: f64, end: f64| format!("local time\n{} -\n{}", long_date(start - offset, true, true), long_date(end - offset, true, true));
    match s.kind.as_str() {
        "daily" => {
            let start = if s.previous { today - DAY } else { today };
            let end = start + DAY - 1.0;
            Some((format!("{} UTC", long_date(start, true, false)), local(start, end), if s.previous { "show today" } else { "show yesterday" }))
        }
        "weekly" => {
            let weekday = ((today / DAY) as i64 + 4).rem_euclid(7);
            let mut start = today - ((weekday + 6) % 7) as f64 * DAY;
            if s.previous {
                start -= 7.0 * DAY;
            }
            let end = start + 7.0 * DAY - 1.0;
            Some((
                format!("{} - {} UTC", long_date(start, true, false), long_date(end, true, false)),
                local(start, end),
                if s.previous { "show this week" } else { "show last week" },
            ))
        }
        _ => None,
    }
}

/// `secondsToString(seconds, true, hours, ":", true, days)`.
fn seconds_string(sec: f64, hours: bool, days: bool) -> String {
    engine::live_stats::seconds_to_string(sec, true, hours, engine::live_stats::Delimiter::Colon, true, days)
}

/// `NextUpdate.tsx`.
fn next_update(kind: &str, now: f64) -> String {
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(now));
    match kind {
        "daily" => {
            let end = now - now.rem_euclid(DAY) + DAY - 1.0;
            format!("Next reset in: {}", seconds_string(((end - now) / 1000.0).floor(), false, false))
        }
        "allTime" => {
            let minutes = 14 - (d.get_minutes() % 15);
            let seconds = 60 - d.get_seconds();
            format!("Next update in: {}", seconds_string((minutes * 60 + seconds) as f64, false, false))
        }
        _ => {
            let today = now - now.rem_euclid(DAY);
            let weekday = ((today / DAY) as i64 + 4).rem_euclid(7);
            let start = today - ((weekday + 6) % 7) as f64 * DAY;
            let end = start + 7.0 * DAY - 1.0;
            format!("Next reset in: {}", seconds_string(((end - now) / 1000.0).floor(), true, true))
        }
    }
}

/// date-fns `formatDistanceToNow(date, { addSuffix: true })`.
fn distance_to_now(ms: f64) -> String {
    let secs = ((js_sys::Date::now() - ms) / 1000.0).abs();
    let minutes = (secs / 60.0).round();
    let text = if minutes < 1.0 {
        "less than a minute".to_string()
    } else if minutes < 45.0 {
        format!("{} minute{}", minutes, if minutes == 1.0 { "" } else { "s" })
    } else if minutes < 90.0 {
        "about 1 hour".into()
    } else if minutes < 1440.0 {
        format!("about {} hours", (minutes / 60.0).round())
    } else if minutes < 2520.0 {
        "1 day".into()
    } else if minutes < 43200.0 {
        format!("{} days", (minutes / 1440.0).round())
    } else if minutes < 86400.0 {
        format!("about {} month{}", (minutes / 43200.0).round(), if (minutes / 43200.0).round() == 1.0 { "" } else { "s" })
    } else {
        format!("{} months", (minutes / 43200.0).round())
    };
    if js_sys::Date::now() >= ms { format!("{text} ago") } else { format!("in {text}") }
}

thread_local! {
    static CONFIGURATION: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
}

/// `GET /configuration` (cached).
pub async fn server_configuration() -> Value {
    if let Some(c) = CONFIGURATION.with(|c| c.borrow().clone()) {
        return c;
    }
    let (status, body) = call("GET", "/configuration", None).await;
    if status != 200 {
        return Value::Null;
    }
    let c = body["data"].clone();
    CONFIGURATION.with(|x| *x.borrow_mut() = Some(c.clone()));
    c
}

fn lb_path(s: &Selection, rank: bool, page: usize) -> String {
    let mut q = vec![];
    let base = if s.weekly() {
        if s.previous {
            q.push("weeksBefore=1".to_string());
        }
        "/leaderboards/xp/weekly"
    } else {
        q.push(format!("language={}", s.language));
        q.push(format!("mode={}", s.mode));
        q.push(format!("mode2={}", s.mode2));
        if s.kind == "daily" {
            if s.previous {
                q.push("daysBefore=1".into());
            }
            "/leaderboards/daily"
        } else {
            "/leaderboards"
        }
    };
    if s.friends_only {
        q.push("friendsOnly=true".into());
    }
    if !rank {
        q.push(format!("page={page}"));
        q.push(format!("pageSize={PAGE_SIZE}"));
    }
    format!("{base}{}?{}", if rank { "/rank" } else { "" }, q.join("&"))
}

fn replace_url(s: &Selection, page: usize) {
    if crate::controller::current_page() != crate::view_model::Page::Leaderboards {
        return;
    }
    if let Some(h) = web_sys::window().and_then(|w| w.history().ok()) {
        let _ = h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&format!("/leaderboards{}", to_search(s, page))));
    }
}

/// The breakpoint test (`bp().xl`).
fn min_width(px: u32) -> RwSignal<bool> {
    let query = format!("(min-width: {px}px)");
    let mq = web_sys::window().and_then(|w| w.match_media(&query).ok().flatten());
    let signal = RwSignal::new(mq.as_ref().is_some_and(|m| m.matches()));
    if let Some(mq) = mq {
        let list = mq.clone();
        let cb = wasm_bindgen::closure::Closure::<dyn Fn()>::new(move || signal.set(list.matches()));
        let _ = mq.add_event_listener_with_callback("change", wasm_bindgen::JsCast::unchecked_ref(cb.as_ref()));
        cb.forget();
    }
    signal
}

#[component]
pub fn LeaderboardPage() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let account = use_context::<crate::account::Account>().unwrap();
    let signed_in_memo = Memo::new(move |_| account.user.with(Option::is_some));
    let signed_in = move || signed_in_memo.get();
    let (initial, initial_page, go_to_user) = from_url(account.user.with_untracked(Option::is_some));
    let selection = RwSignal::new(initial);
    let page = RwSignal::new(initial_page);
    let go_to_user = RwSignal::new(go_to_user);
    let scroll_to_user = RwSignal::new(false);
    let rules = RwSignal::new(Vec::<Value>::new());
    let config = RwSignal::new(Value::Null);
    // `None` while loading; `Err` on failure
    let entries = RwSignal::new(None::<Result<Value, String>>);
    let fetching = RwSignal::new(false);
    let rank = RwSignal::new(None::<Value>);
    let xl = min_width(1361);

    leptos::task::spawn_local(async move {
        let c = server_configuration().await;
        rules.set(c["dailyLeaderboards"]["validModeRules"].as_array().cloned().unwrap_or_default());
        config.set(c);
    });

    // remember the selection; keep it in the url
    Effect::new(move |_| {
        let s = selection.get();
        let p = page.get();
        if let (Some(st), Ok(j)) = (storage(), serde_json::to_string(&s.to_json())) {
            let _ = st.set_item(SELECTION_KEY, &j);
        }
        replace_url(&s, p);
    });

    // the entries
    let generation = StoredValue::new(0u32);
    Effect::new(move |_| {
        let s = selection.get();
        let p = page.get();
        generation.update_value(|g| *g += 1);
        let g = generation.get_value();
        fetching.set(true);
        leptos::task::spawn_local(async move {
            let (status, body) = call("GET", &lb_path(&s, false, p), None).await;
            if generation.get_value() != g {
                return;
            }
            fetching.set(false);
            if status == 200 {
                // go to the last page if the current page is past it
                let data = body["data"].clone();
                let empty = data["entries"].as_array().is_none_or(Vec::is_empty);
                let count = data["count"].as_u64().unwrap_or(0) as usize;
                let last = count.div_ceil(PAGE_SIZE).saturating_sub(1);
                if empty && p != 0 && last != p {
                    page.set(last);
                    return;
                }
                entries.set(Some(Ok(data)));
            } else {
                entries.set(Some(Err(body["message"].as_str().unwrap_or("Unknown error").to_string())));
            }
        });
    });

    // the user's rank
    let rank_generation = StoredValue::new(0u32);
    Effect::new(move |_| {
        let s = selection.get();
        rank.set(None);
        if !signed_in() {
            return;
        }
        rank_generation.update_value(|g| *g += 1);
        let g = rank_generation.get_value();
        leptos::task::spawn_local(async move {
            let (status, body) = call("GET", &lb_path(&s, true, 0), None).await;
            if rank_generation.get_value() != g {
                return;
            }
            if status != 200 {
                rank.set(Some(Value::Null));
                return;
            }
            let data = body["data"].clone();
            rank.set(Some(data.clone()));
            // syncLbMemory, then the goToUserPage url param
            if s.kind == "allTime" && !s.friends_only && s.mode == "time" && s.language == "english"
                && let Some(r) = data["rank"].as_i64()
            {
                let old = account.user.with_untracked(|u| u.as_ref().and_then(|u| u["lbMemory"]["time"][&s.mode2]["english"].as_i64()));
                account.user.update(|u| {
                    if let Some(u) = u {
                        if !u["lbMemory"].is_object() {
                            u["lbMemory"] = json!({ "time": { "15": { "english": 0 }, "60": { "english": 0 } } });
                        }
                        if !u["lbMemory"]["time"][&s.mode2].is_object() {
                            u["lbMemory"]["time"][&s.mode2] = json!({});
                        }
                        u["lbMemory"]["time"][&s.mode2]["english"] = json!(r);
                    }
                });
                if old != Some(r) {
                    let _ = call(
                        "PATCH",
                        "/users/leaderboardMemory",
                        Some(&json!({ "mode": "time", "mode2": s.mode2, "language": "english", "rank": r })),
                    )
                    .await;
                }
            }
            if go_to_user.get_untracked() {
                go_to_user.set(false);
                if let Some(r) = data["rank"].as_u64() {
                    page.set((r as usize).div_ceil(PAGE_SIZE).saturating_sub(1));
                    scroll_to_user.set(true);
                }
            }
        });
    });

    let set_selection = move |patch: Box<dyn FnOnce(&mut Selection)>| {
        let mut s = selection.get_untracked();
        patch(&mut s);
        let s = normalize(s, &rules.get_untracked());
        entries.set(None);
        page.set(0);
        selection.set(s);
    };
    let set_selection = StoredValue::new(std::sync::Arc::new(move |f: Box<dyn FnOnce(&mut Selection)>| set_selection(f)));
    let select = move |f: Box<dyn FnOnce(&mut Selection)>| set_selection.with_value(|s| s(f));

    let last_page = move || entries.with(|e| e.as_ref().and_then(|e| e.as_ref().ok()).map_or(0, |d| (d["count"].as_u64().unwrap_or(0) as usize).div_ceil(PAGE_SIZE)));
    let user_page = Signal::derive(move || {
        rank.with(|r| r.as_ref().and_then(|r| r["rank"].as_u64())).map(|r| (r as usize).div_ceil(PAGE_SIZE).saturating_sub(1))
    });
    let change_page = move |p: usize, to_user: bool| {
        page.set(p);
        scroll_to_user.set(to_user);
    };

    // the next update countdown
    let tick = RwSignal::new(js_sys::Date::now());
    let cb = wasm_bindgen::closure::Closure::<dyn Fn()>::new(move || tick.set(js_sys::Date::now()));
    let interval = web_sys::window().and_then(|w| {
        w.set_interval_with_callback_and_timeout_and_arguments_0(wasm_bindgen::JsCast::unchecked_ref(cb.as_ref()), 1000).ok()
    });
    cb.forget();
    on_cleanup(move || {
        if let (Some(i), Some(w)) = (interval, web_sys::window()) {
            w.clear_interval_with_handle(i);
        }
    });

    let group = move |items: Vec<(String, &'static str, IsActive, OnClick)>| {
        view! {
            <div class="mb-4 grid gap-4 rounded-xl bg-sub-alt p-4">
                {items.into_iter().map(|(text, icon, active, on_click)| view! {
                    <button type="button" class=move || button_class(Variant::Button, selection.with(|s| active(s)), false, "justify-start px-[0.75em]")
                        on:click=move |_| on_click()>
                        <i class=format!("fas {icon}")></i>{text}
                    </button>
                }).collect_view()}
            </div>
        }
    };

    let sidebar = move || {
        let s = selection.get();
        let r = rules.get();
        let types = group(
            [("allTime", "all-time english", "fa-globe-americas"), ("weekly", "weekly xp", "fa-calendar-day"), ("daily", "daily", "fa-sun")]
                .into_iter()
                .map(|(id, text, icon)| {
                    (
                        text.to_string(),
                        icon,
                        Box::new(move |s: &Selection| s.kind == id) as IsActive,
                        Box::new(move || select(Box::new(move |s: &mut Selection| s.kind = id.into()))) as OnClick,
                    )
                })
                .collect(),
        );
        let modes = (!s.weekly()).then(|| {
            let valid = valid_leaderboards(&s.kind, &r);
            group(
                valid
                    .into_iter()
                    .filter(|(_, _, langs)| langs.contains(&s.language))
                    .map(|(mode, mode2, _)| {
                        let icon = if mode == "time" { "fa-clock" } else { "fa-align-left" };
                        let (m, m2) = (mode.clone(), mode2.clone());
                        let (m3, m4) = (mode.clone(), mode2.clone());
                        (
                            format!("{mode} {mode2}"),
                            icon,
                            Box::new(move |s: &Selection| s.mode == m && s.mode2 == m2) as IsActive,
                            Box::new(move || {
                                let (m, m2) = (m3.clone(), m4.clone());
                                select(Box::new(move |s: &mut Selection| {
                                    s.mode = m;
                                    s.mode2 = m2;
                                }))
                            }) as OnClick,
                        )
                    })
                    .collect(),
            )
        });
        let languages = (s.kind == "daily").then(|| {
            let valid = valid_leaderboards("daily", &r);
            let langs = valid.into_iter().find(|(m, m2, _)| *m == s.mode && *m2 == s.mode2).map(|(_, _, l)| l).unwrap_or_default();
            group(
                langs
                    .into_iter()
                    .map(|lang| {
                        let (l1, l2) = (lang.clone(), lang.clone());
                        (
                            lang,
                            "fa-globe",
                            Box::new(move |s: &Selection| s.language == l1) as IsActive,
                            Box::new(move || {
                                let l = l2.clone();
                                select(Box::new(move |s: &mut Selection| s.language = l))
                            }) as OnClick,
                        )
                    })
                    .collect(),
            )
        });
        // the everyone / friends only group, for signed-in users when
        // connections are enabled
        let friends = (signed_in() && config.with(|c| c["connections"]["enabled"].as_bool() == Some(true))).then(|| {
            group(
                [(false, "everyone", "fa-users"), (true, "friends only", "fa-user-friends")]
                    .into_iter()
                    .map(|(id, text, icon)| {
                        (
                            text.to_string(),
                            icon,
                            Box::new(move |s: &Selection| s.friends_only == id) as IsActive,
                            Box::new(move || select(Box::new(move |s: &mut Selection| s.friends_only = id))) as OnClick,
                        )
                    })
                    .collect(),
            )
        });
        view! { {types}{friends}{modes}{languages} }
    };

    let nav = move |top: bool| {
        let bc = "px-3 sm:px-4 text-em-base";
        view! {
            <div class=cn(&["grid grid-flow-col items-center gap-2 justify-self-end", "w-full sm:w-max"])>
                {top.then(|| view! {
                    <Show when=move || fetching.get()>
                        <div class="preloader grid place-items-center text-sub text-2xl"><i class="fas fa-fw fa-spin fa-circle-notch"></i></div>
                    </Show>
                })}
                <button type="button" class=move || button_class(Variant::Button, false, page.get() == 0, bc) disabled=move || page.get() == 0
                    on:click=move |_| { change_page(0, false); if !top { scroll_top() } }>
                    <i class="fas fa-crown fa-fw"></i>
                </button>
                {top.then(|| view! {
                    <Show when=move || user_page.get().is_some()>
                        <button type="button" class=move || { let d = user_page.get() == Some(page.get()); button_class(Variant::Button, false, d, bc) }
                            disabled=move || user_page.get() == Some(page.get())
                            on:click=move |_| if let Some(p) = user_page.get_untracked() { change_page(p, true) }>
                            <i class="fas fa-user fa-fw"></i>
                        </button>
                    </Show>
                })}
                <button type="button" class=move || button_class(Variant::Button, false, page.get() == 0, bc) disabled=move || page.get() == 0
                    on:click=move |_| { change_page(page.get_untracked().min(last_page()).saturating_sub(1), false); if !top { scroll_top() } }>
                    <i class="fas fa-chevron-left fa-fw"></i>
                </button>
                <button type="button" class=move || button_class(Variant::Button, false, last_page() <= 1, bc) disabled=(move || last_page() <= 1)
                    on:click=move |_| go_to_page_modal(move |p| { change_page(p, false); if !top { scroll_top() } })>
                    <i class="fas fa-hashtag fa-fw"></i>" "{move || page.get() + 1}
                </button>
                <button type="button" class=move || button_class(Variant::Button, false, page.get() + 1 >= last_page(), bc)
                    disabled=(move || page.get() + 1 >= last_page())
                    on:click=move |_| { change_page(page.get_untracked() + 1, false); if !top { scroll_top() } }>
                    <i class="fas fa-chevron-right fa-fw"></i>
                </button>
            </div>
        }
    };

    let user_uid = move || account.user.with(|u| u.as_ref().and_then(|u| u["uid"].as_str().map(String::from)));

    view! {
        <div class="page pageLeaderboards" id="pageLeaderboards">
            <div class="flex flex-col gap-8 lg:flex-row">
                <div class="w-full shrink-0 lg:w-60 2xl:w-75">{sidebar}</div>
                <div class="flex w-full flex-1 flex-col gap-8">
                    <div>
                        <h2 class="flex place-items-center gap-[0.5em] p-0 text-2xl text-text md:text-3xl xl:text-4xl">
                            {move || title(&selection.get())}
                        </h2>
                        {move || subtitle(&selection.get()).map(|(date, local, text)| {
                            let previous = selection.with(|s| s.previous);
                            view! {
                                <div class="flex items-center gap-2">
                                    <div class="text-sub" data-balloon-pos="down" data-balloon-break="" aria-label=local>{date}</div>
                                    <div class="h-[1.75em] w-[0.25em] rounded bg-sub-alt"></div>
                                    <button type="button" class=button_class(Variant::Text, false, false, "")
                                        on:click=move |_| select(Box::new(|s: &mut Selection| s.previous = !s.previous))>
                                        <i class=if previous { "fas fa-forward" } else { "fas fa-backward" }></i>{text}
                                    </button>
                                </div>
                            }
                        })}
                    </div>
                    {move || if signed_in() && entries.with(Option::is_some) {
                        let data = entries.get().and_then(Result::ok);
                        let s = selection.get();
                        view! {
                            <UserRank xp=s.weekly() friends_only=s.friends_only data=rank.get() total=data.as_ref().and_then(|d| d["count"].as_u64())
                                min_wpm=data.as_ref().and_then(|d| d["minWpm"].as_f64())
                                memory=memory_difference(&s, rank.with(|r| r.as_ref().and_then(|r| r["rank"].as_i64())), account)
                                config=config xl=xl/>
                        }.into_any()
                    } else {
                        view! { <div class="h-1 w-full rounded bg-sub-alt"></div> }.into_any()
                    }}
                    {move || match entries.get() {
                        None => view! { <div class="flex justify-center pt-4 text-4xl"><div class="preloader grid place-items-center text-main"><i class="fas fa-fw fa-spin fa-circle-notch"></i></div></div> }.into_any(),
                        Some(Err(e)) => view! { <div class="rounded bg-sub-alt p-4">{e}</div> }.into_any(),
                        Some(Ok(data)) => {
                            let xp = selection.with_untracked(Selection::weekly);
                            let kind = selection.with_untracked(|s| s.kind.clone());
                            let friends_only = selection.with_untracked(|s| s.friends_only);
                            let list = data["entries"].as_array().cloned().unwrap_or_default();
                            view! {
                                <div>
                                    <div class="mb-2 grid grid-cols-1 items-center justify-between gap-2 text-sm sm:grid-cols-2 sm:text-base">
                                        <div class="text-sub">{move || next_update(&kind, tick.get())}</div>
                                        {nav(true)}
                                    </div>
                                    <div>
                                        {lb_table(ui, xp, friends_only, list, None, false, user_uid(), scroll_to_user)}
                                    </div>
                                    <div class="mt-4 grid grid-cols-1 items-center justify-between text-sm sm:text-base">{nav(false)}</div>
                                </div>
                            }.into_any()
                        }
                    }}
                </div>
            </div>
        </div>
    }
}

fn scroll_top() {
    if let Some(w) = web_sys::window() {
        w.scroll_to_with_x_and_y(0.0, 0.0);
    }
}

/// The "Go to page" simple modal.
fn go_to_page_modal(on_page: impl Fn(usize) + Send + Sync + 'static) {
    crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
        title: "Go to page".into(),
        text: None,
        inputs: vec![crate::simple_modal::SimpleInput { label: None, placeholder: "Page number".into(), init: String::new(), kind: crate::simple_modal::InputKind::Number }],
        button_text: "Go".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: std::sync::Arc::new(move |v: Vec<String>| {
            if let Ok(n) = v[0].trim().parse::<usize>()
                && n >= 1
            {
                on_page(n - 1);
            }
        }),
    });
}

/// `getLbMemoryDifference`.
fn memory_difference(s: &Selection, rank: Option<i64>, account: crate::account::Account) -> Option<i64> {
    if s.kind != "allTime" || s.mode != "time" || s.language != "english" || s.friends_only {
        return None;
    }
    let rank = rank?;
    let old = account.user.with(|u| u.as_ref().and_then(|u| u["lbMemory"]["time"][&s.mode2]["english"].as_i64())).unwrap_or(0);
    Some(old - rank)
}

/// `User.tsx` as the table uses it: avatar, name linking to the profile.
pub fn user_cell(entry: &Value, extra: &str) -> impl IntoView {
    let name = entry["name"].as_str().unwrap_or_default().to_string();
    let href = format!("/profile/{name}");
    let to = name.clone();
    let is_friend = crate::connections::has_connection(entry["uid"].as_str().unwrap_or_default(), Some("accepted"));
    let flags = crate::friends::user_flags(entry["banned"] == true, entry["lbOptOut"] == true, is_friend);
    view! {
        <div class=cn(&["grid grid-flow-col place-items-center gap-[0.5em]", extra])>
            <div class="relative w-[1.25em]" data-ui-element="navAvatar">
                <div class="grid place-items-center">
                    <div class="grid aspect-square h-[1.25em] w-[1.25em] place-items-stretch text-sub">
                        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 502 512" class="fill-current transition-colors duration-125">
                            <path d="M248 8C111 8 0 119 0 256s111 248 248 248 248-111 248-248S385 8 248 8zm0 96c48.6 0 88 39.4 88 88s-39.4 88-88 88-88-39.4-88-88 39.4-88 88-88zm0 344c-58.7 0-111.3-26.6-146.5-68.2 18.8-35.4 55.6-59.8 98.5-59.8 2.4 0 4.8.4 7.1 1.1 13 4.2 26.6 6.9 40.9 6.9 14.3 0 28-2.7 40.9-6.9 2.3-.7 4.7-1.1 7.1-1.1 42.9 0 79.7 24.4 98.5 59.8C359.3 421.4 306.7 448 248 448z"></path>
                        </svg>
                    </div>
                </div>
            </div>
            <div>
                <a href=href class=button_class(Variant::Text, false, false, "px-0") data-ui-variant="text" data-ui-element="button"
                    on:click=move |e: ev::MouseEvent| {
                        if !e.ctrl_key() && !e.meta_key() {
                            e.prevent_default();
                            crate::profile::show(&to);
                        }
                    }>
                    {name}
                </a>
            </div>
            {(!flags.is_empty()).then(|| view! { <div class="flex items-center justify-center gap-[0.5em] text-sub">{flags}</div> })}
            {crate::badges::user_badge(entry["badgeId"].as_u64(), "", Some("md"), "up")}
        </div>
    }
}

/// The visibility classes `vis` builds, spelled out for
/// `tools/tailwind/harvest.py`.
#[allow(dead_code)]
const VISIBILITY_CLASSES: &str = "xs:table-cell xl:table-cell xl:hidden";

/// `defineColumn` visibility (`columnVisibility`): a breakpoint shows the
/// column from that width, a max breakpoint hides it from that width.
fn vis(breakpoint: Option<&str>, max: Option<&str>) -> String {
    let mut c = String::new();
    if let Some(b) = breakpoint {
        c += &format!("tw-hidden {b}:table-cell ");
    }
    if let Some(m) = max {
        c += &format!("{m}:hidden");
    }
    c
}

/// `Table.tsx` (the leaderboard table); `user_override` replaces the name
/// cell and hides the header (the user's rank row).
#[allow(clippy::too_many_arguments)]
fn lb_table(ui: Ui, xp: bool, friends_only: bool, entries: Vec<Value>, user_override: Option<AnyView>, add_header: bool, user_uid: Option<String>, scroll_to_user: RwSignal<bool>) -> AnyView {
    let table_class = cn(&[
        "w-full border-separate border-spacing-0",
        "table-auto [&>tbody>tr>td]:py-3 [&>tbody>tr>td]:whitespace-nowrap [&>thead>tr>th]:align-middle",
        "[&>tbody>tr>td]:px-2 [&>tbody>tr>td]:text-[0.75em] [&>thead>tr>th]:px-2 [&>thead>tr>th]:text-[0.75em]",
        "xs:[&>tbody>tr>td]:px-2 xs:[&>tbody>tr>td]:text-[0.8em] xs:[&>thead>tr>th]:px-2 xs:[&>thead>tr>th]:text-[0.8em]",
        "sm:[&>tbody>tr>td]:px-4 sm:[&>tbody>tr>td]:text-[1em] sm:[&>thead>tr>th]:px-4 sm:[&>thead>tr>th]:text-[1em]",
        "xl:[&>tbody>tr>td]:px-6 xl:[&>thead>tr>th]:px-6",
    ]);
    let is_user_row = user_override.is_some();
    let f = fmt(ui);
    let th = |align: &str, v: &str| cn(&["appearance-none p-2 align-bottom text-xs font-normal", align, v]);
    let td = |align: &str, v: &str| cn(&["appearance-none p-2 first:rounded-l last:rounded-r", align, v]);
    let wrap = move |value: String, header: &str| -> AnyView {
        if add_header {
            view! { <div class="text-xs text-sub">{header.to_string()}</div><div>{value}</div> }.into_any()
        } else {
            view! { {value} }.into_any()
        }
    };
    let unit = f.typing_speed_unit.as_str().to_string();
    let rank_icon = if friends_only { "fas fa-users" } else { "fas fa-hashtag" };
    let mut headers: Vec<AnyView> = if xp {
        vec![
            view! { <th class=th("text-center", "") aria-label="Global rank" data-balloon-pos="down"><i class=rank_icon></i></th> }.into_any(),
            view! { <th class=th("text-left", "")>"name"</th> }.into_any(),
            view! { <th class=th("text-right", &vis(Some("xl"), None))>"xp gained"</th> }.into_any(),
            view! { <th class=th("text-right", &vis(Some("xl"), None))>"time typed"</th> }.into_any(),
            view! { <th class=th("text-right", &vis(None, Some("xl")))><div>"xp gained"</div><div class="whitespace-nowrap opacity-50">"time typed"</div></th> }.into_any(),
            view! { <th class=th("text-right", "")>"date"</th> }.into_any(),
        ]
    } else {
        vec![
            view! { <th class=th("text-center", "") aria-label="Global rank" data-balloon-pos="down"><i class=rank_icon></i></th> }.into_any(),
            view! { <th class=th("text-left", "")>"name"</th> }.into_any(),
            view! { <th class=th("text-right", &vis(Some("xl"), None))>{unit.clone()}</th> }.into_any(),
            view! { <th class=th("text-right", &vis(Some("xl"), None))>"accuracy"</th> }.into_any(),
            view! { <th class=th("text-right", &vis(None, Some("xl")))><div>{unit.clone()}</div><div class="text-em-xs opacity-50 sm:text-em-base">"accuracy"</div></th> }.into_any(),
            view! { <th class=th("text-right", &vis(Some("xl"), None))>"raw"</th> }.into_any(),
            view! { <th class=th("text-right", &vis(Some("xl"), None))>"consistency"</th> }.into_any(),
            view! { <th class=th("text-right", &vis(Some("xs"), Some("xl")))><div>"raw"</div><div class="text-em-xs opacity-50 sm:text-em-base">"consistency"</div></th> }.into_any(),
            view! { <th class=th("text-right", "")>"date"</th> }.into_any(),
        ]
    };
    // the friends rank column, first when friends only
    if friends_only {
        headers.insert(0, view! { <th class=th("text-center", "") aria-label="Friends rank" data-balloon-pos="down"><i class="fas fa-user-friends"></i></th> }.into_any());
    }
    let columns = headers.len();
    let user_override = StoredValue::new_local(user_override);
    let rows: Vec<AnyView> = entries
        .iter()
        .map(|e| {
            let rank = e["rank"].as_u64().unwrap_or(0);
            let rank_cell = if rank == 1 { view! { <i class="fas fa-crown"></i> }.into_any() } else { view! { {rank} }.into_any() };
            let name_cell = match user_override.try_update_value(Option::take).flatten() {
                Some(v) => v,
                None => user_cell(e, "w-min text-[1em] [&_[data-ui-element=button]]:[--themable-button-text:var(--text-color)]").into_any(),
            };
            let selected = !is_user_row && user_uid.as_deref().is_some_and(|u| e["uid"] == u);
            let row_class = if selected {
                cn(&["text-main [&>td>div]:text-main [&>td>div>a]:text-main", "[&_[data-ui-element=button]]:[--themable-button-text:var(--text-main)]"])
            } else {
                String::new()
            };
            let ts_key = if xp { "lastActivityTimestamp" } else { "timestamp" };
            let ts = e[ts_key].as_f64();
            let date_cell = ts.map(|t| {
                if add_header {
                    wrap(date_format(t, "dd MMM yyyy HH:mm"), if xp { "last activity" } else { "date" })
                } else if xp {
                    view! { <div>{date_format(t, "dd MMM yyyy")}</div><div class="text-sub">{date_format(t, "HH:mm")}</div> }.into_any()
                } else {
                    view! { <div class="text-em-sm"><div>{date_format(t, "dd MMM yyyy")}</div><div class="text-sub">{date_format(t, "HH:mm")}</div></div> }.into_any()
                }
            });
            let pair = |a: String, b: String, ha: &str, hb: &str, bp: Option<&str>| -> Vec<AnyView> {
                vec![
                    view! { <td class=td("text-right", &vis(Some("xl"), None))>{wrap(a.clone(), ha)}</td> }.into_any(),
                    view! { <td class=td("text-right", &vis(Some("xl"), None))>{wrap(b.clone(), hb)}</td> }.into_any(),
                    view! { <td class=td("text-right", &vis(bp, Some("xl")))><div>{a}</div><div class="text-sub">{b}</div></td> }.into_any(),
                ]
            };
            let mut cells = Vec::new();
            if friends_only {
                let friends_rank = e["friendsRank"].as_u64().unwrap_or(0);
                cells.push(if friends_rank == 1 {
                    view! { <td class=td("text-center", "")><i class="fas fa-crown"></i></td> }.into_any()
                } else {
                    view! { <td class=td("text-center", "")>{friends_rank}</td> }.into_any()
                });
            }
            cells.extend([
                view! { <td class=td("text-center", "")>{rank_cell}</td> }.into_any(),
                view! { <td class=td("text-left", "w-full")>{name_cell}</td> }.into_any(),
            ]);
            if xp {
                let total = e["totalXp"].as_f64().unwrap_or(0.0);
                let typed = e["timeTypedSeconds"].as_f64().unwrap_or(0.0);
                cells.extend(pair(
                    format_xp(total),
                    seconds_string(engine::js::math_round(typed), true, false),
                    "xp gained",
                    "time typed",
                    None,
                ));
                let balloon = ts.map(distance_to_now);
                cells.push(view! { <td class=td("text-right", "") aria-label=balloon.clone() data-balloon-pos=balloon.map(|_| "left")>{date_cell}</td> }.into_any());
            } else {
                let n = |k: &str| e[k].as_f64();
                cells.extend(pair(f.typing_speed(n("wpm"), Some(true)), f.percentage(n("acc"), Some(true)), &unit, "accuracy", None));
                cells.extend(pair(f.typing_speed(n("raw"), Some(true)), f.percentage(n("consistency"), Some(true)), "raw", "consistency", Some("xs")));
                cells.push(view! { <td class=td("text-right", "")>{date_cell}</td> }.into_any());
            }
            let node: NodeRef<leptos::html::Tr> = NodeRef::new();
            if selected {
                // scrollToSelectedRow
                Effect::new(move |_| {
                    if scroll_to_user.get()
                        && let Some(tr) = node.get()
                    {
                        let opts = web_sys::ScrollIntoViewOptions::new();
                        opts.set_block(web_sys::ScrollLogicalPosition::Center);
                        tr.scroll_into_view_with_scroll_into_view_options(&opts);
                        scroll_to_user.set(false);
                    }
                });
            }
            view! { <tr node_ref=node class=row_class data-state=selected.then_some("selected")>{cells}</tr> }.into_any()
        })
        .collect();
    let empty = rows.is_empty();
    view! {
        <table id=if is_user_row { "leaderboardTableUser" } else { "leaderboardTable" } class=table_class>
            {(!is_user_row).then(|| view! { <thead class="text-sub"><tr>{headers}</tr></thead> })}
            <tbody class="text-em-base [&>tr:nth-child(odd)>td]:bg-sub-alt">
                {rows}
                {empty.then(|| view! {
                    <tr><td colspan=columns class=td("text-center text-sub", "")>
                        <div class="flex flex-row items-center justify-center rounded bg-sub-alt p-4 text-text"><div>"No entries found ¯\\_(ツ)_/¯"</div></div>
                    </td></tr>
                })}
            </tbody>
        </table>
    }
    .into_any()
}

/// `intervalToDuration` + `formatDuration` for whole hours and minutes.
fn duration_text(seconds: f64) -> String {
    let h = (seconds / 3600.0).floor();
    let m = ((seconds % 3600.0) / 60.0).floor();
    let mut parts = vec![];
    if h > 0.0 {
        parts.push(format!("{h} hour{}", if h == 1.0 { "" } else { "s" }));
    }
    if m > 0.0 {
        parts.push(format!("{m} minute{}", if m == 1.0 { "" } else { "s" }));
    }
    parts.join(" ")
}

/// `UserRank.tsx`.
#[component]
fn UserRank(
    xp: bool,
    friends_only: bool,
    data: Option<Value>,
    total: Option<u64>,
    min_wpm: Option<f64>,
    memory: Option<i64>,
    config: RwSignal<Value>,
    xl: RwSignal<bool>,
) -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let account = use_context::<crate::account::Account>().unwrap();
    let content = match (&data, total) {
        (Some(d), Some(total)) if !d.is_null() => {
            let rank = if friends_only { d["friendsRank"].as_f64() } else { d["rank"].as_f64() }.unwrap_or(0.0);
            let percentile = if rank == 1.0 { "GOAT".to_string() } else { format!("Top {}%", engine::js::to_fixed(rank / total.max(1) as f64 * 100.0, 2)) };
            let over = move || {
                let memory_view = memory.map(|m| {
                    let arrow = match m.cmp(&0) {
                        std::cmp::Ordering::Equal => view! { "=" }.into_any(),
                        std::cmp::Ordering::Greater => view! { <i class="fas fa-angle-up fa-fw"></i>{m.abs()} }.into_any(),
                        std::cmp::Ordering::Less => view! { <i class="fas fa-angle-down fa-fw"></i>{m.abs()} }.into_any(),
                    };
                    view! { "( "{arrow}" since you last checked)" }
                });
                view! {
                    <div class="text-[1em]">
                        <div>{format!("You ({percentile})")}</div>
                        <div class="tw-hidden text-em-xs text-sub sm:block sm:text-em-sm">" "{memory_view}</div>
                    </div>
                }
                .into_any()
            };
            let d = d.clone();
            (move || lb_table(ui, xp, friends_only, vec![d.clone()], Some(over()), xl.get(), None, RwSignal::new(false))).into_any()
        }
        (Some(d), Some(_)) if d.is_null() => {
            let user = account.user.get_untracked().unwrap_or(Value::Null);
            let min_time = config.with(|c| c["leaderboards"]["minTimeTyping"].as_f64().unwrap_or(0.0));
            let typed = user["timeTyping"].as_f64().unwrap_or(0.0);
            let f = fmt(ui);
            let text = if user["lbOptOut"].as_bool() == Some(true) {
                "You have opted out of the leaderboards.".to_string()
            } else if user["banned"].as_bool() == Some(true) {
                "Your account is banned.".to_string()
            } else if typed < min_time {
                format!("Your account must have {} typed to be placed on the leaderboard.", duration_text(min_time))
            } else if let Some(min) = min_wpm {
                format!("Not qualified (min speed required: {} {})", f.typing_speed(Some(min), Some(true)), f.typing_speed_unit.as_str())
            } else {
                "Not qualified".to_string()
            };
            view! { <div class="grid w-full place-items-center p-4 text-center text-sub"><div>{text}</div></div> }.into_any()
        }
        _ => view! { <div class="preloader grid place-items-center w-full text-center text-2xl text-main"><i class="fas fa-fw fa-spin fa-circle-notch"></i></div> }.into_any(),
    };
    view! { <div class="flex h-18 rounded bg-sub-alt">{content}</div> }
}

