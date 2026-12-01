//! Errors shared by every format. Messages carry no paths or file contents (SECURITY.md §4).

#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("file is too large")]
    TooLarge,
    #[error("file is not a valid {0} library")]
    Invalid(&'static str),
    #[error("file uses a DOCTYPE, which is not allowed")]
    Doctype,
    #[error("file is nested too deeply")]
    TooDeep,
    #[error("file has too many entries")]
    TooMany,
    #[error("read or write failed")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, FormatError>;
