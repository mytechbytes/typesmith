//! When a schedule is due: a cron line read in a time zone.
//!
//! The five fields are the minute, hour, day of the month, month and day of the
//! week, each `*`, a number, a range, a list or a step. A day of the week is 0
//! to 7, with Sunday as either end. When both days are given, either will do.

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

#[derive(Debug)]
pub struct Cron {
    /// Each a set of the values that match, one bit for each.
    minutes: u64,
    hours: u64,
    days: u64,
    months: u64,
    weekdays: u64,
    any_day: bool,
    any_weekday: bool,
}

fn field(text: &str, least: u32, most: u32) -> Result<u64, String> {
    let wrong = || format!("\"{text}\" is not {least} to {most}, *, a range, a list or a step.");
    let number = |word: &str| {
        word.parse::<u32>()
            .ok()
            .filter(|n| (least..=most).contains(n))
            .ok_or_else(wrong)
    };
    let mut set = 0;
    for part in text.split(',') {
        let (span, step) = match part.split_once('/') {
            Some((span, step)) => {
                let step = step.parse::<usize>().ok().filter(|s| *s > 0);
                (span, Some(step.ok_or_else(wrong)?))
            }
            None => (part, None),
        };
        let (from, to) = match span.split_once('-') {
            _ if span == "*" => (least, most),
            Some((from, to)) => (number(from)?, number(to)?),
            // `5/10` starts at 5 and goes on to the end.
            None => {
                let from = number(span)?;
                (from, if step.is_some() { most } else { from })
            }
        };
        if from > to {
            return Err(wrong());
        }
        for value in (from..=to).step_by(step.unwrap_or(1)) {
            set |= 1 << value;
        }
    }
    Ok(set)
}

fn has(set: u64, value: i8) -> bool {
    set & (1 << value) != 0
}

impl Cron {
    pub fn parse(line: &str) -> Result<Self, String> {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [minutes, hours, days, months, weekdays] = fields[..] else {
            return Err("A cron line has five fields, such as 0 6 * * 1.".into());
        };
        let mut week = field(weekdays, 0, 7)?;
        // 7 is Sunday too.
        week |= week >> 7;
        Ok(Self {
            minutes: field(minutes, 0, 59)?,
            hours: field(hours, 0, 23)?,
            days: field(days, 1, 31)?,
            months: field(months, 1, 12)?,
            weekdays: week & 0x7f,
            any_day: days == "*",
            any_weekday: weekdays == "*",
        })
    }

    fn on(&self, at: DateTime) -> bool {
        let day = has(self.days, at.day());
        let weekday = has(self.weekdays, at.weekday().to_sunday_zero_offset());
        match (self.any_day, self.any_weekday) {
            (false, false) => day || weekday,
            _ => day && weekday,
        }
    }

    /// The first time after `after`, in seconds. `None` if there is none within
    /// five years, such as for the 30th of February.
    ///
    /// A time the clocks skip is taken as the same time later; one they pass
    /// twice is taken once.
    pub fn next(&self, after: i64, zone: &TimeZone) -> Option<i64> {
        let start = Timestamp::from_second(after)
            .ok()?
            .to_zoned_datetime(zone.clone());
        let mut at = start.datetime().with().second(0).subsec_nanosecond(0);
        let mut time = at.build().ok()?.checked_add(1.minute()).ok()?;
        let end = start.year().checked_add(5)?;
        while time.year() <= end {
            if !has(self.months, time.month()) {
                let month = time.date().first_of_month().checked_add(1.month()).ok()?;
                time = month.at(0, 0, 0, 0);
            } else if !self.on(time) {
                time = time.date().tomorrow().ok()?.at(0, 0, 0, 0);
            } else if !has(self.hours, time.hour()) {
                at = time.with().minute(0);
                time = at.build().ok()?.checked_add(1.hour()).ok()?;
            } else {
                if has(self.minutes, time.minute()) {
                    let found = zone.to_timestamp(time).ok()?.as_second();
                    if found > after {
                        return Some(found);
                    }
                }
                time = time.checked_add(1.minute()).ok()?;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(name: &str) -> TimeZone {
        TimeZone::get(name).unwrap()
    }

    /// The next `count` times after `from`, as written in the zone.
    fn next(line: &str, from: &str, name: &str, count: usize) -> Vec<String> {
        let cron = Cron::parse(line).unwrap();
        let zone = zone(name);
        let mut at = from.parse::<Timestamp>().unwrap().as_second();
        (0..count)
            .map(|_| {
                at = cron.next(at, &zone).unwrap();
                let time = Timestamp::from_second(at).unwrap();
                time.to_zoned_datetime(zone.clone()).datetime().to_string()
            })
            .collect()
    }

    #[test]
    fn times_are_read_in_the_zone() {
        // 6 on Mondays in India, which is half past midnight UTC.
        assert_eq!(
            next("0 6 * * 1", "2026-12-26T00:00:00Z", "Asia/Kolkata", 2),
            ["2026-12-28T06:00:00", "2027-01-04T06:00:00"]
        );
        assert_eq!(
            next("*/20 9-10 1 * *", "2026-12-31T23:00:00Z", "UTC", 4),
            [
                "2027-01-01T09:00:00",
                "2027-01-01T09:20:00",
                "2027-01-01T09:40:00",
                "2027-01-01T10:00:00"
            ]
        );
        // Either day will do when both are given.
        assert_eq!(
            next("0 0 13 * 5", "2026-12-10T00:00:00Z", "UTC", 2),
            ["2026-12-11T00:00:00", "2026-12-13T00:00:00"]
        );
    }

    #[test]
    fn clocks_that_change_give_one_run_each_day() {
        // 2:30 does not exist on 14 March in New York.
        assert_eq!(
            next("30 2 * * *", "2027-03-13T12:00:00Z", "America/New_York", 2),
            ["2027-03-14T03:30:00", "2027-03-15T02:30:00"]
        );
        // 1:30 happens twice on 7 November.
        assert_eq!(
            next("30 1 * * *", "2027-11-06T12:00:00Z", "America/New_York", 2),
            ["2027-11-07T01:30:00", "2027-11-08T01:30:00"]
        );
    }

    #[test]
    fn what_cannot_be_is_refused() {
        for wrong in [
            "",
            "* * * *",
            "60 * * * *",
            "* 5-2 * * *",
            "*/0 * * * *",
            "a * * * *",
        ] {
            assert!(Cron::parse(wrong).is_err(), "{wrong}");
        }
        let never = Cron::parse("0 0 30 2 *").unwrap();
        assert_eq!(never.next(0, &zone("UTC")), None);
    }
}
