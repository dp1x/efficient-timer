//! Monotonic time-keeping state machines: countdown timers, alarms, stopwatch.
//!
//! Timers and the stopwatch are driven exclusively by [`std::time::Instant`] so they
//! never drift when the wall clock is corrected by NTP. Alarms are wall-clock
//! scheduled and therefore resolve through `chrono`'s timezone-aware arithmetic.

pub mod alarm;
pub mod stopwatch;
pub mod timer;
