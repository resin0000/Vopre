import gc
import pathlib

import logging

logger = logging.getLogger(__name__)


_HFA_REPAIR_IGNORE_TOKENS = {"SP", "AP", "EP", "br", "sil", "pau"}
_HFA_REPAIR_RATIO = 0.6
_HFA_REPAIR_MIN_GLOBAL_K = 3
_HFA_REPAIR_GLOBAL_PORTION = 0.15


def _is_lexical_word(word) -> bool:
    return getattr(word, "text", None) not in _HFA_REPAIR_IGNORE_TOKENS


def _repair_short_word_boundaries(words) -> list[str]:
    """Repair abnormally short lexical words produced by HFA.

    Triggers when the word is among the globally shortest few and much shorter
    than both neighbors; its end is stretched to the next word start, crossing
    silence tags such as SP.
    """
    lexical_indices = [idx for idx, word in enumerate(words) if _is_lexical_word(word)]
    if len(lexical_indices) < 3:
        return []

    lexical_durations = [(idx, max(0.0, words[idx].end - words[idx].start)) for idx in lexical_indices]
    sorted_by_duration = sorted(lexical_durations, key=lambda item: item[1])
    shortest_k = max(_HFA_REPAIR_MIN_GLOBAL_K, int(len(lexical_indices) * _HFA_REPAIR_GLOBAL_PORTION + 0.999999))
    shortest_candidates = {idx for idx, _ in sorted_by_duration[:shortest_k]}

    repair_logs = []
    remove_indices = set()
    for pos in range(1, len(lexical_indices) - 1):
        cur_idx = lexical_indices[pos]
        if cur_idx in remove_indices or cur_idx not in shortest_candidates:
            continue

        prev_idx = lexical_indices[pos - 1]
        next_idx = lexical_indices[pos + 1]
        cur_word = words[cur_idx]
        prev_word = words[prev_idx]
        next_word = words[next_idx]
        middle_words = words[cur_idx + 1:next_idx]

        cur_dur = max(0.0, cur_word.end - cur_word.start)
        prev_dur = max(0.0, prev_word.end - prev_word.start)
        next_dur = max(0.0, next_word.end - next_word.start)
        neighbor_min = min(prev_dur, next_dur)

        if neighbor_min <= 0:
            continue
        if cur_dur >= neighbor_min * _HFA_REPAIR_RATIO:
            continue
        if next_word.start <= cur_word.end:
            continue
        if any(_is_lexical_word(word) for word in middle_words):
            continue

        old_end = cur_word.end
        cur_word.move_end(next_word.start)
        removed_texts = [word.text for word in middle_words]
        remove_indices.update(range(cur_idx + 1, next_idx))
        repair_logs.append(
            f"[HFA Repair] '{cur_word.text}' {cur_word.start:.4f}-{old_end:.4f} -> {cur_word.start:.4f}-{cur_word.end:.4f}"
            + (f"; removed fillers={removed_texts}" if removed_texts else "")
        )

    if remove_indices:
        kept_words = [word for idx, word in enumerate(words) if idx not in remove_indices]
        words.clear()
        words.extend(kept_words)

    return repair_logs


def _repair_pred_dict_short_words(pred_dict) -> None:
    total_repaired = 0
    for stem, pred in pred_dict.items():
        if len(pred) < 3:
            continue
        words = pred[2]
        repair_logs = _repair_short_word_boundaries(words)
        if repair_logs:
            logger.info(f"[HFA Repair] {stem}: repaired {len(repair_logs)} short word(s)")
            for log in repair_logs:
                logger.info(log)
            total_repaired += len(repair_logs)

    if total_repaired > 0:
        logger.info(f"[HFA Repair] Total repaired short words: {total_repaired}")

