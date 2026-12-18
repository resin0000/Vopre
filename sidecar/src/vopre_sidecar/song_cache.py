"""
每首歌的資料夾配置、快取資料（meta.json）與流水編號。

資料夾結構（outputs\<歌名>\）：
    01_Instrumental.wav ~ 03_Backing_Vocal.wav   給使用者的分軌（已補前置空白，第一小節對齊格線）
    04_Main_Vocal.mid、05_Backing_Vocal.mid      MIDI（與上面的分軌同一條時間軸）
    其他匯出檔與 <歌名>_CoverPack.zip
    .cache\
        stems\01~03_*.flac                       分離出來的原始分軌（未補空白，重跑時的依據；舊版為 .wav）
        02_Main_Vocal_dry.flac                   主唱去混響後的版本（只給轉 MIDI 用）
        meta.json                                來源識別、分離版本、BPM、第一小節位置等

流水編號：同一個歌名但來源不同（例如兩個都叫 audio.mp3 的不同檔案），
第二個會存成「歌名_2」、第三個「歌名_3」……，靠 meta.json 裡的 source_id 分辨。
"""
import json
import os
import shutil
from dataclasses import dataclass

import soundfile as sf

from .config import BASE_OUTPUT_DIR

STEM_FILENAMES = ("01_Instrumental.wav", "02_Main_Vocal.wav", "03_Backing_Vocal.wav")
_STEM_BASES = ("01_Instrumental", "02_Main_Vocal", "03_Backing_Vocal")


def _cached_audio_path(folder, base_name):
    """優先使用既有的 .flac 或 .wav 快取；兩者都不存在時回傳新快取預設路徑（.flac）。"""
    flac = os.path.join(folder, f"{base_name}.flac")
    wav = os.path.join(folder, f"{base_name}.wav")
    if os.path.exists(flac):
        return flac
    if os.path.exists(wav):
        return wav
    return flac


def save_cached_audio(src_wav_path, dst_path):
    """把分軌轉成無損 24-bit FLAC 存進快取（比 WAV 省約一半空間、零音質損失）。"""
    os.makedirs(os.path.dirname(dst_path), exist_ok=True)
    if dst_path.lower().endswith(".flac"):
        data, sr = sf.read(src_wav_path, dtype="float32", always_2d=True)
        sf.write(dst_path, data, sr, format="FLAC", subtype="PCM_24")
        # 覆蓋舊版 .wav 快取，避免同時留兩份
        old_wav = os.path.splitext(dst_path)[0] + ".wav"
        if old_wav != src_wav_path and os.path.exists(old_wav):
            try:
                os.remove(old_wav)
            except OSError:
                pass
    else:
        shutil.copy2(src_wav_path, dst_path)


@dataclass
class SongPaths:
    """一首歌所有檔案路徑的集中定義，其他模組一律從這裡取路徑。"""
    song_name: str  # 資料夾名稱（可能帶流水編號，例如「歌名_2」）

    @property
    def song_dir(self):
        return os.path.join(BASE_OUTPUT_DIR, self.song_name)

    @property
    def cache_dir(self):
        return os.path.join(self.song_dir, ".cache")

    @property
    def meta_path(self):
        return os.path.join(self.cache_dir, "meta.json")

    # --- 原始分軌（未補空白；新快取存 FLAC，向下相容舊版 WAV） ---
    @property
    def raw_stems_dir(self):
        return os.path.join(self.cache_dir, "stems")

    @property
    def raw_inst(self):
        return _cached_audio_path(self.raw_stems_dir, _STEM_BASES[0])

    @property
    def raw_main(self):
        return _cached_audio_path(self.raw_stems_dir, _STEM_BASES[1])

    @property
    def raw_backing(self):
        return _cached_audio_path(self.raw_stems_dir, _STEM_BASES[2])

    @property
    def raw_inst_target(self):
        return os.path.join(self.raw_stems_dir, f"{_STEM_BASES[0]}.flac")

    @property
    def raw_main_target(self):
        return os.path.join(self.raw_stems_dir, f"{_STEM_BASES[1]}.flac")

    @property
    def raw_backing_target(self):
        return os.path.join(self.raw_stems_dir, f"{_STEM_BASES[2]}.flac")

    @property
    def dry_main(self):
        return _cached_audio_path(self.cache_dir, "02_Main_Vocal_dry")

    @property
    def dry_main_target(self):
        return os.path.join(self.cache_dir, "02_Main_Vocal_dry.flac")

    @property
    def out_inst(self):
        return os.path.join(self.song_dir, STEM_FILENAMES[0])

    @property
    def out_main(self):
        return os.path.join(self.song_dir, STEM_FILENAMES[1])

    @property
    def out_backing(self):
        return os.path.join(self.song_dir, STEM_FILENAMES[2])

    @property
    def main_mid(self):
        return os.path.join(self.song_dir, "04_Main_Vocal.mid")

    @property
    def backing_mid(self):
        return os.path.join(self.song_dir, "05_Backing_Vocal.mid")

    def has_raw_stems(self):
        return all(os.path.exists(p) for p in (self.raw_inst, self.raw_main, self.raw_backing))

    def has_dry_stems(self):
        return os.path.exists(self.dry_main)


# ---------------------------------------------------------------------------
# meta.json
# ---------------------------------------------------------------------------
def load_meta(paths):
    if os.path.exists(paths.meta_path):
        try:
            with open(paths.meta_path, encoding="utf-8") as f:
                return json.load(f)
        except Exception:
            pass
    return {}


def save_meta(paths, meta):
    os.makedirs(paths.cache_dir, exist_ok=True)
    with open(paths.meta_path, "w", encoding="utf-8") as f:
        json.dump(meta, f, ensure_ascii=False, indent=2)


# ---------------------------------------------------------------------------
# 舊版資料夾相容
# ---------------------------------------------------------------------------
def migrate_legacy_layout(paths):
    """
    舊版把「未補空白的原始分軌」直接放在歌曲資料夾根目錄、也沒有 .cache\\stems。
    偵測到這種資料夾時，把根目錄的三軌複製進 .cache\\stems 當作原始分軌，
    之後根目錄的檔案就可以安心被補空白的版本覆蓋。
    """
    if paths.has_raw_stems():
        return
    legacy = [paths.out_inst, paths.out_main, paths.out_backing]
    if not all(os.path.exists(p) for p in legacy):
        return
    if load_meta(paths).get("bar_padding_sec") is not None:
        return  # 已經是新版、根目錄是補過空白的檔案，不能當原始分軌
    os.makedirs(paths.raw_stems_dir, exist_ok=True)
    for src, dst in zip(legacy, (paths.raw_inst_target, paths.raw_main_target, paths.raw_backing_target)):
        save_cached_audio(src, dst)


# ---------------------------------------------------------------------------
# 流水編號
# ---------------------------------------------------------------------------
def _candidate_names(title):
    yield title
    n = 2
    while True:
        yield f"{title}_{n}"
        n += 1


def resolve_song_paths(title, source_id):
    """
    依歌名與來源識別找出這首歌的資料夾：
    - 已有相同 source_id 的資料夾 → 沿用
    - 舊版資料夾沒有 source_id 紀錄 → 視為同一首，並補上紀錄
    - 都不是 → 用下一個沒被占用的流水編號
    """
    for name in _candidate_names(title):
        paths = SongPaths(name)
        if not os.path.isdir(paths.song_dir):
            return paths  # 第一個空位：新歌
        meta = load_meta(paths)
        existing_id = meta.get("source_id")
        if existing_id == source_id:
            return paths
        if existing_id is None:
            meta["source_id"] = source_id
            save_meta(paths, meta)
            return paths
        # 同名不同來源 → 繼續找下一個編號


def list_cached_songs():
    """列出 outputs 中已完成分離、可以「只重做 MIDI」的資料夾名稱（新到舊）。"""
    if not os.path.exists(BASE_OUTPUT_DIR):
        return []
    songs = []
    for name in os.listdir(BASE_OUTPUT_DIR):
        paths = SongPaths(name)
        if not os.path.isdir(paths.song_dir):
            continue
        legacy_ready = all(os.path.exists(p) for p in (paths.out_inst, paths.out_main, paths.out_backing))
        if paths.has_raw_stems() or legacy_ready:
            songs.append(name)
    songs.sort(key=lambda n: os.path.getmtime(os.path.join(BASE_OUTPUT_DIR, n)), reverse=True)
    return songs


def get_dir_size_bytes(path):
    """計算資料夾總位元組數（含子資料夾與隱藏快取）。"""
    if not path or not os.path.exists(path):
        return 0
    total = 0
    for root, _, files in os.walk(path):
        for fname in files:
            try:
                total += os.path.getsize(os.path.join(root, fname))
            except OSError:
                pass
    return total


def format_bytes(num_bytes):
    n = max(0, int(num_bytes or 0))
    if n >= 1 << 30:
        return f"{n / (1 << 30):.2f} GB"
    if n >= 1 << 20:
        return f"{n / (1 << 20):.0f} MB"
    if n >= 1 << 10:
        return f"{n / (1 << 10):.0f} KB"
    return f"{n} B"


def get_song_disk_usage(song_name):
    if not song_name:
        return 0
    return get_dir_size_bytes(SongPaths(song_name).song_dir)


def get_total_cache_usage():
    return get_dir_size_bytes(BASE_OUTPUT_DIR)


def delete_cached_song(song_name):
    """安全刪除 outputs 內的指定曲目資料夾，回傳是否成功刪除。"""
    if not song_name:
        return False
    base_real = os.path.realpath(BASE_OUTPUT_DIR)
    target_real = os.path.realpath(SongPaths(song_name).song_dir)
    if target_real == base_real or not target_real.startswith(base_real + os.sep):
        return False
    if not os.path.isdir(target_real):
        return False
    shutil.rmtree(target_real)
    return True
