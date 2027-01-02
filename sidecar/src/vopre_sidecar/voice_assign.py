"""和聲聲部數估計與束搜尋分軌演算法。"""
import math
from itertools import combinations

import numpy as np
import pretty_midi

from .backing_filter import _bandpass_stereo_lr, _clean_polyphony_grid

# --- 估聲部數 ---------------------------------------------------------------
# 三個一組的值依序對應 2、3、4 部：「至少這麼多部同時在唱」的時間要占發聲時間的這個比例，累計也要這麼多秒。
# 部數越多門檻越低，因為越多部同時唱，模型越難每部都抓到
POLYPHONY_DT = 0.02                       # 每格幾秒
SONG_MIN_RATIOS = (0.10, 0.025, 0.008)    # 看整首
SONG_MIN_SECS = (0.60, 0.40, 0.25)
WINDOW_SEC = 12.0                         # 再用滑動視窗看局部：只有副歌才有的多部和聲不會被整首稀釋
WINDOW_STEP_SEC = 2.0
WINDOW_MIN_ACTIVE_SEC = 3.0               # 視窗裡發聲不到這麼久就不看
WINDOW_MIN_RATIOS = (0.20, 0.12, 0.05)
WINDOW_MIN_SECS = (1.20, 0.80, 0.40)
WIDE_DUO_MIN_RATIO = 0.05                 # 判成 1 部、但和聲左右分開錄：雙音到這個比例與秒數就升為 2 部
WIDE_DUO_MIN_SEC = 0.5
SECTION_CHUNK_SEC = 4.0                   # 逐段估計時，長段落切成約這麼長一塊
SECTION_MIN_RATIOS = {2: 0.10, 3: 0.04, 4: 0.015}
SECTION_MIN_SECS = {2: 0.25, 3: 0.16, 4: 0.08}

# --- 把音分給各聲部 ---------------------------------------------------------
# 成本的單位大約是「跳幾個半音」：某個分法的成本比別的低，就選它
ONSET_GROUP_SEC = 0.055     # 起音相差這麼近的音視為同時開始
LEGATO_OVERLAP_SEC = 0.12   # 前一顆音的尾巴與新音重疊不到這麼久，視為連音換字（修剪尾巴即可）
CROSSING_PENALTY = 14.0     # 聲部交錯（上面的聲部唱得比下面低）的額外成本
EMPTY_VOICE_PENALTY = 7.5   # 啟用全新空軌的門檻（避免單旋律因空軌 cost=0 被亂灑到多軌）
STALE_VOICE_PENALTY = 4.5   # 久未發聲軌道的切換懲罰（單聲部優先續留在剛唱過的同一軌）
DECAY_TAU_SEC = 1.8         # 音高記憶時間衰減常數（秒）：太久以前的舊音符不再亂吸新段落
ANCHOR_WEIGHT = 0.45        # 自然音域中心（高／中／低）拉力權重
PAN_WEIGHT = 5.0            # 左右聲道擺位連續性權重（立體聲分軌和聲時生效）
PAN_DECAY_SEC = 4.0         # 擺位記憶的時間衰減常數（秒）
PAN_SMOOTHING = 0.35        # 聲部的擺位往新音的擺位靠近多少（另外 0.65 留給原本的擺位）
EMPTY_VOICE_ORDER_COST = 0.25  # 同樣是空軌時，優先用上面的聲部
REGISTER_TOP_PERCENTILE = 82.0     # 最高與最低聲部的音域中心，取全部音高的第幾百分位；中間的聲部平均分配
REGISTER_BOTTOM_PERCENTILE = 18.0

TRACKLET_GAP_SEC = 0.20     # 相鄰同人數起音組之間，串成無歧義短句（Tracklet）的最大間隔
TRACKLET_MAX_STEP_SOLO = 3  # 單音短句相鄰兩音最多差幾個半音
TRACKLET_MAX_STEP_CHORD = 4  # 和弦短句的每個聲部最多差幾個半音
TRACKLET_LOCK_PENALTY = 10.0  # 拆開無歧義和弦對齊短句的額外懲罰
DISPLACE_PENALTY = 6.5      # 棄用剛唱完的活躍聲部、轉去喚醒閒置軌的懲罰（避免雙部和聲折返時裂成三軌）
DISPLACE_ACT_TAU_SEC = 0.25   # 活躍聲部的時間衰減常數（平滑過渡，避免邊界硬切）
DISPLACE_IDLE_TAU_SEC = 0.60  # 閒置聲部喚醒的時間常數
LANE_ACTIVE_BONUS = 5.5     # 跨段切換可用聲部時，保留近期仍在唱聲部的優先權重
LANE_ACTIVE_TAU_SEC = 0.35  # 保留活躍聲部的時間衰減常數

BEAM_WIDTH = 200            # 同時保留幾種分法
LANE_CONTEXT_NOTES = 24     # 判斷聲部音域時參考齊唱段落最近的幾顆音
KEEP_ALL_NOTES = True       # 段落聲部不夠時借用其他空聲部，不丟音
DROPPED_NOTE_PENALTY = 30.0  # 沒地方放而丟掉一個音的成本


def estimate_backing_voice_count(notes, sections, stereo_wide=False):
    """
    估計和聲聲部數 (1~4)：
    1. 以乾淨同時發聲數計算（修剪音尾拖尾、排除上方弱泛音，避免單／雙聲部被誤膨脹）
    2. 依聲部數遞減門檻（2/3/4 部同時被 Basic Pitch 抓到的機率隨遮蔽指數下降，
       全曲門檻依序為 10% / 2.5% / 0.8%，最短累計 0.6 / 0.4 / 0.25 秒）
    3. 局部 12 秒滑動視窗（步進 2 秒）：門檻 20% / 12% / 5%、累計 1.2 / 0.8 / 0.4 秒，
       讓只有副歌才出現的多部和聲不會被整首長段落稀釋
    4. 判斷為 1 部、但和聲明顯比主唱寬且有少量雙音時，升為 2 部
    """
    if not notes:
        return 0
    dt = POLYPHONY_DT
    poly = _clean_polyphony_grid(notes, dt=dt, tail_trim=0.10)
    all_active = poly[poly > 0]
    if len(all_active) == 0:
        return 1

    def level_for(active, ratios, min_secs):
        level = 1
        n_act = len(active)
        for k, min_r, min_s in zip((2, 3, 4), ratios, min_secs):
            k_frames = int(np.sum(active >= k))
            if k_frames / n_act >= min_r and k_frames * dt >= min_s:
                level = k
        return level

    estimate = level_for(all_active, SONG_MIN_RATIOS, SONG_MIN_SECS)

    win = int(round(WINDOW_SEC / dt))
    step = int(round(WINDOW_STEP_SEC / dt))
    for i in range(0, max(1, len(poly) - win + 1), step):
        seg = poly[i:i + win]
        seg_active = seg[seg > 0]
        if len(seg_active) * dt >= WINDOW_MIN_ACTIVE_SEC:
            estimate = max(estimate, level_for(seg_active, WINDOW_MIN_RATIOS, WINDOW_MIN_SECS))

    if (
        estimate == 1
        and stereo_wide
        and float(np.mean(all_active >= 2)) >= WIDE_DUO_MIN_RATIO
        and int(np.sum(all_active >= 2)) * dt >= WIDE_DUO_MIN_SEC
    ):
        estimate = 2
    return estimate


def estimate_section_voice_counts(notes, sections, max_voices):
    """
    逐段估聲部數，回傳 [(起, 迄, 聲部數)]。長段落切成約 4 秒一塊（切在音與音之間），
    使用乾淨同時發聲數與隨聲部數遞減的門檻（2/3/4 部：10%/4%/1.5%，最短 0.25/0.16/0.08 秒）；
    相鄰同數量的塊合併。
    """
    dt = POLYPHONY_DT
    ordered = sorted(notes, key=lambda n: n.start)
    poly_full = _clean_polyphony_grid(ordered, dt=dt, tail_trim=0.06)
    chunks = []
    for s, e in sections:
        start, reach = s, s
        for n in ordered:
            if n.start < s or n.start >= e:
                continue
            if n.start - start >= SECTION_CHUNK_SEC and n.start >= reach - 0.1:
                chunks.append((start, n.start))
                start = n.start
            reach = max(reach, n.end)
        chunks.append((start, max(e, reach)))

    ratios = SECTION_MIN_RATIOS
    min_secs = SECTION_MIN_SECS
    counts = []
    for s, e in chunks:
        a = max(0, int(s / dt))
        b = min(len(poly_full), max(a + 1, int(np.ceil(e / dt))))
        seg = poly_full[a:b]
        active = seg[seg > 0]
        level = 1
        if len(active):
            for k in range(2, max_voices + 1):
                frames = int(np.sum(active >= k))
                if frames / len(active) >= ratios[k] and frames * dt >= min_secs[k]:
                    level = k
        if counts and counts[-1][2] == level and s - counts[-1][1] < 1.0:
            counts[-1] = (counts[-1][0], e, level)
        else:
            counts.append((s, e, level))
    return counts


def _compute_note_pans(wav_path, notes, filtered_lr=None):
    """計算每顆音符在人聲頻段（150 Hz~4 kHz）的左右聲道擺位 pan ∈ [-1, +1]（-1=左, +1=右）。"""
    if not notes:
        return None
    if filtered_lr is None:
        filtered_lr = _bandpass_stereo_lr(wav_path)
        if filtered_lr is None:
            return None
    sr, left, right = filtered_lr
    pans = {}
    n_len = len(left)
    for n in notes:
        s = max(0, int(n.start * sr))
        e = min(n_len, max(s + 1, int(n.end * sr)))
        el = float(np.mean(left[s:e] ** 2))
        er = float(np.mean(right[s:e] ** 2))
        denom = el + er
        if denom > 1e-12:
            pans[id(n)] = (er - el) / denom
    return pans


def _compute_register_anchors(notes, num_voices):
    """依全曲和聲音高分布建立由高到低的自然音域中心（Voice_1 最高、Voice_N 最低）。"""
    pitches = np.array([n.pitch for n in notes], dtype=float)
    if len(pitches) == 0:
        return [60.0] * num_voices
    if num_voices == 1:
        return [float(np.median(pitches))]
    quantiles = np.linspace(REGISTER_TOP_PERCENTILE, REGISTER_BOTTOM_PERCENTILE, num_voices)
    return [float(np.percentile(pitches, q)) for q in quantiles]


def _group_by_onset(notes):
    groups = []
    for n in sorted(notes, key=lambda n: (n.start, -n.pitch)):
        if groups and n.start - groups[-1][0].start <= ONSET_GROUP_SEC:
            groups[-1].append(n)
            groups[-1].sort(key=lambda x: -x.pitch)
        else:
            groups.append([n])
    return groups


def _build_chord_safe_locks(notes):
    """
    建立和弦對齊的無歧義短句鎖定 {id(note): prev_note}：
    只看相鄰且人數相同（k == k）的起音組，單音限 <= 3 半音、多音和弦限高對高／低對低各 <= 4 半音；
    人數增減（分叉或匯合）時不鎖，且絕不跨聲部斜線鎖定。
    """
    groups = _group_by_onset(notes)
    locked_prev = {}
    for g1, g2 in zip(groups, groups[1:]):
        if len(g1) != len(g2):
            continue
        t2 = g2[0].start
        if not all(0.0 <= t2 - u.end <= TRACKLET_GAP_SEC or (0.0 < u.end - t2 <= LEGATO_OVERLAP_SEC) for u in g1):
            continue
        max_step = TRACKLET_MAX_STEP_SOLO if len(g1) == 1 else TRACKLET_MAX_STEP_CHORD
        if max(abs(v.pitch - u.pitch) for u, v in zip(g1, g2)) <= max_step:
            for u, v in zip(g1, g2):
                locked_prev[id(v)] = u
    return locked_prev


def _is_sounding(voice_notes, at_time):
    return bool(voice_notes) and voice_notes[-1].end > at_time + LEGATO_OVERLAP_SEC


def _assignment_cost(
    voice_ids,
    group,
    voices,
    start,
    anchors,
    voice_pan,
    note_pans,
    use_pan,
    locked_prev=None,
    free=None,
    act_weights=None,
):
    """
    把 group（已依音高由高到低排序）依序放進 voice_ids 的綜合成本：
    - 近期音高連續性（隨靜音時間指數衰減，太久之前的音不再亂吸）
    - 空軌啟動成本＋自然音域錨點（防止單聲部被免費空軌切碎亂跳）
    - 左右聲道擺位連續性（立體聲和聲優先維持同側聲道）
    - 無歧義短句延續（locked_prev）與棄軌懲罰（避免雙部和聲折返時裂成三軌）
    - 聲部交錯懲罰
    """
    cost = 0.0
    woke_idle = 0.0
    for v, note in zip(voice_ids, group):
        if voices[v]:
            prev = voices[v][-1]
            gap = max(0.0, note.start - prev.end)
            w = math.exp(-gap / DECAY_TAU_SEC)
            cost += w * abs(prev.pitch - note.pitch) + (1.0 - w) * (
                STALE_VOICE_PENALTY + ANCHOR_WEIGHT * abs(anchors[v] - note.pitch)
            )
            woke_idle += 1.0 - math.exp(-gap / DISPLACE_IDLE_TAU_SEC)
            if use_pan and note_pans is not None and voice_pan[v] is not None:
                n_pan = note_pans.get(id(note))
                if n_pan is not None:
                    cost += PAN_WEIGHT * math.exp(-gap / PAN_DECAY_SEC) * abs(voice_pan[v] - n_pan)
        else:
            cost += EMPTY_VOICE_PENALTY + ANCHOR_WEIGHT * abs(anchors[v] - note.pitch) + EMPTY_VOICE_ORDER_COST * v
            woke_idle += 1.0

        if locked_prev:
            lp = locked_prev.get(id(note))
            if lp is not None and not (voices[v] and voices[v][-1] is lp):
                cost += TRACKLET_LOCK_PENALTY

        for u, other in enumerate(voices):
            if u == v or u in voice_ids or not _is_sounding(other, start):
                continue
            q = other[-1].pitch
            if (u < v and q < note.pitch) or (u > v and q > note.pitch):
                cost += CROSSING_PENALTY

    if free is not None and act_weights is not None and woke_idle > 0.0:
        abandoned_act = sum(act_weights[v] for v in free if v not in voice_ids)
        if abandoned_act > 0.0:
            cost += DISPLACE_PENALTY * min(abandoned_act, woke_idle)
    return cost


def _section_targets_and_home(section_notes, k, num_voices, full_notes):
    pitches = np.array([n.pitch for n in section_notes], dtype=float)
    targets = [
        float(np.percentile(pitches, q))
        for q in (np.linspace(REGISTER_TOP_PERCENTILE, REGISTER_BOTTOM_PERCENTILE, k) if k > 1 else [50.0])
    ]
    full_home = None
    if full_notes:
        now = float(np.mean([n.start for n in section_notes]))
        full_home = [None] * num_voices
        for v, lane in enumerate(full_notes):
            near = sorted(lane, key=lambda n: abs(n.start - now))[:LANE_CONTEXT_NOTES]
            if near:
                full_home[v] = float(np.median([n.pitch for n in near]))
    return targets, full_home


def _choose_lanes(section_notes, k, voices, anchors, full_notes=None, at_time=None, targets=None, full_home=None):
    """
    這一段只有 k 部：挑 k 個音域最接得上的聲部（保持高到低的順序）。
    音域以時間上最近的「全部聲部齊唱」段落（前後都看）為準；沒有的話看各聲部上一顆音。
    跨段切換時會對近期仍在唱的聲部給平滑保留加分，避免句中換段把人踢進別軌。
    """
    if targets is None or (full_notes and full_home is None):
        targets, full_home = _section_targets_and_home(section_notes, k, len(voices), full_notes)
    home = [
        (full_home[v] if (full_home is not None and full_home[v] is not None) else (voices[v][-1].pitch if voices[v] else anchors[v]))
        for v in range(len(voices))
    ]
    act_weight = [
        math.exp(-max(0.0, at_time - voices[v][-1].end) / LANE_ACTIVE_TAU_SEC)
        if (at_time is not None and voices[v]) else 0.0
        for v in range(len(voices))
    ]
    return min(
        combinations(range(len(voices)), k),
        key=lambda vs: (
            sum(abs(home[v] - t) + 0.01 * v for v, t in zip(vs, targets))
            - LANE_ACTIVE_BONUS * sum(act_weight[v] for v in vs)
        ),
    )


def assign_notes_to_voices(notes, num_voices, note_pans=None, use_pan=False, section_counts=None):
    """
    有部數較少的段落時分兩輪：第一輪分完，記下各聲部在齊唱段落的音域；第二輪照那個音域決定
    少部段落該放哪幾軌。分配規則見 _search_voices。
    """
    full_notes = None
    full = [(s, e) for s, e, k in section_counts or [] if k >= num_voices]
    if full and len(full) < len(section_counts):
        copies = [pretty_midi.Note(n.velocity, n.pitch, n.start, n.end) for n in notes]
        pans = None if note_pans is None else {id(c): note_pans.get(id(n)) for c, n in zip(copies, notes)}
        first = _search_voices(copies, num_voices, pans, use_pan, section_counts)
        full_notes = [[n for n in lane if any(s <= n.start < e for s, e in full)] for lane in first]
    return _search_voices(notes, num_voices, note_pans, use_pan, section_counts, full_notes)


def _search_voices(notes, num_voices, note_pans, use_pan, section_counts, full_notes=None):
    """
    把音符分配到各聲部，Voice_1 固定是最高聲部、Voice_2 次高……
    不是一個音定一個音：同時保留多種分法往後算（束搜尋），整體成本最低的那條才算數。
    - 同時起音的一組音，依音高由高到低放進「空著的聲部」（保持上下順序）
    - 成本看音高跳動、擺位連貫、交錯；空的聲部不夠時丟掉最弱最短的音，不截斷正在唱的音
    - 有給 section_counts 時，只有 k 部的段落只用其中 k 個聲部，其餘留白
    """
    voices = [[] for _ in range(num_voices)]
    if not notes or num_voices <= 0:
        return voices
    anchors = _compute_register_anchors(notes, num_voices)
    locked_prev = _build_chord_safe_locks(notes)
    pending = list(section_counts or [])
    # 一種分法：(累計成本, 各聲部最後一顆音, 各聲部擺位, 目前可用聲部, 已放音符的鏈結串列)
    beam = [(0.0, [[] for _ in range(num_voices)], [None] * num_voices, range(num_voices), None)]

    for group in _group_by_onset(notes):
        start = group[0].start
        while pending and start >= pending[0][0] - ONSET_GROUP_SEC:
            s, e, k = pending.pop(0)
            inside = [n for n in notes if s - ONSET_GROUP_SEC <= n.start < e]
            if inside:
                sec_k = min(k, num_voices)
                sec_targets, sec_home = _section_targets_and_home(inside, sec_k, num_voices, full_notes)
                beam = [
                    (
                        c, tails, pan,
                        _choose_lanes(
                            inside, sec_k, tails, anchors, full_notes,
                            at_time=start, targets=sec_targets, full_home=sec_home,
                        ),
                        path,
                    )
                    for c, tails, pan, _, path in beam
                ]
        strongest = sorted(group, key=lambda n: n.velocity * (n.end - n.start), reverse=True)
        candidates = {}
        for cost, tails, pan, lanes, path in beam:
            free = [v for v in lanes if not _is_sounding(tails[v], start)]
            if KEEP_ALL_NOTES and len(free) < len(group):
                # 段落的聲部數估少了：借用其他空著的聲部，而不是把音丟掉
                free += [v for v in range(num_voices) if v not in lanes and not _is_sounding(tails[v], start)]
                free.sort()
            chosen = sorted(strongest[:len(free)], key=lambda n: -n.pitch)
            cost += DROPPED_NOTE_PENALTY * (len(group) - len(chosen))
            act_weights = {
                v: (math.exp(-max(0.0, start - tails[v][-1].end) / DISPLACE_ACT_TAU_SEC) if tails[v] else 0.0)
                for v in free
            }
            for vs in combinations(free, len(chosen)):
                total = cost + _assignment_cost(
                    vs, chosen, tails, start, anchors, pan, note_pans, use_pan,
                    locked_prev=locked_prev, free=free, act_weights=act_weights,
                )
                new_tails, new_pan, new_path = list(tails), list(pan), path
                for v, note in zip(vs, chosen):
                    new_tails[v] = [note]
                    new_path = (v, note, new_path)
                    n_pan = None if note_pans is None else note_pans.get(id(note))
                    if n_pan is not None:
                        new_pan[v] = n_pan if new_pan[v] is None else (PAN_SMOOTHING * n_pan + (1.0 - PAN_SMOOTHING) * new_pan[v])
                key = (tuple(id(x[0]) if x else 0 for x in new_tails), tuple(lanes))
                if key not in candidates or total < candidates[key][0]:
                    candidates[key] = (total, new_tails, new_pan, lanes, new_path)
        beam = sorted(candidates.values(), key=lambda h: h[0])[:BEAM_WIDTH]

    path, placed = beam[0][4], []
    while path:
        placed.append(path[:2])
        path = path[2]
    for v, note in reversed(placed):
        if voices[v] and voices[v][-1].end > note.start:  # 連音換字：修掉前一顆的尾巴
            voices[v][-1].end = max(voices[v][-1].start + 0.03, note.start)
        voices[v].append(note)
    return voices
