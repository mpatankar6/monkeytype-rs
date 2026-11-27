//! The account settings endpoints of `controllers/user.ts`: name, email and
//! password changes, the streak hour offset, leaderboard opt out, resetting
//! personal bests or the whole account, deleting it and revoking tokens.

use std::sync::Arc;

use axum::extract::State;
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::{now_ms, ApiError, ApiResult, Auth, Body, FreshAuth, Ok};
use crate::AppState;

const DAY_MS: f64 = 86_400_000.0;

fn load(conn: &Connection, uid: &str, stack: &str) -> Result<Value, ApiError> {
    crate::db::user_by_uid(conn, uid)?.map(|r| r.doc).ok_or_else(|| ApiError::new(404, format!("User not found\nStack: {stack}")))
}

fn empty_pbs() -> Value {
    json!({ "time": {}, "words": {}, "quote": {}, "zen": {}, "custom": {} })
}

/// `purgeUserFromDailyLeaderboards` and `purgeUserFromXpLeaderboards`.
fn purge_daily(conn: &Connection, uid: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM daily_leaderboards WHERE uid = ?1", params![uid]).map(|_| ())
}

fn purge_weekly_xp(conn: &Connection, uid: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM weekly_xp_leaderboards WHERE uid = ?1", params![uid]).map(|_| ())
}

/// `DELETE /users`: `deleteUserAccount`. Sessions, results, configs,
/// presets and Ape keys go with the user row; connections have two uids,
/// so they are deleted explicitly.
pub async fn delete(State(state): State<Arc<AppState>>, FreshAuth(auth): FreshAuth) -> ApiResult {
    let conn = state.db.conn();
    conn.execute("DELETE FROM users WHERE uid = ?1", params![auth.uid])?;
    purge_daily(&conn, &auth.uid)?;
    purge_weekly_xp(&conn, &auth.uid)?;
    crate::connections::delete_by_uid(&conn, &auth.uid)?;
    Result::Ok(Ok("User deleted", Value::Null))
}

/// `PATCH /users/reset`: `resetUser`.
pub async fn reset(State(state): State<Arc<AppState>>, FreshAuth(auth): FreshAuth) -> ApiResult {
    let conn = state.db.conn();
    let mut user = load(&conn, &auth.uid, "reset user")?;
    if user["banned"] == true {
        return Err(ApiError::new(403, "Banned users cannot reset their account"));
    }
    let reset = json!({
        "personalBests": empty_pbs(),
        "lbPersonalBests": { "time": {} },
        "completedTests": 0,
        "startedTests": 0,
        "timeTyping": 0,
        "lbMemory": {},
        "bananas": 0,
        "profileDetails": { "bio": "", "keyboard": "", "socialProfiles": {} },
        "favoriteQuotes": {},
        "customThemes": [],
        "tags": [],
        "xp": 0,
        "streak": { "length": 0, "lastResultTimestamp": 0, "maxLength": 0 },
        "testActivity": {},
    });
    if let (Some(o), Some(r)) = (user.as_object_mut(), reset.as_object()) {
        for (k, v) in r {
            o.insert(k.clone(), v.clone());
        }
        for k in ["discordAvatar", "discordId", "lbOptOut", "inbox"] {
            o.remove(k);
        }
    }
    crate::db::save_user_doc(&conn, &auth.uid, &user)?;
    for table in ["ape_keys", "presets", "results", "configs"] {
        conn.execute(&format!("DELETE FROM {table} WHERE uid = ?1"), params![auth.uid])?;
    }
    purge_daily(&conn, &auth.uid)?;
    purge_weekly_xp(&conn, &auth.uid)?;
    Result::Ok(Ok("User reset", Value::Null))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NameBody {
    name: String,
}

/// `PATCH /users/name`: `updateName`.
pub async fn update_name(State(state): State<Arc<AppState>>, FreshAuth(auth): FreshAuth, Body(body): Body<NameBody>) -> ApiResult {
    if let Err(e) = crate::validate::user_name(&body.name) {
        return Err(ApiError::validation(vec![format!("\"name\" {e}")]));
    }
    let conn = state.db.conn();
    let mut user = load(&conn, &auth.uid, "update name")?;
    if user["banned"] == true {
        return Err(ApiError::new(403, "Banned users cannot change their name"));
    }
    let last_change = user["lastNameChange"].as_f64().unwrap_or(0.0);
    if user["needsToChangeName"] != true && now_ms() - last_change < DAY_MS * 30.0 {
        return Err(ApiError::new(409, "You can change your name once every 30 days"));
    }
    let previous = user["name"].as_str().unwrap_or_default().to_string();
    if body.name == previous {
        return Err(ApiError::new(400, "New name is the same as the old name"));
    }
    if body.name.to_lowercase() != previous.to_lowercase() && crate::db::name_taken(&conn, &body.name, Some(&auth.uid))? {
        return Err(ApiError::new(409, "Username already taken"));
    }
    user["name"] = json!(body.name);
    user["lastNameChange"] = json!(now_ms() as i64);
    if let Some(o) = user.as_object_mut() {
        o.remove("needsToChangeName");
        let history = o.entry("nameHistory").or_insert(json!([]));
        if let Some(h) = history.as_array_mut() {
            h.push(json!(previous));
        }
    }
    conn.execute("UPDATE users SET name = ?2, doc = ?3 WHERE uid = ?1", params![auth.uid, body.name, user.to_string()])?;
    crate::connections::update_name(&conn, &auth.uid, &body.name)?;
    Result::Ok(Ok("User's name updated", Value::Null))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EmailBody {
    new_email: String,
    previous_email: String,
}

/// `PATCH /users/email`: `updateEmail`.
pub async fn update_email(State(state): State<Arc<AppState>>, FreshAuth(auth): FreshAuth, Body(body): Body<EmailBody>) -> ApiResult {
    let mut errors = vec![];
    for (k, v) in [("newEmail", &body.new_email), ("previousEmail", &body.previous_email)] {
        if !crate::validate::email(v) {
            errors.push(format!("\"{k}\" Invalid email"));
        }
    }
    if !errors.is_empty() {
        return Err(ApiError::validation(errors));
    }
    let email = body.new_email.to_lowercase();
    let conn = state.db.conn();
    if crate::db::user_by_email(&conn, &email)?.is_some_and(|u| u.uid != auth.uid) {
        return Err(ApiError::new(409, "The email address is already in use by another account"));
    }
    let mut user = load(&conn, &auth.uid, "update email")?;
    user["email"] = json!(email);
    conn.execute("UPDATE users SET email = ?2, doc = ?3 WHERE uid = ?1", params![auth.uid, email, user.to_string()])?;
    Result::Ok(Ok("Email updated", Value::Null))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PasswordBody {
    new_password: String,
}

/// `PATCH /users/password`: `updatePassword`. Like Firebase, a new password
/// ends every session.
pub async fn update_password(State(state): State<Arc<AppState>>, FreshAuth(auth): FreshAuth, Body(body): Body<PasswordBody>) -> ApiResult {
    if body.new_password.encode_utf16().count() < 6 {
        return Err(ApiError::validation(vec!["\"newPassword\" String must contain at least 6 character(s)".into()]));
    }
    let hash = crate::auth::hash_password(&body.new_password)?;
    let conn = state.db.conn();
    conn.execute("UPDATE users SET password_hash = ?2 WHERE uid = ?1", params![auth.uid, hash])?;
    conn.execute("DELETE FROM sessions WHERE uid = ?1", params![auth.uid])?;
    Result::Ok(Ok("Password updated", Value::Null))
}

/// `DELETE /users/personalBests`: `clearPb`.
pub async fn clear_pbs(State(state): State<Arc<AppState>>, FreshAuth(auth): FreshAuth) -> ApiResult {
    let conn = state.db.conn();
    let mut user = load(&conn, &auth.uid, "clear pb")?;
    user["personalBests"] = empty_pbs();
    user["lbPersonalBests"] = json!({ "time": {} });
    crate::db::save_user_doc(&conn, &auth.uid, &user)?;
    purge_daily(&conn, &auth.uid)?;
    Result::Ok(Ok("User's PB cleared", Value::Null))
}

/// `POST /users/optOutOfLeaderboards`.
pub async fn opt_out_of_leaderboards(State(state): State<Arc<AppState>>, FreshAuth(auth): FreshAuth) -> ApiResult {
    let conn = state.db.conn();
    let mut user = load(&conn, &auth.uid, "opt out of leaderboards")?;
    user["lbOptOut"] = json!(true);
    user["lbPersonalBests"] = json!({ "time": {} });
    crate::db::save_user_doc(&conn, &auth.uid, &user)?;
    purge_daily(&conn, &auth.uid)?;
    purge_weekly_xp(&conn, &auth.uid)?;
    Result::Ok(Ok("User opted out of leaderboards", Value::Null))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct StreakOffsetBody {
    hour_offset: f64,
}

/// `POST /users/setStreakHourOffset`.
pub async fn set_streak_hour_offset(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<StreakOffsetBody>) -> ApiResult {
    // StreakHourOffsetSchema: z.number().min(-11).max(12).step(0.5)
    let h = body.hour_offset;
    let mut errors = vec![];
    if h < -11.0 {
        errors.push("\"hourOffset\" Number must be greater than or equal to -11".to_string());
    }
    if h > 12.0 {
        errors.push("\"hourOffset\" Number must be less than or equal to 12".to_string());
    }
    if (h * 2.0).fract() != 0.0 {
        errors.push("\"hourOffset\" Number must be a multiple of 0.5".to_string());
    }
    if !errors.is_empty() {
        return Err(ApiError::validation(errors));
    }
    let conn = state.db.conn();
    let mut user = load(&conn, &auth.uid, "update user profile")?;
    if user["streak"]["hourOffset"].is_number() {
        return Err(ApiError::new(403, "Streak hour offset already set"));
    }
    if !user["streak"].is_object() {
        user["streak"] = json!({});
    }
    user["streak"]["hourOffset"] = engine::js::json_number(h);
    user["streak"]["lastResultTimestamp"] = json!(now_ms() as i64);
    crate::db::save_user_doc(&conn, &auth.uid, &user)?;
    Result::Ok(Ok("Streak hour offset set", Value::Null))
}

/// `POST /users/revokeAllTokens`: every session ends.
pub async fn revoke_all_tokens(State(state): State<Arc<AppState>>, FreshAuth(auth): FreshAuth) -> ApiResult {
    state.db.conn().execute("DELETE FROM sessions WHERE uid = ?1", params![auth.uid])?;
    Result::Ok(Ok("All tokens revoked", Value::Null))
}

/// `GET /users/discord/oauth`: Discord integration is switched off here
/// (`users.discordIntegration.enabled`).
pub async fn discord_oauth(_auth: Auth) -> ApiResult {
    Err(ApiError::new(503, "Discord integration is not available at this time"))
}
