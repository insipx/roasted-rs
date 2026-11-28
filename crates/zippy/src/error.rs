use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("{0}")]
    Partition(#[from] esp_bootloader_esp_idf::partitions::Error),
    #[error("{0}")]
    Postcard(#[from] postcard::Error),
    #[error("error generating entropy for encrypted storage")]
    Rng,
    #[error("Error encrypting data for persistent storage")]
    Encryption(#[from] chacha20poly1305::Error),
}

impl From<esp_hal::rng::TrngError> for StorageError {
    fn from(_: esp_hal::rng::TrngError) -> Self {
        StorageError::Rng
    }
}
