//! Turns local and outside measurements into a green or red verdict.
//!
//! The rules (PLAN.md, section 5), first match wins:
//!
//! 1. The default gateway is slow or loses packets: your local network.
//! 2. Your path to the target loses packets or jitters:
//!    the server if the outside probes see it too, else your connection.
//! 3. Your round trip is well over the optimal path (`you → 1.1.1.1` plus
//!    datacenter probes near you `→ target`): your ISP's route when your
//!    neighbours on the same ISP see it too, else your connection.
//! 4. Otherwise the connection seems fine.
//!
//! ```
//! use bail_verdict::{Cause, Inputs, Measure, Thresholds, Verdict, decide};
//!
//! // 68 ms to the server, 9 ms to 1.1.1.1, 14 ms from datacenters near you,
//! // 65 ms from other users on your ISP.
//! let inputs = Inputs {
//!     gateway: Some(Measure::rtt(2.0)),
//!     anchor: Some(Measure::rtt(9.0)),
//!     local: Measure::rtt(68.0),
//!     neighbours: Some(Measure::rtt(65.0)),
//!     optimal: Some(Measure::rtt(14.0)),
//! };
//! assert_eq!(decide(&inputs, &Thresholds::default()), Verdict::Problem(Cause::IspRoute));
//! ```

use serde::{Deserialize, Serialize};

/// What BAIL tells the user after a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "verdict", content = "cause", rename_all = "snake_case")]
pub enum Verdict {
    /// "Connection seems fine".
    Fine,
    /// "Problem detected", with the likely cause.
    Problem(Cause),
}

/// The likely cause shown under a red verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    /// Wi-Fi, router or cable: the default gateway is slow or loses packets.
    LocalNetwork,
    /// The user's own line.
    Connection,
    /// The ISP's route to this server: neighbours on the same ISP see it too.
    IspRoute,
    /// The server or service itself: everyone sees it.
    Server,
}

impl Verdict {
    /// The headline shown on the result card.
    pub fn headline(self) -> &'static str {
        match self {
            Verdict::Fine => "Connection seems fine",
            Verdict::Problem(_) => "Problem detected",
        }
    }
}

impl Cause {
    /// The one-line likely cause shown under the headline.
    pub fn label(self) -> &'static str {
        match self {
            Cause::LocalNetwork => "Your local network (Wi-Fi, router or cable)",
            Cause::Connection => "Your connection",
            Cause::IspRoute => "Your ISP's route to this server",
            Cause::Server => "The server or service itself",
        }
    }
}

/// One lane of a test, summarised: median round trip, loss and jitter.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    pub rtt_ms: f64,
    pub loss_pct: f64,
    pub jitter_ms: f64,
}

impl Measure {
    /// A clean measurement: no loss, no jitter.
    pub fn rtt(rtt_ms: f64) -> Self {
        Self {
            rtt_ms,
            loss_pct: 0.0,
            jitter_ms: 0.0,
        }
    }

    pub fn with_loss(self, loss_pct: f64) -> Self {
        Self { loss_pct, ..self }
    }

    pub fn with_jitter(self, jitter_ms: f64) -> Self {
        Self { jitter_ms, ..self }
    }
}

/// Everything a test measured. Outside lanes are `None` when no probe answered.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Inputs {
    /// Your PC to your default gateway.
    pub gateway: Option<Measure>,
    /// Your PC to `1.1.1.1`: what your access line adds.
    pub anchor: Option<Measure>,
    /// Your PC to the target.
    pub local: Measure,
    /// Probes on your ISP to the target.
    pub neighbours: Option<Measure>,
    /// Datacenter probes near you to the target.
    pub optimal: Option<Measure>,
}

/// The limits behind the rules. Times in ms, losses in percent.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Thresholds {
    pub gateway_rtt_ms: f64,
    pub gateway_loss_pct: f64,
    pub loss_pct: f64,
    pub jitter_ms: f64,
    /// Extra round trip over the optimal path that always counts as too much.
    pub excess_ms: f64,
    /// Extra round trip as a share of the optimal path.
    pub excess_ratio: f64,
    /// How close two round trips must be to count as "the same", in ms ...
    pub same_ms: f64,
    /// ... or as a share of the larger one, whichever is bigger.
    pub same_ratio: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            gateway_rtt_ms: 15.0,
            gateway_loss_pct: 1.0,
            loss_pct: 2.0,
            jitter_ms: 15.0,
            excess_ms: 20.0,
            excess_ratio: 0.3,
            same_ms: 10.0,
            same_ratio: 0.2,
        }
    }
}

impl Thresholds {
    fn unstable(&self, m: &Measure) -> bool {
        m.loss_pct > self.loss_pct || m.jitter_ms > self.jitter_ms
    }

    fn same(&self, a: f64, b: f64) -> bool {
        (a - b).abs() <= self.same_ms.max(self.same_ratio * a.max(b))
    }
}

/// Applies the rules to one test.
pub fn decide(i: &Inputs, t: &Thresholds) -> Verdict {
    use Cause::*;

    if let Some(g) = i.gateway
        && (g.loss_pct > t.gateway_loss_pct || g.rtt_ms > t.gateway_rtt_ms)
    {
        return Verdict::Problem(LocalNetwork);
    }

    let outside: Vec<&Measure> = [i.neighbours.as_ref(), i.optimal.as_ref()]
        .into_iter()
        .flatten()
        .collect();
    if t.unstable(&i.local) {
        let everyone = !outside.is_empty() && outside.iter().all(|m| t.unstable(m));
        return Verdict::Problem(if everyone { Server } else { Connection });
    }

    if let Some(o) = i.optimal {
        let best = o.rtt_ms + i.anchor.map_or(0.0, |a| a.rtt_ms);
        let excess = i.local.rtt_ms - best;
        if excess > t.excess_ms.max(t.excess_ratio * best) {
            return Verdict::Problem(match i.neighbours {
                // Others on your ISP are close to the best path: it is your line.
                Some(n) if t.same(n.rtt_ms, o.rtt_ms) && !t.same(n.rtt_ms, i.local.rtt_ms) => {
                    Connection
                }
                // They see the same detour, or there is no one to compare with:
                // your access line is already counted in `best`, so it is the route.
                _ => IspRoute,
            });
        }
    }

    Verdict::Fine
}

#[cfg(test)]
mod tests {
    use super::*;
    use Cause::*;

    fn base() -> Inputs {
        Inputs {
            gateway: Some(Measure::rtt(2.0)),
            anchor: Some(Measure::rtt(9.0)),
            local: Measure::rtt(25.0),
            neighbours: Some(Measure::rtt(27.0)),
            optimal: Some(Measure::rtt(14.0)),
        }
    }

    fn d(i: Inputs) -> Verdict {
        decide(&i, &Thresholds::default())
    }

    #[test]
    fn close_to_optimal_is_fine() {
        assert_eq!(d(base()), Verdict::Fine);
    }

    #[test]
    fn slow_or_lossy_gateway_is_the_local_network() {
        let mut i = base();
        i.gateway = Some(Measure::rtt(40.0));
        assert_eq!(d(i), Verdict::Problem(LocalNetwork));
        i.gateway = Some(Measure::rtt(2.0).with_loss(10.0));
        assert_eq!(d(i), Verdict::Problem(LocalNetwork));
    }

    #[test]
    fn local_loss_with_clean_outside_is_your_connection() {
        let mut i = base();
        i.local = i.local.with_loss(10.0);
        assert_eq!(d(i), Verdict::Problem(Connection));
        let mut i = base();
        i.local = i.local.with_jitter(40.0);
        assert_eq!(d(i), Verdict::Problem(Connection));
    }

    #[test]
    fn loss_seen_by_everyone_is_the_server() {
        let mut i = base();
        i.local = i.local.with_loss(20.0);
        i.neighbours = i.neighbours.map(|m| m.with_loss(15.0));
        i.optimal = i.optimal.map(|m| m.with_loss(18.0));
        assert_eq!(d(i), Verdict::Problem(Server));
    }

    #[test]
    fn worked_example_from_the_plan_is_the_isp_route() {
        let mut i = base();
        i.local = Measure::rtt(68.0);
        i.neighbours = Some(Measure::rtt(65.0));
        assert_eq!(d(i), Verdict::Problem(IspRoute));
    }

    #[test]
    fn detour_only_for_you_is_your_connection() {
        let mut i = base();
        i.local = Measure::rtt(68.0);
        i.neighbours = Some(Measure::rtt(18.0));
        assert_eq!(d(i), Verdict::Problem(Connection));
    }

    #[test]
    fn detour_without_neighbours_is_the_route() {
        let mut i = base();
        i.local = Measure::rtt(68.0);
        i.neighbours = None;
        assert_eq!(d(i), Verdict::Problem(IspRoute));
    }

    #[test]
    fn far_server_on_the_best_path_is_fine() {
        // A server across the ocean: high, but no worse than from a datacenter next door.
        let mut i = base();
        i.local = Measure::rtt(160.0);
        i.neighbours = Some(Measure::rtt(158.0));
        i.optimal = Some(Measure::rtt(148.0));
        assert_eq!(d(i), Verdict::Fine);
    }

    #[test]
    fn excess_has_a_relative_floor() {
        // 45 ms over a 160 ms best path is under 30 % (48 ms): still fine.
        let mut i = base();
        i.optimal = Some(Measure::rtt(151.0));
        i.local = Measure::rtt(205.0);
        assert_eq!(d(i), Verdict::Fine);
        i.local = Measure::rtt(210.0);
        assert_eq!(d(i), Verdict::Problem(IspRoute));
    }

    #[test]
    fn nothing_from_outside_only_judges_your_own_lanes() {
        let mut i = base();
        i.neighbours = None;
        i.optimal = None;
        i.local = Measure::rtt(300.0);
        assert_eq!(d(i), Verdict::Fine);
        i.local = i.local.with_loss(30.0);
        assert_eq!(d(i), Verdict::Problem(Connection));
    }

    #[test]
    fn wording() {
        assert_eq!(Verdict::Fine.headline(), "Connection seems fine");
        assert_eq!(Verdict::Problem(Server).headline(), "Problem detected");
        assert_eq!(IspRoute.label(), "Your ISP's route to this server");
    }
}
