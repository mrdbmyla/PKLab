use pklab_rom::RomError;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Value,
    Struct,
    Index,
    Key,
    Type,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub kind: Kind,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn value(message: impl Into<String>) -> Self {
        Self::new(Kind::Value, message)
    }

    pub fn system(message: impl Into<String>) -> Self {
        Self::new(Kind::System, message)
    }

    pub fn key(key: impl fmt::Display) -> Self {
        Self::new(Kind::Key, key.to_string())
    }

    pub(crate) fn index(message: &str) -> Self {
        Self::new(Kind::Index, message)
    }

    pub(crate) fn buffer(action: &str, at: usize, size: usize, len: usize) -> Self {
        let verb = if action == "unpack_from" {
            "unpacking"
        } else {
            "packing"
        };
        Self::new(
            Kind::Struct,
            format!(
                "{action} requires a buffer of at least {} bytes for {verb} {size} bytes at offset {at} \
                 (actual buffer size is {len})",
                at.saturating_add(size)
            ),
        )
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::system(error.to_string())
    }
}

impl From<RomError> for Error {
    fn from(error: RomError) -> Self {
        let kind = match error {
            RomError::Refused(_) => Kind::Value,
            RomError::Missing(_) => Kind::Key,
            RomError::Truncated => Kind::Struct,
            RomError::Io(_) => Kind::System,
        };
        Self::new(kind, error.to_string())
    }
}
