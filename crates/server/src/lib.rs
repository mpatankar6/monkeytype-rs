//! Monkeytype's backend, ported to Rust: the same endpoints, request and
//! response shapes as upstream's `packages/contracts`, served under `/api`
//! next to the web app. Accounts are email and password (upstream uses
//! Firebase) and data lives in SQLite (upstream uses MongoDB and Redis).

pub mod account;
pub mod api;
pub mod ape_keys;
pub mod auth;
pub mod connections;
pub mod custom_themes;
pub mod db;
pub mod inbox;
pub mod leaderboards;
pub mod presets;
pub mod psas;
pub mod public;
pub mod quotes;
pub mod reports;
pub mod results;
pub mod rewards;
pub mod tags;
pub mod users;
pub mod validate;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::routing::{delete, get, patch, post};
use axum::Router;
use serde_json::Value;
use tower_http::services::{ServeDir, ServeFile};

pub struct AppState {
    pub db: db::Db,
    /// `GET /configuration`: monkeytype.com's live configuration with the
    /// features this server does not provide switched off.
    pub configuration: Value,
    /// The web app's `quotes/` folder, for the submissions' duplicate check.
    pub quotes_dir: Option<PathBuf>,
}

impl AppState {
    pub fn new(db: db::Db) -> Self {
        let configuration = serde_json::from_str(include_str!("configuration.json")).expect("configuration.json");
        Self { db, configuration, quotes_dir: None }
    }

    /// `configuration.users.xp`.
    pub fn xp_config(&self) -> engine::xp::XpConfig {
        let x = &self.configuration["users"]["xp"];
        let f = |v: &Value| v.as_f64().unwrap_or(0.0);
        engine::xp::XpConfig {
            enabled: x["enabled"].as_bool().unwrap_or(false),
            funbox_bonus: f(&x["funboxBonus"]),
            gain_multiplier: f(&x["gainMultiplier"]),
            max_daily_bonus: f(&x["maxDailyBonus"]),
            min_daily_bonus: f(&x["minDailyBonus"]),
            streak_enabled: x["streak"]["enabled"].as_bool().unwrap_or(false),
            max_streak_days: f(&x["streak"]["maxStreakDays"]),
            max_streak_multiplier: f(&x["streak"]["maxStreakMultiplier"]),
        }
    }
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// A UTC timestamp's year and day of the year (starting at 1).
pub fn results_year(timestamp: f64) -> (i64, usize) {
    let mut rest = (timestamp / 86_400_000.0).floor() as i64;
    let mut year = 1970;
    loop {
        let len = if is_leap(year) { 366 } else { 365 };
        if rest < len {
            break;
        }
        rest -= len;
        year += 1;
    }
    (year, rest as usize + 1)
}

/// Midnight UTC on January 1st of `year`, in milliseconds.
pub fn start_of_year_ms(year: i64) -> f64 {
    let days: i64 = (1970..year).map(|y| if is_leap(y) { 366 } else { 365 }).sum();
    days as f64 * 86_400_000.0
}

async fn configuration(axum::extract::State(state): axum::extract::State<Arc<AppState>>) -> api::Ok {
    api::Ok("Configuration retrieved", state.configuration.clone())
}

/// The API routes, without the `/api` prefix.
pub fn api_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/configuration", get(configuration))
        .route("/auth/signup", post(auth::sign_up))
        .route("/auth/signin", post(auth::sign_in))
        .route("/auth/signout", post(auth::sign_out))
        .route("/auth/reauthenticate", post(auth::reauthenticate))
        .route("/users", get(users::get).delete(account::delete))
        .route("/users/reset", patch(account::reset))
        .route("/users/name", patch(account::update_name))
        .route("/users/email", patch(account::update_email))
        .route("/users/password", patch(account::update_password))
        .route("/users/optOutOfLeaderboards", post(account::opt_out_of_leaderboards))
        .route("/users/setStreakHourOffset", post(account::set_streak_hour_offset))
        .route("/users/revokeAllTokens", post(account::revoke_all_tokens))
        .route("/users/discord/oauth", get(account::discord_oauth))
        .route("/users/friends", get(connections::get_friends))
        .route("/users/inbox", get(inbox::get).patch(inbox::update))
        .route("/users/report", post(reports::report_user))
        .route("/users/favoriteQuotes", get(quotes::get_favorites).post(quotes::add_favorite).delete(quotes::remove_favorite))
        .route("/quotes/rating", get(quotes::get_rating).post(quotes::submit_rating))
        .route("/quotes/report", post(quotes::report))
        .route("/quotes", get(quotes::get_submissions).post(quotes::add))
        .route("/quotes/approve", post(quotes::approve))
        .route("/quotes/reject", post(quotes::reject))
        .route("/quotes/isSubmissionEnabled", get(quotes::is_submission_enabled))
        .route("/users/checkName/{name}", get(users::check_name))
        .route("/users/personalBests", get(users::personal_bests).delete(account::clear_pbs))
        .route("/users/customThemes", get(custom_themes::get).post(custom_themes::add).patch(custom_themes::edit).delete(custom_themes::remove))
        .route("/users/tags", get(tags::get).post(tags::add).patch(tags::edit))
        .route("/users/tags/{tag_id}", delete(tags::remove))
        .route("/users/tags/{tag_id}/personalBest", delete(tags::remove_pb))
        .route("/users/resultFilterPresets", post(tags::add_filter_preset))
        .route("/users/resultFilterPresets/{preset_id}", delete(tags::remove_filter_preset))
        .route("/users/leaderboardMemory", patch(users::update_lb_memory))
        .route("/users/profile", patch(users::update_profile))
        .route("/users/{uid_or_name}/profile", get(users::get_profile))
        .route("/ape-keys", get(ape_keys::get).post(ape_keys::add))
        .route("/ape-keys/{ape_key_id}", patch(ape_keys::edit).delete(ape_keys::remove))
        .route("/connections", get(connections::get).post(connections::create))
        .route("/connections/{id}", delete(connections::remove).patch(connections::update))
        .route("/presets", get(presets::get).post(presets::add).patch(presets::edit))
        .route("/presets/{preset_id}", delete(presets::remove))
        .route("/leaderboards", get(leaderboards::get))
        .route("/leaderboards/rank", get(leaderboards::get_rank))
        .route("/leaderboards/daily", get(leaderboards::get_daily))
        .route("/leaderboards/daily/rank", get(leaderboards::get_daily_rank))
        .route("/leaderboards/xp/weekly", get(leaderboards::get_weekly_xp))
        .route("/leaderboards/xp/weekly/rank", get(leaderboards::get_weekly_xp_rank))
        .route("/configs", get(users::get_config).patch(users::save_config).delete(users::delete_config))
        .route("/psas", get(psas::get))
        .route("/public/speedHistogram", get(public::speed_histogram))
        .route("/public/typingStats", get(public::typing_stats))
        .route("/results", get(results::get).post(results::add))
        .route("/results/last", get(results::get_last))
        .route("/results/tags", patch(tags::update_result_tags))
        .route("/results/id/{id}", get(results::get_by_id))
        .fallback(|| async { api::ApiError::new(404, "Unknown request URL") })
        .with_state(state)
}

/// The whole app: the API under `/api`, and `dist` for everything else
/// (unknown paths get `index.html`, so client-side routes work).
pub fn app(state: Arc<AppState>, dist: &Path) -> Router {
    let files = ServeDir::new(dist).fallback(ServeFile::new(dist.join("index.html")));
    Router::new().nest("/api", api_router(state)).fallback_service(files)
}

/// Serves until the process is stopped.
pub async fn serve(dist: PathBuf, addr: SocketAddr, db_path: PathBuf) -> std::io::Result<()> {
    let db = db::Db::open(&db_path).map_err(std::io::Error::other)?;
    let mut state = AppState::new(db);
    state.quotes_dir = Some(dist.join("quotes"));
    let state = Arc::new(state);
    tokio::spawn(leaderboards::update_job(state.clone()));
    tokio::spawn(rewards::reward_job(state.clone()));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("serving on http://{addr} (database: {})", db_path.display());
    axum::serve(listener, app(state, &dist)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_dates() {
        assert_eq!(results_year(0.0), (1970, 1));
        // 2024-03-01T00:00:00Z: leap year, day 61
        assert_eq!(results_year(1_709_251_200_000.0), (2024, 61));
        // 2026-12-31T23:59:59Z
        assert_eq!(results_year(1_798_761_599_000.0), (2026, 365));
        assert_eq!(start_of_year_ms(2024), 1_704_067_200_000.0);
    }
}
