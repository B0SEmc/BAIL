//! The default gateway (usually the home router), to tell a bad Wi-Fi or LAN
//! apart from a bad line.

use std::net::{IpAddr, Ipv4Addr};

/// The IPv4 next hop towards the internet, or `None` when there is none
/// (direct connection, VPN without a gateway, unsupported system).
pub fn default_gateway() -> Option<IpAddr> {
    imp::default_gateway().map(IpAddr::V4)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::mem::zeroed;
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetBestRoute, MIB_IPFORWARDROW};

    pub(super) fn default_gateway() -> Option<Ipv4Addr> {
        // SAFETY: MIB_IPFORWARDROW is plain data, filled in by GetBestRoute.
        let mut row: MIB_IPFORWARDROW = unsafe { zeroed() };
        let towards = u32::from_ne_bytes([1, 1, 1, 1]);
        // SAFETY: `row` outlives the call.
        let err = unsafe { GetBestRoute(towards, 0, &mut row) };
        if err != 0 {
            return None;
        }
        let hop = Ipv4Addr::from(row.dwForwardNextHop.to_ne_bytes());
        (!hop.is_unspecified()).then_some(hop)
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;

    pub(super) fn default_gateway() -> Option<Ipv4Addr> {
        parse_route_table(&std::fs::read_to_string("/proc/net/route").ok()?)
    }

    /// Reads the default route out of `/proc/net/route` (hex, little-endian).
    pub(super) fn parse_route_table(table: &str) -> Option<Ipv4Addr> {
        table.lines().skip(1).find_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.get(1) != Some(&"00000000") {
                return None;
            }
            let hop = u32::from_str_radix(cols.get(2)?, 16).ok()?;
            let hop = Ipv4Addr::from(hop.to_le_bytes());
            (!hop.is_unspecified()).then_some(hop)
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_the_default_route() {
            let table = "Iface\tDestination\tGateway \tFlags\n\
                eth0\t0000A8C0\t00000000\t0001\n\
                eth0\t00000000\t0101A8C0\t0003\n";
            assert_eq!(
                parse_route_table(table),
                Some(Ipv4Addr::new(192, 168, 1, 1))
            );
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use super::*;

    pub(super) fn default_gateway() -> Option<Ipv4Addr> {
        None
    }
}
