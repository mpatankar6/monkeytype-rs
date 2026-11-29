#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! Accounts: the API client (`ape/`), signing in and out (`auth.tsx`,
//! `firebase.ts`), the user's data (`session-data.ts`), result saving
//! (`saveResult` in `test-logic.ts`), and the login page and header account
//! button (`pages/login/`, `layout/header/`).
//!
//! The server is `crates/server` under `/api`. It replaces Firebase with its
//! own email and password accounts; the session token is kept in
//! localStorage ("remember me") or sessionStorage.

use std::cell::Cell;

use leptos::{ev, prelude::*};
use serde_json::{json, Value};
use wasm_bindgen::JsCast;

use crate::view_model::{Page, Ui};

const API: &str = "/api";
const TOKEN_KEY: &str = "authToken";

/// The signed-in user's state.
#[derive(Clone, Copy)]
pub struct Account {
    /// `getUserData()`: `GET /users`, or None while signed out.
    pub user: RwSignal<Option<Value>>,
    /// The user's data is loading (after signing in or on boot).
    pub loading: RwSignal<bool>,
    /// `getAccountButtonSpinner()`.
    pub spinner: RwSignal<bool>,
    /// `getLoginPageInputsEnabled()`.
    pub inputs_enabled: RwSignal<bool>,
    /// The results collection (`GET /results`), loaded by the account page.
    pub results: RwSignal<Option<Vec<Value>>>,
}

thread_local! {
    static ACCOUNT: Cell<Option<Account>> = const { Cell::new(None) };
    static UI: Cell<Option<Ui>> = const { Cell::new(None) };
}

impl Account {
    pub fn new() -> Self {
        Self {
            user: RwSignal::new(None),
            loading: RwSignal::new(false),
            spinner: RwSignal::new(false),
            inputs_enabled: RwSignal::new(true),
            results: RwSignal::new(None),
        }
    }

    pub fn register(self, ui: Ui) {
        ACCOUNT.with(|a| a.set(Some(self)));
        UI.with(|u| u.set(Some(ui)));
    }
}

impl Default for Account {
    fn default() -> Self {
        Self::new()
    }
}

pub fn get() -> Option<Account> {
    ACCOUNT.with(|a| a.get())
}

fn ui() -> Option<Ui> {
    UI.with(|u| u.get())
}

/// `isAuthenticated()`.
pub fn is_authenticated() -> bool {
    get().is_some_and(|a| a.user.with_untracked(Option::is_some))
}

/// The user's data is still loading.
pub fn is_loading() -> bool {
    get().is_some_and(|a| a.loading.get_untracked())
}

fn window() -> web_sys::Window {
    web_sys::window().expect("no window")
}

fn token() -> Option<String> {
    let w = window();
    let from = |s: Option<web_sys::Storage>| s.and_then(|s| s.get_item(TOKEN_KEY).ok().flatten());
    from(w.local_storage().ok().flatten()).or_else(|| from(w.session_storage().ok().flatten()))
}

/// `setPersistence(rememberMe)`: localStorage survives the browser closing.
fn store_token(token: &str, remember: bool) {
    clear_token();
    let w = window();
    let storage = if remember { w.local_storage() } else { w.session_storage() };
    if let Ok(Some(s)) = storage {
        let _ = s.set_item(TOKEN_KEY, token);
    }
}

fn clear_token() {
    let w = window();
    for s in [w.local_storage(), w.session_storage()].into_iter().flatten().flatten() {
        let _ = s.remove_item(TOKEN_KEY);
    }
}

/// An API call: the status and the JSON body (`{message, data}`). Network
/// failures come back as status 500, like upstream's ts-rest adapter.
pub async fn call(method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    let headers = web_sys::Headers::new().expect("headers");
    let _ = headers.set("Accept", "application/json");
    if let Some(t) = token() {
        let _ = headers.set("Authorization", &format!("Bearer {t}"));
    }
    if let Some(b) = body {
        let _ = headers.set("Content-Type", "application/json");
        init.set_body(&wasm_bindgen::JsValue::from_str(&b.to_string()));
    }
    init.set_headers(&headers);
    let url = format!("{API}{path}");
    let fail = |message: String| (500, json!({ "message": message }));
    let resp = match wasm_bindgen_futures::JsFuture::from(window().fetch_with_str_and_init(&url, &init)).await {
        Ok(r) => r,
        Err(e) => return fail(e.as_string().unwrap_or_else(|| "Failed to fetch".into())),
    };
    let Ok(resp) = resp.dyn_into::<web_sys::Response>() else { return fail("Unknown error".into()) };
    let status = resp.status();
    let text = match resp.text() {
        Ok(p) => wasm_bindgen_futures::JsFuture::from(p).await.ok().and_then(|t| t.as_string()).unwrap_or_default(),
        Err(_) => String::new(),
    };
    let body = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "message": "Unknown error" }));
    if status >= 400 {
        web_sys::console::error_1(&format!("{method} {path} failed: {status} {text}").into());
    }
    (status, body)
}

fn message(body: &Value) -> String {
    body["message"].as_str().unwrap_or("Unknown error").to_string()
}

/// Boot: restore the session if a token was kept.
pub fn init() {
    if token().is_some() {
        if let Some(a) = get() {
            a.loading.set(true);
        }
        leptos::task::spawn_local(load_user_data(false));
    }
}

/// `session-data.ts` `getDataAndInit`: the user and their config, as the
/// user data loading step (`waitForUserData` in `router/routes.ts`).
async fn load_user_data(after_sign_in: bool) {
    let Some(account) = get() else { return };
    account.loading.set(true);
    // one bar for the download and the page it lands on
    let landing = if after_sign_in { Some(Page::Account) } else { crate::controller::boot_page() };
    let landing_steps = landing.map(crate::loading_page::route_steps).unwrap_or(0);
    crate::loading_page::plan(1 + landing_steps);
    // (status, the failed response) of a failed download
    let failure: std::rc::Rc<std::cell::RefCell<Option<(u16, String)>>> = Default::default();
    let failed = failure.clone();
    let download = async move {
        let ((user_status, user), (config_status, config)) =
            futures_join(call("GET", "/users", None), call("GET", "/configs", None)).await;
        if user_status == 401 || user_status == 404 {
            // the session ended (signed out elsewhere, or the account is gone)
            clear_token();
            signed_out(account);
            if user_status == 404 && let Some(ui) = ui() {
                ui.notify_error(message(&user));
            }
            return Ok(false);
        }
        if user_status != 200 || config_status != 200 {
            let (status, body) = if user_status != 200 { (user_status, &user) } else { (config_status, &config) };
            let reason = message(body);
            *failed.borrow_mut() = Some((status, reason.clone()));
            return Err(reason);
        }
        account.results.set(None);
        account.user.set(Some(user["data"].clone()));
        crate::controller::set_authenticated(true);
        leptos::task::spawn_local(crate::tags::load_presets());
        // RemoteConfig.applyFromServer: the server's config, or the defaults
        crate::controller::apply_remote_config(&config["data"]);
        Ok(true)
    };
    let mut signed_in = false;
    let result = crate::loading_page::run_step(&crate::loading_page::USER_DATA, async {
        signed_in = download.await?;
        Ok(())
    })
    .await;
    account.loading.set(false);
    if let Err(message) = result {
        // userDataHint: the sign in worked, our server didn't
        let status = failure.borrow().as_ref().map(|(s, _)| *s).unwrap_or(500);
        let hint = if status == 429 {
            "You're signed in, but our server got too many requests.\nWait a minute before retrying (refreshing to restart a test causes this - use tab instead)."
        } else {
            "You're signed in, but your account data couldn't be loaded from our server."
        };
        let detail = failure.borrow_mut().take().map(|(_, reason)| reason).unwrap_or(message);
        crate::loading_page::fail(
            crate::loading_page::LoadError {
                message: hint.into(),
                detail: Some(detail),
                icon: Some("fa-exclamation-triangle"),
                fallback: Some("Continue signed out"),
            },
            move || leptos::task::spawn_local(load_user_data(after_sign_in)),
            // a failed load needn't block the site
            Some(std::rc::Rc::new(move || {
                clear_token();
                signed_out(account);
                crate::loading_page::clear_error();
                crate::controller::show_page(crate::controller::current_page());
            })),
        );
        return;
    }
    if !signed_in {
        crate::loading_page::finish(false);
        return;
    }
    crate::last_result::on_user_loaded();
    if after_sign_in {
        crate::controller::show_page(Page::Account);
    } else if crate::controller::boot_page().is_none() {
        crate::loading_page::navigate(crate::controller::current_page());
    }
    // else boot shows its first page next, which runs its step under this plan
}

/// `Promise.all` for two futures.
async fn futures_join<A, B>(a: impl std::future::Future<Output = A>, b: impl std::future::Future<Output = B>) -> (A, B) {
    use std::pin::pin;
    use std::task::Poll;
    let mut a = pin!(a);
    let mut b = pin!(b);
    let mut ra = None;
    let mut rb = None;
    std::future::poll_fn(|cx| {
        if ra.is_none()
            && let Poll::Ready(v) = a.as_mut().poll(cx)
        {
            ra = Some(v);
        }
        if rb.is_none()
            && let Poll::Ready(v) = b.as_mut().poll(cx)
        {
            rb = Some(v);
        }
        if ra.is_some() && rb.is_some() { Poll::Ready(()) } else { Poll::Pending }
    })
    .await;
    (ra.unwrap(), rb.unwrap())
}

fn signed_out(account: Account) {
    account.user.set(None);
    crate::tags::clear();
    account.results.set(None);
    account.loading.set(false);
    account.spinner.set(false);
    crate::controller::set_authenticated(false);
}

/// `signIn(email, password, rememberMe)`.
pub async fn sign_in(email: String, password: String, remember: bool) -> Result<(), String> {
    let (status, body) = call("POST", "/auth/signin", Some(&json!({ "email": email, "password": password }))).await;
    if status != 200 {
        return Err(message(&body));
    }
    let token = body["data"]["token"].as_str().unwrap_or_default();
    store_token(token, remember);
    load_user_data(true).await;
    Ok(())
}

/// `signUp(name, email, password)`: upstream creates the Firebase user, then
/// `POST /users/signup`; here one call does both.
pub async fn sign_up(name: String, email: String, password: String) -> Result<(), String> {
    let (status, body) =
        call("POST", "/auth/signup", Some(&json!({ "name": name, "email": email, "password": password }))).await;
    if status != 200 {
        let detail = body["validationErrors"].as_array().and_then(|e| e.first()).and_then(Value::as_str).map(String::from);
        let msg = detail.unwrap_or_else(|| message(&body));
        let msg = format!("Failed to create account: {msg}");
        if let Some(ui) = ui() {
            ui.notify_error(msg.clone());
        }
        return Err(msg);
    }
    // firebase persistence defaults to local
    store_token(body["data"]["token"].as_str().unwrap_or_default(), true);
    if let Some(ui) = ui() {
        ui.notify_success("Account created".into());
    }
    load_user_data(true).await;
    Ok(())
}

/// `reauthenticate({password})`: the failure's level ("notice" or "error")
/// and message.
pub async fn reauthenticate(password: &str) -> Result<(), (&'static str, String)> {
    if !is_authenticated() {
        return Err(("error", "User is not signed in".into()));
    }
    let (status, body) = call("POST", "/auth/reauthenticate", Some(&json!({ "password": password }))).await;
    match status {
        200 => Ok(()),
        401 => Err(("notice", "Incorrect password".into())),
        _ => Err(("error", format!("Failed to reauthenticate: {}", message(&body)))),
    }
}

/// `reloadAfter(seconds)`.
pub fn reload_after(seconds: u32) {
    let cb = wasm_bindgen::closure::Closure::once_into_js(|| {
        let _ = window().location().reload();
    });
    let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), seconds as i32 * 1000);
}

/// `signOut()`.
pub fn sign_out() {
    let Some(account) = get() else { return };
    if !is_authenticated() {
        return;
    }
    leptos::task::spawn_local(async move {
        let _ = call("POST", "/auth/signout", None).await;
        clear_token();
        signed_out(account);
        // the account pages need a user: their route guard sends you to /login
        if matches!(crate::controller::current_page(), Page::Account | Page::AccountSettings | Page::Friends) {
            crate::controller::show_page(Page::Login);
        }
    });
}

thread_local! {
    static CONFIG_TO_SEND: std::cell::RefCell<serde_json::Map<String, Value>> = std::cell::RefCell::new(serde_json::Map::new());
    static CONFIG_TIMER: Cell<Option<i32>> = const { Cell::new(None) };
}

/// `saveToDatabase` (debounced 1s): send the changed config keys.
pub fn queue_config_changes(changes: serde_json::Map<String, Value>) {
    if !is_authenticated() || changes.is_empty() {
        return;
    }
    CONFIG_TO_SEND.with(|c| c.borrow_mut().extend(changes));
    if let Some(h) = CONFIG_TIMER.with(|t| t.take()) {
        window().clear_timeout_with_handle(h);
    }
    let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
        CONFIG_TIMER.with(|t| t.set(None));
        let changes = CONFIG_TO_SEND.with(|c| std::mem::take(&mut *c.borrow_mut()));
        if changes.is_empty() || !is_authenticated() {
            return;
        }
        let Some(account) = get() else { return };
        account.spinner.set(true);
        leptos::task::spawn_local(async move {
            let (status, body) = call("PATCH", "/configs", Some(&Value::Object(changes))).await;
            account.spinner.set(false);
            if status != 200 && let Some(ui) = ui() {
                ui.notify_response_error("Failed to save config", status, &body);
            }
        });
    });
    if let Ok(h) = window().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 1000) {
        CONFIG_TIMER.with(|t| t.set(Some(h)));
    }
}

/// `getLocalPB` for the current settings (reactive): the PB's speed and accuracy.
pub fn local_pb_for(c: &engine::config::Config, mode2: &str) -> Option<(f64, f64)> {
    let account = get()?;
    let mode = serde_json::to_value(c.mode).ok()?.as_str()?.to_string();
    let filter = engine::results_query::SettingsFilter {
        mode: &mode,
        mode2,
        punctuation: c.punctuation,
        numbers: c.numbers,
        language: &c.language,
        difficulty: c.difficulty.as_str(),
        lazy_mode: c.lazy_mode,
        tag_ids: &[],
    };
    account.user.with(|u| {
        let pb = engine::results_query::local_pb(&u.as_ref()?["personalBests"], &filter, &c.funbox)?;
        Some((pb["wpm"].as_f64().unwrap_or(0.0), pb["acc"].as_f64().unwrap_or(0.0)))
    })
}

/// `getLocalPB`: the user's saved PB for this result's settings.
pub fn local_pb(r: &engine::result::CompletedResult) -> Option<Value> {
    let account = get()?;
    let mode = serde_json::to_value(r.mode).ok()?.as_str()?.to_string();
    let filter = engine::results_query::SettingsFilter {
        mode: &mode,
        mode2: &r.mode2,
        punctuation: r.punctuation,
        numbers: r.numbers,
        language: &r.language,
        difficulty: r.difficulty.as_str(),
        lazy_mode: r.lazy_mode,
        tag_ids: &[],
    };
    account.user.with_untracked(|u| engine::results_query::local_pb(&u.as_ref()?["personalBests"], &filter, &r.funbox).cloned())
}

thread_local! {
    static RETRY_EVENT: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
    /// Whether the saved result had a local PB to beat (`getLocalPB`).
    static HAD_LOCAL_PB: Cell<bool> = const { Cell::new(false) };
}

/// `saveResult(completedEvent, isRetrying)`.
pub fn save_result(result: &engine::result::CompletedResult, result_saving: bool) {
    let Some(ui) = ui() else { return };
    if !result_saving {
        ui.notify_error("Result not saved: disabled by user".into());
        return;
    }
    let Some(uid) = get().and_then(|a| a.user.with_untracked(|u| u.as_ref().and_then(|u| u["uid"].as_str().map(String::from)))) else {
        return;
    };
    HAD_LOCAL_PB.with(|h| h.set(local_pb(result).is_some()));
    let event = result.to_signed_event(&uid);
    send_result(event, false);
}

/// `retrySavingResult()`.
pub fn retry_saving_result() {
    let Some(ui) = ui() else { return };
    let Some(event) = RETRY_EVENT.with(|r| r.borrow().clone()) else {
        ui.notify("Could not retry saving the result as the result no longer exists.".into());
        return;
    };
    if !ui.can_retry_saving.get_untracked() {
        return;
    }
    ui.can_retry_saving.set(false);
    ui.notify("Retrying to save...".into());
    send_result(event, true);
}

/// The friendlier messages `saveResult` swaps in for stale clients.
fn save_error_message(message: &str) -> String {
    if message == "Old key data format" {
        return "Old key data format. Please refresh the page to download the new update. If the problem persists, please contact support.".into();
    }
    // /"result\..+" is (not allowed|required)/i
    let lower = message.to_lowercase();
    let schema = lower.match_indices("\"result.").any(|(i, _)| {
        let rest = &lower[i + 8..];
        rest.char_indices().skip(1).any(|(j, _)| rest[j..].starts_with("\" is not allowed") || rest[j..].starts_with("\" is required"))
    });
    if schema {
        return "Looks like your result data is using an incorrect schema. Please refresh the page to download the new update. If the problem persists, please contact support.".into();
    }
    message.to_string()
}

fn send_result(event: Value, is_retrying: bool) {
    let (Some(ui), Some(account)) = (ui(), get()) else { return };
    account.spinner.set(true);
    leptos::task::spawn_local(async move {
        let (status, body) = call("POST", "/results", Some(&json!({ "result": event }))).await;
        account.spinner.set(false);
        if status != 200 {
            // only allow retrying when the server did not reject the result itself
            if ![460, 461, 463, 464, 465, 466].contains(&status) {
                ui.can_retry_saving.set(true);
                if !is_retrying {
                    RETRY_EVENT.with(|r| *r.borrow_mut() = Some(event));
                }
            }
            let mut body = body;
            body["message"] = save_error_message(&message(&body)).into();
            ui.notify_response_error("Failed to save result", status, &body);
            return;
        }
        let data = &body["data"];
        let is_pb = data["isPb"].as_bool() == Some(true);
        if is_pb {
            // a new pb over an older one
            if HAD_LOCAL_PB.with(Cell::get) {
                crate::confetti::show(crate::controller::is_slow_timer());
            }
            // setCrownType("normal"): the pending crown's text stays
            ui.crown.update(|c| match c {
                Some(c) => c.kind = CrownKind::Normal,
                None => *c = Some(Crown { kind: CrownKind::Normal, text: String::new(), wide: false }),
            });
        } else {
            // showErrorCrownIfNeeded
            let pending = ui.crown.with_untracked(|c| c.as_ref().is_some_and(|c| c.kind == CrownKind::Pending));
            if pending {
                ui.crown.set(Some(Crown {
                    kind: CrownKind::Error,
                    text: "Local PB data is out of sync with the server - please refresh (pb mismatch)".into(),
                    wide: true,
                }));
            }
        }
        ui.can_retry_saving.set(false);
        ui.daily_lb_rank.set(data["dailyLeaderboardRank"].as_i64());
        RETRY_EVENT.with(|r| *r.borrow_mut() = None);
        if is_retrying {
            ui.notify_success("Result saved".into());
        }
        if let Some(t) = crate::tags::state() {
            t.result_id.set(data["insertedId"].as_str().unwrap_or_default().to_string());
        }
        // saveLocalResult: addXp, then refresh the user (pbs, tags, stats) and the results
        if let Some(xp) = data["xp"].as_f64() {
            add_xp(xp, Some(data["xpBreakdown"].clone()).filter(|b| b.is_object()));
        }
        refresh_user().await;
        account.results.set(None);
    });
}

/// `addXp`: into the user data, animated by the XP bar.
pub fn add_xp(xp: f64, breakdown: Option<Value>) {
    let Some(account) = get() else { return };
    let mut resulting = None;
    account.user.update(|u| {
        if let Some(u) = u {
            let total = u["xp"].as_f64().unwrap_or(0.0) + xp;
            u["xp"] = json!(total);
            resulting = Some(total);
        }
    });
    if let Some(total) = resulting {
        crate::xp_bar::show(xp, total, breakdown);
    }
}

/// Re-downloads the user (xp, pbs, tags, stats).
pub async fn refresh_user() {
    let Some(account) = get() else { return };
    let (status, user) = call("GET", "/users", None).await;
    if status == 200 {
        account.user.set(Some(user["data"].clone()));
    }
}

/// The result crown (`resultState.crown`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrownKind {
    Normal,
    Pending,
    Ineligible,
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Crown {
    pub kind: CrownKind,
    pub text: String,
    pub wide: bool,
}

/// `getPbEligibility` and `updateCrown`: the crown shown before the server
/// confirms the PB.
/// `getPbEligibility(...).value`: whether the result may be a PB.
pub fn pb_eligible(r: &engine::result::CompletedResult) -> bool {
    let funboxes_ok = engine::funbox::can_get_pb(&r.funbox);
    r.mode != engine::config::Mode::Quote && funboxes_ok && !(r.stop_on_letter && r.acc < 100.0) && !r.bailed_out
}

pub fn initial_crown(r: &engine::result::CompletedResult, dont_save: bool, fmt: engine::format::Formatting) -> Option<Crown> {
    if r.mode == engine::config::Mode::Quote || dont_save {
        return None;
    }
    let funboxes_ok = engine::funbox::can_get_pb(&r.funbox);
    let reason = if !funboxes_ok {
        Some("funbox")
    } else if r.stop_on_letter && r.acc < 100.0 {
        Some("stop on letter")
    } else if r.bailed_out {
        Some("bailed out")
    } else {
        None
    };
    let local = local_pb(r).and_then(|pb| pb["wpm"].as_f64()).unwrap_or(0.0);
    let diff = r.wpm - local;
    let diff_text = fmt.typing_speed(Some(diff), Some(true));
    match reason {
        None if diff <= 0.0 => None,
        None => Some(Crown { kind: CrownKind::Pending, text: format!("+{diff_text}"), wide: false }),
        Some(reason) if diff <= 0.0 => Some(Crown {
            kind: CrownKind::Warning,
            text: format!("This result is not eligible for a new PB ({reason})"),
            wide: true,
        }),
        Some(reason) => Some(Crown {
            kind: CrownKind::Ineligible,
            text: format!("You could've gotten a new PB (+{diff_text}), but your config does not allow it ({reason})"),
            wide: true,
        }),
    }
}

/// The level shown next to the name.
pub fn level(user: &Value) -> f64 {
    engine::xp::level_from_total_xp(user["xp"].as_f64().unwrap_or(0.0))
}

// ---------------------------------------------------------------------------
// header

/// `DiscordAvatar` fallback "user".
fn user_icon() -> impl IntoView {
    view! {
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 448 512" class="avatarIcon">
            <path d="M224 256c70.7 0 128-57.3 128-128S294.7 0 224 0 96 57.3 96 128s57.3 128 128 128zm89.6 32h-16.7c-22.2 10.2-46.9 16-72.9 16s-50.6-5.8-72.9-16h-16.7C60.2 288 0 348.2 0 422.4V464c0 26.5 21.5 48 48 48h352c26.5 0 48-21.5 48-48v-41.6c0-74.2-60.2-134.4-134.4-134.4z"></path>
        </svg>
    }
}

/// The nav's account button and menu (`Nav.tsx`, `User.tsx`, `AccountMenu.tsx`),
/// or the login button while signed out.
#[component]
pub fn NavAccount() -> impl IntoView {
    let account = use_context::<Account>().unwrap();
    let ui = use_context::<Ui>().unwrap();
    let menu_open = RwSignal::new(false);
    let coarse = move || window().match_media("(pointer: coarse)").ok().flatten().is_some_and(|m| m.matches());
    let _ = window_event_listener(ev::click, move |e: web_sys::MouseEvent| {
        if !menu_open.get_untracked() {
            return;
        }
        let inside = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|el| el.closest(".accountButtonAndMenu").ok().flatten().is_some());
        if !inside {
            menu_open.set(false);
        }
    });
    // showFriendsNotificationBubble
    let pending_requests = move || !crate::connections::pending().is_empty();
    let menu_button = move |text: &'static str, icon: &'static str, f: fn()| {
        view! {
            <button type="button" class="accountMenuButton" on:click=move |_| { menu_open.set(false); f() }>
                <i class=format!("fas fa-fw {icon}")></i>{text}
            </button>
        }
    };
    view! {
        <Show
            when=move || account.user.with(Option::is_some)
            fallback=move || view! {
                <button class="textButton navButton" aria-label="account" data-nav-item="login"
                    on:click=move |_| crate::controller::show_page(Page::Login)>
                    <i class="fa-user far fa-fw"></i>
                </button>
            }
        >
            <div class="navAccount">
            <div class="accountButtonAndMenu" class:open=move || menu_open.get()>
                <button class="textButton navButton accountButton" data-nav-item="account"
                    on:click=move |e: ev::MouseEvent| {
                        if coarse() {
                            e.prevent_default();
                            menu_open.update(|o| *o = !*o);
                            return;
                        }
                        crate::controller::show_page(Page::Account)
                    }>
                    <div class="user">
                        <div class="avatar" data-ui-element="navAvatar">
                            <Show when=pending_requests>
                                <div class="notificationBubble atCorner" data-ui-element="notificationBubble"></div>
                            </Show>
                            <Show when=move || account.spinner.get() fallback=user_icon>
                                <i class="fas fa-circle-notch fa-spin"></i>
                            </Show>
                        </div>
                        <div class="name">{move || account.user.with(|u| u.as_ref().and_then(|u| u["name"].as_str().map(String::from)).unwrap_or_default())}</div>
                        <div class="level" data-ui-element="userLevel">{crate::xp_bar::animated_level}</div>
                    </div>
                </button>
                <div class="accountMenu" class:focusHidden=move || ui.focus_mode.get() data-ui-element="accountMenu">
                    <div class="spacer"></div>
                    <div class="menu" data-ui-element="accountMenu">
                        {menu_button("User stats", "fa-chart-line", || crate::controller::show_page(Page::Account))}
                        <Show when=crate::connections::enabled>
                            <button type="button" class="accountMenuButton relative" on:click=move |_| { menu_open.set(false); crate::controller::show_page(Page::Friends) }>
                                <i class="fas fa-fw fa-user-friends"></i>"Friends"
                                <Show when=pending_requests>
                                    <div class="notificationBubble center" data-ui-element="notificationBubble"></div>
                                </Show>
                            </button>
                        </Show>
                        {menu_button("Public profile", "fa-globe-americas", || {
                            let name = get().and_then(|a| a.user.with_untracked(|u| u.as_ref().and_then(|u| u["name"].as_str().map(String::from))));
                            if let Some(name) = name { crate::profile::show(&name) }
                        })}
                        {menu_button("Account settings", "fa-cog", || crate::controller::show_page(Page::AccountSettings))}
                        {menu_button("Sign out", "fa-sign-out-alt", sign_out)}
                    </div>
                </div>
            </div>
            <div class="relative">
                <crate::xp_bar::AccountXpBar/>
            </div>
            </div>
        </Show>
    }
}

// ---------------------------------------------------------------------------
// login page

/// One form field's state (tanstack form's field meta).
#[derive(Clone, Copy)]
pub(crate) struct Field {
    pub(crate) value: RwSignal<String>,
    pub(crate) touched: RwSignal<bool>,
    pub(crate) errors: RwSignal<Vec<String>>,
    warnings: RwSignal<Vec<String>>,
    pub(crate) validating: RwSignal<bool>,
    has_validators: bool,
}

impl Field {
    pub(crate) fn new(has_validators: bool) -> Self {
        Self {
            value: RwSignal::new(String::new()),
            touched: RwSignal::new(false),
            errors: RwSignal::new(Vec::new()),
            warnings: RwSignal::new(Vec::new()),
            validating: RwSignal::new(false),
            has_validators,
        }
    }

    fn valid(&self) -> bool {
        self.errors.with(Vec::is_empty) && !self.validating.get()
    }
}

/// `FieldIndicator.tsx`.
pub(crate) fn field_indicator(f: Field) -> impl IntoView {
    view! {
        <div class="fieldIndicator">
            {move || {
                if f.validating.get() {
                    view! { <div class="preloader"><i class="fas fa-fw fa-circle-notch fa-spin"></i></div> }.into_any()
                } else if f.touched.get() && !f.errors.with(Vec::is_empty) {
                    view! {
                        <span aria-label=f.errors.get().join(", ") data-balloon-pos="left" data-balloon-length="large">
                            <i class="fas fa-fw fa-times textError"></i>
                        </span>
                    }.into_any()
                } else if !f.warnings.with(Vec::is_empty) {
                    view! {
                        <span aria-label=f.warnings.get().join(", ") data-balloon-pos="left" data-balloon-length="large">
                            <i class="fas fa-exclamation-triangle textMain"></i>
                        </span>
                    }.into_any()
                } else if f.touched.get() && !f.value.with(String::is_empty) {
                    view! { <i class="fas fa-fw fa-check textMain"></i> }.into_any()
                } else {
                    ().into_any()
                }
            }}
        </div>
    }
}

/// `InputField.tsx`.
pub(crate) fn input_field(
    f: Field,
    placeholder: impl Into<String>,
    autocomplete: &'static str,
    password: bool,
    disabled: Signal<bool>,
    on_change: impl Fn() + 'static,
) -> impl IntoView {
    let placeholder: String = placeholder.into();
    let show_password = RwSignal::new(false);
    let shake = RwSignal::new(false);
    let shake_if_invalid = move || {
        if f.touched.get_untracked() && !f.errors.with_untracked(Vec::is_empty) {
            shake.set(true);
            let cb = wasm_bindgen::closure::Closure::once_into_js(move || shake.set(false));
            let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 300);
        }
    };
    let class = match (password, f.has_validators) {
        (true, true) => "formInput withIndicator withPassword",
        (true, false) => "formInput withPassword",
        (false, true) => "formInput withIndicator",
        (false, false) => "formInput",
    };
    view! {
        <div class="inputField" class:shake=move || shake.get()>
            <input class=class
                type=move || if password && !show_password.get() { "password" } else { "text" }
                placeholder=placeholder autocomplete=autocomplete
                disabled=move || disabled.get()
                prop:value=move || f.value.get()
                on:input=move |e| {
                    f.value.set(event_target_value(&e));
                    f.touched.set(true);
                    on_change();
                }
                on:blur=move |_| shake_if_invalid()
                on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Enter" { shake_if_invalid() }/>
            {f.has_validators.then(|| field_indicator(f))}
            {password.then(|| view! {
                <button type="button" tabindex="-1" class="textButton showPassword"
                    class:withIndicator=f.has_validators
                    aria-label=move || if show_password.get() { "hide password" } else { "show password" }
                    data-balloon-pos="up"
                    on:click=move |_| show_password.update(|v| *v = !*v)>
                    <i class=move || if show_password.get() { "fas fa-fw fa-eye-slash" } else { "fas fa-fw fa-eye" }></i>
                </button>
            })}
        </div>
    }
}

/// `UserNameSchema` messages, in zod's order.
pub(crate) fn name_errors(name: &str) -> Vec<String> {
    let mut e = Vec::new();
    let len = name.encode_utf16().count();
    if len < 1 {
        e.push("String must contain at least 1 character(s)".to_string());
    }
    if len > 16 {
        e.push("String must contain at most 16 character(s)".to_string());
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) || name.is_empty() {
        e.push("Only letters, numbers, underscores, dots and hyphens allowed".into());
    }
    if name.starts_with('.') || name.is_empty() {
        e.push("Cannot start with a dot".into());
    }
    e
}

/// zod's `.email()`.
pub(crate) fn email_valid(email: &str) -> bool {
    if email.starts_with('.') || email.contains("..") {
        return false;
    }
    let Some((local, domain)) = email.rsplit_once('@') else { return false };
    let local_ok = !local.is_empty()
        && local.chars().all(|c| c.is_ascii_alphanumeric() || "_'+-.".contains(c))
        && local.chars().last().is_some_and(|c| c.is_ascii_alphanumeric() || "_+-".contains(c));
    let labels: Vec<&str> = domain.split('.').collect();
    let domain_ok = labels.len() >= 2
        && labels[..labels.len() - 1]
            .iter()
            .all(|l| l.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        && labels.last().is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()));
    local_ok && domain_ok
}

/// `NewPasswordSchema` messages.
pub(crate) fn password_errors(p: &str) -> Vec<String> {
    let mut e = Vec::new();
    let len = p.encode_utf16().count();
    if len < 8 {
        e.push("must be at least 8 characters".to_string());
    }
    if len > 64 {
        e.push("must be at most 64 characters".to_string());
    }
    if !p.chars().any(|c| c.is_ascii_uppercase()) {
        e.push("must contain at least one capital letter".into());
    }
    if !p.chars().any(|c| c.is_ascii_digit()) {
        e.push("must contain at least one number".into());
    }
    if !p.chars().any(|c| r##"!@#$%^&*()_+-=[]{};':"\|,.<>/?"##.contains(c)) {
        e.push("must contain at least one special character".into());
    }
    e
}

/// `constants/typo-list.ts`.
const TYPO_LIST: &[&str] = &include!("typo_list.in");

/// `Register.tsx` `emailIsValid`: warnings only.
fn email_warnings(email: &str) -> Vec<String> {
    let mut w = Vec::new();
    // /@.*(student|education|school|\.edu$|\.edu\.|\.ac\.|\.sch\.)/i
    let education = email.to_lowercase().split_once('@').is_some_and(|(_, after)| {
        ["student", "education", "school", ".edu.", ".ac.", ".sch."].iter().any(|k| after.contains(k)) || after.ends_with(".edu")
    });
    if education {
        w.push("Some education emails will fail to receive our messages, or disable the account as soon as you graduate. Consider using a personal email address.".to_string());
    }
    if TYPO_LIST.iter().any(|t| email.ends_with(t)) {
        w.push("Please check your email address, it may contain a typo.".into());
    }
    w
}

/// `Register.tsx`.
#[component]
fn Register() -> impl IntoView {
    let account = use_context::<Account>().unwrap();
    let ui = use_context::<Ui>().unwrap();
    let disabled = Signal::derive(move || !account.inputs_enabled.get());
    let name = Field::new(true);
    let email = Field::new(true);
    let email_verify = Field::new(true);
    let password = Field::new(true);
    let password_verify = Field::new(true);
    let name_check = StoredValue::new(0u32);

    let validate_name = move || {
        let v = name.value.get_untracked();
        let errors = name_errors(&v);
        let ok = errors.is_empty();
        name.errors.set(errors);
        // remote check, debounced 1s
        name_check.update_value(|n| *n += 1);
        let id = name_check.get_value();
        name.validating.set(ok);
        if !ok {
            return;
        }
        let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
            if name_check.get_value() != id {
                return;
            }
            leptos::task::spawn_local(async move {
                let (status, body) = call("GET", &format!("/users/checkName/{}", js_sys::encode_uri_component(&v)), None).await;
                if name_check.get_value() != id {
                    return;
                }
                name.validating.set(false);
                if status != 200 {
                    name.errors.set(vec![message(&body)]);
                } else if body["data"]["available"].as_bool() != Some(true) {
                    name.errors.set(vec!["Name not available".into()]);
                }
            });
        });
        let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 1000);
    };
    let validate_email_verify = move || {
        let ok = email_verify.value.get_untracked() == email.value.get_untracked();
        email_verify.errors.set(if ok { vec![] } else { vec!["verify email not matching email".into()] });
    };
    let validate_email = move || {
        let v = email.value.get_untracked();
        email.errors.set(if email_valid(&v) { vec![] } else { vec!["Invalid email".into()] });
        email.warnings.set(email_warnings(&v));
        if email_verify.touched.get_untracked() {
            validate_email_verify();
        }
    };
    let validate_password_verify = move || {
        let ok = password_verify.value.get_untracked() == password.value.get_untracked();
        password_verify.errors.set(if ok { vec![] } else { vec!["verify password not matching password".into()] });
    };
    let validate_password = move || {
        password.errors.set(password_errors(&password.value.get_untracked()));
        if password_verify.touched.get_untracked() {
            validate_password_verify();
        }
    };
    let fields = [name, email, email_verify, password, password_verify];
    let all_filled = move || fields.iter().all(|f| !f.value.with(String::is_empty));
    let all_valid = move || fields.iter().all(|f| f.valid());
    let untouched = move || fields.iter().all(|f| !f.touched.get());
    let submit = move |e: ev::SubmitEvent| {
        e.prevent_default();
        e.stop_propagation();
        if !all_filled() || !all_valid() {
            ui.notify("Please fill in all fields".into());
            return;
        }
        account.inputs_enabled.set(false);
        let (n, m, p) = (name.value.get_untracked(), email.value.get_untracked(), password.value.get_untracked());
        leptos::task::spawn_local(async move {
            let _ = sign_up(n, m, p).await;
            account.inputs_enabled.set(true);
        });
    };
    view! {
        <div class="loginColumn">
            <h3><i class="fa-user-plus fas"></i>"register"</h3>
            <form action="" autocomplete="off" class="loginForm" on:submit=submit>
                {input_field(name, "username", "new-username", false, disabled, validate_name)}
                {input_field(email, "email", "new-email", false, disabled, validate_email)}
                {input_field(email_verify, "verify email", "verify-email", false, disabled, validate_email_verify)}
                {input_field(password, "password", "new-password", true, disabled, validate_password)}
                {input_field(password_verify, "verify password", "verify-password", true, disabled, validate_password_verify)}
                <button type="submit" class="button"
                    disabled=move || disabled.get() || untouched() || !all_filled() || !all_valid()>
                    <i class="fa-user-plus fas"></i>"sign up"
                </button>
            </form>
        </div>
    }
}

/// `Login.tsx`.
#[component]
fn Login() -> impl IntoView {
    let account = use_context::<Account>().unwrap();
    let ui = use_context::<Ui>().unwrap();
    let disabled = Signal::derive(move || !account.inputs_enabled.get());
    let email = Field::new(false);
    let password = Field::new(false);
    let remember = RwSignal::new(true);
    let filled = move || !email.value.with(String::is_empty) && !password.value.with(String::is_empty);
    let provider = move |name: &'static str| {
        ui.notify_error(format!("Failed to sign in with {name}: {name} sign in is not available on this server"));
    };
    let submit = move |e: ev::SubmitEvent| {
        e.prevent_default();
        e.stop_propagation();
        if !filled() {
            ui.notify("Please fill in all fields".into());
            return;
        }
        account.inputs_enabled.set(false);
        let (m, p, r) = (email.value.get_untracked(), password.value.get_untracked(), remember.get_untracked());
        leptos::task::spawn_local(async move {
            if let Err(msg) = sign_in(m, p, r).await {
                ui.notify_error(format!("Failed to sign in: {msg}"));
            }
            account.inputs_enabled.set(true);
        });
    };
    view! {
        <div class="loginColumn">
            <h3><i class="fa-sign-in-alt fas"></i>"login"</h3>
            <div class="providers">
                <button type="button" class="button" disabled=move || disabled.get() on:click=move |_| provider("Google")>
                    <i class="fa-google fab"></i>
                </button>
                <button type="button" class="button" disabled=move || disabled.get() on:click=move |_| provider("GitHub")>
                    <i class="fa-github fab"></i>
                </button>
            </div>
            <form class="loginForm" on:submit=submit>
                <div class="separator"><div class="line"></div><div>"or"</div><div class="line"></div></div>
                {input_field(email, "email", "current-email", false, disabled, || {})}
                {input_field(password, "password", "current-password", true, disabled, || {})}
                <div>
                    <label class="formCheckbox" class:disabled=move || disabled.get()>
                        <input type="checkbox" class="hidden" id="rememberMe" name="rememberMe"
                            prop:checked=move || remember.get() disabled=move || disabled.get()
                            on:change=move |e| remember.set(event_target_checked(&e))/>
                        <div class="box"><i class="fa-check fas" class:invisible=move || !remember.get()></i></div>
                        <div>"remember me"</div>
                    </label>
                </div>
                <button type="submit" class="button" disabled=move || disabled.get() || !filled()>
                    <i class="fa-sign-in-alt fas"></i>"sign in"
                </button>
            </form>
            <button type="button" class="textButton forgotPassword" disabled=move || disabled.get()
                on:click=move |_| ui.notify_error("Password reset emails are not available on this server".into())>
                "forgot password?"
            </button>
        </div>
    }
}

/// `LoginPage.tsx`.
#[component]
pub fn LoginPage() -> impl IntoView {
    let account = use_context::<Account>().unwrap();
    view! {
        <div class="page pageLogin">
            <Show when=move || !account.inputs_enabled.get()>
                <div class="loginSpinner"><i class="fas fa-fw fa-spin fa-circle-notch"></i></div>
            </Show>
            <div class="loginColumns">
                <Register/>
                <Login/>
            </div>
        </div>
    }
}

#[cfg(test)]
mod save_error_tests {
    use super::save_error_message;

    #[test]
    fn stale_clients_are_told_to_refresh() {
        assert!(save_error_message("Old key data format").starts_with("Old key data format. Please refresh"));
        assert!(save_error_message("\"result.foo\" is not allowed").starts_with("Looks like your result data"));
        assert!(save_error_message("\"Result.a.b\" IS REQUIRED").starts_with("Looks like your result data"));
        // the key needs at least one character
        assert_eq!(save_error_message("\"result.\" is required"), "\"result.\" is required");
        assert_eq!(save_error_message("Missing key data"), "Missing key data");
    }
}
