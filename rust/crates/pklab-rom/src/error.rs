use std::fmt;

pub type Res<T> = Result<T, RomError>;

#[derive(Debug)]
pub enum RomError {
    Refused(String),
    Missing(String),
    Truncated,
    Io(std::io::Error),
}

impl fmt::Display for RomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(text) => f.write_str(text),
            Self::Missing(path) => write!(f, "'{path}'"),
            Self::Truncated => f.write_str("ROM illisible"),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RomError {}

impl From<std::io::Error> for RomError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

pub fn refuse<T>(text: impl Into<String>) -> Res<T> {
    Err(RomError::Refused(text.into()))
}
