import json
import os
import shutil
import subprocess

import pytest

from vopre_sidecar import source_video

needs_ffmpeg = pytest.mark.skipif(not (shutil.which("ffmpeg") and shutil.which("ffprobe")), reason="needs ffmpeg")


def _probe(path):
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration:stream=codec_type,codec_name",
         "-of", "json", str(path)],
        capture_output=True, text=True, check=True,
    ).stdout
    info = json.loads(out)
    return float(info["format"]["duration"]), [(s["codec_type"], s["codec_name"]) for s in info["streams"]]


def _clip(path, seconds):
    """一段白色影片帶一條聲音。"""
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", f"color=white:s=64x48:r=25:d={seconds}",
         "-f", "lavfi", "-i", f"sine=d={seconds}", "-shortest", str(path)],
        check=True,
    )


def _brightness(path, at):
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-ss", str(at), "-i", str(path), "-frames:v", "1",
         "-f", "rawvideo", "-pix_fmt", "gray", "-"],
        capture_output=True, check=True,
    ).stdout
    return sum(raw) / len(raw)


def test_youtube_url_only_for_youtube_sources():
    assert source_video.youtube_url("youtube:abc123") == "https://www.youtube.com/watch?v=abc123"
    assert source_video.youtube_url("youtube:https://youtu.be/x") == "https://youtu.be/x"
    assert source_video.youtube_url("file:0f0f") is None
    assert source_video.youtube_url(None) is None


@needs_ffmpeg
@pytest.mark.parametrize("source_seconds", [1, 4])  # 比分軌短、比分軌長
def test_render_is_silent_padded_and_exact_length(tmp_path, source_seconds):
    src, dst = tmp_path / "src.mp4", tmp_path / "dst.mp4"
    _clip(src, source_seconds)
    source_video.render_muted(str(src), str(dst), pad_sec=1.0, duration_sec=3.0, use_gpu=False)

    duration, streams = _probe(dst)
    assert streams == [("video", "h264")]
    assert duration == pytest.approx(3.0, abs=0.05)
    assert _brightness(dst, 0.5) < 30  # 前置黑畫面
    assert _brightness(dst, 1.5) > 200
    assert _brightness(dst, 2.8) > 200  # 原影片較短時停在最後一格


def test_sync_remakes_only_when_the_lead_in_changes(tmp_path, monkeypatch):
    made, rendered_in = [], []
    monkeypatch.setattr(source_video, "_download", lambda url, work_dir: "raw")

    def render(_src, dst, pad_sec, _duration, _gpu):
        made.append(pad_sec)
        rendered_in.append(os.path.dirname(dst))
        with open(dst, "w") as f:
            f.write("video")

    monkeypatch.setattr(source_video, "render_muted", render)
    out = str(tmp_path / "song" / "00_Video.mp4")
    meta = {}

    def sync(pad, wanted):
        return source_video.sync_video(meta, out, "url", pad, 10.0, wanted, False, str(tmp_path), None)

    assert sync(0.5, False) == (None, False)  # 沒勾、也沒有舊影片
    assert sync(0.5, True) == (out, False)
    assert sync(0.5, True) == (out, False)  # 秒數沒變，不重做
    assert sync(1.25, False) == (out, False)  # 沒勾但舊影片會跟著對齊
    assert made == [0.5, 1.25]
    # 編在輸出資料夾裡，成品才會沿用它的權限
    assert set(rendered_in) == {os.path.dirname(out)}
    assert os.listdir(os.path.dirname(out)) == ["00_Video.mp4"]


def test_failed_remake_removes_the_misaligned_video(tmp_path, monkeypatch):
    def offline(url, work_dir):
        raise OSError("offline")

    monkeypatch.setattr(source_video, "_download", offline)
    out = tmp_path / "00_Video.mp4"
    out.write_text("old")
    meta = {"videos": {"00_Video.mp4": 0.5}}

    assert source_video.sync_video(meta, str(out), "url", 1.0, 10.0, True, False, str(tmp_path), None) == (None, True)
    assert not out.exists()
    assert meta["videos"] == {}
