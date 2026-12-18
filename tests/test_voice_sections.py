import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "src"))
try:
    import pretty_midi
    import midi_transcribe as mt
except ImportError:
    mt = None


@unittest.skipIf(mt is None, "需要安裝好的執行環境")
class SectionVoicesTest(unittest.TestCase):
    def test_two_part_section_uses_two_lanes(self):
        def notes(t0, pitches):
            return [pretty_midi.Note(90, p, t0 + i, t0 + i + 0.9) for i in range(5) for p in pitches]

        song = notes(0, [72, 64]) + notes(10, [76, 72, 67, 60])
        counts = mt.estimate_section_voice_counts(song, [(0, 5), (10, 15)], 4)
        self.assertEqual([k for _, _, k in counts], [2, 4])
        voices = mt.assign_notes_to_voices(song, 4, section_counts=counts)
        used = [i for i, v in enumerate(voices) if any(n.start < 5 for n in v)]
        self.assertEqual(len(used), 2)
        self.assertEqual(sum(any(n.start >= 10 for n in v) for v in voices), 4)

    def test_legato_tail_overlap_stays_single_voice(self):
        # Monophonic melody where each note's reverb/legato tail overlaps the next by 90ms
        melody = [
            pretty_midi.Note(90, 60 + (i % 5), i * 0.5, i * 0.5 + 0.59)
            for i in range(40)
        ]
        self.assertEqual(mt.estimate_backing_voice_count(melody, [(0.0, 20.5)]), 1)

    def test_weak_harmonic_overtones_do_not_inflate_voice_count(self):
        # Single bass voice with weak octave (+12) and 3-octave (+36) overtone ghosts
        notes = []
        for i in range(30):
            t = i * 0.6
            notes.append(pretty_midi.Note(100, 48, t, t + 0.5))
            notes.append(pretty_midi.Note(45, 60, t, t + 0.5))
            notes.append(pretty_midi.Note(38, 84, t, t + 0.5))
        self.assertEqual(mt.estimate_backing_voice_count(notes, [(0.0, 18.0)]), 1)

    def test_sparse_masked_four_part_harmony_detected(self):
        # 4-part choir where masking leaves only ~5% of frames with all 4 voices simultaneous
        notes = []
        for i in range(40):
            t = i * 1.0
            pitches = [76, 72, 67, 60] if i in (10, 11, 25) else [72, 64]
            for p in pitches:
                notes.append(pretty_midi.Note(85, p, t, t + 0.85))
        self.assertEqual(mt.estimate_backing_voice_count(notes, [(0.0, 40.0)]), 4)

    def test_chorus_only_three_part_in_uninterrupted_song(self):
        # 60s uninterrupted 1-voice verse + 10s 3-voice chorus with no silence gap
        verse = [pretty_midi.Note(90, 64, i * 0.6, i * 0.6 + 0.5) for i in range(100)]
        chorus = [
            pretty_midi.Note(90, p, 60.0 + i * 0.8, 60.0 + i * 0.8 + 0.7)
            for i in range(12) for p in (72, 67, 64)
        ]
        self.assertEqual(mt.estimate_backing_voice_count(verse + chorus, [(0.0, 70.0)]), 3)


if __name__ == "__main__":
    unittest.main()
