//! Shared core errors.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    /// I/O
    #[error("io error: {0}")]
    Io(String),

    /// Audio decoding and resampling
    #[error("audio error: {0}")]
    Audio(String),

    /// Model download, loading or inference
    #[error("model error: {0}")]
    Model(String),

    /// SQLite storage
    #[error("db error: {0}")]
    Db(String),

    /// Calendar fetch or parse failure. Never include the private iCal URL because it grants read
    /// access.
    #[error("calendar error: {0}")]
    Calendar(String),

    /// Native C++ exception caught by the FFI guard.
    #[error("{label} がネイティブ例外で失敗しました: {what}（メモリ不足の可能性。他のアプリや処理を閉じて再試行してください）")]
    Native { label: String, what: String },

    /// User cancellation during processing (Issue #114).
    #[error("cancelled")]
    Cancelled,
}

impl From<rusqlite::Error> for CoreError {
    fn from(e: rusqlite::Error) -> Self {
        CoreError::Db(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, CoreError>;
