r"""
每首歌的資料夾配置、快取資料（meta.json）與流水編號。

輸出資料夾（預設 songs\<歌名>\，可改到使用者指定的資料夾）只放成品：
    01_Instrumental.wav ~ 03_Backing_Vocal.wav   給使用者的分軌（已補前置空白，第一小節對齊格線）
    04_Main_Vocal.mid、05_Backing_Vocal.mid      MIDI（與上面的分軌同一條時間軸）
    00_Video.mp4                                 靜音影片（YouTube 來源且有勾選時，見 source_video.py）
    其他匯出檔

快取一律放在資料夾裡（cache\songs\<歌名>\），不論輸出到哪裡都共用同一份：
    stems\01~03_*.flac                           分離出來的原始分軌（未補空白，重跑時的依據；舊版為 .wav）
    02_Main_Vocal_dry.flac                       主唱去混響後的版本（只給轉 MIDI 用）
    00_Original.flac                             原曲（只給完成畫面試聽對照用，見 preview.py）
    meta.json                                    來源識別、分離版本、BPM、第一小節位置、上次的輸出位置等

舊版把快取放在輸出資料夾的 .cache\ 裡；碰到時會搬進資料夾的快取（migrate_output_cache）。

輸出資料夾裡另有一個小標記檔 .vopre.json（來源識別，以及使用者改過的速度 bpm）。清除快取後它還在，用來：
- 認出根目錄的分軌是補過空白的成品，不能當原始分軌（否則重做 MIDI 會再補一次空白）
- 認出這個資料夾屬於哪首歌，不同來源的同名歌不會覆蓋它
- 記住使用者為這首歌選的兩倍／一半速度，之後重做都沿用（沒有 bpm 就是用偵測值）

流水編號：同一個歌名但來源不同（例如兩個都叫 audio.mp3 的不同檔案），
第二個會存成「歌名_2」、第三個「歌名_3」……，靠 meta.json 裡的 source_id 分辨。
"""
import json
import math
import os
import shutil
import sys
from dataclasses import dataclass

import soundfile as sf

from .config import BASE_OUTPUT_DIR, SONG_CACHE_DIR

STEM_FILENAMES = ("01_Instrumental.wav", "02_Main_Vocal.wav", "03_Backing_Vocal.wav")
SONG_MARKER = ".vopre.json"
LAST_USED = ".last_used"  # 每次工作用到這首歌就更新時間；App 自動清理快取時依此刪最久沒用的
MMO_FORMATS = ("wav", "flac", "mp3")
_CORRECTED_BPM_RANGE = (20.0, 400.0)  # 標記檔裡超出範圍的速度不採用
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
    base_dir: str | None = None

    @property
    def song_dir(self):
        return os.path.join(self.base_dir or BASE_OUTPUT_DIR, self.song_name)

    @property
    def cache_dir(self):
        return os.path.join(SONG_CACHE_DIR, self.song_name)

    @property
    def legacy_cache_dir(self):
        """舊版放在輸出資料夾裡的快取。"""
        return os.path.join(self.song_dir, ".cache")

    @property
    def marker_path(self):
        """輸出資料夾裡的標記檔，清除快取後仍保留。"""
        return os.path.join(self.song_dir, SONG_MARKER)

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
    def original(self):
        """原曲的試聽副本；這個功能出現前做的快取沒有這個檔。"""
        return os.path.join(self.cache_dir, "00_Original.flac")

    # --- 輸出資料夾裡的成品（新增一種成品時，也要加進 output_files） ---
    @property
    def video(self):
        return os.path.join(self.song_dir, "00_Video.mp4")

    @property
    def mmo_video(self):
        """MMO 不補前置空白，和三軌分離的影片分開存。"""
        return os.path.join(self.song_dir, f"{self.song_name}_MMO.mp4")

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

    @property
    def info_txt(self):
        return os.path.join(self.song_dir, "06_Song_Info.txt")

    @property
    def musicxml(self):
        return os.path.join(self.song_dir, "07_Score_Melody.musicxml")

    @property
    def lyrics_txt(self):
        return os.path.join(self.song_dir, "08_Lyrics.txt")

    @property
    def dawproject(self):
        return os.path.join(self.song_dir, f"{self.song_name}.dawproject")

    @property
    def rpp(self):
        return os.path.join(self.song_dir, f"{self.song_name}.rpp")

    def mmo(self, ext):
        return os.path.join(self.song_dir, f"{self.song_name}_MMO.{ext}")

    def output_files(self):
        """Vopre 可能寫進輸出資料夾的所有成品（不含標記檔）；刪除歌曲時只刪這些。"""
        return [
            self.out_inst, self.out_main, self.out_backing,
            self.main_mid, self.backing_mid,
            self.info_txt, self.musicxml, self.lyrics_txt,
            self.dawproject, self.rpp,
            self.video, self.mmo_video,
            *(self.mmo(ext) for ext in MMO_FORMATS),
        ]

    def has_raw_stems(self):
        return all(os.path.exists(p) for p in (self.raw_inst, self.raw_main, self.raw_backing))

    def has_dry_stems(self):
        return os.path.exists(self.dry_main)


# ---------------------------------------------------------------------------
# meta.json
# ---------------------------------------------------------------------------
def _read_json(path):
    if os.path.exists(path):
        try:
            with open(path, encoding="utf-8") as f:
                return json.load(f)
        except Exception:
            pass
    return {}


def load_meta(paths):
    return _read_json(paths.meta_path)


def save_meta(paths, meta):
    os.makedirs(paths.cache_dir, exist_ok=True)
    with open(paths.meta_path, "w", encoding="utf-8") as f:
        json.dump(meta, f, ensure_ascii=False, indent=2)


def touch_last_used(paths):
    """記下這首歌的快取剛被用過（App 依此決定自動清理的順序）。失敗不影響工作。"""
    try:
        os.makedirs(paths.cache_dir, exist_ok=True)
        marker = os.path.join(paths.cache_dir, LAST_USED)
        with open(marker, "a", encoding="utf-8"):
            pass
        os.utime(marker, None)
    except OSError:
        pass


def remember_output_dir(paths, meta):
    """
    記下這首歌輸出到哪裡，之後「只重做 MIDI」會輸出回同一個地方；也在輸出資料夾留下標記檔。
    換了輸出資料夾時，改過的速度以上次的資料夾為準（上次沒有改過，新資料夾也不留舊的）。
    """
    source_id, last_dir = meta.get("source_id"), meta.get("output_dir")
    meta["output_dir"] = os.path.dirname(os.path.abspath(paths.song_dir))
    if last_dir and os.path.normcase(os.path.abspath(last_dir)) != os.path.normcase(meta["output_dir"]):
        last = SongPaths(paths.song_name, base_dir=last_dir)
        if _marker_is_from(load_marker(last), source_id):
            _write_marker(paths, source_id, corrected_bpm(last, source_id))
            return
    mark_song_dir(paths, source_id)


def mark_song_dir(paths, source_id):
    """在輸出資料夾寫下標記檔（見模組說明）；同一個來源改過的速度會留著。寫不進去不影響輸出。"""
    _write_marker(paths, source_id, corrected_bpm(paths, source_id))


def set_corrected_bpm(paths, source_id, bpm):
    """記住使用者為這首歌選的速度；None = 不記，回到偵測值。寫不進去不影響輸出。"""
    _write_marker(paths, source_id, _valid_bpm(bpm))


def corrected_bpm(paths, source_id):
    """使用者為這首歌選過的速度；沒有、數值不合理、或標記檔是別首歌的，都回傳 None。"""
    marker = load_marker(paths)
    return _valid_bpm(marker.get("bpm")) if _marker_is_from(marker, source_id) else None


def _marker_is_from(marker, source_id):
    """標記檔是不是這個來源的。沒有來源紀錄的舊歌之後才補上來源，也算同一首。"""
    return marker is not None and "source_id" in marker and marker["source_id"] in (None, source_id)


def _valid_bpm(value):
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        return None
    low, high = _CORRECTED_BPM_RANGE
    return float(value) if low <= value <= high else None


def _write_marker(paths, source_id, bpm):
    marker = {"source_id": source_id}
    if bpm is not None:
        marker["bpm"] = bpm
    if load_marker(paths) == marker:
        return
    try:
        os.makedirs(paths.song_dir, exist_ok=True)
        with open(paths.marker_path, "w", encoding="utf-8") as f:
            json.dump(marker, f, ensure_ascii=False)
    except OSError as exc:
        print(f"[sidecar] could not write {paths.marker_path}: {exc}", file=sys.stderr, flush=True)


def load_marker(paths):
    """標記檔內容；沒有標記檔時回傳 None，讀不懂時是空的 dict。"""
    if not os.path.exists(paths.marker_path):
        return None
    marker = _read_json(paths.marker_path)
    return marker if isinstance(marker, dict) else {}


def _output_dir_free_for(paths, source_id):
    """這個輸出資料夾能不能給這個來源用：不存在、是空的、或標記檔寫的就是這個來源。"""
    if not os.path.isdir(paths.song_dir) or not os.listdir(paths.song_dir):
        return True
    marker = load_marker(paths)
    return marker is not None and marker.get("source_id") == source_id


def _looks_like_legacy_song_dir(song_dir):
    return any(os.path.exists(os.path.join(song_dir, fn)) for fn in (*STEM_FILENAMES, "06_Song_Info.txt"))


def _output_dir_free_for_cached(paths, source_id, meta):
    """已有快取的歌要寫進這個輸出資料夾：空／不存在、同來源標記、或尚未補標記的舊版同曲資料夾才可用。"""
    if not os.path.isdir(paths.song_dir) or not os.listdir(paths.song_dir):
        return True
    marker = load_marker(paths)
    if marker is not None:
        return marker.get("source_id") in (None, source_id)
    remembered = meta.get("output_dir")
    if remembered:
        return os.path.abspath(remembered) == os.path.dirname(os.path.abspath(paths.song_dir))
    return _looks_like_legacy_song_dir(paths.song_dir)


def cached_song_paths(song_name, output_dir=None):
    """已處理過的歌：輸出位置用呼叫端指定的，否則用上次記下的（不存在時退回預設資料夾）。"""
    paths = SongPaths(song_name, base_dir=output_dir)
    migrate_output_cache(paths)
    if output_dir is None:
        remembered = load_meta(paths).get("output_dir")
        if remembered and os.path.isdir(remembered):
            paths = SongPaths(song_name, base_dir=remembered)
            migrate_output_cache(paths)
    return paths


# ---------------------------------------------------------------------------
# 舊版資料夾相容
# ---------------------------------------------------------------------------
def migrate_output_cache(paths):
    """
    舊版的快取在輸出資料夾的 .cache 裡：搬進資料夾的快取。
    資料夾裡已經有同一個來源的快取時，輸出資料夾那份是重複的，直接刪掉；
    來源不同（同名的另一首歌）就不動它。
    """
    legacy = paths.legacy_cache_dir
    if not os.path.isdir(legacy) or os.path.abspath(legacy) == os.path.abspath(paths.cache_dir):
        return
    if not os.path.isdir(paths.cache_dir):
        os.makedirs(os.path.dirname(paths.cache_dir), exist_ok=True)
        try:
            shutil.move(legacy, paths.cache_dir)
        except OSError:
            pass
        return
    legacy_id = _read_json(os.path.join(legacy, "meta.json")).get("source_id")
    if legacy_id is not None and legacy_id == load_meta(paths).get("source_id"):
        shutil.rmtree(legacy, ignore_errors=True)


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
    if os.path.exists(paths.marker_path):
        return  # 新版的輸出資料夾：根目錄是補過空白的檔案，不能當原始分軌（清掉快取後也一樣）
    meta = load_meta(paths)
    if meta.get("bar_padding_sec") is not None:
        mark_song_dir(paths, meta.get("source_id"))  # 標記檔出現前做的歌：補上標記
        return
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


def resolve_song_paths(title, source_id, base_dir=None):
    """
    依歌名與來源識別找出這首歌（快取一律在資料夾裡，所以換輸出資料夾也找得到同一份）：
    - 已有相同 source_id 的快取 → 沿用
    - 有快取但沒有 source_id 紀錄（舊版） → 視為同一首，並補上紀錄
    - 都不是 → 用下一個沒被占用的流水編號
    沒有快取時，輸出資料夾裡已經有別的東西（別首歌、或不是 Vopre 做的）也算占用，不會覆蓋它。
    """
    for name in _candidate_names(title):
        paths = SongPaths(name, base_dir=base_dir)
        migrate_output_cache(paths)
        if not os.path.isdir(paths.cache_dir):
            if _output_dir_free_for(paths, source_id):
                return paths  # 第一個空位：新歌（或清過快取的同一首歌）
            continue
        meta = load_meta(paths)
        existing_id = meta.get("source_id")
        if existing_id is not None and existing_id != source_id:
            continue  # 同名不同來源 → 繼續找下一個編號
        if not _output_dir_free_for_cached(paths, source_id, meta):
            continue  # 這個輸出資料夾是別首歌的，或不是 Vopre 建的
        if existing_id is None:
            meta["source_id"] = source_id
            save_meta(paths, meta)
        return paths


def list_cached_songs():
    """列出已完成分離、可以「只重做 MIDI」的歌名（新到舊）。"""
    stamps = {}
    if os.path.isdir(BASE_OUTPUT_DIR):
        for name in os.listdir(BASE_OUTPUT_DIR):
            paths = SongPaths(name)
            if not os.path.isdir(paths.song_dir):
                continue
            migrate_output_cache(paths)
            # 很舊的版本：原始分軌直接放在歌曲資料夾、沒有快取（有標記檔的是新版成品，快取被清掉了）
            if (
                not os.path.isdir(paths.cache_dir)
                and not os.path.exists(paths.marker_path)
                and all(os.path.exists(p) for p in (paths.out_inst, paths.out_main, paths.out_backing))
            ):
                stamps[name] = os.path.getmtime(paths.song_dir)
    if os.path.isdir(SONG_CACHE_DIR):
        for name in os.listdir(SONG_CACHE_DIR):
            paths = SongPaths(name)
            if paths.has_raw_stems():
                stamps[name] = os.path.getmtime(paths.cache_dir)
                _backfill_marker(paths)
    return sorted(stamps, key=stamps.get, reverse=True)


def _backfill_marker(paths):
    """標記檔出現前做的歌：趁列清單時在上次的輸出資料夾補上，之後清快取也認得出來。"""
    meta = load_meta(paths)
    out = meta.get("output_dir")
    if meta.get("bar_padding_sec") is None or not out or not os.path.isdir(os.path.join(out, paths.song_name)):
        return
    target = SongPaths(paths.song_name, base_dir=out)
    if not os.path.exists(target.marker_path):
        mark_song_dir(target, meta.get("source_id"))
