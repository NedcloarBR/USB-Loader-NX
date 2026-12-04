use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("read past the end of the file")]
    OutOfBounds,
    #[error("not a valid {0}")]
    Invalid(&'static str),
    #[error("the key {0} is not in prod.keys")]
    MissingKey(String),
    #[error("no ticket for rights id {0}")]
    MissingTicket(String),
    #[error("the ticket {0} is personalized (bound to one console)")]
    PersonalizedTicket(String),
    #[error("not supported: {0}")]
    Unsupported(&'static str),
    #[error("zstd: {0}")]
    Zstd(String),
}

pub type Result<T> = std::result::Result<T, Error>;
