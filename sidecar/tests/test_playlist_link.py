import pytest

from vopre_sidecar import audio_sep


def _fake_youtube(monkeypatch, info):
    seen = {}

    class FakeYDL:
        def __init__(self, opts):
            seen.update(opts)

        def __enter__(self):
            return self

        def __exit__(self, *_exc):
            return False

        def extract_info(self, url, download):
            return info

    monkeypatch.setattr(audio_sep.yt_dlp, "YoutubeDL", FakeYDL)
    return seen


def test_video_link_with_list_takes_only_the_video(monkeypatch):
    seen = _fake_youtube(monkeypatch, {"id": "abc", "title": "Song"})

    assert audio_sep.probe_source("https://www.youtube.com/watch?v=abc&list=PL1", None) == ("Song", "youtube:abc")
    assert seen["noplaylist"] is True


def test_playlist_link_is_rejected(monkeypatch):
    _fake_youtube(monkeypatch, {"_type": "playlist", "id": "PL1", "title": "Mix"})

    with pytest.raises(ValueError):
        audio_sep.probe_source("https://www.youtube.com/playlist?list=PL1", None)
