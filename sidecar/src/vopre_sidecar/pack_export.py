"""
結果整理：速度決定、各格式匯出、06_Song_Info.txt 與介面上的結果摘要。
"""
import os

from .beat_grid import bpm_hint, fmt_bpm
from .config import DEFAULT_EXPORT_FORMATS, MODEL_DIR
from .dawproject_export import generate_dawproject
from .file_locks import retry_locked, wait_unlocked
from .i18n import in_each_language, tr
from .music_key import format_key_modulations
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


def write_exports_and_info(
    paths,
    song_title,
    bpm,
    bpm_source,
    key_info,
    pad_sec,
    badge="badge.done",
    tempo_confidence=1.0,
    overlap_warnings=None,
    export_formats=None,
    backing_voices_used=None,
    key_segments=None,
    f0_curve=None,
    synth_language="ja",
    lyric_options=None,
    main_midi=True,
    backing_midi=True,
    project_bpm=None,
    video=None,
    video_failed=False,
):
    """
    產生各格式匯出檔與 06_Song_Info.txt（工作階段的語言），
    回傳 ({語言代碼: 介面摘要 Markdown}, dawproject 路徑或 None)。
    摘要每種語言各做一份，介面切換語言時直接換用。bpm_source / badge 是訊息鍵。
    main_midi / backing_midi：本次有沒有寫出該軌 MIDI。只有本次寫出的才放進工程檔，
    資料夾裡上次留下的 .mid（速度、前置空白可能不同）不會混進來；樂譜只在本次有主唱 MIDI 時才出。
    key_segments：轉調區段 [(開始秒, 結束秒, KeyInfo)]，在各語言摘要裡各自格式化。
    project_bpm：bpm 為 None（不寫進資訊檔）時工程檔用的速度，預設 120。
    video：已和分軌對齊的靜音影片 (路徑, 秒數)，只放進 .rpp（DAWproject 的影片沒有 DAW 確定讀得到）。
    """
    fmt_set = set(export_formats if export_formats is not None else DEFAULT_EXPORT_FORMATS)
    info_txt_path = paths.info_txt
    dawproject_path = paths.dawproject
    rpp_path = paths.rpp
    musicxml_path = paths.musicxml

    def bpm_text():
        hint = bpm_hint(bpm, tempo_confidence)
        note = tr(bpm_source) + (tr("punct.list_separator") + hint if hint else "")
        return fmt_bpm(bpm) + tr("punct.parenthesized", value=note)

    def pad_text():
        return tr("pad.seconds", sec=f"{pad_sec:.3f}") if pad_sec > 0 else tr("pad.none")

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
    daw_bpm = bpm if bpm is not None else (project_bpm or 120.0)
    written = set()  # 本次真的寫出的檔案，資訊檔只列這些
    if "dawproject" in fmt_set and _export_safely(
        "DAWproject", generate_dawproject, song_title, dawproject_path, audio_tracks, midi_tracks, daw_bpm
    ):
        written.add(dawproject_path)
    if "rpp" in fmt_set and _export_safely(
        "REAPER (.rpp)", export_reaper_rpp, song_title, rpp_path, audio_tracks, midi_tracks, daw_bpm, video=video
    ):
        written.add(rpp_path)
    if "musicxml" in fmt_set and main_midi and os.path.exists(paths.main_mid) and _export_safely(
        "MusicXML", export_musicxml, song_title, musicxml_path, paths.main_mid, bpm, key_info
    ):
        written.add(musicxml_path)

    lyrics_txt_path = paths.lyrics_txt
    if lyric_options and getattr(lyric_options, "enabled", False) and getattr(lyric_options, "reference_lyrics", "").strip():
        lang = str(getattr(lyric_options, "language", "ja") or "ja").strip().lower()
        inc_rom = lyric_options.resolved_output_mode() in ("pinyin", "romaji")
        if _export_safely("Lyrics (.txt)", export_lyrics_txt, lyrics_txt_path, lyric_options.reference_lyrics, lang, inc_rom):
            written.add(lyrics_txt_path)

    def modulations_text():
        return ", ".join(format_key_modulations(key_segments)) if key_segments else ""

    def warnings_text():
        return ", ".join(render_warning(w) for w in overlap_warnings or [])

    wait_unlocked(info_txt_path)
    with open(info_txt_path, "w", encoding="utf-8") as f:
        f.write(tr("info.title", value=song_title) + "\n")
        if bpm is not None:
            f.write(f"BPM: {bpm_text()}\n")
        if key_info is not None:
            f.write(tr("info.key", value=key_info.label) + "\n")
        if key_segments:
            f.write(tr("info.key_modulations", value=modulations_text()) + "\n")
        if bpm is not None:
            f.write(tr("info.time_signature") + "\n")
        f.write(tr("info.lead_in", value=pad_text()) + "\n")
        f.write(tr("info.lead_in_note_1") + "\n")
        f.write(tr("info.lead_in_note_2") + "\n")
        if video:
            f.write(f"{tr('info.file.video')}: {os.path.basename(video[0])}\n")
        if backing_voices_used is not None:
            f.write(tr("info.harmony_parts", count=backing_voices_used) + "\n")
        if overlap_warnings:
            f.write(tr("info.harmony_bleed", value=warnings_text()) + "\n")
        for fmt, path, label in (
            ("dawproject", dawproject_path, "info.file.dawproject"),
            ("rpp", rpp_path, "info.file.rpp"),
            ("musicxml", musicxml_path, "info.file.musicxml"),
        ):
            if fmt in fmt_set and path in written:
                f.write(f"{tr(label)}: {os.path.basename(path)}\n")
        if lyrics_txt_path in written:
            f.write(f"{tr('info.file.lyrics_txt')}: {os.path.basename(lyrics_txt_path)}\n")

    def summary():
        lines = ["### " + song_title + tr("punct.parenthesized", value=tr(badge))]
        if key_info is not None:
            lines.append(tr("summary.key", value=key_info.label))
        if bpm is not None:
            lines.append(tr("summary.bpm", value=bpm_text()))
        lines.append(tr("summary.lead_in", value=pad_text()))
        if key_segments:
            lines.append(tr("summary.key_modulations", value=modulations_text()))
        if backing_voices_used is not None:
            lines.append(
                tr("summary.harmony_parts", count=backing_voices_used)
                if backing_voices_used > 0
                else tr("summary.harmony_none")
            )
        if video:
            lines.append(tr("summary.video_file", name=os.path.basename(video[0])))
        if video_failed:
            lines.append(tr("summary.video_failed"))
        if overlap_warnings:
            lines.append(tr("summary.harmony_bleed", value=warnings_text()))
        return "\n".join(lines)

    exported_daw = dawproject_path if dawproject_path in written else None
    return in_each_language(summary), exported_daw

