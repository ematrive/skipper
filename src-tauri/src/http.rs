//! One HTTP client for the plain requests to the Internet (notifications, Google, status pages,
//! site icons…): built once, so its TLS setup and open connections are reused. Each request
//! sets its own `.timeout(…)`. Clients with settings of their own (API requests, S3, InfluxDB)
//! are built where they are used.
use std::sync::OnceLock;
use std::time::Duration;

pub fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).build().unwrap_or_default())
}
