//! UDP echo, ported from GeoPing's `udp.rs`. Only hosts that answer a datagram
//! (an echo service, some game query ports) give a round trip.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;
use tokio::time::timeout;

use crate::Outcome;

pub(crate) async fn echo_once(addr: SocketAddr, limit: Duration) -> Outcome {
    let bind: SocketAddr = if addr.is_ipv4() {
        ([0, 0, 0, 0], 0).into()
    } else {
        (std::net::Ipv6Addr::UNSPECIFIED, 0).into()
    };
    let socket = match UdpSocket::bind(bind).await {
        Ok(s) => s,
        Err(e) => return Outcome::Error(e.to_string()),
    };
    if let Err(e) = socket.connect(addr).await {
        return Outcome::Error(e.to_string());
    }
    let start = Instant::now();
    if let Err(e) = socket.send(b"bail").await {
        return Outcome::Error(e.to_string());
    }
    let mut buf = [0u8; 1500];
    match timeout(limit, socket.recv(&mut buf)).await {
        Ok(Ok(_)) => Outcome::Reply(start.elapsed()),
        // A port unreachable comes back as a refused receive on a connected socket.
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            Outcome::Refused(start.elapsed())
        }
        Ok(Err(e)) => Outcome::Error(e.to_string()),
        Err(_) => Outcome::Timeout,
    }
}
