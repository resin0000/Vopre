"""
MusicXML 樂譜 (.musicxml) 匯出：主唱旋律單聲部譜（MuseScore / Dorico / Synthesizer V 等可開）。

- 起音與長度量化到 1/16 拍（主唱 MIDI 的第一小節已對齊 0 秒，所以格線從 0 起算）
- 跨小節的音自動拆開並加連結線、自動補休止符（交給 music21 處理記譜細節）
- 加上調號，並依調號決定寫升記號或降記號
"""
import pretty_midi
from music21 import key, metadata, meter, note, stream, tempo
from music21 import pitch as m21pitch

GRID_PER_QUARTER = 4  # 1/16 音符


def _quantize_notes(midi_notes, bpm):
    """秒 → 四分音符拍數，量化到 1/16 拍；重疊的音修剪成單聲部（同時起音只留較高的音）。"""
    quarters_per_sec = bpm / 60.0

    def to_grid(sec):
        return round(sec * quarters_per_sec * GRID_PER_QUARTER) / GRID_PER_QUARTER

    result = []
    for n in sorted(midi_notes, key=lambda n: (n.start, -n.pitch)):
        start_q = to_grid(n.start)
        end_q = max(to_grid(n.end), start_q + 1 / GRID_PER_QUARTER)
        if result and start_q <= result[-1][0]:
            continue  # 和前一顆同時起音
        if result and result[-1][1] > start_q:
            result[-1][1] = start_q  # 前一顆的尾巴修到這顆開始
        result.append([start_q, end_q, n.pitch])
    return result


def _spelled_pitch(midi_number, use_flats):
    p = m21pitch.Pitch(midi=int(midi_number))
    if use_flats and p.accidental is not None and p.accidental.name == "sharp":
        p = p.getEnharmonic()
    return p


def export_musicxml(song_title, out_xml_path, main_mid_path, bpm, key_info=None):
    midi_notes = [n for inst in pretty_midi.PrettyMIDI(main_mid_path).instruments for n in inst.notes]
    fifths = key_info.fifths if (key_info is not None and key_info.known) else 0

    part = stream.Part()
    part.partName = "Main Vocal"
    part.insert(0, meter.TimeSignature("4/4"))
    part.insert(0, key.KeySignature(fifths))
    part.insert(0, tempo.MetronomeMark(number=round(float(bpm), 2)))
    for start_q, end_q, midi_number in _quantize_notes(midi_notes, float(bpm)):
        n = note.Note(_spelled_pitch(midi_number, use_flats=fifths < 0))
        n.quarterLength = end_q - start_q
        part.insert(start_q, n)

    part.makeRests(fillGaps=True, inPlace=True)
    score = stream.Score()
    score.metadata = metadata.Metadata(title=str(song_title or "EasyCover"))
    score.insert(0, part)
    score.write("musicxml", fp=out_xml_path)  # 寫出時 music21 會自動分小節、拆音、加連結線
    return True
