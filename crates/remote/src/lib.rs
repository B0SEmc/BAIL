//! Measurements from outside the PC, through the [Globalping](https://globalping.io) API.
//!
//! Two probe groups per test, measured at the same time as the local probes:
//!
//! - **Neighbours:** probes on the user's own ISP (same ASN, same country), on
//!   end-user networks.
//! - **Optimal:** datacenter probes in the user's city, else their country: the
//!   best path available from the area.
//!
//! ```no_run
//! # async fn demo() -> Result<(), bail_remote::RemoteError> {
//! use bail_remote::{Globalping, Ping};
//!
//! let gp = Globalping::new(None)?;
//! let me = gp.whereami().await?;
//! let outside = gp.measure("1.1.1.1".parse().unwrap(), Ping::Icmp, &me).await;
//! if let Some(optimal) = outside.optimal.ok().and_then(|lane| lane.summary) {
//!     println!("best path from {}: {:.1} ms", me.country, optimal.rtt_ms);
//! }
//! # Ok(())
//! # }
//! ```

mod api;
mod asn;
mod lane;

use std::net::IpAddr;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use asn::Network;
pub use lane::{LaneResult, LaneSummary, ProbeResult};

const API: &str = "https://api.globalping.io/v1";
/// Probes per lane: enough for a median, cheap on the hourly limit.
const PROBES_PER_LANE: u32 = 3;
/// Packets per probe (the API allows 1 to 16).
const PACKETS: u32 = 8;

/// Which group of outside probes a measurement comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    /// Probes on the user's own ISP, on end-user networks.
    Neighbours,
    /// Datacenter probes near the user: the best path available from the area.
    Optimal,
}

/// How the outside probes reach the target, matching the local probe that worked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ping {
    Icmp,
    Tcp(u16),
}

/// Where the user is, as far as choosing probes goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserLocation {
    /// Public IP address.
    pub ip: String,
    /// ISO 3166-1 alpha-2 country code, such as `FR`.
    pub country: String,
    pub city: Option<String>,
    /// Region or state name, such as `Iowa` or `Île-de-France`.
    pub region: Option<String>,
    /// The ISP's autonomous system number.
    pub asn: Option<u32>,
    /// The ISP's name, such as `Orange S.A.`.
    pub isp: Option<String>,
}

/// Both outside lanes. Each fails on its own: one may have no probes nearby.
#[derive(Debug)]
pub struct Outside {
    pub neighbours: Result<LaneResult, RemoteError>,
    pub optimal: Result<LaneResult, RemoteError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RemoteError {
    /// No probe matches the location (for example no one else on the user's ISP).
    NoProbes,
    /// The hourly measurement limit is used up; it resets after this many seconds.
    RateLimited { reset_secs: Option<u64> },
    /// The service did not answer in time.
    Timeout,
    /// Anything else: network down, unexpected answer.
    Other { message: String },
}

impl std::fmt::Display for RemoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RemoteError::NoProbes => f.write_str("No Globalping probe is available near you"),
            RemoteError::RateLimited {
                reset_secs: Some(s),
            } => write!(
                f,
                "Globalping's hourly limit is used up. Try again in {} min",
                s.div_ceil(60)
            ),
            RemoteError::RateLimited { reset_secs: None } => {
                f.write_str("Globalping's hourly limit is used up. Try again later")
            }
            RemoteError::Timeout => f.write_str("Globalping did not answer in time"),
            RemoteError::Other { message } => f.write_str(message),
        }
    }
}

impl std::error::Error for RemoteError {}

impl From<reqwest::Error> for RemoteError {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            RemoteError::Timeout
        } else {
            RemoteError::Other {
                message: e.to_string(),
            }
        }
    }
}

/// A Globalping client. Without a token, each user has their own hourly limit
/// per IP address (250 measurements in December 2026).
#[derive(Clone)]
pub struct Globalping {
    http: reqwest::Client,
    base: String,
    token: Option<String>,
}

impl Globalping {
    pub fn new(token: Option<String>) -> Result<Self, RemoteError> {
        let http = reqwest::Client::builder()
            .user_agent(concat!(
                "BAIL/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/B0SEmc/BAIL)"
            ))
            .timeout(Duration::from_secs(15))
            .build()?;
        Ok(Self {
            http,
            base: API.to_string(),
            token,
        })
    }

    /// Looks up the user's public IP, country, city and ISP (through ipinfo.io).
    pub async fn whereami(&self) -> Result<UserLocation, RemoteError> {
        api::whereami(&self.http).await
    }

    /// Runs both lanes against `target` at the same time.
    pub async fn measure(&self, target: IpAddr, ping: Ping, me: &UserLocation) -> Outside {
        let (neighbours, optimal) = tokio::join!(
            self.lane(Lane::Neighbours, target, ping, me),
            self.lane(Lane::Optimal, target, ping, me),
        );
        Outside {
            neighbours,
            optimal,
        }
    }

    /// Runs one lane, widening the area when nothing matches.
    pub async fn lane(
        &self,
        lane: Lane,
        target: IpAddr,
        ping: Ping,
        me: &UserLocation,
    ) -> Result<LaneResult, RemoteError> {
        let mut last = RemoteError::NoProbes;
        for location in lane::locations(lane, me) {
            match api::ping(self, target, ping, location, PROBES_PER_LANE, PACKETS).await {
                Ok(results) if !results.is_empty() => return Ok(LaneResult::new(lane, results)),
                Ok(_) => last = RemoteError::NoProbes,
                Err(RemoteError::NoProbes) => last = RemoteError::NoProbes,
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }
}
