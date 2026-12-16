"""
結果整理：速度決定、各格式匯出、06_Song_Info.txt、素材包 ZIP 與介面上的結果摘要。
"""
import os
import zipfile

from config import DEFAULT_EXPORT_FORMATS
from dawproject_export import generate_dawproject
from lyrics_harmony import generate_harmony_guide_html
from musicxml_export import export_musicxml
from reaper_export import export_reaper_rpp


def resolve_midi_tempo(detected_bpm, manual_bpm=0):
    """手動輸入的 BPM（>= 20）優先，否則用偵測值。回傳 (BPM, 來源說明)。"""
    try:
        manual = float(manual_bpm or 0)
    except (TypeError, ValueError):
        manual = 0.0
    if manual >= 20.0:
        return round(manual, 2), "手動指定"
    if detected_bpm and float(detected_bpm) > 0:
        return round(float(detected_bpm), 2), "自動偵測"
    return 120.0, "預設值"


def fmt_bpm(val):
    v = float(val)
    return str(int(round(v))) if abs(v - round(v)) < 0.005 else f"{v:.2f}"


def _export_safely(label, func, *args, **kwargs):
    """匯出失敗只印警告，不讓單一格式的問題中斷整個流程。"""
    try:
        func(*args, **kwargs)
    except Exception as exc:
        print(f"[警告] {label} 匯出略過：{exc}")


def write_info_and_pack_zip(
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
):
    """產生所有匯出檔與 ZIP，回傳 (介面摘要 Markdown, zip 路徑)。"""
    fmt_set = set(export_formats if export_formats is not None else DEFAULT_EXPORT_FORMATS)
    song_dir = paths.song_dir
    info_txt_path = os.path.join(song_dir, "06_Song_Info.txt")
    guide_html_path = os.path.join(song_dir, "06_Harmony_Guide.html")
    dawproject_path = os.path.join(song_dir, f"{song_title}.dawproject")
    rpp_path = os.path.join(song_dir, f"{song_title}.rpp")
    musicxml_path = os.path.join(song_dir, "07_Score_Melody.musicxml")

    bpm_text = f"{fmt_bpm(bpm)}（{bpm_source}" + (f"，{bpm_hint}）" if bpm_hint else "）")
    pad_text = f"{pad_sec:.3f} 秒" if pad_sec > 0 else "無（第一拍原本就在格線上）"

    guide_ok = False
    try:
        guide_ok = generate_harmony_guide_html(
            song_title=song_title,
            out_html_path=guide_html_path,
            main_mid_path=paths.main_mid,
            backing_mid_path=paths.backing_mid,
            backing_wav_path=paths.out_backing,
            bpm_display=fmt_bpm(bpm),
            key_str=key_info.label,
            overlap_warnings=overlap_warnings,
            time_offset_sec=pad_sec,
        )
    except Exception as exc:
        print(f"[警告] 歌詞與和聲導覽 HTML 生成略過：{exc}")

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

    with open(info_txt_path, "w", encoding="utf-8") as f:
        f.write(f"曲名：{song_title}\n")
        f.write(f"BPM：{bpm_text}\n")
        f.write(f"調性：{key_info.label}\n")
        f.write("拍號：4/4（固定）\n")
        f.write(f"前置對齊空白：{pad_text}\n")
        f.write("  所有 WAV 與 MIDI 最前面都補了同樣長度的靜音，讓第一小節對齊 DAW 格線；\n")
        f.write("  全部從 0 秒開始擺放即可對齊。\n")
        if backing_voices_used is not None:
            f.write(f"和聲聲部：{backing_voices_used} 軌\n")
        if overlap_warnings:
            f.write(f"疑似混入和聲區段（建議確認）：{', '.join(overlap_warnings)}\n")
        if guide_ok:
            f.write("歌詞與逐句擺位／和聲圖表：請開啟同資料夾 06_Harmony_Guide.html\n")
        for fmt, path, label in (
            ("dawproject", dawproject_path, "DAW 一鍵開案檔"),
            ("rpp", rpp_path, "REAPER 專案檔"),
            ("musicxml", musicxml_path, "MusicXML 樂譜檔"),
        ):
            if fmt in fmt_set and os.path.exists(path):
                f.write(f"{label}：{os.path.basename(path)}\n")

    zip_path = os.path.join(song_dir, f"{song_title}_CoverPack.zip")
    pack_files = [
        paths.out_inst, paths.out_main, paths.out_backing,
        paths.main_mid, paths.backing_mid, info_txt_path, guide_html_path,
    ]
    for fmt, path in (("dawproject", dawproject_path), ("rpp", rpp_path), ("musicxml", musicxml_path)):
        if fmt in fmt_set:
            pack_files.append(path)
    with zipfile.ZipFile(zip_path, "w") as zf:
        for f_path in pack_files:
            if os.path.exists(f_path):
                zf.write(f_path, arcname=os.path.basename(f_path))

    lines = [
        f"### {song_title}（{mode_badge or '完成'}）",
        f"- **調性**：{key_info.label}",
        f"- **BPM**：{bpm_text}，固定 4/4 拍",
        f"- **前置對齊空白**：{pad_text}",
    ]
    if backing_voices_used is not None:
        lines.append(f"- **和聲聲部**：{backing_voices_used} 軌" if backing_voices_used > 0 else "- **和聲聲部**：無（0 軌）")
    if overlap_warnings:
        lines.append(f"- **疑似和聲混入主唱**：{', '.join(overlap_warnings)}")
    return "\n".join(lines), zip_path
