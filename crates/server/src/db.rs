//! SQLite storage. Upstream keeps users, results and configs as MongoDB
//! documents; here each one is a JSON document in a table, keyed the same way.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

pub struct Db(Mutex<Connection>);

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS users (
                 uid TEXT PRIMARY KEY,
                 name TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 email TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 password_hash TEXT NOT NULL,
                 doc TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS sessions (
                 token TEXT PRIMARY KEY,
                 uid TEXT NOT NULL REFERENCES users(uid) ON DELETE CASCADE,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS results (
                 id TEXT PRIMARY KEY,
                 uid TEXT NOT NULL REFERENCES users(uid) ON DELETE CASCADE,
                 timestamp INTEGER NOT NULL,
                 doc TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS results_uid_timestamp ON results (uid, timestamp DESC);
             CREATE TABLE IF NOT EXISTS configs (
                 uid TEXT PRIMARY KEY REFERENCES users(uid) ON DELETE CASCADE,
                 config TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS presets (
                 id TEXT PRIMARY KEY,
                 uid TEXT NOT NULL REFERENCES users(uid) ON DELETE CASCADE,
                 doc TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS presets_uid ON presets (uid);
             -- the all-time leaderboards, rebuilt every 15 minutes
             CREATE TABLE IF NOT EXISTS leaderboards (
                 lb TEXT NOT NULL,
                 rank INTEGER NOT NULL,
                 uid TEXT NOT NULL,
                 entry TEXT NOT NULL,
                 PRIMARY KEY (lb, rank)
             );
             CREATE INDEX IF NOT EXISTS leaderboards_uid ON leaderboards (lb, uid);
             -- upstream keeps these two in Redis sorted sets
             CREATE TABLE IF NOT EXISTS daily_leaderboards (
                 key TEXT NOT NULL,
                 uid TEXT NOT NULL,
                 score INTEGER NOT NULL,
                 entry TEXT NOT NULL,
                 expires_at INTEGER NOT NULL,
                 PRIMARY KEY (key, uid)
             );
             CREATE INDEX IF NOT EXISTS daily_leaderboards_score ON daily_leaderboards (key, score DESC, uid DESC);
             CREATE TABLE IF NOT EXISTS weekly_xp_leaderboards (
                 week INTEGER NOT NULL,
                 uid TEXT NOT NULL,
                 xp INTEGER NOT NULL,
                 entry TEXT NOT NULL,
                 expires_at INTEGER NOT NULL,
                 PRIMARY KEY (week, uid)
             );
             CREATE TABLE IF NOT EXISTS ape_keys (
                 id TEXT PRIMARY KEY,
                 uid TEXT NOT NULL REFERENCES users(uid) ON DELETE CASCADE,
                 hash TEXT NOT NULL,
                 doc TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS ape_keys_uid ON ape_keys (uid);
             CREATE TABLE IF NOT EXISTS public (
                 id TEXT PRIMARY KEY,
                 doc TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS weekly_xp_leaderboards_xp ON weekly_xp_leaderboards (week, xp DESC, uid DESC);
             -- friends; `key` is both uids, sorted, so there is one per pair.
             -- No foreign keys: deleting either user removes it explicitly.
             CREATE TABLE IF NOT EXISTS connections (
                 id TEXT PRIMARY KEY,
                 key TEXT NOT NULL UNIQUE,
                 initiator_uid TEXT NOT NULL,
                 initiator_name TEXT NOT NULL,
                 receiver_uid TEXT NOT NULL,
                 receiver_name TEXT NOT NULL,
                 last_modified INTEGER NOT NULL,
                 status TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS connections_initiator ON connections (initiator_uid, status);
             CREATE INDEX IF NOT EXISTS connections_receiver ON connections (receiver_uid, status);
             -- public service announcements (upstream's `psa` collection)
             CREATE TABLE IF NOT EXISTS psas (
                 id TEXT PRIMARY KEY,
                 message TEXT NOT NULL,
                 date INTEGER,
                 level INTEGER,
                 sticky INTEGER
             );
             -- user (and, upstream, quote) reports
             CREATE TABLE IF NOT EXISTS reports (
                 id TEXT PRIMARY KEY,
                 type TEXT NOT NULL,
                 timestamp INTEGER NOT NULL,
                 uid TEXT NOT NULL,
                 content_id TEXT NOT NULL,
                 reason TEXT NOT NULL,
                 comment TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS reports_content_id ON reports (content_id);
             -- quote submissions (upstream's `new-quotes` collection)
             CREATE TABLE IF NOT EXISTS new_quotes (
                 id TEXT PRIMARY KEY,
                 text TEXT NOT NULL,
                 source TEXT NOT NULL,
                 language TEXT NOT NULL,
                 submitted_by TEXT NOT NULL,
                 timestamp INTEGER NOT NULL,
                 approved INTEGER NOT NULL
             );
             -- quote ratings (upstream's `quote-rating` collection)
             CREATE TABLE IF NOT EXISTS quote_ratings (
                 quote_id INTEGER NOT NULL,
                 language TEXT NOT NULL,
                 ratings INTEGER NOT NULL,
                 total_rating REAL NOT NULL,
                 average REAL NOT NULL,
                 PRIMARY KEY (quote_id, language)
             );
             -- leaderboard reward jobs that have run (upstream's job ids)
             CREATE TABLE IF NOT EXISTS leaderboard_rewards (
                 job TEXT PRIMARY KEY,
                 handled_at INTEGER NOT NULL
             );",
        )?;
        Ok(Self(Mutex::new(conn)))
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// A user row.
pub struct UserRow {
    pub uid: String,
    pub password_hash: String,
    pub doc: Value,
}

pub fn parse(s: String) -> Value {
    serde_json::from_str(&s).unwrap_or(Value::Null)
}

pub fn user_by_uid(conn: &Connection, uid: &str) -> rusqlite::Result<Option<UserRow>> {
    conn.query_row("SELECT uid, password_hash, doc FROM users WHERE uid = ?1", params![uid], |r| {
        Ok(UserRow { uid: r.get(0)?, password_hash: r.get(1)?, doc: parse(r.get(2)?) })
    })
    .optional()
}

pub fn user_by_name(conn: &Connection, name: &str) -> rusqlite::Result<Option<UserRow>> {
    conn.query_row("SELECT uid, password_hash, doc FROM users WHERE name = ?1", params![name], |r| {
        Ok(UserRow { uid: r.get(0)?, password_hash: r.get(1)?, doc: parse(r.get(2)?) })
    })
    .optional()
}

pub fn user_by_email(conn: &Connection, email: &str) -> rusqlite::Result<Option<UserRow>> {
    conn.query_row("SELECT uid, password_hash, doc FROM users WHERE email = ?1", params![email], |r| {
        Ok(UserRow { uid: r.get(0)?, password_hash: r.get(1)?, doc: parse(r.get(2)?) })
    })
    .optional()
}

pub fn save_user_doc(conn: &Connection, uid: &str, doc: &Value) -> rusqlite::Result<()> {
    conn.execute("UPDATE users SET doc = ?2 WHERE uid = ?1", params![uid, doc.to_string()])?;
    Ok(())
}

pub fn name_taken(conn: &Connection, name: &str, except_uid: Option<&str>) -> rusqlite::Result<bool> {
    let uid: Option<String> = conn.query_row("SELECT uid FROM users WHERE name = ?1", params![name], |r| r.get(0)).optional()?;
    Ok(uid.is_some_and(|u| Some(u.as_str()) != except_uid))
}

/// A session's user and when it was signed into.
pub fn session(conn: &Connection, token: &str) -> rusqlite::Result<Option<(String, i64)>> {
    conn.query_row("SELECT uid, created_at FROM sessions WHERE token = ?1", params![token], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}
