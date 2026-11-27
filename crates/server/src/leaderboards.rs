//! `/leaderboards`: ports of `controllers/leaderboard.ts`,
//! `dal/leaderboards.ts` (the all-time leaderboards, rebuilt from the users'
//! leaderboard personal bests every 15 minutes), `utils/daily-leaderboards.ts`
//! and `services/weekly-xp-leaderboard.ts`. Upstream keeps the daily and
//! weekly ones in Redis sorted sets; here they are tables ordered the same
//! way (score, then member name, both descending).

use std::sync::Arc;

use axum::extract::State;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension, ToSql};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::api::{now_ms, ApiError, ApiResult, Auth, Ok as ApiOk, Q};
use crate::AppState;
use engine::js::{json_number, math_round};

pub const DAY: f64 = 86_400_000.0;

/// `getStartOfDayTimestamp` (UTC).
pub fn start_of_day(timestamp: f64) -> f64 {
    engine::xp::start_of_day(timestamp, 0.0)
}

/// `getStartOfWeekTimestamp`: Monday 00:00 UTC.
pub fn start_of_week(timestamp: f64) -> f64 {
    let day = start_of_day(timestamp);
    // 1970-01-01 was a Thursday; 0 is Sunday
    let weekday = ((day / DAY) as i64 + 4).rem_euclid(7);
    let back = if weekday == 0 { 6 } else { weekday - 1 };
    day - back as f64 * DAY
}

/// `kogascore`: wpm, then accuracy, then how early in the day.
pub fn kogascore(wpm: f64, acc: f64, timestamp: f64) -> i64 {
    let wpm = math_round(wpm * 100.0) as i64;
    let acc = math_round(acc * 100.0) as i64;
    let pad = 100_000i64;
    let first = (pad + wpm) * pad;
    let second = (first + acc) * pad;
    let today_ms = timestamp - (timestamp - timestamp % DAY);
    second + ((DAY - today_ms) / 1000.0).floor() as i64
}

/// `matchesAPattern`.
fn matches_pattern(value: &str, pattern: &str) -> bool {
    Regex::new(&format!("^{pattern}$")).is_ok_and(|re| re.is_match(value))
}

/// The id of the user's selected badge.
pub fn selected_badge(user: &Value) -> Option<i64> {
    user["inventory"]["badges"].as_array()?.iter().find(|b| b["selected"].as_bool() == Some(true))?["id"].as_i64()
}

/// The user fields every leaderboard entry carries.
fn user_fields(user: &Value, uid: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("uid".into(), json!(uid));
    m.insert("name".into(), user["name"].clone());
    for k in ["discordId", "discordAvatar"] {
        if let Some(v) = user[k].as_str() {
            m.insert(k.into(), json!(v));
        }
    }
    if let Some(b) = selected_badge(user) {
        m.insert("badgeId".into(), json!(b));
    }
    m
}

/// Whether the user's results count for the leaderboards
/// (`userEligibleForLeaderboard`).
pub fn user_eligible(user: &Value, min_time_typing: f64) -> bool {
    user["banned"].as_bool() != Some(true)
        && user["lbOptOut"].as_bool() != Some(true)
        && user["timeTyping"].as_f64().unwrap_or(0.0) > min_time_typing
}

pub fn min_time_typing(configuration: &Value) -> f64 {
    configuration["leaderboards"]["minTimeTyping"].as_f64().unwrap_or(0.0)
}

fn lb_key(language: &str, mode: &str, mode2: &str) -> String {
    format!("{language}.{mode}.{mode2}")
}

// ---------------------------------------------------------------------------
// all-time

/// `LeaderboardsDAL.update`: ranks every eligible user by their leaderboard
/// personal best.
pub fn rebuild(conn: &mut Connection, mode: &str, mode2: &str, language: &str, min_time_typing: f64) -> rusqlite::Result<()> {
    let users: Vec<(String, Value)> = {
        let mut stmt = conn.prepare("SELECT uid, doc FROM users")?;
        stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, crate::db::parse(r.get(1)?))))?.filter_map(|r| r.ok()).collect()
    };
    let mut rows: Vec<(Value, String, Value)> = users
        .into_iter()
        .filter_map(|(uid, user)| {
            let pb = user["lbPersonalBests"][mode][mode2][language].clone();
            let pos = |k: &str| pb[k].as_f64().is_some_and(|v| v > 0.0);
            let ok = pos("wpm")
                && pos("acc")
                && pos("timestamp")
                && user["banned"].as_bool() != Some(true)
                && user["lbOptOut"].as_bool() != Some(true)
                && user["needsToChangeName"].as_bool() != Some(true)
                && user["timeTyping"].as_f64().unwrap_or(0.0) > min_time_typing;
            ok.then_some((pb, uid, user))
        })
        .collect();
    let f = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0);
    rows.sort_by(|a, b| {
        f(&b.0, "wpm")
            .total_cmp(&f(&a.0, "wpm"))
            .then(f(&b.0, "acc").total_cmp(&f(&a.0, "acc")))
            .then(f(&b.0, "timestamp").total_cmp(&f(&a.0, "timestamp")))
    });
    let key = lb_key(language, mode, mode2);
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM leaderboards WHERE lb = ?1", params![key])?;
    {
        let mut insert = tx.prepare("INSERT INTO leaderboards (lb, rank, uid, entry) VALUES (?1, ?2, ?3, ?4)")?;
        for (i, (pb, uid, user)) in rows.iter().enumerate() {
            let mut entry = Map::new();
            for k in ["wpm", "acc", "raw", "consistency", "timestamp"] {
                if !pb[k].is_null() {
                    entry.insert(k.into(), pb[k].clone());
                }
            }
            entry.extend(user_fields(user, uid));
            entry.insert("rank".into(), json!(i + 1));
            insert.execute(params![key, i as i64 + 1, uid, Value::Object(entry).to_string()])?;
        }
    }
    tx.commit()
}

/// Rebuilds both all-time leaderboards.
pub fn rebuild_all(state: &AppState) {
    let min = min_time_typing(&state.configuration);
    let mut conn = state.db.conn();
    for mode2 in ["60", "15"] {
        if let Err(e) = rebuild(&mut conn, "time", mode2, "english", min) {
            eprintln!("leaderboard update failed: {e}");
        } else if let Err(e) = crate::public::update_histogram(&conn, &lb_key("english", "time", mode2), &format!("english_time_{mode2}")) {
            eprintln!("speed histogram update failed: {e}");
        }
    }
}

/// Upstream's cron job, `30 14/15 * * * *`: at 14:30, 29:30, 44:30 and 59:30
/// past every hour.
pub async fn update_job(state: Arc<AppState>) {
    rebuild_all(&state);
    loop {
        let now = now_ms() / 1000.0;
        let period = 15.0 * 60.0;
        let offset = 14.0 * 60.0 + 30.0;
        let mut next = ((now - offset) / period).floor() * period + offset;
        while next <= now {
            next += period;
        }
        tokio::time::sleep(std::time::Duration::from_secs_f64(next - now)).await;
        rebuild_all(&state);
    }
}

/// `{rank, count}` for `allTimeLbs`.
pub fn rank_and_count(conn: &Connection, mode: &str, mode2: &str, language: &str, uid: &str) -> rusqlite::Result<Option<Value>> {
    let key = lb_key(language, mode, mode2);
    let rank: Option<i64> =
        conn.query_row("SELECT rank FROM leaderboards WHERE lb = ?1 AND uid = ?2", params![key, uid], |r| r.get(0)).optional()?;
    let Some(rank) = rank else { return Ok(None) };
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM leaderboards WHERE lb = ?1", params![key], |r| r.get(0))?;
    Ok(Some(json!({ "rank": rank, "count": count })))
}

/// `getAllTimeLbs`.
pub fn all_time_lbs(conn: &Connection, uid: &str) -> rusqlite::Result<Value> {
    let mut time = Map::new();
    for mode2 in ["15", "60"] {
        let mut by_lang = Map::new();
        if let Some(rc) = rank_and_count(conn, "time", mode2, "english", uid)? {
            by_lang.insert("english".into(), rc);
        }
        time.insert(mode2.into(), Value::Object(by_lang));
    }
    Ok(json!({ "time": time }))
}

// ---------------------------------------------------------------------------
// queries

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LbQuery {
    language: Option<String>,
    mode: Option<String>,
    mode2: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
    friends_only: Option<bool>,
    days_before: Option<i64>,
    weeks_before: Option<i64>,
}

impl LbQuery {
    fn mode(&self) -> Result<(&str, &str, &str), ApiError> {
        let mut missing = vec![];
        for (k, v) in [("language", &self.language), ("mode", &self.mode), ("mode2", &self.mode2)] {
            if v.is_none() {
                missing.push(format!("\"{k}\" Required"));
            }
        }
        if !missing.is_empty() {
            return Err(ApiError::validation(missing));
        }
        Result::Ok((self.language.as_deref().unwrap(), self.mode.as_deref().unwrap(), self.mode2.as_deref().unwrap()))
    }

    /// `(page, pageSize)`.
    fn pagination(&self) -> Result<(i64, i64), ApiError> {
        let page = self.page.unwrap_or(0);
        let size = self.page_size.unwrap_or(50);
        let mut errors = vec![];
        if page < 0 {
            errors.push("\"page\" Number must be greater than or equal to 0".to_string());
        }
        if size < 10 {
            errors.push("\"pageSize\" Number must be greater than or equal to 10".to_string());
        }
        if size > 200 {
            errors.push("\"pageSize\" Number must be less than or equal to 200".to_string());
        }
        if !errors.is_empty() {
            return Err(ApiError::validation(errors));
        }
        Result::Ok((page, size))
    }

    /// `getFriendsOnlyUid`: the signed-in user's uid when they asked for
    /// their friends only.
    fn friends_only_uid<'a>(&self, uid: Option<&'a str>, state: &AppState) -> Result<Option<&'a str>, ApiError> {
        match uid {
            Some(uid) if self.friends_only == Some(true) => {
                if state.configuration["connections"]["enabled"].as_bool() != Some(true) {
                    return Err(ApiError::new(503, "This feature is currently unavailable."));
                }
                Result::Ok(Some(uid))
            }
            _ => Result::Ok(None),
        }
    }

    /// `getFriendsUids`: the uids of the user and their accepted
    /// connections (empty without any) when they asked for friends only.
    fn friends_uids(&self, uid: Option<&str>, state: &AppState) -> Result<Option<Vec<String>>, ApiError> {
        match self.friends_only_uid(uid, state)? {
            Some(uid) => Result::Ok(Some(crate::connections::friends_uids(&state.db.conn(), uid)?)),
            None => Result::Ok(None),
        }
    }

    fn literal_one(v: Option<i64>, name: &str) -> Result<(), ApiError> {
        match v {
            None | Some(1) => Result::Ok(()),
            Some(_) => Err(ApiError::validation(vec![format!("\"{name}\" Invalid literal value, expected 1")])),
        }
    }
}

/// `aggregateWithAcceptedConnections` over an all-time leaderboard: the
/// entries of the user and their accepted connections, by rank, each with
/// its `friendsRank` among them (`$setWindowFields` / `$documentNumber`).
fn friends_board(conn: &Connection, key: &str, uid: &str) -> rusqlite::Result<Vec<Value>> {
    let mut entries: Vec<(i64, Value)> = vec![];
    for member in crate::connections::accepted_members(conn, uid)? {
        let row: Option<(i64, String)> = conn
            .query_row("SELECT rank, entry FROM leaderboards WHERE lb = ?1 AND uid = ?2", params![key, member.uid], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        if let Some((rank, entry)) = row {
            entries.push((rank, crate::db::parse(entry)));
        }
    }
    entries.sort_by_key(|(rank, _)| *rank);
    Ok(entries
        .into_iter()
        .enumerate()
        .map(|(i, (_, mut e))| {
            e["friendsRank"] = json!(i + 1);
            e
        })
        .collect())
}

/// The filtered branch of `get-results.lua` / `get-rank.lua`: the friends
/// on a sorted-set board, by score (then member, like `ZREVRANGE`), as
/// `(uid, score, entry)`.
fn friends_scored(conn: &Connection, table: &str, key_col: &str, score_col: &str, key: &dyn ToSql, uids: &[String]) -> rusqlite::Result<Vec<(String, i64, String)>> {
    let mut scored = vec![];
    for uid in uids {
        let row: Option<(i64, String)> = conn
            .query_row(&format!("SELECT {score_col}, entry FROM {table} WHERE {key_col} = ?1 AND uid = ?2"), params![key, uid], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        if let Some((score, entry)) = row {
            scored.push((uid.clone(), score, entry));
        }
    }
    scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    Ok(scored)
}

/// A page of a friends-only daily or weekly board: each entry's global
/// `rank` (`ZREVRANK + 1`) and its `friendsRank` among the friends.
#[allow(clippy::too_many_arguments)]
fn friends_page(
    conn: &Connection,
    table: &str,
    key_col: &str,
    score_col: &str,
    key: &dyn ToSql,
    scored: &[(String, i64, String)],
    page: i64,
    size: i64,
    total_xp: bool,
) -> rusqlite::Result<Vec<Value>> {
    let min_rank = page * size;
    let mut out = vec![];
    for (i, (uid, score, entry)) in scored.iter().enumerate().skip(min_rank as usize).take(size as usize) {
        let mut e = crate::db::parse(entry.clone());
        e["rank"] = json!(rev_rank(conn, table, key_col, score_col, key, uid)?.unwrap_or(-1) + 1);
        e["friendsRank"] = json!(i + 1);
        if total_xp {
            e["totalXp"] = json!(score);
        }
        out.push(e);
    }
    Ok(out)
}

/// `GET /leaderboards`.
pub async fn get(State(state): State<Arc<AppState>>, auth: Option<Auth>, Q(q): Q<LbQuery>) -> ApiResult {
    let (language, mode, mode2) = q.mode()?;
    let (page, size) = q.pagination()?;
    if mode != "time" || (mode2 != "15" && mode2 != "60") || language != "english" {
        return Err(ApiError::new(404, "There is no leaderboard for this mode"));
    }
    let friends_only = q.friends_only_uid(auth.as_ref().map(|a| a.uid.as_str()), &state)?;
    let key = lb_key(language, mode, mode2);
    let conn = state.db.conn();
    if let Some(uid) = friends_only {
        let friends = friends_board(&conn, &key, uid)?;
        let count = friends.len();
        let entries: Vec<Value> = friends.into_iter().skip((page * size) as usize).take(size as usize).collect();
        return Result::Ok(ApiOk("Leaderboard retrieved", json!({ "count": count, "entries": entries, "pageSize": size })));
    }
    let mut stmt = conn.prepare("SELECT entry FROM leaderboards WHERE lb = ?1 ORDER BY rank LIMIT ?2 OFFSET ?3")?;
    let entries: Vec<Value> =
        stmt.query_map(params![key, size, page * size], |r| r.get::<_, String>(0))?.filter_map(|r| r.ok()).map(crate::db::parse).collect();
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM leaderboards WHERE lb = ?1", params![key], |r| r.get(0))?;
    Result::Ok(ApiOk("Leaderboard retrieved", json!({ "count": count, "entries": entries, "pageSize": size })))
}

/// `GET /leaderboards/rank`.
pub async fn get_rank(State(state): State<Arc<AppState>>, auth: crate::api::ApeAuth, Q(q): Q<LbQuery>) -> ApiResult {
    let (language, mode, mode2) = q.mode()?;
    if q.friends_only_uid(Some(&auth.uid), &state)?.is_some() {
        let friends = friends_board(&state.db.conn(), &lb_key(language, mode, mode2), &auth.uid)?;
        let entry = friends.into_iter().find(|e| e["uid"] == auth.uid.as_str());
        return Result::Ok(ApiOk("Rank retrieved", entry.unwrap_or(Value::Null)));
    }
    let entry: Option<String> = state
        .db
        .conn()
        .query_row("SELECT entry FROM leaderboards WHERE lb = ?1 AND uid = ?2", params![lb_key(language, mode, mode2), auth.uid], |r| {
            r.get(0)
        })
        .optional()?;
    Result::Ok(ApiOk("Rank retrieved", entry.map(crate::db::parse).unwrap_or(Value::Null)))
}

// ---------------------------------------------------------------------------
// daily

fn daily_config(state: &AppState) -> Result<&Value, ApiError> {
    let cfg = &state.configuration["dailyLeaderboards"];
    if cfg["enabled"].as_bool() != Some(true) {
        return Err(ApiError::new(503, "Daily leaderboards are not available at this time."));
    }
    Result::Ok(cfg)
}

pub(crate) fn valid_daily_mode(cfg: &Value, rules: &str, language: &str, mode: &str, mode2: &str) -> bool {
    cfg[rules].as_array().into_iter().flatten().any(|r| {
        let p = |k: &str| r[k].as_str().unwrap_or_default();
        matches_pattern(language, p("language")) && matches_pattern(mode, p("mode")) && matches_pattern(mode2, p("mode2"))
    })
}

fn daily_key(language: &str, mode: &str, mode2: &str, day: f64) -> String {
    format!("{language}:{mode}:{mode2}:{}", day as i64)
}

fn purge_expired(conn: &Connection, now: f64) -> rusqlite::Result<()> {
    let s = (now / 1000.0) as i64;
    conn.execute("DELETE FROM daily_leaderboards WHERE expires_at < ?1", params![s])?;
    conn.execute("DELETE FROM weekly_xp_leaderboards WHERE expires_at < ?1", params![s])?;
    Ok(())
}

/// `ZREVRANK`: how many members are ahead, if `uid` is on the board.
fn rev_rank(conn: &Connection, table: &str, key_col: &str, score_col: &str, key: &dyn ToSql, uid: &str) -> rusqlite::Result<Option<i64>> {
    let score: Option<i64> = conn
        .query_row(&format!("SELECT {score_col} FROM {table} WHERE {key_col} = ?1 AND uid = ?2"), params![key, uid], |r| r.get(0))
        .optional()?;
    let Some(score) = score else { return Ok(None) };
    conn.query_row(
        &format!("SELECT COUNT(*) FROM {table} WHERE {key_col} = ?1 AND ({score_col} > ?2 OR ({score_col} = ?2 AND uid > ?3))"),
        params![key, score, uid],
        |r| r.get(0),
    )
    .map(Some)
}

/// `DailyLeaderboard.addResult`: the result's rank, or -1 when it is not on
/// the board (`None` when there is no daily leaderboard for the mode).
#[allow(clippy::too_many_arguments)]
pub fn daily_add(
    conn: &Connection,
    configuration: &Value,
    language: &str,
    mode: &str,
    mode2: &str,
    mut entry: Map<String, Value>,
    user: &Value,
    uid: &str,
    now: f64,
) -> rusqlite::Result<Option<i64>> {
    let cfg = &configuration["dailyLeaderboards"];
    if cfg["enabled"].as_bool() != Some(true) || !valid_daily_mode(cfg, "validModeRules", language, mode, mode2) {
        return Ok(None);
    }
    purge_expired(conn, now)?;
    let day = start_of_day(now);
    let key = daily_key(language, mode, mode2, day);
    let max_results = cfg["maxResults"].as_i64().unwrap_or(1000);
    let expires = ((day + cfg["leaderboardExpirationTimeInDays"].as_f64().unwrap_or(2.0) * DAY) / 1000.0).floor() as i64;
    let score = kogascore(
        entry["wpm"].as_f64().unwrap_or(0.0),
        entry["acc"].as_f64().unwrap_or(0.0),
        entry["timestamp"].as_f64().unwrap_or(0.0),
    );
    entry.extend(user_fields(user, uid));
    let current: Option<i64> =
        conn.query_row("SELECT score FROM daily_leaderboards WHERE key = ?1 AND uid = ?2", params![key, uid], |r| r.get(0)).optional()?;
    // ZADD GT CH
    let changed = current.is_none_or(|c| score > c);
    if changed {
        conn.execute(
            "INSERT INTO daily_leaderboards (key, uid, score, entry, expires_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(key, uid) DO UPDATE SET score = excluded.score, entry = excluded.entry",
            params![key, uid, score, Value::Object(entry).to_string(), expires],
        )?;
    }
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM daily_leaderboards WHERE key = ?1", params![key], |r| r.get(0))?;
    let mut removed = None;
    if count > max_results {
        // ZPOPMIN
        removed = conn
            .query_row(
                "SELECT uid FROM daily_leaderboards WHERE key = ?1 ORDER BY score ASC, uid ASC LIMIT 1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        if let Some(r) = &removed {
            conn.execute("DELETE FROM daily_leaderboards WHERE key = ?1 AND uid = ?2", params![key, r])?;
        }
    }
    if changed && removed.as_deref() != Some(uid) {
        return Ok(Some(rev_rank(conn, "daily_leaderboards", "key", "score", &key, uid)?.map_or(-1, |r| r + 1)));
    }
    Ok(Some(-1))
}

/// `parseInt(minScore.toString().slice(1, 6)) / 100`.
fn min_wpm(score: i64) -> f64 {
    score.to_string().get(1..6).and_then(|d| d.parse::<f64>().ok()).map_or(0.0, |w| w / 100.0)
}

fn daily_board_key(state: &AppState, q: &LbQuery) -> Result<String, ApiError> {
    let cfg = daily_config(state)?;
    let (language, mode, mode2) = q.mode()?;
    LbQuery::literal_one(q.days_before, "daysBefore")?;
    if !valid_daily_mode(cfg, "validModeRules", language, mode, mode2) {
        return Err(ApiError::new(404, "There is no daily leaderboard for this mode"));
    }
    let today = start_of_day(now_ms());
    let day = today - q.days_before.unwrap_or(0) as f64 * DAY;
    Result::Ok(daily_key(language, mode, mode2, day))
}

/// `GET /leaderboards/daily`.
pub async fn get_daily(State(state): State<Arc<AppState>>, auth: Option<Auth>, Q(q): Q<LbQuery>) -> ApiResult {
    let key = daily_board_key(&state, &q)?;
    let (page, size) = q.pagination()?;
    let friends = q.friends_uids(auth.as_ref().map(|a| a.uid.as_str()), &state)?;
    let conn = state.db.conn();
    purge_expired(&conn, now_ms())?;
    if let Some(uids) = friends {
        if uids.is_empty() {
            return Result::Ok(ApiOk("Daily leaderboard retrieved", json!({ "entries": [], "count": 0, "minWpm": 0, "pageSize": size })));
        }
        let scored = friends_scored(&conn, "daily_leaderboards", "key", "score", &key, &uids)?;
        let entries = friends_page(&conn, "daily_leaderboards", "key", "score", &key, &scored, page, size, false)?;
        let min_wpm = scored.last().map_or(0.0, |(_, s, _)| min_wpm(*s));
        return Result::Ok(ApiOk(
            "Daily leaderboard retrieved",
            json!({ "entries": entries, "count": scored.len(), "minWpm": json_number(min_wpm), "pageSize": size }),
        ));
    }
    let mut stmt =
        conn.prepare("SELECT entry FROM daily_leaderboards WHERE key = ?1 ORDER BY score DESC, uid DESC LIMIT ?2 OFFSET ?3")?;
    let entries: Vec<Value> = stmt
        .query_map(params![key, size, page * size], |r| r.get::<_, String>(0))?
        .filter_map(|r| r.ok())
        .enumerate()
        .map(|(i, e)| {
            let mut e = crate::db::parse(e);
            e["rank"] = json!(page * size + i as i64 + 1);
            e
        })
        .collect();
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM daily_leaderboards WHERE key = ?1", params![key], |r| r.get(0))?;
    let min_score: Option<i64> = conn
        .query_row("SELECT score FROM daily_leaderboards WHERE key = ?1 ORDER BY score ASC, uid ASC LIMIT 1", params![key], |r| r.get(0))
        .optional()?;
    let min_wpm = min_score.map_or(0.0, min_wpm);
    Result::Ok(ApiOk(
        "Daily leaderboard retrieved",
        json!({ "entries": entries, "count": count, "minWpm": json_number(min_wpm), "pageSize": size }),
    ))
}

/// `GET /leaderboards/daily/rank`.
pub async fn get_daily_rank(State(state): State<Arc<AppState>>, auth: Auth, Q(q): Q<LbQuery>) -> ApiResult {
    let key = daily_board_key(&state, &q)?;
    let friends = q.friends_uids(Some(&auth.uid), &state)?;
    let conn = state.db.conn();
    if friends.as_ref().is_some_and(Vec::is_empty) {
        return Result::Ok(ApiOk("Daily leaderboard rank retrieved", Value::Null));
    }
    let entry = match rev_rank(&conn, "daily_leaderboards", "key", "score", &key, &auth.uid)? {
        Some(rank) => {
            let e: String =
                conn.query_row("SELECT entry FROM daily_leaderboards WHERE key = ?1 AND uid = ?2", params![key, auth.uid], |r| r.get(0))?;
            let mut e = crate::db::parse(e);
            e["rank"] = json!(rank + 1);
            if let Some(uids) = &friends {
                let scored = friends_scored(&conn, "daily_leaderboards", "key", "score", &key, uids)?;
                if let Some(i) = scored.iter().position(|(u, _, _)| *u == auth.uid) {
                    e["friendsRank"] = json!(i + 1);
                }
            }
            e
        }
        None => Value::Null,
    };
    Result::Ok(ApiOk("Daily leaderboard rank retrieved", entry))
}

// ---------------------------------------------------------------------------
// weekly xp

/// `WeeklyXpLeaderboard.addResult`: the user's rank, or `None` when the
/// leaderboard is switched off.
pub fn weekly_xp_add(
    conn: &Connection,
    configuration: &Value,
    user: &Value,
    uid: &str,
    xp_gained: f64,
    time_typed_seconds: f64,
    now: f64,
) -> rusqlite::Result<Option<i64>> {
    let cfg = &configuration["leaderboards"]["weeklyXp"];
    if cfg["enabled"].as_bool() != Some(true) {
        return Ok(None);
    }
    purge_expired(conn, now)?;
    let week = start_of_week(now) as i64;
    let expires = ((week as f64 + cfg["expirationTimeInDays"].as_f64().unwrap_or(15.0) * DAY) / 1000.0).floor() as i64;
    let current: Option<(i64, String)> = conn
        .query_row("SELECT xp, entry FROM weekly_xp_leaderboards WHERE week = ?1 AND uid = ?2", params![week, uid], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    let typed_before = current.as_ref().and_then(|(_, e)| crate::db::parse(e.clone())["timeTypedSeconds"].as_f64()).unwrap_or(0.0);
    let mut entry = user_fields(user, uid);
    entry.insert("lastActivityTimestamp".into(), json!(now as i64));
    entry.insert("timeTypedSeconds".into(), json_number(time_typed_seconds + typed_before));
    let xp = current.map_or(0, |(x, _)| x) + xp_gained as i64;
    conn.execute(
        "INSERT INTO weekly_xp_leaderboards (week, uid, xp, entry, expires_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(week, uid) DO UPDATE SET xp = excluded.xp, entry = excluded.entry",
        params![week, uid, xp, Value::Object(entry).to_string(), expires],
    )?;
    Ok(Some(rev_rank(conn, "weekly_xp_leaderboards", "week", "xp", &week, uid)?.map_or(-1, |r| r + 1)))
}

fn weekly_board(state: &AppState, q: &LbQuery) -> Result<i64, ApiError> {
    if state.configuration["leaderboards"]["weeklyXp"]["enabled"].as_bool() != Some(true) {
        return Err(ApiError::new(503, "Weekly XP leaderboards are not available at this time."));
    }
    LbQuery::literal_one(q.weeks_before, "weeksBefore")?;
    let this_week = start_of_week(now_ms());
    Result::Ok((this_week - q.weeks_before.unwrap_or(0) as f64 * 7.0 * DAY) as i64)
}

/// `GET /leaderboards/xp/weekly`.
pub async fn get_weekly_xp(State(state): State<Arc<AppState>>, auth: Option<Auth>, Q(q): Q<LbQuery>) -> ApiResult {
    let week = weekly_board(&state, &q)?;
    let (page, size) = q.pagination()?;
    let friends = q.friends_uids(auth.as_ref().map(|a| a.uid.as_str()), &state)?;
    let conn = state.db.conn();
    purge_expired(&conn, now_ms())?;
    if let Some(uids) = friends {
        if uids.is_empty() {
            return Result::Ok(ApiOk("Weekly xp leaderboard retrieved", json!({ "entries": [], "count": 0, "pageSize": size })));
        }
        let scored = friends_scored(&conn, "weekly_xp_leaderboards", "week", "xp", &week, &uids)?;
        let entries = friends_page(&conn, "weekly_xp_leaderboards", "week", "xp", &week, &scored, page, size, true)?;
        return Result::Ok(ApiOk("Weekly xp leaderboard retrieved", json!({ "entries": entries, "count": scored.len(), "pageSize": size })));
    }
    let mut stmt =
        conn.prepare("SELECT entry, xp FROM weekly_xp_leaderboards WHERE week = ?1 ORDER BY xp DESC, uid DESC LIMIT ?2 OFFSET ?3")?;
    let entries: Vec<Value> = stmt
        .query_map(params![week, size, page * size], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .filter_map(|r| r.ok())
        .enumerate()
        .map(|(i, (e, xp))| {
            let mut e = crate::db::parse(e);
            e["rank"] = json!(page * size + i as i64 + 1);
            e["totalXp"] = json!(xp);
            e
        })
        .collect();
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM weekly_xp_leaderboards WHERE week = ?1", params![week], |r| r.get(0))?;
    Result::Ok(ApiOk("Weekly xp leaderboard retrieved", json!({ "entries": entries, "count": count, "pageSize": size })))
}

/// `GET /leaderboards/xp/weekly/rank`.
pub async fn get_weekly_xp_rank(State(state): State<Arc<AppState>>, auth: Auth, Q(q): Q<LbQuery>) -> ApiResult {
    let week = weekly_board(&state, &q)?;
    let friends = q.friends_uids(Some(&auth.uid), &state)?;
    let conn = state.db.conn();
    if friends.as_ref().is_some_and(Vec::is_empty) {
        return Result::Ok(ApiOk("Weekly xp leaderboard rank retrieved", Value::Null));
    }
    let entry = match rev_rank(&conn, "weekly_xp_leaderboards", "week", "xp", &week, &auth.uid)? {
        Some(rank) => {
            let (e, xp): (String, i64) = conn.query_row(
                "SELECT entry, xp FROM weekly_xp_leaderboards WHERE week = ?1 AND uid = ?2",
                params![week, auth.uid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let mut e = crate::db::parse(e);
            e["rank"] = json!(rank + 1);
            if let Some(uids) = &friends {
                let scored = friends_scored(&conn, "weekly_xp_leaderboards", "week", "xp", &week, uids)?;
                if let Some(i) = scored.iter().position(|(u, _, _)| *u == auth.uid) {
                    e["friendsRank"] = json!(i + 1);
                }
            }
            e["totalXp"] = json!(xp);
            e
        }
        None => Value::Null,
    };
    Result::Ok(ApiOk("Weekly xp leaderboard rank retrieved", entry))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_weeks() {
        // Sunday 2026-11-22 13:00 UTC -> Monday 2026-11-16
        let t = 1_795_352_400_000.0;
        assert_eq!(start_of_day(t), 1_795_305_600_000.0);
        assert_eq!(start_of_week(t), 1_795_305_600_000.0 - 6.0 * DAY);
        // a Monday is its own week start
        assert_eq!(start_of_week(1_794_787_200_000.0 + 5.0), 1_794_787_200_000.0);
    }

    #[test]
    fn kogascore_orders_by_wpm_then_acc_then_time() {
        let a = kogascore(123.45, 98.76, 1_000.0);
        assert_eq!(a, 1_123_450_987_686_399);
        assert!(kogascore(123.46, 90.0, 0.0) > a);
        assert!(kogascore(123.45, 98.76, 0.0) > a, "earlier in the day wins");
        assert_eq!(&a.to_string()[1..6], "12345");
    }
}
