//! What the user typed, turned into a host and an optional port.

use std::net::IpAddr;

use crate::ProbeError;

/// A host to probe, with the port when one is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub host: String,
    pub port: Option<u16>,
}

impl Target {
    /// Accepts `host`, `host:port`, an IPv4 or IPv6 address, `[v6]:port`, or a URL
    /// (`https://example.com/path` gives `example.com` on port 443).
    pub fn parse(input: &str) -> Result<Self, ProbeError> {
        let invalid = || ProbeError::InvalidTarget(input.to_string());
        let mut s = input.trim();
        let mut default_port = None;

        if let Some((scheme, rest)) = s.split_once("://") {
            default_port = match scheme.to_ascii_lowercase().as_str() {
                "https" | "wss" => Some(443),
                "http" | "ws" => Some(80),
                _ => None,
            };
            s = rest;
        }
        // Drop the path, query and user info of a URL.
        s = s.split(['/', '?', '#']).next().unwrap_or("");
        if let Some((_, host)) = s.rsplit_once('@') {
            s = host;
        }
        if s.is_empty() {
            return Err(invalid());
        }

        if s.parse::<IpAddr>().is_ok() {
            return Ok(Self::new(s, default_port));
        }
        if let Some(rest) = s.strip_prefix('[') {
            let (host, after) = rest.split_once(']').ok_or_else(invalid)?;
            host.parse::<std::net::Ipv6Addr>().map_err(|_| invalid())?;
            let port = match after.strip_prefix(':') {
                Some(p) => Some(p.parse().map_err(|_| invalid())?),
                None if after.is_empty() => default_port,
                None => return Err(invalid()),
            };
            return Ok(Self::new(host, port));
        }
        let (host, port) = match s.rsplit_once(':') {
            Some((h, p)) => (h, Some(p.parse().map_err(|_| invalid())?)),
            None => (s, default_port),
        };
        let valid = !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_');
        if !valid {
            return Err(invalid());
        }
        Ok(Self::new(&host.to_ascii_lowercase(), port))
    }

    fn new(host: &str, port: Option<u16>) -> Self {
        Self {
            host: host.to_string(),
            port,
        }
    }

    /// Resolves the host, preferring IPv4 (game servers rarely answer on IPv6).
    pub async fn resolve(&self) -> Result<IpAddr, ProbeError> {
        if let Ok(ip) = self.host.parse() {
            return Ok(ip);
        }
        let addrs: Vec<IpAddr> = tokio::net::lookup_host((self.host.as_str(), 0))
            .await
            .map_err(|_| ProbeError::Resolve(self.host.clone()))?
            .map(|a| a.ip())
            .collect();
        addrs
            .iter()
            .find(|ip| ip.is_ipv4())
            .or_else(|| addrs.first())
            .copied()
            .ok_or_else(|| ProbeError::Resolve(self.host.clone()))
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.port, self.host.contains(':')) {
            (Some(p), true) => write!(f, "[{}]:{p}", self.host),
            (Some(p), false) => write!(f, "{}:{p}", self.host),
            (None, _) => f.write_str(&self.host),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(host: &str, port: Option<u16>) -> Target {
        Target::new(host, port)
    }

    #[test]
    fn hosts_and_ports() {
        assert_eq!(
            Target::parse("Example.com").unwrap(),
            t("example.com", None)
        );
        assert_eq!(
            Target::parse(" example.com:25565 ").unwrap(),
            t("example.com", Some(25565))
        );
        assert_eq!(Target::parse("1.1.1.1").unwrap(), t("1.1.1.1", None));
        assert_eq!(Target::parse("1.1.1.1:53").unwrap(), t("1.1.1.1", Some(53)));
    }

    #[test]
    fn ipv6() {
        assert_eq!(
            Target::parse("2606:4700:4700::1111").unwrap(),
            t("2606:4700:4700::1111", None)
        );
        assert_eq!(
            Target::parse("[2606:4700:4700::1111]:443").unwrap(),
            t("2606:4700:4700::1111", Some(443))
        );
        assert_eq!(
            Target::parse("[2606:4700:4700::1111]:443")
                .unwrap()
                .to_string(),
            "[2606:4700:4700::1111]:443"
        );
    }

    #[test]
    fn urls() {
        assert_eq!(
            Target::parse("https://www.example.com/path?q=1").unwrap(),
            t("www.example.com", Some(443))
        );
        assert_eq!(
            Target::parse("http://example.com").unwrap(),
            t("example.com", Some(80))
        );
        assert_eq!(
            Target::parse("https://example.com:8443/").unwrap(),
            t("example.com", Some(8443))
        );
        assert_eq!(
            Target::parse("https://[::1]/x").unwrap(),
            t("::1", Some(443))
        );
    }

    #[test]
    fn rejects_garbage() {
        for bad in [
            "",
            "   ",
            "https://",
            "exa mple.com",
            "host:port",
            "[::1",
            "[nope]:1",
            "a:70000",
        ] {
            assert!(Target::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[tokio::test]
    async fn resolves_literal_ip_without_dns() {
        let ip = Target::parse("192.0.2.1").unwrap().resolve().await.unwrap();
        assert_eq!(ip.to_string(), "192.0.2.1");
    }
}
