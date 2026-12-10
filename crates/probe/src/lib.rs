//! Local latency probes (ICMP, TCP, UDP) and their statistics.
//!
//! Protocols are ported from GeoPing. On Windows, ICMP goes through
//! `IcmpSendEcho` / `Icmp6SendEcho2`, which need no admin rights.
//!
//! ```no_run
//! # async fn demo() -> Result<(), bail_probe::ProbeError> {
//! use bail_probe::{Probe, ProbeOpts, Target};
//!
//! let target = Target::parse("example.com:443")?;
//! let ip = target.resolve().await?;
//! let report = bail_probe::run(ip, Probe::Icmp, ProbeOpts::default()).await;
//! if let Some(stats) = report.stats {
//!     println!("{:.1} ms, {:.0} % loss", stats.median_ms, stats.loss_pct);
//! }
//! # Ok(())
//! # }
//! ```

mod gateway;
mod icmp;
mod runner;
mod stats;
mod target;
mod tcp;
mod udp;

use std::time::Duration;

pub use gateway::default_gateway;
pub use runner::{Probe, ProbeOpts, Report, run};
pub use stats::Stats;
pub use target::Target;

/// The transport a probe uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    /// ICMP echo.
    Icmp,
    /// TCP connect time: SYN to SYN/ACK.
    Tcp,
    /// UDP echo, only against hosts that answer.
    Udp,
}

/// What happened to one probe.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Answered after this round trip.
    Reply(Duration),
    /// The port is closed: the host answered with a TCP reset.
    Refused(Duration),
    /// No answer before the timeout.
    Timeout,
    /// The probe could not be sent, or the network reported an error.
    Error(String),
}

/// Why a target could not be probed at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeError {
    /// The text is not a host, an address or a URL.
    InvalidTarget(String),
    /// The host name does not resolve.
    Resolve(String),
}

impl std::fmt::Display for ProbeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProbeError::InvalidTarget(t) => write!(f, "\"{t}\" is not an address or a website"),
            ProbeError::Resolve(h) => write!(f, "{h} could not be found"),
        }
    }
}

impl std::error::Error for ProbeError {}
