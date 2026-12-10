//! Runs a series of probes against one address and summarises it.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use serde::Serialize;
use tokio::task::JoinSet;

use crate::{Outcome, Protocol, Stats, icmp, tcp, udp};

/// What to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    Icmp,
    Tcp(u16),
    Udp(u16),
}

impl Probe {
    pub fn protocol(self) -> Protocol {
        match self {
            Probe::Icmp => Protocol::Icmp,
            Probe::Tcp(_) => Protocol::Tcp,
            Probe::Udp(_) => Protocol::Udp,
        }
    }
}

/// How many probes, how often, and how long to wait for each.
#[derive(Debug, Clone, Copy)]
pub struct ProbeOpts {
    pub count: u16,
    pub interval: Duration,
    pub timeout: Duration,
}

impl Default for ProbeOpts {
    /// The one-shot test: 10 probes, 100 ms apart, 2 s to answer.
    fn default() -> Self {
        Self {
            count: 10,
            interval: Duration::from_millis(100),
            timeout: Duration::from_secs(2),
        }
    }
}

/// The result of a series.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub addr: IpAddr,
    pub protocol: Protocol,
    /// `None` when no probe produced a sample (nothing sent, or only refusals on Windows).
    pub stats: Option<Stats>,
    /// Probes answered by a TCP reset or an ICMP port unreachable: the host is up, the port is closed.
    pub refused: u16,
    /// Distinct errors, for the details view.
    pub errors: Vec<String>,
}

impl Report {
    /// The host answered at least once, even if only to refuse the port.
    pub fn reachable(&self) -> bool {
        self.refused > 0 || self.stats.is_some_and(|s| s.received > 0)
    }
}

/// A refusal is a usable round trip everywhere but on Windows, where the stack
/// retries the SYN after a reset and the refusal takes seconds.
const REFUSAL_IS_RTT: bool = !cfg!(windows);

/// Sends `opts.count` probes, one every `opts.interval`, without waiting for
/// each answer before sending the next, and summarises them.
pub async fn run(addr: IpAddr, probe: Probe, opts: ProbeOpts) -> Report {
    let mut outcomes = Vec::with_capacity(opts.count as usize);
    match probe {
        Probe::Icmp => match icmp::Pinger::new(addr).await {
            // The ICMP session is shared, so its probes go one after the other.
            Ok(mut pinger) => {
                let mut tick = tokio::time::interval(opts.interval);
                for seq in 0..opts.count {
                    tick.tick().await;
                    outcomes.push(pinger.ping(seq, opts.timeout).await);
                }
            }
            Err(e) => outcomes.push(Outcome::Error(e)),
        },
        Probe::Tcp(port) | Probe::Udp(port) => {
            let target = SocketAddr::new(addr, port);
            let mut set = JoinSet::new();
            let mut tick = tokio::time::interval(opts.interval);
            for _ in 0..opts.count {
                tick.tick().await;
                let limit = opts.timeout;
                if matches!(probe, Probe::Tcp(_)) {
                    set.spawn(tcp::connect_once(target, limit));
                } else {
                    set.spawn(udp::echo_once(target, limit));
                }
            }
            while let Some(res) = set.join_next().await {
                outcomes.push(res.unwrap_or_else(|e| Outcome::Error(e.to_string())));
            }
        }
    }
    summarise(addr, probe.protocol(), &outcomes, REFUSAL_IS_RTT)
}

fn summarise(
    addr: IpAddr,
    protocol: Protocol,
    outcomes: &[Outcome],
    refusal_is_rtt: bool,
) -> Report {
    let mut samples = Vec::with_capacity(outcomes.len());
    let mut refused = 0;
    let mut errors: Vec<String> = Vec::new();
    for o in outcomes {
        match o {
            Outcome::Reply(d) => samples.push(Some(*d)),
            Outcome::Refused(d) => {
                refused += 1;
                if refusal_is_rtt {
                    samples.push(Some(*d));
                }
            }
            Outcome::Timeout => samples.push(None),
            Outcome::Error(e) => {
                samples.push(None);
                if !errors.contains(e) {
                    errors.push(e.clone());
                }
            }
        }
    }
    Report {
        addr,
        protocol,
        stats: Stats::from_samples(&samples),
        refused,
        errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDR: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 1));

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    #[test]
    fn refusals_count_as_samples_where_they_are_fast() {
        let outcomes = [
            Outcome::Refused(ms(10)),
            Outcome::Refused(ms(12)),
            Outcome::Timeout,
        ];
        let r = summarise(ADDR, Protocol::Tcp, &outcomes, true);
        assert_eq!(r.refused, 2);
        let s = r.stats.unwrap();
        assert_eq!((s.sent, s.received), (3, 2));
        assert!(r.reachable());
    }

    #[test]
    fn refusals_on_windows_mean_reachable_without_rtt() {
        let outcomes = [Outcome::Refused(ms(1500)), Outcome::Refused(ms(1500))];
        let r = summarise(ADDR, Protocol::Tcp, &outcomes, false);
        assert_eq!(r.stats, None);
        assert!(r.reachable());
    }

    #[test]
    fn errors_are_deduplicated_and_count_as_loss() {
        let outcomes = [
            Outcome::Error("unreachable".into()),
            Outcome::Error("unreachable".into()),
            Outcome::Reply(ms(20)),
        ];
        let r = summarise(ADDR, Protocol::Icmp, &outcomes, true);
        assert_eq!(r.errors, vec!["unreachable".to_string()]);
        assert!((r.stats.unwrap().loss_pct - 200.0 / 3.0).abs() < 1e-9);
    }

    #[tokio::test]
    async fn tcp_against_a_local_listener() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let _ = listener.accept().await;
            }
        });
        let opts = ProbeOpts {
            count: 3,
            interval: ms(10),
            timeout: ms(500),
        };
        let r = run("127.0.0.1".parse().unwrap(), Probe::Tcp(port), opts).await;
        let s = r.stats.unwrap();
        assert_eq!((s.sent, s.received), (3, 3));
        assert!(s.median_ms < 100.0);
    }

    /// Checks IcmpSendEcho on the Windows CI runner. Elsewhere, ICMP sockets
    /// may need privileges the test machine does not have.
    #[cfg(windows)]
    #[tokio::test]
    async fn icmp_to_loopback() {
        let opts = ProbeOpts {
            count: 3,
            interval: ms(10),
            timeout: ms(1000),
        };
        let r = run("127.0.0.1".parse().unwrap(), Probe::Icmp, opts).await;
        assert_eq!(r.errors, Vec::<String>::new());
        assert_eq!(r.stats.unwrap().received, 3);
        let r6 = run("::1".parse().unwrap(), Probe::Icmp, opts).await;
        assert_eq!(r6.stats.unwrap().received, 3, "{:?}", r6.errors);
    }

    #[tokio::test]
    async fn udp_against_a_local_echo() {
        let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = socket.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            while let Ok((n, from)) = socket.recv_from(&mut buf).await {
                let _ = socket.send_to(&buf[..n], from).await;
            }
        });
        let opts = ProbeOpts {
            count: 3,
            interval: ms(10),
            timeout: ms(500),
        };
        let r = run("127.0.0.1".parse().unwrap(), Probe::Udp(port), opts).await;
        assert_eq!(r.stats.unwrap().received, 3);
    }
}
