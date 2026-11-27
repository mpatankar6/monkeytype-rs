//! `/users/inbox`: ports of `getInbox` and `updateInbox` (controllers and
//! `dal/user.ts`), `addToInbox`/`addToInboxBulk` and `utils/monkey-mail.ts`'s
//! `buildMonkeyMail`. The inbox is the user document's `inbox` array of
//! `MonkeyMail`s, newest first.

use std::collections::HashSet;
use std::sync::Arc;

use axum::extract::State;
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::api::{now_ms, ApiError, ApiResult, Auth, Body, Ok};
use crate::validate::{is_uuid, type_name, unrecognized_keys};
use crate::AppState;
use engine::js::json_number;

/// `uuid.v4()`.
pub fn uuid_v4() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("no system randomness");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// `buildMonkeyMail`: a new, unread mail. `rewards` are `{type: "xp", item:
/// number}` or `{type: "badge", item: {id, ...}}`.
pub fn build_monkey_mail(subject: &str, body: &str, rewards: Vec<Value>) -> Value {
    json!({
        "id": uuid_v4(),
        "subject": subject,
        "body": body,
        "timestamp": now_ms() as i64,
        "read": false,
        "rewards": rewards,
    })
}

/// `configuration.users.inbox`: `(enabled, maxMail)`.
pub fn inbox_config(configuration: &Value) -> (bool, usize) {
    let c = &configuration["users"]["inbox"];
    (c["enabled"].as_bool() == Some(true), c["maxMail"].as_u64().unwrap_or(0) as usize)
}

/// `$push: {inbox: {$each: mail, $position: 0, $slice: maxMail}}` on a user
/// document: prepends, then keeps the newest `maxMail`. Does nothing when
/// the inbox is switched off.
pub fn push_mail(user: &mut Value, mail: Vec<Value>, configuration: &Value) {
    let (enabled, max_mail) = inbox_config(configuration);
    if !enabled {
        return;
    }
    let mut inbox = mail;
    inbox.extend(user["inbox"].as_array().cloned().unwrap_or_default());
    inbox.truncate(max_mail);
    user["inbox"] = Value::Array(inbox);
}

/// `UserDAL.addToInbox` / `addToInboxBulk`: a missing user is skipped.
pub fn add_to_inbox(conn: &Connection, uid: &str, mail: Vec<Value>, configuration: &Value) -> rusqlite::Result<()> {
    if !inbox_config(configuration).0 {
        return Result::Ok(());
    }
    if let Some(row) = crate::db::user_by_uid(conn, uid)? {
        let mut user = row.doc;
        push_mail(&mut user, mail, configuration);
        crate::db::save_user_doc(conn, uid, &user)?;
    }
    Result::Ok(())
}

/// `requireConfiguration: users.inbox.enabled`.
fn enabled(state: &AppState) -> Result<(), ApiError> {
    if !inbox_config(&state.configuration).0 {
        return Err(ApiError::new(503, "Your inbox is not available at this time."));
    }
    Result::Ok(())
}

/// `GET /users/inbox`: `{inbox, maxMail}`.
pub async fn get(State(state): State<Arc<AppState>>, auth: Auth) -> ApiResult {
    enabled(&state)?;
    let Some(row) = crate::db::user_by_uid(&state.db.conn(), &auth.uid)? else {
        return Err(ApiError::new(404, "User not found"));
    };
    let inbox = row.doc["inbox"].as_array().cloned().unwrap_or_default();
    let max_mail = inbox_config(&state.configuration).1;
    Result::Ok(Ok("Inbox retrieved", json!({ "inbox": inbox, "maxMail": max_mail })))
}

/// `z.array(z.string().uuid()).min(1).optional()`.
fn mail_ids(body: &serde_json::Map<String, Value>, key: &str, errors: &mut Vec<String>) -> Vec<String> {
    match body.get(key) {
        None => vec![],
        Some(Value::Array(a)) => {
            if a.is_empty() {
                errors.push(format!("\"{key}\" Array must contain at least 1 element(s)"));
            }
            let mut ids = vec![];
            for (i, v) in a.iter().enumerate() {
                match v {
                    Value::String(s) if is_uuid(s) => ids.push(s.clone()),
                    Value::String(_) => errors.push(format!("\"{key}.{i}\" Invalid uuid")),
                    v => errors.push(format!("\"{key}.{i}\" Expected string, received {}", type_name(v))),
                }
            }
            ids
        }
        Some(v) => {
            errors.push(format!("\"{key}\" Expected array, received {}", type_name(v)));
            vec![]
        }
    }
}

/// The unique ids, in order.
fn unique(ids: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.into_iter().filter(|id| seen.insert(id.clone())).collect()
}

/// `UserDAL.updateInbox`'s `$function`: claims the rewards of unread mail
/// that is read or deleted (xp is added, badges join the inventory without
/// duplicates), removes deleted mail, sorts newest first and marks read mail
/// as read without its rewards.
pub fn apply_inbox_update(user: &mut Value, mail_to_read: Vec<String>, mail_to_delete: Vec<String>) {
    let delete_set = unique(mail_to_delete);
    // unread mail that is deleted is claimed anyway
    let read_set: Vec<String> = unique(mail_to_read).into_iter().filter(|id| !delete_set.contains(id)).collect();
    let inbox = user["inbox"].as_array().cloned().unwrap_or_default();
    let id_of = |m: &Value| m["id"].as_str().unwrap_or_default().to_string();
    let unread = |m: &&Value| m["read"].as_bool() != Some(true);

    let to_be_deleted = inbox.iter().filter(|m| delete_set.contains(&id_of(m)));
    let to_be_read: Vec<String> = inbox.iter().filter(unread).map(id_of).filter(|id| read_set.contains(id)).collect();
    let rewards: Vec<Value> = inbox
        .iter()
        .filter(|m| to_be_read.contains(&id_of(m)))
        .chain(to_be_deleted)
        .filter(unread)
        .flat_map(|m| m["rewards"].as_array().cloned().unwrap_or_default())
        .collect();
    let xp_gain: f64 = rewards.iter().filter(|r| r["type"] == "xp").filter_map(|r| r["item"].as_f64()).sum();
    let badges_to_claim = rewards.iter().filter(|r| r["type"] == "badge").map(|r| r["item"].clone());

    if !user["inventory"].is_object() {
        user["inventory"] = json!({ "badges": [] });
    }
    let current = user["inventory"]["badges"].as_array().cloned().unwrap_or_default();
    let mut seen = HashSet::new();
    let badges: Vec<Value> = current.into_iter().chain(badges_to_claim).filter(|b| seen.insert(b["id"].to_string())).collect();
    user["inventory"]["badges"] = Value::Array(badges);

    let mut new_inbox: Vec<Value> = inbox.into_iter().filter(|m| !delete_set.contains(&id_of(m))).collect();
    new_inbox.sort_by(|a, b| {
        let t = |m: &Value| m["timestamp"].as_f64().unwrap_or(0.0);
        t(b).total_cmp(&t(a))
    });
    for m in new_inbox.iter_mut().filter(|m| to_be_read.contains(&id_of(m))) {
        m["read"] = json!(true);
        m["rewards"] = json!([]);
    }
    user["inbox"] = Value::Array(new_inbox);
    user["xp"] = json_number(user["xp"].as_f64().unwrap_or(0.0) + xp_gain);
}

/// `PATCH /users/inbox` with `{mailIdsToMarkRead?, mailIdsToDelete?}`.
pub async fn update(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    enabled(&state)?;
    let Some(o) = body.as_object() else {
        return Err(ApiError::validation(vec![format!("Expected object, received {}", type_name(&body))]));
    };
    let mut errors = vec![];
    let to_delete = mail_ids(o, "mailIdsToDelete", &mut errors);
    let to_read = mail_ids(o, "mailIdsToMarkRead", &mut errors);
    unrecognized_keys(o, &["mailIdsToDelete", "mailIdsToMarkRead"], &mut errors);
    if !errors.is_empty() {
        return Err(ApiError::validation(errors));
    }
    let conn = state.db.conn();
    let Some(row) = crate::db::user_by_uid(&conn, &auth.uid)? else {
        return Err(ApiError::new(404, "User not found"));
    };
    let mut user = row.doc;
    apply_inbox_update(&mut user, to_read, to_delete);
    crate::db::save_user_doc(&conn, &auth.uid, &user)?;
    Result::Ok(Ok("Inbox updated", Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids() {
        let id = uuid_v4();
        assert!(is_uuid(&id), "{id}");
        assert_eq!(&id[14..15], "4");
        assert!(!is_uuid("not-a-uuid"));
    }

    #[test]
    fn claiming() {
        let mail = |id: &str, ts: i64, read: bool, rewards: Value| {
            json!({"id": id, "subject": "", "body": "", "timestamp": ts, "read": read, "rewards": rewards})
        };
        let mut user = json!({
            "xp": 10,
            "inventory": {"badges": [{"id": 1, "selected": true}]},
            "inbox": [
                mail("a", 1, false, json!([{"type": "xp", "item": 100}])),
                mail("b", 3, false, json!([{"type": "badge", "item": {"id": 1}}, {"type": "badge", "item": {"id": 2}}])),
                mail("c", 2, true, json!([{"type": "xp", "item": 1000}])),
                mail("d", 4, false, json!([{"type": "xp", "item": 5}])),
            ],
        });
        // "a" is read and deleted: deleting claims it, once
        apply_inbox_update(&mut user, vec!["a".into(), "b".into(), "c".into()], vec!["a".into(), "c".into()]);
        assert_eq!(user["xp"], 110);
        assert_eq!(user["inventory"]["badges"], json!([{"id": 1, "selected": true}, {"id": 2}]));
        let ids: Vec<&str> = user["inbox"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["d", "b"]);
        assert_eq!(user["inbox"][1]["read"], true);
        assert_eq!(user["inbox"][1]["rewards"], json!([]));
        assert_eq!(user["inbox"][0]["read"], false);
    }
}
