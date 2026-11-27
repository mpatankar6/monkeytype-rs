//! `/users/customThemes`: `getCustomThemes`, `addCustomTheme`,
//! `removeCustomTheme` and `editCustomTheme`.

use std::sync::Arc;

use axum::extract::State;
use serde_json::{json, Value};

use crate::api::{now_ms, object_id, ApiError, ApiResult, Auth, Body, Ok};
use crate::AppState;

/// `customThemes.19` must not exist to add one.
const MAX_THEMES: usize = 20;

fn load(state: &AppState, uid: &str) -> Result<Value, ApiError> {
    crate::db::user_by_uid(&state.db.conn(), uid)?.map(|r| r.doc).ok_or_else(|| ApiError::new(404, "User not found"))
}

/// `ColorHexValueSchema`: `/^#([\da-f]{3}){1,2}$/i`.
fn is_hex_color(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| (h.len() == 3 || h.len() == 6) && h.chars().all(|c| c.is_ascii_hexdigit()))
}

/// `CustomThemeNameSchema` and `CustomThemeColorsSchema`, at `prefix`.
fn check_theme(theme: &Value, prefix: &str, errors: &mut Vec<String>) {
    let Some(o) = theme.as_object() else {
        errors.push(format!("\"{}\" Expected object", prefix.trim_end_matches('.')));
        return;
    };
    for k in o.keys() {
        if k != "name" && k != "colors" {
            errors.push(format!("Unrecognized key(s) in object: '{k}'"));
        }
    }
    match o.get("name").and_then(Value::as_str) {
        Some(n) => {
            if let Err(e) = crate::validate::name_with_separators(n, 16) {
                errors.push(format!("\"{prefix}name\" {e}"));
            }
        }
        None => errors.push(format!("\"{prefix}name\" Required")),
    }
    match o.get("colors").and_then(Value::as_array) {
        Some(c) if c.len() == 10 => {
            for (i, v) in c.iter().enumerate() {
                if !v.as_str().is_some_and(is_hex_color) {
                    errors.push(format!("\"{prefix}colors.{i}\" Invalid"));
                }
            }
        }
        Some(_) => errors.push(format!("\"{prefix}colors\" Array must contain exactly 10 element(s)")),
        None => errors.push(format!("\"{prefix}colors\" Required")),
    }
}

fn theme_id(body: &Value, errors: &mut Vec<String>) -> String {
    let id = body["themeId"].as_str().unwrap_or_default().to_string();
    if !crate::validate::is_token(&id) {
        errors.push("\"themeId\" Invalid".into());
    }
    id
}

fn unknown_keys(body: &Value, allowed: &[&str], errors: &mut Vec<String>) {
    if let Some(o) = body.as_object() {
        for k in o.keys().filter(|k| !allowed.contains(&k.as_str())) {
            errors.push(format!("Unrecognized key(s) in object: '{k}'"));
        }
    }
}

fn done(errors: Vec<String>) -> Result<(), ApiError> {
    if errors.is_empty() { Result::Ok(()) } else { Err(ApiError::validation(errors)) }
}

/// `GET /users/customThemes`.
pub async fn get(State(state): State<Arc<AppState>>, auth: Auth) -> ApiResult {
    let user = load(&state, &auth.uid)?;
    Result::Ok(Ok("Custom themes retrieved", user["customThemes"].as_array().cloned().map(Value::Array).unwrap_or(json!([]))))
}

/// `POST /users/customThemes`: `{_id, name}` of the new theme.
pub async fn add(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    let mut errors = vec![];
    check_theme(&body, "", &mut errors);
    done(errors)?;
    let mut user = load(&state, &auth.uid)?;
    if !user["customThemes"].is_array() {
        user["customThemes"] = json!([]);
    }
    let themes = user["customThemes"].as_array_mut().expect("array");
    if themes.len() >= MAX_THEMES {
        return Err(ApiError::new(409, "Maximum number of custom themes reached"));
    }
    let id = object_id(now_ms());
    themes.push(json!({ "_id": id, "name": body["name"], "colors": body["colors"] }));
    crate::db::save_user_doc(&state.db.conn(), &auth.uid, &user)?;
    Result::Ok(Ok("Custom theme added", json!({ "_id": id, "name": body["name"] })))
}

/// `DELETE /users/customThemes` with `{themeId}`.
pub async fn remove(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    let mut errors = vec![];
    unknown_keys(&body, &["themeId"], &mut errors);
    let id = theme_id(&body, &mut errors);
    done(errors)?;
    let mut user = load(&state, &auth.uid)?;
    let themes = user["customThemes"].as_array_mut();
    let Some(i) = themes.as_ref().and_then(|t| t.iter().position(|t| t["_id"] == id.as_str())) else {
        return Err(ApiError::new(404, "Custom theme not found"));
    };
    themes.expect("found").remove(i);
    crate::db::save_user_doc(&state.db.conn(), &auth.uid, &user)?;
    Result::Ok(Ok("Custom theme removed", Value::Null))
}

/// `PATCH /users/customThemes` with `{themeId, theme: {name, colors}}`.
pub async fn edit(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    let mut errors = vec![];
    unknown_keys(&body, &["themeId", "theme"], &mut errors);
    let id = theme_id(&body, &mut errors);
    check_theme(&body["theme"], "theme.", &mut errors);
    done(errors)?;
    let mut user = load(&state, &auth.uid)?;
    let Some(theme) = user["customThemes"].as_array_mut().and_then(|t| t.iter_mut().find(|t| t["_id"] == id.as_str())) else {
        return Err(ApiError::new(404, "Custom theme not found"));
    };
    theme["name"] = body["theme"]["name"].clone();
    theme["colors"] = body["theme"]["colors"].clone();
    crate::db::save_user_doc(&state.db.conn(), &auth.uid, &user)?;
    Result::Ok(Ok("Custom theme updated", Value::Null))
}
