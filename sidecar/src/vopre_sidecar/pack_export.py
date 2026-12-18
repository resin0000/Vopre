"""
結果整理：速度決定、各格式匯出、06_Song_Info.txt、素材包 ZIP 與介面上的結果摘要。
"""
import os
import zipfile

from .config import DEFAULT_EXPORT_FORMATS
from .dawproject_export import generate_dawproject
from .i18n import tr
from .musicxml_export import export_musicxml
from .reaper_export import export_reaper_rpp
from .synth_export import export_svp, export_ustx, export_vsqx


def resolve_midi_tempo(detected_bpm, manual_bpm=0):
    """手動輸入的 BPM（>= 20）優先，否則用偵測值。回傳 (BPM, 來源說明)。"""
    try:
        manual = float(manual_bpm or 0)
    except (TypeError, ValueError):
        manual = 0.0
    if manual >= 20.0:
        return round(manual, 2), tr("bpm.source.manual")
    if detected_bpm and float(detected_bpm) > 0:
        return round(float(detected_bpm), 2), tr("bpm.source.detected")
    return 120.0, tr("bpm.source.default")


def fmt_bpm(val):
    v = float(val)
    return str(int(round(v))) if abs(v - round(v)) < 0.005 else f"{v:.2f}"


def _export_safely(label, func, *args, **kwargs):
    """匯出失敗只印警告，不讓單一格式的問題中斷整個流程。"""
    try:
        func(*args, **kwargs)
    except Exception as exc:
        print(f"[警告] {label} 匯出略過：{exc}")


def build_cover_pack_zip(paths, song_title, export_formats=None):
    """
    打包素材包 ZIP（按需產生，避免不下載 ZIP 時也佔用硬碟空間）。
    .dawproject 已內嵌三軌 WAV，另外提供獨立下載，不重複塞進 ZIP 讓體積翻倍。
    """
    fmt_set = set(export_formats if export_formats is not None else DEFAULT_EXPORT_FORMATS)
    song_dir = paths.song_dir
    info_txt_path = os.path.join(song_dir, "06_Song_Info.txt")
    rpp_path = os.path.join(song_dir, f"{song_title}.rpp")
    musicxml_path = os.path.join(song_dir, "07_Score_Melody.musicxml")
    ustx_path = os.path.join(song_dir, f"{song_title}.ustx")
    svp_path = os.path.join(song_dir, f"{song_title}.svp")
    vsqx_path = os.path.join(song_dir, f"{song_title}.vsqx")
    zip_path = os.path.join(song_dir, f"{song_title}_CoverPack.zip")

    pack_files = [
        paths.out_inst, paths.out_main, paths.out_backing,
        paths.main_mid, paths.backing_mid, info_txt_path,
    ]
    for fmt, path in (
        ("rpp", rpp_path),
        ("musicxml", musicxml_path),
        ("ustx", ustx_path),
        ("svp", svp_path),
        ("vsqx", vsqx_path),
    ):
        if fmt in fmt_set:
            pack_files.append(path)
    with zipfile.ZipFile(zip_path, "w") as zf:
        for f_path in pack_files:
            if os.path.exists(f_path):
                zf.write(f_path, arcname=os.path.basename(f_path))
    return zip_path


def write_exports_and_info(
    paths,
    song_title,
    bpm,
    bpm_source,
    bpm_hint,
    key_info,
    pad_sec,
    mode_badge="",
    overlap_warnings=None,
    export_formats=None,
    backing_voices_used=None,
    key_modulations=None,
    f0_curve=None,
    synth_language="ja",
):
    """產生各格式匯出檔與 06_Song_Info.txt，回傳 (介面摘要 Markdown, dawproject 路徑或 None)。"""
    fmt_set = set(export_formats if export_formats is not None else DEFAULT_EXPORT_FORMATS)
    song_dir = paths.song_dir
    info_txt_path = os.path.join(song_dir, "06_Song_Info.txt")
    dawproject_path = os.path.join(song_dir, f"{song_title}.dawproject")
    rpp_path = os.path.join(song_dir, f"{song_title}.rpp")
    musicxml_path = os.path.join(song_dir, "07_Score_Melody.musicxml")
    ustx_path = os.path.join(song_dir, f"{song_title}.ustx")
    svp_path = os.path.join(song_dir, f"{song_title}.svp")
    vsqx_path = os.path.join(song_dir, f"{song_title}.vsqx")

    bpm_note = bpm_source + (tr("punct.list_separator") + bpm_hint if bpm_hint else "")
    bpm_text = fmt_bpm(bpm) + tr("punct.parenthesized", value=bpm_note)
    pad_text = tr("pad.seconds", sec=f"{pad_sec:.3f}") if pad_sec > 0 else tr("pad.none")

    audio_tracks = [
        ("01_Instrumental", paths.out_inst, "#3B82F6"),
        ("02_Main_Vocal", paths.out_main, "#F97316"),
        ("03_Backing_Vocal", paths.out_backing, "#10B981"),
    ]
    midi_tracks = [
        ("04_Main_Vocal", paths.main_mid, "#FB923C"),
        ("05_Backing_Vocal", paths.backing_mid, "#34D399"),
    ]
    if "dawproject" in fmt_set:
        _export_safely("DAWproject", generate_dawproject, song_title, dawproject_path, audio_tracks, midi_tracks, bpm)
    if "rpp" in fmt_set:
        _export_safely("REAPER (.rpp)", export_reaper_rpp, song_title, rpp_path, audio_tracks, midi_tracks, bpm)
    if "musicxml" in fmt_set:
        _export_safely("MusicXML", export_musicxml, song_title, musicxml_path, paths.main_mid, bpm, key_info)
    if "ustx" in fmt_set:
        _export_safely("OpenUtau (.ustx)", export_ustx, song_title, ustx_path, paths.main_mid, paths.backing_mid, bpm, f0_curve)
    if "svp" in fmt_set:
        _export_safely("Synthesizer V (.svp)", export_svp, song_title, svp_path, paths.main_mid, paths.backing_mid, bpm, f0_curve, None, synth_language)
    if "vsqx" in fmt_set:
        _export_safely("Vocaloid (.vsqx)", export_vsqx, song_title, vsqx_path, paths.main_mid, bpm, f0_curve)

    with open(info_txt_path, "w", encoding="utf-8") as f:
        f.write(tr("info.title", value=song_title) + "\n")
        f.write(f"BPM: {bpm_text}\n")
        f.write(tr("info.key", value=key_info.label) + "\n")
        if key_modulations:
            f.write(tr("info.key_modulations", value=", ".join(key_modulations)) + "\n")
        f.write(tr("info.time_signature") + "\n")
        f.write(tr("info.lead_in", value=pad_text) + "\n")
        f.write(tr("info.lead_in_note_1") + "\n")
        f.write(tr("info.lead_in_note_2") + "\n")
        if backing_voices_used is not None:
            f.write(tr("info.harmony_parts", count=backing_voices_used) + "\n")
        if overlap_warnings:
            f.write(tr("info.harmony_bleed", value=", ".join(overlap_warnings)) + "\n")
        for fmt, path, label in (
            ("dawproject", dawproject_path, "info.file.dawproject"),
            ("rpp", rpp_path, "info.file.rpp"),
            ("musicxml", musicxml_path, "info.file.musicxml"),
            ("ustx", ustx_path, "info.file.ustx"),
            ("svp", svp_path, "info.file.svp"),
            ("vsqx", vsqx_path, "info.file.vsqx"),
        ):
            if fmt in fmt_set and os.path.exists(path):
                f.write(f"{tr(label)}: {os.path.basename(path)}\n")

    lines = [
        "### " + song_title + tr("punct.parenthesized", value=mode_badge or tr("badge.done")),
        tr("summary.key", value=key_info.label),
        tr("summary.bpm", value=bpm_text),
        tr("summary.lead_in", value=pad_text),
    ]
    if key_modulations:
        lines.append(tr("summary.key_modulations", value=", ".join(key_modulations)))
    if backing_voices_used is not None:
        lines.append(tr("summary.harmony_parts", count=backing_voices_used) if backing_voices_used > 0 else tr("summary.harmony_none"))
    if overlap_warnings:
        lines.append(tr("summary.harmony_bleed", value=", ".join(overlap_warnings)))
    exported_daw = dawproject_path if ("dawproject" in fmt_set and os.path.exists(dawproject_path)) else None
    return "\n".join(lines), exported_daw


def write_info_and_pack_zip(paths, song_title, *args, export_formats=None, **kwargs):
    """同時產出匯出檔與素材包 ZIP，回傳 (介面摘要 Markdown, zip 路徑)。參數同 write_exports_and_info。"""
    summary_md, _ = write_exports_and_info(paths, song_title, *args, export_formats=export_formats, **kwargs)
    zip_path = build_cover_pack_zip(paths, song_title, export_formats=export_formats)
    return summary_md, zip_path
