//! `/ape-keys`: port of `controllers/ape-key.ts`, `dal/ape-keys.ts` and
//! `authenticateWithApeKey`. Keys are hashed with argon2 (upstream: bcrypt).

use std::sync::Arc;

use axum::extract::{Path, State};
use base64::Engine;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Map, Value};

use crate::api::{check_id, now_ms, object_id, ApiError, ApiResult, Auth, Body, Ok};
use crate::AppState;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// `requireConfiguration: apeKeys.endpointsEnabled`.
fn enabled(state: &AppState) -> Result<(), ApiError> {
    if state.configuration["apeKeys"]["endpointsEnabled"].as_bool() != Some(true) {
        return Err(ApiError::new(503, "ApeKeys are currently disabled."));
    }
    Result::Ok(())
}

/// `ApeKeyNameSchema`: a slug of at most 20 characters.
fn check_name(name: &Value, required: bool, errors: &mut Vec<String>) {
    match name {
        Value::Null if !required => {}
        Value::String(n) => {
            if let Err(e) = crate::validate::slug(n) {
                errors.push(format!("\"name\" {e}"));
            } else if n.encode_utf16().count() > 20 {
                errors.push("\"name\" String must contain at most 20 character(s)".into());
            }
        }
        Value::Null => errors.push("\"name\" Required".into()),
        _ => errors.push("\"name\" Expected string".into()),
    }
}

fn check_body(body: &Value, partial: bool) -> Result<Map<String, Value>, ApiError> {
    let Some(o) = body.as_object() else { return Err(ApiError::validation(vec!["Expected object".into()])) };
    let mut errors = vec![];
    for k in o.keys() {
        if k != "name" && k != "enabled" {
            errors.push(format!("Unrecognized key(s) in object: '{k}'"));
        }
    }
    check_name(o.get("name").unwrap_or(&Value::Null), !partial, &mut errors);
    match o.get("enabled") {
        Some(Value::Bool(_)) => {}
        None if partial => {}
        None => errors.push("\"enabled\" Required".into()),
        Some(_) => errors.push("\"enabled\" Expected boolean".into()),
    }
    if errors.is_empty() { Result::Ok(o.clone()) } else { Err(ApiError::validation(errors)) }
}

/// `GET /ape-keys`: `{id: {name, enabled, createdOn, modifiedOn, lastUsedOn}}`.
pub async fn get(State(state): State<Arc<AppState>>, auth: Auth) -> ApiResult {
    enabled(&state)?;
    let conn = state.db.conn();
    let mut stmt = conn.prepare("SELECT id, doc FROM ape_keys WHERE uid = ?1 ORDER BY rowid")?;
    let keys: Map<String, Value> = stmt
        .query_map(params![auth.uid], |r| Result::Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .filter_map(|r| r.ok())
        .map(|(id, doc)| (id, crate::db::parse(doc)))
        .collect();
    Result::Ok(Ok("ApeKeys retrieved", Value::Object(keys)))
}

/// `POST /ape-keys`.
pub async fn add(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    enabled(&state)?;
    let o = check_body(&body, false)?;
    let cfg = &state.configuration["apeKeys"];
    let max = cfg["maxKeysPerUser"].as_i64().unwrap_or(0);
    let count: i64 = state.db.conn().query_row("SELECT COUNT(*) FROM ape_keys WHERE uid = ?1", params![auth.uid], |r| r.get(0))?;
    if count >= max {
        return Err(ApiError::new(409, "Maximum number of ApeKeys have been generated"));
    }
    let bytes = cfg["apeKeyBytes"].as_u64().unwrap_or(24) as usize;
    let mut raw = vec![0u8; bytes];
    getrandom::fill(&mut raw).expect("no system randomness");
    let api_key = B64.encode(&raw);
    let hash = crate::auth::hash_password(&api_key)?;
    let now = now_ms() as i64;
    let id = object_id(now as f64);
    let details = json!({
        "name": o["name"],
        "enabled": o["enabled"],
        "createdOn": now,
        "modifiedOn": now,
        "lastUsedOn": -1,
    });
    state.db.conn().execute(
        "INSERT INTO ape_keys (id, uid, hash, doc) VALUES (?1, ?2, ?3, ?4)",
        params![id, auth.uid, hash, details.to_string()],
    )?;
    Result::Ok(Ok(
        "ApeKey generated",
        json!({ "apeKey": B64.encode(format!("{id}.{api_key}")), "apeKeyId": id, "apeKeyDetails": details }),
    ))
}

/// `PATCH /ape-keys/:apeKeyId`.
pub async fn edit(State(state): State<Arc<AppState>>, auth: Auth, Path(id): Path<String>, Body(body): Body<Value>) -> ApiResult {
    enabled(&state)?;
    check_id("apeKeyId", &id)?;
    let o = check_body(&body, true)?;
    let conn = state.db.conn();
    let doc: Option<String> =
        conn.query_row("SELECT doc FROM ape_keys WHERE id = ?1 AND uid = ?2", params![id, auth.uid], |r| r.get(0)).optional()?;
    let Some(doc) = doc else { return Err(ApiError::new(404, "ApeKey not found")) };
    let mut key = crate::db::parse(doc);
    for (k, v) in o {
        key[k] = v;
    }
    key["modifiedOn"] = json!(now_ms() as i64);
    conn.execute("UPDATE ape_keys SET doc = ?3 WHERE id = ?1 AND uid = ?2", params![id, auth.uid, key.to_string()])?;
    Result::Ok(Ok("ApeKey updated", Value::Null))
}

/// `DELETE /ape-keys/:apeKeyId`.
pub async fn remove(State(state): State<Arc<AppState>>, auth: Auth, Path(id): Path<String>) -> ApiResult {
    enabled(&state)?;
    check_id("apeKeyId", &id)?;
    let n = state.db.conn().execute("DELETE FROM ape_keys WHERE id = ?1 AND uid = ?2", params![id, auth.uid])?;
    if n == 0 {
        return Err(ApiError::new(404, "ApeKey not found"));
    }
    Result::Ok(Ok("ApeKey deleted", Value::Null))
}

/// `authenticateWithApeKey`: the key's owner.
pub fn authenticate(state: &AppState, key: &str) -> Result<String, ApiError> {
    let malformed = || ApiError::new(472, "ApeKey is malformed");
    let decoded = B64.decode(key.trim_end_matches('=')).ok().and_then(|b| String::from_utf8(b).ok()).ok_or_else(malformed)?;
    let (id, secret) = decoded.split_once('.').unwrap_or((decoded.as_str(), ""));
    if id.is_empty() || secret.is_empty() {
        return Err(ApiError::new(400, "Malformed ApeKey"));
    }
    let row: Option<(String, String, String)> = state
        .db
        .conn()
        .query_row("SELECT uid, hash, doc FROM ape_keys WHERE id = ?1", params![id], |r| Result::Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let Some((uid, hash, doc)) = row else { return Err(ApiError::new(404, "ApeKey not found")) };
    let mut doc = crate::db::parse(doc);
    if doc["enabled"].as_bool() != Some(true) {
        return Err(ApiError::new(471, "ApeKey is inactive"));
    }
    if !crate::auth::verify_password(secret, &hash) {
        return Err(ApiError::new(470, "Invalid ApeKey"));
    }
    doc["lastUsedOn"] = json!(now_ms() as i64);
    state.db.conn().execute("UPDATE ape_keys SET doc = ?2 WHERE id = ?1", params![id, doc.to_string()])?;
    Result::Ok(uid)
}
