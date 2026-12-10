//! ICMP echo.
//!
//! - Windows: `IcmpSendEcho` / `Icmp6SendEcho2` from `iphlpapi`, which work
//!   without admin rights (raw sockets would need them).
//! - Elsewhere: GeoPing's `surge-ping` session, on unprivileged ICMP sockets
//!   where the system allows them.

use std::net::IpAddr;
use std::time::Duration;

use crate::Outcome;

/// Bytes of payload in each echo request, as in `ping` on Linux.
const PAYLOAD_LEN: usize = 32;

#[cfg(windows)]
pub(crate) use windows_impl::Pinger;

#[cfg(not(windows))]
pub(crate) use unix_impl::Pinger;

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use std::time::Instant;

    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        ICMP_ECHO_REPLY, ICMPV6_ECHO_REPLY_LH, IP_SUCCESS, Icmp6CreateFile, Icmp6SendEcho2,
        IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET6, SOCKADDR_IN6};

    /// One ICMP handle per probe, opened inside a blocking task: the calls
    /// below block until the reply or the timeout.
    pub(crate) struct Pinger {
        addr: IpAddr,
    }

    impl Pinger {
        pub(crate) async fn new(addr: IpAddr) -> Result<Self, String> {
            Ok(Self { addr })
        }

        pub(crate) async fn ping(&mut self, _seq: u16, limit: Duration) -> Outcome {
            let addr = self.addr;
            tokio::task::spawn_blocking(move || echo(addr, limit))
                .await
                .unwrap_or_else(|e| Outcome::Error(e.to_string()))
        }
    }

    /// Closes the ICMP handle when dropped.
    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from IcmpCreateFile / Icmp6CreateFile and is closed once.
            unsafe { IcmpCloseHandle(self.0) };
        }
    }

    fn echo(addr: IpAddr, limit: Duration) -> Outcome {
        let payload = [0x42u8; PAYLOAD_LEN];
        let timeout_ms = limit.as_millis().clamp(1, u32::MAX as u128) as u32;
        // The reply holds the reply struct, the echoed payload and room for an ICMP error.
        let mut buf = vec![0u8; size_of::<ICMP_ECHO_REPLY>() + PAYLOAD_LEN + 8 + 64];

        let (count, status) = match addr {
            IpAddr::V4(v4) => {
                // SAFETY: no arguments; the result is checked below.
                let handle = unsafe { IcmpCreateFile() };
                if handle == INVALID_HANDLE_VALUE {
                    return Outcome::Error(std::io::Error::last_os_error().to_string());
                }
                let handle = Handle(handle);
                let start = Instant::now();
                // SAFETY: the payload and reply buffers live until the call returns,
                // and their sizes are passed with them.
                let count = unsafe {
                    IcmpSendEcho(
                        handle.0,
                        u32::from_ne_bytes(v4.octets()),
                        payload.as_ptr() as *const c_void,
                        PAYLOAD_LEN as u16,
                        null(),
                        buf.as_mut_ptr() as *mut c_void,
                        buf.len() as u32,
                        timeout_ms,
                    )
                };
                let elapsed = start.elapsed();
                // SAFETY: when count > 0 the buffer starts with an ICMP_ECHO_REPLY.
                let status = (count > 0)
                    .then(|| unsafe { (*(buf.as_ptr() as *const ICMP_ECHO_REPLY)).Status });
                (count, status.map(|s| (s, elapsed)))
            }
            IpAddr::V6(v6) => {
                // SAFETY: no arguments; the result is checked below.
                let handle = unsafe { Icmp6CreateFile() };
                if handle == INVALID_HANDLE_VALUE {
                    return Outcome::Error(std::io::Error::last_os_error().to_string());
                }
                let handle = Handle(handle);
                // SAFETY: SOCKADDR_IN6 is plain data; all zeroes is the unspecified address.
                let mut source: SOCKADDR_IN6 = unsafe { zeroed() };
                source.sin6_family = AF_INET6;
                let mut dest = source;
                dest.sin6_addr.u.Byte = v6.octets();
                let start = Instant::now();
                // SAFETY: as above; no event or APC routine, so the call is synchronous.
                let count = unsafe {
                    Icmp6SendEcho2(
                        handle.0,
                        null_mut(),
                        None,
                        null(),
                        &source,
                        &dest,
                        payload.as_ptr() as *const c_void,
                        PAYLOAD_LEN as u16,
                        null(),
                        buf.as_mut_ptr() as *mut c_void,
                        buf.len() as u32,
                        timeout_ms,
                    )
                };
                let elapsed = start.elapsed();
                // SAFETY: when count > 0 the buffer starts with an ICMPV6_ECHO_REPLY_LH.
                let status = (count > 0)
                    .then(|| unsafe { (*(buf.as_ptr() as *const ICMPV6_ECHO_REPLY_LH)).Status });
                (count, status.map(|s| (s, elapsed)))
            }
        };

        match status {
            Some((IP_SUCCESS, elapsed)) if count > 0 => Outcome::Reply(elapsed),
            // 11010 is IP_REQ_TIMED_OUT, also returned as the last error with no reply.
            Some((11010, _)) => Outcome::Timeout,
            Some((code, _)) => Outcome::Error(format!("ICMP status {code}")),
            None => {
                let err = std::io::Error::last_os_error();
                if err.raw_os_error() == Some(11010) {
                    Outcome::Timeout
                } else {
                    Outcome::Error(err.to_string())
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod unix_impl {
    use super::*;
    use surge_ping::{Client, Config, ICMP, PingIdentifier, PingSequence, SurgeError};

    /// GeoPing's ICMP session: one socket for the whole series.
    pub(crate) struct Pinger {
        _client: Client,
        pinger: surge_ping::Pinger,
    }

    impl Pinger {
        pub(crate) async fn new(addr: IpAddr) -> Result<Self, String> {
            let config = match addr {
                IpAddr::V4(_) => Config::default(),
                IpAddr::V6(_) => Config::builder().kind(ICMP::V6).build(),
            };
            let client = Client::new(&config).map_err(|e| e.to_string())?;
            let pinger = client
                .pinger(addr, PingIdentifier(std::process::id() as u16))
                .await;
            Ok(Self {
                _client: client,
                pinger,
            })
        }

        pub(crate) async fn ping(&mut self, seq: u16, limit: Duration) -> Outcome {
            self.pinger.timeout(limit);
            match self
                .pinger
                .ping(PingSequence(seq), &[0x42u8; PAYLOAD_LEN])
                .await
            {
                Ok((_, elapsed)) => Outcome::Reply(elapsed),
                Err(SurgeError::Timeout { .. }) => Outcome::Timeout,
                Err(e) => Outcome::Error(e.to_string()),
            }
        }
    }
}
