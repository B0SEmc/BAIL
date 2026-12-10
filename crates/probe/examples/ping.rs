//! Try the probes from a terminal:
//!
//! ```sh
//! cargo run -p bail-probe --example ping -- 1.1.1.1
//! cargo run -p bail-probe --example ping -- https://example.com
//! ```
//!
//! ICMP is always tried; TCP too when the target has a port.

use bail_probe::{Probe, ProbeOpts, Report, Target};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let Some(input) = std::env::args().nth(1) else {
        eprintln!("usage: ping <host | host:port | url>");
        std::process::exit(2);
    };
    let target = match Target::parse(&input) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let ip = match target.resolve().await {
        Ok(ip) => ip,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    println!("{target} is {ip}");
    print_report(&bail_probe::run(ip, Probe::Icmp, ProbeOpts::default()).await);
    if let Some(port) = target.port {
        print_report(&bail_probe::run(ip, Probe::Tcp(port), ProbeOpts::default()).await);
    }
}

fn print_report(r: &Report) {
    match r.stats {
        Some(s) if s.received > 0 => println!(
            "{:?}: median {:.1} ms, p95 {:.1} ms, jitter {:.1} ms, loss {:.0} % ({}/{})",
            r.protocol, s.median_ms, s.p95_ms, s.jitter_ms, s.loss_pct, s.received, s.sent
        ),
        _ if r.refused > 0 => println!("{:?}: port closed, host reachable", r.protocol),
        _ => println!("{:?}: no answer {:?}", r.protocol, r.errors),
    }
}
