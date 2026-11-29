//! Port of `collections/connections.ts`: the signed-in user's friend
//! requests, friends and blocks, with upstream's optimistic actions.

use leptos::prelude::*;
use serde_json::{json, Value};

use crate::account::call;
use crate::view_model::Ui;

/// `Connection` (`schemas/connections.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    pub id: String,
    pub initiator_uid: String,
    pub initiator_name: String,
    pub receiver_uid: String,
    pub receiver_name: String,
    pub last_modified: f64,
    pub status: String,
}

impl Connection {
    fn from_json(v: &Value) -> Self {
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        Self {
            id: s("_id"),
            initiator_uid: s("initiatorUid"),
            initiator_name: s("initiatorName"),
            receiver_uid: s("receiverUid"),
            receiver_name: s("receiverName"),
            last_modified: v["lastModified"].as_f64().unwrap_or(0.0),
            status: s("status"),
        }
    }
}

#[derive(Clone, Copy)]
struct State {
    /// None until downloaded.
    list: RwSignal<Option<Vec<Connection>>>,
    /// `connections.enabled` in the server configuration.
    enabled: RwSignal<bool>,
    /// Bumped when the friends list should be fetched again
    /// (`invalidateFriendsList`).
    friends_version: RwSignal<u32>,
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

fn my_uid() -> String {
    crate::account::get()
        .and_then(|a| a.user.with_untracked(|u| u.as_ref().and_then(|u| u["uid"].as_str().map(String::from))))
        .unwrap_or_default()
}

fn my_name() -> String {
    crate::account::get()
        .and_then(|a| a.user.with_untracked(|u| u.as_ref().and_then(|u| u["name"].as_str().map(String::from))))
        .unwrap_or_default()
}

/// Set up the collection; call once after the account state exists. The
/// list is downloaded for each signed-in user, when connections are enabled.
pub fn init() {
    let s = State { list: RwSignal::new(None), enabled: RwSignal::new(false), friends_version: RwSignal::new(0) };
    STATE.with(|x| x.set(Some(s)));
    let Some(account) = crate::account::get() else { return };
    let uid = Memo::new(move |_| account.user.with(|u| u.as_ref().and_then(|u| u["uid"].as_str().map(String::from))));
    Effect::new(move |_| {
        s.list.set(None);
        if uid.get().is_some() {
            leptos::task::spawn_local(fetch());
        }
    });
}

/// The collection's queryFn: nothing when connections are disabled.
async fn fetch() {
    if let Err(message) = load().await
        && let Some(ui) = ui()
    {
        ui.notify_error(format!("Error fetching connections:{message}"));
    }
}

/// The friends route's loading step: the server configuration and the list.
pub async fn load() -> Result<(), String> {
    let Some(s) = state() else { return Ok(()) };
    let config = crate::leaderboards::server_configuration().await;
    let enabled = config["connections"]["enabled"].as_bool().unwrap_or(false);
    s.enabled.set(enabled);
    if !enabled {
        s.list.set(Some(Vec::new()));
        return Ok(());
    }
    let (status, body) = call("GET", "/connections", None).await;
    if status != 200 {
        return Err(body["message"].as_str().unwrap_or("").to_string());
    }
    let list = body["data"].as_array().map(|a| a.iter().map(Connection::from_json).collect()).unwrap_or_default();
    s.list.set(Some(list));
    Ok(())
}

/// `invalidateConnections`: download the list again.
pub fn invalidate() {
    leptos::task::spawn_local(fetch());
}

/// Whether connections are enabled on the server.
pub fn enabled() -> bool {
    state().is_some_and(|s| s.enabled.get())
}

/// `isConnectionsReady`, outside a reactive scope.
pub fn is_ready_untracked() -> bool {
    state().is_some_and(|s| s.list.with_untracked(Option::is_some))
}

/// Whether the list has been downloaded (`isConnectionsReady`).
pub fn is_ready() -> bool {
    state().is_some_and(|s| s.list.with(Option::is_some))
}

fn all() -> Vec<Connection> {
    state().and_then(|s| s.list.get()).unwrap_or_default()
}

/// Incoming connections with `status`, newest first
/// (`usePendingConnectionsQuery`, `useBlockedConnectionsQuery`).
fn incoming(status: &str) -> Vec<Connection> {
    let me = my_uid();
    let mut list: Vec<Connection> = all().into_iter().filter(|c| c.status == status && c.initiator_uid != me).collect();
    list.sort_by(|a, b| b.last_modified.total_cmp(&a.last_modified));
    list
}

pub fn pending() -> Vec<Connection> {
    incoming("pending")
}

pub fn blocked() -> Vec<Connection> {
    incoming("blocked")
}

/// `hasConnection`.
pub fn has_connection(uid: &str, status: Option<&str>) -> bool {
    if uid.is_empty() || uid == my_uid() {
        return false;
    }
    all().iter().any(|c| status.is_none_or(|s| c.status == s) && (c.receiver_uid == uid || c.initiator_uid == uid))
}

/// `findConnectionToUser`.
pub fn find_connection_to_user(name: &str) -> Option<Connection> {
    all().into_iter().find(|c| c.receiver_name == name || c.initiator_name == name)
}

/// The friends list's version, for refetching it.
pub fn friends_version() -> u32 {
    state().map(|s| s.friends_version.get()).unwrap_or(0)
}

fn invalidate_friends_list() {
    if let Some(s) = state() {
        s.friends_version.update(|v| *v += 1);
    }
}

fn update_local(f: impl FnOnce(&mut Vec<Connection>)) {
    if let Some(s) = state() {
        s.list.update(|l| {
            if let Some(l) = l {
                f(l)
            }
        });
    }
}

/// An optimistic action: `on_mutate` right away, rolled back (by
/// downloading the list again) when the request fails.
async fn settle(status: u16, body: &Value, failure: &str) -> bool {
    if status == 200 {
        return true;
    }
    if let Some(ui) = ui() {
        ui.notify_error(format!("{failure}: {}", body["message"].as_str().unwrap_or("")));
    }
    fetch().await;
    false
}

fn set_status(id: &str, status: &'static str) {
    let id = id.to_string();
    update_local(|l| {
        if let Some(c) = l.iter_mut().find(|c| c.id == id) {
            c.status = status.into();
        }
    });
}

/// `acceptConnection`.
pub async fn accept(id: String) {
    set_status(&id, "accepted");
    let (status, body) = call("PATCH", &format!("/connections/{id}"), Some(&json!({ "status": "accepted" }))).await;
    if settle(status, &body, "Failed to accept connection").await {
        invalidate_friends_list();
    }
}

/// `blockConnection`.
pub async fn block(id: String) {
    set_status(&id, "blocked");
    let (status, body) = call("PATCH", &format!("/connections/{id}"), Some(&json!({ "status": "blocked" }))).await;
    settle(status, &body, "Failed to block connection").await;
}

/// `rejectConnection`: also removes friends and unblocks.
pub async fn reject(id: String) -> bool {
    let removed = id.clone();
    update_local(|l| l.retain(|c| c.id != removed));
    let (status, body) = call("DELETE", &format!("/connections/{id}"), None).await;
    let ok = settle(status, &body, "Failed to reject connection").await;
    if ok {
        invalidate_friends_list();
    }
    ok
}

/// `addConnection`: a pending request to `receiver_name`.
pub async fn add(receiver_name: String, receiver_uid: Option<String>) -> Result<(), String> {
    let temp = format!("temp-{}", js_sys::Math::random());
    update_local(|l| {
        l.push(Connection {
            id: temp.clone(),
            initiator_uid: my_uid(),
            initiator_name: my_name(),
            receiver_uid: receiver_uid.unwrap_or_else(|| temp.clone()),
            receiver_name: receiver_name.clone(),
            last_modified: js_sys::Date::now(),
            status: "pending".into(),
        })
    });
    let (status, body) = call("POST", "/connections", Some(&json!({ "receiverName": receiver_name }))).await;
    if status == 200 {
        let created = Connection::from_json(&body["data"]);
        update_local(|l| {
            l.retain(|c| c.id != temp);
            l.push(created);
        });
        if let Some(ui) = ui() {
            ui.notify(format!("Request sent to {receiver_name}"));
        }
        Ok(())
    } else {
        let message = format!("Failed to add connection: {}", body["message"].as_str().unwrap_or(""));
        if let Some(ui) = ui() {
            ui.notify_error(message.clone());
        }
        fetch().await;
        Err(message)
    }
}
