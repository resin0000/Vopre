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


if __name__ == "__main__":
    unittest.main()
