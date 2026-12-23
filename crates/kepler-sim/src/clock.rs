//! Time: the tick, the calendar, and the scheduler's idea of "due".
//!
//! One tick is one sim minute. Tick 0 is 00:00 on day 1 of month 1, year 1.
//! The calendar is twelve months of thirty days so that every cadence is a
//! fixed number of ticks.

use serde::{Deserialize, Serialize};

/// Sim minutes since the founding. Signed because founders were born before it.
pub type Tick = i64;

pub const HOUR: Tick = 60;
pub const DAY: Tick = 24 * HOUR;
pub const MONTH: Tick = 30 * DAY;
pub const YEAR: Tick = 12 * MONTH;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Date {
    /// Year 1 is the founding year. Years at or below 0 lie before it.
    pub year: i64,
    /// 1..=12
    pub month: u8,
    /// 1..=30
    pub day: u8,
    /// 0..=23
    pub hour: u8,
    /// 0..=59
    pub minute: u8,
}

impl Date {
    pub fn at(tick: Tick) -> Self {
        let in_year = tick.rem_euclid(YEAR);
        Self {
            year: tick.div_euclid(YEAR) + 1,
            month: (in_year / MONTH + 1) as u8,
            day: (in_year % MONTH / DAY + 1) as u8,
            hour: (in_year % DAY / HOUR) as u8,
            minute: (in_year % HOUR) as u8,
        }
    }

    /// 0..=359
    pub fn day_of_year(self) -> u16 {
        (u16::from(self.month) - 1) * 30 + u16::from(self.day) - 1
    }

    pub fn season(self) -> Season {
        match self.month {
            3..=5 => Season::Spring,
            6..=8 => Season::Summer,
            9..=11 => Season::Autumn,
            _ => Season::Winter,
        }
    }
}

impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Y{} M{:02} D{:02} {:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

/// A system with this period runs whenever the clock lands on a multiple of it.
pub fn is_due(tick: Tick, period: Tick) -> bool {
    tick % period == 0
}

/// The first tick after `tick` at which something with this period is due.
pub fn next_due(tick: Tick, period: Tick) -> Tick {
    (tick.div_euclid(period) + 1) * period
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_round_numbers() {
        assert_eq!(Date::at(0).to_string(), "Y1 M01 D01 00:00");
        assert_eq!(Date::at(YEAR - 1).to_string(), "Y1 M12 D30 23:59");
        assert_eq!(Date::at(YEAR).to_string(), "Y2 M01 D01 00:00");
        assert_eq!(Date::at(-1).to_string(), "Y0 M12 D30 23:59");
        assert_eq!(Date::at(YEAR - 1).day_of_year(), 359);
    }

    #[test]
    fn next_due_is_strictly_later() {
        assert_eq!(next_due(0, HOUR), 60);
        assert_eq!(next_due(59, HOUR), 60);
        assert_eq!(next_due(60, HOUR), 120);
        assert!(is_due(120, HOUR) && !is_due(121, HOUR));
    }
}
