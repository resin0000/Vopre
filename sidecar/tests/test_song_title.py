"""Short song names from YouTube titles; songs made before keep their name."""

import pytest

from vopre_sidecar import song_cache, song_library, song_title
from vopre_sidecar.audio_sep import sanitize_filename


@pytest.mark.parametrize(
    ("title", "expected"),
    [
        ("ロクデナシ「愛が灯る」/ Rokudenashi - The Flame of Love【Official Music Video】", "愛が灯る"),
        ("【MV】 「右ポケット」 / 9Lana", "右ポケット"),
        ("BLUE MOON / 9Lana", "BLUE MOON"),
        ("周杰倫 Jay Chou【晴天 Sunny Day】-Official Music Video", "周杰倫 Jay Chou"),
        ("周杰倫《晴天》Official MV", "晴天"),
        ("TVアニメ『葬送のフリーレン』OPテーマ「勇者」", "勇者"),
        ("テレビアニメ『推しの子』ノンクレジットOP", "テレビアニメ『推しの子』ノンクレジットOP"),
        ("Some Song (Official Video)", "Some Song"),
        ("Some Song (Acoustic)", "Some Song (Acoustic)"),
        ("曲名 feat. 初音ミク", "曲名"),
        ("Left - Right", "Left - Right"),
        ("【Official】", "【Official】"),
    ],
)
def test_clean_title(title, expected):
    assert song_title.clean_title({"title": title}) == expected


def test_the_side_matching_the_channel_is_the_artist():
    info = {"title": "Rick Astley - Never Gonna Give You Up (Official Music Video)", "channel": "Rick Astley"}
    assert song_title.clean_title(info) == "Never Gonna Give You Up"


def test_the_track_field_wins():
    assert song_title.clean_title({"title": "whatever【MV】", "track": "Real Name"}) == "Real Name"


class _Saved:
    def __init__(self, name, source_id):
        self.name, self.source_id = name, source_id


def _pick(simplify=True):
    info = {"title": "歌手「歌名」MV"}
    return song_title.pick_name(info, "歌手「歌名」MV", "youtube:abc", simplify, sanitize_filename)


def test_a_new_song_is_named_as_asked(tmp_path, monkeypatch):
    monkeypatch.setattr(song_library, "saved_songs", lambda tidy=True: [])
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(tmp_path))
    assert _pick() == "歌名"
    assert _pick(simplify=False) == "歌手「歌名」MV"


@pytest.mark.parametrize("simplify", [True, False])
def test_a_song_made_before_keeps_its_name(monkeypatch, simplify):
    monkeypatch.setattr(song_library, "saved_songs", lambda tidy=True: [_Saved("舊名_2", "youtube:abc")])
    assert _pick(simplify) == "舊名_2"


def test_a_cache_without_a_source_keeps_the_full_title(tmp_path, monkeypatch):
    monkeypatch.setattr(song_library, "saved_songs", lambda tidy=True: [])
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(tmp_path))
    (tmp_path / "歌手「歌名」MV").mkdir()
    assert _pick() == "歌手「歌名」MV"
