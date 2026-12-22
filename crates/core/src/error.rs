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
    /// The server understood the request and will not do it. Trying again is pointless.
    #[error("the server refused: {0}")]
    Refused(String),
    /// The connection broke after the message was handed over. It may have been delivered.
    #[error("the server did not confirm the delivery")]
    Unconfirmed,
    /// The server cannot be reached. Trying again later can help.
    #[error("no connection to {0}")]
    Offline(String),
    /// The server did not accept the login or password.
    #[error("the server did not accept the sign-in: {0}")]
    SignIn(String),
    /// Nobody vouches for the certificate of the server. `host` includes the port.
    #[error("the certificate of {host} is not trusted")]
    Certificate { host: String, fingerprint: String },
    #[error("file error: {0}")]
    File(#[from] std::io::Error),
}
