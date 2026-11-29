//! Port of `components/modals/alerts/` (`AlertsModal.tsx`, `Inbox.tsx`,
//! `Psas.tsx`, `NotificationHistory.tsx`), `collections/inbox.ts` and the
//! PSA list of `elements/psa.tsx` / `states/psas.ts`.

use leptos::{ev, prelude::*};
use serde_json::{json, Value};

use crate::account::call;
use crate::account_page::{button_class, cn, Variant};
use crate::view_model::Ui;

/// `InboxItem`: a mail with its status.
#[derive(Clone, Debug, PartialEq)]
struct InboxItem {
    id: String,
    subject: String,
    body: String,
    timestamp: f64,
    rewards: Vec<Value>,
    /// "unclaimed", "unread", "read" or "deleted".
    status: String,
}

impl InboxItem {
    fn from_json(v: &Value) -> Self {
        let rewards = v["rewards"].as_array().cloned().unwrap_or_default();
        let read = v["read"].as_bool().unwrap_or(false);
        let status = if !rewards.is_empty() && !read {
            "unclaimed"
        } else if read {
            "read"
        } else {
            "unread"
        };
        Self {
            id: v["id"].as_str().unwrap_or_default().to_string(),
            subject: v["subject"].as_str().unwrap_or_default().to_string(),
            body: v["body"].as_str().unwrap_or_default().to_string(),
            timestamp: v["timestamp"].as_f64().unwrap_or(0.0),
            rewards,
            status: status.into(),
        }
    }
}

#[derive(Clone, Copy)]
struct State {
    open: RwSignal<bool>,
    /// None until downloaded.
    inbox: RwSignal<Option<Vec<InboxItem>>>,
    max_mail: RwSignal<u64>,
    fetched_at: StoredValue<f64>,
    /// Status changes not sent yet (`createPacedMutations`): (id, status).
    pending: StoredValue<Vec<(String, String)>>,
    /// Rewards of the mail claimed since the last flush.
    to_claim: StoredValue<Vec<Value>>,
    /// `getPsas()`: (message, level).
    psas: RwSignal<Vec<(String, i64)>>,
}

thread_local! {
    static STATE: std::cell::Cell<Option<State>> = const { std::cell::Cell::new(None) };
}

fn state() -> Option<State> {
    STATE.with(|s| s.get())
}

fn ui() -> Option<Ui> {
    crate::controller::ui()
}

/// Set up the alerts state; call once at startup, before the modal mounts.
pub fn init() {
    let s = State {
        open: RwSignal::new(false),
        inbox: RwSignal::new(None),
        max_mail: RwSignal::new(0),
        fetched_at: StoredValue::new(f64::NEG_INFINITY),
        pending: StoredValue::new(Vec::new()),
        to_claim: StoredValue::new(Vec::new()),
        psas: RwSignal::new(Vec::new()),
    };
    STATE.with(|x| x.set(Some(s)));
}

/// Follow the signed-in user and load the PSAs; call after `account::init`.
pub fn init_after_account() {
    let Some(s) = state() else { return };
    // the inbox belongs to the signed-in user
    if let Some(account) = crate::account::get() {
        let uid = Memo::new(move |_| account.user.with(|u| u.as_ref().and_then(|u| u["uid"].as_str().map(String::from))));
        Effect::new(move |_| {
            uid.track();
            s.inbox.set(None);
            s.fetched_at.set_value(f64::NEG_INFINITY);
        });
    }
    // psa.tsx init(): on every auth state change; signed out from the start
    if !crate::account::get().is_some_and(|a| a.loading.get_untracked()) {
        on_auth_change(false);
    }
    // flushDebounceStrategy maxWait: 5 minutes
    let cb = wasm_bindgen::closure::Closure::<dyn Fn()>::new(flush);
    if let Some(w) = web_sys::window() {
        use wasm_bindgen::JsCast;
        let _ = w.set_interval_with_callback_and_timeout_and_arguments_0(cb.as_ref().unchecked_ref(), 300_000);
    }
    cb.forget();
}

/// `showModal("Alerts")`.
pub fn show() {
    if let Some(s) = state() {
        s.open.set(true);
        refetch_if_stale();
    }
}

/// `elements/psa.tsx` `show()`: the PSAs with their date placeholders filled
/// in, for the alerts list (`addPsa` appends) and the banners.
async fn load_psas() {
    let (status, body) = call("GET", "/psas", None).await;
    if status == 500 || status == 503 {
        crate::banners::show_server_down(status);
        return;
    }
    if status != 200 {
        return;
    }
    let Some(s) = state() else { return };
    let list = body["data"].as_array().cloned().unwrap_or_default();
    let psas: Vec<(String, String, i64, bool)> = list
        .iter()
        .map(|p| {
            let mut message = p["message"].as_str().unwrap_or_default().to_string();
            if let Some(date) = p["date"].as_f64() {
                let diff = date - js_sys::Date::now();
                let text = engine::live_stats::seconds_to_string(diff / 1000.0, false, false, engine::live_stats::Delimiter::Text, false, true);
                message = message
                    .replacen("{dateDifference}", &text, 1)
                    .replacen("{dateNoTime}", &crate::account_page::date_format(date, "dd MMM yyyy"), 1)
                    .replacen("{date}", &crate::account_page::date_format(date, "dd MMM yyyy HH:mm"), 1);
            }
            let id = p["_id"].as_str().unwrap_or_default().to_string();
            (id, message, p["level"].as_i64().unwrap_or(-1), p["sticky"].as_bool().unwrap_or(false))
        })
        .collect();
    s.psas.update(|v| v.extend(psas.iter().map(|(_, m, l, _)| (m.clone(), *l))));
    crate::banners::show_psas(&psas);
}

thread_local! {
    /// The last auth state the PSAs were shown for (`getAuthState()`).
    static AUTH_STATE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// The auth state is known (signed in or out): show the PSAs when it changed.
pub fn on_auth_change(signed_in: bool) {
    if AUTH_STATE.with(|a| a.replace(Some(signed_in))) == Some(signed_in) {
        return;
    }
    leptos::task::spawn_local(load_psas());
}

/// The inbox query: refetched when older than 5 minutes (`staleTime`).
fn refetch_if_stale() {
    let Some(s) = state() else { return };
    if !crate::account::is_authenticated() || js_sys::Date::now() - s.fetched_at.get_value() < 300_000.0 {
        return;
    }
    s.fetched_at.set_value(js_sys::Date::now());
    leptos::task::spawn_local(async move {
        let (status, body) = call("GET", "/users/inbox", None).await;
        if status != 200 {
            let message = format!("Error fetching user inbox: {}", body["message"].as_str().unwrap_or(""));
            if let Some(ui) = ui() {
                ui.notify_error(message);
            }
            s.fetched_at.set_value(f64::NEG_INFINITY);
            return;
        }
        s.max_mail.set(body["data"]["maxMail"].as_u64().unwrap_or(0));
        let items = body["data"]["inbox"].as_array().map(|a| a.iter().map(InboxItem::from_json).collect()).unwrap_or_default();
        s.inbox.set(Some(items));
    });
}

/// The visible inbox: without deleted mail, newest first, then by subject.
fn visible_inbox(s: State) -> Option<Vec<InboxItem>> {
    // signed out: the query is off and the inbox is empty
    if !crate::account::is_authenticated() {
        return Some(Vec::new());
    }
    let mut list: Vec<InboxItem> = s.inbox.get()?.into_iter().filter(|i| i.status != "deleted").collect();
    list.sort_by(|a, b| b.timestamp.total_cmp(&a.timestamp).then_with(|| a.subject.cmp(&b.subject)));
    Some(list)
}

/// `setInboxUnreadSize`: unclaimed and unread mail, kept in the user data.
fn update_unread_size(s: State) {
    let Some(list) = s.inbox.get_untracked() else { return };
    let count = list.iter().filter(|i| i.status == "unclaimed" || i.status == "unread").count();
    if let Some(a) = crate::account::get() {
        a.user.update(|u| {
            if let Some(u) = u
                && u["inboxUnreadSize"].as_u64() != Some(count as u64)
            {
                u["inboxUnreadSize"] = json!(count);
            }
        });
    }
}

/// `mutateInboxItem`: change the status locally; the server hears about it
/// when the modal closes.
fn mutate(id: &str, status: &str) {
    let Some(s) = state() else { return };
    s.inbox.update(|l| {
        if let Some(item) = l.as_mut().and_then(|l| l.iter_mut().find(|i| i.id == id)) {
            if item.status == "unclaimed" {
                s.to_claim.update_value(|c| c.extend(item.rewards.iter().cloned()));
            }
            item.status = status.into();
        }
    });
    s.pending.update_value(|p| {
        p.retain(|(i, _)| i != id);
        p.push((id.to_string(), status.to_string()));
    });
    update_unread_size(s);
}

/// `applyPendingInboxActions`: send the queued changes, then claim their
/// rewards (`claimRewards`).
fn flush() {
    let Some(s) = state() else { return };
    let changes = s.pending.try_update_value(std::mem::take).unwrap_or_default();
    if changes.is_empty() {
        return;
    }
    let rewards = s.to_claim.try_update_value(std::mem::take).unwrap_or_default();
    let ids = |status: &str| changes.iter().filter(|(_, st)| st == status).map(|(id, _)| id.clone()).collect::<Vec<_>>();
    let (read, deleted) = (ids("read"), ids("deleted"));
    let mut body = serde_json::Map::new();
    if !read.is_empty() {
        body.insert("mailIdsToMarkRead".into(), json!(read));
    }
    if !deleted.is_empty() {
        body.insert("mailIdsToDelete".into(), json!(deleted));
    }
    leptos::task::spawn_local(async move {
        let (status, response) = call("PATCH", "/users/inbox", Some(&Value::Object(body))).await;
        if status != 200 {
            if let Some(ui) = ui() {
                ui.notify_error(format!("Error updating user inbox: {}", response["message"].as_str().unwrap_or("")));
            }
            return;
        }
        s.inbox.update(|l| {
            if let Some(l) = l {
                l.retain(|i| !deleted.contains(&i.id));
            }
        });
        claim_rewards(&rewards);
    });
}

/// `claimRewards`: xp and badges go into the user data.
fn claim_rewards(rewards: &[Value]) {
    if rewards.is_empty() {
        return;
    }
    let mut xp = 0.0;
    let mut badge_names = Vec::new();
    let mut badges = Vec::new();
    for r in rewards {
        match r["type"].as_str() {
            Some("xp") => xp += r["item"].as_f64().unwrap_or(0.0),
            Some("badge") => {
                if let Some(badge) = r["item"]["id"].as_u64().and_then(crate::badges::get) {
                    badge_names.push(badge.name);
                    badges.push(r["item"].clone());
                }
            }
            _ => {}
        }
    }
    if let Some(a) = crate::account::get() {
        a.user.update(|u| {
            let Some(u) = u else { return };
            for b in &badges {
                if !u["inventory"].is_object() {
                    u["inventory"] = json!({ "badges": [] });
                }
                if !u["inventory"]["badges"].is_array() {
                    u["inventory"]["badges"] = json!([]);
                }
                if let Some(list) = u["inventory"]["badges"].as_array_mut() {
                    list.push(b.clone());
                }
            }
        });
    }
    if xp > 0.0 {
        crate::account::add_xp(xp, None);
    }
    if !badge_names.is_empty()
        && let Some(ui) = ui()
    {
        ui.notify_success(format!("New badge{} unlocked: {}", if badge_names.len() > 1 { "s" } else { "" }, badge_names.join(", ")));
    }
}

/// date-fns' `formatDistanceToNowStrict`.
fn distance_strict(ms: f64) -> String {
    let seconds = (js_sys::Date::now() - ms) / 1000.0;
    let (n, unit) = if seconds < 60.0 {
        (seconds.round(), "second")
    } else if seconds < 3600.0 {
        ((seconds / 60.0).round(), "minute")
    } else if seconds < 86_400.0 {
        ((seconds / 3600.0).round(), "hour")
    } else if seconds < 86_400.0 * 30.0 {
        ((seconds / 86_400.0).round(), "day")
    } else if seconds < 86_400.0 * 365.0 {
        ((seconds / (86_400.0 * 30.0)).round(), "month")
    } else {
        ((seconds / (86_400.0 * 365.0)).round(), "year")
    };
    format!("{n} {unit}{}", if n == 1.0 { "" } else { "s" })
}

/// `H3` in `Headers.tsx`.
fn h3(icon: &'static str, text: &'static str) -> impl IntoView {
    view! {
        <h3 class="flex place-items-center gap-[0.5em] pb-[0.5em] text-[1em] text-sub">
            <i class=format!("{icon} fas")></i>{text}
        </h3>
    }
}

/// `AlertsSection`.
fn section(title: AnyView, body: AnyView) -> impl IntoView {
    view! {
        <div>
            <div class="flex text-xl">{title}</div>
            <div class="grid min-h-20 items-center gap-4">{body}</div>
        </div>
    }
}

fn nothing() -> AnyView {
    view! { <div class="place-self-center">"Nothing to show"</div> }.into_any()
}

fn inbox_entry(item: InboxItem) -> impl IntoView {
    let unclaimed = item.status == "unclaimed";
    let id = item.id.clone();
    let action = if unclaimed {
        view! {
            <button type="button" class=button_class(Variant::Text, false, false, "") aria-label="Claim" data-balloon-pos="left"
                on:click=move |_| mutate(&id, "read")>
                <i class="fa-gift fas fa-fw"></i>
            </button>
        }
        .into_any()
    } else {
        view! {
            <button type="button" class=button_class(Variant::Text, false, false, "") aria-label="Delete" data-balloon-pos="left"
                on:click=move |_| mutate(&id, "deleted")>
                <i class="fa-trash fas fa-fw"></i>
            </button>
        }
        .into_any()
    };
    view! {
        <div class="grid grid-cols-[0.25rem_auto_max-content] gap-x-2 gap-y-4 [&>div>button]:opacity-0 hover:[&>div>button]:opacity-100">
            <div class=cn(&["rounded-full", if item.status != "read" { "bg-main" } else { "bg-sub-alt" }])></div>
            <div class="flex flex-col gap-1">
                <div class="text-em-sm text-sub opacity-50">{format!("{} ago", distance_strict(item.timestamp))}</div>
                <div class="text-sub">{item.subject.clone()}</div>
                <div>{item.body.clone()}</div>
                {unclaimed.then(|| view! {
                    <div class="flex items-baseline gap-1"><i class="fa-gift fas fa-fw"></i>{item.rewards.len()}</div>
                })}
            </div>
            <div class="content-center">{action}</div>
        </div>
    }
}

#[component]
fn Inbox() -> impl IntoView {
    let s = state().expect("alerts state");
    let list = Memo::new(move |_| visible_inbox(s));
    Effect::new(move |_| {
        s.inbox.track();
        update_unread_size(s);
    });
    let size = move || list.with(|l| l.as_ref().map_or(0, Vec::len));
    let title = view! {
        {h3("fa-inbox", "Inbox")}
        <div class=move || cn(&[
            "grow text-right text-sub",
            if list.with(Option::is_none) { "tw-hidden" } else { "" },
            if size() as u64 >= s.max_mail.get() { "text-error" } else { "" },
        ])>{move || format!("{}/{}", size(), s.max_mail.get())}</div>
    }
    .into_any();
    let body = view! {
        {move || match list.get() {
            None => view! { <div class="preloader grid place-items-center text-main place-self-center text-lg"><i class="fa-circle-notch fa-fw fa-spin fas"></i></div> }.into_any(),
            Some(items) => {
                let any_unclaimed = items.iter().any(|i| i.status == "unclaimed");
                let all_read = !items.is_empty() && items.iter().all(|i| i.status == "read" || i.status == "unread");
                view! {
                    {any_unclaimed.then(|| view! {
                        <button type="button" class=button_class(Variant::Button, false, false, "")
                            on:click=move |_| for i in visible_inbox(s).unwrap_or_default() { if i.status == "unclaimed" { mutate(&i.id, "read") } }>
                            <i class="fa-gift fas fa-fw"></i>"Claim all"
                        </button>
                    })}
                    {all_read.then(|| view! {
                        <button type="button" class=button_class(Variant::Button, false, false, "")
                            on:click=move |_| for i in visible_inbox(s).unwrap_or_default() { if i.status == "read" || i.status == "unread" { mutate(&i.id, "deleted") } }>
                            <i class="fa-trash fas fa-fw"></i>"Delete all"
                        </button>
                    })}
                    {if items.is_empty() { nothing() } else { items.into_iter().map(inbox_entry).collect_view().into_any() }}
                }
                .into_any()
            }
        }}
    }
    .into_any();
    section(title, body)
}

fn level_class(level: i64) -> &'static str {
    match level {
        -1 => "bg-error",
        1 => "bg-main",
        _ => "bg-sub",
    }
}

#[component]
fn Psas() -> impl IntoView {
    let s = state().expect("alerts state");
    let body = view! {
        {move || {
            let psas = s.psas.get();
            if psas.is_empty() {
                return nothing();
            }
            view! {
                <div class="flex flex-col content-start gap-4 place-self-start">
                    {psas.into_iter().map(|(message, level)| view! {
                        <div class="grid h-min grid-cols-[0.25rem_1fr] gap-x-2">
                            <div class=cn(&["h-full w-1 rounded-sm transition-colors duration-125", level_class(level)])></div>
                            <div class="text-xs wrap-break-word text-text">{message}</div>
                        </div>
                    }).collect_view()}
                </div>
            }
            .into_any()
        }}
    }
    .into_any();
    section(h3("fa-bullhorn", "Announcements").into_any(), body)
}

/// `copyDetails`: copies, then says so in a browser alert.
fn copy_details(text: String) {
    let Some(w) = web_sys::window() else { return };
    let promise = w.navigator().clipboard().write_text(&text);
    leptos::task::spawn_local(async move {
        let message = match wasm_bindgen_futures::JsFuture::from(promise).await {
            Ok(_) => "Copied notification details to clipboard.",
            Err(e) => {
                web_sys::console::error_2(&"Failed to copy notification details:".into(), &e);
                "Failed to copy notification details."
            }
        };
        if let Some(w) = web_sys::window() {
            let _ = w.alert_with_message(message);
        }
    });
}

#[component]
fn NotificationHistory() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let body = view! {
        {move || {
            let history = ui.notification_history.get();
            if history.is_empty() {
                return nothing();
            }
            view! {
                <div class="flex w-full flex-col content-start gap-4 place-self-start">
                    {history.into_iter().rev().map(|entry| {
                        let bar = match entry.level { 2 => "bg-error", 1 => "bg-main", _ => "bg-sub" };
                        let copy = entry.details.is_some().then(|| {
                            let text = entry.details_json();
                            view! {
                                <button type="button" class=button_class(Variant::Text, false, false, "") aria-label="Copy details to clipboard" data-balloon-pos="left"
                                    on:click=move |_| copy_details(text.clone())>
                                    <i class="fa-clipboard fas fa-fw"></i>
                                </button>
                            }
                        });
                        let (title, message) = (entry.title, entry.message);
                        view! {
                            <div class="grid h-min w-full grid-cols-[0.25rem_auto_max-content] gap-x-2 gap-y-1 [&_.buttons]:opacity-0 focus-within:[&_.buttons]:opacity-100 hover:[&_.buttons]:opacity-100">
                                <div class=cn(&["row-span-2 h-full w-1 rounded-sm transition-colors duration-125", bar])></div>
                                <div class="text-xs text-sub">{title}</div>
                                <div class="buttons row-span-2 grid content-center gap-2 transition-opacity duration-125">{copy}</div>
                                <div class="text-xs wrap-break-word text-text">{message}</div>
                            </div>
                        }
                    }).collect_view()}
                </div>
            }
            .into_any()
        }}
    }
    .into_any();
    section(h3("fa-comment-alt", "Notifications").into_any(), body)
}

/// The bell's dot: unread or unclaimed mail (`inboxUnreadSize`).
pub fn has_unread() -> bool {
    crate::account::get().is_some_and(|a| a.user.with(|u| u.as_ref().is_some_and(|u| u["inboxUnreadSize"].as_u64().unwrap_or(0) > 0)))
}

#[component]
pub fn AlertsModal() -> impl IntoView {
    let s = state().expect("alerts state");
    // hideModalAndClearChain, then applyPendingInboxActions after the animation
    let close = move || {
        s.open.set(false);
        // a plain timer: leptos' set_timeout is freed with the closing
        // modal's scope
        if let Some(w) = web_sys::window() {
            use wasm_bindgen::JsCast;
            let cb = wasm_bindgen::closure::Closure::once_into_js(flush);
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 125);
        }
    };
    let separator = || view! { <div class="h-1 rounded bg-sub-alt"></div> };
    view! {
        <Show when=move || s.open.get()>
            <div id="AlertsModal" class="modalWrapper animatedModalWrapper"
                on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
                on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }
            >
                <div node_ref=crate::modals::focus_on_mount() class="modal animatedModal alertsModal" tabindex="-1">
                    <button type="button" class=button_class(Variant::Button, false, false, "mb-8 tw-hidden w-full pointer-coarse:flex")
                        on:click=move |_| close()>
                        <i class="fa-times fas"></i>"Close"
                    </button>
                    <div class="grid h-full content-baseline gap-8 overflow-y-scroll px-4 text-xs">
                        <Inbox/>
                        {separator()}
                        <Psas/>
                        {separator()}
                        <NotificationHistory/>
                    </div>
                </div>
            </div>
        </Show>
    }
}
