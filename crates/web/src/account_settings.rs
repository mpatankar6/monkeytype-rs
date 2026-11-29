#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! The account settings page (`components/pages/account-settings/*`) and its
//! modals (`components/modals/account-settings/*`, `StreakHourOffsetModal`).
//! Discord, Google and GitHub sign-in are not available on this server, and
//! the blocked users list comes from the connections collection.

use std::sync::Arc;

use leptos::{ev, prelude::*};
use serde_json::{json, Value};
use wasm_bindgen::JsCast;

use crate::account::{call, Account};
use crate::account_page::{button_class, cn, date_format, Variant};
use crate::simple_modal::{InputKind, SimpleInput, SimpleModalConfig};
use crate::view_model::Ui;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Account,
    Authentication,
    BlockedUsers,
    ApeKeys,
    DangerZone,
}

/// `accountSettingsTabs`.
const TABS: [(Tab, &str, &str, &str); 5] = [
    (Tab::Account, "account", "account", "fa-user"),
    (Tab::Authentication, "authentication", "authentication", "fa-key"),
    (Tab::BlockedUsers, "blockedUsers", "blocked users", "fa-ban"),
    (Tab::ApeKeys, "apeKeys", "ape keys", "fa-code"),
    (Tab::DangerZone, "dangerZone", "danger zone", "fa-exclamation-triangle"),
];

const DANGER: &str = "[--themable-button-bg:var(--error-color)] [--themable-button-text:var(--bg-color)]";

/// The modals this page opens that are not simple modals.
#[derive(Clone, PartialEq)]
enum Modal {
    StreakHourOffset,
    /// `ViewApeKeyModal` with the new key.
    ViewApeKey(String),
}

#[derive(Clone, Copy)]
struct State {
    modal: RwSignal<Option<Modal>>,
    /// The Ape keys collection: None while loading, Err after a failure.
    ape_keys: RwSignal<Option<Result<Vec<Value>, String>>>,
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

fn notify(level: &str, message: String) {
    if let Some(ui) = ui() {
        match level {
            "success" => ui.notify_success(message),
            "error" => ui.notify_error(message),
            _ => ui.notify(message),
        }
    }
}

/// `showErrorNotification(message, { response })`.
fn response_error(prefix: &str, body: &Value) -> String {
    format!("{prefix}: {}", body["message"].as_str().unwrap_or("Unknown error"))
}

fn user() -> Option<Value> {
    crate::account::get().and_then(|a| a.user.get_untracked())
}

fn update_user(f: impl FnOnce(&mut Value)) {
    if let Some(a) = crate::account::get() {
        a.user.update(|u| {
            if let Some(u) = u {
                f(u)
            }
        });
    }
}

// ---------------------------------------------------------------------------
// tab in the url

fn tab_from_url() -> Tab {
    let search = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
    let params = web_sys::UrlSearchParams::new_with_str(&search).ok();
    let tab = params.and_then(|p| p.get("tab")).unwrap_or_default();
    TABS.iter().find(|t| t.1 == tab).map(|t| t.0).unwrap_or(Tab::Account)
}

/// `useAccountSettingsTab().setTab`: replaces the url.
fn tab_to_url(tab: Tab) {
    let Some(key) = TABS.iter().find(|t| t.0 == tab).map(|t| t.1) else { return };
    if let Some(h) = web_sys::window().and_then(|w| w.history().ok()) {
        let _ = h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&format!("/account-settings?tab={key}")));
    }
}

// ---------------------------------------------------------------------------
// building blocks

/// `Fa`: the icon, then `fas`/`far`/`fab`.
fn fa(icon: &str) -> impl IntoView + use<> {
    view! { <i class=icon.to_string()></i> }
}

/// `Button`: a button with an optional icon and text.
fn button(
    variant: Variant,
    icon: Option<String>,
    text: Option<String>,
    extra: &str,
    disabled: Signal<bool>,
    on_click: impl Fn() + 'static,
) -> AnyView {
    let extra = extra.to_string();
    view! {
        <button type="button" class=move || button_class(variant, false, disabled.get(), &extra)
            disabled=move || disabled.get() data-ui-variant=if variant == Variant::Text { "text" } else { "button" } data-ui-element="button"
            on:click=move |_| on_click()>
            {icon.map(|i| fa(&i))}
            {text}
        </button>
    }
    .into_any()
}

fn simple_button(text: &str, extra: &str, on_click: impl Fn() + 'static) -> AnyView {
    button(Variant::Button, None, Some(text.into()), &cn(&["w-full", extra]), Signal::stored(false), on_click)
}

/// `H3`.
fn h3(icon: &str, title: String) -> impl IntoView {
    view! {
        <h3 class=cn(&["flex place-items-center gap-[0.5em] pb-[0.5em] text-[1em] text-sub", "pb-0"])>
            {fa(icon)}{title}
        </h3>
    }
}

/// The section `Setting` (`utils.tsx` `Section`): no deep link, "narrow"
/// breakpoints unless `full_width`.
struct Section {
    title: String,
    icon: &'static str,
    description: AnyView,
    button: Option<AnyView>,
    content: Option<AnyView>,
    disabled: Option<(Signal<bool>, AnyView)>,
    full_width: bool,
}

impl Section {
    fn new(title: impl Into<String>, icon: &'static str, description: AnyView) -> Self {
        Self { title: title.into(), icon, description, button: None, content: None, disabled: None, full_width: false }
    }

    fn button(mut self, b: AnyView) -> Self {
        self.button = Some(b);
        self
    }

    fn content(mut self, c: AnyView) -> Self {
        self.content = Some(c);
        self
    }

    fn disabled(mut self, when: Signal<bool>, description: AnyView) -> Self {
        self.disabled = Some((when, description));
        self
    }

    fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }

    fn view(self) -> AnyView {
        let grid = if self.full_width {
            "grid grid-cols-1 gap-2"
        } else {
            "grid grid-cols-1 gap-2 md:gap-x-8 lg:grid lg:grid-cols-2 xl:grid-cols-[2fr_1fr]"
        };
        let (when, disabled_description) = match self.disabled {
            Some((w, d)) => (w, Some(d)),
            None => (Signal::stored(false), None),
        };
        view! {
            <div class=cn(&["group grid gap-2", "-m-4 rounded-double p-4"])>
                <div class="flex gap-2">{h3(self.icon, self.title)}</div>
                {disabled_description.map(|d| view! { <div class:tw-hidden=move || !when.get()>{d}</div> })}
                <div class=move || if when.get() { "tw-hidden" } else { grid }>
                    <div>{self.description}</div>
                    {self.button.map(|b| view! { <div>{b}</div> })}
                    {self.content.map(|c| view! { <div>{c}</div> })}
                </div>
            </div>
        }
        .into_any()
    }
}


fn text(t: &'static str) -> AnyView {
    view! { {t} }.into_any()
}

fn error_span(t: &'static str) -> impl IntoView {
    view! { <span class="text-error">{t}</span> }
}

// ---------------------------------------------------------------------------
// account tab (`AccountTab.tsx`)

fn discord_oauth() {
    leptos::task::spawn_local(async {
        let (status, body) = call("GET", "/users/discord/oauth", None).await;
        if status == 200 {
            if let Some(url) = body["data"]["url"].as_str() {
                let _ = web_sys::window().map(|w| w.location().set_href(url));
            }
        } else {
            notify("error", format!("Failed to get OAuth from discord: {}", body["message"].as_str().unwrap_or("Unknown error")));
        }
    });
}

fn account_tab() -> AnyView {
    let account = use_context::<Account>().unwrap();
    let user_field = move |f: fn(&Value) -> Value| Signal::derive(move || account.user.with(|u| u.as_ref().map(f).unwrap_or(Value::Null)));
    let discord_id = user_field(|u| u["discordId"].clone());
    let streak_offset = user_field(|u| u["streak"]["hourOffset"].clone());
    let lb_opt_out = user_field(|u| u["lbOptOut"].clone());

    let discord = {
        let linked = Signal::derive(move || !discord_id.get().is_null());
        let link = view! {
            <div class:tw-hidden=move || linked.get()>
                {simple_button("link", "", discord_oauth)}
            </div>
        };
        Section::new(
            "discord integration",
            "fa-discord fab",
            view! {
                "When you connect your Monkeytype account to your Discord account, you will be automatically assigned a new role every time you achieve a new personal best in a 60 second test. If you link your accounts before joining the Discord server, the bot "
                <i>"will not"</i>" give you a role."
            }
            .into_any(),
        )
        .button(link.into_any())
        .content(
            view! {
                <Show when=move || linked.get()>
                    <div class="m-4 flex h-full flex-col items-center justify-center gap-2">
                        <div class="text-main">{fa("fa-check fas")}" Your accounts are linked!"</div>
                        <div class="text-sm">
                            {button(Variant::Text, Some("fa-sync-alt fas".into()), Some("Update avatar".into()), "", Signal::stored(false), discord_oauth)}
                            {button(Variant::Text, Some("fa-unlink fas".into()), Some("Unlink".into()), "", Signal::stored(false), || {
                                notify("error", "Discord integration is not available at this time".into())
                            })}
                        </div>
                    </div>
                </Show>
            }
            .into_any(),
        )
        .view()
    };

    let name = Section::new(
        "update account name",
        "fa-user fas",
        view! { "Change the name of your account. "{error_span("You can only do this once every 30 days.")} }.into_any(),
    )
    .button(simple_button("update name", "", show_update_name_modal))
    .view();

    let streak = Section::new(
        "set streak hour offset",
        "fa-clock fas",
        view! {
            "Streaks reset at midnight UTC by default. If this is not convenient for you (for example if it means that streaks reset in the middle of the day), you can change the hour offset here. "
            {error_span("You can only do this once!")}
        }
        .into_any(),
    )
    .button(simple_button("update hour offset", "", || {
        if let Some(s) = state() {
            s.modal.set(Some(Modal::StreakHourOffset));
        }
    }))
    .disabled(
        Signal::derive(move || !streak_offset.get().is_null()),
        view! {
            {fa("fa-exclamation-triangle fas")}" You have already set your streak hour offset to "
            {move || {
                let o = streak_offset.get().as_f64().unwrap_or(0.0);
                format!("{} {}", if o > 0.0 { "+" } else { "" }, engine::format::js_number_to_string(o))
            }}
            "."
        }
        .into_any(),
    )
    .view();

    let opt_out = Section::new(
        "opt out of leaderboards",
        "fa-crown fas",
        view! {
            "Use this if you frequently trigger the anticheat (for example if using stenography) to opt out of leaderboards. "
            {error_span("You can't undo this action!")}
        }
        .into_any(),
    )
    .button(simple_button("opt out", "", show_opt_out_modal))
    .disabled(Signal::derive(move || lb_opt_out.get() == true), view! { {fa("fa-exclamation-triangle fas")}"You have opted out of leaderboards." }.into_any())
    .view();

    let reset_pbs = Section::new(
        "reset personal bests",
        "fa-crown fas",
        view! { "Resets all your personal bests (but doesn't delete any tests from your history). "{error_span("You can't undo this!")} }.into_any(),
    )
    .button(simple_button("reset personal bests", "", show_reset_pbs_modal))
    .view();

    view! { {discord}{name}{streak}{opt_out}{reset_pbs} }.into_any()
}

// ---------------------------------------------------------------------------
// authentication tab (`AuthenticationTab.tsx`)

fn mask_after_first_character(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if value.chars().count() > 1 => format!("{first}{}", "\u{2022}".repeat(value.chars().count() - 1)),
        _ => "\u{2022}".repeat(3),
    }
}

/// `obfuscateEmail`.
fn obfuscate_email(email: &str) -> String {
    let Some(at) = email.rfind('@').filter(|&i| i >= 1) else { return mask_after_first_character(email) };
    let domain = &email[at + 1..];
    let masked_domain = match domain.rfind('.').filter(|&i| i >= 1) {
        None => mask_after_first_character(domain),
        Some(dot) => format!("{}{}", mask_after_first_character(&domain[..dot]), &domain[dot..]),
    };
    format!("{}@{masked_domain}", mask_after_first_character(&email[..at]))
}

/// `AuthEmail`: the email, masked until clicked.
fn auth_email(email: Signal<String>) -> AnyView {
    let revealed = RwSignal::new(false);
    view! {
        <Show when=move || !email.with(String::is_empty)>
            <button type="button" class=button_class(Variant::Text, false, false, "w-full p-1 font-mono")
                aria-label=move || if revealed.get() { "click to hide" } else { "click to reveal" } data-balloon-pos="up"
                data-ui-variant="text" data-ui-element="button"
                on:click=move |_| revealed.update(|r| *r = !*r)>
                <i class=move || if revealed.get() { "fa-eye-slash fas" } else { "fa-eye fas" }></i>
                {move || if revealed.get() { email.get() } else { obfuscate_email(&email.get()) }}
            </button>
        </Show>
    }
    .into_any()
}

fn authentication_tab() -> AnyView {
    let account = use_context::<Account>().unwrap();
    let email = Signal::derive(move || account.user.with(|u| u.as_ref().and_then(|u| u["email"].as_str().map(String::from)).unwrap_or_default()));
    let password = Section::new("password authentication settings", "fa-lock fas", text("Add password authentication, update your password or email."))
        .content(
            view! {
                <div class="flex flex-col gap-2">
                    {auth_email(email)}
                    {simple_button("update email", "", show_update_email_modal)}
                    {simple_button("update password", "", show_update_password_modal)}
                </div>
            }
            .into_any(),
        )
        .view();
    // Google and GitHub sign in go through Firebase upstream; this server
    // only has email and password accounts
    let provider = |display: &'static str, icon: &'static str| {
        Section::new(display, icon, view! { "Add or remove "{display}" authentication." }.into_any())
            .content(
                view! {
                    <div class="flex flex-col gap-2">
                        {simple_button(&format!("add {display} authentication"), "", move || {
                            notify("error", format!("{display} authentication is not available on this server"))
                        })}
                    </div>
                }
                .into_any(),
            )
            .view()
    };
    let revoke = Section::new(
        "revoke all tokens",
        "fa-user-slash fas",
        view! {
            "Revokes all tokens connected to your account. Do this if you think someone else has access to your account."
            <br/>{error_span("This will log you out of all devices.")}
        }
        .into_any(),
    )
    .button(simple_button("revoke all tokens", DANGER, show_revoke_all_tokens_modal))
    .view();
    view! { {password}{provider("Google", "fa-google fab")}{provider("GitHub", "fa-github fab")}{revoke} }.into_any()
}

// ---------------------------------------------------------------------------
// blocked users tab (`BlockedUsersTab.tsx`)

#[component]
fn BlockedUsersTable() -> impl IntoView {
    use crate::friends::{sort_rows, sortable_th, td, user_view, Key};
    const TABLE: &str = "blockedUsers";
    let sorting = RwSignal::new(crate::friends::load_sorting(TABLE));
    let rows = Memo::new(move |_| {
        let list = crate::connections::blocked();
        sorting.with(|s| {
            sort_rows(&list, s, |c, id| match id {
                "initiatorName" => Key::Text(c.initiator_name.to_lowercase()),
                "lastModified" => Key::Num(c.last_modified),
                _ => Key::Text(c.id.clone()),
            })
        })
    });
    let unblock = |id: String, name: String| {
        crate::simple_modal::show(SimpleModalConfig {
            title: format!("Unblock user {name}?"),
            text: None,
            inputs: vec![],
            button_text: "unblock".into(),
            live: None,
            note_html: None,
            check: None,
            valid: None,
            on_submit: Arc::new(move |_| {
                let (id, name) = (id.clone(), name.clone());
                leptos::task::spawn_local(async move {
                    if crate::connections::reject(id).await {
                        notify("success", format!("User {name} unblocked"));
                    }
                });
            }),
        });
    };
    view! {
        <Show when=move || rows.with(|r| !r.is_empty()) fallback=|| view! { <p>"You have not blocked any users."</p> }>
            <table id=TABLE class="w-full border-separate border-spacing-0">
                <thead class="text-em-xs text-sub">
                    <tr>
                        {sortable_th(sorting, TABLE, "initiatorName", false, "name", "")}
                        {sortable_th(sorting, TABLE, "lastModified", true, "blocked on", "")}
                        {sortable_th(sorting, TABLE, "_id", false, "", "")}
                    </tr>
                </thead>
                <tbody class="text-em-base [&>tr:nth-child(odd)>td]:bg-sub-alt">
                    <For each=move || rows.get() key=|c| c.id.clone() let:c>
                        {
                            let (id, name) = (c.id.clone(), c.initiator_name.clone());
                            view! {
                                <tr>
                                    <td class=td("", "")>{user_view(c.initiator_name.clone(), false, false, false, false, None, None)}</td>
                                    <td class=td("", "")>{crate::account_page::date_format(c.last_modified, "dd MMM yyyy HH:mm")}</td>
                                    <td class=td("", "")>
                                        {crate::friends::icon_button("unblock user", "fa-trash-alt", move || unblock(id.clone(), name.clone()))}
                                    </td>
                                </tr>
                            }
                        }
                    </For>
                </tbody>
            </table>
        </Show>
    }
}

fn blocked_users_tab() -> AnyView {
    Section::new("blocked users", "fa-ban fas", text("Blocked users cannot send you friend requests."))
        .full_width()
        .content(view! { <BlockedUsersTable/> }.into_any())
        .view()
}

// ---------------------------------------------------------------------------
// ape keys tab (`ApeKeysTab.tsx`, `collections/ape-keys.ts`)

fn load_ape_keys() {
    let Some(s) = state() else { return };
    leptos::task::spawn_local(async move {
        let (status, body) = call("GET", "/ape-keys", None).await;
        if status != 200 {
            s.ape_keys.set(Some(Err(format!("Error fetching ape keys: {}", body["message"].as_str().unwrap_or("Unknown error")))));
            return;
        }
        let keys = body["data"]
            .as_object()
            .map(|o| {
                o.iter()
                    .map(|(id, k)| {
                        let mut k = k.clone();
                        k["_id"] = json!(id);
                        k["name"] = json!(k["name"].as_str().unwrap_or_default().replace('_', " "));
                        k
                    })
                    .collect()
            })
            .unwrap_or_default();
        s.ape_keys.set(Some(Ok(keys)));
    });
}

fn update_key(id: &str, f: impl FnOnce(&mut Value)) {
    if let Some(s) = state() {
        s.ape_keys.update(|k| {
            if let Some(Ok(keys)) = k
                && let Some(k) = keys.iter_mut().find(|k| k["_id"] == id)
            {
                f(k)
            }
        });
    }
}

fn set_key_enabled(id: String, enabled: bool) {
    update_key(&id, |k| k["enabled"] = json!(enabled));
    leptos::task::spawn_local(async move {
        let (status, body) = call("PATCH", &format!("/ape-keys/{id}"), Some(&json!({ "enabled": enabled }))).await;
        if status != 200 {
            update_key(&id, |k| k["enabled"] = json!(!enabled));
            notify("error", format!("Failed to update key: {}", body["message"].as_str().unwrap_or("Unknown error")));
        }
    });
}

/// `ApeKeyNameSchema` after `replaceSpacesWithUnderscores`.
fn ape_key_name_valid(name: &str) -> bool {
    let n = name.replace(' ', "_");
    !n.is_empty()
        && n.encode_utf16().count() <= 20
        && !n.starts_with('.')
        && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn name_input(placeholder: &str) -> Vec<SimpleInput> {
    vec![SimpleInput::new(InputKind::Text, placeholder)]
}

fn show_generate_key_modal() {
    crate::simple_modal::show(SimpleModalConfig {
        title: "Generate new Ape key".into(),
        text: None,
        inputs: name_input("Name"),
        button_text: "generate".into(),
        live: None,
        note_html: None,
        check: None,
        valid: Some(Arc::new(|v: &[String]| ape_key_name_valid(&v[0]))),
        on_submit: Arc::new(|v: Vec<String>| {
            let name = v[0].replace(' ', "_");
            leptos::task::spawn_local(async move {
                let (status, body) = call("POST", "/ape-keys", Some(&json!({ "name": name, "enabled": false }))).await;
                if status != 200 {
                    notify("error", format!("Failed to add key: {}", body["message"].as_str().unwrap_or("Unknown error")));
                    return;
                }
                let d = &body["data"];
                let mut key = d["apeKeyDetails"].clone();
                key["_id"] = d["apeKeyId"].clone();
                key["name"] = json!(name.replace('_', " "));
                if let Some(s) = state() {
                    s.ape_keys.update(|k| {
                        if let Some(Ok(keys)) = k {
                            keys.push(key)
                        }
                    });
                    notify("success", "Key generated".into());
                    s.modal.set(Some(Modal::ViewApeKey(d["apeKey"].as_str().unwrap_or_default().to_string())));
                }
            });
        }),
    });
}

fn show_rename_key_modal(id: String) {
    crate::simple_modal::show(SimpleModalConfig {
        title: "Edit Ape key".into(),
        text: None,
        inputs: name_input("name"),
        button_text: "edit".into(),
        live: None,
        note_html: None,
        check: None,
        valid: Some(Arc::new(|v: &[String]| ape_key_name_valid(&v[0]))),
        on_submit: Arc::new(move |v: Vec<String>| {
            let (id, name) = (id.clone(), v[0].replace(' ', "_"));
            leptos::task::spawn_local(async move {
                let (status, body) = call("PATCH", &format!("/ape-keys/{id}"), Some(&json!({ "name": name }))).await;
                if status != 200 {
                    notify("error", format!("Failed to update key: {}", body["message"].as_str().unwrap_or("Unknown error")));
                    return;
                }
                update_key(&id, |k| k["name"] = json!(name.replace('_', " ")));
                notify("success", "Key updated".into());
            });
        }),
    });
}

fn show_delete_key_modal(id: String) {
    crate::simple_modal::show(SimpleModalConfig {
        title: "Delete Ape key".into(),
        text: Some("Are you sure?".into()),
        inputs: vec![],
        button_text: "delete".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: Arc::new(move |_| {
            let id = id.clone();
            leptos::task::spawn_local(async move {
                let (status, body) = call("DELETE", &format!("/ape-keys/{id}"), None).await;
                if status != 200 {
                    notify("error", format!("Failed to delete key: {}", body["message"].as_str().unwrap_or("Unknown error")));
                    return;
                }
                if let Some(s) = state() {
                    s.ape_keys.update(|k| {
                        if let Some(Ok(keys)) = k {
                            keys.retain(|k| k["_id"] != id.as_str())
                        }
                    });
                }
                notify("success", "Key deleted".into());
            });
        }),
    });
}

fn ape_keys_table(keys: Vec<Value>) -> AnyView {
    let th = |text: &'static str| view! { <th class=cn(&["appearance-none p-2 align-bottom text-xs font-normal", "text-left"])>{text}</th> };
    let td = "appearance-none p-2 first:rounded-l last:rounded-r";
    let date = |v: &Value| date_format(v.as_f64().unwrap_or(0.0), "dd MMM yyyy HH:mm");
    view! {
        <table id="apeKeys" class="w-full border-separate border-spacing-0">
            <thead class="text-em-xs text-sub">
                <tr>{th("active")}{th("name")}{th("created on")}{th("modified on")}{th("last used on")}{th("")}</tr>
            </thead>
            <tbody class="text-em-base [&>tr:nth-child(odd)>td]:bg-sub-alt">
                {keys.into_iter().map(|k| {
                    let id = k["_id"].as_str().unwrap_or_default().to_string();
                    let enabled = k["enabled"] == true;
                    let (id1, id2, id3) = (id.clone(), id.clone(), id.clone());
                    let last_used = if k["lastUsedOn"].as_f64() == Some(-1.0) { "-".to_string() } else { date(&k["lastUsedOn"]) };
                    view! {
                        <tr>
                            <td class=td>{button(Variant::Text,
                                Some(if enabled { "fa-check-square fas fa-fw".into() } else { "fa-square far fa-fw".into() }),
                                None, "", Signal::stored(false), move || set_key_enabled(id1.clone(), !enabled))}</td>
                            <td class=td>{k["name"].as_str().unwrap_or_default().to_string()}</td>
                            <td class=td>{date(&k["createdOn"])}</td>
                            <td class=td>{date(&k["modifiedOn"])}</td>
                            <td class=td>{last_used}</td>
                            <td class=td>
                                <div class="flex justify-end gap-2">
                                    <button type="button" class=button_class(Variant::Button, false, false, "") aria-label="rename" data-balloon-pos="up"
                                        data-ui-variant="button" data-ui-element="button" on:click=move |_| show_rename_key_modal(id2.clone())>
                                        <i class="fa-pen fas fa-fw"></i>
                                    </button>
                                    <button type="button" class=button_class(Variant::Button, false, false, "") aria-label="delete" data-balloon-pos="up"
                                        data-ui-variant="button" data-ui-element="button" on:click=move |_| show_delete_key_modal(id3.clone())>
                                        <i class="fa-trash-alt fas fa-fw"></i>
                                    </button>
                                </div>
                            </td>
                        </tr>
                    }
                }).collect_view()}
            </tbody>
        </table>
    }
    .into_any()
}

fn ape_keys_tab() -> AnyView {
    let s = state().expect("account settings state");
    s.ape_keys.set(None);
    load_ape_keys();
    let section = Section::new(
        "ape keys",
        "fa-key fas",
        view! {
            "Generate Ape Keys to access certain API endpoints ("
            <a class=button_class(Variant::Text, false, false, "") href="https://api.monkeytype.com/docs" target="_blank" rel="noreferrer noopener"
                data-ui-variant="text" data-ui-element="button">"documentation"</a>
            ")."
        }
        .into_any(),
    )
    .button(simple_button("generate new key", "", show_generate_key_modal))
    .view();
    let list = move || match s.ape_keys.get() {
        None => view! {
            <div class="preloader grid place-items-center text-sub text-2xl"><i class="fas fa-fw fa-spin fa-circle-notch"></i></div>
        }
        .into_any(),
        Some(Err(e)) => view! { <div class="text-center text-error">{e}</div> }.into_any(),
        Some(Ok(keys)) if keys.is_empty() => view! { <div class="text-center text-sub">"You don\u{2018}t have any ape keys yet."</div> }.into_any(),
        Some(Ok(keys)) => ape_keys_table(keys),
    };
    view! { {section}{list} }.into_any()
}

// ---------------------------------------------------------------------------
// danger zone tab (`DangerZoneTab.tsx`)

fn danger_zone_tab() -> AnyView {
    let reset = Section::new(
        "reset account",
        "fa-redo-alt fas",
        view! { "Completely resets your account to a blank state."<br/>{error_span("You can't undo this action!")} }.into_any(),
    )
    .button(simple_button("reset account", DANGER, show_reset_account_modal))
    .view();
    let delete = Section::new(
        "delete account",
        "fa-trash fas",
        view! { "Deletes your account and all data connected to it."<br/>{error_span("You can't undo this action!")} }.into_any(),
    )
    .button(simple_button("delete account", DANGER, show_delete_account_modal))
    .view();
    view! { {reset}{delete} }.into_any()
}

// ---------------------------------------------------------------------------
// the page

#[component]
pub fn AccountSettingsPage() -> impl IntoView {
    let tab = RwSignal::new(tab_from_url());
    let set_tab = move |t: Tab| {
        tab.set(t);
        tab_to_url(t);
    };
    view! {
        <div class="page pageAccountSettings" id="pageAccountSettings">
            <div class="content-grid flex flex-col gap-8 md:flex-row">
                <div class="w-full shrink-0 md:w-60">
                    <div class="flex flex-col gap-4 rounded-double bg-sub-alt p-4 md:items-start">
                        {TABS.iter().map(|&(t, _, label, icon)| view! {
                            <button type="button"
                                class=move || button_class(Variant::Text, tab.get() == t, false, "[--themable-button-active:var(--themable-button-text)]")
                                data-ui-variant="text" data-ui-element="button"
                                on:click=move |_| set_tab(t)>
                                <i class=format!("{icon} fas")></i>{label}
                            </button>
                        }).collect_view()}
                    </div>
                </div>
                <div class="flex w-full flex-1 flex-col gap-8">
                    {move || match tab.get() {
                        Tab::Account => account_tab(),
                        Tab::Authentication => authentication_tab(),
                        Tab::BlockedUsers => blocked_users_tab(),
                        Tab::ApeKeys => ape_keys_tab(),
                        Tab::DangerZone => danger_zone_tab(),
                    }}
                </div>
            </div>
        </div>
    }
}

// ---------------------------------------------------------------------------
// modals (`ReauthConfirmModals.tsx` and friends)

/// What an exec function reports (`ExecReturn`): level and message.
type Exec = (&'static str, String);

/// `showReauthConfirmModal`: a password and a confirmation checkbox.
fn show_reauth_confirm_modal(
    title: &str,
    button_text: &str,
    confirm_text: &str,
    action: fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = Exec>>>,
) {
    if !crate::account::is_authenticated() {
        return;
    }
    crate::simple_modal::show(SimpleModalConfig {
        title: title.into(),
        text: None,
        inputs: vec![SimpleInput::new(InputKind::Password, "password"), SimpleInput::checkbox(confirm_text)],
        button_text: button_text.into(),
        live: None,
        note_html: None,
        check: None,
        valid: Some(Arc::new(|v: &[String]| !v[0].is_empty() && v[1] == "true")),
        on_submit: Arc::new(move |v: Vec<String>| {
            let password = v[0].clone();
            leptos::task::spawn_local(async move {
                if let Err((level, message)) = crate::account::reauthenticate(&password).await {
                    notify(level, message);
                    return;
                }
                let (level, message) = action().await;
                notify(level, message);
            });
        }),
    });
}

fn failed(prefix: &str, body: &Value) -> Exec {
    ("error", response_error(prefix, body))
}

fn show_delete_account_modal() {
    show_reauth_confirm_modal("Delete account", "delete", "I understand that all my data will be deleted and cannot be recovered.", || {
        Box::pin(async {
            notify("notice", "Deleting all data...".into());
            let (status, body) = call("DELETE", "/users", None).await;
            if status != 200 {
                return failed("Failed to delete user data", &body);
            }
            crate::account::reload_after(3);
            ("success", "Account deleted, goodbye".into())
        })
    });
}

fn show_opt_out_modal() {
    show_reauth_confirm_modal(
        "Opt out of leaderboards",
        "opt out",
        "I understand that my account will be removed from all leaderboards and that this cannot be undone.",
        || {
            Box::pin(async {
                let (status, body) = call("POST", "/users/optOutOfLeaderboards", None).await;
                if status != 200 {
                    return failed("Failed to opt out", &body);
                }
                crate::account::reload_after(3);
                ("success", "Leaderboards opt out successful".into())
            })
        },
    );
}

fn show_reset_account_modal() {
    show_reauth_confirm_modal("Reset account", "reset", "I understand that my account will be completely reset and that this cannot be undone.", || {
        Box::pin(async {
            notify("notice", "Resetting settings...".into());
            crate::controller::reset_settings();
            notify("notice", "Resetting account...".into());
            let (status, body) = call("PATCH", "/users/reset", None).await;
            if status != 200 {
                return failed("Failed to reset account", &body);
            }
            crate::account::reload_after(3);
            ("success", "Account reset".into())
        })
    });
}

fn show_reset_pbs_modal() {
    show_reauth_confirm_modal(
        "Reset personal bests",
        "reset",
        "I understand that all my personal bests will be deleted and that this cannot be undone.",
        || {
            Box::pin(async {
                let (status, body) = call("DELETE", "/users/personalBests", None).await;
                if status != 200 {
                    return failed("Failed to reset personal bests", &body);
                }
                // resetPersonalBests()
                update_user(|u| u["personalBests"] = json!({ "time": {}, "words": {}, "quote": {}, "zen": {}, "custom": {} }));
                ("success", "Personal bests reset".into())
            })
        },
    );
}

fn show_revoke_all_tokens_modal() {
    show_reauth_confirm_modal(
        "Revoke all tokens",
        "revoke all",
        "I understand that all my tokens will get revoked and that I will be logged out of all devices.",
        || {
            Box::pin(async {
                let (status, body) = call("POST", "/users/revokeAllTokens", None).await;
                if status != 200 {
                    return failed("Failed to revoke tokens", &body);
                }
                crate::account::reload_after(3);
                ("success", "Tokens revoked".into())
            })
        },
    );
}

/// `showUpdateNameModal`.
pub(crate) fn show_update_name_modal() {
    let Some(user) = user() else { return };
    crate::simple_modal::show(SimpleModalConfig {
        title: "Update name".into(),
        text: (user["needsToChangeName"] == true).then(|| "You need to change your account name. This might be because you have a duplicate name, no account name or your name is not allowed (contains whitespace or invalid characters). Sorry for the inconvenience.".into()),
        inputs: vec![SimpleInput::new(InputKind::Password, "password"), SimpleInput::new(InputKind::Text, "new name")],
        button_text: "update".into(),
        live: None,
        note_html: None,
        check: None,
        valid: Some(Arc::new(|v: &[String]| !v[0].is_empty() && crate::account::name_errors(&v[1]).is_empty())),
        on_submit: Arc::new(|v: Vec<String>| {
            let (password, name) = (v[0].clone(), v[1].clone());
            leptos::task::spawn_local(async move {
                if let Err((level, message)) = crate::account::reauthenticate(&password).await {
                    notify(level, message);
                    return;
                }
                let (status, body) = call("PATCH", "/users/name", Some(&json!({ "name": name }))).await;
                if status != 200 {
                    notify("error", response_error("Failed to update name", &body));
                    return;
                }
                update_user(|u| {
                    u["name"] = json!(name);
                    if let Some(o) = u.as_object_mut() {
                        o.remove("needsToChangeName");
                    }
                });
                notify("success", "Name updated".into());
            });
        }),
    });
}

/// `showUpdateEmailModal`.
fn show_update_email_modal() {
    if !crate::account::is_authenticated() {
        return;
    }
    crate::simple_modal::show(SimpleModalConfig {
        title: "Update email".into(),
        text: None,
        inputs: vec![
            SimpleInput::new(InputKind::Password, "Password"),
            SimpleInput::new(InputKind::Text, "New email"),
            SimpleInput::new(InputKind::Text, "Confirm new email"),
        ],
        button_text: "update".into(),
        live: None,
        note_html: None,
        check: None,
        valid: Some(Arc::new(|v: &[String]| {
            !v[0].is_empty() && crate::account::email_valid(&v[1]) && crate::account::email_valid(&v[2])
        })),
        on_submit: Arc::new(|v: Vec<String>| {
            let (password, email, confirm) = (v[0].clone(), v[1].clone(), v[2].clone());
            if email != confirm {
                notify("notice", "Emails don't match".into());
                return;
            }
            leptos::task::spawn_local(async move {
                if let Err((level, message)) = crate::account::reauthenticate(&password).await {
                    notify(level, message);
                    return;
                }
                let previous = user().and_then(|u| u["email"].as_str().map(String::from)).unwrap_or_default();
                let (status, body) = call("PATCH", "/users/email", Some(&json!({ "newEmail": email, "previousEmail": previous }))).await;
                if status != 200 {
                    notify("error", response_error("Failed to update email", &body));
                    return;
                }
                crate::account::sign_out();
                notify("success", "Email updated".into());
            });
        }),
    });
}

/// `showUpdatePasswordModal`.
fn show_update_password_modal() {
    if !crate::account::is_authenticated() {
        return;
    }
    crate::simple_modal::show(SimpleModalConfig {
        title: "Update password".into(),
        text: None,
        inputs: vec![
            SimpleInput::new(InputKind::Password, "current password"),
            SimpleInput::new(InputKind::Password, "new password"),
            SimpleInput::new(InputKind::Password, "confirm new password"),
        ],
        button_text: "update".into(),
        live: None,
        note_html: None,
        check: None,
        valid: Some(Arc::new(|v: &[String]| {
            !v[0].is_empty() && crate::account::password_errors(&v[1]).is_empty() && crate::account::password_errors(&v[2]).is_empty()
        })),
        on_submit: Arc::new(|v: Vec<String>| {
            let (previous, new, confirm) = (v[0].clone(), v[1].clone(), v[2].clone());
            if new != confirm {
                notify("notice", "New passwords don't match".into());
                return;
            }
            if new == previous {
                notify("notice", "New password must be different from previous password".into());
                return;
            }
            leptos::task::spawn_local(async move {
                if let Err((level, message)) = crate::account::reauthenticate(&previous).await {
                    notify(level, message);
                    return;
                }
                let (status, body) = call("PATCH", "/users/password", Some(&json!({ "newPassword": new }))).await;
                if status != 200 {
                    notify("error", response_error("Failed to update password", &body));
                    return;
                }
                crate::account::sign_out();
                notify("success", "Password updated".into());
            });
        }),
    });
}

/// `toLocaleTimeString()` of a date.
fn local_time(d: &js_sys::Date) -> String {
    js_sys::Reflect::get(d, &"toLocaleTimeString".into())
        .ok()
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
        .and_then(|f| f.call0(d).ok())
        .and_then(|v| v.as_string())
        .unwrap_or_default()
}

/// `getDate()`: today's local time of midnight UTC.
fn reset_time() -> String {
    let d = js_sys::Date::new_0();
    d.set_utc_hours(0);
    d.set_utc_minutes(0);
    d.set_utc_seconds(0);
    d.set_utc_milliseconds(0);
    local_time(&d)
}

/// `getNewDate(offset)`.
fn new_reset_time(offset: &str) -> String {
    let Ok(v) = offset.trim().parse::<f64>() else { return "-".into() };
    let d = js_sys::Date::new_0();
    d.set_utc_hours(0);
    d.set_utc_minutes(0);
    d.set_utc_seconds(0);
    d.set_utc_milliseconds(0);
    d.set_hours((d.get_hours() as f64 + v.floor()) as u32);
    d.set_minutes((d.get_minutes() as f64 + (((v % 1.0) + 1.0) % 1.0) * 60.0) as u32);
    local_time(&d)
}

fn clamp_offset(value: &str) -> f64 {
    value.trim().parse::<f64>().map(|v| v.clamp(-11.0, 12.0)).unwrap_or(0.0)
}

/// `StreakHourOffsetSchema` on the input's number.
fn offset_error(value: &str) -> Option<&'static str> {
    let Ok(v) = value.trim().parse::<f64>() else { return Some("Must be a number") };
    if v < -11.0 {
        Some("Number must be greater than or equal to -11")
    } else if v > 12.0 {
        Some("Number must be less than or equal to 12")
    } else if (v * 2.0).fract() != 0.0 {
        Some("Number must be a multiple of 0.5")
    } else {
        None
    }
}

/// `StreakHourOffsetModal.tsx`.
fn streak_hour_offset_modal(close: impl Fn() + Copy + Send + Sync + 'static) -> AnyView {
    let field = crate::account::Field::new(true);
    field.value.set("0.0".into());
    // alwaysShowFieldIndicator
    field.touched.set(true);
    Effect::new(move |_| field.errors.set(offset_error(&field.value.get()).map(|e| vec![e.to_string()]).unwrap_or_default()));
    let step = move |d: f64| {
        let v = clamp_offset(&field.value.get_untracked()) + d;
        field.value.set(format!("{v:.1}"));
        field.touched.set(true);
    };
    let submit = move || {
        if !field.errors.with_untracked(Vec::is_empty) {
            notify("notice", "Please fill in all fields".into());
            return;
        }
        let offset: f64 = field.value.get_untracked().trim().parse().unwrap_or(0.0);
        leptos::task::spawn_local(async move {
            let (status, body) = call("POST", "/users/setStreakHourOffset", Some(&json!({ "hourOffset": offset }))).await;
            close();
            if status != 200 {
                notify("error", response_error("Failed to set streak hour offset", &body));
                return;
            }
            update_user(|u| {
                if !u["streak"].is_object() {
                    u["streak"] = json!({});
                }
                u["streak"]["hourOffset"] = engine::js::json_number(offset);
            });
            notify("success", "Streak hour offset set".into());
        });
    };
    view! {
        <p>
            "Streaks reset at midnight UTC by default. If this is not convenient for you (for example if it means that streaks reset in the middle of the day), you can change the hour offset here."
            <br/><br/>"This will not take daylight savings time into consideration!"
            <br/><br/>{error_span("You can only do this once!")}
        </p>
        <form class="flex flex-col justify-center gap-4" on:submit=move |e: ev::SubmitEvent| { e.prevent_default(); submit() }>
            <div class="grid grid-cols-3 items-center justify-items-center gap-2 text-2xl">
                {button(Variant::Button, Some("fa-chevron-left fas".into()), None, "w-full",
                    Signal::derive(move || clamp_offset(&field.value.get()) <= -11.0), move || step(-0.5))}
                <div class="inputField">
                    <input class="formInput withIndicator text-center" type="number" min="-11" max="12" step="0.5"
                        prop:value=move || field.value.get()
                        on:input=move |e| { field.value.set(event_target_value(&e)); field.touched.set(true); }/>
                    {crate::account::field_indicator(field)}
                </div>
                {button(Variant::Button, Some("fa-chevron-right fas".into()), None, "w-full",
                    Signal::derive(move || clamp_offset(&field.value.get()) >= 12.0), move || step(0.5))}
            </div>
            <div class="grid grid-cols-[1fr_auto] gap-2">
                <div>"Current local reset time:"</div>
                <div>{reset_time()}</div>
                <div>"New local reset time:"</div>
                <div>{move || new_reset_time(&field.value.get())}</div>
            </div>
            <button type="submit" class=move || button_class(Variant::Button, false, !field.errors.with(Vec::is_empty), "")
                data-ui-variant="button" data-ui-element="button">"set"</button>
        </form>
    }
    .into_any()
}

/// `ViewApeKeyModal.tsx`: closing is blocked for five seconds.
fn view_ape_key_modal(key: String, close: impl Fn() + Copy + Send + Sync + 'static) -> AnyView {
    let disabled = RwSignal::new(true);
    let _ = set_timeout(move || disabled.set(false), std::time::Duration::from_secs(5));
    let close_if_allowed = move || {
        if !disabled.get_untracked() {
            close()
        }
    };
    view! {
        <div id="ViewApeKeyModal" class="modalWrapper animatedModalWrapper"
            on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close_if_allowed() }
            on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close_if_allowed() }
        >
            <div node_ref=crate::modals::focus_on_mount() class="modal animatedModal" tabindex="-1">
                <h2 class="flex place-items-center gap-[0.5em] pb-[0.5em] text-[2.25em] text-sub">"Ape key"</h2>
                <textarea class="h-25 opacity-100" disabled prop:value=key></textarea>
                <p>"This is your new Ape Key. Please keep it safe. You will only see it once!"</p>
                <p><strong>"Note: "</strong>"Ape Keys are disabled by default, you need to enable them before they can be used."</p>
                {button(Variant::Button, None, Some("close".into()), "", disabled.into(), close)}
            </div>
        </div>
    }
    .into_any()
}

/// Set up the page's state; call once at startup.
pub fn init() {
    let s = State { modal: RwSignal::new(None), ape_keys: RwSignal::new(None) };
    STATE.with(|st| st.set(Some(s)));
}

/// The page's modals, mounted once in the app.
#[component]
pub fn AccountSettingsModals() -> impl IntoView {
    let s = state().expect("account settings state");
    let close = move || s.modal.set(None);
    move || match s.modal.get() {
        None => ().into_any(),
        Some(Modal::ViewApeKey(key)) => view_ape_key_modal(key, close),
        Some(Modal::StreakHourOffset) => view! {
            <div id="StreakHourOffsetModal" class="modalWrapper animatedModalWrapper"
                on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
                on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }
            >
                <div node_ref=crate::modals::focus_on_mount() class="modal animatedModal max-w-lg" tabindex="-1">
                    <div class="modalTitle">"Set streak hour offset"</div>
                    {streak_hour_offset_modal(close)}
                </div>
            </div>
        }
        .into_any(),
    }
}
