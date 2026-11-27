//! Leaderboard rewards: ports of `workers/later-worker.ts`
//! (`handleDailyLeaderboardResults`, `handleWeeklyXpLeaderboardResults`,
//! `calculateXpReward`) and the scheduling of `queues/later-queue.ts`.
//!
//! Upstream schedules a job whenever a result lands on a daily leaderboard
//! that matches `dailyLeaderboards.scheduleRewardsModeRules` (or on the
//! weekly XP leaderboard), to run one minute after that day (week) ends, and
//! retries it hourly on failure. Here a background task wakes at minute 1 of
//! every hour and handles every finished board that has not been handled
//! yet; `leaderboard_rewards` records the handled ones (upstream's job ids),
//! so each board pays out once. The Discord announcement of the top results
//! (`GeorgeQueue`) is not ported.

use std::sync::Arc;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::api::now_ms;
use crate::inbox::{build_monkey_mail, inbox_config, push_mail};
use crate::leaderboards::{valid_daily_mode, DAY};
use crate::AppState;
use engine::js::{is_safe_number, math_round, round_to2};

const MINUTE: f64 = 60_000.0;

/// `mapRange`, clamped.
fn map_range(value: f64, in_min: f64, in_max: f64, out_min: f64, out_max: f64) -> f64 {
    if in_min == in_max {
        return out_min;
    }
    let result = ((value - in_min) * (out_max - out_min)) / (in_max - in_min) + out_min;
    if out_min < out_max { result.max(out_min).min(out_max) } else { result.min(out_min).max(out_max) }
}

/// `calculateXpReward`: the best reward of the brackets the rank is in.
pub fn calculate_xp_reward(brackets: &[Value], rank: f64) -> Option<f64> {
    let f = |b: &Value, k: &str| b[k].as_f64().unwrap_or(0.0);
    brackets
        .iter()
        .filter(|b| rank >= f(b, "minRank") && rank <= f(b, "maxRank"))
        .map(|b| map_range(rank, f(b, "minRank"), f(b, "maxRank"), f(b, "maxReward"), f(b, "minReward")))
        .reduce(f64::max)
}

/// `getOrdinalNumberString`.
pub fn ordinal(n: i64) -> String {
    let last_two = n % 100;
    let suffix = match last_two {
        1 => "st",
        2 => "nd",
        3 => "rd",
        20.. => ["th", "st", "nd", "rd"].get(((last_two - 20) % 10) as usize).copied().unwrap_or("th"),
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// `formatSeconds`: e.g. "1.5 hours".
pub fn format_seconds(seconds: f64) -> String {
    const MINUTE: f64 = 60.0;
    const HOUR: f64 = 60.0 * MINUTE;
    const DAY: f64 = 24.0 * HOUR;
    const WEEK: f64 = 7.0 * DAY;
    const MONTH: f64 = 30.4167 * DAY;
    const YEAR: f64 = 12.0 * MONTH;
    let (unit, in_unit) = if seconds < MINUTE {
        ("second", 1.0)
    } else if seconds < HOUR {
        ("minute", MINUTE)
    } else if seconds < DAY {
        ("hour", HOUR)
    } else if seconds < WEEK {
        ("day", DAY)
    } else if seconds < YEAR {
        if seconds < WEEK * 4.0 { ("week", WEEK) } else { ("month", MONTH) }
    } else {
        ("year", YEAR)
    };
    let normalized = round_to2(seconds / in_unit);
    format!("{normalized} {unit}{}", if normalized > 1.0 { "s" } else { "" })
}

fn handled(conn: &Connection, job: &str) -> rusqlite::Result<bool> {
    conn.query_row("SELECT 1 FROM leaderboard_rewards WHERE job = ?1", params![job], |_| Ok(())).optional().map(|r| r.is_some())
}

fn mark_handled(conn: &Connection, job: &str, now: f64) -> rusqlite::Result<()> {
    conn.execute("INSERT OR IGNORE INTO leaderboard_rewards (job, handled_at) VALUES (?1, ?2)", params![job, now as i64])?;
    // the boards are gone long before this
    conn.execute("DELETE FROM leaderboard_rewards WHERE handled_at < ?1", params![(now - 60.0 * DAY) as i64])?;
    Ok(())
}

/// `addToInboxBulk`: one mail per user.
fn add_to_inbox_bulk(conn: &Connection, entries: Vec<(String, Value)>, configuration: &Value) -> rusqlite::Result<usize> {
    if !inbox_config(configuration).0 {
        return Ok(0);
    }
    let mut sent = 0;
    for (uid, mail) in entries {
        if let Some(row) = crate::db::user_by_uid(conn, &uid)? {
            let mut user = row.doc;
            push_mail(&mut user, vec![mail], configuration);
            crate::db::save_user_doc(conn, &uid, &user)?;
            sent += 1;
        }
    }
    Ok(sent)
}

/// `handleDailyLeaderboardResults` for every daily leaderboard that ended at
/// least a minute before `now`, matches `scheduleRewardsModeRules` and has
/// not been handled. Returns how many mails were sent.
pub fn daily_leaderboard_rewards(state: &AppState, now: f64) -> rusqlite::Result<usize> {
    let configuration = &state.configuration;
    let cfg = &configuration["dailyLeaderboards"];
    if cfg["enabled"].as_bool() != Some(true) {
        return Ok(0);
    }
    let conn = state.db.conn();
    let keys: Vec<String> = conn
        .prepare("SELECT DISTINCT key FROM daily_leaderboards WHERE expires_at >= ?1")?
        .query_map(params![(now / 1000.0) as i64], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let brackets = cfg["xpRewardBrackets"].as_array().cloned().unwrap_or_default();
    let top_to_announce = cfg["topResultsToAnnounce"].as_i64().unwrap_or(1);
    let max_rank = brackets.iter().filter_map(|b| b["maxRank"].as_i64()).fold(top_to_announce, i64::max);
    let mut sent = 0;
    for key in keys {
        // `language:mode:mode2:day`
        let mut parts = key.rsplitn(4, ':');
        let (Some(day), Some(mode2), Some(mode), Some(language)) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Ok(day) = day.parse::<i64>() else { continue };
        if (day as f64) + DAY + MINUTE > now {
            continue;
        }
        if !valid_daily_mode(cfg, "scheduleRewardsModeRules", language, mode, mode2) {
            continue;
        }
        let job = format!("daily-leaderboard-results:{day}:{language}:{mode}:{mode2}");
        if handled(&conn, &job)? {
            continue;
        }
        let mut mails = vec![];
        if inbox_config(configuration).0 && !brackets.is_empty() {
            let entries: Vec<(String, String)> = conn
                .prepare("SELECT uid, entry FROM daily_leaderboards WHERE key = ?1 ORDER BY score DESC, uid DESC LIMIT ?2")?
                .query_map(params![key, max_rank], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            for (i, (uid, entry)) in entries.into_iter().enumerate() {
                let entry = crate::db::parse(entry);
                let rank = i as i64 + 1;
                let wpm = math_round(entry["wpm"].as_f64().unwrap_or(0.0));
                let Some(reward) = calculate_xp_reward(&brackets, rank as f64).filter(|r| is_safe_number(*r)) else { continue };
                let name = entry["name"].as_str().unwrap_or_default();
                let body = format!(
                    "Congratulations {name} on placing {} with {wpm} wpm in the {language} {mode} {mode2} daily leaderboard!",
                    ordinal(rank)
                );
                let mail = build_monkey_mail("Daily leaderboard placement", &body, vec![json!({ "type": "xp", "item": math_round(reward) as i64 })]);
                mails.push((uid, mail));
            }
        }
        sent += add_to_inbox_bulk(&conn, mails, configuration)?;
        mark_handled(&conn, &job, now)?;
    }
    Ok(sent)
}

/// `handleWeeklyXpLeaderboardResults` for every weekly XP leaderboard that
/// ended at least a minute before `now` and has not been handled. Returns
/// how many mails were sent.
pub fn weekly_xp_leaderboard_rewards(state: &AppState, now: f64) -> rusqlite::Result<usize> {
    let configuration = &state.configuration;
    let cfg = &configuration["leaderboards"]["weeklyXp"];
    if cfg["enabled"].as_bool() != Some(true) {
        return Ok(0);
    }
    let brackets = cfg["xpRewardBrackets"].as_array().cloned().unwrap_or_default();
    let conn = state.db.conn();
    let weeks: Vec<i64> = conn
        .prepare("SELECT DISTINCT week FROM weekly_xp_leaderboards WHERE expires_at >= ?1")?
        .query_map(params![(now / 1000.0) as i64], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut sent = 0;
    for week in weeks {
        if week as f64 + 7.0 * DAY + MINUTE > now {
            continue;
        }
        let job = format!("weekly-xp-leaderboard-results:{week}:weekly-xp");
        if handled(&conn, &job)? {
            continue;
        }
        // with no brackets upstream's job finds no rewards
        let max_rank = brackets.iter().filter_map(|b| b["maxRank"].as_i64()).max().unwrap_or(0);
        let entries: Vec<(String, i64, String)> = conn
            .prepare("SELECT uid, xp, entry FROM weekly_xp_leaderboards WHERE week = ?1 ORDER BY xp DESC, uid DESC LIMIT ?2")?
            .query_map(params![week, max_rank], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut mails = vec![];
        for (i, (uid, total_xp, entry)) in entries.into_iter().enumerate() {
            let entry = crate::db::parse(entry);
            let rank = i as i64 + 1;
            let Some(reward) = calculate_xp_reward(&brackets, rank as f64).filter(|r| is_safe_number(*r)) else { continue };
            let name = entry["name"].as_str().unwrap_or_default();
            let time_typed = entry["timeTypedSeconds"].as_f64().unwrap_or(0.0);
            let body = format!(
                "Congratulations {name} on placing {} with {total_xp} xp! Last week, you typed for a total of {}! Keep up the good work :)",
                ordinal(rank),
                format_seconds(time_typed)
            );
            let mail = build_monkey_mail("Weekly XP Leaderboard placement", &body, vec![json!({ "type": "xp", "item": math_round(reward) as i64 })]);
            mails.push((uid, mail));
        }
        sent += add_to_inbox_bulk(&conn, mails, configuration)?;
        mark_handled(&conn, &job, now)?;
    }
    Ok(sent)
}

/// Both reward jobs.
pub fn run_rewards(state: &AppState, now: f64) {
    if let Err(e) = daily_leaderboard_rewards(state, now) {
        eprintln!("daily leaderboard rewards failed: {e}");
    }
    if let Err(e) = weekly_xp_leaderboard_rewards(state, now) {
        eprintln!("weekly xp leaderboard rewards failed: {e}");
    }
}

/// Runs the reward jobs at startup, then at minute 1 of every hour (so a
/// board is paid out at 00:01 UTC after its day, like upstream's delayed
/// job, and a failed run is retried an hour later).
pub async fn reward_job(state: Arc<AppState>) {
    run_rewards(&state, now_ms());
    loop {
        let now = now_ms();
        let hour = 60.0 * MINUTE;
        let mut next = (now / hour).floor() * hour + MINUTE;
        if next <= now {
            next += hour;
        }
        tokio::time::sleep(std::time::Duration::from_millis((next - now) as u64 + 1)).await;
        run_rewards(&state, now_ms());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinals() {
        let s: Vec<String> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 30, 101, 111, 112].iter().map(|n| ordinal(*n)).collect();
        assert_eq!(s, ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "23rd", "30th", "101st", "111th", "112th"]);
    }

    #[test]
    fn rewards() {
        let brackets = vec![
            json!({"minRank": 1, "maxRank": 3, "minReward": 9000, "maxReward": 10000}),
            json!({"minRank": 4, "maxRank": 10, "minReward": 6500, "maxReward": 7500}),
        ];
        assert_eq!(calculate_xp_reward(&brackets, 1.0), Some(10000.0));
        assert_eq!(calculate_xp_reward(&brackets, 2.0), Some(9500.0));
        assert_eq!(calculate_xp_reward(&brackets, 3.0), Some(9000.0));
        assert_eq!(calculate_xp_reward(&brackets, 10.0), Some(6500.0));
        assert_eq!(calculate_xp_reward(&brackets, 11.0), None);
    }

    #[test]
    fn seconds() {
        assert_eq!(format_seconds(30.0), "30 seconds");
        assert_eq!(format_seconds(5400.0), "1.5 hours");
        assert_eq!(format_seconds(60.0), "1 minute");
    }
}
