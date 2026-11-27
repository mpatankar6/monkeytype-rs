//! Port of `components/pages/connections/` (`FriendsPage.tsx`,
//! `PendingRequests.tsx`, `FriendsList.tsx`) and `queries/friends.ts`.

use std::sync::Arc;

use leptos::{ev, prelude::*};
use serde_json::Value;

use crate::account::call;
use crate::account_page::{button_class, cn, date_format, fmt, format_xp, Variant};
use crate::connections;
use crate::simple_modal::{SimpleInput, SimpleModalConfig};
use crate::view_model::Ui;

// ---------------------------------------------------------------------------
// date-fns

/// A local date `n` calendar units after `ms` (`add`).
fn add(ms: f64, years: i32, months: i32, days: i32) -> f64 {
    let d = js_sys::Date::new(&ms.into());
    if years != 0 {
        d.set_full_year((d.get_full_year() as i32 + years) as u32);
    }
    if months != 0 {
        d.set_month((d.get_month() as i32 + months) as u32);
    }
    if days != 0 {
        d.set_date((d.get_date() as i32 + days) as u32);
    }
    d.get_time()
}

/// `intervalToDuration`: years, months, days, hours, minutes.
fn interval_to_duration(start: f64, end: f64) -> [i64; 5] {
    let mut out = [0i64; 5];
    let mut cursor = start;
    let mut step = |out: &mut i64, next: &dyn Fn(f64, i32) -> f64| {
        let mut n = 0;
        while next(cursor, n + 1) <= end {
            n += 1;
        }
        *out = n as i64;
        cursor = next(cursor, n);
    };
    step(&mut out[0], &|c, n| add(c, n, 0, 0));
    step(&mut out[1], &|c, n| add(c, 0, n, 0));
    step(&mut out[2], &|c, n| add(c, 0, 0, n));
    out[3] = ((end - cursor) / 3_600_000.0).floor() as i64;
    cursor += out[3] as f64 * 3_600_000.0;
    out[4] = ((end - cursor) / 60_000.0).floor() as i64;
    out
}

/// `formatDuration(duration, { format: [years ... minutes] })`.
fn format_duration(d: [i64; 5]) -> String {
    let units = ["year", "month", "day", "hour", "minute"];
    d.iter()
        .zip(units)
        .filter(|(n, _)| **n != 0)
        .map(|(n, u)| format!("{n} {u}{}", if *n == 1 { "" } else { "s" }))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `formatDistanceToNow` (date-fns' `formatDistance` without options).
fn format_distance_to_now(ms: f64) -> String {
    let now = js_sys::Date::now();
    let minutes = engine::js::math_round((now - ms) / 60_000.0);
    let plural = |n: f64, one: &str, many: &str| if n == 1.0 { one.to_string() } else { many.replace("{}", &n.to_string()) };
    if minutes < 2.0 {
        return if minutes == 0.0 { "less than a minute".into() } else { "1 minute".into() };
    }
    if minutes < 45.0 {
        return format!("{minutes} minutes");
    }
    if minutes < 90.0 {
        return "about 1 hour".into();
    }
    if minutes < 1440.0 {
        return plural(engine::js::math_round(minutes / 60.0), "about 1 hour", "about {} hours");
    }
    if minutes < 2520.0 {
        return "1 day".into();
    }
    if minutes < 43_200.0 {
        return plural(engine::js::math_round(minutes / 1440.0), "1 day", "{} days");
    }
    if minutes < 86_400.0 {
        return plural(engine::js::math_round(minutes / 43_200.0), "about 1 month", "about {} months");
    }
    let [years, months, ..] = interval_to_duration(ms, now);
    let months = years * 12 + months;
    if months < 12 {
        return plural(engine::js::math_round(minutes / 43_200.0), "1 month", "{} months");
    }
    let (since_start, years) = (months % 12, (months / 12) as f64);
    if since_start < 3 {
        plural(years, "about 1 year", "about {} years")
    } else if since_start < 9 {
        plural(years, "over 1 year", "over {} years")
    } else {
        plural(years + 1.0, "almost 1 year", "almost {} years")
    }
}

/// `formatAge`.
fn format_age(ms: f64, short: bool) -> String {
    let s = if short { format_distance_to_now(ms) } else { format_duration(interval_to_duration(ms, js_sys::Date::now())) };
    if s.is_empty() {
        "less than a minute".into()
    } else {
        s
    }
}

// ---------------------------------------------------------------------------
// DataTable sorting (`${id}Sort` in localStorage)

pub(crate) fn load_sorting(id: &str) -> Option<(String, bool)> {
    let s = web_sys::window()?.local_storage().ok()??.get_item(&format!("{id}Sort")).ok()??;
    let v: Value = serde_json::from_str(&s).ok()?;
    let first = v.as_array()?.first()?;
    Some((first["id"].as_str()?.to_string(), first["desc"].as_bool()?))
}

fn store_sorting(id: &str, s: &Option<(String, bool)>) {
    if let Some(st) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let v = match s {
            Some((c, desc)) => serde_json::json!([{ "id": c, "desc": desc }]),
            None => serde_json::json!([]),
        };
        let _ = st.set_item(&format!("{id}Sort"), &v.to_string());
    }
}

/// A sort key: text sorts ascending first, numbers descending first
/// (tanstack's auto sort direction); missing values count as the largest.
#[derive(Clone, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Num(f64),
    Text(String),
    Missing,
}

/// `getNextSortingOrder`: the first direction, the other one, then off.
fn toggle(sorting: RwSignal<Option<(String, bool)>>, table: &'static str, id: &'static str, desc_first: bool) {
    sorting.update(|s| {
        *s = match s.as_ref() {
            Some((c, d)) if c == id && *d == desc_first => Some((id.to_string(), !desc_first)),
            Some((c, _)) if c == id => None,
            _ => Some((id.to_string(), desc_first)),
        };
        store_sorting(table, s);
    });
}

pub(crate) fn sort_rows<T: Clone>(rows: &[T], sorting: &Option<(String, bool)>, key: impl Fn(&T, &str) -> Key) -> Vec<T> {
    let mut out = rows.to_vec();
    if let Some((id, desc)) = sorting {
        out.sort_by(|a, b| {
            let (ka, kb) = (key(a, id), key(b, id));
            let o = ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal);
            if *desc {
                o.reverse()
            } else {
                o
            }
        });
    }
    out
}

/// A DataTable header cell: sortable ones are a button with the sort icon.
pub(crate) fn sortable_th(
    sorting: RwSignal<Option<(String, bool)>>,
    table: &'static str,
    id: &'static str,
    desc_first: bool,
    text: &'static str,
    visibility: &'static str,
) -> impl IntoView {
    let state = move || sorting.with(|s| s.as_ref().filter(|(c, _)| c == id).map(|(_, d)| *d));
    view! {
        <th colspan="1" class=cn(&["appearance-none p-2 align-bottom text-xs font-normal", "p-0", visibility])
            aria-sort=move || match state() { Some(false) => "ascending", Some(true) => "descending", None => "none" }>
            <button type="button" role="button" on:click=move |_| toggle(sorting, table, id, desc_first)
                class="m-0 box-border flex h-full w-full cursor-pointer items-start rounded-none border-0 bg-transparent p-2 font-normal whitespace-nowrap text-sub hover:bg-sub-alt justify-start text-left">
                {text}
                {move || match state() {
                    Some(false) => view! { <i class="fa-sort-up fas fa-fw" aria-hidden="true"></i> }.into_any(),
                    Some(true) => view! { <i class="fa-sort-down fas fa-fw" aria-hidden="true"></i> }.into_any(),
                    None => view! { <i class="fa-fw"></i> }.into_any(),
                }}
            </button>
        </th>
    }
}

/// `columnVisibility` classes for a column's breakpoint.
fn vis(breakpoint: Option<&'static str>) -> &'static str {
    match breakpoint {
        Some("sm") => "tw-hidden sm:table-cell",
        Some("md") => "tw-hidden md:table-cell",
        Some("lg") => "tw-hidden lg:table-cell",
        _ => "",
    }
}

pub(crate) fn td(visibility: &str, extra: &str) -> String {
    cn(&["appearance-none p-2 first:rounded-l last:rounded-r", "text-left", visibility, extra])
}

// ---------------------------------------------------------------------------
// User.tsx

const USER_CIRCLE: &str = "M248 8C111 8 0 119 0 256s111 248 248 248 248-111 248-248S385 8 248 8zm0 96c48.6 0 88 39.4 88 88s-39.4 88-88 88-88-39.4-88-88 39.4-88 88-88zm0 344c-58.7 0-111.3-26.6-146.5-68.2 18.8-35.4 55.6-59.8 98.5-59.8 2.4 0 4.8.4 7.1 1.1 13 4.2 26.6 6.9 40.9 6.9 14.3 0 28-2.7 40.9-6.9 2.3-.7 4.7-1.1 7.1-1.1 42.9 0 79.7 24.4 98.5 59.8C359.3 421.4 306.7 448 248 448z";

/// `User` with `linkToProfile`: an optional user-circle avatar, the name and
/// the banned / opted out flags (`UserFlags`).
/// `UserFlags` (not icons only): banned, opted out of leaderboards, friend.
pub(crate) fn user_flags(banned: bool, lb_opt_out: bool, friend: bool) -> Vec<AnyView> {
    let flag = |description: &'static str, icon: &'static str, color: &'static str| {
        view! {
            <div aria-label=description data-balloon-pos="right" style=format!("background: inherit; color: {color};")>
                <i class=format!("{icon} fas")></i>
            </div>
        }
        .into_any()
    };
    let mut out = Vec::new();
    if banned {
        out.push(flag("This account is banned", "fa-gavel", "var(--error-color)"));
    }
    if lb_opt_out {
        out.push(flag("This account has opted out of leaderboards", "fa-crown", "var(--error-color)"));
    }
    if friend {
        out.push(flag("Friend :)", "fa-user-friends", "inherit"));
    }
    out
}

/// `User` with `linkToProfile`: an optional user-circle avatar, the name,
/// the flags (`flagsColor="sub"`) and the badge (its name hidden below
/// `badge_text_from`).
pub(crate) fn user_view(name: String, avatar: bool, banned: bool, lb_opt_out: bool, friend: bool, badge: Option<u64>, badge_text_from: Option<&str>) -> impl IntoView {
    let href = format!("/profile/{name}");
    let to = name.clone();
    let flags = user_flags(banned, lb_opt_out, friend);
    let has_flags = !flags.is_empty();
    view! {
        <div class="grid grid-flow-col place-items-center gap-[0.5em] w-min [&_[data-ui-element=button]]:[--themable-button-text:var(--text-color)]">
            {avatar.then(|| view! {
                <div class="relative w-[1.25em]" data-ui-element="navAvatar">
                    <div class="grid place-items-center">
                        <div class="grid aspect-square h-[1.25em] w-[1.25em] place-items-stretch text-sub">
                            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 502 512" class="fill-current transition-colors duration-125">
                                <path d=USER_CIRCLE></path>
                            </svg>
                        </div>
                    </div>
                </div>
            })}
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
            {has_flags.then(|| view! { <div class="flex items-center justify-center gap-[0.5em] text-sub">{flags}</div> })}
            {crate::badges::user_badge(badge, "", badge_text_from, "up")}
        </div>
    }
}

fn h2(icon: &'static str, text: &'static str) -> impl IntoView {
    view! {
        <h2 class="flex place-items-center gap-[0.5em] pb-[0.5em] text-[2.25em] text-sub">
            <i class=format!("{icon} fas fa-fw")></i>{text}
        </h2>
    }
}

pub(crate) fn icon_button(balloon: &'static str, icon: &'static str, f: impl Fn() + 'static) -> impl IntoView {
    view! {
        <button type="button" class=button_class(Variant::Button, false, false, "") aria-label=balloon data-balloon-pos="up"
            on:click=move |_| f()>
            <i class=format!("{icon} fas fa-fw")></i>
        </button>
    }
}

// ---------------------------------------------------------------------------
// PendingRequests.tsx

#[component]
fn PendingRequests() -> impl IntoView {
    const TABLE: &str = "pendingConnections";
    let sorting = RwSignal::new(load_sorting(TABLE));
    let rows = Memo::new(move |_| {
        let list = connections::pending();
        sorting.with(|s| {
            sort_rows(&list, s, |c, id| match id {
                "initiatorName" => Key::Text(c.initiator_name.to_lowercase()),
                "lastModified" => Key::Num(c.last_modified),
                _ => Key::Text(c.id.clone()),
            })
        })
    });
    view! {
        <Show when=move || rows.with(|r| !r.is_empty())>
            <div>
                {h2("fa-user-plus", "Incoming Requests")}
                <table id=TABLE class="w-full border-separate border-spacing-0">
                    <thead class="text-em-xs text-sub">
                        <tr>
                            {sortable_th(sorting, TABLE, "initiatorName", false, "user", "")}
                            {sortable_th(sorting, TABLE, "lastModified", true, "date", vis(Some("md")))}
                            {sortable_th(sorting, TABLE, "_id", false, "", "")}
                        </tr>
                    </thead>
                    <tbody class="text-em-base [&>tr:nth-child(odd)>td]:bg-sub-alt">
                        <For each=move || rows.get() key=|c| c.id.clone() let:c>
                            {
                                let (accept_id, reject_id, block_id) = (c.id.clone(), c.id.clone(), c.id.clone());
                                view! {
                                    <tr>
                                        <td class=td("", "")>{user_view(c.initiator_name.clone(), false, false, false, false, None, None)}</td>
                                        <td class=td(vis(Some("md")), "") aria-label=format!("since {}", date_format(c.last_modified, "dd MMM yyyy HH:mm"))
                                            data-balloon-pos="up">
                                            {format!("{} ago", format_age(c.last_modified, false))}
                                        </td>
                                        <td class=td("", "")>
                                            <div class="flex justify-end gap-2">
                                                {icon_button("accept", "fa-check", move || leptos::task::spawn_local(connections::accept(accept_id.clone())))}
                                                {icon_button("reject", "fa-times", move || {
                                                    let id = reject_id.clone();
                                                    leptos::task::spawn_local(async move { connections::reject(id).await; })
                                                })}
                                                {icon_button("block user", "fa-ban", move || leptos::task::spawn_local(connections::block(block_id.clone())))}
                                            </div>
                                        </td>
                                    </tr>
                                }
                            }
                        </For>
                    </tbody>
                </table>
            </div>
        </Show>
    }
}

// ---------------------------------------------------------------------------
// FriendsList.tsx

/// `formatStreak`.
fn format_streak(length: Option<f64>, prefix: Option<&str>) -> String {
    match length {
        Some(1.0) => "-".into(),
        Some(l) if l.is_finite() => format!("{}{} days", prefix.map(|p| format!("{p} ")).unwrap_or_default(), engine::format::js_number_to_string(l)),
        _ => "-".into(),
    }
}

/// `formatPb`: (wpm, acc, details), None without a personal best.
fn format_pb(ui: Ui, pb: &Value) -> Option<(String, String, String)> {
    let o = pb.as_object().filter(|o| !o.is_empty())?;
    let f = fmt(ui);
    let n = |k: &str| o.get(k).and_then(Value::as_f64);
    let wpm = f.typing_speed(n("wpm"), Some(true));
    let acc = f.percentage(n("acc"), Some(true));
    let language = o.get("language").and_then(Value::as_str).unwrap_or("undefined").replace('_', " ");
    let mut details = vec![language, format!("{wpm} {}", ui.config.with(|c| c.typing_speed_unit.as_str().to_string()))];
    if n("acc").is_some() {
        details.push(format!("{acc} acc"));
    }
    if let Some(raw) = n("raw") {
        details.push(format!("{} raw", f.typing_speed(Some(raw), Some(true))));
    }
    if let Some(con) = n("consistency") {
        details.push(format!("{} con", f.percentage(Some(con), Some(true))));
    }
    if let Some(t) = n("timestamp") {
        details.push(date_format(t, "dd MMM yyyy"));
    }
    Some((wpm, acc, details.join("\n")))
}

/// `showSimpleModal` for "add friend", with the name checks of
/// `FriendsList.tsx`.
fn show_add_friend_modal() {
    let check: crate::simple_modal::AsyncCheck = Arc::new(|name: String| {
        Box::pin(async move {
            if let Some(e) = crate::account::name_errors(&name).into_iter().next() {
                return Some(e);
            }
            let me = crate::account::get()
                .and_then(|a| a.user.with_untracked(|u| u.as_ref().and_then(|u| u["name"].as_str().map(String::from))))
                .unwrap_or_default();
            if name == me {
                return Some("That is not how you make friends.".into());
            }
            if let Some(c) = connections::find_connection_to_user(&name) {
                match c.status.as_str() {
                    "blocked" => {
                        return Some(if c.receiver_name == name {
                            format!("{name} has blocked you from sending friend requests.")
                        } else {
                            format!("You have blocked {name}. Unblock them to sent a friend request in the account settings.")
                        })
                    }
                    "pending" => return Some(format!("You have already sent a friend request to {name}")),
                    "accepted" => return Some(format!("You are already friends with {name}")),
                    _ => {}
                }
            }
            let (status, body) = call("GET", &format!("/users/checkName/{}", js_sys::encode_uri_component(&name)), None).await;
            if status != 200 {
                return Some(body["message"].as_str().unwrap_or("Unknown error").to_string());
            }
            if body["data"]["available"].as_bool() == Some(true) {
                Some("Unknown user".into())
            } else {
                None
            }
        })
    });
    crate::simple_modal::show(SimpleModalConfig {
        title: "Add a friend".into(),
        text: None,
        inputs: vec![SimpleInput::new(crate::simple_modal::InputKind::Text, "user name")],
        button_text: "request".into(),
        live: None,
        note_html: None,
        check: Some((check, 1000)),
        valid: None,
        on_submit: Arc::new(|v: Vec<String>| {
            let name = v.first().cloned().unwrap_or_default();
            leptos::task::spawn_local(async move {
                let _ = connections::add(name, None).await;
            });
        }),
    });
}

fn show_remove_friend_modal(id: String, name: String) {
    crate::simple_modal::show(SimpleModalConfig {
        title: format!("remove user {name}?"),
        text: None,
        inputs: vec![],
        button_text: "remove friend".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: Arc::new(move |_| {
            let (id, name) = (id.clone(), name.clone());
            leptos::task::spawn_local(async move {
                if connections::reject(id).await
                    && let Some(ui) = crate::controller::ui()
                {
                    ui.notify_success(format!("User {name} removed"));
                }
            });
        }),
    });
}

#[component]
fn FriendsList() -> impl IntoView {
    const TABLE: &str = "friendsList";
    let ui = use_context::<Ui>().unwrap();
    // getFriendsListQuery: None while loading the first time
    let friends = RwSignal::new(None::<Result<Vec<Value>, String>>);
    let refetching = RwSignal::new(false);
    Effect::new(move |_| {
        connections::friends_version();
        refetching.set(friends.with_untracked(Option::is_some));
        leptos::task::spawn_local(async move {
            let (status, body) = call("GET", "/users/friends", None).await;
            let result = if status == 200 {
                Ok(body["data"].as_array().cloned().unwrap_or_default())
            } else {
                let message = format!("Failed to get friends list: {}", body["message"].as_str().unwrap_or(""));
                ui.notify_error(message.clone());
                Err(message)
            };
            friends.set(Some(result));
            refetching.set(false);
        });
    });
    let sorting = RwSignal::new(load_sorting(TABLE));
    let rows = Memo::new(move |_| {
        let list = friends.with(|f| f.as_ref().and_then(|r| r.as_ref().ok().cloned())).unwrap_or_default();
        sorting.with(|s| {
            sort_rows(&list, s, |f, id| {
                let num = |v: &Value| v.as_f64().map_or(Key::Missing, Key::Num);
                match id {
                    "name" => Key::Text(f["name"].as_str().unwrap_or_default().to_lowercase()),
                    "streak.length" => num(&f["streak"]["length"]),
                    "top15.wpm" => num(&f["top15"]["wpm"]),
                    "top60.wpm" => num(&f["top60"]["wpm"]),
                    "connectionId" => f["connectionId"].as_str().map_or(Key::Missing, |s| Key::Text(s.into())),
                    k => num(&f[k]),
                }
            })
        })
    });
    let body_cell = "text-xs sm:text-sm xl:text-base";
    view! {
        <div>
            <div class="flex items-center">
                {h2("fa-user-friends", "Friends")}
                <Show when=move || refetching.get()>
                    <div class="preloader grid place-items-center text-main"><i class="fa-circle-notch fa-fw fa-spin fas"></i></div>
                </Show>
                <button type="button" class=button_class(Variant::Button, false, false, "ml-auto") on:click=move |_| show_add_friend_modal()>
                    <i class="fa-plus fas fa-fw"></i>"add friend"
                </button>
            </div>
            {move || match friends.get() {
                None => view! { <div class="preloader grid place-items-center text-main p-4 text-center text-2xl"><i class="fa-circle-notch fa-fw fa-spin fas"></i></div> }.into_any(),
                Some(Err(e)) => view! { <div>{e}</div> }.into_any(),
                Some(Ok(list)) if list.is_empty() => view! { <div class="text-center text-sub">"You don\u{2018}t have any friends :("</div> }.into_any(),
                Some(Ok(_)) => view! {
                    <table id=TABLE class="w-full border-separate border-spacing-0">
                        <thead class="text-em-xs text-sub">
                            <tr>
                                {sortable_th(sorting, TABLE, "name", false, "name", "")}
                                {sortable_th(sorting, TABLE, "lastModified", true, "friends for", "")}
                                {sortable_th(sorting, TABLE, "xp", true, "level", "")}
                                {sortable_th(sorting, TABLE, "completedTests", true, "tests", vis(Some("lg")))}
                                {sortable_th(sorting, TABLE, "timeTyping", true, "time typing", vis(Some("sm")))}
                                {sortable_th(sorting, TABLE, "streak.length", true, "streak", vis(Some("sm")))}
                                {sortable_th(sorting, TABLE, "top15.wpm", true, "time 15 pb", vis(Some("lg")))}
                                {sortable_th(sorting, TABLE, "top60.wpm", true, "time 60 pb", vis(Some("lg")))}
                                {sortable_th(sorting, TABLE, "connectionId", false, "", "")}
                            </tr>
                        </thead>
                        <tbody class="text-em-base [&>tr:nth-child(odd)>td]:bg-sub-alt">
                            <For each=move || rows.get() key=|f| f["uid"].as_str().unwrap_or_default().to_string() let:f>
                                {
                                    let n = |k: &str| f[k].as_f64();
                                    let name = f["name"].as_str().unwrap_or_default().to_string();
                                    let last_modified = n("lastModified");
                                    let xp = n("xp");
                                    let (completed, started) = (n("completedTests"), n("startedTests"));
                                    let js = |v: Option<f64>| v.map(engine::format::js_number_to_string).unwrap_or_else(|| "undefined".into());
                                    let tests_hint = match (completed, started) {
                                        (Some(c), Some(s)) if s != 0.0 => format!(
                                            "{}% ({} restarts per completed test)",
                                            (c / s * 100.0).floor(),
                                            engine::js::to_fixed((s - c) / c, 1)
                                        ),
                                        _ => "% ( restarts per completed test)".into(),
                                    };
                                    let time = engine::live_stats::seconds_to_string(
                                        engine::js::math_round(n("timeTyping").unwrap_or(0.0)), true, true,
                                        engine::live_stats::Delimiter::Colon, true, false,
                                    );
                                    let streak = format_streak(f["streak"]["length"].as_f64(), None);
                                    let max_streak = f["streak"]["maxLength"].as_f64();
                                    let pb_cell = |key: &str| {
                                        let pb = format_pb(ui, &f[key]);
                                        let details = pb.as_ref().map(|p| p.2.clone());
                                        view! {
                                            <td class=td(vis(Some("lg")), "text-xs sm:text-xs md:text-xs xl:text-sm") data-balloon-pos="up" data-balloon-break=""
                                                aria-label=details>
                                                {pb.as_ref().map(|p| p.0.clone()).unwrap_or_else(|| "-".into())}
                                                <div class="opacity-50">{pb.as_ref().map(|p| p.1.clone()).unwrap_or_else(|| "-".into())}</div>
                                            </td>
                                        }
                                    };
                                    let connection_id = f["connectionId"].as_str().map(String::from);
                                    let remove_name = name.clone();
                                    view! {
                                        <tr>
                                            <td class=td("", body_cell)>{user_view(name.clone(), true, f["banned"] == true, f["lbOptOut"] == true, false, f["badgeId"].as_u64(), Some("lg"))}</td>
                                            <td class=td("", body_cell) data-balloon-pos=last_modified.map(|_| "up")
                                                aria-label=last_modified.map(|t| format!("since {}", date_format(t, "dd MMM yyy HH:mm")))>
                                                {last_modified.map(|t| format_age(t, true)).unwrap_or_else(|| "-".into())}
                                            </td>
                                            <td class=td("", body_cell) data-balloon-pos=xp.map(|_| "up") aria-label=xp.map(|x| format!("total xp: {}", format_xp(x)))>
                                                {engine::xp::xp_details(xp.unwrap_or(0.0)).level}
                                            </td>
                                            <td class=td(vis(Some("lg")), body_cell) data-balloon-pos="up" aria-label=tests_hint>
                                                {format!("{}/{}", js(completed), js(started))}
                                            </td>
                                            <td class=td(vis(Some("sm")), body_cell)>{time}</td>
                                            <td class=td(vis(Some("sm")), body_cell) data-balloon-pos=max_streak.map(|_| "up")
                                                aria-label=max_streak.map(|m| format_streak(Some(m), Some("longest streak")))>
                                                {streak}
                                            </td>
                                            {pb_cell("top15")}
                                            {pb_cell("top60")}
                                            <td class=td("", body_cell)>
                                                {connection_id.map(|id| icon_button("remove friend", "fa-user-times", move || show_remove_friend_modal(id.clone(), remove_name.clone())))}
                                            </td>
                                        </tr>
                                    }
                                }
                            </For>
                        </tbody>
                    </table>
                }
                .into_any(),
            }}
        </div>
    }
}

/// `FriendsPage.tsx`: incoming requests and the friends list. The
/// connections are downloaded again on every visit.
#[component]
pub fn FriendsPage() -> impl IntoView {
    connections::invalidate();
    view! {
        <div class="page pageFriends" id="pageFriends">
            <div class="content-grid grid gap-8">
                <Show when=connections::is_ready fallback=|| view! {
                    <div class="grid h-full place-items-center"><i class="fas fa-fw fa-spin fa-circle-notch text-main text-[2rem]"></i></div>
                }>
                    <PendingRequests/>
                    <FriendsList/>
                </Show>
            </div>
        </div>
    }
}
