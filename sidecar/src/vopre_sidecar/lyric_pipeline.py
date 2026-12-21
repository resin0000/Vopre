"""
輕量級 ONNX 歌詞自動辨識與強制對齊管線（選配功能，預設關閉）。

使用 Vocal2Midi 輕量 ONNX 生態（Apache-2.0）：
- 中文：PinyinASR (ONNX) + TiFA (ONNX)
- 日文：RomajiASR (ONNX) + kashi-g2p (ONNX, 漢字參考歌詞時使用) + TiFA (ONNX)
完全不需下載 Qwen3-ASR 1.7B 或 llama.cpp。
"""
import os
import shutil
import tempfile
import threading
import zipfile

import librosa
import numpy as np
import soundfile as sf

from .lyric_mapping import (
    LyricOptions,
    MappingStats,
    build_lyric_units,
    map_lyrics_to_notes,
)
from .vocal_postproc import VocalNote

TIFA_DIRNAME = "tifa-1.0-onnx"
PINYIN_ASR_DIRNAME = "pinyinASR"
ROMAJI_ASR_DIRNAME = "romajiASR"
KASHI_G2P_DIRNAME = "kashi-g2p-onnx"

_LYRIC_ZIPS = {
    "lyric:tifa": (TIFA_DIRNAME, "TIFA-1.0.zip"),
    "lyric:pinyin_asr": (PINYIN_ASR_DIRNAME, "pinyinASR.zip"),
    "lyric:romaji_asr": (ROMAJI_ASR_DIRNAME, "romajiASR.zip"),
}

_CACHE_LOCK = threading.Lock()
_ASR_CACHE = {}


def _dir_ready(model_dir: str, item_id: str) -> bool:
    if item_id == "lyric:tifa":
        d = os.path.join(model_dir, TIFA_DIRNAME)
        return all(
            os.path.isfile(os.path.join(d, fn))
            for fn in ("config.json", "vocabulary.json", "spectrogram.onnx", "prepare.onnx", "score.onnx", "select.onnx", "model.onnx")
        )
    if item_id == "lyric:pinyin_asr":
        d = os.path.join(model_dir, PINYIN_ASR_DIRNAME)
        has_onnx = any(os.path.isfile(os.path.join(d, fn)) for fn in ("model_fp16_dynb.onnx", "model_fp16.onnx", "model.onnx"))
        has_vocab = any(os.path.isfile(os.path.join(d, fn)) for fn in ("pinyin_vocab.json", "phoneme_vocab.json"))
        return has_onnx and has_vocab
    if item_id == "lyric:romaji_asr":
        d = os.path.join(model_dir, ROMAJI_ASR_DIRNAME)
        return os.path.isfile(os.path.join(d, "model.onnx")) and os.path.isfile(os.path.join(d, "phoneme_vocab.json"))
    if item_id == "lyric:kashi_g2p":
        d = os.path.join(model_dir, KASHI_G2P_DIRNAME)
        return os.path.isfile(os.path.join(d, "model.onnx")) and os.path.isfile(os.path.join(d, "lexicon.txz"))
    return False


def is_lyric_item_installed(model_dir: str, item_id: str) -> bool:
    """檢查單一歌詞模型是否就緒（已解壓資料夾或已下載 zip 檔皆算）。"""
    if _dir_ready(model_dir, item_id):
        return True
    if item_id in _LYRIC_ZIPS:
        _, zip_name = _LYRIC_ZIPS[item_id]
        return os.path.isfile(os.path.join(model_dir, zip_name))
    return False


def _safe_member_path(extract_dir: str, member: str) -> str | None:
    """壓縮檔成員要寫到的位置；資料夾、或會跑出 extract_dir 的名稱（..、\\、磁碟代號、絕對路徑）回傳 None。"""
    parts = member.replace("\\", "/").split("/")
    if member.endswith(("/", "\\")) or any(p in ("", ".", "..") or ":" in p for p in parts):
        return None
    root = os.path.realpath(extract_dir)
    dst = os.path.realpath(os.path.join(root, *parts))
    if os.path.commonpath([root, dst]) != root:
        return None
    return dst


def _ensure_unpacked(model_dir: str, item_id: str) -> None:
    if _dir_ready(model_dir, item_id) or item_id not in _LYRIC_ZIPS:
        return
    dirname, zip_name = _LYRIC_ZIPS[item_id]
    zip_path = os.path.join(model_dir, zip_name)
    if not os.path.isfile(zip_path):
        return
    target = os.path.join(model_dir, dirname)
    tmp_dir = tempfile.mkdtemp(prefix="vopre_unpack_", dir=model_dir)
    try:
        extract_dir = os.path.join(tmp_dir, "extracted")
        os.makedirs(extract_dir, exist_ok=True)
        with zipfile.ZipFile(zip_path) as zf:
            for member in zf.namelist():
                dst = _safe_member_path(extract_dir, member)
                if dst is None:
                    continue
                os.makedirs(os.path.dirname(dst), exist_ok=True)
                with zf.open(member) as src, open(dst, "wb") as out:
                    shutil.copyfileobj(src, out)

        if item_id == "lyric:tifa":
            onnx_req = ("config.json", "vocabulary.json", "spectrogram.onnx", "prepare.onnx", "score.onnx", "select.onnx", "model.onnx")
            pt_req = ("config.yaml", "vocabulary.json", "model.pt")
            found_onnx = next((d for d, _, fs in os.walk(extract_dir) if all(f in fs for f in onnx_req)), None)
            if found_onnx:
                shutil.rmtree(target, ignore_errors=True)
                shutil.move(found_onnx, target)
                return
            found_pt = next((d for d, _, fs in os.walk(extract_dir) if all(f in fs for f in pt_req)), None)
            if found_pt:
                from .lyric_vendor.TiFA.torch_export import export_tifa_pt_to_onnx

                onnx_dir = os.path.join(tmp_dir, "onnx_bundle")
                export_tifa_pt_to_onnx(found_pt, onnx_dir)
                shutil.rmtree(target, ignore_errors=True)
                shutil.move(onnx_dir, target)
                return

        # PinyinASR / RomajiASR: find the folder holding model*.onnx
        found = next((d for d, _, fs in os.walk(extract_dir) if any(f.endswith(".onnx") for f in fs)), None)
        if found:
            shutil.rmtree(target, ignore_errors=True)
            shutil.move(found, target)
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)


def is_lyric_models_installed(model_dir: str, language: str) -> bool:
    """檢查指定語言的輕量 ONNX 歌詞模型是否皆已就緒（必要時自動解壓已下載的 zip）。"""
    lang = str(language or "ja").strip().lower()
    needed = ["lyric:tifa", "lyric:pinyin_asr"] if lang == "zh" else ["lyric:tifa", "lyric:romaji_asr", "lyric:kashi_g2p"]
    for item_id in needed:
        _ensure_unpacked(model_dir, item_id)
    return all(_dir_ready(model_dir, item_id) for item_id in needed)


def _get_tifa_model(model_dir: str, use_gpu: bool):
    from .lyric_vendor.TiFA.runtime import load_tifa_model

    dev = "dml" if use_gpu else "cpu"
    tifa_dir = os.path.join(model_dir, TIFA_DIRNAME)
    return load_tifa_model(tifa_dir, device=dev, use_cache=True)


def _get_asr(model_dir: str, dirname: str, use_gpu: bool):
    """The CTC ASR for one bundle (pinyin or romaji), cached per directory and device."""
    from .lyric_vendor.ctc_asr import CtcAsrOnnxModel

    dev = "dml" if use_gpu else "cpu"
    asr_dir = os.path.join(model_dir, dirname)
    key = (os.path.realpath(asr_dir), dev)
    with _CACHE_LOCK:
        if key not in _ASR_CACHE:
            _ASR_CACHE[key] = CtcAsrOnnxModel.from_model_path(asr_dir, device=dev)
        return _ASR_CACHE[key]


def _chunk_notes_by_phrase(notes: list[VocalNote], max_phrase_sec: float = 12.0, gap_sec: float = 0.45):
    """依休止空隙將音符分成數個樂句區間 [(start_sec, end_sec, [VocalNote, ...])]。"""
    if not notes:
        return []
    ordered = sorted(notes, key=lambda n: n.start)
    groups = [[ordered[0]]]
    for n in ordered[1:]:
        prev = groups[-1]
        span = n.end - prev[0].start
        rest = n.start - prev[-1].end
        if rest >= gap_sec or (span >= max_phrase_sec and rest >= 0.08):
            groups.append([n])
        else:
            groups[-1].append(n)

    chunks = []
    for g in groups:
        cs = max(0.0, g[0].start - 0.10)
        ce = g[-1].end + 0.10
        chunks.append((cs, ce, g))
    return chunks


def _phoneme_tokens_to_romaji_moras(tokens):
    vowel_map = {"a": "a", "i": "i", "u": "u", "e": "e", "o": "o", "I": "i", "U": "u"}
    special_join = {
        ("sh", "a"): "sha", ("sh", "i"): "shi", ("sh", "u"): "shu", ("sh", "e"): "she", ("sh", "o"): "sho",
        ("ch", "a"): "cha", ("ch", "i"): "chi", ("ch", "u"): "chu", ("ch", "e"): "che", ("ch", "o"): "cho",
        ("j", "a"): "ja", ("j", "i"): "ji", ("j", "u"): "ju", ("j", "e"): "je", ("j", "o"): "jo",
        ("ts", "u"): "tsu",
        ("k", "i"): "ki", ("g", "i"): "gi", ("s", "i"): "shi", ("z", "i"): "ji",
        ("t", "i"): "ti", ("d", "i"): "di", ("n", "i"): "ni", ("h", "i"): "hi",
        ("b", "i"): "bi", ("p", "i"): "pi", ("m", "i"): "mi", ("r", "i"): "ri", ("f", "u"): "fu",
        ("ky", "i"): "ki", ("gy", "i"): "gi", ("ny", "i"): "ni", ("hy", "i"): "hi",
        ("my", "i"): "mi", ("ry", "i"): "ri", ("by", "i"): "bi", ("py", "i"): "pi",
        ("ty", "i"): "chi", ("ty", "u"): "chu", ("ty", "o"): "cho",
        ("dy", "i"): "ji", ("dy", "u"): "ju", ("dy", "o"): "jo",
    }
    consonants = {
        "b", "by", "ch", "d", "dy", "f", "fy", "g", "gw", "gy", "h", "hy", "j", "k", "kw", "ky",
        "m", "my", "n", "ny", "p", "py", "r", "ry", "s", "sh", "t", "ts", "ty", "v", "w", "y", "z",
    }
    out = []
    i = 0
    while i < len(tokens):
        t = str(tokens[i] or "").strip()
        low = t.lower()
        if not t or low in {"<blank>", "pad", "<unk>", "unk", "sil", "sp", "pau", "br", "ap", "ep"}:
            i += 1
            continue
        if t == "N":
            out.append("n")
            i += 1
            continue
        if t == "cl":
            out.append("cl")
            i += 1
            continue
        if t in vowel_map:
            out.append(vowel_map[t])
            i += 1
            continue
        if i + 1 < len(tokens) and tokens[i + 1] in vowel_map and t in consonants:
            v = vowel_map[tokens[i + 1]]
            out.append(special_join.get((t, v), f"{t}{v}"))
            i += 2
            continue
        out.append(low)
        i += 1
    return out


def align_and_map_lyrics(
    dry_main_wav: str,
    notes: list[VocalNote],
    options: LyricOptions,
    model_dir: str,
    use_gpu: bool = True,
) -> tuple[list[VocalNote], list[str]]:
    """
    可選式歌詞辨識 + TiFA 強制對齊 + GAME-first 單調 DP 貼詞切分。
    - options.enabled == False 時零開銷直接原樣返回。
    - 缺模型或單句對齊失敗時保留原音符（不推移後續歌詞），並於 warnings 回傳說明。
    """
    if not options or not options.enabled or not notes:
        return [VocalNote(n.start, n.end, n.pitch, n.velocity, n.lyric) for n in notes], []

    lang = str(options.language or "ja").strip().lower()
    if lang not in ("zh", "ja"):
        lang = "ja"
    out_mode = options.resolved_output_mode()

    if not is_lyric_models_installed(model_dir, lang):
        return (
            [VocalNote(n.start, n.end, n.pitch, n.velocity, n.lyric) for n in notes],
            [("lyrics.warn.missing_models", {"lang": lang})],
        )

    warnings: list = []  # (訊息鍵, 參數)，匯出時依各語言翻譯
    chunks = _chunk_notes_by_phrase(notes)
    if not chunks:
        return [VocalNote(n.start, n.end, n.pitch, n.velocity, n.lyric) for n in notes], warnings

    y16, _ = librosa.load(dry_main_wav, sr=16000, mono=True)
    y16 = y16.astype(np.float32, copy=False)
    tmp_dir = tempfile.mkdtemp(prefix="vopre_lyric_")
    try:
        chunk_wavs = []
        for idx, (cs, ce, _cnotes) in enumerate(chunks):
            s_i = max(0, int(round(cs * 16000)))
            e_i = min(len(y16), max(s_i + 160, int(round(ce * 16000))))
            wav_p = os.path.join(tmp_dir, f"chunk_{idx}.wav")
            sf.write(wav_p, y16[s_i:e_i], 16000, subtype="PCM_16")
            chunk_wavs.append(wav_p)

        # 1. ASR + 參考歌詞對齊（參考歌詞保留使用者原本的字，繁體不會被轉成簡體）
        kashi_dir = os.path.join(model_dir, KASHI_G2P_DIRNAME)
        reference = None
        if options.reference_lyrics and options.reference_lyrics.strip():
            from .lyric_reference import build_reference

            reference = build_reference(options.reference_lyrics, lang, kashi_model_dir=kashi_dir)
            if not reference.phonetic:
                reference = None
                warnings.append(("lyrics.warn.no_syllables", {}))

        from .lyric_reference import match_asr
        from .lyric_vendor.ja_lyric_g2p import KATA_TO_ROMAJI, JaG2p
        romaji_to_kana = {rom.lower(): JaG2p._katakana_to_hiragana(kat) for kat, rom in KATA_TO_ROMAJI.items()}
        romaji_to_kana.setdefault("n", "ん")

        asr_results = (
            _get_asr(
                model_dir, PINYIN_ASR_DIRNAME if lang == "zh" else ROMAJI_ASR_DIRNAME, use_gpu
            ).transcribe(chunk_wavs, batch_size=4)
        )

        chunk_display_tokens: dict[str, list[str]] = {}
        for idx, res in enumerate(asr_results):
            stem = f"chunk_{idx}"
            raw_tokens = res.get("phonemes") if isinstance(res, dict) else None
            if raw_tokens is None:
                raw_text = res.get("text", "") if isinstance(res, dict) else str(res)
                raw_tokens = raw_text.split()

            if lang == "zh":
                asr_syls = [
                    str(t).strip().lower()
                    for t in raw_tokens
                    if str(t).strip() and str(t).strip().lower() not in {"<blank>", "pad", "<unk>", "unk", "sil", "sp", "pau", "ap", "ep"}
                ]
                txt_for_fa = " ".join(asr_syls)
                disp = list(asr_syls)
                match = match_asr(asr_syls, reference) if reference else None
                if match:
                    if out_mode == "hanzi":
                        txt_for_fa = " ".join(match.display)
                        disp = list(match.display)
                    else:
                        txt_for_fa = " ".join(match.phonetic)
                        disp = list(match.phonetic)
            else:
                moras = _phoneme_tokens_to_romaji_moras(raw_tokens)
                txt_for_fa = " ".join(moras)
                disp = [romaji_to_kana.get(m, m) for m in moras] if out_mode == "kana" else list(moras)
                match = match_asr(moras, reference) if reference else None
                if match:
                    txt_for_fa = " ".join(match.phonetic)
                    disp = list(match.display) if out_mode == "kana" else list(match.phonetic)

            chunk_display_tokens[stem] = disp
            with open(os.path.join(tmp_dir, f"{stem}.txt"), "w", encoding="utf-8") as f:
                f.write(txt_for_fa)

        # 2. TiFA 強制對齊
        from .lyric_vendor.TiFA.aligner import run_tifa_fa

        tifa_model = _get_tifa_model(model_dir, use_gpu)
        pred_dict, tifa_display = run_tifa_fa(
            tifa_model,
            tmp_dir,
            language=lang,
            japanese_g2p_engine="kashi-g2p-onnx",
            kashi_g2p_model_dir=kashi_dir,
        )

        # 3. GAME-first 單調 DP 貼詞 + 同音連唱切分
        mapped_all: list[VocalNote] = []
        stats = MappingStats()
        for idx, (cs, _ce, cnotes) in enumerate(chunks):
            stem = f"chunk_{idx}"
            if stem not in pred_dict:
                mapped_all.extend(VocalNote(n.start, n.end, n.pitch, n.velocity, "") for n in cnotes)
                warnings.append(("lyrics.warn.phrase_unaligned", {"n": idx + 1}))
                continue
            word_list = pred_dict[stem][2]
            disp = chunk_display_tokens.get(stem, [])
            if lang == "ja" and tifa_display.get(stem) and not reference:
                pairs = tifa_display[stem]
                disp = [kana or rom for rom, kana in pairs] if out_mode == "kana" else [rom for rom, _ in pairs]
            units = build_lyric_units(word_list, disp, language=lang, offset=cs)
            mapped_all.extend(map_lyrics_to_notes(cnotes, units, stats=stats))

        if stats.dropped:
            warnings.append(("lyrics.warn.dropped_syllables", {"count": len(stats.dropped)}))
        return mapped_all, warnings
    except Exception as exc:
        return (
            [VocalNote(n.start, n.end, n.pitch, n.velocity, n.lyric) for n in notes],
            [("lyrics.warn.failed", {"error": str(exc)})],
        )
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)
