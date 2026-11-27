//! `/connections` (friends): ports of `controllers/connections.ts` and
//! `dal/connections.ts`, plus `GET /users/friends` (`UserDAL.getFriends`).
//! Upstream keeps connections in a MongoDB collection with a unique `key`
//! (the two uids, sorted and joined with `/`); here they are rows of the
//! `connections` table with the same unique key.

use std::cmp::Ordering;
use std::sync::Arc;

use axum::extract::{Path, State};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{json, Map, Value};

use crate::api::{check_id, now_ms, object_id, ApiError, ApiResult, Auth, Body, Ok, Q};
use crate::AppState;

const STATUSES: [&str; 3] = ["pending", "accepted", "blocked"];
const TYPES: [&str; 2] = ["incoming", "outgoing"];

/// `requireConfiguration: connections.enabled`.
fn enabled(state: &AppState) -> Result<(), ApiError> {
    if state.configuration["connections"]["enabled"].as_bool() != Some(true) {
        return Err(ApiError::new(503, "Connections are not available at this time."));
    }
    Result::Ok(())
}

/// zod's name for a JSON value's type, for "Expected …, received …".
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

/// The zod issue for `.strict()` objects with extra keys.
fn unrecognized<'a>(keys: impl Iterator<Item = &'a String>, allowed: &[&str], errors: &mut Vec<String>) {
    let extra: Vec<String> = keys.filter(|k| !allowed.contains(&k.as_str())).map(|k| format!("'{k}'")).collect();
    if !extra.is_empty() {
        errors.push(format!("Unrecognized key(s) in object: {}", extra.join(", ")));
    }
}

fn done(errors: Vec<String>) -> Result<(), ApiError> {
    if errors.is_empty() { Result::Ok(()) } else { Err(ApiError::validation(errors)) }
}

/// A connection as the API returns it: `key` omitted, `_id` kept.
fn from_row(r: &Row) -> rusqlite::Result<Value> {
    Result::Ok(json!({
        "_id": r.get::<_, String>(0)?,
        "initiatorUid": r.get::<_, String>(1)?,
        "initiatorName": r.get::<_, String>(2)?,
        "receiverUid": r.get::<_, String>(3)?,
        "receiverName": r.get::<_, String>(4)?,
        "lastModified": r.get::<_, i64>(5)?,
        "status": r.get::<_, String>(6)?,
    }))
}

const COLUMNS: &str = "id, initiator_uid, initiator_name, receiver_uid, receiver_name, last_modified, status";

/// `getKey`: both uids, sorted.
fn key(a: &str, b: &str) -> String {
    let mut ids = [a, b];
    ids.sort();
    ids.join("/")
}

// ---------------------------------------------------------------------------
// GET /connections

/// `GetConnectionsQuerySchema` (with ts-rest's `jsonQuery`): each of
/// `status` and `type` is one value or a list (repeated, or a JSON array).
/// `(status, type)`, each `None` when absent.
type ConnectionsQuery = (Option<Vec<String>>, Option<Vec<String>>);

fn parse_query(pairs: Vec<(String, String)>) -> Result<ConnectionsQuery, ApiError> {
    let mut fields: Map<String, Value> = Map::new();
    for (k, v) in pairs {
        let (k, list) = match k.strip_suffix("[]") {
            Some(k) => (k.to_string(), true),
            None => (k, false),
        };
        // jsonQuery: values that parse as JSON are JSON
        let v = serde_json::from_str::<Value>(&v).unwrap_or(Value::String(v));
        match fields.get_mut(&k) {
            Some(Value::Array(a)) => a.push(v),
            Some(prev) => *prev = json!([prev.clone(), v]),
            None => {
                fields.insert(k, if list { json!([v]) } else { v });
            }
        }
    }
    let mut errors = vec![];
    let mut field = |name: &str, allowed: &[&str]| -> Option<Vec<String>> {
        let ok = |v: &Value| v.as_str().is_some_and(|s| allowed.contains(&s));
        match fields.get(name) {
            None => None,
            Some(Value::Array(a)) if a.iter().all(ok) => Some(a.iter().map(|v| v.as_str().unwrap_or_default().to_string()).collect()),
            Some(v) if ok(v) => Some(vec![v.as_str().unwrap_or_default().to_string()]),
            Some(_) => {
                errors.push(format!("\"{name}\" Invalid input"));
                None
            }
        }
    };
    let status = field("status", &STATUSES);
    let types = field("type", &TYPES);
    unrecognized(fields.keys(), &["status", "type"], &mut errors);
    done(errors)?;
    Result::Ok((status, types))
}

/// `GET /connections`: `getConnections`.
pub async fn get(State(state): State<Arc<AppState>>, auth: Auth, Q(pairs): Q<Vec<(String, String)>>) -> ApiResult {
    enabled(&state)?;
    let (status, types) = parse_query(pairs)?;
    let has = |t: &str| types.as_ref().is_none_or(|ts| ts.iter().any(|x| x == t));
    let mut or = vec![];
    if has("outgoing") {
        or.push("initiator_uid = ?1");
    }
    if has("incoming") {
        or.push("receiver_uid = ?1");
    }
    if or.is_empty() {
        eprintln!("getConnections: Missing filter");
        return Err(ApiError::new(500, "Internal server error"));
    }
    let mut sql = format!("SELECT {COLUMNS} FROM connections WHERE ({})", or.join(" OR "));
    let mut args: Vec<String> = vec![auth.uid.clone()];
    if let Some(status) = &status {
        let marks: Vec<String> = (0..status.len()).map(|i| format!("?{}", i + 2)).collect();
        sql.push_str(&format!(" AND status IN ({})", if marks.is_empty() { "NULL".to_string() } else { marks.join(", ") }));
        args.extend(status.iter().cloned());
    }
    sql.push_str(" ORDER BY rowid");
    let conn = state.db.conn();
    let mut stmt = conn.prepare(&sql)?;
    let list: Vec<Value> = stmt.query_map(rusqlite::params_from_iter(args.iter()), from_row)?.collect::<Result<_, _>>()?;
    Result::Ok(Ok("Connections retrieved", Value::Array(list)))
}

// ---------------------------------------------------------------------------
// POST /connections

/// `POST /connections` with `{receiverName}`: `createConnection`.
pub async fn create(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    enabled(&state)?;
    let mut errors = vec![];
    let Some(o) = body.as_object() else {
        return Err(ApiError::validation(vec![format!("Expected object, received {}", type_name(&body))]));
    };
    match o.get("receiverName") {
        Some(Value::String(_)) => {}
        None => errors.push("\"receiverName\" Required".into()),
        Some(v) => errors.push(format!("\"receiverName\" Expected string, received {}", type_name(v))),
    }
    unrecognized(o.keys(), &["receiverName"], &mut errors);
    done(errors)?;
    let receiver_name = o["receiverName"].as_str().unwrap_or_default();
    let max_per_user = state.configuration["connections"]["maxPerUser"].as_i64().unwrap_or(0);

    let conn = state.db.conn();
    // UserDAL.getUserByName: case-insensitive
    let Some(receiver) = crate::db::user_by_name(&conn, receiver_name)? else {
        return Err(ApiError::new(404, "User not found"));
    };
    if receiver.uid == auth.uid {
        return Err(ApiError::new(400, "You cannot be your own friend, sorry."));
    }
    let Some(initiator) = crate::db::user_by_uid(&conn, &auth.uid)? else {
        return Err(ApiError::new(404, "User not found"));
    };
    let name = |doc: &Value| doc["name"].as_str().unwrap_or_default().to_string();
    let (initiator_name, receiver_name) = (name(&initiator.doc), name(&receiver.doc));

    let count: i64 = conn.query_row("SELECT COUNT(*) FROM connections WHERE initiator_uid = ?1", params![auth.uid], |r| r.get(0))?;
    if count >= max_per_user {
        return Err(ApiError::new(409, "Maximum number of connections reached"));
    }
    let key = key(&auth.uid, &receiver.uid);
    let existing: Option<String> = conn.query_row("SELECT status FROM connections WHERE key = ?1", params![key], |r| r.get(0)).optional()?;
    if let Some(status) = existing {
        // upstream reads the duplicate with `projection: {status: 1}`, so
        // `existing.initiatorUid` is never the initiator's: a blocked
        // connection always reads "blocked by receiver"
        let message = match status.as_str() {
            "accepted" => "Connection already exists",
            "pending" => "Connection request already sent",
            "blocked" => "Connection blocked by receiver",
            _ => "Duplicate connection",
        };
        return Err(ApiError::new(409, message));
    }
    let now = now_ms() as i64;
    let id = object_id(now as f64);
    conn.execute(
        "INSERT INTO connections (id, key, initiator_uid, initiator_name, receiver_uid, receiver_name, last_modified, status)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending')",
        params![id, key, auth.uid, initiator_name, receiver.uid, receiver_name, now],
    )?;
    Result::Ok(Ok(
        "Connection created",
        json!({
            "_id": id,
            "initiatorUid": auth.uid,
            "initiatorName": initiator_name,
            "receiverUid": receiver.uid,
            "receiverName": receiver_name,
            "lastModified": now,
            "status": "pending",
        }),
    ))
}

// ---------------------------------------------------------------------------
// DELETE / PATCH /connections/:id

fn not_found() -> ApiError {
    ApiError::new(404, "No permission or connection not found")
}

/// `DELETE /connections/:id`: the receiver may delete any connection, the
/// initiator only pending or accepted ones (not one they were blocked from).
pub async fn remove(State(state): State<Arc<AppState>>, auth: Auth, Path(id): Path<String>) -> ApiResult {
    enabled(&state)?;
    check_id("id", &id)?;
    let n = state.db.conn().execute(
        "DELETE FROM connections WHERE id = ?1 AND (receiver_uid = ?2 OR (initiator_uid = ?2 AND status IN ('accepted', 'pending')))",
        params![id, auth.uid],
    )?;
    if n == 0 {
        return Err(not_found());
    }
    Result::Ok(Ok("Connection deleted", Value::Null))
}

/// `PATCH /connections/:id` with `{status: "accepted" | "blocked"}`: only
/// the receiver may.
pub async fn update(State(state): State<Arc<AppState>>, auth: Auth, Path(id): Path<String>, Body(body): Body<Value>) -> ApiResult {
    enabled(&state)?;
    check_id("id", &id)?;
    let Some(o) = body.as_object() else {
        return Err(ApiError::validation(vec![format!("Expected object, received {}", type_name(&body))]));
    };
    let mut errors = vec![];
    match o.get("status") {
        Some(Value::String(s)) if s == "accepted" || s == "blocked" => {}
        Some(Value::String(s)) => {
            errors.push(format!("\"status\" Invalid enum value. Expected 'accepted' | 'blocked', received '{s}'"));
        }
        None => errors.push("\"status\" Required".into()),
        Some(v) => errors.push(format!("\"status\" Expected 'accepted' | 'blocked', received {}", type_name(v))),
    }
    unrecognized(o.keys(), &["status"], &mut errors);
    done(errors)?;
    let n = state.db.conn().execute(
        "UPDATE connections SET status = ?3, last_modified = ?4 WHERE id = ?1 AND receiver_uid = ?2",
        params![id, auth.uid, o["status"].as_str().unwrap_or_default(), now_ms() as i64],
    )?;
    if n == 0 {
        return Err(not_found());
    }
    Result::Ok(Ok("Connection updated", Value::Null))
}

// ---------------------------------------------------------------------------
// used elsewhere

/// `ConnectionsDal.updateName`.
pub fn update_name(conn: &Connection, uid: &str, name: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE connections SET initiator_name = ?2 WHERE initiator_uid = ?1", params![uid, name])?;
    conn.execute("UPDATE connections SET receiver_name = ?2 WHERE receiver_uid = ?1", params![uid, name])?;
    Result::Ok(())
}

/// `ConnectionsDal.deleteByUid`.
pub fn delete_by_uid(conn: &Connection, uid: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM connections WHERE initiator_uid = ?1 OR receiver_uid = ?1", params![uid]).map(|_| ())
}

/// A user in `aggregateWithAcceptedConnections`: a friend with their
/// connection's id and `lastModified`, or the user themself.
pub struct Member {
    pub uid: String,
    pub connection: Option<(String, i64)>,
}

/// The first stages of `aggregateWithAcceptedConnections`: every accepted
/// connection's other user, in storage order, then the user themself.
/// Like upstream (whose `$group` emits nothing for no input), a user
/// without accepted connections gets an empty list, not just themself.
pub fn accepted_members(conn: &Connection, uid: &str) -> rusqlite::Result<Vec<Member>> {
    let mut stmt = conn.prepare(
        "SELECT id, last_modified, CASE WHEN receiver_uid = ?1 THEN initiator_uid ELSE receiver_uid END
         FROM connections WHERE status = 'accepted' AND (initiator_uid = ?1 OR receiver_uid = ?1) ORDER BY rowid",
    )?;
    let mut members: Vec<Member> = stmt
        .query_map(params![uid], |r| Result::Ok(Member { uid: r.get(2)?, connection: Some((r.get(0)?, r.get(1)?)) }))?
        .collect::<Result<_, _>>()?;
    if !members.is_empty() {
        members.push(Member { uid: uid.to_string(), connection: None });
    }
    Result::Ok(members)
}

/// `ConnectionsDal.getFriendsUids`: the uids of the user's accepted
/// connections and the user (empty without accepted connections).
pub fn friends_uids(conn: &Connection, uid: &str) -> rusqlite::Result<Vec<String>> {
    let mut out: Vec<String> = vec![];
    let mut stmt =
        conn.prepare("SELECT initiator_uid, receiver_uid FROM connections WHERE status = 'accepted' AND (initiator_uid = ?1 OR receiver_uid = ?1)")?;
    let rows = stmt.query_map(params![uid], |r| Result::Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (a, b) = row?;
        for u in [a, b] {
            if !out.contains(&u) {
                out.push(u);
            }
        }
    }
    Result::Ok(out)
}

// ---------------------------------------------------------------------------
// GET /users/friends

/// MongoDB's comparison order for the values `$gte` sees: missing and null,
/// then numbers, strings, objects, arrays, booleans.
fn bson_cmp(a: &Value, b: &Value) -> Ordering {
    let rank = |v: &Value| match v {
        Value::Null => 0,
        Value::Number(_) => 1,
        Value::String(_) => 2,
        Value::Object(_) => 3,
        Value::Array(_) => 4,
        Value::Bool(_) => 5,
    };
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64().unwrap_or(0.0).total_cmp(&y.as_f64().unwrap_or(0.0)),
        (Value::String(x), Value::String(y)) => x.cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => rank(a).cmp(&rank(b)),
    }
}

/// The `$reduce` picking a mode's best PB: the last one with the highest
/// wpm; `{}` for an empty list, `None` when there is no list.
fn top_pb(pbs: &Value) -> Option<Value> {
    let list = pbs.as_array()?;
    let mut best = json!({});
    for pb in list {
        if bson_cmp(&pb["wpm"], &best["wpm"]) != Ordering::Less {
            best = pb.clone();
        }
    }
    Some(best)
}

/// One `getFriends` entry, from the user document.
fn friend_entry(user: &Value, uid: &str, connection: &Option<(String, i64)>, premium_enabled: bool) -> Value {
    let mut m = Map::new();
    m.insert("uid".into(), json!(uid));
    if let Some((id, last_modified)) = connection {
        m.insert("connectionId".into(), json!(id));
        m.insert("lastModified".into(), json!(last_modified));
    }
    for k in ["name", "discordId", "discordAvatar", "startedTests", "completedTests", "timeTyping", "xp"] {
        if let Some(v) = user.get(k) {
            m.insert(k.into(), v.clone());
        }
    }
    if let Some(streak) = user.get("streak").and_then(Value::as_object) {
        let picked: Map<String, Value> =
            streak.iter().filter(|(k, _)| *k == "length" || *k == "maxLength").map(|(k, v)| (k.clone(), v.clone())).collect();
        m.insert("streak".into(), Value::Object(picked));
    }
    for k in ["banned", "lbOptOut"] {
        if let Some(v) = user.get(k) {
            m.insert(k.into(), v.clone());
        }
    }
    for (field, mode2) in [("top15", "15"), ("top60", "60")] {
        if let Some(top) = top_pb(&user["personalBests"]["time"][mode2]) {
            m.insert(field.into(), top);
        }
    }
    let badge = user["inventory"]["badges"].as_array().and_then(|b| b.iter().find(|b| b["selected"] == true)).map(|b| &b["id"]);
    if let Some(id) = badge.filter(|id| !id.is_null()) {
        m.insert("badgeId".into(), id.clone());
    }
    if premium_enabled {
        let exp = &user["premium"]["expirationTimestamp"];
        if exp.as_f64() == Some(-1.0) || exp.as_f64().is_some_and(|e| e > now_ms()) {
            m.insert("isPremium".into(), json!(true));
        }
    }
    Value::Object(m)
}

/// `GET /users/friends`: `getFriends`.
pub async fn get_friends(State(state): State<Arc<AppState>>, auth: Auth) -> ApiResult {
    enabled(&state)?;
    let premium_enabled = state.configuration["users"]["premium"]["enabled"].as_bool() == Some(true);
    let conn = state.db.conn();
    let mut friends = vec![];
    for member in accepted_members(&conn, &auth.uid)? {
        // `$match: {result: {$ne: []}}`: deleted users are skipped
        if let Some(user) = crate::db::user_by_uid(&conn, &member.uid)? {
            friends.push(friend_entry(&user.doc, &member.uid, &member.connection, premium_enabled));
        }
    }
    Result::Ok(Ok("Friends retrieved", Value::Array(friends)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_pb_is_the_last_highest() {
        let pbs = json!([{"wpm": 85, "n": 1}, {"wpm": 90, "n": 2}, {"wpm": 90, "n": 3}, {"wpm": 70}]);
        assert_eq!(top_pb(&pbs), Some(json!({"wpm": 90, "n": 3})));
        assert_eq!(top_pb(&json!([])), Some(json!({})));
        assert_eq!(top_pb(&Value::Null), None);
    }

    #[test]
    fn query_forms() {
        let q = |s: &[(&str, &str)]| parse_query(s.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect());
        let (s, t) = q(&[("status", "accepted")]).unwrap();
        assert_eq!((s, t), (Some(vec!["accepted".to_string()]), None));
        let (s, _) = q(&[("status", "accepted"), ("status", "blocked")]).unwrap();
        assert_eq!(s.unwrap().len(), 2);
        let (s, _) = q(&[("status", "[\"pending\"]")]).unwrap();
        assert_eq!(s.unwrap(), vec!["pending"]);
        let e = q(&[("status", "nope"), ("foo", "1")]).unwrap_err();
        assert_eq!(e.validation_errors.unwrap(), vec!["\"status\" Invalid input", "Unrecognized key(s) in object: 'foo'"]);
    }
}
