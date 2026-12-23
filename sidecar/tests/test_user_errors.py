import errno

import pytest

from vopre_sidecar import user_errors
from vopre_sidecar.i18n import tr
from vopre_sidecar.user_errors import UserError, friendly_message, require_free_space


class DownloadError(Exception):
    pass


@pytest.mark.parametrize(
    ("text", "key"),
    [
        ("ERROR: [youtube] a: Private video. Sign in if you've been granted access", "error.download.private"),
        ("ERROR: [youtube] a: Sign in to confirm your age", "error.download.age"),
        ("ERROR: [youtube] a: Sign in to confirm you're not a bot", "error.download.bot"),
        ("ERROR: [youtube] a: Video unavailable", "error.download.unavailable"),
        ("ERROR: Unable to download webpage: getaddrinfo failed", "error.download.network"),
        ("ERROR: something new", "error.download.other"),
        # As yt-dlp 2026.12.12 words them
        ("ERROR: [youtube] a: Video unavailable. This video is private", "error.download.private"),
        (
            "ERROR: [youtube] a: The uploader has not made this video available in your country\n"
            "You might want to use a VPN or a proxy server (with --proxy) to workaround.",
            "error.download.region",
        ),
        (
            "ERROR: [youtube] a: Video unavailable. This video contains content from X, who has blocked it in your "
            "country on copyright grounds",
            "error.download.region",
        ),
        (
            "ERROR: [youtube] a: Video unavailable. This content isn't available, try again later. The current "
            "session has been rate-limited by YouTube for up to an hour.",
            "error.download.rate_limited",
        ),
        ("ERROR: unable to download video data: HTTP Error 429: Too Many Requests", "error.download.rate_limited"),
        ("ERROR: \r[download] Got error: 1024 bytes read, 4096 more expected", "error.download.network"),
        ("ERROR: unable to write data: [Errno 28] No space left on device", "error.disk_full"),
        ("ERROR: unable to open for writing: [WinError 112] 磁碟空間不足。: 'raw_audio.webm'", "error.disk_full"),
    ],
)
def test_download_errors_are_translated(text, key):
    assert friendly_message(DownloadError(text)) == tr(key)
    assert tr(key) != key


def test_other_errors():
    assert friendly_message(UserError("abc")) == "abc"
    assert friendly_message(OSError(errno.ENOSPC, "No space left")) == tr("error.disk_full")
    assert friendly_message(RuntimeError("boom")) is None


def test_low_disk_space_stops_before_the_job(monkeypatch, tmp_path):
    usage = type("Usage", (), {"free": 10 * 1024**2})
    monkeypatch.setattr(user_errors.shutil, "disk_usage", lambda _path: usage)

    with pytest.raises(UserError):
        require_free_space(str(tmp_path / "not" / "there"))
