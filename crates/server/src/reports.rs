//! `POST /users/report`: ports of `reportUser` (`controllers/user.ts`) and
//! `dal/report.ts`'s `createReport`. Upstream verifies a captcha first; this
//! server has none, so the (required) `captcha` field is not checked.

use std::sync::Arc;

use axum::extract::State;
use rusqlite::params;
use serde_json::Value;

use crate::api::{now_ms, ApiError, ApiResult, Auth, Body, Ok};
use crate::validate::{type_name, unrecognized_keys};
use crate::AppState;

const REASONS: [&str; 4] = ["Inappropriate name", "Inappropriate bio", "Inappropriate social links", "Suspected cheating"];

/// `ReportUserCommentSchema`: `string().regex(/^([.]|[^/<>])+$/).max(250)
/// .optional().or(string().length(0))`.
pub(crate) fn check_comment(comment: Option<&Value>, errors: &mut Vec<String>) {
    match comment {
        None => {}
        Some(Value::String(s)) if s.is_empty() => {}
        Some(Value::String(s)) => {
            // the first option is "dirty": its issues are reported
            if s.chars().any(|c| matches!(c, '/' | '<' | '>')) {
                errors.push("\"comment\" Invalid".into());
            }
            if s.encode_utf16().count() > 250 {
                errors.push("\"comment\" String must contain at most 250 character(s)".into());
            }
        }
        Some(_) => errors.push("\"comment\" Invalid input".into()),
    }
}

/// `ReportUserRequestSchema.strict()`: `(uid, reason, comment)`.
fn parse(body: &Value) -> Result<(String, String, String), ApiError> {
    let Some(o) = body.as_object() else {
        return Err(ApiError::validation(vec![format!("Expected object, received {}", type_name(body))]));
    };
    let mut errors = vec![];
    match o.get("uid") {
        Some(Value::String(_)) => {}
        None => errors.push("\"uid\" Required".into()),
        Some(v) => errors.push(format!("\"uid\" Expected string, received {}", type_name(v))),
    }
    let expected = REASONS.iter().map(|r| format!("'{r}'")).collect::<Vec<_>>().join(" | ");
    match o.get("reason") {
        Some(Value::String(r)) if REASONS.contains(&r.as_str()) => {}
        Some(Value::String(r)) => errors.push(format!("\"reason\" Invalid enum value. Expected {expected}, received '{r}'")),
        None => errors.push("\"reason\" Required".into()),
        Some(v) => errors.push(format!("\"reason\" Expected {expected}, received {}", type_name(v))),
    }
    check_comment(o.get("comment"), &mut errors);
    match o.get("captcha") {
        Some(Value::String(_)) => {}
        None => errors.push("\"captcha\" Required".into()),
        Some(v) => errors.push(format!("\"captcha\" Expected string, received {}", type_name(v))),
    }
    unrecognized_keys(o, &["uid", "reason", "comment", "captcha"], &mut errors);
    if !errors.is_empty() {
        return Err(ApiError::validation(errors));
    }
    let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    Result::Ok((s("uid"), s("reason"), s("comment")))
}

/// `POST /users/report` with `{uid, reason, comment?, captcha}`.
pub async fn report_user(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Value>) -> ApiResult {
    let reporting = &state.configuration["quotes"]["reporting"];
    // requireConfiguration: quotes.reporting.enabled
    if reporting["enabled"].as_bool() != Some(true) {
        return Err(ApiError::new(503, "User reporting is unavailable."));
    }
    let conn = state.db.conn();
    // requirePermission: canReport
    let user = crate::db::user_by_uid(&conn, &auth.uid)?.map(|r| r.doc).unwrap_or(Value::Null);
    if user["canReport"] == false {
        return Err(ApiError::new(403, "You don't have permission to do this."));
    }
    let (content_id, reason, comment) = parse(&body)?;
    let max_reports = reporting["maxReports"].as_i64().unwrap_or(0);
    let content_report_limit = reporting["contentReportLimit"].as_i64().unwrap_or(0);
    if content_id == auth.uid {
        return Err(ApiError::new(400, "You cannot report yourself."));
    }
    create_report(&conn, "user", &auth.uid, &content_id, &reason, &comment, max_reports, content_report_limit)?;
    Result::Ok(Ok("User reported", Value::Null))
}

/// `ReportDAL.createReport`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn create_report(
    conn: &rusqlite::Connection,
    kind: &str,
    uid: &str,
    content_id: &str,
    reason: &str,
    comment: &str,
    max_reports: i64,
    content_report_limit: i64,
) -> Result<(), ApiError> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM reports", [], |r| r.get(0))?;
    if count >= max_reports {
        return Err(ApiError::new(
            503,
            "Reports are not being accepted at this time due to a large backlog of reports. Please try again later.",
        ));
    }
    let reporters: Vec<String> = conn
        .prepare("SELECT uid FROM reports WHERE content_id = ?1")?
        .query_map(params![content_id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if reporters.len() as i64 >= content_report_limit {
        return Err(ApiError::new(409, "A report limit for this content has been reached."));
    }
    if reporters.iter().any(|r| r == uid) {
        return Err(ApiError::new(409, "You have already reported this content."));
    }
    conn.execute(
        "INSERT INTO reports (id, type, timestamp, uid, content_id, reason, comment) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![crate::inbox::uuid_v4(), kind, now_ms() as i64, uid, content_id, reason, comment],
    )?;
    Result::Ok(())
}
