import unittest

try:
    import pretty_midi

    from vopre_sidecar import midi_transcribe as mt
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

    def test_chord_turnaround_does_not_split_onto_idle_voice(self):
        # 雙音和聲折返 (73,69)->(69,66) 即使第 3 軌閒置可用，也不應為了接 69->69 而拆成 3 軌
        notes = []
        pattern = [(69, 66), (71, 68), (73, 69)]
        for bar in range(4):
            for step, (hi, lo) in enumerate(pattern):
                t = (bar * 3 + step) * 0.4
                notes.append(pretty_midi.Note(90, hi, t, t + 0.35))
                notes.append(pretty_midi.Note(90, lo, t, t + 0.35))
        voices = mt.assign_notes_to_voices(notes, 3)
        used = [len(v) for v in voices if v]
        self.assertEqual(len(used), 2)
        self.assertEqual(sorted(used), [12, 12])

    def test_section_boundary_keeps_active_voice(self):
        # 4 秒分段從 3 部縮成 2 部時，正在連唱的高聲部不該在邊界被踢進別軌
        notes = []
        for i in range(10):
            t = i * 0.4
            notes.append(pretty_midi.Note(90, 74 if i % 2 == 0 else 73, t, t + 0.35))
            notes.append(pretty_midi.Note(90, 66, t, t + 0.35))
            if i < 5:
                notes.append(pretty_midi.Note(90, 61, t, t + 0.35))
        counts = [(0.0, 2.0, 3), (2.0, 4.2, 2)]
        voices = mt.assign_notes_to_voices(notes, 3, section_counts=counts)
        self.assertEqual(len(voices[0]), 10)

    def test_chord_safe_locks_preserve_order(self):
        from vopre_sidecar.voice_assign import _build_chord_safe_locks

        g1_hi = pretty_midi.Note(90, 73, 0.0, 0.35)
        g1_lo = pretty_midi.Note(90, 69, 0.0, 0.35)
        g2_hi = pretty_midi.Note(90, 69, 0.4, 0.75)
        g2_lo = pretty_midi.Note(90, 66, 0.4, 0.75)
        locks = _build_chord_safe_locks([g1_hi, g1_lo, g2_hi, g2_lo])
        self.assertIs(locks[id(g2_hi)], g1_hi)
        self.assertIs(locks[id(g2_lo)], g1_lo)


if __name__ == "__main__":
    unittest.main()
