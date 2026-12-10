//! Who announces an IP address, through RIPEstat (no key needed).

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::{Globalping, RemoteError};

/// The network an address belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Network {
    pub asn: u32,
    /// Holder as registered, such as `BLIZZARD Blizzard Entertainment, Inc`.
    pub holder: String,
}

#[derive(Deserialize)]
struct Answer {
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    #[serde(default)]
    asns: Vec<Network>,
}

impl Globalping {
    /// Looks up the network announcing `ip`. `Ok(None)` when it is not announced.
    pub async fn network_of(&self, ip: IpAddr) -> Result<Option<Network>, RemoteError> {
        let answer: Answer = self
            .http
            .get("https://stat.ripe.net/data/prefix-overview/data.json")
            .query(&[("resource", ip.to_string()), ("sourceapp", "bail".into())])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(answer.data.asns.into_iter().next())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_prefix_overview() {
        let a: Answer = serde_json::from_str(
            r#"{"data":{"announced":true,"asns":[{"asn":57976,"holder":"BLIZZARD Blizzard Entertainment, Inc"}],"resource":"185.60.112.0/23"}}"#,
        )
        .unwrap();
        assert_eq!(a.data.asns[0].asn, 57976);
        let none: Answer =
            serde_json::from_str(r#"{"data":{"announced":false,"asns":[]}}"#).unwrap();
        assert!(none.data.asns.is_empty());
    }
}
