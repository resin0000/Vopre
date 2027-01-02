"""
MusicXML 樂譜 (.musicxml) 匯出：主唱旋律單聲部譜（MuseScore / Dorico / Synthesizer V 等可開）。

- 起音與長度量化到 1/16 拍（主唱 MIDI 的第一小節已對齊 0 秒，所以格線從 0 起算）
- 跨小節的音自動拆開並加連結線、自動補休止符（交給 music21 處理記譜細節）
- 加上調號，並依調號決定寫升記號或降記號；若 MIDI 含 UTF-8 歌詞事件亦一併寫入樂譜
"""
import sys

import mido
import pretty_midi
from music21 import key, metadata, meter, note, stream, tempo
from music21 import pitch as m21pitch

GRID_PER_QUARTER = 4  # 1/16 音符


def _read_utf8_lyrics(mid_path):
    try:
        mid = mido.MidiFile(mid_path, charset="utf8")
    except Exception as exc:
        print(f"[sidecar] score written without lyrics, could not read {mid_path}: {exc}", file=sys.stderr, flush=True)
        return []
    out = []
    t_sec = 0.0
    for msg in mid:
        t_sec += float(msg.time)
        if msg.type == "lyrics":
            txt = str(getattr(msg, "text", "") or "").strip()
            if txt:
                out.append((t_sec, txt))
    return out


def _quantize_notes(midi_notes, bpm, midi_lyrics=None):
    """秒 → 四分音符拍數，量化到 1/16 拍；重疊的音修剪成單聲部，並盡量保留歌詞。"""
    quarters_per_sec = bpm / 60.0

    def to_grid(sec):
        return round(sec * quarters_per_sec * GRID_PER_QUARTER) / GRID_PER_QUARTER

    lyrics = list(midi_lyrics or [])
    li = 0
    result = []
    for n in sorted(midi_notes, key=lambda n: (n.start, -n.pitch)):
        lyr = ""
        while li + 1 < len(lyrics) and lyrics[li + 1][0] <= n.start + 0.03:
            li += 1
        if li < len(lyrics) and abs(lyrics[li][0] - n.start) <= 0.05:
            lyr = lyrics[li][1]
            li += 1

        start_q = to_grid(n.start)
        end_q = max(to_grid(n.end), start_q + 1 / GRID_PER_QUARTER)
        if result and start_q <= result[-1][0]:
            continue  # 和前一顆同時起音
        if result and result[-1][1] > start_q:
            result[-1][1] = start_q  # 前一顆的尾巴修到這顆開始
        result.append([start_q, end_q, n.pitch, lyr])
    return result


def _spelled_pitch(midi_number, use_flats):
    p = m21pitch.Pitch(midi=int(midi_number))
    if use_flats and p.accidental is not None and p.accidental.name == "sharp":
        p = p.getEnharmonic()
    return p


def export_musicxml(song_title, out_xml_path, main_mid_path, bpm, key_info=None):
    midi_notes = [n for inst in pretty_midi.PrettyMIDI(main_mid_path).instruments for n in inst.notes]
    midi_lyrics = _read_utf8_lyrics(main_mid_path)
    fifths = key_info.fifths if (key_info is not None and key_info.known) else 0

    part = stream.Part()
    part.partName = "Main Vocal"
    part.insert(0, meter.TimeSignature("4/4"))
    part.insert(0, key.KeySignature(fifths))
    part.insert(0, tempo.MetronomeMark(number=round(float(bpm), 2)))
    for start_q, end_q, midi_number, lyr in _quantize_notes(midi_notes, float(bpm), midi_lyrics=midi_lyrics):
        n = note.Note(_spelled_pitch(midi_number, use_flats=fifths < 0))
        n.quarterLength = end_q - start_q
        if lyr:
            n.lyrics.append(note.Lyric(text=lyr, syllabic="single", applyRaw=True))
        part.insert(start_q, n)

    part.makeRests(fillGaps=True, inPlace=True)
    score = stream.Score()
    score.metadata = metadata.Metadata(title=str(song_title or "Vopre"))
    score.insert(0, part)
    score.write("musicxml", fp=out_xml_path)  # 寫出時 music21 會自動分小節、拆音、加連結線
    return True
