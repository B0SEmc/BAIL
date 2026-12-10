//! Round-trip statistics, ported from GeoPing's `stats.rs`.

use std::time::Duration;

/// Summary of a series of probes. Times are in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Stats {
    /// Probes sent.
    pub sent: usize,
    /// Probes that got an answer.
    pub received: usize,
    /// Share of probes without an answer, in percent.
    pub loss_pct: f64,
    pub min_ms: f64,
    pub median_ms: f64,
    pub avg_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    /// Spread of the round trips: p95 minus p5, as GeoPing reports it.
    pub jitter_ms: f64,
}

impl Stats {
    /// Builds the summary from one entry per probe sent: `Some(rtt)` when it
    /// was answered, `None` when it timed out.
    ///
    /// Returns `None` when nothing was sent. When nothing came back, the
    /// timing fields are `NaN` and `loss_pct` is 100.
    pub fn from_samples(samples: &[Option<Duration>]) -> Option<Self> {
        let sent = samples.len();
        if sent == 0 {
            return None;
        }
        let mut rtts: Vec<f64> = samples
            .iter()
            .flatten()
            .map(|d| d.as_secs_f64() * 1000.0)
            .collect();
        let received = rtts.len();
        let loss_pct = (sent - received) as f64 / sent as f64 * 100.0;
        if received == 0 {
            return Some(Self {
                sent,
                received,
                loss_pct,
                min_ms: f64::NAN,
                median_ms: f64::NAN,
                avg_ms: f64::NAN,
                p95_ms: f64::NAN,
                max_ms: f64::NAN,
                jitter_ms: f64::NAN,
            });
        }
        rtts.sort_by(f64::total_cmp);
        let avg_ms = rtts.iter().sum::<f64>() / received as f64;
        Some(Self {
            sent,
            received,
            loss_pct,
            min_ms: rtts[0],
            median_ms: percentile(&rtts, 0.5),
            avg_ms,
            p95_ms: percentile(&rtts, 0.95),
            max_ms: rtts[received - 1],
            jitter_ms: percentile(&rtts, 0.95) - percentile(&rtts, 0.05),
        })
    }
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

    fn ms(v: u64) -> Option<Duration> {
        Some(Duration::from_millis(v))
    }

    #[test]
    fn nothing_sent() {
        assert_eq!(Stats::from_samples(&[]), None);
    }

    #[test]
    fn all_lost() {
        let s = Stats::from_samples(&[None, None]).unwrap();
        assert_eq!(s.received, 0);
        assert_eq!(s.loss_pct, 100.0);
        assert!(s.median_ms.is_nan());
    }

    #[test]
    fn series_with_one_loss() {
        let s = Stats::from_samples(&[ms(10), ms(20), None, ms(30), ms(40)]).unwrap();
        assert_eq!((s.sent, s.received), (5, 4));
        assert_eq!(s.loss_pct, 20.0);
        assert_eq!(s.min_ms, 10.0);
        assert_eq!(s.max_ms, 40.0);
        assert_eq!(s.median_ms, 25.0);
        assert_eq!(s.avg_ms, 25.0);
        // p95 = 38.5 and p5 = 11.5 on [10, 20, 30, 40].
        assert!((s.jitter_ms - 27.0).abs() < 1e-9);
    }

    #[test]
    fn single_answer() {
        let s = Stats::from_samples(&[ms(12)]).unwrap();
        assert_eq!(s.median_ms, 12.0);
        assert_eq!(s.jitter_ms, 0.0);
    }
}
