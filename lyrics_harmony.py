"""
歌詞線上搜尋、逐音程真實 L/R 擺位偵測與和聲導覽 HTML (06_Harmony_Guide.html) 產生模組：
1. 依曲名清理關鍵字並透過 syncedlyrics 搜尋時間軸同步歌詞 (LRC)，附曲長防呆驗證
2. 針對 05_Backing_Vocal.mid 每顆和聲音符，在立體聲 03_Backing_Vocal.wav 對應頻帶內
   計算左/右聲道能量與同相相關係數，分辨單側偏擺、置中或左右雙軌展開 (兩側皆標)
3. 輸出錄音＆混音兩用的獨立 HTML 導覽頁（設計 1 歌譜時間軸＋L–C–R 圓點節點軌）
"""
import html as _html
import os
import re

import librosa
import numpy as np
import pretty_midi
import soundfile as sf


_CREDIT_PAT = re.compile(
    r"^(作[词詞曲]|编曲|編曲|混音|母帶|錄音|監製|製作|演唱|歌|Lyrics?|Music|Composer|Arranger|Mix|Vocal)\s*[:：]",
    re.IGNORECASE,
)
_LRC_PAT = re.compile(r"\[(\d+):(\d+)(?:[:.](\d+))?\](.*)")


def _build_search_queries(song_title):
    base = re.sub(r"\([^)]*\)|\[[^\]]*\]|【[^】]*】", " ", str(song_title or ""))
    cleaned = re.sub(
        r"\b(official|music\s*video|mv|cover|arrange|ver\.?|feat\.?|ft\.?|full)\b.*$",
        "",
        base,
        flags=re.IGNORECASE,
    )
    cleaned = re.sub(r"[_\u3000/|]+", " ", cleaned)
    cleaned = re.sub(r"\s+", " ", cleaned).strip(" -")

    queries = []
    if cleaned:
        queries.append(cleaned)
    if " - " in cleaned:
        parts = [p.strip() for p in cleaned.split(" - ") if p.strip()]
        if len(parts) >= 2:
            queries.append(parts[-1])
            queries.append(" ".join(parts))

    seen = set()
    uniq = []
    for q in queries:
        k = q.lower()
        if k and k not in seen:
            seen.add(k)
            uniq.append(q)
    return uniq


def _parse_lrc_lines(lrc_text, song_dur):
    rows = []
    for raw in lrc_text.splitlines():
        m = _LRC_PAT.match(raw.strip())
        if not m:
            continue
        mins = int(m.group(1))
        secs = int(m.group(2))
        frac_str = m.group(3)
        frac = float("0." + frac_str) if frac_str else 0.0
        t = mins * 60.0 + secs + frac
        txt = m.group(4).strip()
        if not txt or _CREDIT_PAT.match(txt):
            continue
        rows.append([t, None, txt])

    if not rows:
        return []

    rows.sort(key=lambda x: x[0])
    max_t = rows[-1][0]
    if song_dur > 20.0 and (max_t > song_dur + 18.0 or max_t < min(12.0, song_dur * 0.2)):
        return []

    for i in range(len(rows)):
        end_t = rows[i + 1][0] if i + 1 < len(rows) else song_dur
        rows[i][1] = min(song_dur, max(rows[i][0] + 0.1, end_t))
    return rows


def search_song_lyrics(song_title, song_dur):
    try:
        import syncedlyrics
    except ImportError:
        return "none", [], ""

    queries = _build_search_queries(song_title)
    if not queries:
        return "none", [], ""

    plain_candidate = None
    plain_query = ""

    for q in queries:
        try:
            lrc = syncedlyrics.search(q, synced_only=True)
            if lrc:
                parsed = _parse_lrc_lines(lrc, song_dur)
                if parsed:
                    return "synced", parsed, q
        except Exception:
            pass

        try:
            lrc_any = syncedlyrics.search(q)
            if lrc_any:
                parsed = _parse_lrc_lines(lrc_any, song_dur)
                if parsed:
                    return "synced", parsed, q
                if plain_candidate is None and len(q.split()) >= 2:
                    raw_lines = [
                        ln.strip() for ln in lrc_any.splitlines()
                        if ln.strip() and not _LRC_PAT.match(ln.strip()) and not _CREDIT_PAT.match(ln.strip())
                    ]
                    if len(raw_lines) >= 6:
                        plain_candidate = raw_lines
                        plain_query = q
        except Exception:
            pass

    if plain_candidate:
        return "plain", plain_candidate, plain_query
    return "none", [], ""


def _fmt_mmss(sec):
    total = max(0, int(round(sec)))
    return f"{total // 60}:{total % 60:02d}"


def _parse_mmss_range(range_str):
    parts = re.split(r"[–-]", str(range_str))
    if len(parts) != 2:
        return None
    def _to_sec(s):
        m = re.match(r"^\s*(\d+):(\d+)\s*$", s)
        return int(m.group(1)) * 60 + int(m.group(2)) if m else None
    s0, s1 = _to_sec(parts[0]), _to_sec(parts[1])
    return (s0, s1) if (s0 is not None and s1 is not None) else None


def _measure_note_band_lr(yb, sr, start_t, end_t, midi_pitch):
    """
    在立體聲 03_Backing_Vocal.wav 中量測指定音符頻率（基頻 + 第二泛音）的
    (pan [-1..+1], lr_corr [-1..+1])，用於分辨單側擺位、置中與左右雙軌展開。
    """
    if yb.ndim < 2 or yb.shape[1] < 2:
        return 0.0, 1.0
    s_i = max(0, int(start_t * sr))
    e_i = min(len(yb), int(end_t * sr))
    seg = yb[s_i:e_i]
    if len(seg) < 256:
        return 0.0, 1.0

    # 取最多 0.5 秒中段避免過長 FFT，並加漢恩窗
    if len(seg) > int(0.5 * sr):
        mid = len(seg) // 2
        half = int(0.25 * sr)
        seg = seg[mid - half:mid + half]
    win = np.hanning(len(seg))
    l_spec = np.fft.rfft(seg[:, 0] * win)
    r_spec = np.fft.rfft(seg[:, 1] * win)
    freqs = np.fft.rfftfreq(len(seg), d=1.0 / sr)

    f0 = float(librosa.midi_to_hz(midi_pitch))
    mask = ((freqs >= f0 * 0.93) & (freqs <= f0 * 1.07)) | (
        (freqs >= f0 * 1.88) & (freqs <= f0 * 2.12)
    )
    if not np.any(mask):
        return 0.0, 1.0

    ls = l_spec[mask]
    rs = r_spec[mask]
    e_l = float(np.sum(np.abs(ls) ** 2))
    e_r = float(np.sum(np.abs(rs) ** 2))
    if e_l + e_r <= 1e-12:
        return 0.0, 1.0

    pan = (e_r - e_l) / (e_r + e_l)
    coh = float(np.real(np.sum(ls * np.conj(rs))) / (np.sqrt(e_l * e_r) + 1e-12))
    return float(np.clip(pan, -1.0, 1.0)), float(np.clip(coh, -1.0, 1.0))


def _diff_to_register(diff):
    """將半音差簡化為對錄音與混音最實用的相對音域：高 / 同 / 低。"""
    if diff >= 2:
        return "高", "c-hi3"
    if diff <= -2:
        return "低", "c-lo3"
    return "同", "c-uni"


def _compute_window_nodes(t0, t1, yb, sr, main_notes, backing_voices):
    """
    回傳該時間窗內各相對音域（高 / 同 / 低 / 和）的真實左右擺位節點清單：
    [(pos_0_to_1, label_str, css_class, is_wide), ...]
    """
    # 依音域分類收集 [(pan, coh, dur), ...]
    by_reg = {}
    solo_items = []

    for b_notes in backing_voices:
        for bn in b_notes:
            if bn.end <= t0 or bn.start >= t1:
                continue
            ov_win = min(bn.end, t1) - max(bn.start, t0)
            if ov_win < 0.08:
                continue

            matched_any = False
            for mn in main_notes:
                ov = min(bn.end, mn.end, t1) - max(bn.start, mn.start, t0)
                if ov >= 0.06:
                    matched_any = True
                    diff = int(bn.pitch - mn.pitch)
                    if -24 <= diff <= 24:
                        reg_key = _diff_to_register(diff)
                        pan, coh = _measure_note_band_lr(
                            yb, sr, max(t0, bn.start, mn.start), min(t1, bn.end, mn.end), bn.pitch
                        )
                        by_reg.setdefault(reg_key, []).append((pan, coh, ov))

            if not matched_any:
                pan, coh = _measure_note_band_lr(yb, sr, max(t0, bn.start), min(t1, bn.end), bn.pitch)
                solo_items.append((pan, coh, ov_win))

    nodes = []
    if by_reg:
        total_dur = sum(sum(x[2] for x in lst) for lst in by_reg.values())
        ranked = sorted(by_reg.items(), key=lambda kv: sum(x[2] for x in kv[1]), reverse=True)
        for (label, cls), items in ranked:
            w_sum = sum(x[2] for x in items)
            if w_sum < total_dur * 0.20 and len(nodes) >= 1:
                continue
            pan_avg = sum(x[0] * x[2] for x in items) / w_sum
            coh_avg = sum(x[1] * x[2] for x in items) / w_sum

            # 判斷是雙軌寬展開（兩邊都有標）還是單點置中/偏擺
            if abs(pan_avg) <= 0.22 and coh_avg < 0.62:
                spread = float(np.clip(0.24 + 0.14 * (1.0 - max(0.0, coh_avg)), 0.22, 0.38))
                nodes.append((0.5 - spread, label, cls, True))
                nodes.append((0.5 + spread, label, cls, True))
            else:
                pos = float(np.clip(0.5 + 0.38 * pan_avg, 0.12, 0.88))
                nodes.append((pos, label, cls, False))
    elif solo_items:
        w_sum = sum(x[2] for x in solo_items)
        pan_avg = sum(x[0] * x[2] for x in solo_items) / w_sum
        coh_avg = sum(x[1] * x[2] for x in solo_items) / w_sum
        label, cls = "和", "c-uni"
        if abs(pan_avg) <= 0.22 and coh_avg < 0.62:
            spread = 0.28
            nodes.append((0.5 - spread, label, cls, True))
            nodes.append((0.5 + spread, label, cls, True))
        else:
            pos = float(np.clip(0.5 + 0.38 * pan_avg, 0.12, 0.88))
            nodes.append((pos, label, cls, False))

    # 避免相鄰圓點重疊遮住上方數字
    nodes.sort(key=lambda x: x[0])
    for i in range(1, len(nodes)):
        if nodes[i][0] - nodes[i - 1][0] < 0.13:
            p_prev = max(0.10, nodes[i - 1][0] - 0.06)
            p_cur = min(0.90, p_prev + 0.13)
            nodes[i - 1] = (p_prev, *nodes[i - 1][1:])
            nodes[i] = (p_cur, *nodes[i][1:])

    return nodes


def _detect_active_windows(yb, sr, peak_ref_rms, pad_sec=0.12):
    mono = np.mean(yb, axis=1) if yb.ndim == 2 else yb
    hop = 1024
    rms = np.array([
        float(np.sqrt(np.mean(mono[i:i + hop] ** 2)))
        for i in range(0, len(mono), hop)
    ])
    if len(rms) == 0:
        return []
    th = max(peak_ref_rms * 0.10, 0.004)
    active = rms > th
    dt = hop / sr
    segs = []
    in_seg = False
    s_t = 0.0
    for idx, flag in enumerate(active):
        t = idx * dt
        if flag and not in_seg:
            s_t = max(0.0, t - pad_sec)
            in_seg = True
        elif not flag and in_seg:
            e_t = t + pad_sec
            if segs and s_t - segs[-1][1] < 0.8:
                segs[-1] = (segs[-1][0], e_t)
            else:
                segs.append((s_t, e_t))
            in_seg = False
    if in_seg:
        e_t = len(mono) / sr
        if segs and s_t - segs[-1][1] < 0.8:
            segs[-1] = (segs[-1][0], e_t)
        else:
            segs.append((s_t, e_t))
    return [(s, e, f"和聲活躍段落 {idx + 1}") for idx, (s, e) in enumerate(segs) if (e - s) >= 0.4]


def _render_pan_widget(nodes):
    if not nodes:
        return '<div class="solo-tag">純主唱</div>'
    parts = ['<div class="pan-widget"><div class="pan-lr"><span>L</span><span>R</span></div><div class="pan-rail"><div class="pan-center"></div>']
    for pos, label, cls, is_wide in nodes:
        pct = f"{pos * 100.0:.1f}%"
        wide_cls = " is-wide" if is_wide else ""
        parts.append(
            f'<div class="pan-node {cls}{wide_cls}" style="left:{pct};" data-iv="{_html.escape(label)}"></div>'
        )
    parts.append("</div></div>")
    return "".join(parts)


def generate_harmony_guide_html(
    song_title,
    out_html_path,
    main_mid_path,
    backing_mid_path,
    backing_wav_path,
    bpm_display="",
    key_str="",
    overlap_warnings=None,
    time_offset_sec=0.0,
):
    """
    產生錄音／混音兩用的獨立彩色 HTML 歌詞和聲擺位導覽頁 (06_Harmony_Guide.html)。
    time_offset_sec：分軌最前面補的空白秒數。網路歌詞的時間是對原曲算的，要加上這段才會和分軌對齊；
    頁面上顯示的時間也就和 DAW 裡的時間一致。
    """
    if not os.path.exists(backing_wav_path):
        return False

    yb, sr = sf.read(backing_wav_path, dtype="float32")
    if len(yb) == 0:
        return False
    song_dur = len(yb) / sr

    mono = np.mean(yb, axis=1) if yb.ndim == 2 else yb
    win = max(1, int(0.05 * sr))
    n_win = len(mono) // win
    if n_win > 0:
        win_rms = np.sqrt(np.mean(mono[:n_win * win].reshape(n_win, win) ** 2, axis=1))
        peak_ref_rms = float(np.percentile(win_rms, 98))
    else:
        peak_ref_rms = float(np.sqrt(np.mean(mono ** 2)))

    main_notes = []
    if main_mid_path and os.path.exists(main_mid_path):
        pm_m = pretty_midi.PrettyMIDI(main_mid_path)
        if pm_m.instruments:
            main_notes = pm_m.instruments[0].notes

    backing_voices = []
    if backing_mid_path and os.path.exists(backing_mid_path):
        pm_b = pretty_midi.PrettyMIDI(backing_mid_path)
        backing_voices = [inst.notes for inst in pm_b.instruments]

    warn_ranges = [r for r in (_parse_mmss_range(w) for w in (overlap_warnings or [])) if r is not None]

    mode, lyrics_data, query_used = search_song_lyrics(song_title, song_dur - time_offset_sec)
    if mode == "synced":
        rows = [(t0 + time_offset_sec, t1 + time_offset_sec, txt) for t0, t1, txt in lyrics_data]
    else:
        rows = _detect_active_windows(yb, sr, peak_ref_rms)

    line_cards = []
    for t0, t1, txt in rows:
        s_i = max(0, int(t0 * sr))
        e_i = min(len(yb), int(t1 * sr))
        seg = yb[s_i:e_i]
        seg_mono = np.mean(seg, axis=1) if seg.ndim == 2 else seg
        seg_rms = float(np.sqrt(np.mean(seg_mono ** 2))) if len(seg_mono) else 0.0
        has_energy = seg_rms >= max(peak_ref_rms * 0.07, 0.0025)

        nodes = _compute_window_nodes(t0, t1, yb, sr, main_notes, backing_voices) if has_energy else []
        is_warn = any(max(t0, ws) < min(t1, we) for ws, we in warn_ranges)

        cls_list = ["line"]
        if nodes:
            cls_list.append("has-harm")
        else:
            cls_list.append("is-solo")
        if is_warn:
            cls_list.append("is-warn")

        warn_badge = '<span class="warn-note">⚠ 疑似和聲滲入主唱軌</span>' if is_warn else ""
        line_cards.append(
            f'<div class="{" ".join(cls_list)}" data-harm="{"1" if nodes else "0"}">'
            f'<span class="time">{_fmt_mmss(t0)}–{_fmt_mmss(t1)}</span>'
            f'<div class="lyric-wrap"><div class="lyric">{_html.escape(txt)}</div>{warn_badge}</div>'
            f'{_render_pan_widget(nodes)}'
            f'</div>'
        )

    plain_block = ""
    if mode == "plain" and lyrics_data:
        plain_html = "<br>".join(_html.escape(ln) for ln in lyrics_data)
        plain_block = (
            f'<details class="plain-box"><summary>線上純文字歌詞（無時間軸，搜尋：{_html.escape(query_used)}）</summary>'
            f'<div class="plain-body">{plain_html}</div></details>'
        )

    meta_parts = [p for p in [key_str, f"BPM {bpm_display}" if bpm_display else ""] if p]
    meta_text = " ｜ ".join(meta_parts)
    src_hint = f"歌詞來源：{_html.escape(query_used)}" if mode == "synced" else "依和聲軌活躍段落自動切分"

    tpl_path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "templates", "harmony_guide.html")
    with open(tpl_path, "r", encoding="utf-8") as f:
        html_doc = f.read()

    html_doc = (
        html_doc.replace("{{SONG_TITLE}}", _html.escape(song_title))
        .replace("{{META_TEXT}}", _html.escape(meta_text))
        .replace("{{SRC_HINT}}", src_hint)
        .replace("{{PLAIN_BLOCK}}", plain_block)
        .replace("{{LINE_CARDS}}", "".join(line_cards))
    )
    with open(out_html_path, "w", encoding="utf-8") as f:
        f.write(html_doc)
    return True
