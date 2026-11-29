#![allow(unused_parens)] // the view! macro needs parentheses around complex attribute values
//! Tags and presets: `queries/tags.ts`, `queries/presets.ts`,
//! `controllers/preset-controller.ts`, the tag pbs in `test/result-pb.ts`,
//! the settings page's `Tags.tsx` and `Presets.tsx`, and the modals
//! (`AddTagModal.tsx`, `EditResultTagsModal.tsx`, `modals/preset/`).
//!
//! The tags live in the user document (`GET /users`); which ones are active
//! is local, kept in localStorage like upstream.

use std::cell::Cell;
use std::sync::Arc;

use leptos::{ev, prelude::*};
use serde_json::{json, Map, Value};

use crate::account::{call, Field};
use crate::account_page::{button_class, cn, Variant};
use crate::view_model::Ui;

const ACTIVE_TAGS_KEY: &str = "activeTags";

/// A tag on the result screen (`ResultTag`).
#[derive(Clone, Debug, PartialEq)]
pub struct ResultTag {
    pub id: String,
    pub is_pb: bool,
    pub balloon: String,
}

/// Which modal of this file is open.
#[derive(Clone, Debug, PartialEq)]
pub enum TagModal {
    /// `EditResultTagsModal`: the result's id, its tags and whether it is
    /// the result on the result screen.
    EditResultTags { result_id: String, tags: Vec<String>, result_page: bool },
    AddPreset,
    EditPreset { id: String, name: String },
}

#[derive(Clone, Copy)]
pub struct TagState {
    /// The active tags' ids.
    pub active: RwSignal<Vec<String>>,
    /// `GET /presets`, names with spaces.
    pub presets: RwSignal<Vec<Value>>,
    /// The result screen's tags (`resultState.tags`).
    pub result_tags: RwSignal<Vec<ResultTag>>,
    /// The saved result's id (`resultState.resultId`), empty until saved.
    pub result_id: RwSignal<String>,
    pub modal: RwSignal<Option<TagModal>>,
}

thread_local! {
    static STATE: Cell<Option<TagState>> = const { Cell::new(None) };
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

/// Creates the state (inside the app's owner).
pub fn init() -> TagState {
    let active: Vec<String> =
        storage().and_then(|s| s.get_item(ACTIVE_TAGS_KEY).ok().flatten()).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    let state = TagState {
        active: RwSignal::new(active),
        presets: RwSignal::new(Vec::new()),
        result_tags: RwSignal::new(Vec::new()),
        result_id: RwSignal::new(String::new()),
        modal: RwSignal::new(None),
    };
    STATE.with(|s| s.set(Some(state)));
    // useLocalStorage: persist, and hand the ids to the test session
    Effect::new(move |_| {
        let ids = state.active.get();
        if let (Some(s), Ok(j)) = (storage(), serde_json::to_string(&ids)) {
            let _ = s.set_item(ACTIVE_TAGS_KEY, &j);
        }
        crate::controller::set_active_tags(active_tag_ids_untracked());
    });
    state
}

pub fn state() -> Option<TagState> {
    STATE.with(|s| s.get())
}

fn ui() -> Option<Ui> {
    crate::controller::ui()
}

fn notify(f: impl FnOnce(Ui)) {
    if let Some(ui) = ui() {
        f(ui);
    }
}

/// `replaceUnderscoresWithSpaces`.
pub fn display_name(name: &str) -> String {
    name.replace('_', " ")
}

/// `normalizeName`: trimmed, whitespace runs to underscores.
pub fn normalize_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join("_")
}

/// `TagNameSchema` / `PresetNameSchema` (`nameWithSeparators().max(16)`).
pub fn name_error(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("String must contain at least 1 character(s)");
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Some("Only letters, numbers, underscores and hyphens allowed");
    }
    if name.split(['_', '-']).any(str::is_empty) {
        return Some("Separators cannot be at the start or end, or appear multiple times in a row");
    }
    if name.len() > 16 {
        return Some("String must contain at most 16 character(s)");
    }
    None
}

// ---------------------------------------------------------------------------
// tags

/// A tag: id, name (with spaces) and personal bests.
#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub personal_bests: Value,
}

fn tags_of(user: &Value) -> Vec<Tag> {
    let mut tags: Vec<Tag> = user["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| Tag {
            id: t["_id"].as_str().unwrap_or_default().to_string(),
            name: display_name(t["name"].as_str().unwrap_or_default()),
            personal_bests: t["personalBests"].clone(),
        })
        .collect();
    tags.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.name.cmp(&b.name)));
    tags
}

/// `getTags()`: the user's tags, sorted by name (reactive).
pub fn get_tags() -> Vec<Tag> {
    crate::account::get().map(|a| a.user.with(|u| u.as_ref().map(tags_of).unwrap_or_default())).unwrap_or_default()
}

fn get_tags_untracked() -> Vec<Tag> {
    crate::account::get().map(|a| a.user.with_untracked(|u| u.as_ref().map(tags_of).unwrap_or_default())).unwrap_or_default()
}

/// `getActiveTags()` (reactive).
pub fn get_active_tags() -> Vec<Tag> {
    let Some(s) = state() else { return vec![] };
    let active = s.active.get();
    get_tags().into_iter().filter(|t| active.contains(&t.id)).collect()
}

/// The active tags' ids (reactive).
pub fn active_tag_ids() -> Vec<String> {
    get_active_tags().into_iter().map(|t| t.id).collect()
}

fn active_tag_ids_untracked() -> Vec<String> {
    let Some(s) = state() else { return vec![] };
    let active = s.active.get_untracked();
    get_tags_untracked().into_iter().filter(|t| active.contains(&t.id)).map(|t| t.id).collect()
}

pub fn is_tag_active(id: &str) -> bool {
    state().is_some_and(|s| s.active.with(|a| a.iter().any(|x| x == id)))
}

pub fn toggle_tag_active(id: &str) {
    if let Some(s) = state() {
        s.active.update(|a| {
            if let Some(i) = a.iter().position(|x| x == id) {
                a.remove(i);
            } else {
                a.push(id.to_string());
            }
        });
    }
    crate::controller::reinit_pace_caret();
}

/// `setActiveTags(ids)`.
pub fn set_active_tags(ids: Vec<String>) {
    if let Some(s) = state() {
        let mut unique = Vec::new();
        for id in ids {
            if !unique.contains(&id) {
                unique.push(id);
            }
        }
        s.active.set(unique);
    }
    crate::controller::reinit_pace_caret();
}

/// Edits the user document's tags in place.
fn update_user_tags(f: impl FnOnce(&mut Vec<Value>)) {
    if let Some(a) = crate::account::get() {
        a.user.update(|u| {
            if let Some(u) = u {
                if !u["tags"].is_array() {
                    u["tags"] = json!([]);
                }
                if let Some(tags) = u["tags"].as_array_mut() {
                    f(tags);
                }
            }
        });
    }
}

fn empty_pbs() -> Value {
    json!({ "time": {}, "words": {}, "quote": {}, "zen": {}, "custom": {} })
}

fn api_error(prefix: &str, body: &Value) -> String {
    format!("{prefix}: {}", body["message"].as_str().unwrap_or("Unknown error"))
}

/// `insertTag(name)`.
pub async fn insert_tag(name: String) -> Result<(), String> {
    let (status, body) = call("POST", "/users/tags", Some(&json!({ "tagName": name.replace(' ', "_") }))).await;
    if status != 200 {
        return Err(api_error("Failed to add tag", &body));
    }
    let tag = body["data"].clone();
    update_user_tags(|tags| tags.push(tag));
    Ok(())
}

/// The add tag simple modal (`showAddTagModal`).
pub fn show_add_tag_modal() {
    crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
        title: "Add new tag".into(),
        text: None,
        inputs: vec![crate::simple_modal::SimpleInput { label: None, placeholder: "tag name".into(), init: String::new(), kind: crate::simple_modal::InputKind::Text }],
        button_text: "add".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: Arc::new(|v: Vec<String>| {
            let name = normalize_name(&v[0]);
            if let Some(e) = name_error(&name) {
                notify(|ui| ui.notify_error(format!("Failed to add tag: {e}")));
                return;
            }
            leptos::task::spawn_local(async move {
                match insert_tag(name).await {
                    Ok(()) => notify(|ui| ui.notify_success("Tag added".into())),
                    Err(e) => notify(|ui| ui.notify_error(e)),
                }
            });
        }),
    });
}

fn show_rename_tag_modal(tag: Tag) {
    crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
        title: "Edit tag name".into(),
        text: None,
        inputs: vec![crate::simple_modal::SimpleInput { label: None, placeholder: String::new(), init: tag.name.clone(), kind: crate::simple_modal::InputKind::Text }],
        button_text: "save".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: Arc::new(move |v: Vec<String>| {
            let name = normalize_name(&v[0]);
            if let Some(e) = name_error(&name) {
                notify(|ui| ui.notify_error(format!("Failed to update tag name: {e}")));
                return;
            }
            let id = tag.id.clone();
            leptos::task::spawn_local(async move {
                let (status, body) = call("PATCH", "/users/tags", Some(&json!({ "tagId": id, "newName": name }))).await;
                if status != 200 {
                    notify(|ui| ui.notify_error(api_error("Failed to update tag name", &body)));
                    return;
                }
                update_user_tags(|tags| {
                    if let Some(t) = tags.iter_mut().find(|t| t["_id"] == id.as_str()) {
                        t["name"] = json!(name);
                    }
                });
                notify(|ui| ui.notify_success("Tag name updated".into()));
            });
        }),
    });
}

fn show_clear_tag_pbs_modal(tag: Tag) {
    crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
        title: "Clear personal bests".into(),
        text: Some(format!("Are you sure you want to clear personal bests for tag \"{}\"? This action cannot be undone.", tag.name)),
        inputs: vec![],
        button_text: "clear".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: Arc::new(move |_| {
            let id = tag.id.clone();
            leptos::task::spawn_local(async move {
                let (status, body) = call("DELETE", &format!("/users/tags/{id}/personalBest"), None).await;
                if status != 200 {
                    notify(|ui| ui.notify_error(api_error("Failed to clear personal bests", &body)));
                    return;
                }
                update_user_tags(|tags| {
                    if let Some(t) = tags.iter_mut().find(|t| t["_id"] == id.as_str()) {
                        t["personalBests"] = empty_pbs();
                    }
                });
                notify(|ui| ui.notify_success("Personal bests cleared".into()));
            });
        }),
    });
}

fn show_delete_tag_modal(tag: Tag) {
    crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
        title: "Delete tag".into(),
        text: Some(format!("Are you sure you want to delete tag \"{}\"? This action cannot be undone.", tag.name)),
        inputs: vec![],
        button_text: "delete".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: Arc::new(move |_| {
            let id = tag.id.clone();
            leptos::task::spawn_local(async move {
                let (status, body) = call("DELETE", &format!("/users/tags/{id}"), None).await;
                if status != 200 {
                    notify(|ui| ui.notify_error(api_error("Failed to delete tag", &body)));
                    return;
                }
                update_user_tags(|tags| tags.retain(|t| t["_id"] != id.as_str()));
                if let Some(s) = state() {
                    s.active.update(|a| a.retain(|x| *x != id));
                }
                // deleteLocalTag: the results collection drops the tag
                if let Some(a) = crate::account::get() {
                    a.results.update(|r| {
                        for r in r.iter_mut().flatten() {
                            if let Some(t) = r["tags"].as_array_mut() {
                                t.retain(|t| *t != id.as_str());
                            }
                        }
                    });
                }
                notify(|ui| ui.notify_success("Tag deleted".into()));
            });
        }),
    });
}

// ---------------------------------------------------------------------------
// tag personal bests (local; the server updates its own when saving)

/// The fields a PB is matched on.
pub struct PbKey<'a> {
    pub mode: &'a str,
    pub mode2: &'a str,
    pub punctuation: bool,
    pub numbers: bool,
    pub language: &'a str,
    pub difficulty: &'a str,
    pub lazy_mode: bool,
}

fn matches_pb(pb: &Value, k: &PbKey) -> bool {
    let flag = |f: &str| pb[f].as_bool().unwrap_or(false);
    flag("punctuation") == k.punctuation
        && flag("numbers") == k.numbers
        && pb["difficulty"] == k.difficulty
        && pb["language"] == k.language
        && flag("lazyMode") == k.lazy_mode
}

/// `getLocalTagPB`.
pub fn local_tag_pb(tag: &Tag, k: &PbKey) -> f64 {
    tag.personal_bests[k.mode][k.mode2]
        .as_array()
        .and_then(|l| l.iter().find(|pb| matches_pb(pb, k)))
        .and_then(|pb| pb["wpm"].as_f64())
        .unwrap_or(0.0)
}

/// `getActiveTagsPB`: the best of the active tags' PBs.
pub fn active_tags_pb(k: &PbKey) -> f64 {
    let Some(s) = state() else { return 0.0 };
    let active = s.active.get_untracked();
    get_tags_untracked().iter().filter(|t| active.contains(&t.id)).map(|t| local_tag_pb(t, k)).fold(0.0, f64::max)
}

/// `saveLocalTagPB`.
fn save_local_tag_pb(id: &str, k: &PbKey, wpm: f64, acc: f64, raw: f64, consistency: f64) {
    if k.mode == "quote" {
        return;
    }
    let now = js_sys::Date::now();
    update_user_tags(|tags| {
        let Some(tag) = tags.iter_mut().find(|t| t["_id"] == id) else { return };
        if !tag["personalBests"].is_object() {
            tag["personalBests"] = empty_pbs();
        }
        if !tag["personalBests"][k.mode].is_object() {
            tag["personalBests"][k.mode] = json!({});
        }
        if !tag["personalBests"][k.mode][k.mode2].is_array() {
            tag["personalBests"][k.mode][k.mode2] = json!([]);
        }
        let list = tag["personalBests"][k.mode][k.mode2].as_array_mut().unwrap();
        let n = engine::js::json_number;
        match list.iter_mut().find(|pb| matches_pb(pb, k)) {
            Some(pb) => {
                pb["wpm"] = n(wpm);
                pb["acc"] = n(acc);
                pb["raw"] = n(raw);
                pb["timestamp"] = json!(now as i64);
                pb["consistency"] = n(consistency);
                pb["lazyMode"] = json!(k.lazy_mode);
            }
            None => list.push(json!({
                "wpm": n(wpm), "acc": n(acc), "raw": n(raw), "timestamp": now as i64, "consistency": n(consistency),
                "lazyMode": k.lazy_mode, "language": k.language, "difficulty": k.difficulty,
                "punctuation": k.punctuation, "numbers": k.numbers,
            })),
        }
    });
}

/// `getResultTags`: the active tags shown on the result, saving new local
/// tag PBs along the way.
pub fn result_tags(r: &engine::result::CompletedResult, pb_allowed: bool, fmt: engine::format::Formatting) -> Vec<ResultTag> {
    let mode = serde_json::to_value(r.mode).ok().and_then(|m| m.as_str().map(String::from)).unwrap_or_default();
    let k = PbKey {
        mode: &mode,
        mode2: &r.mode2,
        punctuation: r.punctuation,
        numbers: r.numbers,
        language: &r.language,
        difficulty: &r.difficulty,
        lazy_mode: r.lazy_mode,
    };
    let Some(s) = state() else { return vec![] };
    let active = s.active.get_untracked();
    get_tags_untracked()
        .into_iter()
        .filter(|t| active.contains(&t.id))
        .map(|tag| {
            let tpb = local_tag_pb(&tag, &k);
            let mut rt = ResultTag { id: tag.id.clone(), is_pb: false, balloon: format!("PB: {}", engine::format::js_number_to_string(tpb)) };
            if pb_allowed && tpb < r.wpm {
                save_local_tag_pb(&tag.id, &k, r.wpm, r.acc, r.raw_wpm, r.consistency);
                rt.is_pb = true;
                rt.balloon = format!("+{}", engine::format::js_number_to_string(engine::js::round_to2(r.wpm - tpb)));
            }
            let _ = fmt;
            rt
        })
        .collect()
}

/// `setResultTagsAfterEdit(newTagIds, tagPbs)`.
fn set_result_tags_after_edit(ids: &[String], tag_pbs: &[String]) {
    if let Some(s) = state() {
        s.result_tags.update(|current| {
            *current = ids
                .iter()
                .map(|id| {
                    current.iter().find(|t| t.id == *id).cloned().unwrap_or_else(|| ResultTag {
                        id: id.clone(),
                        is_pb: tag_pbs.contains(id),
                        balloon: String::new(),
                    })
                })
                .collect()
        });
    }
}

// ---------------------------------------------------------------------------
// presets

/// `GET /presets` (after signing in).
pub async fn load_presets() {
    let (status, body) = call("GET", "/presets", None).await;
    if status != 200 {
        notify(|ui| ui.notify_error(api_error("Failed to load presets", &body)));
        return;
    }
    let mut presets: Vec<Value> = body["data"].as_array().cloned().unwrap_or_default();
    for p in &mut presets {
        p["name"] = json!(display_name(p["name"].as_str().unwrap_or_default()));
    }
    if let Some(s) = state() {
        s.presets.set(presets);
    }
}

pub fn clear() {
    if let Some(s) = state() {
        s.presets.set(Vec::new());
    }
}

/// `getPresets()`: sorted by name.
pub fn get_presets() -> Vec<Value> {
    let mut p = state().map(|s| s.presets.get()).unwrap_or_default();
    p.sort_by(|a, b| {
        let n = |v: &Value| v["name"].as_str().unwrap_or_default().to_lowercase();
        n(a).cmp(&n(b))
    });
    p
}

fn is_partial(p: &Value) -> bool {
    p["settingGroups"].is_array()
}

/// `PresetController.apply(id)`.
pub fn apply_preset(id: &str) {
    let Some(preset) = state().and_then(|s| s.presets.with_untracked(|p| p.iter().find(|p| p["_id"] == id).cloned())) else {
        return;
    };
    let mut config = preset["config"].clone();
    let tags = config.as_object_mut().and_then(|c| c.remove("tags"));
    if is_partial(&preset) {
        let mut current = crate::controller::config_json();
        if let (Some(cur), Some(c)) = (current.as_object_mut(), config.as_object()) {
            for (k, v) in c {
                cur.insert(k.clone(), v.clone());
            }
        }
        crate::controller::apply_config(&current);
    } else {
        crate::controller::apply_config(&config);
    }
    let behavior = preset["settingGroups"].as_array().is_some_and(|g| g.iter().any(|g| g == "behavior"));
    if !is_partial(&preset) || behavior {
        let ids = tags.and_then(|t| serde_json::from_value::<Vec<String>>(t).ok()).unwrap_or_default();
        set_active_tags(ids);
    }
    crate::controller::restart(Default::default());
    notify(|ui| ui.notify_success("Preset applied".into()));
}

/// The config groups (`ConfigGroupNameSchema`), without "ads": ads are left out of this remake.
const GROUPS: [&str; 9] = ["test", "behavior", "input", "sound", "caret", "appearance", "theme", "hideElements", "hidden"];

/// `camelCaseToWords`.
fn camel_to_words(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_uppercase() {
            out.push(' ');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// `getConfigChanges(presetType, checkboxes)` in `preset-modal-utils.ts`.
fn preset_config(partial: bool, groups: &[&str]) -> Value {
    let current = crate::controller::config_json();
    let defaults = serde_json::to_value(engine::config::Config::default()).unwrap_or_default();
    // config/utils getConfigChanges: `!==`, so arrays and objects always differ
    let changed = |k: &str, v: &Value| v.is_array() || v.is_object() || defaults.get(k) != Some(v);
    let mut out = Map::new();
    if let (Some(cur), Some(def)) = (current.as_object(), defaults.as_object()) {
        if partial {
            for (k, d) in def {
                let group = crate::commandline::META.get(k.as_str()).and_then(|m| m.get("group")).and_then(Value::as_str).unwrap_or("");
                if groups.contains(&group) {
                    let v = cur.get(k).filter(|v| changed(k, v)).unwrap_or(d);
                    out.insert(k.clone(), v.clone());
                }
            }
        } else {
            for (k, v) in cur {
                if changed(k, v) {
                    out.insert(k.clone(), v.clone());
                }
            }
        }
    }
    if !partial || groups.contains(&"behavior") {
        out.insert("tags".into(), json!(active_tag_ids_untracked()));
    }
    Value::Object(out)
}

// ---------------------------------------------------------------------------
// UI

/// Upstream's `<Button>`.
pub fn button(text: Option<String>, icon: Option<&'static str>, active: Signal<bool>, extra: &'static str, on_click: impl Fn() + 'static) -> impl IntoView {
    view! {
        <button type="button" class=move || button_class(Variant::Button, active.get(), false, extra) on:click=move |_| on_click()>
            {icon.map(|i| view! { <i class=format!("fas {i}")></i> })}
            {text}
        </button>
    }
}

/// The settings page's tags setting inputs (`Tags.tsx`).
pub fn tags_setting_inputs() -> impl IntoView {
    view! {
        <div class="grid gap-2">
            <For each=get_tags key=|t| (t.id.clone(), t.name.clone()) let:tag>
                {
                    let id = tag.id.clone();
                    let active = Signal::derive(move || is_tag_active(&id));
                    let (t1, t2, t3, id) = (tag.clone(), tag.clone(), tag.clone(), tag.id.clone());
                    view! {
                        <div class="grid grid-cols-[1fr_auto_auto_auto] gap-2">
                            {button(Some(tag.name.clone()), None, active, "", move || toggle_tag_active(&id))}
                            {button(None, Some("fa-crown"), Signal::stored(false), "", move || show_clear_tag_pbs_modal(t1.clone()))}
                            {button(None, Some("fa-pen"), Signal::stored(false), "", move || show_rename_tag_modal(t2.clone()))}
                            {button(None, Some("fa-trash"), Signal::stored(false), "", move || show_delete_tag_modal(t3.clone()))}
                        </div>
                    }
                }
            </For>
            {button(Some("add tag".into()), None, Signal::stored(false), "", show_add_tag_modal)}
        </div>
    }
}

/// The settings page's presets setting inputs (`Presets.tsx`).
pub fn presets_setting_inputs() -> impl IntoView {
    let presets = move || {
        get_presets().into_iter().map(|p| (p["_id"].as_str().unwrap_or_default().to_string(), p["name"].as_str().unwrap_or_default().to_string())).collect::<Vec<_>>()
    };
    view! {
        <div class="grid gap-2">
            <For each=presets key=|p| p.clone() let:p>
                {
                    let (id, name) = p.clone();
                    let (id1, id2, name2, name3) = (id.clone(), id.clone(), name.clone(), name.clone());
                    view! {
                        <div class="grid grid-cols-[1fr_auto_auto] gap-2">
                            {button(Some(name), None, Signal::stored(false), "", move || apply_preset(&id1))}
                            {button(None, Some("fa-pen"), Signal::stored(false), "", move || {
                                if let Some(s) = state() {
                                    s.modal.set(Some(TagModal::EditPreset { id: id2.clone(), name: name2.clone() }));
                                }
                            })}
                            {button(None, Some("fa-trash"), Signal::stored(false), "", move || show_delete_preset_modal(id.clone(), name3.clone()))}
                        </div>
                    }
                }
            </For>
            {button(Some("add preset".into()), None, Signal::stored(false), "", || {
                if let Some(s) = state() {
                    s.modal.set(Some(TagModal::AddPreset));
                }
            })}
        </div>
    }
}

fn show_delete_preset_modal(id: String, name: String) {
    crate::simple_modal::show(crate::simple_modal::SimpleModalConfig {
        title: "Delete preset".into(),
        text: Some(format!("Are you sure you want to delete preset \"{name}\"? This action cannot be undone.")),
        inputs: vec![],
        button_text: "delete".into(),
        live: None,
        note_html: None,
        check: None,
        valid: None,
        on_submit: Arc::new(move |_| {
            let id = id.clone();
            leptos::task::spawn_local(async move {
                let (status, body) = call("DELETE", &format!("/presets/{id}"), None).await;
                if status != 200 {
                    notify(|ui| ui.notify_error(api_error("Failed to delete preset", &body)));
                    return;
                }
                if let Some(s) = state() {
                    s.presets.update(|p| p.retain(|p| p["_id"] != id.as_str()));
                }
                notify(|ui| ui.notify_success("Preset deleted".into()));
            });
        }),
    });
}

/// The test page's active tags notice (`Tags` in `TestModesNotice.tsx`).
pub fn active_tags_text() -> Option<(String, &'static str)> {
    let tags = get_active_tags();
    if tags.is_empty() {
        return None;
    }
    let icon = if tags.len() == 1 { "fa-tag" } else { "fa-tags" };
    Some((tags.iter().map(|t| t.name.clone()).collect::<Vec<_>>().join(", "), icon))
}

/// `Tags` in `ResultSecondaryStats.tsx`: under the test type.
#[component]
pub fn ResultTags() -> impl IntoView {
    let Some(s) = state() else { return ().into_any() };
    let names = move || get_tags().into_iter().map(|t| (t.id, t.name)).collect::<Vec<_>>();
    let open_edit = move || {
        let id = s.result_id.get_untracked();
        if names().is_empty() || id.is_empty() {
            return;
        }
        let tags = s.result_tags.with_untracked(|t| t.iter().map(|t| t.id.clone()).collect());
        s.modal.set(Some(TagModal::EditResultTags { result_id: id, tags, result_page: true }));
    };
    view! {
        <Show when=move || !names().is_empty()>
            <div class="mt-2">
                <div class="flex items-center text-sub">
                    <span>"tags"</span>
                    <button type="button" aria-label="Edit tags" data-balloon-pos="right"
                        class=move || button_class(Variant::Text, false, false, &cn(&["-my-2 p-1", if s.result_id.with(String::is_empty) { "invisible" } else { "" }]))
                        on:click=move |_| open_edit()>
                        <i class="fas fa-pen fa-fw"></i>
                    </button>
                </div>
                <div class="text-main" data-ui-element="resultStatValue">
                    {move || {
                        let names = names();
                        let tags: Vec<(ResultTag, String)> = s.result_tags.get().into_iter()
                            .filter_map(|t| names.iter().find(|(id, _)| *id == t.id).map(|(_, n)| (t.clone(), n.clone())))
                            .collect();
                        if tags.is_empty() {
                            view! { <div>"no tags"</div> }.into_any()
                        } else {
                            tags.into_iter().map(|(t, name)| view! {
                                <div class="flex" aria-label=(if t.balloon.is_empty() { None } else { Some(t.balloon.clone()) }) data-balloon-pos="up">
                                    {name}
                                    {t.is_pb.then(|| view! { <i class="fas fa-crown ml-2"></i> })}
                                </div>
                            }).collect_view().into_any()
                        }
                    }}
                </div>
            </div>
        </Show>
    }
    .into_any()
}

/// The AnimatedModal shell.
fn modal_shell(dom_id: &'static str, title: &'static str, class: &'static str, close: impl Fn() + Copy + Send + Sync + 'static, children: AnyView) -> impl IntoView {
    view! {
        <div id=dom_id class="modalWrapper animatedModalWrapper"
            on:mousedown=move |e: ev::MouseEvent| if e.target() == e.current_target() { close() }
            on:keydown=move |e: ev::KeyboardEvent| if e.key() == "Escape" { e.stop_propagation(); close() }
        >
            <div class=format!("modal animatedModal {class}") tabindex="-1">
                <div class="modalTitle">{title}</div>
                {children}
            </div>
        </div>
    }
}

/// `Checkbox.tsx`.
pub fn checkbox(checked: RwSignal<bool>, label: String) -> impl IntoView {
    view! {
        <div>
            <label class="group flex cursor-pointer items-center gap-[0.5em] select-none">
                <input type="checkbox" class="tw-hidden" prop:checked=move || checked.get() on:change=move |e| checked.set(event_target_checked(&e))/>
                <div class="duration-half relative grid h-[1.25em] w-[1.25em] shrink-0 place-items-center rounded-half bg-sub-alt transition-[background]">
                    <i class=move || cn(&["fas fa-check text-em-xs transition-[color] duration-125",
                        if checked.get() { "text-main group-hover:text-text" } else { "text-transparent group-hover:text-bg" }])></i>
                </div>
                <div>{label}</div>
            </label>
        </div>
    }
}

/// `EditResultTagsModal.tsx`.
fn edit_result_tags_modal(s: TagState, result_id: String, current: Vec<String>, result_page: bool) -> AnyView {
    let known: Vec<String> = get_tags_untracked().into_iter().map(|t| t.id).collect();
    let selected = RwSignal::new(current.iter().filter(|id| known.contains(id)).cloned().collect::<Vec<_>>());
    let close = move || s.modal.set(None);
    let save = move || {
        let new: Vec<String> = selected.get_untracked();
        let mut a = current.clone();
        let mut b = new.clone();
        a.sort();
        b.sort();
        if a == b {
            close();
            return;
        }
        let id = result_id.clone();
        leptos::task::spawn_local(async move {
            let (status, body) = call("PATCH", "/results/tags", Some(&json!({ "tagIds": new, "resultId": id }))).await;
            close();
            if status != 200 {
                notify(|ui| ui.notify_error(api_error("Failed to update tags", &body)));
                return;
            }
            let tag_pbs: Vec<String> = serde_json::from_value(body["data"]["tagPbs"].clone()).unwrap_or_default();
            // updateTags: the results collection, and the tag pbs
            if let Some(a) = crate::account::get() {
                a.results.update(|r| {
                    for r in r.iter_mut().flatten() {
                        if r["_id"] == id.as_str() {
                            r["tags"] = json!(new);
                        }
                    }
                });
            }
            if result_page {
                set_result_tags_after_edit(&new, &tag_pbs);
            }
            crate::account::refresh_user().await;
            notify(|ui| ui.notify_success("Tags updated".into()));
        });
    };
    let save = StoredValue::new(save);
    modal_shell(
        "EditResultTags",
        "Edit result tags",
        "maxWXl",
        close,
        view! {
            <div class="grid grid-cols-[repeat(auto-fit,minmax(10rem,1fr))] gap-2">
                {get_tags_untracked().into_iter().map(|tag| {
                    let id = tag.id.clone();
                    let id2 = tag.id.clone();
                    let active = Signal::derive(move || selected.with(|s| s.contains(&id)));
                    button(Some(tag.name.clone()), None, active, "w-full", move || selected.update(|s| {
                        if let Some(i) = s.iter().position(|x| *x == id2) { s.remove(i); } else { s.push(id2.clone()); }
                    }))
                }).collect_view()}
            </div>
            {button(Some("save".into()), None, Signal::stored(false), "w-full", move || save.with_value(|f| f()))}
        }
        .into_any(),
    )
    .into_any()
}

/// `FullOrPartial.tsx`.
fn full_or_partial(partial: RwSignal<bool>, groups: [RwSignal<bool>; 9]) -> impl IntoView {
    view! {
        <div class="grid gap-2 text-xs">
            <div class="text-sub">"preset type"</div>
            <div class="grid grid-cols-2 gap-2">
                {button(Some("full".into()), None, Signal::derive(move || !partial.get()), "", move || partial.set(false))}
                {button(Some("partial".into()), None, Signal::derive(move || partial.get()), "", move || partial.set(true))}
            </div>
            <Show when=move || partial.get()>
                <div class="text-sub">"partial groups"</div>
                <div class="grid grid-cols-2 gap-y-2">
                    {GROUPS.iter().zip(groups).map(|(g, c)| checkbox(c, camel_to_words(g))).collect_view()}
                </div>
            </Show>
        </div>
    }
}

/// `AddPresetModal.tsx` and `EditPresetModal.tsx`.
fn preset_modal(s: TagState, edit: Option<(String, String)>) -> AnyView {
    let name = Field::new(true);
    let partial = RwSignal::new(false);
    let update_config = RwSignal::new(false);
    let groups: [RwSignal<bool>; 9] = std::array::from_fn(|_| RwSignal::new(true));
    if let Some((id, n)) = &edit {
        name.value.set(n.clone());
        if let Some(p) = s.presets.with_untracked(|p| p.iter().find(|p| p["_id"] == id.as_str()).cloned())
            && let Some(sg) = p["settingGroups"].as_array()
        {
            partial.set(true);
            for (g, c) in GROUPS.iter().zip(groups) {
                c.set(sg.iter().any(|x| x == g));
            }
        }
    }
    let validate = move || {
        let n = normalize_name(&name.value.get_untracked());
        name.errors.set(name_error(&n).map(|e| vec![e.to_string()]).unwrap_or_default());
    };
    let close = move || s.modal.set(None);
    let is_edit = edit.is_some();
    let edit = StoredValue::new(edit);
    let submit = move || {
        let n = normalize_name(&name.value.get_untracked());
        if name_error(&n).is_some() {
            notify(|ui| ui.notify("Preset name is not valid".into()));
            return;
        }
        let active_groups: Vec<&'static str> = GROUPS.iter().zip(groups).filter(|(_, c)| c.get_untracked()).map(|(g, _)| *g).collect();
        let sets_config = !is_edit || update_config.get_untracked();
        if sets_config && partial.get_untracked() && active_groups.is_empty() {
            notify(|ui| ui.notify("At least one setting group must be active while saving partial presets".into()));
            return;
        }
        close();
        let p = partial.get_untracked();
        let config = sets_config.then(|| preset_config(p, &active_groups));
        let edit = edit.get_value();
        leptos::task::spawn_local(async move {
            match edit {
                None => {
                    let mut body = json!({ "name": n, "config": config.clone().unwrap_or(json!({})) });
                    if p {
                        body["settingGroups"] = json!(active_groups);
                    }
                    let (status, resp) = call("POST", "/presets", Some(&body)).await;
                    if status != 200 {
                        notify(|ui| ui.notify_error(api_error("Failed to add preset", &resp)));
                        return;
                    }
                    body["_id"] = resp["data"]["presetId"].clone();
                    body["name"] = json!(display_name(&n));
                    if let Some(s) = state() {
                        s.presets.update(|list| list.push(body));
                    }
                    notify(|ui| ui.notify_success("Preset added".into()));
                }
                Some((id, _)) => {
                    let mut body = json!({ "_id": id, "name": n });
                    if let Some(c) = &config {
                        body["config"] = c.clone();
                        body["settingGroups"] = if p { json!(active_groups) } else { Value::Null };
                    }
                    let (status, resp) = call("PATCH", "/presets", Some(&body)).await;
                    if status != 200 {
                        notify(|ui| ui.notify_error(api_error("Failed to edit preset", &resp)));
                        return;
                    }
                    if let Some(s) = state() {
                        s.presets.update(|list| {
                            if let Some(pr) = list.iter_mut().find(|x| x["_id"] == id.as_str()) {
                                pr["name"] = json!(display_name(&n));
                                if let Some(c) = config {
                                    pr["config"] = c;
                                    pr["settingGroups"] = if p { json!(active_groups) } else { Value::Null };
                                }
                            }
                        });
                    }
                    notify(|ui| ui.notify_success("Preset updated".into()));
                }
            }
        });
    };
    let submit = StoredValue::new(submit);
    let disabled = Signal::stored(false);
    // AnimatedModal: focus the first input once shown
    let dom_id = if is_edit { "EditPresetModal" } else { "AddPresetModal" };
    let _ = set_timeout(
        move || {
            if let Some(i) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.query_selector(&format!("#{dom_id} input[type=text]")).ok().flatten())
                .and_then(|e| wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlInputElement>(e).ok())
            {
                let _ = i.focus();
                i.select();
            }
        },
        std::time::Duration::ZERO,
    );
    modal_shell(
        if is_edit { "EditPresetModal" } else { "AddPresetModal" },
        if is_edit { "Edit preset" } else { "Add new preset" },
        "",
        close,
        view! {
            <form class="grid gap-4" on:submit=move |e: ev::SubmitEvent| { e.prevent_default(); submit.with_value(|f| f()); }>
                {crate::account::input_field(name, "preset name", "off", false, disabled, validate)}
                {is_edit.then(|| checkbox(update_config, "update config to current".into()))}
                <Show when=move || !is_edit || update_config.get()>
                    {full_or_partial(partial, groups)}
                </Show>
                <button type="submit"
                    class=move || button_class(Variant::Button, false, !name.errors.with(Vec::is_empty) || name.value.with(String::is_empty), "")
                    disabled=move || !name.errors.with(Vec::is_empty) || name.value.with(String::is_empty)>
                    {if is_edit { "save" } else { "add" }}
                </button>
            </form>
        }
        .into_any(),
    )
    .into_any()
}

/// The modals of this file.
#[component]
pub fn TagModals() -> impl IntoView {
    let Some(s) = state() else { return ().into_any() };
    (move || match s.modal.get() {
        None => ().into_any(),
        Some(TagModal::EditResultTags { result_id, tags, result_page }) => edit_result_tags_modal(s, result_id, tags, result_page),
        Some(TagModal::AddPreset) => preset_modal(s, None),
        Some(TagModal::EditPreset { id, name }) => preset_modal(s, Some((id, name))),
    })
    .into_any()
}
