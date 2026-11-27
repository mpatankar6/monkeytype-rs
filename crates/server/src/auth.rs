//! Email and password accounts. Upstream signs in through Firebase and then
//! calls `POST /users/signup`; here the server owns the accounts. Error
//! messages are the ones upstream's `translateFirebaseError` shows.

use std::sync::Arc;

use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Argon2, PasswordHash};
use axum::extract::State;
use rusqlite::params;
use serde::Deserialize;
use serde_json::json;

use crate::api::{now_ms, random_hex, ApiError, ApiResult, Auth, Body, Ok};
use crate::validate;
use crate::AppState;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignUp {
    name: String,
    email: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignIn {
    email: String,
    password: String,
}

pub(crate) fn hash_password(password: &str) -> Result<String, ApiError> {
    Argon2::default().hash_password(password.as_bytes()).map(|h| h.to_string()).map_err(|e| {
        eprintln!("password hashing failed: {e}");
        ApiError::new(500, "Internal server error")
    })
}

pub(crate) fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

fn new_session(conn: &rusqlite::Connection, uid: &str) -> Result<String, ApiError> {
    let token = random_hex(32);
    conn.execute("INSERT INTO sessions (token, uid, created_at) VALUES (?1, ?2, ?3)", params![token, uid, now_ms() as i64])?;
    Result::Ok(token)
}

/// `POST /auth/signup`: Firebase's `createUserWithEmailAndPassword` plus
/// upstream's `createNewUser` (`UserDAL.addUser`).
pub async fn sign_up(State(state): State<Arc<AppState>>, Body(body): Body<SignUp>) -> ApiResult {
    if !state.configuration["users"]["signUp"].as_bool().unwrap_or(false) {
        return Err(ApiError::new(503, "Sign up is temporarily disabled"));
    }
    let mut errors = Vec::new();
    if let Err(e) = validate::user_name(&body.name) {
        errors.push(format!("\"name\" {e}"));
    }
    if !validate::email(&body.email) {
        errors.push("\"email\" Invalid email".into());
    }
    if let Err(e) = validate::new_password(&body.password) {
        errors.push(format!("\"password\" {e}"));
    }
    if !errors.is_empty() {
        return Err(ApiError::validation(errors));
    }
    if body.email.ends_with("@tidal.lol") || body.email.ends_with("@selfbot.cc") {
        return Err(ApiError::new(400, "Invalid domain"));
    }
    let password_hash = hash_password(&body.password)?;
    let conn = state.db.conn();
    if crate::db::user_by_email(&conn, &body.email)?.is_some() {
        return Err(ApiError::new(409, "Email already in use"));
    }
    if crate::db::name_taken(&conn, &body.name, None)? {
        return Err(ApiError::new(409, "Username unavailable"));
    }
    let uid = random_hex(14);
    let doc = json!({
        "name": body.name,
        "email": body.email,
        "uid": uid,
        "addedAt": now_ms() as i64,
        "personalBests": { "time": {}, "words": {}, "quote": {}, "zen": {}, "custom": {} },
        "testActivity": {},
    });
    conn.execute(
        "INSERT INTO users (uid, name, email, password_hash, doc) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![uid, body.name, body.email, password_hash, doc.to_string()],
    )?;
    let token = new_session(&conn, &uid)?;
    Result::Ok(Ok("User created", json!({ "uid": uid, "token": token })))
}

/// `POST /auth/signin`: Firebase's `signInWithEmailAndPassword`.
pub async fn sign_in(State(state): State<Arc<AppState>>, Body(body): Body<SignIn>) -> ApiResult {
    if !validate::email(&body.email) {
        return Err(ApiError::new(400, "Invalid email format (make sure you are using your email to login - not your username)"));
    }
    let row = crate::db::user_by_email(&state.db.conn(), &body.email)?;
    // verify outside the lock: argon2 is slow on purpose
    let ok = row.as_ref().is_some_and(|r| verify_password(&body.password, &r.password_hash));
    let Some(row) = row.filter(|_| ok) else {
        return Err(ApiError::new(401, "Email/password is incorrect or your account does not have password authentication enabled."));
    };
    let token = new_session(&state.db.conn(), &row.uid)?;
    Result::Ok(Ok("Signed in", json!({ "uid": row.uid, "token": token })))
}

/// `POST /auth/signout`: ends this session.
pub async fn sign_out(State(state): State<Arc<AppState>>, auth: Auth) -> ApiResult {
    state.db.conn().execute("DELETE FROM sessions WHERE token = ?1", params![auth.token])?;
    Result::Ok(Ok("Signed out", serde_json::Value::Null))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reauthenticate {
    password: String,
}

/// `POST /auth/reauthenticate`: Firebase's `reauthenticateWithCredential`.
/// Checks the password and refreshes this session, so endpoints that
/// require a fresh token accept it for the next minute.
pub async fn reauthenticate(State(state): State<Arc<AppState>>, auth: Auth, Body(body): Body<Reauthenticate>) -> ApiResult {
    let row = crate::db::user_by_uid(&state.db.conn(), &auth.uid)?;
    let ok = row.as_ref().is_some_and(|r| verify_password(&body.password, &r.password_hash));
    if !ok {
        return Err(ApiError::new(401, "Incorrect password"));
    }
    state.db.conn().execute("UPDATE sessions SET created_at = ?2 WHERE token = ?1", params![auth.token, now_ms() as i64])?;
    Result::Ok(Ok("Reauthenticated", serde_json::Value::Null))
}
