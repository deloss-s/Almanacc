pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error(
        "the database was created by a newer version of the app (schema {found}, supported {supported})"
    )]
    SchemaTooNew { found: i64, supported: i64 },
    #[error("not found")]
    NotFound,
    #[error("this calendar is read-only")]
    ReadOnly,
    #[error("{0}")]
    Invalid(&'static str),
    #[error("provider error: {0}")]
    Provider(String),
}
