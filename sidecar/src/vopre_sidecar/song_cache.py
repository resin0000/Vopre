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

輸出資料夾裡另有一個小標記檔 .vopre.json。清除快取後它還在，用來：
- 認出根目錄的分軌是補過空白的成品，不能當原始分軌（否則重做 MIDI 會再補一次空白）
- 認出這個資料夾屬於哪首歌（source_id），不同來源的同名歌不會覆蓋它
- 記住使用者為這首歌選的兩倍／一半速度（bpm），之後重做都沿用（沒有就是用偵測值）
- 記住這個資料夾裡的分軌補了幾秒空白（lead_in_sec）、調性（key）與和聲聲部數（backing_voices）
- 記住這個資料夾裡的 MIDI 補了幾秒空白（midi_lead_in_sec）：只重做其中一個 MIDI 時，分軌和新的 MIDI 都要補得一樣
不認得的欄位一律保留。

快取只用歌名找，所以同名的兩首歌可能共用一個快取位置：快取屬於哪個資料夾的歌，看 owns_cache。
只憑歌名不能在輸出資料夾裡寫入或刪除任何東西。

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
from .file_locks import retry_locked, wait_unlocked
from .user_errors import UserError

STEM_FILENAMES = ("01_Instrumental.wav", "02_Main_Vocal.wav", "03_Backing_Vocal.wav")
SONG_MARKER = ".vopre.json"
DELETING = ".vopre-deleting"  # 正在刪除的檔案先移到這個名字（見 song_delete.py）
_NEW_PREFIX = ".new"  # 寫 JSON 時先寫到這個開頭的檔名，再換掉舊檔
LAST_USED = ".last_used"  # 每次工作用到這首歌就更新時間；App 自動清理快取時依此刪最久沒用的
MMO_FORMATS = ("wav", "flac", "mp3")
_CORRECTED_BPM_RANGE = (20.0, 400.0)  # 標記檔裡超出範圍的速度不採用
_STEM_BASES = ("01_Instrumental", "02_Main_Vocal", "03_Backing_Vocal")
# 對唱分離的成品：歌手一主唱、歌手一和聲、歌手二主唱、歌手二和聲（見 duet.py）
DUET_FILENAMES = {
    "male_female": ("09_Male_Lead.wav", "10_Male_Harmony.wav", "11_Female_Lead.wav", "12_Female_Harmony.wav"),
    "singers": ("09_Singer1_Lead.wav", "10_Singer1_Harmony.wav", "11_Singer2_Lead.wav", "12_Singer2_Harmony.wav"),
}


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
    wait_unlocked(dst_path)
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
    def new_marker_path(self):
        """標記檔寫到一半的暫存檔；中斷時可能留下來。"""
        return os.path.join(self.song_dir, _NEW_PREFIX + SONG_MARKER)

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

    def duet_outputs(self, mode):
        return [os.path.join(self.song_dir, name) for name in DUET_FILENAMES[mode]]

    def duet_midis(self, mode):
        """對唱分軌的 MIDI，和分軌同名。"""
        return [os.path.splitext(path)[0] + ".mid" for path in self.duet_outputs(mode)]

    @property
    def raw_duet(self):
        """對唱分離的原始分軌（未補空白），順序同 DUET_FILENAMES。"""
        return [os.path.join(self.cache_dir, "duet", f"{n}.flac") for n in range(1, 5)]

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
            *(path for mode in DUET_FILENAMES for path in self.duet_outputs(mode)),
            *(path for mode in DUET_FILENAMES for path in self.duet_midis(mode)),
        ]

    def has_raw_stems(self):
        return all(os.path.exists(p) for p in (self.raw_inst, self.raw_main, self.raw_backing))

    def has_dry_stems(self):
        return os.path.exists(self.dry_main)


# ---------------------------------------------------------------------------
# 資料夾比對
# ---------------------------------------------------------------------------
def folder_key(path):
    """比對資料夾用：絕對路徑、統一大小寫與分隔符號。"""
    return os.path.normcase(os.path.abspath(path))


def same_folder(a, b):
    return folder_key(a) == folder_key(b)


def is_plain_name(name):
    """單純的資料夾名稱，不會指到別的地方去。"""
    return isinstance(name, str) and name not in ("", ".", "..") and os.path.basename(name) == name


# ---------------------------------------------------------------------------
# meta.json
# ---------------------------------------------------------------------------
def read_json(path):
    """
    JSON 檔裡的 dict；檔案不存在、讀不懂或不是 dict 時是空的。
    檔案在但打不開（OSError）會照樣丟出去：不能當成空的，否則接著寫回去就蓋掉原來的內容。
    """

    def read():
        with open(path, encoding="utf-8") as f:
            return json.load(f)

    try:
        data = retry_locked(read, wait=0.3)  # 剛好碰到另一條執行緒在換檔
    except (FileNotFoundError, NotADirectoryError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def write_json(path, data, indent=None):
    """先寫暫存檔再換掉舊檔，中斷時舊檔還是完整的。"""
    new = os.path.join(os.path.dirname(path), _NEW_PREFIX + os.path.basename(path))
    try:
        with open(new, "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=indent)
            f.flush()
            os.fsync(f.fileno())
        retry_locked(os.replace, new, path)
    except BaseException:
        try:
            os.remove(new)
        except OSError:
            pass
        raise


def load_meta(paths):
    return read_json(paths.meta_path)


def save_meta(paths, meta):
    os.makedirs(paths.cache_dir, exist_ok=True)
    write_json(paths.meta_path, meta, indent=2)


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


# ---------------------------------------------------------------------------
# 標記檔
# ---------------------------------------------------------------------------
def remember_output_dir(paths, meta):
    """
    記下這首歌輸出到哪裡，之後「只重做 MIDI」會輸出回同一個地方；也在輸出資料夾留下標記檔。
    換了輸出資料夾時，改過的速度以上次的資料夾為準（上次沒有改過，新資料夾也不留舊的），
    調性與和聲聲部數一起帶過去；lead_in_sec 與 midi_lead_in_sec 說的是那個資料夾裡的檔案，不帶。
    """
    source_id = meta.get("source_id")
    last = SongPaths(paths.song_name, base_dir=home_dir(paths.song_name, meta)) if meta.get("output_dir") else None
    meta["output_dir"] = os.path.dirname(os.path.abspath(paths.song_dir))
    if last is not None and not same_folder(last.song_dir, paths.song_dir):
        marker = load_marker(last)
        if _marker_is_from(marker, source_id):
            found = {name: marker[name] for name in ("key", "backing_voices") if marker.get(name) is not None}
            update_marker(paths, source_id, bpm=corrected_bpm(last, source_id), **found)
            return
    mark_song_dir(paths, source_id)


def mark_song_dir(paths, source_id):
    """在輸出資料夾寫下標記檔（見模組說明）；同一個來源的其他欄位會留著。寫不進去不影響輸出。"""
    update_marker(paths, source_id)


def set_corrected_bpm(paths, source_id, bpm):
    """記住使用者為這首歌選的速度；None = 不記，回到偵測值。寫不進去不影響輸出。"""
    update_marker(paths, source_id, bpm=_valid_bpm(bpm))


def corrected_bpm(paths, source_id):
    """使用者為這首歌選過的速度；沒有、數值不合理、或標記檔是別首歌的，都回傳 None。"""
    marker = load_marker(paths)
    return _valid_bpm(marker.get("bpm")) if _marker_is_from(marker, source_id) else None


def marked_lead_in(paths):
    """標記檔記的分軌前置空白秒數；沒有或不合理時回傳 None。"""
    return _marked_seconds(paths, "lead_in_sec")


def marked_midi_lead_in(paths):
    """標記檔記的 MIDI 前置空白秒數；沒有或不合理時回傳 None。"""
    return _marked_seconds(paths, "midi_lead_in_sec")


def _marked_seconds(paths, name):
    value = (load_marker(paths) or {}).get(name)
    return float(value) if _is_number(value) and value >= 0 else None


def marked_backing_voices(paths):
    """標記檔記的和聲聲部數；沒有或不合理時回傳 None。"""
    value = (load_marker(paths) or {}).get("backing_voices")
    return value if isinstance(value, int) and not isinstance(value, bool) and value >= 0 else None


def same_source(a, b):
    """兩個來源識別是不是同一個來源；任一邊沒有紀錄（舊版做的）也算。"""
    return a is None or b is None or a == b


def _marker_is_from(marker, source_id):
    """標記檔是不是這個來源的。沒有來源紀錄的舊歌之後才補上來源，也算同一首。"""
    return is_valid_marker(marker) and same_source(marker["source_id"], source_id)


def is_valid_marker(marker):
    """讀得懂的標記檔。壞掉的不能證明資料夾是誰的。"""
    return marker is not None and "source_id" in marker


def _is_number(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def _valid_bpm(value):
    low, high = _CORRECTED_BPM_RANGE
    return float(value) if _is_number(value) and low <= value <= high else None


def update_marker(paths, source_id, **changes):
    """
    只改標記檔裡指定的欄位（None = 拿掉），其他的連同不認得的都留著；別首歌的標記檔則整個換掉。
    內容沒變就不寫。寫不進去不影響輸出。
    """
    try:
        old = load_marker(paths)
        marker = dict(old) if old is not None and same_source(old.get("source_id"), source_id) else {}
        if source_id is not None or "source_id" not in marker:
            marker["source_id"] = source_id
        if _valid_bpm(marker.get("bpm")) is None:
            marker.pop("bpm", None)
        for name, value in changes.items():
            if value is None:
                marker.pop(name, None)
            else:
                marker[name] = value
        if marker == old:
            return
        os.makedirs(paths.song_dir, exist_ok=True)
        write_json(paths.marker_path, marker)
    except OSError as exc:
        print(f"[sidecar] could not write {paths.marker_path}: {exc}", file=sys.stderr, flush=True)


def load_marker(paths):
    """標記檔內容；沒有標記檔時回傳 None，讀不懂時是空的 dict，打不開時丟出 OSError。"""
    return read_json(paths.marker_path) if os.path.exists(paths.marker_path) else None


# ---------------------------------------------------------------------------
# 快取和輸出資料夾是不是同一首歌的
# ---------------------------------------------------------------------------
def home_dir(song_name, meta):
    """
    這份快取的歌輸出在哪個資料夾底下：上次記下的，沒記就是預設資料夾。記下的不在了（例如硬碟沒接）也照樣回傳。
    例外：整個資料夾搬過或複製過時，記下的是舊位置。舊位置不在了、或是另一個 Vopre 資料夾，
    而預設資料夾裡確定有同一個來源的這首歌，就是預設資料夾。
    """
    out = meta.get("output_dir")
    if not isinstance(out, str) or not out or same_folder(out, BASE_OUTPUT_DIR):
        return BASE_OUTPUT_DIR
    if not os.path.isdir(out) or is_other_songs_dir(out):
        source_id = meta.get("source_id")
        here = load_marker(SongPaths(song_name)) or {}
        if source_id is not None and here.get("source_id") == source_id:
            return BASE_OUTPUT_DIR
    return out


def is_other_songs_dir(folder):
    """是不是另一個 Vopre 資料夾裡的預設輸出資料夾（這個資料夾是從那裡複製來的）。"""
    folder = os.path.abspath(folder)
    return (
        not same_folder(folder, BASE_OUTPUT_DIR)
        and os.path.normcase(os.path.basename(folder)) == os.path.normcase(os.path.basename(BASE_OUTPUT_DIR))
        and os.path.isdir(os.path.join(os.path.dirname(folder), "cache", "songs"))
    )


def is_gone(paths):
    """歌曲資料夾的上一層不在了（例如外接硬碟沒接）。預設資料夾本來就會自動建立，不算。"""
    parent = os.path.dirname(os.path.abspath(paths.song_dir))
    return not same_folder(parent, BASE_OUTPUT_DIR) and not os.path.isdir(parent)


def cached_song_paths(song_name):
    """已處理過的歌：輸出位置用快取記下的，即使現在不在（不會退回預設資料夾，那裡可能是別首歌）。"""
    return SongPaths(song_name, base_dir=home_dir(song_name, load_meta(SongPaths(song_name))))


def cache_source_id(song_name, meta):
    """快取是哪個來源的；meta 沒記時看它的輸出資料夾。"""
    if meta.get("source_id") is not None:
        return meta["source_id"]
    return (load_marker(SongPaths(song_name, base_dir=home_dir(song_name, meta))) or {}).get("source_id")


def owns_cache(paths):
    """cache\\songs\\<歌名> 是不是這個資料夾裡這首歌的。不是的話，快取裡的任何檔案都不能拿來用或刪除。"""
    if not os.path.isdir(paths.cache_dir):
        return False
    meta = load_meta(paths)
    if not same_folder(os.path.dirname(os.path.abspath(paths.song_dir)), home_dir(paths.song_name, meta)):
        return False
    return same_source((load_marker(paths) or {}).get("source_id"), meta.get("source_id"))


def _is_empty_or_missing(folder):
    return not os.path.isdir(folder) or not os.listdir(folder)


def _output_dir_free_for(paths, source_id):
    """這個輸出資料夾能不能給這個來源用：不存在、是空的、或標記檔寫的就是這個來源。"""
    if _is_empty_or_missing(paths.song_dir):
        return True
    marker = load_marker(paths)
    return marker is not None and marker.get("source_id") == source_id


def _looks_like_legacy_song_dir(song_dir):
    return any(os.path.exists(os.path.join(song_dir, fn)) for fn in (*STEM_FILENAMES, "06_Song_Info.txt"))


def output_dir_free_for_cached(paths, source_id, meta):
    """
    已有快取的歌能不能寫進這個輸出資料夾：空／不存在、同來源標記，或快取記的就是這裡、只是還沒有標記檔。
    快取沒記輸出位置（舊版）時，沒有標記檔的預設資料夾還要看起來像 Vopre 做的。
    """
    if _is_empty_or_missing(paths.song_dir):
        return True
    marker = load_marker(paths)
    if marker is not None:
        return same_source(marker.get("source_id"), source_id)
    if not same_folder(os.path.dirname(os.path.abspath(paths.song_dir)), home_dir(paths.song_name, meta)):
        return False
    return bool(meta.get("output_dir")) or _looks_like_legacy_song_dir(paths.song_dir)


def claim_output_dir(paths, meta):
    """寫入任何成品之前呼叫：確認資料夾不是別首歌的，再記下輸出位置並留下標記檔。"""
    if not output_dir_free_for_cached(paths, meta.get("source_id"), meta):
        raise UserError("error.song_folder_taken", path=paths.song_dir)
    remember_output_dir(paths, meta)
    save_meta(paths, meta)


# ---------------------------------------------------------------------------
# 重做已處理過的歌
# ---------------------------------------------------------------------------
def can_redo(paths):
    """這首歌現在能不能重做（給 App 顯示）。檔案打不開、無法判斷時算不能，不影響其他的歌。"""
    try:
        return _can_redo(paths)
    except OSError as exc:
        print(f"[sidecar] can't tell if {paths.song_dir} can be redone: {exc}", file=sys.stderr, flush=True)
        return False


def _can_redo(paths):
    """這首歌還有原始分軌（或能由舊版的資料夾做出來），而且資料夾寫得進去。打不開檔案時丟出 OSError。"""
    if is_gone(paths):
        return False
    if is_oldest_layout(paths) or has_unmoved_cache(paths):
        return True
    if not (owns_cache(paths) and paths.has_raw_stems()):
        return False
    meta = load_meta(paths)
    return output_dir_free_for_cached(paths, meta.get("source_id"), meta)


def redo_paths(song_name, song_dir=None, output_dir=None):
    """
    要重做的歌：(它現在的資料夾, 這次要寫到哪裡)。song_dir 是使用者打開的那個資料夾；沒給就用快取記下的。
    不能重做時丟出給使用者看的錯誤。這裡不寫任何檔案。
    """
    if not is_plain_name(song_name):
        raise UserError("error.song_stems_missing")
    home = cached_song_paths(song_name)
    if song_dir is not None:
        home = SongPaths(song_name, base_dir=os.path.dirname(os.path.abspath(song_dir)))
    if is_gone(home):
        raise UserError("error.song_folder_gone", path=os.path.dirname(os.path.abspath(home.song_dir)))
    if not _can_redo(home):
        # 快取說的就是這個資料夾，但裡面現在是別的東西；其他情況都是沒有原始分軌
        meta, here = load_meta(home), os.path.dirname(os.path.abspath(home.song_dir))
        if (
            home.has_raw_stems()
            and same_folder(here, home_dir(song_name, meta))
            and not output_dir_free_for_cached(home, meta.get("source_id"), meta)
        ):
            raise UserError("error.song_folder_taken", path=home.song_dir)
        raise UserError("error.song_stems_missing")
    target = home if output_dir is None else SongPaths(song_name, base_dir=output_dir)
    if not same_folder(target.song_dir, home.song_dir):
        meta = load_meta(home)
        if not output_dir_free_for_cached(target, cache_source_id(song_name, meta), meta):
            raise UserError("error.song_folder_taken", path=target.song_dir)
    return home, target


def bring_up_to_date(home):
    """重做前把舊版的配置換成新的；home 來自 redo_paths。"""
    migrate_output_cache(home)
    migrate_legacy_layout(home)
    if not home.has_raw_stems():
        raise UserError("error.song_stems_missing")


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
            meta, parent = load_meta(paths), os.path.dirname(os.path.abspath(paths.song_dir))
            if not same_folder(meta.get("output_dir") or BASE_OUTPUT_DIR, parent):
                meta["output_dir"] = parent  # 快取離開了那個資料夾，要記得它是哪裡的
                save_meta(paths, meta)
        except OSError:
            pass
        return
    legacy_id = read_json(os.path.join(legacy, "meta.json")).get("source_id")
    if legacy_id is not None and legacy_id == load_meta(paths).get("source_id"):
        shutil.rmtree(legacy, ignore_errors=True)


def has_unmoved_cache(paths):
    """舊版的快取還在輸出資料夾裡，搬過來就能重做（見 migrate_output_cache）。"""
    if os.path.isdir(paths.cache_dir):
        return False
    stems = os.path.join(paths.legacy_cache_dir, "stems")
    if not all(os.path.exists(_cached_audio_path(stems, base)) for base in _STEM_BASES):
        return False
    legacy_id = read_json(os.path.join(paths.legacy_cache_dir, "meta.json")).get("source_id")
    return same_source((load_marker(paths) or {}).get("source_id"), legacy_id)


def is_oldest_layout(paths):
    """很舊的版本：原始分軌直接放在歌曲資料夾、沒有快取（有標記檔的是新版成品，快取被清掉了）。"""
    return (
        not os.path.isdir(paths.cache_dir)
        and not os.path.isdir(paths.legacy_cache_dir)
        and not os.path.exists(paths.marker_path)
        and all(os.path.exists(p) for p in (paths.out_inst, paths.out_main, paths.out_backing))
    )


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


def _named_as_on_disk(paths):
    """
    macOS 與 Windows 通常不分大小寫：歌名是「SONG」時，開到的可能是已有的「Song」。
    改用資料夾實際的名稱，才和歌曲清單一致；快取和輸出資料夾的名稱不同時，清單以快取為準。
    """
    for folder in (paths.cache_dir, paths.song_dir):
        if os.path.isdir(folder):
            parent, name = os.path.split(folder)
            names = subfolders(parent)
            if name not in names:
                name = next((n for n in names if os.path.samefile(os.path.join(parent, n), folder)), name)
            return SongPaths(name, base_dir=paths.base_dir)
    return paths


def resolve_song_paths(title, source_id, base_dir=None):
    """
    依歌名與來源識別找出這首歌（快取一律在資料夾裡，所以換輸出資料夾也找得到同一份）：
    - 已有相同 source_id 的快取 → 沿用
    - 有快取但沒有 source_id 紀錄（舊版） → 視為同一首（呼叫端補上紀錄）
    - 都不是 → 用下一個沒被占用的流水編號
    沒有快取時，輸出資料夾裡已經有別的東西（別首歌、或不是 Vopre 做的）也算占用，不會覆蓋它。
    歌曲清單裡別的來源已經用了的名字也算占用，不管它在哪個資料夾（自己本來就叫這個名字時除外）。
    回傳的歌名是資料夾實際的名稱，大小寫可能和 title 不同。
    """
    from .song_library import saved_songs  # song_library 要用這個模組

    songs = saved_songs(tidy=False)
    for name in _candidate_names(title):
        paths = _named_as_on_disk(SongPaths(name, base_dir=base_dir))
        migrate_output_cache(paths)
        if _is_name_of_another(songs, paths, source_id):
            continue
        if not os.path.isdir(paths.cache_dir):
            if _output_dir_free_for(paths, source_id):
                return paths  # 第一個空位：新歌（或清過快取的同一首歌）
            continue
        meta = load_meta(paths)
        existing_id = cache_source_id(paths.song_name, meta)
        if existing_id is not None and existing_id != source_id:
            continue  # 同名不同來源 → 繼續找下一個編號
        if not output_dir_free_for_cached(paths, source_id, meta):
            continue  # 這個輸出資料夾是別首歌的，或不是 Vopre 建的
        return paths


def _is_name_of_another(songs, paths, source_id):
    """清單裡有別的來源的同名歌，而這個來源還沒有用這個名字。有快取的由 resolve_song_paths 自己判斷。"""
    named = [s for s in songs if os.path.normcase(s.name) == os.path.normcase(paths.song_name)]
    if all(s.owns_cache or s.source_id == source_id for s in named):
        return False
    mine = {s.source_id for s in named}
    mine.add((load_marker(paths) or {}).get("source_id"))
    if os.path.isdir(paths.cache_dir):
        mine.add(load_meta(paths).get("source_id"))
    return source_id not in mine


def subfolders(folder):
    try:
        with os.scandir(folder) as entries:
            return [entry.name for entry in entries if entry.is_dir()]
    except OSError:
        return []


def list_cached_songs(tidy=True):
    """
    列出還有原始分軌、可以重做的歌名（新到舊）。快取也可能屬於別的資料夾的歌，見 owns_cache。
    tidy：順便搬舊版的配置、補標記檔；有工作在跑時不可以。
    """
    stamps = {}
    for name in subfolders(BASE_OUTPUT_DIR):
        paths = SongPaths(name)
        try:
            if tidy:
                migrate_output_cache(paths)
            if is_oldest_layout(paths) or has_unmoved_cache(paths):
                stamps[name] = os.path.getmtime(paths.song_dir)
        except OSError as exc:
            print(f"[sidecar] skipped {paths.song_dir}: {exc}", file=sys.stderr, flush=True)
    for name in subfolders(SONG_CACHE_DIR):
        if name.endswith(DELETING):
            continue
        paths = SongPaths(name)
        try:
            if paths.has_raw_stems():
                stamps[name] = os.path.getmtime(paths.cache_dir)
                if tidy:
                    _backfill_marker(paths)
        except OSError as exc:
            print(f"[sidecar] skipped {paths.cache_dir}: {exc}", file=sys.stderr, flush=True)
    return sorted(stamps, key=stamps.get, reverse=True)


def _backfill_marker(paths):
    """標記檔出現前做的歌：趁列清單時在上次的輸出資料夾補上，之後清快取也認得出來。"""
    meta = load_meta(paths)
    if meta.get("bar_padding_sec") is None or not meta.get("output_dir"):
        return
    target = SongPaths(paths.song_name, base_dir=home_dir(paths.song_name, meta))
    if not os.path.isdir(target.song_dir):
        return
    if not os.path.exists(target.marker_path):
        mark_song_dir(target, meta.get("source_id"))
