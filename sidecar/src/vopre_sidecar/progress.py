"""進度回報：流程只送「進度 + 階段代碼」，顯示文字（含輪播的趣味文案）由前端負責。

階段代碼依序為：
probe_source, prepare_audio, sep_vocals, sep_karaoke, dereverb, beat_grid,
analyze_key, pad_stems, main_midi, backing_midi, pack_zip
"""

STAGES = (
    "probe_source",
    "prepare_audio",
    "sep_vocals",
    "sep_karaoke",
    "dereverb",
    "beat_grid",
    "analyze_key",
    "pad_stems",
    "main_midi",
    "backing_midi",
    "pack_zip",
)


def report_stage(progress, value, stage_key):
    """progress 是 callable(fraction, stage) 或 None。"""
    if progress is not None:
        progress(value, stage_key)
