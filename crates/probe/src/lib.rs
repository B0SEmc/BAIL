//! Local latency probes (ICMP, TCP, UDP) and their statistics.
//!
//! The probe protocols come from GeoPing (M1). For now this crate holds the
//! statistics that every probe result goes through.

mod stats;

pub use stats::Stats;

/// The transport a probe uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Protocol {
    /// ICMP echo (`IcmpSendEcho2` on Windows, so no admin rights are needed).
    Icmp,
    /// TCP connect time: SYN to SYN/ACK, or to RST on a closed port.
    Tcp,
    /// UDP echo, only against hosts that answer.
    Udp,
}
