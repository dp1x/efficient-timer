//! Millisecond stopwatch with lap splits and CSV export.

use std::time::{Duration, Instant};

/// One recorded lap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lap {
    /// 1-based lap number.
    pub index: u32,
    /// Time since the previous lap.
    pub split: Duration,
    /// Total elapsed time at the end of this lap.
    pub total: Duration,
}

/// A stopwatch backed by a monotonic `Instant`.
#[derive(Debug, Clone, Default)]
pub struct Stopwatch {
    /// Time accumulated by previous run segments.
    accumulated: Duration,
    /// Start of the current run segment, while running.
    anchor: Option<Instant>,
    laps: Vec<Lap>,
}

impl Stopwatch {
    /// Whether the stopwatch is currently running.
    pub fn running(&self) -> bool {
        self.anchor.is_some()
    }

    /// Total elapsed time at `now`.
    pub fn elapsed(&self, now: Instant) -> Duration {
        match self.anchor {
            Some(anchor) => self.accumulated + now.saturating_duration_since(anchor),
            None => self.accumulated,
        }
    }

    pub fn laps(&self) -> &[Lap] {
        &self.laps
    }

    /// Time accumulated by completed run segments.
    pub fn accumulated(&self) -> Duration {
        self.accumulated
    }

    /// Start instant of the current run segment, while running.
    pub fn anchor(&self) -> Option<Instant> {
        self.anchor
    }

    /// Start or resume.
    pub fn start(&mut self, now: Instant) {
        if self.anchor.is_none() {
            self.anchor = Some(now);
        }
    }

    /// Pause, folding the current segment into the accumulated total.
    pub fn pause(&mut self, now: Instant) {
        if let Some(anchor) = self.anchor.take() {
            self.accumulated += now.saturating_duration_since(anchor);
        }
    }

    /// Reset to zero, clearing laps.
    pub fn reset(&mut self) {
        self.accumulated = Duration::ZERO;
        self.anchor = None;
        self.laps.clear();
    }

    /// Record a lap. Returns the new lap when elapsed time has advanced past the
    /// previous lap; otherwise no lap is recorded.
    pub fn lap(&mut self, now: Instant) -> Option<Lap> {
        let total = self.elapsed(now);
        let previous = self.laps.last().map(|lap| lap.total).unwrap_or_default();
        if total <= previous {
            return None;
        }
        let lap = Lap {
            index: self.laps.len() as u32 + 1,
            split: total - previous,
            total,
        };
        self.laps.push(lap);
        Some(lap)
    }

    /// Fastest recorded split, if any.
    pub fn fastest_lap(&self) -> Option<Duration> {
        self.laps.iter().map(|lap| lap.split).min()
    }

    /// Delta of `lap` against the fastest split: `(magnitude, is_slower)`.
    pub fn lap_delta(&self, lap: &Lap) -> Option<(Duration, bool)> {
        let fastest = self.fastest_lap()?;
        if lap.split > fastest {
            Some((lap.split - fastest, true))
        } else {
            Some((fastest - lap.split, false))
        }
    }

    /// Export laps as CSV (header + one line per lap, milliseconds integers).
    pub fn to_csv(&self) -> String {
        let mut out = String::from("lap,split_ms,total_ms\n");
        for lap in &self.laps {
            out.push_str(&format!(
                "{},{},{}\n",
                lap.index,
                lap.split.as_millis(),
                lap.total.as_millis()
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_pause_resume_accumulates() {
        let t0 = Instant::now();
        let mut sw = Stopwatch::default();
        assert!(!sw.running());
        assert_eq!(sw.elapsed(t0), Duration::ZERO);
        sw.start(t0);
        assert!(sw.running());
        assert_eq!(
            sw.elapsed(t0 + Duration::from_millis(500)),
            Duration::from_millis(500)
        );
        sw.pause(t0 + Duration::from_millis(500));
        assert!(!sw.running());
        // Paused: elapsed frozen.
        assert_eq!(
            sw.elapsed(t0 + Duration::from_secs(50)),
            Duration::from_millis(500)
        );
        sw.start(t0 + Duration::from_secs(50));
        assert_eq!(
            sw.elapsed(t0 + Duration::from_secs(50) + Duration::from_millis(250)),
            Duration::from_millis(750)
        );
    }

    #[test]
    fn laps_record_splits_and_totals() {
        let t0 = Instant::now();
        let mut sw = Stopwatch::default();
        sw.start(t0);
        let lap1 = sw.lap(t0 + Duration::from_secs(1)).expect("first lap");
        let lap2 = sw.lap(t0 + Duration::from_secs(3)).expect("second lap");
        let lap3 = sw.lap(t0 + Duration::from_secs(6)).expect("third lap");
        assert_eq!(lap1.index, 1);
        assert_eq!(lap1.split, Duration::from_secs(1));
        assert_eq!(lap2.split, Duration::from_secs(2));
        assert_eq!(lap3.split, Duration::from_secs(3));
        assert_eq!(lap3.total, Duration::from_secs(6));
        let sum: Duration = sw.laps().iter().map(|lap| lap.split).sum();
        assert_eq!(
            sum,
            sw.laps().last().map(|lap| lap.total).unwrap_or_default()
        );
        assert_eq!(sw.fastest_lap(), Some(Duration::from_secs(1)));
        let (delta, slower) = sw.lap_delta(&lap3).expect("delta");
        assert!(slower);
        assert_eq!(delta, Duration::from_secs(2));
        let (delta, slower) = sw.lap_delta(&lap1).expect("delta");
        assert!(!slower);
        assert_eq!(delta, Duration::ZERO);
    }

    #[test]
    fn lap_without_progress_is_rejected() {
        let t0 = Instant::now();
        let mut sw = Stopwatch::default();
        sw.start(t0);
        assert!(sw.lap(t0).is_none());
        assert!(sw.lap(t0 + Duration::from_secs(1)).is_some());
        assert!(sw.lap(t0 + Duration::from_secs(1)).is_none());
    }

    #[test]
    fn reset_clears_everything() {
        let t0 = Instant::now();
        let mut sw = Stopwatch::default();
        sw.start(t0);
        sw.lap(t0 + Duration::from_secs(1));
        sw.reset();
        assert!(!sw.running());
        assert!(sw.laps().is_empty());
        assert_eq!(sw.elapsed(t0 + Duration::from_secs(100)), Duration::ZERO);
    }

    #[test]
    fn csv_export_has_one_line_per_lap() {
        let t0 = Instant::now();
        let mut sw = Stopwatch::default();
        assert_eq!(sw.to_csv(), "lap,split_ms,total_ms\n");
        sw.start(t0);
        sw.lap(t0 + Duration::from_millis(1500));
        sw.lap(t0 + Duration::from_millis(4000));
        let csv = sw.to_csv();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1], "1,1500,1500");
        assert_eq!(lines[2], "2,2500,4000");
    }
}
