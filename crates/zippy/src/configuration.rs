pub mod net {
    pub const HOSTNAME: &str = "zippy";
}

pub mod db {
    pub const CURRENT_VERSION: u8 = 1;
    pub const AEAD: &[u8; 16] = b"roasted/cred/v01";
    pub const MEM_SIZE: usize = 1536;
    pub const TREE_SIZE: usize = 1024;
    pub const HMAC_LABEL: &[u8; 29] = b"roasted/zippy/database-key/v1";
    pub const HEADER_SIZE: usize = 8;
    pub const DB_HEADER: &[u8; HEADER_SIZE] = b"ZIPPY_DB";
    pub const DB_START: u32 = 8;
}

pub const DTLS_ROOT_CA: &[u8] = include_bytes!("../certs/volos-root-ca.der");

pub const ES7210_I2C_ADDRESS: u8 = 0x40;
pub const ES8311_I2C_ADDRESS: u8 = 0x18;
pub const TCA9555_ADDRESS: u8 = 0x20;
pub const DEFAULT_DAEMON_UDP_PORT: &str = "54444";

/// minimum amount of audio to buffer before beginning playback, in milliseconds
pub const MIN_BUFFER_MS: u16 = 1_000;

pub const AUDIO_CHUNK_BYTES: usize = 960;
