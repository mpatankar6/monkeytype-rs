//! `/results`: port of `backend/src/api/controllers/result.ts` with the
//! personal best logic from `backend/src/utils/pb.ts` and `dal/user.ts`.
//!
//! Upstream's anticheat module is closed source; like upstream's dev mode,
//! results are saved without it. Every other check is ported.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::api::{now_ms, object_id, ApiError, ApiResult, Auth, Body, Ok};
use crate::validate::CompletedEvent;
use crate::AppState;
use engine::js::{json_number, round_to2};
use engine::numbers::std_dev;

const FIRST_RESULT_GRACE_MS: f64 = 10.0 * 60.0 * 1000.0;

fn status(code: u16, message: &str) -> ApiError {
    ApiError::new(code, message)
}

/// `{average, sd}` of key spacing or duration.
fn key_stats(xs: Option<&Vec<f64>>) -> Option<(f64, f64)> {
    let xs = xs.filter(|x| !x.is_empty())?;
    Some((xs.iter().sum::<f64>() / xs.len() as f64, std_dev(xs)))
}

/// `canFunboxGetPb`.
fn can_funbox_get_pb(funbox: &[String]) -> bool {
    funbox.is_empty() || engine::funbox::get_funboxes(funbox).is_ok_and(|fs| fs.iter().all(|f| f.can_get_pb))
}

/// The result fields the personal best checks read.
pub struct PbInput {
    pub mode: String,
    pub mode2: String,
    pub wpm: f64,
    pub raw: f64,
    pub acc: f64,
    pub consistency: f64,
    pub difficulty: String,
    pub language: String,
    pub lazy_mode: bool,
    pub punctuation: bool,
    pub numbers: bool,
    pub funbox: Vec<String>,
    pub stop_on_letter: bool,
    pub tags: Vec<String>,
}

impl PbInput {
    pub fn from_event(e: &CompletedEvent) -> Self {
        Self {
            mode: e.mode.clone(),
            mode2: e.mode2.clone(),
            wpm: e.wpm,
            raw: e.raw_wpm,
            acc: e.acc,
            consistency: e.consistency,
            difficulty: e.difficulty.clone(),
            language: e.language.clone(),
            lazy_mode: e.lazy_mode,
            punctuation: e.punctuation,
            numbers: e.numbers,
            funbox: e.funbox.clone(),
            stop_on_letter: e.stop_on_letter,
            tags: e.tags.clone(),
        }
    }

    /// A stored result, with upstream's defaults for omitted fields.
    pub fn from_db(r: &Value) -> Self {
        let s = |k: &str, d: &str| r[k].as_str().unwrap_or(d).to_string();
        let f = |k: &str| r[k].as_f64().unwrap_or(0.0);
        let b = |k: &str| r[k].as_bool().unwrap_or(false);
        let list = |k: &str| r[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        Self {
            mode: s("mode", ""),
            mode2: s("mode2", ""),
            wpm: f("wpm"),
            raw: f("rawWpm"),
            acc: f("acc"),
            consistency: f("consistency"),
            difficulty: s("difficulty", "normal"),
            language: s("language", "english"),
            lazy_mode: b("lazyMode"),
            punctuation: b("punctuation"),
            numbers: b("numbers"),
            funbox: list("funbox"),
            stop_on_letter: false,
            tags: list("tags"),
        }
    }

    /// The checks `checkIfPb` and `checkIfTagPb` share.
    fn can_get_pb(&self) -> bool {
        can_funbox_get_pb(&self.funbox) && !(self.stop_on_letter && self.acc < 100.0) && self.mode != "quote"
    }
}

fn empty_pbs() -> Value {
    json!({ "time": {}, "words": {}, "quote": {}, "zen": {}, "custom": {} })
}

/// `checkAndUpdatePb` on a `personalBests` object, and
/// `updateLeaderboardPersonalBests` when `lb_pbs` is given. Returns whether
/// this is a PB.
fn check_and_update_pb(pbs: &mut Value, lb_pbs: Option<&mut Value>, e: &PbInput, now: f64) -> bool {
    if !pbs.is_object() {
        *pbs = empty_pbs();
    }
    if !pbs[&e.mode].is_object() {
        pbs[&e.mode] = json!({});
    }
    if !pbs[&e.mode][&e.mode2].is_array() {
        pbs[&e.mode][&e.mode2] = json!([]);
    }
    let list = pbs[&e.mode][&e.mode2].as_array_mut().unwrap();
    let new_pb = json!({
        "acc": json_number(e.acc),
        "consistency": json_number(e.consistency),
        "difficulty": e.difficulty,
        "lazyMode": e.lazy_mode,
        "language": e.language,
        "punctuation": e.punctuation,
        "raw": json_number(e.raw),
        "wpm": json_number(e.wpm),
        "numbers": e.numbers,
        "timestamp": now as i64,
    });
    let flag = |pb: &Value, k: &str| pb[k].as_bool().unwrap_or(false);
    let matching = list.iter_mut().find(|pb| {
        flag(pb, "lazyMode") == e.lazy_mode
            && flag(pb, "punctuation") == e.punctuation
            && pb["difficulty"] == e.difficulty.as_str()
            && pb["language"] == e.language.as_str()
            && flag(pb, "numbers") == e.numbers
    });
    let is_pb = match matching {
        Some(pb) => {
            if pb["wpm"].as_f64().unwrap_or(0.0) >= e.wpm {
                false
            } else {
                *pb = new_pb;
                true
            }
        }
        None => {
            list.push(new_pb);
            true
        }
    };
    // updateLeaderboardPersonalBests: the best PB per language, for the
    // modes with an all-time leaderboard
    if let Some(lb) = lb_pbs
        && e.mode == "time"
        && (e.mode2 == "15" || e.mode2 == "60")
        && !e.lazy_mode
    {
        if !lb.is_object() {
            *lb = json!({ "time": {} });
        }
        if !lb[&e.mode].is_object() {
            lb[&e.mode] = json!({});
        }
        if !lb[&e.mode][&e.mode2].is_object() {
            lb[&e.mode][&e.mode2] = json!({});
        }
        let mut best: Vec<(String, Value)> = vec![];
        for pb in pbs[&e.mode][&e.mode2].as_array().into_iter().flatten() {
            let lang = pb["language"].as_str().unwrap_or_default().to_string();
            match best.iter_mut().find(|(l, _)| *l == lang) {
                Some((_, b)) if b["wpm"].as_f64().unwrap_or(0.0) < pb["wpm"].as_f64().unwrap_or(0.0) => *b = pb.clone(),
                Some(_) => {}
                None => best.push((lang, pb.clone())),
            }
        }
        let by_lang = &mut lb[&e.mode][&e.mode2];
        for (lang, pb) in best {
            let current = &by_lang[&lang];
            let empty = current.as_object().is_none_or(|o| o.is_empty());
            if empty || current["wpm"].as_f64().unwrap_or(0.0) < pb["wpm"].as_f64().unwrap_or(0.0) {
                by_lang[&lang] = pb;
            }
        }
    }
    is_pb
}

/// `UserDAL.checkIfPb`.
fn check_if_pb(user: &mut Value, e: &PbInput, now: f64) -> bool {
    if !e.can_get_pb() {
        return false;
    }
    let mut pbs = user["personalBests"].clone();
    let mut lb = user["lbPersonalBests"].clone();
    if !lb.is_object() {
        lb = json!({ "time": {} });
    }
    // upstream only writes back when it is a PB
    let is_pb = check_and_update_pb(&mut pbs, Some(&mut lb), e, now);
    if is_pb {
        user["personalBests"] = pbs;
        user["lbPersonalBests"] = lb;
    }
    is_pb
}

/// `UserDAL.checkIfTagPb`: the ids of the result's tags it is a PB for.
pub fn check_if_tag_pb(user: &mut Value, e: &PbInput, now: f64) -> Vec<String> {
    if !user["tags"].as_array().is_some_and(|t| !t.is_empty()) || !e.can_get_pb() {
        return vec![];
    }
    let mut ret = vec![];
    for tag in user["tags"].as_array_mut().into_iter().flatten() {
        let id = tag["_id"].as_str().unwrap_or_default().to_string();
        if !e.tags.contains(&id) {
            continue;
        }
        let mut pbs = tag["personalBests"].clone();
        if check_and_update_pb(&mut pbs, None, e, now) {
            tag["personalBests"] = pbs;
            ret.push(id);
        }
    }
    ret
}

/// `UserDAL.updateStreak`: returns the new streak length.
fn update_streak(user: &mut Value, timestamp: f64, now: f64) -> f64 {
    let s = &user["streak"];
    let last = s["lastResultTimestamp"].as_f64().unwrap_or(0.0);
    let mut length = s["length"].as_f64().unwrap_or(0.0);
    let mut max_length = s["maxLength"].as_f64().unwrap_or(0.0);
    let hour_offset = s["hourOffset"].as_f64();
    let offset = hour_offset.unwrap_or(0.0);
    if engine::xp::is_yesterday(last, offset, now) {
        length += 1.0;
    } else if !engine::xp::is_today(last, offset, now) {
        length = 1.0;
    }
    if length > max_length {
        max_length = length;
    }
    let mut streak = json!({
        "lastResultTimestamp": timestamp as i64,
        "length": length as i64,
        "maxLength": max_length as i64,
    });
    if let Some(h) = hour_offset.filter(|h| *h != 0.0) {
        streak["hourOffset"] = json_number(h);
    }
    user["streak"] = streak;
    length
}

fn add_number(doc: &mut Value, key: &str, by: f64) {
    let v = doc[key].as_f64().unwrap_or(0.0) + by;
    doc[key] = json_number(v);
}

/// `buildDbResult`: the stored result, with default values omitted.
fn build_db_result(raw: &Value, e: &CompletedEvent, id: &str, name: &str, is_pb: bool) -> Value {
    let mut r = Map::new();
    r.insert("_id".into(), json!(id));
    for key in [
        "uid", "wpm", "rawWpm", "charStats", "acc", "mode", "mode2", "quoteLength", "timestamp", "restartCount",
        "incompleteTestSeconds", "testDuration", "afkDuration", "tags", "consistency", "keyConsistency", "chartData",
        "language", "lazyMode", "difficulty", "funbox", "numbers", "punctuation",
    ] {
        if let Some(v) = raw.get(key) {
            r.insert(key.into(), v.clone());
        }
    }
    r.insert("isPb".into(), json!(is_pb));
    r.insert("bailedOut".into(), json!(e.bailed_out));
    r.insert("blindMode".into(), json!(e.blind_mode));
    r.insert("name".into(), json!(name));
    let drop = [
        ("bailedOut", !e.bailed_out),
        ("blindMode", !e.blind_mode),
        ("lazyMode", !e.lazy_mode),
        ("difficulty", e.difficulty == "normal"),
        ("funbox", e.funbox.is_empty()),
        ("language", e.language == "english"),
        ("numbers", !e.numbers),
        ("punctuation", !e.punctuation),
        ("quoteLength", e.mode != "quote"),
        ("restartCount", e.restart_count == 0.0),
        ("incompleteTestSeconds", e.incomplete_test_seconds == 0.0),
        ("afkDuration", e.afk_duration == 0.0),
        ("tags", e.tags.is_empty()),
        ("isPb", !is_pb),
    ];
    for (key, omit) in drop {
        if omit {
            r.remove(key);
        }
    }
    Value::Object(r)
}

/// `POST /results`: `addResult`.
pub async fn add(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    let cfg = &state.configuration;
    if !cfg["results"]["savingEnabled"].as_bool().unwrap_or(false) {
        return Err(ApiError::new(503, "Results are not being saved at this time."));
    }
    let uid = auth.uid;
    let conn = state.db.conn();
    let Some(row) = crate::db::user_by_uid(&conn, &uid)? else {
        return Err(ApiError::new(404, "User not found"));
    };
    let mut user = row.doc;
    if user["needsToChangeName"].as_bool() == Some(true) {
        return Err(ApiError::new(403, "Please change your name before submitting a result"));
    }

    let mut e = CompletedEvent::parse(&body).map_err(ApiError::validation)?;
    let mut raw = body["result"].clone();
    e.uid = uid.clone();
    raw["uid"] = json!(uid);
    let lb_opt_out = user["lbOptOut"].as_bool() == Some(true);

    if e.is_too_short() {
        return Err(status(460, "Test too short"));
    }
    if !lb_opt_out && e.acc < 75.0 {
        return Err(ApiError::new(400, "Accuracy too low"));
    }

    let result_hash = e.hash.clone();
    if cfg["results"]["objectHashCheckEnabled"].as_bool().unwrap_or(false) {
        let mut to_hash = raw.clone();
        to_hash.as_object_mut().map(|o| o.remove("hash"));
        if engine::object_hash::object_hash(&to_hash) != result_hash {
            return Err(status(461, "Incorrect result hash"));
        }
    }

    let unique: std::collections::HashSet<_> = e.funbox.iter().collect();
    if unique.len() != e.funbox.len() {
        return Err(ApiError::new(400, "Duplicate funboxes"));
    }
    if !engine::funbox::check_compatibility(&e.funbox, None) {
        return Err(ApiError::new(400, "Impossible funbox combination"));
    }

    let key_spacing_stats = key_stats(e.key_spacing.value());
    let key_duration_stats = key_stats(e.key_duration.value());

    let last_result_timestamp: Option<f64> = conn
        .query_row("SELECT timestamp FROM results WHERE uid = ?1 ORDER BY timestamp DESC LIMIT 1", params![uid], |r| r.get::<_, i64>(0))
        .optional()?
        .map(|t| t as f64);

    if last_result_timestamp.is_none() {
        e.incomplete_test_seconds = 0.0;
        e.incomplete_tests.clear();
        raw["incompleteTestSeconds"] = json!(0);
        raw["incompleteTests"] = json!([]);
    }

    let now = now_ms();
    let timestamp = (now / 1000.0).floor() * 1000.0;
    e.timestamp = timestamp;
    raw["timestamp"] = json_number(timestamp);

    let added_at = user["addedAt"].as_f64().unwrap_or(0.0);
    let spacing_base = last_result_timestamp.unwrap_or(added_at - FIRST_RESULT_GRACE_MS);
    let earliest_possible = spacing_base + e.test_duration * 1000.0 + e.incomplete_test_seconds * 1000.0;
    if timestamp < earliest_possible - 1000.0 {
        return Err(status(462, "Invalid result spacing"));
    }

    let verified = user["verified"].as_bool() == Some(true);
    // the bot check: upstream's anticheat then validates the key data, here
    // only its presence is checked
    if e.mode == "time"
        && e.wpm > 130.0
        && e.test_duration < 122.0
        && !verified
        && !lb_opt_out
        && (key_spacing_stats.is_none() || key_duration_stats.is_none())
    {
        return Err(status(464, "Missing key data"));
    }

    let last_hashes_cfg = &cfg["users"]["lastHashesCheck"];
    if last_hashes_cfg["enabled"].as_bool().unwrap_or(false) {
        let mut hashes: Vec<String> =
            user["lastReultHashes"].as_array().map(|a| a.iter().filter_map(|h| h.as_str().map(String::from)).collect()).unwrap_or_default();
        if hashes.contains(&result_hash) {
            return Err(status(466, "Duplicate result"));
        }
        hashes.insert(0, result_hash.clone());
        hashes.truncate(last_hashes_cfg["maxHashes"].as_u64().unwrap_or(0) as usize);
        user["lastReultHashes"] = json!(hashes);
    }

    let pb_input = PbInput::from_event(&e);
    let (is_pb, tag_pbs) =
        if e.bailed_out { (false, vec![]) } else { (check_if_pb(&mut user, &pb_input, now), check_if_tag_pb(&mut user, &pb_input, now)) };

    // eligibility uses the stats from before this result
    let min_time_typing = crate::leaderboards::min_time_typing(cfg);
    let eligible = crate::leaderboards::user_eligible(&user, min_time_typing);

    let afk = e.afk_duration;
    let typed_seconds = e.test_duration + e.incomplete_test_seconds - afk;
    add_number(&mut user, "startedTests", e.restart_count + 1.0);
    add_number(&mut user, "completedTests", 1.0);
    add_number(&mut user, "timeTyping", typed_seconds);
    crate::public::update_stats(&conn, e.restart_count, typed_seconds)?;

    let stop_on_letter_triggered = e.stop_on_letter && e.acc < 100.0;
    let valid_result_criteria = can_funbox_get_pb(&e.funbox) && !e.bailed_out && eligible && !stop_on_letter_triggered;
    let mut daily_leaderboard_rank = -1;
    if valid_result_criteria {
        let mut entry = Map::new();
        entry.insert("wpm".into(), json_number(e.wpm));
        entry.insert("raw".into(), json_number(e.raw_wpm));
        entry.insert("acc".into(), json_number(e.acc));
        entry.insert("consistency".into(), json_number(e.consistency));
        entry.insert("timestamp".into(), json_number(timestamp));
        if let Some(rank) = crate::leaderboards::daily_add(&conn, cfg, &e.language, &e.mode, &e.mode2, entry, &user, &uid, now)? {
            daily_leaderboard_rank = rank;
        }
    }

    let streak = update_streak(&mut user, timestamp, now);
    // the 365 day streak badge (id 14), unless it is owned or waiting in the inbox
    let badge_waiting_in_inbox = user["inbox"].as_array().into_iter().flatten().any(|m| {
        m["rewards"].as_array().into_iter().flatten().any(|r| r["type"] == "badge" && r["item"]["id"] == 14)
    });
    let has_badge = user["inventory"]["badges"].as_array().into_iter().flatten().any(|b| b["id"] == 14);
    if streak >= 365.0 && !has_badge && !badge_waiting_in_inbox {
        let mail = crate::inbox::build_monkey_mail(
            "Badge",
            "Congratulations for reaching a 365 day streak! You have been awarded a special badge. Now, go touch some grass.",
            vec![json!({ "type": "badge", "item": { "id": 14 } })],
        );
        crate::inbox::push_mail(&mut user, vec![mail], cfg);
    }

    let xp_cfg = state.xp_config();
    let xp = engine::xp::calculate_xp(
        &engine::xp::XpInput {
            mode: serde_json::from_value(json!(e.mode)).unwrap_or(engine::config::Mode::Time),
            acc: e.acc,
            test_duration: e.test_duration,
            incomplete_test_seconds: e.incomplete_test_seconds,
            incomplete_tests: e.incomplete_tests.iter().map(|t| (t.acc, t.seconds)).collect(),
            afk_duration: e.afk_duration,
            char_stats: e.char_stats,
            punctuation: e.punctuation,
            numbers: e.numbers,
            funbox: e.funbox.clone(),
        },
        &xp_cfg,
        last_result_timestamp,
        user["xp"].as_f64().unwrap_or(0.0),
        streak,
        now,
    );
    if xp.xp.is_nan() || xp.xp < 0.0 {
        return Err(ApiError::new(500, "Calculated XP is invalid"));
    }

    let mut weekly_xp_leaderboard_rank = -1;
    if eligible
        && xp.xp > 0.0
        && let Some(rank) = crate::leaderboards::weekly_xp_add(&conn, cfg, &user, &uid, xp.xp, typed_seconds, now)?
    {
        weekly_xp_leaderboard_rank = rank;
    }

    let id = object_id(now);
    let name = user["name"].as_str().unwrap_or_default().to_string();
    let mut db_result = build_db_result(&raw, &e, &id, &name, is_pb);
    if let Some((average, sd)) = key_spacing_stats {
        db_result["keySpacingStats"] = json!({ "average": json_number(round_to2(average)), "sd": json_number(round_to2(sd)) });
    }
    if let Some((average, sd)) = key_duration_stats {
        db_result["keyDurationStats"] = json!({ "average": json_number(round_to2(average)), "sd": json_number(round_to2(sd)) });
    }

    add_number(&mut user, "xp", xp.xp);

    // incrementTestActivity
    if user["testActivity"].is_object() {
        let (year, day) = crate::results_year(timestamp);
        let year_key = year.to_string();
        if !user["testActivity"][&year_key].is_array() {
            user["testActivity"][&year_key] = json!([]);
        }
        let days = user["testActivity"][&year_key].as_array_mut().unwrap();
        if days.len() < day {
            days.resize(day, Value::Null);
        }
        days[day - 1] = json!(days[day - 1].as_i64().unwrap_or(0) + 1);
    }

    conn.execute(
        "INSERT INTO results (id, uid, timestamp, doc) VALUES (?1, ?2, ?3, ?4)",
        params![id, uid, timestamp as i64, db_result.to_string()],
    )?;
    crate::db::save_user_doc(&conn, &uid, &user)?;

    let mut data = json!({
        "isPb": is_pb,
        "tagPbs": tag_pbs,
        "insertedId": id,
        "xp": json_number(xp.xp),
        "dailyXpBonus": xp.daily_bonus,
        "xpBreakdown": xp.breakdown.to_json(),
        "streak": json_number(streak),
    });
    if daily_leaderboard_rank != -1 {
        data["dailyLeaderboardRank"] = json!(daily_leaderboard_rank);
    }
    if weekly_xp_leaderboard_rank != -1 {
        data["weeklyXpLeaderboardRank"] = json!(weekly_xp_leaderboard_rank);
    }
    Result::Ok(Ok("Result saved", data))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GetQuery {
    on_or_after_timestamp: Option<f64>,
    offset: Option<u32>,
    limit: Option<u32>,
}

/// `ResultMinified`: without `name`, key stats and chart data.
fn minify(mut r: Value) -> Value {
    if let Some(o) = r.as_object_mut() {
        for k in ["name", "keySpacingStats", "keyDurationStats", "chartData"] {
            o.remove(k);
        }
    }
    r
}

/// `GET /results`: `getResults`.
pub async fn get(State(state): State<Arc<AppState>>, auth: crate::api::ApeAuth, Query(q): Query<GetQuery>) -> ApiResult {
    let cfg = &state.configuration["results"];
    let max_limit = cfg["limits"]["regularUser"].as_u64().unwrap_or(1000) as u32;
    let offset = q.offset.unwrap_or(0);
    let mut limit = q.limit.unwrap_or_else(|| (cfg["maxBatchSize"].as_u64().unwrap_or(1000) as u32).min(max_limit));
    if limit > 1000 {
        return Err(ApiError::validation(vec!["\"limit\" Number must be less than or equal to 1000".into()]));
    }
    if limit + offset > max_limit {
        if offset < max_limit {
            limit = max_limit - offset;
        } else {
            return Err(ApiError::new(422, format!("Max results limit of {max_limit} exceeded.")));
        }
    }
    let after = q.on_or_after_timestamp.filter(|t| t.is_finite()).unwrap_or(f64::MIN) as i64;
    let conn = state.db.conn();
    let mut stmt = conn.prepare(
        "SELECT doc FROM results WHERE uid = ?1 AND timestamp >= ?2 ORDER BY timestamp DESC LIMIT ?3 OFFSET ?4",
    )?;
    let rows = stmt
        .query_map(params![auth.uid, after, limit, offset], |r| r.get::<_, String>(0))?
        .filter_map(|r| r.ok())
        .map(|s| minify(crate::db::parse(s)))
        .collect::<Vec<_>>();
    Result::Ok(Ok("Results retrieved", Value::Array(rows)))
}

fn one(state: &AppState, uid: &str, id: Option<&str>) -> Result<Value, ApiError> {
    let conn = state.db.conn();
    let doc: Option<String> = match id {
        Some(id) => conn.query_row("SELECT doc FROM results WHERE uid = ?1 AND id = ?2", params![uid, id], |r| r.get(0)).optional()?,
        None => conn
            .query_row("SELECT doc FROM results WHERE uid = ?1 ORDER BY timestamp DESC LIMIT 1", params![uid], |r| r.get(0))
            .optional()?,
    };
    doc.map(crate::db::parse).ok_or_else(|| ApiError::new(404, "Result not found"))
}

/// `GET /results/id/:resultId`.
pub async fn get_by_id(State(state): State<Arc<AppState>>, auth: crate::api::ApeAuth, Path(id): Path<String>) -> ApiResult {
    Result::Ok(Ok("Result retrieved", one(&state, &auth.uid, Some(&id))?))
}

/// `GET /results/last`.
pub async fn get_last(State(state): State<Arc<AppState>>, auth: crate::api::ApeAuth) -> ApiResult {
    Result::Ok(Ok("Result retrieved", one(&state, &auth.uid, None)?))
}
