//! `GET /psas`: ports of `controllers/psa.ts` and `dal/psa.ts`. Upstream
//! returns every document of the `psa` collection (the frontend filters by
//! date); there is no admin UI here, so rows are added to the `psas` table by
//! hand.

use std::sync::Arc;

use axum::extract::State;
use serde_json::{json, Value};

use crate::api::{ApiResult, Ok};
use crate::AppState;

/// Every PSA, as `{_id, message, date?, level?, sticky?}`.
pub fn all(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare("SELECT id, message, date, level, sticky FROM psas ORDER BY rowid")?;
    let rows = stmt.query_map([], |r| {
        let mut psa = json!({ "_id": r.get::<_, String>(0)?, "message": r.get::<_, String>(1)? });
        if let Some(date) = r.get::<_, Option<i64>>(2)? {
            psa["date"] = json!(date);
        }
        if let Some(level) = r.get::<_, Option<i64>>(3)? {
            psa["level"] = json!(level);
        }
        if let Some(sticky) = r.get::<_, Option<bool>>(4)? {
            psa["sticky"] = json!(sticky);
        }
        rusqlite::Result::Ok(psa)
    })?;
    rows.collect()
}

/// `GET /psas` (public).
pub async fn get(State(state): State<Arc<AppState>>) -> ApiResult {
    let psas = all(&state.db.conn())?;
    Result::Ok(Ok("PSAs retrieved", Value::Array(psas)))
}
