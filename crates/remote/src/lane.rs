//! Choosing probes for a lane, and summarising what they saw.

use serde::Serialize;
use serde_json::{Value, json};

use crate::{Lane, UserLocation};

/// Locations to try for a lane, narrowest first.
pub(crate) fn locations(lane: Lane, me: &UserLocation) -> Vec<Value> {
    match lane {
        // Other users of the same ISP. Without an ASN there is no one to compare with.
        Lane::Neighbours => me
            .asn
            .map(|asn| {
                vec![json!({ "country": me.country, "asn": asn, "tags": ["eyeball-network"] })]
            })
            .unwrap_or_default(),
        Lane::Optimal => {
            let mut v = Vec::new();
            if let Some(city) = &me.city {
                v.push(
                    json!({ "country": me.country, "city": city, "tags": ["datacenter-network"] }),
                );
            }
            // The US is too wide to stand for "near you": try the state first.
            if let Some(state) = us_state(me) {
                v.push(json!({ "country": "US", "state": state, "tags": ["datacenter-network"] }));
            }
            v.push(json!({ "country": me.country, "tags": ["datacenter-network"] }));
            v
        }
    }
}

/// Globalping wants US states as two-letter codes, ipinfo.io gives their names.
fn us_state(me: &UserLocation) -> Option<String> {
    if me.country != "US" {
        return None;
    }
    let region = me.region.as_deref()?;
    US_STATES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(region))
        .map(|(_, code)| code.to_string())
}

const US_STATES: &[(&str, &str)] = &[
    ("Alabama", "AL"),
    ("Alaska", "AK"),
    ("Arizona", "AZ"),
    ("Arkansas", "AR"),
    ("California", "CA"),
    ("Colorado", "CO"),
    ("Connecticut", "CT"),
    ("Delaware", "DE"),
    ("District of Columbia", "DC"),
    ("Florida", "FL"),
    ("Georgia", "GA"),
    ("Hawaii", "HI"),
    ("Idaho", "ID"),
    ("Illinois", "IL"),
    ("Indiana", "IN"),
    ("Iowa", "IA"),
    ("Kansas", "KS"),
    ("Kentucky", "KY"),
    ("Louisiana", "LA"),
    ("Maine", "ME"),
    ("Maryland", "MD"),
    ("Massachusetts", "MA"),
    ("Michigan", "MI"),
    ("Minnesota", "MN"),
    ("Mississippi", "MS"),
    ("Missouri", "MO"),
    ("Montana", "MT"),
    ("Nebraska", "NE"),
    ("Nevada", "NV"),
    ("New Hampshire", "NH"),
    ("New Jersey", "NJ"),
    ("New Mexico", "NM"),
    ("New York", "NY"),
    ("North Carolina", "NC"),
    ("North Dakota", "ND"),
    ("Ohio", "OH"),
    ("Oklahoma", "OK"),
    ("Oregon", "OR"),
    ("Pennsylvania", "PA"),
    ("Rhode Island", "RI"),
    ("South Carolina", "SC"),
    ("South Dakota", "SD"),
    ("Tennessee", "TN"),
    ("Texas", "TX"),
    ("Utah", "UT"),
    ("Vermont", "VT"),
    ("Virginia", "VA"),
    ("Washington", "WA"),
    ("West Virginia", "WV"),
    ("Wisconsin", "WI"),
    ("Wyoming", "WY"),
];

/// One outside probe's view of the target.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProbeResult {
    pub city: String,
    pub country: String,
    pub asn: u32,
    pub network: String,
    /// Median of the packets' round trips, `None` when nothing came back.
    pub rtt_ms: Option<f64>,
    pub loss_pct: f64,
    /// Spread of the packets' round trips (p95 − p5).
    pub jitter_ms: Option<f64>,
}

impl ProbeResult {
    /// Reads one entry of a finished measurement's `results`. Probes that
    /// failed or went offline are skipped.
    pub(crate) fn from_json(item: &Value) -> Option<Self> {
        let probe = &item["probe"];
        let result = &item["result"];
        if result["status"] != "finished" {
            return None;
        }
        let mut rtts: Vec<f64> = result["timings"]
            .as_array()
            .map(|t| t.iter().filter_map(|p| p["rtt"].as_f64()).collect())
            .unwrap_or_default();
        rtts.sort_by(f64::total_cmp);
        let rtt_ms = if rtts.is_empty() {
            result["stats"]["avg"].as_f64()
        } else {
            Some(percentile(&rtts, 0.5))
        };
        let jitter_ms = (rtts.len() > 1).then(|| percentile(&rtts, 0.95) - percentile(&rtts, 0.05));
        Some(Self {
            city: probe["city"].as_str().unwrap_or_default().to_string(),
            country: probe["country"].as_str().unwrap_or_default().to_string(),
            asn: probe["asn"].as_u64().unwrap_or_default() as u32,
            network: probe["network"].as_str().unwrap_or_default().to_string(),
            rtt_ms,
            loss_pct: result["stats"]["loss"].as_f64().unwrap_or(100.0),
            jitter_ms,
        })
    }
}

/// A lane in three numbers, comparable with the local measurement.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LaneSummary {
    /// Median over the probes of each probe's median round trip.
    pub rtt_ms: f64,
    /// Average loss over the probes.
    pub loss_pct: f64,
    /// Median over the probes of each probe's jitter.
    pub jitter_ms: f64,
}

/// What a lane's probes saw.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LaneResult {
    pub lane: Lane,
    pub probes: Vec<ProbeResult>,
    /// `None` when no probe got an answer from the target.
    pub summary: Option<LaneSummary>,
}

impl LaneResult {
    pub(crate) fn new(lane: Lane, probes: Vec<ProbeResult>) -> Self {
        let summary = summarise(&probes);
        Self {
            lane,
            probes,
            summary,
        }
    }
}

fn summarise(probes: &[ProbeResult]) -> Option<LaneSummary> {
    let mut rtts: Vec<f64> = probes.iter().filter_map(|p| p.rtt_ms).collect();
    if rtts.is_empty() {
        return None;
    }
    rtts.sort_by(f64::total_cmp);
    let mut jitters: Vec<f64> = probes.iter().filter_map(|p| p.jitter_ms).collect();
    jitters.sort_by(f64::total_cmp);
    Some(LaneSummary {
        rtt_ms: percentile(&rtts, 0.5),
        loss_pct: probes.iter().map(|p| p.loss_pct).sum::<f64>() / probes.len() as f64,
        jitter_ms: if jitters.is_empty() {
            0.0
        } else {
            percentile(&jitters, 0.5)
        },
    })
}

/// Linear interpolation between the closest ranks of sorted, non-empty data.
fn percentile(sorted: &[f64], p: f64) -> f64 {
    let i = p * (sorted.len() - 1) as f64;
    let (lo, hi) = (i.floor() as usize, i.ceil() as usize);
    sorted[lo] + (i - i.floor()) * (sorted[hi] - sorted[lo])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me(city: Option<&str>, asn: Option<u32>) -> UserLocation {
        UserLocation {
            ip: "203.0.113.7".into(),
            country: "FR".into(),
            city: city.map(Into::into),
            region: None,
            asn,
            isp: None,
        }
    }

    #[test]
    fn neighbours_need_an_asn() {
        assert!(locations(Lane::Neighbours, &me(Some("Paris"), None)).is_empty());
        let l = locations(Lane::Neighbours, &me(Some("Paris"), Some(3215)));
        assert_eq!(
            l,
            vec![json!({"country": "FR", "asn": 3215, "tags": ["eyeball-network"]})]
        );
    }

    #[test]
    fn optimal_widens_from_city_to_country() {
        let l = locations(Lane::Optimal, &me(Some("Paris"), Some(3215)));
        assert_eq!(l.len(), 2);
        assert_eq!(l[0]["city"], "Paris");
        assert!(l[1].get("city").is_none());
        assert_eq!(locations(Lane::Optimal, &me(None, None)).len(), 1);
    }

    #[test]
    fn optimal_in_the_us_tries_the_state() {
        let mut m = me(Some("Council Bluffs"), None);
        m.country = "US".into();
        m.region = Some("Iowa".into());
        let l = locations(Lane::Optimal, &m);
        assert_eq!(l.len(), 3);
        assert_eq!(l[1]["state"], "IA");
    }

    #[test]
    fn reads_the_api_example() {
        let m: Value = serde_json::from_str(include_str!("../tests/fixtures/ping.json")).unwrap();
        let probes: Vec<ProbeResult> = m["results"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(ProbeResult::from_json)
            .collect();
        // The fixture has three finished probes, one with total loss, and one failed probe.
        assert_eq!(probes.len(), 3);
        assert_eq!(probes[0].city, "Paris");
        assert_eq!(probes[0].rtt_ms, Some(12.5));
        assert_eq!(probes[2].rtt_ms, None);
        assert_eq!(probes[2].loss_pct, 100.0);

        let lane = LaneResult::new(Lane::Optimal, probes);
        let s = lane.summary.unwrap();
        assert_eq!(s.rtt_ms, 14.0); // median of 12.5 and 15.5
        assert!((s.loss_pct - (0.0 + 12.5 + 100.0) / 3.0).abs() < 1e-9);
    }

    #[test]
    fn lane_without_answers_has_no_summary() {
        let lost = ProbeResult {
            city: "Lyon".into(),
            country: "FR".into(),
            asn: 1,
            network: "x".into(),
            rtt_ms: None,
            loss_pct: 100.0,
            jitter_ms: None,
        };
        assert_eq!(LaneResult::new(Lane::Neighbours, vec![lost]).summary, None);
    }
}
