//! When a song was made, as short as it can be said: a time today, a day this week, else a date.

use vopre_core::songs::{DateGroup, date_group};

use crate::t;

const DAY: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum When {
    Time {
        hour: i64,
        minute: i64,
    },
    /// 0 is Monday.
    Weekday(usize),
    /// The month from 0. The year is left out when it is this one.
    Date {
        year: Option<i64>,
        month: usize,
        day: i64,
    },
}

/// `time` and `now` are in Unix seconds, `utc_offset` as [`vopre_core::songs::arrange`] takes it.
pub(super) fn text(time: i64, now: i64, utc_offset: impl Fn(i64) -> i64) -> String {
    let nth = |names: String, ix: usize| names.split(' ').nth(ix).unwrap_or_default().to_owned();
    match when(time, now, utc_offset) {
        When::Time { hour, minute } => format!("{hour:02}:{minute:02}"),
        When::Weekday(day) => nth(t!("songs.date.weekdays"), day),
        When::Date { year, month, day } => {
            let month = nth(t!("songs.date.months"), month);
            match year {
                None => t!("songs.date.day", month = month, day = day),
                Some(year) => t!(
                    "songs.date.with_year",
                    year = year,
                    month = month,
                    day = day
                ),
            }
        }
    }
}

fn when(time: i64, now: i64, utc_offset: impl Fn(i64) -> i64) -> When {
    let local = |time: i64| time + utc_offset(time);
    let day = local(time).div_euclid(DAY);
    match date_group(time, now, &utc_offset) {
        DateGroup::Today => {
            let minutes = local(time).rem_euclid(DAY) / 60;
            When::Time {
                hour: minutes / 60,
                minute: minutes % 60,
            }
        }
        // 1970-01-01 was a Thursday.
        DateGroup::ThisWeek => When::Weekday((day + 3).rem_euclid(7) as usize),
        DateGroup::Earlier => {
            let (this_year, ..) = date(local(now).div_euclid(DAY));
            let (year, month, day) = date(day);
            When::Date {
                year: (year != this_year).then_some(year),
                month,
                day,
            }
        }
    }
}

/// The year, the month (from 0) and the day of the month, `days` after 1970-01-01.
fn date(days: i64) -> (i64, usize, i64) {
    // Years are counted from March here, so that a leap day is the last of its year; 400 of them
    // always have the same number of days.
    const DAYS_IN_400_YEARS: i64 = 146_097;
    let days = days + 719_468;
    let era = days.div_euclid(DAYS_IN_400_YEARS);
    let day = days.rem_euclid(DAYS_IN_400_YEARS);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let from_march = (5 * day + 2) / 153;
    let month = (from_march + 2) % 12;
    let year = year + era * 400 + i64::from(month < 2);
    (year, month as usize, day - (153 * from_march + 2) / 5 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 60 * 60;
    /// Wednesday 2026-12-23, 00:00 UTC.
    const WEDNESDAY: i64 = 1_797_984_000;

    #[test]
    fn dates_around_leap_days_and_new_year() {
        for (days, expected) in [
            (0, (1970, 0, 1)),
            (-1, (1969, 11, 31)),
            (11_016, (2000, 1, 29)),
            (11_017, (2000, 2, 1)),
            (20_088, (2024, 11, 31)),
            (20_089, (2025, 0, 1)),
            (WEDNESDAY / DAY, (2026, 11, 23)),
        ] {
            assert_eq!(date(days), expected, "{days}");
        }
    }

    #[test]
    fn as_short_as_it_can_be_said() {
        // One hour east of UTC.
        let when = |time| when(time, WEDNESDAY + 12 * HOUR, |_| HOUR);
        let time = |hour, minute| When::Time { hour, minute };
        assert_eq!(when(WEDNESDAY + 5 * 60), time(1, 5));
        assert_eq!(when(WEDNESDAY - HOUR), time(0, 0));
        assert_eq!(when(WEDNESDAY - HOUR - 1), When::Weekday(1));
        assert_eq!(when(WEDNESDAY - 2 * DAY), When::Weekday(0));
        let date = |year, month, day| When::Date { year, month, day };
        // The Sunday before, and the year before.
        assert_eq!(when(WEDNESDAY - 3 * DAY), date(None, 11, 20));
        assert_eq!(when(WEDNESDAY - 365 * DAY), date(Some(2025), 11, 23));
    }

    #[test]
    fn every_language_has_all_names() {
        let texts: serde_yaml::Value =
            serde_yaml::from_str(include_str!("../../locales/app.yml")).unwrap();
        let names = &texts["songs"]["date"];
        for (key, count) in [("months", 12), ("weekdays", 7)] {
            for (language, all) in names[key].as_mapping().unwrap() {
                let all = all.as_str().unwrap().split(' ');
                assert_eq!(all.count(), count, "{key} in {language:?}");
            }
        }
    }
}
