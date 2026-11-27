//! Tags (`/users/tags`, `PATCH /results/tags`) and result filter presets
//! (`/users/resultFilterPresets`): ports of the controllers in
//! `controllers/user.ts` and `controllers/result.ts` and their DAL functions.

use std::sync::Arc;

use axum::extract::{Path, State};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::{check_id, now_ms, object_id, ApiError, ApiResult, Auth, Body, Ok};
use crate::results::{check_if_tag_pb, PbInput};
use crate::AppState;

const MAX_TAGS: usize = 15;

fn load(state: &AppState, uid: &str) -> Result<Value, ApiError> {
    crate::db::user_by_uid(&state.db.conn(), uid)?.map(|r| r.doc).ok_or_else(|| ApiError::new(404, "User not found"))
}

fn save(state: &AppState, uid: &str, user: &Value) -> Result<(), ApiError> {
    crate::db::save_user_doc(&state.db.conn(), uid, user)?;
    Result::Ok(())
}

fn tag_name(field: &str, name: &str) -> Result<(), ApiError> {
    crate::validate::name_with_separators(name, 16).map_err(|e| ApiError::validation(vec![format!("\"{field}\" {e}")]))
}

fn empty_pbs() -> Value {
    json!({ "time": {}, "words": {}, "quote": {}, "zen": {}, "custom": {} })
}

/// The index of the tag with this id.
fn find_tag(user: &Value, id: &str) -> Result<usize, ApiError> {
    user["tags"].as_array().and_then(|t| t.iter().position(|t| t["_id"] == id)).ok_or_else(|| ApiError::new(404, "Tag not found"))
}

/// `GET /users/tags`.
pub async fn get(State(state): State<Arc<AppState>>, auth: crate::api::ApeAuth) -> ApiResult {
    let user = load(&state, &auth.uid)?;
    Result::Ok(Ok("Tags retrieved", if user["tags"].is_array() { user["tags"].clone() } else { json!([]) }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AddTag {
    tag_name: String,
}

/// `POST /users/tags`.
pub async fn add(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<AddTag>) -> ApiResult {
    tag_name("tagName", &body.tag_name)?;
    let mut user = load(&state, &auth.uid)?;
    if !user["tags"].is_array() {
        user["tags"] = json!([]);
    }
    let tags = user["tags"].as_array_mut().unwrap();
    if tags.len() >= MAX_TAGS {
        return Err(ApiError::new(400, "Maximum number of tags reached"));
    }
    let tag = json!({ "_id": object_id(now_ms()), "name": body.tag_name, "personalBests": empty_pbs() });
    tags.push(tag.clone());
    save(&state, &auth.uid, &user)?;
    Result::Ok(Ok("Tag updated", tag))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EditTag {
    tag_id: String,
    new_name: String,
}

/// `PATCH /users/tags`.
pub async fn edit(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<EditTag>) -> ApiResult {
    check_id("tagId", &body.tag_id)?;
    tag_name("newName", &body.new_name)?;
    let mut user = load(&state, &auth.uid)?;
    let i = find_tag(&user, &body.tag_id)?;
    user["tags"][i]["name"] = json!(body.new_name);
    save(&state, &auth.uid, &user)?;
    Result::Ok(Ok("Tag updated", Value::Null))
}

/// `DELETE /users/tags/:tagId`.
pub async fn remove(State(state): State<Arc<AppState>>, auth: Auth, Path(id): Path<String>) -> ApiResult {
    check_id("tagId", &id)?;
    let mut user = load(&state, &auth.uid)?;
    let i = find_tag(&user, &id)?;
    user["tags"].as_array_mut().unwrap().remove(i);
    save(&state, &auth.uid, &user)?;
    Result::Ok(Ok("Tag deleted", Value::Null))
}

/// `DELETE /users/tags/:tagId/personalBest`.
pub async fn remove_pb(State(state): State<Arc<AppState>>, auth: Auth, Path(id): Path<String>) -> ApiResult {
    check_id("tagId", &id)?;
    let mut user = load(&state, &auth.uid)?;
    let i = find_tag(&user, &id)?;
    user["tags"][i]["personalBests"] = empty_pbs();
    save(&state, &auth.uid, &user)?;
    Result::Ok(Ok("Tag PB cleared", Value::Null))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UpdateResultTags {
    tag_ids: Vec<String>,
    result_id: String,
}

/// `PATCH /results/tags`: labels a result and checks it against the tags'
/// personal bests.
pub async fn update_result_tags(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<UpdateResultTags>) -> ApiResult {
    check_id("resultId", &body.result_id)?;
    for t in &body.tag_ids {
        check_id("tagIds", t)?;
    }
    let mut user = load(&state, &auth.uid)?;
    let conn = state.db.conn();
    let doc: Option<String> = conn
        .query_row("SELECT doc FROM results WHERE uid = ?1 AND id = ?2", params![auth.uid, body.result_id], |r| r.get(0))
        .optional()?;
    let Some(doc) = doc else { return Err(ApiError::new(404, "Result not found")) };
    let user_tags: Vec<&str> = user["tags"].as_array().into_iter().flatten().filter_map(|t| t["_id"].as_str()).collect();
    if !body.tag_ids.iter().all(|t| user_tags.contains(&t.as_str())) {
        return Err(ApiError::new(422, "One of the tag id's is not valid"));
    }
    let mut result = crate::db::parse(doc);
    result["tags"] = json!(body.tag_ids);
    conn.execute("UPDATE results SET doc = ?3 WHERE uid = ?1 AND id = ?2", params![auth.uid, body.result_id, result.to_string()])?;
    let tag_pbs = check_if_tag_pb(&mut user, &PbInput::from_db(&result), now_ms());
    crate::db::save_user_doc(&conn, &auth.uid, &user)?;
    Result::Ok(Ok("Result tags updated", json!({ "tagPbs": tag_pbs })))
}

// ---------------------------------------------------------------------------
// result filter presets

/// `ResultFiltersSchema`: the groups and their allowed keys (`None` for
/// open-ended records).
fn check_filters(f: &Value) -> Result<(), Vec<String>> {
    let Some(o) = f.as_object() else { return Err(vec!["Expected object, received ".to_string() + type_name(f)]) };
    let mut errors = vec![];
    let fixed: &[(&str, &[&str])] = &[
        ("pb", &["no", "yes"]),
        ("punctuation", &["on", "off"]),
        ("numbers", &["on", "off"]),
        ("date", &["last_day", "last_week", "last_month", "last_3months", "all"]),
    ];
    let records = ["difficulty", "mode", "words", "time", "quoteLength", "tags", "language", "funbox"];
    for k in o.keys() {
        if k != "_id" && k != "name" && !records.contains(&k.as_str()) && !fixed.iter().any(|(g, _)| g == k) {
            errors.push(format!("Unrecognized key(s) in object: '{k}'"));
        }
    }
    if !o.get("name").and_then(Value::as_str).is_some_and(|n| crate::validate::slug(n).is_ok() && n.len() <= 16) {
        errors.push("\"name\" Invalid".into());
    }
    for (group, keys) in fixed {
        match o.get(*group).and_then(Value::as_object) {
            Some(g) if keys.iter().all(|k| g.get(*k).is_some_and(Value::is_boolean)) && g.len() == keys.len() => {}
            _ => errors.push(format!("\"{group}\" Invalid")),
        }
    }
    for group in records {
        match o.get(group).and_then(Value::as_object) {
            Some(g) if g.values().all(Value::is_boolean) => {}
            _ => errors.push(format!("\"{group}\" Invalid")),
        }
    }
    if errors.is_empty() { Result::Ok(()) } else { Err(errors) }
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn filter_presets_config(state: &AppState) -> Result<i64, ApiError> {
    let cfg = &state.configuration["results"]["filterPresets"];
    if cfg["enabled"].as_bool() != Some(true) {
        return Err(ApiError::new(503, "Result filter presets are not available at this time."));
    }
    Result::Ok(cfg["maxPresetsPerUser"].as_i64().unwrap_or(0))
}

/// `POST /users/resultFilterPresets`.
pub async fn add_filter_preset(State(state): State<Arc<AppState>>, auth: Auth, Body(mut body): Body<Value>) -> ApiResult {
    let max = filter_presets_config(&state)?;
    check_filters(&body).map_err(ApiError::validation)?;
    let mut user = load(&state, &auth.uid)?;
    if !user["resultFilterPresets"].is_array() {
        user["resultFilterPresets"] = json!([]);
    }
    let presets = user["resultFilterPresets"].as_array_mut().unwrap();
    if max == 0 || presets.len() as i64 >= max {
        return Err(ApiError::new(409, "Maximum number of custom filters reached"));
    }
    let id = object_id(now_ms());
    body["_id"] = json!(id);
    presets.push(body);
    save(&state, &auth.uid, &user)?;
    Result::Ok(Ok("Result filter preset created", json!(id)))
}

/// `DELETE /users/resultFilterPresets/:presetId`.
pub async fn remove_filter_preset(State(state): State<Arc<AppState>>, auth: Auth, Path(id): Path<String>) -> ApiResult {
    filter_presets_config(&state)?;
    check_id("presetId", &id)?;
    let mut user = load(&state, &auth.uid)?;
    let presets = user["resultFilterPresets"].as_array_mut();
    let Some(i) = presets.as_ref().and_then(|p| p.iter().position(|p| p["_id"] == id.as_str())) else {
        return Err(ApiError::new(404, "Custom filter not found"));
    };
    presets.unwrap().remove(i);
    save(&state, &auth.uid, &user)?;
    Result::Ok(Ok("Result filter preset deleted", Value::Null))
}
