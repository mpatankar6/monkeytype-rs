#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! Profiles: the public profile page and lookup (`pages/profile/`), the
//! profile card the account page shares (`UserProfile.tsx`,
//! `UserDetails.tsx`), and `EditProfileModal.tsx`.

use std::cell::Cell;

use leptos::{ev, prelude::*};
use serde_json::{json, Value};

use crate::account::{call, Field};
use crate::account_page::{button_class, cn, date_format, format_xp, ActivityCalendar, AutoShrink, PbCard, Variant};
use crate::view_model::{Page, Ui};

thread_local! {
    static NAME: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static EDIT_OPEN: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// `getUserToReport()`: the profile being reported.
    static REPORT: Cell<Option<RwSignal<Option<Value>>>> = const { Cell::new(None) };
}

/// Creates the state (inside the app's owner).
pub fn init() {
    NAME.with(|n| n.set(Some(RwSignal::new(String::new()))));
    EDIT_OPEN.with(|n| n.set(Some(RwSignal::new(false))));
    REPORT.with(|n| n.set(Some(RwSignal::new(None))));
}

fn name_signal() -> Option<RwSignal<String>> {
    NAME.with(|n| n.get())
}

/// The profile being shown (`/profile/:uidOrName`).
pub fn current_name() -> String {
    name_signal().map(|n| n.get_untracked()).unwrap_or_default()
}

/// Navigates to `/profile/<name>` (empty: the lookup page).
pub fn show(name: &str) {
    if let Some(n) = name_signal() {
        n.set(name.to_string());
    }
    crate::controller::show_page(if name.is_empty() { Page::ProfileSearch } else { Page::Profile });
}

/// Sets the name from a `/profile/...` path (boot, back/forward).
pub fn set_from_path(path: &str) -> Page {
    let name = path.trim_start_matches("/profile").trim_matches('/');
    let name = js_sys::decode_uri_component(name).ok().and_then(|s| s.as_string()).unwrap_or_else(|| name.to_string());
    if let Some(n) = name_signal() {
        n.set(name.clone());
    }
    if name.is_empty() { Page::ProfileSearch } else { Page::Profile }
}

/// `getUserData()` in the profile's shape (`UserProfile`): typing stats,
/// details and the streak lengths.
pub fn profile_from_user(user: &Value) -> Value {
    let mut p = user.clone();
    p["typingStats"] = json!({
        "startedTests": user["startedTests"].as_f64().unwrap_or(0.0),
        "completedTests": user["completedTests"].as_f64().unwrap_or(0.0),
        "timeTyping": user["timeTyping"].as_f64().unwrap_or(0.0),
    });
    p["details"] = user["profileDetails"].clone();
    p["streak"] = json!(user["streak"]["length"].as_i64().unwrap_or(0));
    p["maxStreak"] = json!(user["streak"]["maxLength"].as_i64().unwrap_or(0));
    p["streakHourOffset"] = user["streak"]["hourOffset"].clone();
    p
}

fn notify(f: impl FnOnce(Ui)) {
    if let Some(ui) = crate::controller::ui() {
        f(ui);
    }
}

// ---------------------------------------------------------------------------
// pages

#[component]
pub fn ProfilePage() -> impl IntoView {
    let name = name_signal().unwrap_or_else(|| RwSignal::new(String::new()));
    // None while loading; Some(Err) when not found
    let profile = RwSignal::new(None::<Result<Value, ()>>);
    Effect::new(move |_| {
        let n = name.get();
        profile.set(None);
        leptos::task::spawn_local(async move {
            let path = format!("/users/{}/profile", js_sys::encode_uri_component(&n));
            let (status, body) = call("GET", &path, None).await;
            if name.get_untracked() != n {
                return;
            }
            if status == 200 {
                if let Some(d) = web_sys::window().and_then(|w| w.document()) {
                    d.set_title(&format!("{} Profile | Monkeytype", body["data"]["name"].as_str().unwrap_or(&n)));
                }
                profile.set(Some(Ok(body["data"].clone())));
            } else {
                profile.set(Some(Err(())));
            }
        });
    });
    view! {
        <div class="page pageProfile" id="pageProfile">
            <div class="flex h-full items-center justify-center text-lg">
                {move || match profile.get() {
                    None => view! { <div class="preloader grid place-items-center text-main"><i class="fas fa-fw fa-spin fa-circle-notch"></i></div> }.into_any(),
                    Some(Ok(p)) => view! { <UserProfileView profile=Signal::stored(p) is_account_page=false/> }.into_any(),
                    Some(Err(())) => view! {
                        <div class="flex items-baseline gap-2 text-error">
                            <i class="fas fa-times"></i>
                            <span>{format!("User {} not found", name.get_untracked())}</span>
                        </div>
                    }.into_any(),
                }}
            </div>
        </div>
    }
}

/// `ProfileSearchPage.tsx`.
#[component]
pub fn ProfileSearchPage() -> impl IntoView {
    let field = Field::new(true);
    let editable = RwSignal::new(true);
    let check_generation = StoredValue::new(0u32);
    let validate = move || {
        let v = field.value.get_untracked();
        let mut errors = vec![];
        if v.is_empty() {
            errors.push("Required".to_string());
        } else if v.encode_utf16().count() > 16 {
            errors.push("String must contain at most 16 character(s)".to_string());
        } else if !v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
            errors.push("Only letters, numbers, underscores, dots and hyphens allowed".to_string());
        } else if v.starts_with('.') {
            errors.push("Cannot start with a dot".to_string());
        }
        field.errors.set(errors.clone());
        if !errors.is_empty() {
            return;
        }
        // onChangeAsync (debounced 1s): the user must exist
        check_generation.update_value(|g| *g += 1);
        let g = check_generation.get_value();
        field.validating.set(true);
        let _ = set_timeout(
            move || {
                if check_generation.get_value() != g {
                    return;
                }
                leptos::task::spawn_local(async move {
                    let (status, _) = call("GET", &format!("/users/{}/profile", js_sys::encode_uri_component(&v)), None).await;
                    if check_generation.get_value() != g {
                        return;
                    }
                    field.validating.set(false);
                    field.errors.set(if status == 200 { vec![] } else { vec!["Unknown user".into()] });
                });
            },
            std::time::Duration::from_millis(1000),
        );
    };
    let submit = move || {
        if !field.errors.with_untracked(Vec::is_empty) || field.value.with_untracked(String::is_empty) || field.validating.get_untracked() {
            notify(|ui| ui.notify("Please fill in all fields".into()));
            return;
        }
        editable.set(false);
        show(&field.value.get_untracked());
        editable.set(true);
    };
    let disabled = Signal::derive(move || !editable.get());
    let can_submit = move || editable.get() && field.errors.with(Vec::is_empty) && !field.validating.get() && !field.value.with(String::is_empty);
    view! {
        <div class="page pageProfileSearch" id="pageProfileSearch">
            <div class="grid min-h-full place-items-center">
                <form class="inline-grid w-96 gap-2" on:submit=move |e: ev::SubmitEvent| { e.prevent_default(); submit(); }>
                    <div class="text-center">
                        <h2 class="flex place-items-center gap-[0.5em] pb-[0.5em] text-2xl text-sub">"Profile lookup"</h2>
                    </div>
                    <div class="flex w-full gap-2 text-xl">
                        <div class="flex-1 text-center">
                            {crate::account::input_field(field, "username", "new-username", false, disabled, validate)}
                        </div>
                        <div class="text-center">
                            <button type="submit" class=move || button_class(Variant::Button, false, !can_submit(), "shrink") disabled=move || !can_submit()>
                                <i class="fas fa-chevron-right"></i>
                            </button>
                        </div>
                    </div>
                </form>
            </div>
        </div>
    }
}

// ---------------------------------------------------------------------------
// the profile card

/// `formatRank`: "1st", "2nd", ...
fn format_rank(rank: Option<f64>) -> String {
    let Some(r) = rank else { return "-".into() };
    let n = r as i64;
    let suffix = match (n % 10, n % 100) {
        (1, 11) | (2, 12) | (3, 13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// `formatTopPercentage`.
fn format_top_percentage(rc: &Value) -> String {
    let (Some(rank), Some(count)) = (rc["rank"].as_f64(), rc["count"].as_f64()) else { return String::new() };
    if rank <= 0.0 {
        return String::new();
    }
    if rank == 1.0 {
        return "GOAT".into();
    }
    format!("Top {}%", engine::format::js_number_to_string(engine::js::round_to2(rank / count * 100.0)))
}

/// `UserProfile.tsx`.
#[component]
pub fn UserProfileView(profile: Signal<Value>, is_account_page: bool) -> impl IntoView {
    let p = move |k: &'static str| profile.with(|p| p[k].clone());
    let flag = move |k: &'static str| profile.with(|p| p[k].as_bool() == Some(true));
    view! {
        <div class="grid w-full gap-8">
            <UserDetails profile=profile is_account_page=is_account_page/>
            <Show when=move || !flag("banned") && !flag("lbOptOut")>
                {move || {
                    let lbs = p("allTimeLbs");
                    let top15 = lbs["time"]["15"]["english"].clone();
                    let top60 = lbs["time"]["60"]["english"].clone();
                    (!top15.is_null() || !top60.is_null()).then(|| {
                        let cell = |label: &'static str, rc: Value| (!rc.is_null()).then(|| view! {
                            <div class="grid grid-cols-2 gap-x-4">
                                <div class="justify-self-end">{label}</div>
                                <div class="row-span-2 text-3xl text-text">{format_rank(rc["rank"].as_f64())}</div>
                                <div class="justify-self-end text-xs">{format_top_percentage(&rc)}</div>
                            </div>
                        });
                        view! {
                            <div class="grid w-full grid-cols-1 items-center gap-4 rounded bg-sub-alt p-4 text-sub md:grid-cols-2 lg:grid-cols-3">
                                <span class="text-center md:col-span-2 lg:col-span-1">"All-Time English Leaderboards"</span>
                                {cell("15 seconds", top15)}
                                {cell("60 seconds", top60)}
                            </div>
                        }
                    })
                }}
            </Show>
            <div class="grid grid-cols-1 gap-8 lg:grid-cols-2">
                <PbCard mode="time" mode2=&["15", "30", "60", "120"] pbs=Signal::derive(move || p("personalBests")["time"].clone()) is_account_page=is_account_page/>
                <PbCard mode="words" mode2=&["10", "25", "50", "100"] pbs=Signal::derive(move || p("personalBests")["words"].clone()) is_account_page=is_account_page/>
            </div>
            <Show when=move || flag("lbOptOut")>
                <span class="text-center text-xs text-sub">
                    "Note: This account has opted out of the leaderboards, meaning their results aren't verified by the anticheat system and may not be legitimate."
                </span>
            </Show>
            {if is_account_page {
                view! { <ActivityCalendar activity=None/> }.into_any()
            } else {
                view! { <ActivityCalendar activity=Some(Signal::derive(move || p("testActivity")))/> }.into_any()
            }}
        </div>
    }
}

/// The `UserDetails.tsx` layout variant.
#[derive(Clone, Copy, PartialEq)]
enum Layout {
    Basic,
    HasSocials,
    HasBioOrKeyboard,
    Full,
}

fn layout(p: &Value) -> Layout {
    if p["banned"].as_bool() == Some(true) {
        return Layout::Basic;
    }
    let d = &p["details"];
    let has_socials = d["socialProfiles"].is_object();
    let filled = |k: &str| d[k].as_str().is_some_and(|s| !s.is_empty());
    match (has_socials, filled("bio") || filled("keyboard")) {
        (false, false) => Layout::Basic,
        (true, false) => Layout::HasSocials,
        (false, true) => Layout::HasBioOrKeyboard,
        (true, true) => Layout::Full,
    }
}

/// `UserDetails.tsx`.
#[component]
fn UserDetails(profile: Signal<Value>, is_account_page: bool) -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let account = use_context::<crate::account::Account>().unwrap();
    let v = move || profile.with(layout);
    let s = move |k: &'static str| profile.with(|p| p[k].clone());
    let name = move || profile.with(|p| p["name"].as_str().unwrap_or_default().to_string());
    let added_at = move || s("addedAt").as_f64().unwrap_or(0.0);
    let xp = move || s("xp").as_f64().unwrap_or(0.0);
    let streak = move || s("streak").as_f64().unwrap_or(0.0);
    let stats = move || s("typingStats");
    let details = move || s("details");
    let age_hint = move || {
        let days = ((js_sys::Date::now() - added_at()) / 86_400_000.0).floor() as i64;
        format!("{days} day{} ago", if days != 1 { "s" } else { "" })
    };
    let streak_text = |n: f64| format!("{n} {}", if n == 1.0 { "day" } else { "days" });
    let balloon_pos = move || {
        let w = web_sys::window().and_then(|w| w.inner_width().ok()).and_then(|v| v.as_f64()).unwrap_or(1024.0);
        if w >= 849.0 { "right" } else { "up" }
    };
    // formatTypingStatsRatio
    let completed_hint = move || {
        let st = stats();
        let (started, completed) = (st["startedTests"].as_f64().unwrap_or(0.0), st["completedTests"].as_f64().unwrap_or(0.0));
        if started == 0.0 {
            return None;
        }
        let pct = engine::js::math_round(completed / started * 100.0);
        let restarts = engine::js::to_fixed((started - completed) / completed.max(1.0), 1);
        Some(format!("{pct}% ({restarts} restarts per completed test)"))
    };
    let xp_details = move || engine::xp::xp_details(xp());
    let grid = move || {
        cn(&[
            "grid items-center gap-4 p-4",
            match v() {
                Layout::Basic => "md:grid-cols-[17.5rem_auto_1fr]",
                Layout::HasBioOrKeyboard => "sm:grid-cols-2 md:grid-cols-[17.5rem_auto_auto_auto_1fr] lg:grid-cols-[17.5rem_auto_1fr_auto_2fr]",
                Layout::HasSocials => "sm:grid-cols-2 md:grid-cols-[17.5rem_auto_1fr_auto_auto]",
                Layout::Full => "sm:grid-cols-2 md:grid-cols-[1fr_auto_1fr_auto] lg:grid-cols-[17.5rem_auto_auto_auto_1fr_auto_auto] xl:lg:grid-cols-[17.5rem_auto_1fr_auto_2fr_auto_auto]",
            },
        ])
    };
    let side = |extra: &str, label: &'static str, icon: &'static str, f: Box<dyn Fn() + Send + Sync>| {
        view! {
            <button type="button" aria-label=label data-balloon-pos="left"
                class=button_class(Variant::Button, false, false, &format!("h-full rounded-none {extra} text-sub hover:text-bg"))
                on:click=move |_| f()>
                <i class=format!("{icon} fas fa-fw")></i>
            </button>
        }
    };
    let actions = move || {
        if is_account_page {
            view! {
                {side("rounded-tr", "Edit profile", "fa-pen", Box::new(move || {
                    if profile.with_untracked(|p| p["banned"].as_bool() == Some(true)) {
                        ui.notify("Banned users cannot edit their profile".into());
                        return;
                    }
                    if let Some(o) = EDIT_OPEN.with(|e| e.get()) { o.set(true) }
                }))}
                {side("rounded-br", "Copy public link", "fa-link", Box::new(move || {
                    let origin = web_sys::window().and_then(|w| w.location().origin().ok()).unwrap_or_default();
                    let url = format!("{origin}/profile/{}", name());
                    if let Some(w) = web_sys::window() {
                        let _ = w.navigator().clipboard().write_text(&url);
                    }
                    ui.notify("URL Copied to clipboard".into());
                }))}
            }
            .into_any()
        } else {
            let own = move || {
                let uid = s("uid");
                !uid.is_null() && account.user.with(|u| u.as_ref().is_some_and(|u| u["uid"] == uid))
            };
            // showFriendsButton
            let show_friends = move || {
                let uid = s("uid").as_str().unwrap_or_default().to_string();
                account.user.with(Option::is_some) && !own() && !crate::connections::has_connection(&uid, None)
            };
            view! {
                <Show when=move || !own()>
                    {move || side(if show_friends() { "rounded-tr" } else { "rounded-tr rounded-br" }, "Report user", "fa-flag", Box::new(move || {
                        if account.user.with_untracked(Option::is_none) {
                            ui.notify("You must be logged in to submit a report".into());
                            return;
                        }
                        if let Some(r) = REPORT.with(|r| r.get()) {
                            r.set(Some(profile.get_untracked()));
                        }
                    }))}
                </Show>
                <Show when=show_friends>
                    {side("rounded-br", "Send friend request", "fa-user-plus", Box::new(move || {
                        let (name, uid) = (name(), s("uid").as_str().map(String::from));
                        leptos::task::spawn_local(async move { let _ = crate::connections::add(name, uid).await; });
                    }))}
                </Show>
            }
            .into_any()
        }
    };
    let divider = |classes: &'static str| view! { <div class=cn(&["tw-hidden h-full w-2 rounded bg-bg", classes])></div> };
    view! {
        <div class="grid grid-cols-[1fr_minmax(0,2rem)] rounded bg-sub-alt">
            <div class=grid>
                // AvatarAndName
                <div class=move || cn(&["grid w-full grid-cols-[5rem_1fr] items-center gap-4 self-center text-sub",
                    if v() == Layout::HasSocials { "sm:col-span-2 md:col-span-1" } else { "" }])>
                    <div class="grid aspect-square h-[1.25em] w-[1.25em] place-items-stretch h-auto w-full place-self-center">
                        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 502 512" class="fill-current transition-colors duration-125">
                            <path d="M248 8C111 8 0 119 0 256s111 248 248 248 248-111 248-248S385 8 248 8zm0 96c48.6 0 88 39.4 88 88s-39.4 88-88 88-88-39.4-88-88 39.4-88 88-88zm0 344c-58.7 0-111.3-26.6-146.5-68.2 18.8-35.4 55.6-59.8 98.5-59.8 2.4 0 4.8.4 7.1 1.1 13 4.2 26.6 6.9 40.9 6.9 14.3 0 28-2.7 40.9-6.9 2.3-.7 4.7-1.1 7.1-1.1 42.9 0 79.7 24.4 98.5 59.8C359.3 421.4 306.7 448 248 448z"></path>
                        </svg>
                    </div>
                    <div class="flex h-min flex-col gap-1 text-xs [&>div]:w-fit">
                        {move || {
                            let p = profile.get();
                            let friend = crate::connections::has_connection(p["uid"].as_str().unwrap_or_default(), Some("accepted"));
                            let flags = crate::friends::user_flags(p["banned"] == true, p["lbOptOut"] == true, friend);
                            view! {
                                <AutoShrink upper_limit_rem=2.0 text=Signal::derive(name)>
                                    <div class="flex flex-row gap-1 pl-1 text-sub">{flags}</div>
                                </AutoShrink>
                            }
                        }}
                        {move || {
                            let p = profile.get();
                            let badges = p["inventory"]["badges"].as_array().cloned().unwrap_or_default();
                            let selected = badges.iter().find(|b| b["selected"] == true).and_then(|b| b["id"].as_u64());
                            let others: Vec<u64> = badges.iter().filter(|b| b["selected"] != true).filter_map(|b| b["id"].as_u64()).collect();
                            let pos = balloon_pos();
                            view! {
                                <div class="flex flex-col gap-1 text-base">
                                    {crate::badges::user_badge(selected, "w-max", None, pos)}
                                    {(!others.is_empty()).then(|| view! {
                                        <div class="flex flex-row gap-1">
                                            {others.into_iter().map(|id| crate::badges::user_badge_icon(id, pos)).collect_view()}
                                        </div>
                                    })}
                                </div>
                            }
                        }}
                        <div class="grid">
                            <span aria-label=age_hint data-balloon-pos=balloon_pos>
                                {move || format!("Joined {}", date_format(added_at(), "dd MMM yyyy"))}
                            </span>
                            {move || (streak() > 1.0).then(|| view! {
                                <span aria-label=format!("Longest streak: {}", streak_text(s("maxStreak").as_f64().unwrap_or(0.0)))
                                    data-balloon-pos=balloon_pos() data-balloon-break="" data-balloon-length="large">
                                    {format!("Current streak {}", streak_text(streak()))}
                                </span>
                            })}
                        </div>
                    </div>
                    <div class="col-span-2 flex w-full items-center gap-2">
                        <div class="shrink-0 text-text" aria-label=move || format!("{} total xp", format_xp(xp())) data-balloon-pos="up">
                            {move || xp_details().level}
                        </div>
                        <div class="h-2 w-full rounded bg-bg" aria-label=move || format!("{}%", engine::js::math_round(xp_details().level_progress_percent)) data-balloon-pos="up">
                            <div class="h-full rounded bg-main" style:width=move || format!("{}%", xp_details().level_progress_percent)></div>
                        </div>
                        <div class="shrink-0 text-xs"
                            aria-label=move || { let d = xp_details(); format!("{} xp until next level", format_xp(d.level_max_xp - d.level_current_xp)) }
                            data-balloon-pos="up">
                            {move || { let d = xp_details(); format!("{}/{} ", format_xp(d.level_current_xp), format_xp(d.level_max_xp)) }}
                        </div>
                    </div>
                </div>
                // BioAndKeyboard
                {move || matches!(v(), Layout::Full | Layout::HasBioOrKeyboard).then(|| {
                    let d = details();
                    let item = |label: &'static str, text: Option<String>| text.filter(|t| !t.is_empty()).map(|t| view! {
                        <div><div class="text-sub">{label}</div><div>{t}</div></div>
                    });
                    let hb = v() == Layout::HasBioOrKeyboard;
                    view! {
                        {divider(if hb { "md:order-3 md:block" } else { "md:block lg:order-3" })}
                        <div class=cn(&["flex h-full flex-col content-center justify-around gap-2 overflow-hidden text-sm whitespace-pre-line",
                            if hb { "md:order-4" } else { "md:col-span-2 lg:order-4 lg:col-span-1" }])>
                            {item("bio", d["bio"].as_str().map(String::from))}
                            {item("keyboard", d["keyboard"].as_str().map(String::from))}
                        </div>
                    }
                })}
                // TypingStats
                {move || {
                    let st = stats();
                    let l = v();
                    view! {
                        {divider(match l {
                            Layout::Basic | Layout::HasSocials => "md:block",
                            Layout::HasBioOrKeyboard => "md:order-1 md:block",
                            Layout::Full => "lg:order-1 lg:block",
                        })}
                        <div class=cn(&["grid grid-cols-[repeat(auto-fit,minmax(10rem,1fr))] gap-2", match l {
                            Layout::Basic => "sm:grid-cols-3 md:grid-cols-1 lg:grid-cols-3 lg:text-[1.25rem]",
                            Layout::HasBioOrKeyboard => "sm:col-span-2 md:order-2 md:col-span-1 md:grid-cols-1",
                            Layout::HasSocials => "sm:col-span-2 sm:grid-cols-3 md:col-span-1 md:grid-cols-1 lg:grid-cols-3 xl:text-[1.25rem]",
                            Layout::Full => "sm:col-span-2 sm:grid-cols-3 md:col-span-3 md:grid-cols-3 lg:order-2 lg:col-span-1 lg:grid-cols-1",
                        }])>
                            <div class="flex flex-col">
                                <div class="text-em-sm text-sub">"tests started"</div>
                                <div class="text-em-2xl leading-8">{st["startedTests"].as_f64().unwrap_or(0.0)}</div>
                            </div>
                            <div class="flex w-max flex-col" aria-label=completed_hint() data-balloon-pos=completed_hint().map(|_| "up")>
                                <div class="text-em-sm text-sub">"tests completed"</div>
                                <div class="text-em-2xl leading-8">{st["completedTests"].as_f64().unwrap_or(0.0)}</div>
                            </div>
                            <div class="flex flex-col">
                                <div class="text-em-sm text-sub">"time typing"</div>
                                <div class="text-em-2xl leading-8">
                                    {engine::live_stats::seconds_to_string(engine::js::math_round(st["timeTyping"].as_f64().unwrap_or(0.0)), true, true,
                                        engine::live_stats::Delimiter::Colon, true, false)}
                                </div>
                            </div>
                        </div>
                    }
                }}
                // Socials
                {move || matches!(v(), Layout::Full | Layout::HasSocials).then(|| {
                    let sp = details()["socialProfiles"].clone();
                    let full = v() == Layout::Full;
                    let get = |k: &str| sp[k].as_str().filter(|s| !s.is_empty()).map(String::from);
                    let any = get("github").is_some() || get("twitter").is_some() || get("website").is_some();
                    let link = |href: String, icon: &'static str, label: String| view! {
                        <a href=href target="_blank" rel="noopener noreferrer" class=button_class(Variant::Text, false, false, "")
                            data-ui-variant="text" data-ui-element="button" aria-label=label data-balloon-pos="up">
                            <i class=format!("{icon} fa-fw")></i>
                        </a>
                    };
                    view! {
                        {divider(if full { "md:hidden lg:order-5 lg:block" } else { "md:block" })}
                        <div class=cn(&["grid h-full md:place-content-center", if full { "lg:order-6" } else { "" }])>
                            {any.then(|| view! { <div class=cn(&["text-sm text-sub md:hidden", if full { "md:block lg:hidden" } else { "" }])>"socials"</div> })}
                            <div class=cn(&["flex gap-2 text-2xl text-text md:flex-col lg:h-full lg:flex-col lg:justify-around [&>a]:p-0 [&>a]:text-text [&>a]:hover:text-main",
                                if full { "md:flex-row" } else { "" }])>
                                {get("github").map(|g| link(format!("https://github.com/{g}"), "fab fa-github", g))}
                                {get("twitter").map(|t| link(format!("https://x.com/{t}"), "fab fa-twitter", t))}
                                {get("website").map(|w| link(w.clone(), "fas fa-globe", w))}
                            </div>
                        </div>
                    }
                })}
            </div>
            <div class="flex h-full flex-col">{actions}</div>
        </div>
    }
}

// ---------------------------------------------------------------------------
// EditProfileModal.tsx

fn textarea(value: RwSignal<String>, max: usize) -> impl IntoView {
    view! {
        <div class="grid w-full">
            <textarea dir="auto" maxlength=max
                class="col-start-1 row-start-1 w-full resize-y rounded border-none bg-sub-alt p-[0.5em] text-em-base leading-[1.25em] caret-main outline-none focus-visible:shadow-[0_0_0_0.1rem_var(--bg-color),0_0_0_0.2rem_var(--text-color)] pr-[1.85em]"
                prop:value=move || value.get()
                on:input=move |e| value.set(event_target_value(&e))></textarea>
        </div>
        <div class="mt-1 text-base">{move || format!("{}/{max}", value.with(|v| v.encode_utf16().count()))}</div>
    }
}

/// `EditProfile`.
#[component]
pub fn EditProfileModal() -> impl IntoView {
    let account = use_context::<crate::account::Account>().unwrap();
    let Some(open) = EDIT_OPEN.with(|e| e.get()) else { return ().into_any() };
    (move || {
        if !open.get() {
            return ().into_any();
        }
        let user = account.user.get_untracked().unwrap_or(Value::Null);
        let d = &user["profileDetails"];
        let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let bio = RwSignal::new(s(&d["bio"]));
        let keyboard = RwSignal::new(s(&d["keyboard"]));
        let fields = [("github", 39usize), ("twitter", 15), ("website", 200)].map(|(k, max)| {
            let f = Field::new(true);
            f.value.set(s(&d["socialProfiles"][k]));
            (k, max, f)
        });
        let show_activity = RwSignal::new(d["showActivityOnPublicProfile"].as_bool().unwrap_or(true));
        // the badge picker: "none" (-1), then the user's badges
        let owned: Vec<i64> = user["inventory"]["badges"].as_array().map(|a| a.iter().filter_map(|b| b["id"].as_i64()).collect()).unwrap_or_default();
        let badge_id = RwSignal::new(
            user["inventory"]["badges"].as_array().and_then(|a| a.iter().find(|b| b["selected"] == true)).and_then(|b| b["id"].as_i64()).unwrap_or(-1),
        );
        let close = move || open.set(false);
        let validate = move |k: &'static str, f: Field| {
            move || {
                let v = f.value.get_untracked();
                let err = if v.is_empty() {
                    None
                } else if k == "website" {
                    (!v.starts_with("https://") || v.len() <= 8 || v.contains(char::is_whitespace)).then_some("Invalid url")
                } else if !v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
                    Some("Only letters, numbers, underscores, dots and hyphens allowed")
                } else if v.starts_with('.') {
                    Some("Cannot start with a dot")
                } else {
                    None
                };
                f.errors.set(err.map(|e| vec![e.to_string()]).unwrap_or_default());
            }
        };
        let fields_v = fields;
        let valid = move || fields_v.iter().all(|(_, _, f)| f.errors.with(Vec::is_empty));
        let submit = move || {
            if !valid() {
                return;
            }
            let get = |k: &str| fields_v.iter().find(|(n, _, _)| *n == k).map(|(_, _, f)| f.value.get_untracked()).unwrap_or_default();
            let body = json!({
                "bio": bio.get_untracked(),
                "keyboard": keyboard.get_untracked(),
                "socialProfiles": { "twitter": get("twitter"), "github": get("github"), "website": get("website") },
                "showActivityOnPublicProfile": show_activity.get_untracked(),
                "selectedBadgeId": badge_id.get_untracked(),
            });
            leptos::task::spawn_local(async move {
                let (status, resp) = call("PATCH", "/users/profile", Some(&body)).await;
                if status != 200 {
                    notify(|ui| ui.notify_error(format!("Failed to update profile: {}", resp["message"].as_str().unwrap_or("Unknown error"))));
                    return;
                }
                close();
                crate::account::refresh_user().await;
                notify(|ui| ui.notify_success("Profile updated".into()));
            });
        };
        let submit = StoredValue::new(submit);
        let enabled = Signal::stored(false);
        let label = |t: &'static str| view! { <label class="mb-[0.25em] block text-sub">{t}</label> };
        let social = move |i: usize, prefix: Option<&'static str>| {
            let (k, _max, f) = fields_v[i];
            let input = crate::account::input_field(f, "", "off", false, enabled, validate(k, f));
            view! {
                <div>
                    {label(k)}
                    {match prefix {
                        Some(p) => view! {
                            <div class="flex items-center"><p class="my-2 mr-2">{p}</p><div class="w-full max-w-60">{input}</div></div>
                        }.into_any(),
                        None => input.into_any(),
                    }}
                </div>
            }
        };
        view! {
            <div id="EditProfile" class="modalWrapper animatedModalWrapper"
                on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
                on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }>
                <div class="modal animatedModal maxW600" tabindex="-1">
                    <div class="modalTitle">"Edit Profile"</div>
                    <form class="grid gap-4" on:submit=move |e: ev::SubmitEvent| { e.prevent_default(); submit.with_value(|f| f()); }>
                        <div>{label("name")}<div>"To update your name, go to Account Settings > Account > Update account name"</div></div>
                        <div>{label("avatar")}<div>"To update your avatar make sure your Discord account is linked, then go to Account Settings > Account > Discord Integration and click \"Update Avatar\""</div></div>
                        <div>{label("bio")}{textarea(bio, 250)}</div>
                        <div>{label("keyboard")}{textarea(keyboard, 75)}</div>
                        {social(0, Some("https://github.com/"))}
                        {social(1, Some("https://x.com/"))}
                        {social(2, None)}
                        <div>
                            {label("badge")}
                            <div class="flex flex-wrap gap-2">
                                {std::iter::once(-1).chain(owned.iter().copied()).map(|id| view! {
                                    <button type="button"
                                        class=move || button_class(Variant::Button, badge_id.get() == id, false,
                                            if badge_id.get() == id { "p-0 hover:opacity-100 opacity-100" } else { "p-0 opacity-25 hover:opacity-100" })
                                        on:click=move |_| badge_id.set(id)>
                                        {crate::badges::user_badge_with(id, "p-1.5 text-em-sm", Some("md"), None)}
                                    </button>
                                }).collect_view()}
                            </div>
                        </div>
                        <div>{label("public activity")}{crate::tags::checkbox(show_activity, "Include test activity graph on your public profile.".into())}</div>
                        <button type="submit" class=move || button_class(Variant::Button, false, !valid(), "") disabled=move || !valid()>"save"</button>
                    </form>
                </div>
            </div>
        }
        .into_any()
    })
    .into_any()
}

// ---------------------------------------------------------------------------
// UserReportModal.tsx (the captcha is not available on this server)

/// `ReportUserCommentSchema`: no `/`, `<` or `>`, at most 250 characters.
fn comment_valid(c: &str) -> bool {
    c.encode_utf16().count() <= 250 && !c.contains(['/', '<', '>'])
}

#[component]
pub fn UserReportModal() -> impl IntoView {
    let Some(report) = REPORT.with(|r| r.get()) else { return ().into_any() };
    (move || {
        let Some(user) = report.get() else { return ().into_any() };
        let close = move || report.set(None);
        let name = user["name"].as_str().unwrap_or_default().to_string();
        let uid = user["uid"].as_str().unwrap_or_default().to_string();
        let reason = RwSignal::new("Inappropriate name".to_string());
        let comment = RwSignal::new(String::new());
        let mut options: Vec<crate::slim_select::SsOption> = ["Inappropriate name", "Inappropriate bio", "Inappropriate social links"]
            .iter()
            .map(|r| crate::slim_select::SsOption { text: r.to_string(), value: r.to_string() })
            .collect();
        if user["lbOptOut"] != true {
            options.push(crate::slim_select::SsOption { text: "Suspected cheating".into(), value: "Suspected cheating".into() });
        }
        let select = crate::slim_select::slim_select_with(
            std::sync::Arc::new(crate::slim_select::SsData::Flat(options)),
            false,
            0,
            None,
            false,
            move || vec![reason.get()],
            move |v| if let Some(r) = v.into_iter().next() { reason.set(r) },
        );
        let valid = move || comment.with(|c| !c.is_empty() && comment_valid(c));
        let submit = move || {
            if !valid() {
                notify(|ui| ui.notify("Please fill in all fields".into()));
                return;
            }
            let body = json!({ "uid": uid, "reason": reason.get_untracked(), "comment": comment.get_untracked(), "captcha": "" });
            leptos::task::spawn_local(async move {
                let (status, resp) = call("POST", "/users/report", Some(&body)).await;
                if status != 200 {
                    notify(|ui| ui.notify_error(format!("Failed to report user: {}", resp["message"].as_str().unwrap_or("Unknown error"))));
                    return;
                }
                notify(|ui| ui.notify_success("Report submitted. Thank you!".into()));
                report.set(None);
            });
        };
        let submit = StoredValue::new(submit);
        let label = |t: &'static str| view! { <label class="mb-[0.25em] block text-sub">{t}</label> };
        view! {
            <div id="UserReportModal" class="modalWrapper animatedModalWrapper"
                on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
                on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }>
                <div node_ref=crate::modals::focus_on_mount() class="modal animatedModal max-w-3xl" tabindex="-1">
                    <div class="modalTitle">{format!("Report user {name}")}</div>
                    <p>"Please report users responsibly and add comments in English only. Misuse may result in you losing access to this feature."</p>
                    <form class="flex flex-col gap-4" on:submit=move |e: ev::SubmitEvent| { e.prevent_default(); submit.with_value(|f| f()); }>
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
                </div>
            </div>
        }
        .into_any()
    })
    .into_any()
}
