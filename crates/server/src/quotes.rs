//! `/quotes/rating`, `/quotes/report` and `/users/favoriteQuotes`: ports of
//! `controllers/quote.ts` (`getRating`, `submitRating`, `reportQuote`),
//! `dal/quote-ratings.ts` and the favorite quote parts of
//! `controllers/user.ts` and `dal/user.ts`. Upstream verifies a captcha on
//! reports; this server has none, so the (required) `captcha` field is not
//! checked. Approved submissions are written to the served quote files.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::State;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

use crate::api::{now_ms, ApiError, ApiResult, Auth, Body, Ok, Q};
use crate::validate::{type_name, unrecognized_keys};
use crate::AppState;

const REASONS: [&str; 5] = ["Grammatical error", "Duplicate quote", "Inappropriate content", "Low quality content", "Incorrect source"];

/// `LanguageSchema`: a language name.
fn valid_language(s: &str) -> bool {
    !s.is_empty() && s.len() <= 50 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// `QuoteIdSchema`: a non-negative integer, or a string of digits.
fn quote_id(v: Option<&Value>, key: &str, errors: &mut Vec<String>) -> Option<i64> {
    match v {
        None => {
            errors.push(format!("\"{key}\" Required"));
            None
        }
        Some(Value::Number(n)) => match n.as_i64() {
            Some(i) if i >= 0 => Some(i),
            _ => {
                errors.push(format!("\"{key}\" Invalid input"));
                None
            }
        },
        Some(Value::String(s)) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => s.parse().ok(),
        Some(_) => {
            errors.push(format!("\"{key}\" Invalid input"));
            None
        }
    }
}

fn language(v: Option<&Value>, key: &str, errors: &mut Vec<String>) -> Option<String> {
    match v {
        Some(Value::String(s)) if valid_language(s) => Some(s.clone()),
        Some(Value::String(s)) => {
            errors.push(format!("\"{key}\" Invalid enum value, received '{s}'"));
            None
        }
        None => {
            errors.push(format!("\"{key}\" Required"));
            None
        }
        Some(v) => {
            errors.push(format!("\"{key}\" Expected string, received {}", type_name(v)));
            None
        }
    }
}

fn object(body: &Value) -> Result<&serde_json::Map<String, Value>, ApiError> {
    body.as_object().ok_or_else(|| ApiError::validation(vec![format!("Expected object, received {}", type_name(body))]))
}

fn rating_doc(conn: &rusqlite::Connection, id: i64, language: &str) -> rusqlite::Result<Option<Value>> {
    conn.query_row(
        "SELECT ratings, total_rating, average FROM quote_ratings WHERE quote_id = ?1 AND language = ?2",
        params![id, language],
        |r| {
            Result::Ok(json!({
                "_id": format!("{language}-{id}"),
                "language": language,
                "quoteId": id,
                "ratings": r.get::<_, i64>(0)?,
                "totalRating": r.get::<_, f64>(1)?,
                "average": r.get::<_, f64>(2)?,
            }))
        },
    )
    .optional()
}

/// `GET /quotes/rating?quoteId&language`.
pub async fn get_rating(State(state): State<Arc<AppState>>, _auth: Auth, Q(q): Q<HashMap<String, String>>) -> ApiResult {
    let mut errors = vec![];
    let id = quote_id(q.get("quoteId").map(|s| Value::String(s.clone())).as_ref(), "quoteId", &mut errors);
    let lang = language(q.get("language").map(|s| Value::String(s.clone())).as_ref(), "language", &mut errors);
    for k in q.keys().filter(|k| *k != "quoteId" && *k != "language") {
        errors.push(format!("Unrecognized key(s) in object: '{k}'"));
    }
    let (Some(id), Some(lang)) = (id, lang) else { return Err(ApiError::validation(errors)) };
    if !errors.is_empty() {
        return Err(ApiError::validation(errors));
    }
    let data = rating_doc(&state.db.conn(), id, &lang)?.unwrap_or(Value::Null);
    Result::Ok(Ok("Rating retrieved", data))
}

/// `POST /quotes/rating` with `{quoteId, language, rating}`.
pub async fn submit_rating(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    let o = object(&body)?;
    let mut errors = vec![];
    let id = quote_id(o.get("quoteId"), "quoteId", &mut errors);
    let lang = language(o.get("language"), "language", &mut errors);
    let rating = match o.get("rating") {
        Some(Value::Number(n)) => match n.as_f64() {
            Some(r) if r.fract() != 0.0 => {
                errors.push("\"rating\" Expected integer, received float".into());
                None
            }
            Some(r) if r < 1.0 => {
                errors.push("\"rating\" Number must be greater than or equal to 1".into());
                None
            }
            Some(r) if r > 5.0 => {
                errors.push("\"rating\" Number must be less than or equal to 5".into());
                None
            }
            r => r.map(|r| r as i64),
        },
        None => {
            errors.push("\"rating\" Required".into());
            None
        }
        Some(v) => {
            errors.push(format!("\"rating\" Expected number, received {}", type_name(v)));
            None
        }
    };
    unrecognized_keys(o, &["quoteId", "language", "rating"], &mut errors);
    let (Some(id), Some(lang), Some(rating), true) = (id, lang, rating, errors.is_empty()) else {
        return Err(ApiError::validation(errors));
    };

    let conn = state.db.conn();
    let mut user = crate::db::user_by_uid(&conn, &auth.uid)?.map(|r| r.doc).ok_or_else(|| {
        ApiError::new(404, "User not found in the database or the auth system. Please sign up again.")
    })?;
    let key = id.to_string();
    let current = user["quoteRatings"][&lang][&key].as_i64().unwrap_or(0);
    let update = current != 0;
    let diff = rating - current;

    // QuoteRatingsDAL.submit
    if update {
        conn.execute(
            "INSERT INTO quote_ratings (quote_id, language, ratings, total_rating, average) VALUES (?1, ?2, 0, ?3, 0)
             ON CONFLICT (quote_id, language) DO UPDATE SET total_rating = total_rating + ?3",
            params![id, lang, diff as f64],
        )?;
    } else {
        conn.execute(
            "INSERT INTO quote_ratings (quote_id, language, ratings, total_rating, average) VALUES (?1, ?2, 1, ?3, 0)
             ON CONFLICT (quote_id, language) DO UPDATE SET ratings = ratings + 1, total_rating = total_rating + ?3",
            params![id, lang, diff as f64],
        )?;
    }
    let (ratings, total): (i64, f64) = conn.query_row(
        "SELECT ratings, total_rating FROM quote_ratings WHERE quote_id = ?1 AND language = ?2",
        params![id, lang],
        |r| Result::Ok((r.get(0)?, r.get(1)?)),
    )?;
    let average = if ratings > 0 { (total / ratings as f64 * 10.0).round() / 10.0 } else { 0.0 };
    conn.execute(
        "UPDATE quote_ratings SET average = ?3 WHERE quote_id = ?1 AND language = ?2",
        params![id, lang, average],
    )?;

    if !user["quoteRatings"].is_object() {
        user["quoteRatings"] = json!({});
    }
    if !user["quoteRatings"][&lang].is_object() {
        user["quoteRatings"][&lang] = json!({});
    }
    user["quoteRatings"][&lang][&key] = json!(rating);
    crate::db::save_user_doc(&conn, &auth.uid, &user)?;
    Result::Ok(Ok(if update { "Rating updated" } else { "Rating submitted" }, Value::Null))
}

/// `POST /quotes/report` with `{quoteId, quoteLanguage, reason, comment?, captcha}`.
pub async fn report(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    let reporting = &state.configuration["quotes"]["reporting"];
    if reporting["enabled"].as_bool() != Some(true) {
        return Err(ApiError::new(503, "Quote reporting is unavailable."));
    }
    let conn = state.db.conn();
    let user = crate::db::user_by_uid(&conn, &auth.uid)?.map(|r| r.doc).unwrap_or(Value::Null);
    if user["canReport"] == false {
        return Err(ApiError::new(403, "You don't have permission to do this."));
    }
    let o = object(&body)?;
    let mut errors = vec![];
    let id = quote_id(o.get("quoteId"), "quoteId", &mut errors);
    let lang = language(o.get("quoteLanguage"), "quoteLanguage", &mut errors);
    let expected = REASONS.iter().map(|r| format!("'{r}'")).collect::<Vec<_>>().join(" | ");
    match o.get("reason") {
        Some(Value::String(r)) if REASONS.contains(&r.as_str()) => {}
        Some(Value::String(r)) => errors.push(format!("\"reason\" Invalid enum value. Expected {expected}, received '{r}'")),
        None => errors.push("\"reason\" Required".into()),
        Some(v) => errors.push(format!("\"reason\" Expected {expected}, received {}", type_name(v))),
    }
    crate::reports::check_comment(o.get("comment"), &mut errors);
    match o.get("captcha") {
        Some(Value::String(_)) => {}
        None => errors.push("\"captcha\" Required".into()),
        Some(v) => errors.push(format!("\"captcha\" Expected string, received {}", type_name(v))),
    }
    unrecognized_keys(o, &["quoteId", "quoteLanguage", "reason", "comment", "captcha"], &mut errors);
    let (Some(id), Some(lang), true) = (id, lang, errors.is_empty()) else {
        return Err(ApiError::validation(errors));
    };
    let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let content_id = format!("{lang}-{id}");
    crate::reports::create_report(
        &conn,
        "quote",
        &auth.uid,
        &content_id,
        &s("reason"),
        &s("comment"),
        reporting["maxReports"].as_i64().unwrap_or(0),
        reporting["contentReportLimit"].as_i64().unwrap_or(0),
    )?;
    Result::Ok(Ok("Quote reported", Value::Null))
}

/// `{language, quoteId}` of the favorite quote endpoints (`StringNumberSchema`
/// for the id).
fn favorite_body(body: &Value) -> Result<(String, String), ApiError> {
    let o = object(body)?;
    let mut errors = vec![];
    let lang = language(o.get("language"), "language", &mut errors);
    let id = match o.get("quoteId") {
        Some(Value::String(s)) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => Some(s.clone()),
        Some(Value::Number(n)) if n.as_u64().is_some() => Some(n.to_string()),
        None => {
            errors.push("\"quoteId\" Required".into());
            None
        }
        Some(_) => {
            errors.push("\"quoteId\" Invalid input".into());
            None
        }
    };
    unrecognized_keys(o, &["language", "quoteId"], &mut errors);
    match (lang, id, errors.is_empty()) {
        (Some(l), Some(i), true) => Result::Ok((l, i)),
        _ => Err(ApiError::validation(errors)),
    }
}

fn load_user(conn: &rusqlite::Connection, uid: &str) -> Result<Value, ApiError> {
    crate::db::user_by_uid(conn, uid)?.map(|r| r.doc).ok_or_else(|| {
        ApiError::new(404, "User not found in the database or the auth system. Please sign up again.")
    })
}

/// `GET /users/favoriteQuotes`.
pub async fn get_favorites(State(state): State<Arc<AppState>>, auth: Auth) -> ApiResult {
    let user = load_user(&state.db.conn(), &auth.uid)?;
    let quotes = if user["favoriteQuotes"].is_object() { user["favoriteQuotes"].clone() } else { json!({}) };
    Result::Ok(Ok("Favorite quotes retrieved", quotes))
}

/// `POST /users/favoriteQuotes`.
pub async fn add_favorite(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    let (lang, id) = favorite_body(&body)?;
    let max = state.configuration["quotes"]["maxFavorites"].as_u64().unwrap_or(0) as usize;
    let conn = state.db.conn();
    let mut user = load_user(&conn, &auth.uid)?;
    if !user["favoriteQuotes"].is_object() {
        user["favoriteQuotes"] = json!({});
    }
    let total: usize = user["favoriteQuotes"].as_object().map(|m| m.values().filter_map(Value::as_array).map(Vec::len).sum()).unwrap_or(0);
    if total >= max {
        return Err(ApiError::new(409, "Maximum number of favorite quotes reached"));
    }
    if !user["favoriteQuotes"][&lang].is_array() {
        user["favoriteQuotes"][&lang] = json!([]);
    }
    if let Some(list) = user["favoriteQuotes"][&lang].as_array_mut()
        && !list.iter().any(|q| q.as_str() == Some(id.as_str()))
    {
        list.push(json!(id));
    }
    crate::db::save_user_doc(&conn, &auth.uid, &user)?;
    Result::Ok(Ok("Quote added to favorites", Value::Null))
}

/// `DELETE /users/favoriteQuotes`.
pub async fn remove_favorite(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    let (lang, id) = favorite_body(&body)?;
    let conn = state.db.conn();
    let mut user = load_user(&conn, &auth.uid)?;
    if let Some(list) = user["favoriteQuotes"][&lang].as_array_mut() {
        list.retain(|q| q.as_str() != Some(id.as_str()));
    }
    crate::db::save_user_doc(&conn, &auth.uid, &user)?;
    Result::Ok(Ok("Quote removed from favorites", Value::Null))
}

/// `GET /quotes/isSubmissionEnabled` (public).
pub async fn is_submission_enabled(State(state): State<Arc<AppState>>) -> ApiResult {
    let enabled = state.configuration["quotes"]["submissionsEnabled"].as_bool() == Some(true);
    Result::Ok(Ok(if enabled { "Quote submission enabled" } else { "Quote submission disabled" }, json!({ "isEnabled": enabled })))
}

/// `compareTwoStrings` of the `string-similarity` package: the Dice
/// coefficient of the strings' bigrams, whitespace removed.
pub fn compare_two_strings(first: &str, second: &str) -> f64 {
    let a: Vec<u16> = first.encode_utf16().filter(|c| !char::from_u32(*c as u32).is_some_and(char::is_whitespace)).collect();
    let b: Vec<u16> = second.encode_utf16().filter(|c| !char::from_u32(*c as u32).is_some_and(char::is_whitespace)).collect();
    if a == b {
        return 1.0;
    }
    if a.len() < 2 || b.len() < 2 {
        return 0.0;
    }
    let mut bigrams: HashMap<(u16, u16), i64> = HashMap::new();
    for w in a.windows(2) {
        *bigrams.entry((w[0], w[1])).or_insert(0) += 1;
    }
    let mut intersection = 0;
    for w in b.windows(2) {
        if let Some(c) = bigrams.get_mut(&(w[0], w[1]))
            && *c > 0
        {
            *c -= 1;
            intersection += 1;
        }
    }
    2.0 * intersection as f64 / (a.len() + b.len() - 2) as f64
}

/// `POST /quotes` with `{text, source, language, captcha}`: `addQuote` and
/// `NewQuotesDAL.add` (the captcha isn't checked, see the module docs).
pub async fn add(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    if state.configuration["quotes"]["submissionsEnabled"].as_bool() != Some(true) {
        return Err(ApiError::new(
            503,
            "Quote submission is disabled temporarily. The queue is quite long and we need some time to catch up.",
        ));
    }
    let o = object(&body)?;
    let mut errors = vec![];
    match o.get("text") {
        Some(Value::String(t)) if t.encode_utf16().count() < 60 => errors.push("\"text\" String must contain at least 60 character(s)".into()),
        Some(Value::String(_)) => {}
        None => errors.push("\"text\" Required".into()),
        Some(v) => errors.push(format!("\"text\" Expected string, received {}", type_name(v))),
    }
    match o.get("source") {
        Some(Value::String(_)) => {}
        None => errors.push("\"source\" Required".into()),
        Some(v) => errors.push(format!("\"source\" Expected string, received {}", type_name(v))),
    }
    let lang = language(o.get("language"), "language", &mut errors);
    match o.get("captcha") {
        Some(Value::String(_)) => {}
        None => errors.push("\"captcha\" Required".into()),
        Some(v) => errors.push(format!("\"captcha\" Expected string, received {}", type_name(v))),
    }
    unrecognized_keys(o, &["text", "source", "language", "captcha"], &mut errors);
    let (Some(lang), true) = (lang, errors.is_empty()) else { return Err(ApiError::validation(errors)) };
    let text = o["text"].as_str().unwrap_or_default().to_string();
    let source = o["source"].as_str().unwrap_or_default().to_string();
    let lang = lang.to_lowercase();

    let conn = state.db.conn();
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM new_quotes WHERE language = ?1", params![lang], |r| r.get(0))?;
    if count >= 100 {
        return Err(ApiError::new(409, "There are already 100 quotes in the queue for this language."));
    }
    // a near duplicate of a quote already in the file is dropped quietly,
    // and so is a language without a quote file (upstream returns early)
    let file = state.quotes_dir.as_ref().map(|d| d.join(format!("{lang}.json")));
    let Some(contents) = file.and_then(|f| std::fs::read_to_string(f).ok()) else {
        return Result::Ok(Ok("Quote submission added", Value::Null));
    };
    let existing: Value = serde_json::from_str(&contents).unwrap_or(Value::Null);
    let duplicate = existing["quotes"]
        .as_array()
        .is_some_and(|q| q.iter().any(|old| compare_two_strings(old["text"].as_str().unwrap_or_default(), &text) > 0.9));
    if !duplicate {
        conn.execute(
            "INSERT INTO new_quotes (id, text, source, language, submitted_by, timestamp, approved) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
            // an id in `IdSchema`'s alphabet, like upstream's ObjectIds
            params![crate::inbox::uuid_v4().replace('-', ""), text, source, lang, auth.uid, now_ms() as i64],
        )?;
    }
    Result::Ok(Ok("Quote submission added", Value::Null))
}

/// `requirePermission: "quoteMod"`: the user's `quoteMod`, `true` or a language.
fn quote_mod(conn: &rusqlite::Connection, uid: &str) -> Result<String, ApiError> {
    let user = crate::db::user_by_uid(conn, uid)?.map(|r| r.doc).unwrap_or(Value::Null);
    match &user["quoteMod"] {
        Value::Bool(true) => Result::Ok("all".into()),
        Value::String(l) if !l.is_empty() => Result::Ok(l.clone()),
        _ => Err(ApiError::new(403, "You don't have permission to do this.")),
    }
}

/// `GET /quotes`: the ten oldest submissions waiting for review, of the
/// moderator's language (or all).
pub async fn get_submissions(State(state): State<Arc<AppState>>, auth: Auth) -> ApiResult {
    let conn = state.db.conn();
    let language = quote_mod(&conn, &auth.uid)?;
    let mut stmt = conn.prepare(
        "SELECT id, text, source, language, submitted_by, timestamp FROM new_quotes
         WHERE approved = 0 AND (?1 = 'all' OR language = ?1) ORDER BY timestamp LIMIT 10",
    )?;
    let quotes: Vec<Value> = stmt
        .query_map(params![language], |r| {
            Result::Ok(json!({
                "_id": r.get::<_, String>(0)?,
                "text": r.get::<_, String>(1)?,
                "source": r.get::<_, String>(2)?,
                "language": r.get::<_, String>(3)?,
                "submittedBy": r.get::<_, String>(4)?,
                "timestamp": r.get::<_, i64>(5)?,
                "approved": false,
            }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Result::Ok(Ok("Quote submissions retrieved", Value::Array(quotes)))
}

fn submission_id(body: &Value, extra: &[&str]) -> Result<String, ApiError> {
    let o = object(body)?;
    let mut errors = vec![];
    let id = match o.get("quoteId") {
        Some(Value::String(s)) if crate::validate::is_token(s) => Some(s.clone()),
        None => {
            errors.push("\"quoteId\" Required".into());
            None
        }
        Some(_) => {
            errors.push("\"quoteId\" Invalid input".into());
            None
        }
    };
    for key in extra {
        match o.get(*key) {
            None | Some(Value::Null) | Some(Value::String(_)) => {}
            Some(v) => errors.push(format!("\"{key}\" Expected string, received {}", type_name(v))),
        }
    }
    let mut allowed = vec!["quoteId"];
    allowed.extend_from_slice(extra);
    unrecognized_keys(o, &allowed, &mut errors);
    match (id, errors.is_empty()) {
        (Some(id), true) => Result::Ok(id),
        _ => Err(ApiError::validation(errors)),
    }
}

/// `POST /quotes/approve` with `{quoteId, editText?, editSource?}`: the quote
/// joins its language's quote file (upstream commits the file to its repo;
/// here the served `quotes/` folder is written).
pub async fn approve(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> Result<axum::Json<Value>, ApiError> {
    let conn = state.db.conn();
    quote_mod(&conn, &auth.uid)?;
    let id = submission_id(&body, &["editText", "editSource"])?;
    let name = crate::db::user_by_uid(&conn, &auth.uid)?.map(|r| r.doc["name"].as_str().unwrap_or_default().to_string()).unwrap_or_default();
    if name.is_empty() {
        return Err(ApiError::new(500, "Missing name field"));
    }
    let target: Option<(String, String, String)> = conn
        .query_row("SELECT text, source, language FROM new_quotes WHERE id = ?1", params![id], |r| {
            Result::Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let Some((text, source, language)) = target else {
        return Err(ApiError::new(404, "Quote not found. It might have already been reviewed. Please refresh the list."));
    };
    let text = body["editText"].as_str().map(String::from).unwrap_or(text);
    let source = body["editSource"].as_str().map(String::from).unwrap_or(source);
    if !language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(ApiError::new(500, "Invalid language name"));
    }
    let Some(dir) = state.quotes_dir.clone() else { return Err(ApiError::new(500, "Git not available.")) };
    let file = dir.join(format!("{language}.json"));
    let mut quote = json!({ "text": text, "source": source, "length": text.encode_utf16().count(), "approvedBy": name, "id": -1 });
    let (contents, message) = match std::fs::read_to_string(&file) {
        Result::Ok(existing) => {
            let mut data: Value = serde_json::from_str(&existing).map_err(|e| ApiError::new(500, e.to_string()))?;
            let quotes = data["quotes"].as_array().cloned().unwrap_or_default();
            if quotes.iter().any(|old| compare_two_strings(old["text"].as_str().unwrap_or_default(), &text) > 0.8) {
                return Err(ApiError::new(409, "Duplicate quote"));
            }
            let max = quotes.iter().filter_map(|q| q["id"].as_i64()).max().unwrap_or(0);
            quote["id"] = json!(max + 1);
            if let Some(list) = data["quotes"].as_array_mut() {
                list.push(quote.clone());
            }
            (serde_json::to_string_pretty(&data).unwrap_or_default(), format!("Added quote to {language}.json."))
        }
        Err(_) => {
            quote["id"] = json!(1);
            let data = json!({ "language": language, "groups": [[0, 100], [101, 300], [301, 600], [601, 9999]], "quotes": [quote.clone()] });
            (data.to_string(), format!("Created file {language}.json and added quote."))
        }
    };
    std::fs::write(&file, contents).map_err(|e| ApiError::new(500, e.to_string()))?;
    conn.execute("DELETE FROM new_quotes WHERE id = ?1", params![id])?;
    // the message names the file, so it isn't a static string
    Result::Ok(axum::Json(json!({ "message": message, "data": quote })))
}

/// `POST /quotes/reject` with `{quoteId}`.
pub async fn reject(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    let conn = state.db.conn();
    quote_mod(&conn, &auth.uid)?;
    let id = submission_id(&body, &[])?;
    conn.execute("DELETE FROM new_quotes WHERE id = ?1", params![id])?;
    Result::Ok(Ok("Quote refused", Value::Null))
}
