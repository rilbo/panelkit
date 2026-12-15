use std::fmt;

/// Everything that can go wrong when talking to an AMP panel.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The panel address is not a usable URL.
    InvalidUrl(String),
    /// The panel could not be reached (DNS, TLS, timeout, connection refused).
    Network(String),
    /// The panel answered with an HTTP error status.
    Http { status: u16, body: String },
    /// The session expired or the user lacks the permission.
    Unauthorized,
    /// AMP refused the action and said why (`ActionResult.Reason`, an exception message).
    Api(String),
    /// The answer was not the JSON we expected.
    Decode(String),
    /// A local file could not be read or written.
    Io(String),
    /// The transfer was cancelled by the caller.
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidUrl(u) => write!(f, "invalid panel address: {u}"),
            Error::Network(e) => write!(f, "panel unreachable: {e}"),
            Error::Http { status, body } => {
                let body: String = body.chars().take(200).collect();
                write!(f, "HTTP {status}: {body}")
            }
            Error::Unauthorized => write!(f, "session expired or permission denied"),
            Error::Api(reason) => write!(f, "{reason}"),
            Error::Decode(e) => write!(f, "unexpected answer from the panel: {e}"),
            Error::Io(e) => write!(f, "file error: {e}"),
            Error::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e.to_string())
    }
}
