//! `/presets`: port of `controllers/preset.ts` and `dal/preset.ts`.

use std::sync::Arc;

use axum::extract::{Path, State};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Map, Value};

use crate::api::{check_id, now_ms, object_id, ApiError, ApiResult, Auth, Body, Ok};
use crate::AppState;

const MAX_PRESETS: i64 = 10;

/// `PresetSchema` (without `_id` when adding); `partial` for edits, where
/// `config` and `settingGroups` may be left out.
fn check(p: &Value, partial: bool) -> Result<(), ApiError> {
    let Some(o) = p.as_object() else { return Err(ApiError::validation(vec!["Expected object".into()])) };
    let mut errors = vec![];
    for k in o.keys() {
        if !["_id", "name", "settingGroups", "config"].contains(&k.as_str()) || (k == "_id" && !partial) {
            errors.push(format!("Unrecognized key(s) in object: '{k}'"));
        }
    }
    if partial && !o.get("_id").and_then(Value::as_str).is_some_and(crate::validate::is_token) {
        errors.push("\"_id\" Required".into());
    }
    match o.get("name").and_then(Value::as_str) {
        Some(n) => {
            if let Err(e) = crate::validate::name_with_separators(n, 16) {
                errors.push(format!("\"name\" {e}"));
            }
        }
        None => errors.push("\"name\" Required".into()),
    }
    match o.get("settingGroups") {
        None | Some(Value::Null) => {}
        Some(Value::Array(groups)) => {
            let names: Vec<&str> = groups.iter().filter_map(Value::as_str).collect();
            if names.len() != groups.len() || names.is_empty() {
                errors.push("\"settingGroups\" Invalid".into());
            } else if names.iter().enumerate().any(|(i, n)| names[..i].contains(n)) {
                errors.push("\"settingGroups\" No duplicates allowed.".into());
            }
        }
        Some(_) => errors.push("\"settingGroups\" Expected array".into()),
    }
    match o.get("config") {
        Some(Value::Object(_)) => {}
        None if partial => {}
        _ => errors.push("\"config\" Required".into()),
    }
    if errors.is_empty() { Result::Ok(()) } else { Err(ApiError::validation(errors)) }
}

/// `GET /presets`.
pub async fn get(State(state): State<Arc<AppState>>, auth: Auth) -> ApiResult {
    let conn = state.db.conn();
    let mut stmt = conn.prepare("SELECT id, doc FROM presets WHERE uid = ?1 ORDER BY rowid")?;
    let presets: Vec<Value> = stmt
        .query_map(params![auth.uid], |r| Result::Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .filter_map(|r| r.ok())
        .map(|(id, doc)| {
            let mut p = crate::db::parse(doc);
            p["_id"] = json!(id);
            p
        })
        .collect();
    Result::Ok(Ok("Presets retrieved", Value::Array(presets)))
}

/// `POST /presets`.
pub async fn add(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    check(&body, false)?;
    let conn = state.db.conn();
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM presets WHERE uid = ?1", params![auth.uid], |r| r.get(0))?;
    if count >= MAX_PRESETS {
        return Err(ApiError::new(409, "Too many presets"));
    }
    let id = object_id(now_ms());
    conn.execute("INSERT INTO presets (id, uid, doc) VALUES (?1, ?2, ?3)", params![id, auth.uid, body.to_string()])?;
    Result::Ok(Ok("Preset created", json!({ "presetId": id })))
}

/// `PATCH /presets`: sets the given fields; an empty `config` is ignored.
pub async fn edit(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    check(&body, true)?;
    let id = body["_id"].as_str().unwrap_or_default().to_string();
    let conn = state.db.conn();
    let doc: Option<String> =
        conn.query_row("SELECT doc FROM presets WHERE id = ?1 AND uid = ?2", params![id, auth.uid], |r| r.get(0)).optional()?;
    if let Some(doc) = doc {
        let mut preset = crate::db::parse(doc);
        let mut update: Map<String, Value> = body.as_object().cloned().unwrap_or_default();
        update.remove("_id");
        if update.get("config").and_then(Value::as_object).is_none_or(Map::is_empty) {
            update.remove("config");
        }
        for (k, v) in update {
            preset[k] = v;
        }
        conn.execute("UPDATE presets SET doc = ?3 WHERE id = ?1 AND uid = ?2", params![id, auth.uid, preset.to_string()])?;
    }
    Result::Ok(Ok("Preset updated", Value::Null))
}

/// `DELETE /presets/:presetId`.
pub async fn remove(State(state): State<Arc<AppState>>, auth: Auth, Path(id): Path<String>) -> ApiResult {
    check_id("presetId", &id)?;
    let n = state.db.conn().execute("DELETE FROM presets WHERE id = ?1 AND uid = ?2", params![id, auth.uid])?;
    if n == 0 {
        return Err(ApiError::new(404, "Preset not found"));
    }
    Result::Ok(Ok("Preset deleted", Value::Null))
}
