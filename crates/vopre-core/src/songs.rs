//! What the Songs page shows of `songs.list`: search, filter, order and the groups by date.

use std::cmp::Reverse;

use vopre_protocol::Song;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SongFilter {
    #[default]
    All,
    Midi,
    Lyrics,
    BackingTracks,
}

impl SongFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Midi, Self::Lyrics, Self::BackingTracks];

    pub fn accepts(self, song: &Song) -> bool {
        match self {
            Self::All => true,
            Self::Midi => song.has_midi,
            Self::Lyrics => song.has_lyrics,
            Self::BackingTracks => song.has_mmo,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SongSort {
    /// In groups by date.
    #[default]
    Newest,
    Name,
}

impl SongSort {
    pub const ALL: [Self; 2] = [Self::Newest, Self::Name];
}

/// What the user asked the list for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SongQuery {
    /// Every word of it must be in the name, ignoring case.
    pub text: String,
    pub filter: SongFilter,
    pub sort: SongSort,
}

impl SongQuery {
    /// Shows every song, so an empty list means that there are none.
    pub fn shows_all(&self) -> bool {
        self.text.trim().is_empty() && self.filter == SongFilter::All
    }

    pub fn accepts(&self, song: &Song) -> bool {
        let name = song.name.to_lowercase();
        let mut words = self.text.split_whitespace();
        self.filter.accepts(song) && words.all(|word| name.contains(&word.to_lowercase()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateGroup {
    Today,
    /// Since Monday, without today.
    ThisWeek,
    Earlier,
}

/// Songs under one title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongSection {
    /// `None` when the list isn't sorted by date.
    pub group: Option<DateGroup>,
    /// Indexes into the list that was read.
    pub songs: Vec<usize>,
}

/// The songs `query` finds, in its order. `now` is in Unix seconds; `utc_offset` gives the local
/// time zone's offset from UTC, in seconds, at a time (it changes with daylight saving). Without
/// any song there is no section.
pub fn arrange(
    songs: &[Song],
    query: &SongQuery,
    now: i64,
    utc_offset: impl Fn(i64) -> i64,
) -> Vec<SongSection> {
    let mut found: Vec<usize> = (0..songs.len())
        .filter(|&ix| query.accepts(&songs[ix]))
        .collect();
    // Two songs can share a name: the folder makes the order total.
    let by_name = |ix: usize| (songs[ix].name.to_lowercase(), &songs[ix].dir);
    if query.sort == SongSort::Name {
        found.sort_by_key(|&ix| by_name(ix));
        let section = SongSection {
            group: None,
            songs: found,
        };
        return if section.songs.is_empty() {
            Vec::new()
        } else {
            vec![section]
        };
    }
    found.sort_by_key(|&ix| (Reverse(songs[ix].modified), by_name(ix)));
    let mut sections: Vec<SongSection> = Vec::new();
    for ix in found {
        let group = Some(date_group(songs[ix].modified, now, &utc_offset));
        match sections.last_mut() {
            Some(section) if section.group == group => section.songs.push(ix),
            _ => sections.push(SongSection {
                group,
                songs: vec![ix],
            }),
        }
    }
    sections
}

/// The group of `time`, both in Unix seconds. A time after `now` (a clock that was set back)
/// counts as today.
pub fn date_group(time: i64, now: i64, utc_offset: impl Fn(i64) -> i64) -> DateGroup {
    // Local days since 1970-01-01, which was a Thursday.
    let day = |time: i64| (time + utc_offset(time)).div_euclid(24 * 60 * 60);
    let today = day(now);
    let monday = today - (today + 3).rem_euclid(7);
    match day(time) {
        day if day >= today => DateGroup::Today,
        day if day >= monday => DateGroup::ThisWeek,
        _ => DateGroup::Earlier,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 60 * 60;
    const DAY: i64 = 24 * HOUR;
    /// Wednesday 2026-12-23, 00:00 UTC.
    const WEDNESDAY: i64 = 1_797_984_000;

    fn song(name: &str, modified: i64) -> Song {
        Song {
            name: name.into(),
            dir: format!("songs/{name}").into(),
            modified,
            has_stems: true,
            has_midi: false,
            has_lyrics: false,
            has_mmo: false,
            can_redo: true,
        }
    }

    fn names<'a>(songs: &'a [Song], sections: &[SongSection]) -> Vec<&'a str> {
        let all = sections.iter().flat_map(|section| &section.songs);
        all.map(|&ix| &*songs[ix].name).collect()
    }

    #[test]
    fn groups_change_at_local_midnight_and_on_monday() {
        use DateGroup::{Earlier, ThisWeek, Today};
        // Two hours east of UTC: Wednesday starts at 22:00 UTC the day before.
        let offset = 2 * HOUR;
        let group = |time, now| date_group(time, now, |_| offset);
        let midnight = WEDNESDAY - offset;
        let now = midnight + 10 * HOUR;
        assert_eq!(group(midnight, now), Today);
        assert_eq!(group(midnight - 1, now), ThisWeek);
        assert_eq!(group(midnight - 1, midnight - 1), Today);
        assert_eq!(group(now + DAY, now), Today, "from the future");
        let monday = midnight - 2 * DAY;
        assert_eq!(group(monday, now), ThisWeek);
        assert_eq!(group(monday - 1, now), Earlier);
        // On Monday itself only today is this week.
        assert_eq!(group(monday, monday), Today);
        assert_eq!(group(monday - 1, monday), Earlier);
        assert_eq!(group(0, now), Earlier);

        // West of UTC the same moment is still Tuesday.
        assert_eq!(date_group(WEDNESDAY - 1, WEDNESDAY, |_| -HOUR), Today);
        assert_eq!(date_group(WEDNESDAY - 1, WEDNESDAY, |_| 0), ThisWeek);
    }

    #[test]
    fn daylight_saving_moves_midnight() {
        // The clock went back an hour on Tuesday noon.
        let change = WEDNESDAY - 12 * HOUR;
        let offset = |time| if time < change { HOUR } else { 0 };
        let monday = WEDNESDAY - 2 * DAY - HOUR;
        assert_eq!(date_group(monday, WEDNESDAY, offset), DateGroup::ThisWeek);
        assert_eq!(
            date_group(monday - 1, WEDNESDAY, offset),
            DateGroup::Earlier
        );
    }

    #[test]
    fn newest_first_in_groups() {
        let songs = [
            song("Old", WEDNESDAY - 30 * DAY),
            song("b", WEDNESDAY),
            song("Tuesday", WEDNESDAY - DAY),
            song("A", WEDNESDAY),
        ];
        let now = WEDNESDAY + HOUR;
        let sections = arrange(&songs, &SongQuery::default(), now, |_| 0);
        let groups: Vec<_> = sections.iter().filter_map(|s| s.group).collect();
        use DateGroup::{Earlier, ThisWeek, Today};
        assert_eq!(groups, [Today, ThisWeek, Earlier]);
        assert_eq!(names(&songs, &sections), ["A", "b", "Tuesday", "Old"]);

        let by_name = SongQuery {
            sort: SongSort::Name,
            ..SongQuery::default()
        };
        let sections = arrange(&songs, &by_name, now, |_| 0);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].group, None);
        assert_eq!(names(&songs, &sections), ["A", "b", "Old", "Tuesday"]);
        assert!(arrange(&[], &by_name, now, |_| 0).is_empty());
    }

    #[test]
    fn search_and_filters() {
        let mut songs = [
            song("Evening Demo", 3),
            song("晚安 demo", 2),
            song("Other", 1),
        ];
        songs[0].has_midi = true;
        songs[1].has_lyrics = true;
        songs[2].has_mmo = true;
        let found = |text: &str, filter| {
            let query = SongQuery {
                text: text.into(),
                filter,
                ..SongQuery::default()
            };
            names(&songs, &arrange(&songs, &query, 0, |_| 0)).join(",")
        };
        assert_eq!(found(" DEMO ", SongFilter::All), "Evening Demo,晚安 demo");
        assert_eq!(found("demo 晚", SongFilter::All), "晚安 demo");
        assert_eq!(found("", SongFilter::Midi), "Evening Demo");
        assert_eq!(found("", SongFilter::Lyrics), "晚安 demo");
        assert_eq!(found("", SongFilter::BackingTracks), "Other");
        assert_eq!(found("other", SongFilter::Midi), "");
        assert!(SongQuery::default().shows_all());
    }
}
