//! `/public`: port of `controllers/public.ts` and `dal/public.ts`, the about
//! page's global typing stats and speed histogram.

use std::sync::Arc;

use axum::extract::{Query, State};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::api::{ApiError, ApiResult, Ok};
use crate::AppState;

fn get_doc(conn: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    conn.query_row("SELECT doc FROM public WHERE id = ?1", params![id], |r| r.get::<_, String>(0))
        .optional()
        .map(|d| d.map(crate::db::parse))
}

fn set_doc(conn: &Connection, id: &str, doc: &Value) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO public (id, doc) VALUES (?1, ?2) ON CONFLICT (id) DO UPDATE SET doc = excluded.doc",
        params![id, doc.to_string()],
    )?;
    Result::Ok(())
}

fn round_to2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// `updateStats`: one more completed test, `restartCount + 1` started, and
/// the time typed.
pub fn update_stats(conn: &Connection, restart_count: f64, time: f64) -> rusqlite::Result<()> {
    let mut doc = get_doc(conn, "stats")?.unwrap_or_else(|| json!({}));
    let mut inc = |k: &str, by: f64| {
        let v = doc[k].as_f64().unwrap_or(0.0) + by;
        doc[k] = engine::js::json_number(v);
    };
    inc("testsCompleted", 1.0);
    inc("testsStarted", restart_count + 1.0);
    inc("timeTyping", round_to2(time));
    set_doc(conn, "stats", &doc)
}

/// The speed histogram of a rebuilt leaderboard (`$bucket` by wpm with
/// boundaries 0, 10, ..., 310 and the rest in "Other"), merged into the
/// `speedStatsHistogram` document under `language_mode_mode2`. An empty
/// leaderboard leaves the old histogram.
pub fn update_histogram(conn: &Connection, lb: &str, stats_key: &str) -> rusqlite::Result<()> {
    let wpms: Vec<f64> = {
        let mut stmt = conn.prepare("SELECT entry FROM leaderboards WHERE lb = ?1")?;
        stmt.query_map(params![lb], |r| r.get::<_, String>(0))?
            .filter_map(|r| r.ok())
            .map(|e| crate::db::parse(e)["wpm"].as_f64().unwrap_or(f64::NAN))
            .collect()
    };
    if wpms.is_empty() {
        return Result::Ok(());
    }
    // $bucket outputs buckets in boundary order, "Other" (default) last
    let mut counts = [0u64; 31];
    let mut other = 0u64;
    for w in wpms {
        if (0.0..310.0).contains(&w) {
            counts[(w / 10.0).floor() as usize] += 1;
        } else {
            other += 1;
        }
    }
    let mut histogram = Map::new();
    for (i, c) in counts.iter().enumerate().filter(|(_, c)| **c > 0) {
        histogram.insert((i * 10).to_string(), json!(c));
    }
    if other > 0 {
        histogram.insert("Other".into(), json!(other));
    }
    let mut doc = get_doc(conn, "speedStatsHistogram")?.unwrap_or_else(|| json!({}));
    doc[stats_key] = Value::Object(histogram);
    set_doc(conn, "speedStatsHistogram", &doc)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistogramQuery {
    language: Option<String>,
    mode: Option<String>,
    mode2: Option<String>,
}

/// `GET /public/speedHistogram`: `getSpeedHistogram`.
pub async fn speed_histogram(State(state): State<Arc<AppState>>, Query(q): Query<HistogramQuery>) -> ApiResult {
    let mut errors = vec![];
    for (k, v) in [("language", &q.language), ("mode", &q.mode), ("mode2", &q.mode2)] {
        if v.is_none() {
            errors.push(format!("\"{k}\" Required"));
        }
    }
    let (language, mode, mode2) = (q.language.unwrap_or_default(), q.mode.unwrap_or_default(), q.mode2.unwrap_or_default());
    if errors.is_empty() && !["time", "words", "quote", "custom", "zen"].contains(&mode.as_str()) {
        errors.push(format!(
            "\"mode\" Invalid enum value. Expected 'time' | 'words' | 'quote' | 'custom' | 'zen', received '{mode}'"
        ));
    }
    if !errors.is_empty() {
        return Err(ApiError::validation(errors));
    }
    let key = format!("{language}_{mode}_{mode2}");
    let doc = get_doc(&state.db.conn(), "speedStatsHistogram")?;
    let data = doc.and_then(|d| d.get(&key).cloned()).unwrap_or_else(|| json!({}));
    Result::Ok(Ok("Public speed histogram retrieved", data))
}

/// `GET /public/typingStats`: `getTypingStats`.
pub async fn typing_stats(State(state): State<Arc<AppState>>) -> ApiResult {
    match get_doc(&state.db.conn(), "stats")? {
        Some(doc) => Result::Ok(Ok("Public typing stats retrieved", doc)),
        None => Err(ApiError::new(404, "Public typing stats not found")),
    }
}
