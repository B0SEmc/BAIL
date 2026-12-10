//! TCP connect time, ported from GeoPing's `tcp.rs`.

use std::io::ErrorKind;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::Outcome;

pub(crate) async fn connect_once(addr: SocketAddr, limit: Duration) -> Outcome {
    let start = Instant::now();
    match timeout(limit, TcpStream::connect(addr)).await {
        // The connection is dropped at once: only the handshake is timed.
        Ok(Ok(_stream)) => Outcome::Reply(start.elapsed()),
        Ok(Err(e)) if e.kind() == ErrorKind::ConnectionRefused => Outcome::Refused(start.elapsed()),
        Ok(Err(e)) => Outcome::Error(e.to_string()),
        Err(_) => Outcome::Timeout,
    }
}
