use redis::RedisError;

/// Failure talking to Redis.
#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    /// Connection refused or dropped, I/O error, timeout, or transient server state. Retry later.
    #[error("redis unavailable: {0}")]
    Unavailable(String),
    /// Consumer group or stream missing (`NOGROUP`); caller should recreate via `ensure_group`.
    #[error("redis consumer group missing: {0}")]
    NoGroup(String),
    /// Anything else: wrong reply shape, unexpected server-side error.
    #[error("redis protocol error: {0}")]
    Protocol(String),
}

impl From<RedisError> for StreamError {
    fn from(error: RedisError) -> Self {
        if error.is_io_error()
            || error.is_timeout()
            || error.is_connection_refusal()
            || error.is_connection_dropped()
            || matches!(
                error.code(),
                Some("LOADING" | "READONLY" | "CLUSTERDOWN" | "MASTERDOWN" | "TRYAGAIN" | "BUSY")
            )
        {
            StreamError::Unavailable(error.to_string())
        } else if error.code() == Some("NOGROUP") {
            StreamError::NoGroup(error.to_string())
        } else {
            StreamError::Protocol(error.to_string())
        }
    }
}
