use rusqlite::ErrorCode;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("Query cancelled")]
    Cancelled,
    #[error("{0}")]
    InvalidOperation(String),
    #[error("{0}")]
    UnsupportedOperation(String),
    #[error("{message}")]
    SqlInput {
        message: String,
        offset: Option<usize>,
    },
    #[error("{0}")]
    Sqlite(rusqlite::Error),
}

impl DbError {
    pub fn token_offset(&self) -> Option<usize> {
        match self {
            Self::SqlInput { offset, .. } => *offset,
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for DbError {
    fn from(error: rusqlite::Error) -> Self {
        match error {
            rusqlite::Error::SqliteFailure(ffi, _)
                if matches!(
                    ffi.code,
                    ErrorCode::OperationInterrupted | ErrorCode::OperationAborted
                ) =>
            {
                Self::Cancelled
            }
            rusqlite::Error::SqlInputError { msg, offset, .. } => Self::SqlInput {
                message: msg,
                offset: (offset >= 0).then_some(offset as usize),
            },
            other => Self::Sqlite(other),
        }
    }
}

pub type DbResult<T> = std::result::Result<T, DbError>;
