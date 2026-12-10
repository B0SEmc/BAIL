//! Measurements from outside the PC, through the Globalping API (M3).
//!
//! Two probe groups per test: neighbours (eyeball probes on the user's ISP)
//! and optimal (datacenter probes in the user's city or country).

/// Which group of outside probes a measurement comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lane {
    /// Probes on the user's own ISP, on end-user networks.
    Neighbours,
    /// Datacenter probes near the user: the best path available from the area.
    Optimal,
}
