//! Responses, errors and the bearer-token extractor (upstream's
//! `MonkeyResponse`, `MonkeyError` and authentication middleware).

use std::sync::Arc;

use axum::extract::{FromRequestParts, OptionalFromRequestParts};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

use crate::AppState;

/// `MonkeyResponse`: `{message, data}`.
pub struct Ok(pub &'static str, pub Value);

impl IntoResponse for Ok {
    fn into_response(self) -> Response {
        Json(json!({ "message": self.0, "data": self.1 })).into_response()
    }
}

/// `MonkeyError`: a status and `{message}`.
#[derive(Debug)]
pub struct ApiError {
    pub status: u16,
    pub message: String,
    pub validation_errors: Option<Vec<String>>,
}

impl ApiError {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self { status, message: message.into(), validation_errors: None }
    }

    /// 422 "Invalid request data schema", like upstream's zod validation.
    pub fn validation(errors: Vec<String>) -> Self {
        Self { status: 422, message: "Invalid request data schema".into(), validation_errors: Some(errors) }
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        eprintln!("database error: {e}");
        Self::new(500, "Internal server error")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = match self.validation_errors {
            Some(errors) => json!({ "message": self.message, "validationErrors": errors }),
            None => json!({ "message": self.message }),
        };
        (status, Json(body)).into_response()
    }
}

pub type ApiResult = Result<Ok, ApiError>;

/// The signed-in user (`req.ctx.decodedToken.uid`).
pub struct Auth {
    pub uid: String,
    pub token: String,
}

fn bearer(parts: &Parts) -> Option<String> {
    let header = parts.headers.get("authorization")?.to_str().ok()?;
    header.strip_prefix("Bearer ").map(|t| t.trim().to_string())
}

impl FromRequestParts<Arc<AppState>> for Auth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &Arc<AppState>) -> Result<Self, Self::Rejection> {
        let Some(token) = bearer(parts) else {
            return Err(ApiError::new(401, "Unauthorized\nStack: endpoint: requires authentication"));
        };
        let uid = crate::db::session_uid(&state.db.conn(), &token)?;
        match uid {
            Some(uid) => Result::Ok(Auth { uid, token }),
            None => Err(ApiError::new(401, "Token expired - please login again")),
        }
    }
}

impl OptionalFromRequestParts<Arc<AppState>> for Auth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &Arc<AppState>) -> Result<Option<Self>, Self::Rejection> {
        if bearer(parts).is_none() {
            return Result::Ok(None);
        }
        <Auth as FromRequestParts<Arc<AppState>>>::from_request_parts(parts, state).await.map(Some)
    }
}

/// Reads a JSON body, answering 422 instead of axum's plain-text rejection.
pub struct Body<T>(pub T);

impl<S: Send + Sync, T: serde::de::DeserializeOwned> axum::extract::FromRequest<S> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(req: axum::extract::Request, state: &S) -> Result<Self, Self::Rejection> {
        let bytes = axum::body::Bytes::from_request(req, state).await.map_err(|e| ApiError::new(400, e.to_string()))?;
        serde_json::from_slice(&bytes).map(Body).map_err(|e| ApiError::validation(vec![e.to_string()]))
    }
}

/// A random hex string of `bytes` bytes.
pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("no system randomness");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// A MongoDB-style ObjectId: 4 bytes of seconds, then 8 random bytes.
pub fn object_id(now_ms: f64) -> String {
    format!("{:08x}{}", (now_ms / 1000.0) as u32, random_hex(8))
}

pub fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

/// Reads the query string, answering 422 instead of axum's plain-text
/// rejection.
pub struct Q<T>(pub T);

impl<S: Send + Sync, T: serde::de::DeserializeOwned> FromRequestParts<S> for Q<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        axum::extract::Query::<T>::from_request_parts(parts, state)
            .await
            .map(|q| Q(q.0))
            .map_err(|e| ApiError::validation(vec![e.body_text()]))
    }
}

/// Reads a path parameter that must be an id (`IdSchema`).
pub fn check_id(name: &str, id: &str) -> Result<(), ApiError> {
    if crate::validate::is_token(id) {
        Result::Ok(())
    } else {
        Err(ApiError::validation(vec![format!("\"{name}\" Invalid")]))
    }
}
