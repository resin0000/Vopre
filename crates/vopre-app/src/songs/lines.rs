//! The lines of the list of songs: those a search finds, and the titles of their groups.

use std::collections::HashMap;
use std::path::PathBuf;

use vopre_core::job::OpenSong;
use vopre_core::songs::{DateGroup, SongQuery, arrange};
use vopre_protocol::Song;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Line {
    Title(DateGroup),
    Song(SongLine),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SongLine {
    pub song: OpenSong,
    /// The folder it is in, when another song has its name.
    pub place: Option<String>,
    pub made: Vec<Made>,
    /// In Unix seconds.
    pub modified: i64,
    /// Where it is in the card of its group.
    pub first: bool,
    pub last: bool,
}

/// What there is of a song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Made {
    Stems,
    Midi,
    Lyrics,
    BackingTrack,
}

/// Tells a line from the others while the list changes.
#[derive(Hash)]
pub(super) enum LineKey {
    Title(u8),
    Song(String, PathBuf),
}

impl Line {
    pub fn key(&self) -> LineKey {
        match self {
            Self::Title(group) => LineKey::Title(*group as u8),
            Self::Song(line) => LineKey::Song(line.song.name.clone(), line.song.dir.clone()),
        }
    }
}

/// `now` and `utc_offset` are as [`arrange`] takes them.
pub(super) fn lines(
    songs: &[Song],
    query: &SongQuery,
    now: i64,
    utc_offset: impl Fn(i64) -> i64,
) -> Vec<Line> {
    let mut named: HashMap<&str, usize> = HashMap::new();
    for song in songs {
        *named.entry(&song.name).or_default() += 1;
    }
    let line = |song: &Song, first, last| {
        let parent = song.dir.parent().filter(|_| named[&*song.name] > 1);
        Line::Song(SongLine {
            song: OpenSong::from(song),
            place: parent.map(|parent| parent.display().to_string()),
            made: made(song),
            modified: song.modified,
            first,
            last,
        })
    };
    let mut lines = Vec::new();
    for section in arrange(songs, query, now, utc_offset) {
        lines.extend(section.group.map(Line::Title));
        let count = section.songs.len();
        let of_section = section.songs.iter().enumerate();
        lines.extend(of_section.map(|(at, &ix)| line(&songs[ix], at == 0, at + 1 == count)));
    }
    lines
}

fn made(song: &Song) -> Vec<Made> {
    [
        (song.has_stems, Made::Stems),
        (song.has_midi, Made::Midi),
        (song.has_lyrics, Made::Lyrics),
        (song.has_mmo, Made::BackingTrack),
    ]
    .into_iter()
    .filter_map(|(is_there, made)| is_there.then_some(made))
    .collect()
}

#[cfg(test)]
mod tests {
    use vopre_core::songs::{SongFilter, SongSort};

    use super::*;

    const DAY: i64 = 24 * 60 * 60;
    /// Wednesday 2026-12-23, 12:00 UTC.
    const NOW: i64 = 1_797_984_000 + DAY / 2;

    fn song(folder: &str, name: &str, days_ago: i64) -> Song {
        Song {
            name: name.into(),
            dir: PathBuf::from(folder).join(name),
            modified: NOW - days_ago * DAY,
            has_stems: true,
            has_midi: false,
            has_lyrics: false,
            has_mmo: days_ago == 0,
            can_redo: true,
        }
    }

    /// The titles, and the songs with `[` and `]` where a card starts and ends.
    fn drawn(lines: &[Line]) -> String {
        let draw = |line: &Line| match line {
            Line::Title(group) => format!("{group:?}:"),
            Line::Song(line) => {
                let from = if line.first { "[" } else { "" };
                let to = if line.last { "]" } else { "" };
                format!("{from}{}{to}", line.song.name)
            }
        };
        lines.iter().map(draw).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_card_for_every_group_under_its_title() {
        let songs = [
            song("songs", "c", 30),
            song("songs", "b", 1),
            song("songs", "a", 0),
            song("songs", "d", 31),
            song("songs", "e", 32),
        ];
        let mut query = SongQuery::default();
        let found = |query: &SongQuery| drawn(&lines(&songs, query, NOW, |_| 0));
        assert_eq!(found(&query), "Today: [a] ThisWeek: [b] Earlier: [c d e]");
        query.sort = SongSort::Name;
        assert_eq!(found(&query), "[a b c d e]");
        query.text = "nothing".into();
        assert_eq!(found(&query), "");
    }

    #[test]
    fn songs_of_one_name_say_where_they_are_also_when_only_one_is_found() {
        let songs = [
            song("songs", "Same", 0),
            song("other", "Same", 1),
            song("songs", "Another", 1),
        ];
        let places = |query: &SongQuery| {
            let lines = lines(&songs, query, NOW, |_| 0);
            let songs = lines.into_iter().filter_map(|line| match line {
                Line::Song(line) => Some(line.place),
                Line::Title(_) => None,
            });
            songs.collect::<Vec<_>>()
        };
        let one = SongQuery {
            filter: SongFilter::BackingTracks,
            ..SongQuery::default()
        };
        let place = |folder: &str| Some(folder.to_owned());
        assert_eq!(places(&one), [place("songs")]);
        // By date, then by name.
        assert_eq!(
            places(&SongQuery::default()),
            [place("songs"), None, place("other")]
        );
    }

    #[test]
    fn tags_only_for_what_is_there() {
        assert_eq!(
            made(&song("songs", "a", 0)),
            [Made::Stems, Made::BackingTrack]
        );
        let nothing = Song {
            has_stems: false,
            ..song("songs", "a", 1)
        };
        assert_eq!(made(&nothing), []);
    }
}
