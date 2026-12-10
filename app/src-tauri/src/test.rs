//! One full BAIL test: local lanes and Globalping lanes at the same time, then the verdict.

use std::net::IpAddr;

use bail_probe::{Probe, ProbeOpts, Report, Target};
use bail_remote::{Globalping, LaneResult, Outside, Ping, ProbeResult, UserLocation};
use bail_verdict::{Inputs, Measure, Thresholds, Verdict, decide};
use serde::Serialize;

/// Everything the result screen shows.
#[derive(Debug, Clone, Serialize)]
pub struct TestResult {
    pub target: String,
    pub ip: String,
    /// `icmp` or `tcp`: what reached the target from your PC.
    pub protocol: &'static str,
    pub verdict: Verdict,
    pub headline: &'static str,
    /// The likely cause under a red verdict.
    pub cause: Option<&'static str>,
    pub lanes: Lanes,
    pub location: Option<UserLocation>,
    /// Why the outside lanes are missing or partial, in words.
    pub outside_note: Option<String>,
    pub neighbour_probes: Vec<ProbeResult>,
    pub optimal_probes: Vec<ProbeResult>,
}

/// The numbers behind the verdict, ready to draw.
#[derive(Debug, Clone, Serialize)]
pub struct Lanes {
    /// Your PC to the target.
    pub you: Measure,
    /// Best path from your area: you to 1.1.1.1, plus datacenter probes near you to the target.
    pub best: Option<Measure>,
    /// Other users of your ISP to the target.
    pub neighbours: Option<Measure>,
    pub gateway: Option<Measure>,
    pub anchor: Option<Measure>,
}

const ANCHOR: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(1, 1, 1, 1));

pub async fn run(input: &str) -> Result<TestResult, String> {
    let target = Target::parse(input).map_err(|e| e.to_string())?;
    let ip = target.resolve().await.map_err(|e| format!("{e}."))?;
    let gp = Globalping::new(None).map_err(|e| e.to_string())?;
    let opts = ProbeOpts::default();

    let local = async {
        let gateway = async {
            match bail_probe::default_gateway() {
                Some(gw) => Some(bail_probe::run(gw, Probe::Icmp, opts).await),
                None => None,
            }
        };
        let tcp = async {
            match target.port {
                Some(port) => Some(bail_probe::run(ip, Probe::Tcp(port), opts).await),
                None => None,
            }
        };
        tokio::join!(
            gateway,
            bail_probe::run(ANCHOR, Probe::Icmp, opts),
            bail_probe::run(ip, Probe::Icmp, opts),
            tcp,
        )
    };
    let outside = async {
        let me = gp.whereami().await?;
        let out = gp.measure(ip, Ping::Icmp, &me).await;
        Ok::<_, bail_remote::RemoteError>((me, out))
    };
    let ((gateway, anchor, icmp, tcp), outside) = tokio::join!(local, outside);

    // Compare like with like: ICMP when the target answers it, else TCP.
    let (protocol, you) = match (measure(&icmp), tcp.as_ref().and_then(measure)) {
        (Some(m), _) => ("icmp", m),
        (None, Some(m)) => ("tcp", m),
        (None, None) => {
            let hint = if target.port.is_none() {
                " Add its port, such as :443, to test TCP instead."
            } else {
                ""
            };
            return Err(format!("{target} does not answer from your PC.{hint}"));
        }
    };

    let (location, mut outside_note, mut out) = match outside {
        Ok((me, out)) => (Some(me), None, Some(out)),
        Err(e) => (None, Some(format!("{e}.")), None),
    };
    // The target ignores pings: measure the outside lanes over TCP too.
    if protocol == "tcp"
        && let (Some(me), Some(port)) = (&location, target.port)
    {
        out = Some(gp.measure(ip, Ping::Tcp(port), me).await);
    }

    let (neighbours, neighbour_probes) = lane(out.as_ref().map(|o| &o.neighbours));
    let (optimal, optimal_probes) = lane(out.as_ref().map(|o| &o.optimal));
    if outside_note.is_none()
        && let Some(o) = &out
    {
        outside_note = note(o);
    }

    let gateway = gateway.as_ref().and_then(measure);
    let anchor = measure(&anchor);
    let inputs = Inputs {
        gateway,
        anchor,
        local: you,
        neighbours,
        optimal,
    };
    let verdict = decide(&inputs, &Thresholds::default());
    let best = optimal.map(|o| Measure {
        rtt_ms: o.rtt_ms + anchor.map_or(0.0, |a| a.rtt_ms),
        ..o
    });

    Ok(TestResult {
        target: target.to_string(),
        ip: ip.to_string(),
        protocol,
        verdict,
        headline: verdict.headline(),
        cause: match verdict {
            Verdict::Problem(c) => Some(c.label()),
            Verdict::Fine => None,
        },
        lanes: Lanes {
            you,
            best,
            neighbours,
            gateway,
            anchor,
        },
        location,
        outside_note,
        neighbour_probes,
        optimal_probes,
    })
}

/// A local series as a verdict input, when anything came back.
fn measure(r: &Report) -> Option<Measure> {
    let s = r.stats.filter(|s| s.received > 0)?;
    Some(Measure {
        rtt_ms: s.median_ms,
        loss_pct: s.loss_pct,
        jitter_ms: s.jitter_ms,
    })
}

fn lane(
    r: Option<&Result<LaneResult, bail_remote::RemoteError>>,
) -> (Option<Measure>, Vec<ProbeResult>) {
    match r {
        Some(Ok(l)) => (
            l.summary.map(|s| Measure {
                rtt_ms: s.rtt_ms,
                loss_pct: s.loss_pct,
                jitter_ms: s.jitter_ms,
            }),
            l.probes.clone(),
        ),
        _ => (None, Vec::new()),
    }
}

/// Explains a missing outside lane.
fn note(o: &Outside) -> Option<String> {
    use bail_remote::RemoteError::*;
    match (&o.neighbours, &o.optimal) {
        (_, Err(e @ (RateLimited { .. } | Timeout | Other { .. }))) => Some(format!("{e}.")),
        (_, Err(NoProbes)) => Some(
            "No datacenter probe was found near you, so there is no best path to compare with."
                .into(),
        ),
        (Err(NoProbes), Ok(_)) => Some(
            "No other user of your ISP has a probe, so BAIL could not compare with them.".into(),
        ),
        (_, Ok(l)) if l.summary.is_none() => Some(
            "The target ignores outside probes, so there is no best path to compare with.".into(),
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    /// `cargo test -p bail -- --ignored --nocapture` runs a real test against 1.1.1.1.
    #[tokio::test]
    #[ignore = "uses the network and the hourly Globalping limit"]
    async fn full_test_against_one_one_one_one() {
        let r = super::run("1.1.1.1").await.unwrap();
        println!("{}", serde_json::to_string_pretty(&r).unwrap());
        assert!(r.lanes.you.rtt_ms >= 0.0);
    }

    #[tokio::test]
    async fn rejects_garbage_before_any_network() {
        assert!(super::run("not a host").await.is_err());
    }
}
