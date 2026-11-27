//! `/users` and `/configs`: ports of `getUser`, `checkName`,
//! `getPersonalBests` and the config controller.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::api::{ApiError, ApiResult, Auth, Body, Ok, Q};
use crate::AppState;

fn load_user(state: &AppState, uid: &str) -> Result<Value, ApiError> {
    crate::db::user_by_uid(&state.db.conn(), uid)?.map(|r| r.doc).ok_or_else(|| {
        ApiError::new(404, "User not found in the database or the auth system. Please sign up again.")
    })
}

/// `generateCurrentTestActivity`: this year's days, padded with enough of
/// last year to fill 372 days.
pub fn current_test_activity(activity: &Value, now: f64) -> Value {
    let (this_year, _) = crate::results_year(now);
    let last_year = this_year - 1;
    let this = activity[this_year.to_string()].as_array().cloned();
    let last = activity[last_year.to_string()].as_array().cloned();
    if this.is_none() && last.is_none() {
        return Value::Null;
    }
    let this = this.unwrap_or_default();
    let mut last = last.unwrap_or_default();
    let days_in_last = if (last_year % 4 == 0 && last_year % 100 != 0) || last_year % 400 == 0 { 366 } else { 365 };
    if last.len() < days_in_last {
        last.resize(days_in_last, Value::Null);
    }
    let keep = 372usize.saturating_sub(this.len()).min(last.len());
    let mut days: Vec<Value> = last[last.len() - keep..].to_vec();
    days.extend(this.iter().cloned());
    // the last day: start of this year plus this year's length - 1 days
    let start_of_year = crate::start_of_year_ms(this_year);
    let last_day = start_of_year + (this.len() as f64 - 1.0) * 86_400_000.0;
    json!({ "testsByDays": days, "lastDay": last_day as i64 })
}

/// `GET /users`: `getUser`.
pub async fn get(State(state): State<Arc<AppState>>, auth: Auth) -> ApiResult {
    let mut user = load_user(&state, &auth.uid)?;
    let now = crate::api::now_ms();
    if !user["personalBests"].is_object() {
        user["personalBests"] = json!({ "time": {}, "words": {}, "quote": {}, "zen": {}, "custom": {} });
    }
    let test_activity = current_test_activity(&user["testActivity"], now);
    let inbox_unread_size = if crate::inbox::inbox_config(&state.configuration).0 {
        user["inbox"].as_array().map_or(0, |i| i.iter().filter(|m| m["read"].as_bool() != Some(true)).count())
    } else {
        0
    };
    if let Some(o) = user.as_object_mut() {
        // getRelevantUserInfo
        for k in ["bananas", "lbPersonalBests", "inbox", "nameHistory", "lastNameChange", "_id", "lastReultHashes", "note", "ips", "testActivity", "suspicious"] {
            o.remove(k);
        }
        o.entry("resultFilterPresets").or_insert(json!([]));
        o.entry("tags").or_insert(json!([]));
        o.entry("customThemes").or_insert(json!([]));
        o.insert("isPremium".into(), json!(false));
        o.insert("allTimeLbs".into(), crate::leaderboards::all_time_lbs(&state.db.conn(), &auth.uid)?);
        if !test_activity.is_null() {
            o.insert("testActivity".into(), test_activity);
        }
        o.insert("inboxUnreadSize".into(), json!(inbox_unread_size));
    }
    Result::Ok(Ok("User data retrieved", user))
}

/// `GET /users/checkName/:name`.
pub async fn check_name(State(state): State<Arc<AppState>>, auth: Option<Auth>, Path(name): Path<String>) -> ApiResult {
    if let Err(e) = crate::validate::user_name(&name) {
        return Err(ApiError::validation(vec![format!("\"name\" {e}")]));
    }
    let taken = crate::db::name_taken(&state.db.conn(), &name, auth.as_ref().map(|a| a.uid.as_str()))?;
    Result::Ok(Ok("Check username", json!({ "available": !taken })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PbQuery {
    mode: String,
    mode2: String,
}

/// `GET /users/personalBests?mode=&mode2=`.
pub async fn personal_bests(State(state): State<Arc<AppState>>, auth: crate::api::ApeAuth, Query(q): Query<PbQuery>) -> ApiResult {
    let user = load_user(&state, &auth.uid)?;
    let data = user["personalBests"][&q.mode][&q.mode2].clone();
    Result::Ok(Ok("Personal bests retrieved", if data.is_null() { json!({}) } else { data }))
}

/// `GET /configs`.
pub async fn get_config(State(state): State<Arc<AppState>>, auth: Auth) -> ApiResult {
    let config: Option<String> =
        state.db.conn().query_row("SELECT config FROM configs WHERE uid = ?1", params![auth.uid], |r| r.get(0)).optional()?;
    Result::Ok(Ok("Configuration retrieved", config.map(crate::db::parse).unwrap_or(Value::Null)))
}

/// `PATCH /configs`: merges the given keys into the saved config.
pub async fn save_config(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    let Value::Object(changes) = body else {
        return Err(ApiError::validation(vec!["Expected object".into()]));
    };
    let conn = state.db.conn();
    let current: Option<String> = conn.query_row("SELECT config FROM configs WHERE uid = ?1", params![auth.uid], |r| r.get(0)).optional()?;
    let mut config = current.map(crate::db::parse).filter(Value::is_object).unwrap_or(json!({}));
    for (k, v) in changes {
        config[k] = v;
    }
    conn.execute(
        "INSERT INTO configs (uid, config) VALUES (?1, ?2) ON CONFLICT(uid) DO UPDATE SET config = excluded.config",
        params![auth.uid, config.to_string()],
    )?;
    Result::Ok(Ok("Config updated", Value::Null))
}

/// `DELETE /configs`.
pub async fn delete_config(State(state): State<Arc<AppState>>, auth: Auth) -> ApiResult {
    state.db.conn().execute("DELETE FROM configs WHERE uid = ?1", params![auth.uid])?;
    Result::Ok(Ok("Config deleted", Value::Null))
}

fn profiles_enabled(state: &AppState) -> Result<(), ApiError> {
    if state.configuration["users"]["profiles"]["enabled"].as_bool() != Some(true) {
        return Err(ApiError::new(503, "Profiles are not available at this time"));
    }
    Result::Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProfileQuery {
    /// `?isUid` (empty) or `?isUid=true`.
    is_uid: Option<String>,
}

/// `GET /users/:uidOrName/profile`.
pub async fn get_profile(State(state): State<Arc<AppState>>, Path(uid_or_name): Path<String>, Q(q): Q<ProfileQuery>) -> ApiResult {
    profiles_enabled(&state)?;
    let is_uid = match q.is_uid.as_deref() {
        None | Some("false") => false,
        Some("") | Some("true") => true,
        Some(_) => return Err(ApiError::validation(vec!["\"isUid\" Invalid input".into()])),
    };
    let conn = state.db.conn();
    let row = if is_uid { crate::db::user_by_uid(&conn, &uid_or_name)? } else { crate::db::user_by_name(&conn, &uid_or_name)? };
    let Some(row) = row else { return Err(ApiError::new(404, "User not found")) };
    let user = row.doc;
    let valid = |mode: &str, keys: &[&str]| {
        let mut m = Map::new();
        for k in keys {
            let v = &user["personalBests"][mode][*k];
            if !v.is_null() {
                m.insert((*k).into(), v.clone());
            }
        }
        Value::Object(m)
    };
    let mut typing_stats = Map::new();
    for k in ["completedTests", "startedTests", "timeTyping"] {
        if !user[k].is_null() {
            typing_stats.insert(k.into(), user[k].clone());
        }
    }
    let mut profile = Map::new();
    for k in ["name", "banned", "addedAt", "discordId", "discordAvatar", "xp", "lbOptOut"] {
        if !user[k].is_null() {
            profile.insert(k.into(), user[k].clone());
        }
    }
    profile.insert("typingStats".into(), Value::Object(typing_stats));
    profile.insert(
        "personalBests".into(),
        json!({ "time": valid("time", &["15", "30", "60", "120"]), "words": valid("words", &["10", "25", "50", "100"]) }),
    );
    profile.insert("streak".into(), json!(user["streak"]["length"].as_i64().unwrap_or(0)));
    profile.insert("maxStreak".into(), json!(user["streak"]["maxLength"].as_i64().unwrap_or(0)));
    profile.insert("isPremium".into(), json!(false));
    if user["banned"].as_bool() == Some(true) {
        return Result::Ok(Ok("Profile retrived: banned user", Value::Object(profile)));
    }
    if !user["inventory"].is_null() {
        profile.insert("inventory".into(), user["inventory"].clone());
    }
    if !user["profileDetails"].is_null() {
        profile.insert("details".into(), user["profileDetails"].clone());
    }
    profile.insert("allTimeLbs".into(), crate::leaderboards::all_time_lbs(&conn, &row.uid)?);
    profile.insert("uid".into(), json!(row.uid));
    if user["profileDetails"]["showActivityOnPublicProfile"].as_bool() == Some(true) {
        let activity = current_test_activity(&user["testActivity"], crate::api::now_ms());
        if !activity.is_null() {
            profile.insert("testActivity".into(), activity);
        }
    }
    Result::Ok(Ok("Profile retrieved", Value::Object(profile)))
}

/// `sanitizeString`.
fn sanitize(s: &str) -> String {
    use std::sync::LazyLock;
    static MARKS: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"[\u{0300}-\u{036F}]").unwrap());
    static NEWLINES: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\n{3,}").unwrap());
    static SPACES: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"[^\S\r\n]{3,}").unwrap());
    if s.is_empty() {
        return String::new();
    }
    let s = MARKS.replace_all(s, "");
    let s = NEWLINES.replace_all(s.trim(), "\n\n");
    SPACES.replace_all(&s, "  ").into_owned()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SocialProfiles {
    twitter: Option<String>,
    github: Option<String>,
    website: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UpdateProfile {
    bio: Option<String>,
    keyboard: Option<String>,
    social_profiles: Option<SocialProfiles>,
    show_activity_on_public_profile: Option<bool>,
    selected_badge_id: Option<i64>,
}

impl UpdateProfile {
    /// `UpdateUserProfileRequestSchema` (the profanity filter is not ported).
    fn check(&self) -> Result<(), ApiError> {
        let mut errors = vec![];
        let max = |field: &str, v: &Option<String>, n: usize, errors: &mut Vec<String>| {
            if v.as_ref().is_some_and(|v| v.encode_utf16().count() > n) {
                errors.push(format!("\"{field}\" String must contain at most {n} character(s)"));
            }
        };
        max("bio", &self.bio, 250, &mut errors);
        max("keyboard", &self.keyboard, 75, &mut errors);
        if let Some(sp) = &self.social_profiles {
            for (field, v, n) in [("twitter", &sp.twitter, 15), ("github", &sp.github, 39)] {
                if let Some(v) = v.as_deref().filter(|v| !v.is_empty()) {
                    if let Err(e) = crate::validate::slug(v) {
                        errors.push(format!("\"socialProfiles.{field}\" {e}"));
                    }
                    max(&format!("socialProfiles.{field}"), &Some(v.to_string()), n, &mut errors);
                }
            }
            if let Some(w) = sp.website.as_deref().filter(|w| !w.is_empty()) {
                if !w.starts_with("https://") || w.len() <= "https://".len() || w.contains(char::is_whitespace) {
                    errors.push("\"socialProfiles.website\" Invalid url".into());
                }
                max("socialProfiles.website", &Some(w.to_string()), 200, &mut errors);
            }
        }
        if self.selected_badge_id.is_some_and(|b| b < -1) {
            errors.push("\"selectedBadgeId\" Invalid input".into());
        }
        if errors.is_empty() { Result::Ok(()) } else { Err(ApiError::validation(errors)) }
    }
}

/// `PATCH /users/profile`.
pub async fn update_profile(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<UpdateProfile>) -> ApiResult {
    profiles_enabled(&state)?;
    body.check()?;
    let mut user = load_user(&state, &auth.uid)?;
    if user["banned"].as_bool() == Some(true) {
        return Err(ApiError::new(403, "Banned users cannot update their profile"));
    }
    if let Some(badges) = user["inventory"]["badges"].as_array_mut() {
        for b in badges {
            if b["id"].as_i64().is_some() && b["id"].as_i64() == body.selected_badge_id {
                b["selected"] = json!(true);
            } else if let Some(o) = b.as_object_mut() {
                o.remove("selected");
            }
        }
    }
    let mut updates = Map::new();
    if let Some(b) = &body.bio {
        updates.insert("bio".into(), json!(sanitize(b)));
    }
    if let Some(k) = &body.keyboard {
        updates.insert("keyboard".into(), json!(sanitize(k)));
    }
    let mut social = Map::new();
    if let Some(sp) = &body.social_profiles {
        for (k, v) in [("twitter", &sp.twitter), ("github", &sp.github), ("website", &sp.website)] {
            if let Some(v) = v {
                social.insert(k.into(), json!(sanitize(v)));
            }
        }
    }
    // the response always has socialProfiles; the update skips it when empty
    let mut response = updates.clone();
    response.insert("socialProfiles".into(), Value::Object(social.clone()));
    if let Some(s) = body.show_activity_on_public_profile {
        updates.insert("showActivityOnPublicProfile".into(), json!(s));
        response.insert("showActivityOnPublicProfile".into(), json!(s));
    }
    if !user["profileDetails"].is_object() {
        user["profileDetails"] = json!({});
    }
    for (k, v) in updates {
        user["profileDetails"][k] = v;
    }
    for (k, v) in social {
        if !user["profileDetails"]["socialProfiles"].is_object() {
            user["profileDetails"]["socialProfiles"] = json!({});
        }
        user["profileDetails"]["socialProfiles"][k] = v;
    }
    crate::db::save_user_doc(&state.db.conn(), &auth.uid, &user)?;
    Result::Ok(Ok("Profile updated", Value::Object(response)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LbMemory {
    mode: String,
    mode2: String,
    language: String,
    rank: i64,
}

/// `PATCH /users/leaderboardMemory`.
pub async fn update_lb_memory(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<LbMemory>) -> ApiResult {
    if body.rank < 0 {
        return Err(ApiError::validation(vec!["\"rank\" Number must be greater than or equal to 0".into()]));
    }
    let mut user = load_user(&state, &auth.uid)?;
    if !user["lbMemory"].is_object() {
        user["lbMemory"] = json!({});
    }
    if !user["lbMemory"][&body.mode].is_object() {
        user["lbMemory"][&body.mode] = json!({});
    }
    if !user["lbMemory"][&body.mode][&body.mode2].is_object() {
        user["lbMemory"][&body.mode][&body.mode2] = json!({});
    }
    user["lbMemory"][&body.mode][&body.mode2][&body.language] = json!(body.rank);
    crate::db::save_user_doc(&state.db.conn(), &auth.uid, &user)?;
    Result::Ok(Ok("Leaderboard memory updated", Value::Null))
}
