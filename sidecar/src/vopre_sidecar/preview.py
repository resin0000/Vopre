"""
完成畫面的試聽音軌：告訴 App 可以播哪些檔、各從時間軸的哪裡開始。

所有音軌共用成品的時間軸（第一小節對齊格線），所以 App 切換音軌時可以停在同一秒。
成品本身已補好前置空白；沒補空白的檔（原曲）用 lead_in_sec 說明要晚幾秒開始。
"""
import os
import sys

import soundfile as sf


def save_original(source_wav, paths):
    """
    把原曲存進快取，讓完成畫面可以和分離結果對照。只用來聽，16-bit FLAC 就夠（比 24-bit 省空間）。
    存不進去只是少一軌試聽，不讓整個工作失敗。
    """
    try:
        os.makedirs(paths.cache_dir, exist_ok=True)
        data, sr = sf.read(source_wav, dtype="float32", always_2d=True)
        sf.write(paths.original, data, sr, format="FLAC", subtype="PCM_16")
    except Exception as exc:  # noqa: BLE001 - 試聽副本不是必要的
        print(f"[sidecar] could not keep the original for preview: {exc}", file=sys.stderr, flush=True)
        if os.path.exists(paths.original):
            os.remove(paths.original)


def _tracks(*candidates):
    """[(kind, path, lead_in_sec)] → 給 App 的清單，略過不存在的檔。"""
    return [
        {"kind": kind, "path": path, "lead_in_sec": lead_in}
        for kind, path, lead_in in candidates
        if os.path.exists(path)
    ]


def stem_tracks(paths, pad_sec=0.0):
    """三軌分離：原曲 + 三個成品分軌。pad_sec 是成品補的前置空白。"""
    return _tracks(
        ("original", paths.original, pad_sec),
        ("instrumental", paths.out_inst, 0.0),
        ("main_vocal", paths.out_main, 0.0),
        ("backing_vocal", paths.out_backing, 0.0),
    )


def mmo_tracks(paths, mmo_path):
    """MMO：原曲 + 混好的 MMO + 快取裡的和聲（MMO 不補前置空白，三者時間軸相同）。"""
    return _tracks(
        ("original", paths.original, 0.0),
        ("mmo", mmo_path, 0.0),
        ("backing_vocal", paths.raw_backing, 0.0),
    )
