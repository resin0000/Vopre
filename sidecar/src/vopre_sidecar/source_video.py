"""
YouTube 來源的「靜音影片」：下載純影像，開頭補上和成品分軌一樣長的黑畫面，片長也對齊分軌，
拖進剪輯軟體或 DAW 時和分軌一樣從 0 開始就對得上。

影片不放快取（太大）：meta.json 只記每個輸出影片當時補了幾秒。重做時秒數變了（例如改了 BPM），
舊影片就對不齊，會重新下載製作。
"""
import os
import subprocess
import sys

import yt_dlp

from .audio_sep import _youtube_options
from .file_locks import retry_locked
from .progress import report_stage

_PAD_TOLERANCE = 0.001
_NVENC = ["-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "27", "-b:v", "0"]
_X264 = ["-c:v", "libx264", "-preset", "veryfast", "-crf", "20"]


def youtube_url(source_id):
    """由來源識別碼還原 YouTube 連結；本機檔來源回傳 None。"""
    kind, _, value = str(source_id or "").partition(":")
    if kind != "youtube" or not value:
        return None
    return value if value.startswith(("http://", "https://")) else f"https://www.youtube.com/watch?v={value}"


def _download(url, work_dir):
    """下載最高 1080p 的影像（優先 H.264），回傳檔案路徑。"""
    opts = _youtube_options()
    opts.update({
        "noprogress": True,
        "format": "bestvideo/best",
        "format_sort": ["res:1080", "vcodec:h264"],
        "outtmpl": os.path.join(work_dir, "raw_video.%(ext)s"),
    })
    with yt_dlp.YoutubeDL(opts) as ydl:
        ydl.extract_info(url, download=True)
    found = [f for f in os.listdir(work_dir) if f.startswith("raw_video.") and not f.endswith(".part")]
    if not found:
        raise FileNotFoundError("yt-dlp wrote no video file")
    return os.path.join(work_dir, found[0])


def render_muted(src, dst, pad_sec, duration_sec, use_gpu):
    """
    轉成沒有聲音的 H.264 MP4：開頭補 pad_sec 秒黑畫面，總長剛好 duration_sec
    （原影片較短時停在最後一格，較長時截掉）。有 GPU 先試 NVENC，不行就用 CPU。
    """
    filters = ",".join([
        "setpts=PTS-STARTPTS",
        f"tpad=start_duration={pad_sec:.6f}:color=black:stop=-1:stop_mode=clone",
        "scale=trunc(iw/2)*2:trunc(ih/2)*2",  # H.264 的寬高必須是偶數
        "format=yuv420p",
    ])
    error = ""
    for encoder in ([_NVENC, _X264] if use_gpu else [_X264]):
        result = subprocess.run(
            ["ffmpeg", "-v", "error", "-y", "-i", src, "-map", "0:v:0", "-an", "-vf", filters,
             "-t", f"{duration_sec:.6f}", *encoder, "-movflags", "+faststart", dst],
            stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace",
        )
        if result.returncode == 0:
            return
        error = result.stderr.strip()[-500:]
    raise RuntimeError(f"ffmpeg could not encode the video: {error}")


def sync_video(meta, out_path, url, pad_sec, duration_sec, wanted, use_gpu, temp_dir, progress):
    """
    讓 out_path 的靜音影片和這次的分軌對齊。wanted：使用者這次要保留影片；
    沒勾但資料夾裡已經有一份時也會跟著對齊，不留下錯位的舊檔。
    回傳 (影片路徑或 None, 是否失敗)；meta 由呼叫端存檔。影片失敗不影響其他成品。
    """
    name = os.path.basename(out_path)
    exists = os.path.exists(out_path)
    if not url or not (wanted or exists):
        return None, False
    recorded = meta.get("videos", {}).get(name)
    if exists and recorded is not None and abs(recorded - pad_sec) < _PAD_TOLERANCE:
        return out_path, False

    report_stage(progress, "video")
    # 直接編在輸出資料夾裡。不能編在暫存資料夾再搬過來：暫存資料夾的權限很嚴，同一顆硬碟的搬移
    # 會把權限一起帶走，播放器就打不開。
    part = f"{out_path}.part.mp4"
    try:
        work_dir = os.path.join(temp_dir, "video")
        os.makedirs(work_dir, exist_ok=True)
        source = _download(url, work_dir)
        os.makedirs(os.path.dirname(out_path), exist_ok=True)
        render_muted(source, part, pad_sec, duration_sec, use_gpu)
        retry_locked(os.replace, part, out_path)
    except Exception as exc:  # noqa: BLE001 - 影片是附加品
        print(f"[sidecar] video skipped: {exc}", file=sys.stderr, flush=True)
        meta.get("videos", {}).pop(name, None)
        if exists:
            try:
                os.remove(out_path)  # 舊影片和新分軌對不齊，留著只會誤用
            except OSError:
                pass
        return None, True
    finally:
        if os.path.exists(part):
            os.remove(part)
    meta.setdefault("videos", {})[name] = pad_sec
    return out_path, False
