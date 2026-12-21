//! The numbers that the gateway settings and the telephone server share.

/// Rings the handset and the browser together.
pub const EVERY_PHONE: &str = "200";
pub const HANDSET: &str = "201";
pub const BROWSER: &str = "202";
/// The gateway stops ringing after this time, which matters while the telephone server is away.
pub const RING_SECONDS: u32 = 60;
/// The gateway account that downloads and releases the recordings of the home.
pub const RECORDINGS_ACCOUNT: &str = "homephone-recordings";
