"""
結果整理：速度決定、各格式匯出、06_Song_Info.txt 與介面上的結果摘要。
"""
import os
from dataclasses import dataclass, field

from .beat_grid import bpm_hint, fmt_bpm
from .config import DEFAULT_EXPORT_FORMATS, MODEL_DIR
from .dawproject_export import generate_dawproject
from .file_locks import retry_locked, wait_unlocked
from .i18n import in_each_language, tr
from .music_key import KeyInfo, format_key_modulations
from .musicxml_export import export_musicxml
from .reaper_export import export_reaper_rpp


def resolve_midi_tempo(detected_bpm, manual_bpm=0, corrected_bpm=None):
    """
    手動輸入的 BPM（>= 20）優先，再來是使用者為這首歌改過的速度，最後才用偵測值。回傳 (BPM, 來源的訊息鍵)。
    偵測值取最接近的整數（149.92 → 150）：歌曲幾乎都以整數 BPM 製作，小數多半是偵測誤差。
    """
    try:
        manual = float(manual_bpm or 0)
    except (TypeError, ValueError):
        manual = 0.0
    if manual >= 20.0:
        return round(manual, 2), "bpm.source.manual"
    if corrected_bpm:
        return round(float(corrected_bpm), 2), "bpm.source.corrected"
    if detected_bpm and float(detected_bpm) > 0:
        return float(max(1, round(float(detected_bpm)))), "bpm.source.detected"
    return 120.0, "bpm.source.default"


def _export_safely(label, func, *args, **kwargs):
    """匯出失敗只印警告，不讓單一格式的問題中斷整個流程。回傳是否成功。"""
    try:
        return retry_locked(func, *args, **kwargs) is not False
    except Exception as exc:
        print(f"[警告] {label} 匯出略過：{exc}")
        return False


def render_warning(item):
    """警告可以是語言無關的字串（例如時間區段），或 (訊息鍵, 參數) —— 後者在目前語言下翻譯。"""
    if isinstance(item, (tuple, list)):
        key, values = item
        return tr(key, **values)
    return str(item)


def export_lyrics_txt(out_txt_path, reference_lyrics, language="ja", include_romanization=False):
    """將輸入歌詞逐行存為純文字檔；啟用標註時於每行下方附上對應羅馬拼音／漢語拼音。"""
    text = (reference_lyrics or "").replace("\r\n", "\n").strip()
    if not text:
        return False
    out_lines = []
    if include_romanization:
        from .lyric_pipeline import KASHI_G2P_DIRNAME
        from .lyric_reference import format_romanization

        kashi_dir = os.path.join(MODEL_DIR, KASHI_G2P_DIRNAME)
        for line in text.split("\n"):
            stripped = line.strip()
            if not stripped:
                out_lines.append("")
                continue
            out_lines.append(stripped)
            rom = format_romanization(stripped, language, kashi_model_dir=kashi_dir)
            if rom:
                out_lines.append(rom)
            out_lines.append("")
        while out_lines and out_lines[-1] == "":
            out_lines.pop()
    else:
        out_lines = [line.strip() for line in text.split("\n")]
    with open(out_txt_path, "w", encoding="utf-8") as f:
        f.write("\n".join(out_lines) + "\n")
    return True


@dataclass
class SongReport:
    """要寫進 06_Song_Info.txt 和介面摘要的結果。bpm_source 和 badge 是訊息鍵。"""
    bpm: float | None  # None = 不寫速度
    bpm_source: str
    key_info: KeyInfo | None
    pad_sec: float
    tempo_confidence: float = 1.0
    key_segments: list = field(default_factory=list)  # 轉調區段 [(開始秒, 結束秒, KeyInfo)]
    backing_voices_used: int | None = None  # None = 這次沒做和聲 MIDI
    overlap_warnings: list = field(default_factory=list)  # 見 render_warning
    badge: str = "badge.done"
    video: tuple | None = None  # 已和分軌對齊的靜音影片 (路徑, 秒數)
    video_failed: bool = False
    duet_files: list = field(default_factory=list)
    duet_midis: list = field(default_factory=list)

    def bpm_text(self):
        hint = bpm_hint(self.bpm, self.tempo_confidence)
        note = tr(self.bpm_source) + (tr("punct.list_separator") + hint if hint else "")
        return fmt_bpm(self.bpm) + tr("punct.parenthesized", value=note)

    def pad_text(self):
        return tr("pad.seconds", sec=f"{self.pad_sec:.3f}") if self.pad_sec > 0 else tr("pad.none")

    def modulations_text(self):
        return ", ".join(format_key_modulations(self.key_segments))

    def warnings_text(self):
        return ", ".join(render_warning(w) for w in self.overlap_warnings)

    def info_text(self, song_title, exported):
        """06_Song_Info.txt 的內容。exported：這次寫出的檔案 [(標籤的訊息鍵, 路徑)]。"""
        lines = [tr("info.title", value=song_title)]
        if self.bpm is not None:
            lines.append(f"BPM: {self.bpm_text()}")
        if self.key_info is not None:
            lines.append(tr("info.key", value=self.key_info.label))
        if self.key_segments:
            lines.append(tr("info.key_modulations", value=self.modulations_text()))
        if self.bpm is not None:
            lines.append(tr("info.time_signature"))
        lines.append(tr("info.lead_in", value=self.pad_text()))
        lines.append(tr("info.lead_in_note_1"))
        lines.append(tr("info.lead_in_note_2"))
        if self.video:
            lines.append(f"{tr('info.file.video')}: {os.path.basename(self.video[0])}")
        if self.backing_voices_used is not None:
            lines.append(tr("info.harmony_parts", count=self.backing_voices_used))
        if self.overlap_warnings:
            lines.append(tr("info.harmony_bleed", value=self.warnings_text()))
        lines.extend(f"{tr(label)}: {os.path.basename(path)}" for label, path in exported)
        return "\n".join(lines) + "\n"

    def summary(self, song_title):
        """介面上的結果摘要（Markdown，目前的語言）。"""
        lines = ["### " + song_title + tr("punct.parenthesized", value=tr(self.badge))]
        if self.key_info is not None:
            lines.append(tr("summary.key", value=self.key_info.label))
        if self.bpm is not None:
            lines.append(tr("summary.bpm", value=self.bpm_text()))
        lines.append(tr("summary.lead_in", value=self.pad_text()))
        if self.key_segments:
            lines.append(tr("summary.key_modulations", value=self.modulations_text()))
        if self.backing_voices_used is not None:
            lines.append(
                tr("summary.harmony_parts", count=self.backing_voices_used)
                if self.backing_voices_used > 0
                else tr("summary.harmony_none")
            )
        if self.duet_files:
            names = ", ".join(os.path.basename(path) for path in (*self.duet_files, *self.duet_midis))
            lines.append(tr("summary.duet_files", names=names))
        if self.video:
            lines.append(tr("summary.video_file", name=os.path.basename(self.video[0])))
        if self.video_failed:
            lines.append(tr("summary.video_failed"))
        if self.overlap_warnings:
            lines.append(tr("summary.harmony_bleed", value=self.warnings_text()))
        return "\n".join(lines)


def _export_files(paths, song_title, report, formats, lyric_options, main_midi, backing_midi, project_bpm):
    """寫出工程檔、樂譜與歌詞，回傳真的寫出來的 [(標籤的訊息鍵, 路徑)]。"""
    audio_tracks = [
        ("01_Instrumental", paths.out_inst, "#3B82F6"),
        ("02_Main_Vocal", paths.out_main, "#F97316"),
        ("03_Backing_Vocal", paths.out_backing, "#10B981"),
    ]
    midi_tracks = [
        (name, path, color)
        for name, path, color, written in (
            ("04_Main_Vocal", paths.main_mid, "#FB923C", main_midi),
            ("05_Backing_Vocal", paths.backing_mid, "#34D399", backing_midi),
        )
        if written and os.path.exists(path)
    ]
    midi_tracks += [(os.path.splitext(os.path.basename(path))[0], path, "#F472B6") for path in report.duet_midis]
    # 對唱分軌和主唱／和聲是同一批人聲，放進專案時先靜音
    duet_tracks = [(os.path.splitext(os.path.basename(path))[0], path, "#EC4899") for path in report.duet_files]
    audio_tracks += duet_tracks
    muted = {name for name, _, _ in duet_tracks}
    daw_bpm = report.bpm if report.bpm is not None else (project_bpm or 120.0)
    exported = []
    if "dawproject" in formats and _export_safely(
        "DAWproject", generate_dawproject, song_title, paths.dawproject, audio_tracks, midi_tracks, daw_bpm,
        muted=muted,
    ):
        exported.append(("info.file.dawproject", paths.dawproject))
    # 影片只放進 .rpp：DAWproject 的影片沒有 DAW 確定讀得到
    if "rpp" in formats and _export_safely(
        "REAPER (.rpp)", export_reaper_rpp, song_title, paths.rpp, audio_tracks, midi_tracks, daw_bpm,
        video=report.video, muted=muted,
    ):
        exported.append(("info.file.rpp", paths.rpp))
    if "musicxml" in formats and main_midi and os.path.exists(paths.main_mid) and _export_safely(
        "MusicXML", export_musicxml, song_title, paths.musicxml, paths.main_mid, report.bpm, report.key_info
    ):
        exported.append(("info.file.musicxml", paths.musicxml))
    if lyric_options and lyric_options.enabled and lyric_options.reference_lyrics.strip():
        lang = str(lyric_options.language or "ja").strip().lower()
        romanized = lyric_options.resolved_output_mode() in ("pinyin", "romaji")
        if _export_safely(
            "Lyrics (.txt)", export_lyrics_txt, paths.lyrics_txt, lyric_options.reference_lyrics, lang, romanized
        ):
            exported.append(("info.file.lyrics_txt", paths.lyrics_txt))
    return exported


def write_exports_and_info(
    paths, song_title, report, export_formats=None, lyric_options=None,
    main_midi=True, backing_midi=True, project_bpm=None,
):
    """
    產生各格式匯出檔與 06_Song_Info.txt（工作階段的語言），
    回傳 ({語言代碼: 介面摘要 Markdown}, dawproject 路徑或 None)。
    摘要每種語言各做一份，介面切換語言時直接換用。
    main_midi / backing_midi：本次有沒有寫出該軌 MIDI。只有本次寫出的才放進工程檔，
    資料夾裡上次留下的 .mid 不會放進去；樂譜只在本次有主唱 MIDI 時才出。
    project_bpm：report.bpm 為 None 時工程檔用的速度，預設 120。
    """
    formats = set(export_formats if export_formats is not None else DEFAULT_EXPORT_FORMATS)
    exported = _export_files(
        paths, song_title, report, formats, lyric_options, main_midi, backing_midi, project_bpm
    )
    wait_unlocked(paths.info_txt)
    with open(paths.info_txt, "w", encoding="utf-8") as f:
        f.write(report.info_text(song_title, exported))
    daw_path = paths.dawproject if ("info.file.dawproject", paths.dawproject) in exported else None
    return in_each_language(lambda: report.summary(song_title)), daw_path
