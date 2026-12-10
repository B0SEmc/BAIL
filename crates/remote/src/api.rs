//! The two HTTP services BAIL talks to: ipinfo.io (where am I) and Globalping.

use std::net::IpAddr;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::lane::ProbeResult;
use crate::{Globalping, Ping, RemoteError, UserLocation};

/// Globalping asks for 500 ms between two reads of the same measurement.
const POLL_GAP: Duration = Duration::from_millis(500);
/// Probe-side timeout plus the 10 s the API asks clients to allow on top.
const DEADLINE: Duration = Duration::from_secs(40);

#[derive(Deserialize)]
struct IpInfo {
    ip: String,
    country: Option<String>,
    city: Option<String>,
    region: Option<String>,
    /// "AS3215 Orange S.A."
    org: Option<String>,
}

pub(crate) async fn whereami(http: &reqwest::Client) -> Result<UserLocation, RemoteError> {
    let info: IpInfo = http
        .get("https://ipinfo.io/json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(parse_ipinfo(info))
}

fn parse_ipinfo(info: IpInfo) -> UserLocation {
    let (asn, isp) = match info.org.as_deref().and_then(|o| o.split_once(' ')) {
        Some((as_part, name)) => (
            as_part.strip_prefix("AS").and_then(|n| n.parse().ok()),
            Some(name.to_string()),
        ),
        None => (None, info.org.clone()),
    };
    UserLocation {
        ip: info.ip,
        country: info.country.unwrap_or_default(),
        city: info.city.filter(|c| !c.is_empty()),
        region: info.region.filter(|r| !r.is_empty()),
        asn,
        isp,
    }
}

#[derive(Deserialize)]
struct Created {
    id: String,
}

#[derive(Deserialize)]
pub(crate) struct Measurement {
    pub status: String,
    pub results: Vec<Value>,
}

/// Creates a ping measurement from `location` and waits for it to finish.
pub(crate) async fn ping(
    gp: &Globalping,
    target: IpAddr,
    ping: Ping,
    location: Value,
    probes: u32,
    packets: u32,
) -> Result<Vec<ProbeResult>, RemoteError> {
    let mut options = json!({ "packets": packets });
    if let Ping::Tcp(port) = ping {
        options["protocol"] = json!("TCP");
        options["port"] = json!(port);
    }
    let mut location = location;
    location["limit"] = json!(probes);
    let body = json!({
        "type": "ping",
        "target": target.to_string(),
        "locations": [location],
        "measurementOptions": options,
    });

    let mut req = gp
        .http
        .post(format!("{}/measurements", gp.base))
        .json(&body);
    if let Some(token) = &gp.token {
        req = req.bearer_auth(token);
    }
    let res = req.send().await?;
    match res.status().as_u16() {
        202 => {}
        422 => return Err(RemoteError::NoProbes),
        429 => {
            let reset_secs = res
                .headers()
                .get("x-ratelimit-reset")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok());
            return Err(RemoteError::RateLimited { reset_secs });
        }
        code => {
            let text = res.text().await.unwrap_or_default();
            return Err(RemoteError::Other {
                message: format!("Globalping answered {code}: {}", text.trim()),
            });
        }
    }
    let Created { id } = res.json().await?;

    let start = Instant::now();
    loop {
        tokio::time::sleep(POLL_GAP).await;
        let m: Measurement = gp
            .http
            .get(format!("{}/measurements/{id}", gp.base))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if m.status != "in-progress" {
            return Ok(m
                .results
                .iter()
                .filter_map(ProbeResult::from_json)
                .collect());
        }
        if start.elapsed() > DEADLINE {
            return Err(RemoteError::Timeout);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipinfo_with_an_asn() {
        let info: IpInfo = serde_json::from_str(
            r#"{"ip":"203.0.113.7","city":"Paris","country":"FR","org":"AS3215 Orange S.A."}"#,
        )
        .unwrap();
        let me = parse_ipinfo(info);
        assert_eq!(me.asn, Some(3215));
        assert_eq!(me.isp.as_deref(), Some("Orange S.A."));
        assert_eq!(me.city.as_deref(), Some("Paris"));
        assert_eq!(me.country, "FR");
    }

    #[test]
    fn ipinfo_without_org() {
        let info: IpInfo = serde_json::from_str(r#"{"ip":"203.0.113.7","country":"FR"}"#).unwrap();
        let me = parse_ipinfo(info);
        assert_eq!((me.asn, me.isp, me.city), (None, None, None));
    }
}
