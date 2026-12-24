use std::borrow::Cow;
use std::fmt;

#[derive(Debug)]
pub enum Error {
    Refused(Cow<'static, str>),
    Invalid,
    Storage(String),
    Crash(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn refuse<T>(reason: &'static str) -> Result<T> {
    Err(Error::Refused(Cow::Borrowed(reason)))
}

#[cfg(feature = "sqlite")]
impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Error::Storage(error.to_string())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Refused(reason) => f.write_str(reason),
            Error::Invalid => f.write_str("invalid"),
            Error::Storage(error) => write!(f, "{error}"),
            Error::Crash(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for Error {}
