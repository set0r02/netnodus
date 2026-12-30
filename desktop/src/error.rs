use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("storage error: {0}")]
    Storage(String),

    #[error("network error: {0}")]
    Network(String),

    #[error("invalid MAC address: {0}")]
    InvalidMac(String),

    #[error("capture error: {0}")]
    Capture(String),

    #[error("input error: {0}")]
    Input(String),
}
