use serde::Serialize;

/// Serialized to the frontend as `{ code, message }` and rethrown there as `BackendError`.
#[derive(Debug, thiserror::Error, Serialize)]
#[serde(tag = "code", content = "message", rename_all = "snake_case")]
pub enum Error {
    #[error("This connection is read-only. {0}")]
    ReadOnly(String),
    #[error("{0}")]
    NeedsConfirmation(String),
    #[error("Query cancelled")]
    Cancelled(String),
    #[error("{0}")]
    Connection(String),
    #[error("{0}")]
    Query(String),
    #[error("{0}")]
    Unsupported(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Internal(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn unsupported(what: &str) -> Self {
        Error::Unsupported(format!("{what} isn't supported for this database"))
    }
}

impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::Database(db) => Error::Query(db.message().to_string()),
            sqlx::Error::PoolTimedOut | sqlx::Error::Io(_) | sqlx::Error::Tls(_) => Error::Connection(e.to_string()),
            sqlx::Error::RowNotFound => Error::NotFound("No rows found".into()),
            other => Error::Query(other.to_string()),
        }
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Internal(e.to_string())
    }
}
impl From<mongodb::error::Error> for Error {
    fn from(e: mongodb::error::Error) -> Self {
        Error::Query(e.to_string())
    }
}
impl From<redis::RedisError> for Error {
    fn from(e: redis::RedisError) -> Self {
        if e.is_io_error() || e.is_connection_dropped() || e.is_connection_refusal() {
            Error::Connection(e.to_string())
        } else {
            Error::Query(e.to_string())
        }
    }
}
impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        if e.is_connect() || e.is_timeout() {
            Error::Connection(e.to_string())
        } else {
            Error::Query(e.to_string())
        }
    }
}
