"""
對唱分離（選用）：把完整人聲分成兩位歌手，再各自分成主唱與和聲。

接在三軌分離之後，不改它的結果：快取裡的主唱＋和聲加回完整人聲 → 對唱模型分出兩位歌手 →
每位歌手用這次工作的 Karaoke 模型分主唱／和聲。四軌存在快取的 duet\\，meta.json 的 "duet" 和
"duet_model" 記下是哪一種模式、用哪個模型（重新分離時 meta 會重寫，舊結果自然作廢）。

有做 MIDI 時，兩位歌手的主唱和和聲各自轉譜，.mid 和分軌同名。設定和整首歌的 MIDI 相同。
"""
import os
import shutil

import numpy as np
import soundfile as sf

from .audio_sep import _dml_ort_guard, _pick_output, _separator, _stem_tag, dereverb_stems_for_midi
from .beat_grid import write_padded_wav
from .config import DUET_MODELS, clear_memory, torch_device
from .file_locks import wait_unlocked
from .local_models import model_fixes
from .midi_transcribe import _write_midi, transcribe_backing_vocal, transcribe_main_vocal
from .progress import StepProgress, report_stage, separator_progress
from .song_cache import DUET_FILENAMES, load_marker, load_meta, save_cached_audio, save_meta, update_marker
from .user_errors import UserError

# 模型輸出的聲部標籤（小寫），順序就是歌手一、歌手二
_SINGER_TAGS = {
    "male_female": ("male", "female"),
    "singers": ("singer_1", "singer_2"),
}

# 一軌最大聲的地方不到另一位主唱的這個比例（約小 30 dB），就當作這位沒唱
ABSENT_PEAK_RATIO = 0.03


def separate_duet(paths, mode, karaoke_model, temp_dir, use_gpu, progress):
    """做出對唱的四軌並存進快取；快取裡已經是同一種模式、同一個模型做的就直接沿用。"""
    meta = load_meta(paths)
    made = {"duet": mode, "duet_model": DUET_MODELS[mode]}
    if all(meta.get(k) == v for k, v in made.items()) and all(os.path.exists(p) for p in paths.raw_duet):
        return
    meta.pop("duet", None)  # 做到一半失敗時不能沿用新舊混在一起的檔
    save_meta(paths, meta)

    report_stage(progress, "duet")
    step = StepProgress(progress, "duet")
    work_dir = os.path.join(temp_dir, "duet")
    os.makedirs(work_dir, exist_ok=True)
    with _dml_ort_guard(use_gpu):
        singers = _split_singers(paths, mode, work_dir, use_gpu, step.sub(0.0, 0.5))
        _split_each(singers, karaoke_model, paths.raw_duet, work_dir, use_gpu, step.sub(0.5, 1.0))
    shutil.rmtree(work_dir, ignore_errors=True)  # 四軌已經在快取裡，中間檔很大，不留到工作結束

    save_meta(paths, {**meta, **made})


def _load(model, work_dir, use_gpu):
    use_fp16 = torch_device(use_gpu) == "cuda"
    sep = _separator(output_dir=work_dir, output_format="WAV", use_native_fp16=use_fp16)
    with model_fixes(model):
        sep.load_model(model_filename=model)
    return sep


def _total_vocals(paths, out_path):
    main, rate = sf.read(paths.raw_main, dtype="float32", always_2d=True)
    backing, _ = sf.read(paths.raw_backing, dtype="float32", always_2d=True)
    length = min(len(main), len(backing))
    sf.write(out_path, main[:length] + backing[:length], rate, subtype="FLOAT")


def _split_singers(paths, mode, work_dir, use_gpu, step):
    """回傳兩位歌手的人聲檔。"""
    vocals = os.path.join(work_dir, "vocals.wav")
    _total_vocals(paths, vocals)
    model = DUET_MODELS[mode]
    sep = _load(model, work_dir, use_gpu)
    with separator_progress(step):
        files = sep.separate(vocals)
    del sep
    clear_memory()

    found = {_stem_tag(f): os.path.join(work_dir, os.path.basename(f)) for f in files}
    singers = []
    for number, tag in enumerate(_SINGER_TAGS[mode], start=1):
        if tag not in found:
            names = ", ".join(os.path.basename(f) for f in files) or "-"
            raise UserError("error.sep_outputs", model=model, files=names)
        singer = os.path.join(work_dir, f"singer{number}.wav")
        os.replace(found[tag], singer)
        singers.append(singer)
    return singers


def _split_each(singers, karaoke_model, targets, work_dir, use_gpu, step):
    """每位歌手分成主唱／和聲，依序存到 targets。"""
    sep = _load(karaoke_model, work_dir, use_gpu)
    for index, singer in enumerate(singers):
        with separator_progress(step.sub(index / len(singers), (index + 1) / len(singers))):
            files = sep.separate(singer)
        lead, backing = _pick_output(files, work_dir, "karaoke", karaoke_model)
        save_cached_audio(lead, targets[index * 2])
        save_cached_audio(backing, targets[index * 2 + 1])
    del sep
    clear_memory()


def duet_in_folder(paths):
    """
    輸出資料夾裡是哪一種對唱分軌（None = 沒有）。重做處理過的歌時沒有對唱的選項，
    資料夾裡有就跟著重寫，時間軸才會一直和其他分軌相同。
    """
    return (load_marker(paths) or {}).get("duet")


def write_duet_outputs(paths, source_id, pad_sec, mode):
    """
    把快取裡的對唱分軌補上和其他分軌一樣的前置空白，寫進輸出資料夾，回傳寫出的檔案。
    另一種模式的舊檔會刪掉：它們的快取已經換掉，時間軸沒辦法再跟上。
    mode 是 None（關閉）、或快取裡沒有這種模式時，資料夾裡的舊檔原封不動。
    """
    if mode is None or load_meta(paths).get("duet") != mode or not all(os.path.exists(p) for p in paths.raw_duet):
        return []
    outputs = paths.duet_outputs(mode)
    others = [other for other in DUET_FILENAMES if other != mode]
    old = [path for other in others for path in (*paths.duet_outputs(other), *paths.duet_midis(other))]
    wait_unlocked(*outputs, *old)
    update_marker(paths, source_id, duet=mode, duet_lead_in_sec=None)  # 換到一半中斷時寧可沒有紀錄
    for path in filter(os.path.exists, old):
        os.remove(path)
    for raw, out in zip(paths.raw_duet, outputs):
        write_padded_wav(raw, out, pad_sec)
    update_marker(paths, source_id, duet_lead_in_sec=pad_sec)
    return outputs


def _midi_path(audio_path):
    return os.path.splitext(audio_path)[0] + ".mid"


def _peak(wav_path):
    return float(np.abs(sf.read(wav_path, dtype="float32")[0]).max(initial=0.0))


def _only_bleed(stem, other_lead):
    """
    這位沒唱，軌裡只剩另一位漏過來的聲音。轉譜前會把音量拉到固定大小，硬轉就會抄成另一位的音。
    看最大聲的地方，不看平均：只唱一句的歌手才不會被當成沒唱。
    """
    return _peak(stem) < ABSENT_PEAK_RATIO * _peak(other_lead)


def write_duet_lead_midi(paths, outputs, pad_sec, temp_dir, dereverb, use_gpu, step, check, **options):
    """
    兩位歌手的主唱各轉一份 MIDI。outputs 是 write_duet_outputs 寫出的四軌。
    dereverb：去混響模型 id，None = 直接用分軌。options 傳給 transcribe_main_vocal。回傳寫出的檔。
    """
    leads, harmonies = outputs[0::2], outputs[1::2]
    sources = leads
    if dereverb is not None:
        work_dir = os.path.join(temp_dir, "duet_dry")
        os.makedirs(work_dir, exist_ok=True)
        dry = dereverb_stems_for_midi(paths.raw_duet[0::2], work_dir, dereverb, use_gpu=use_gpu)
        sources = [os.path.join(work_dir, f"lead{n}.wav") for n in range(1, len(dry) + 1)]
        for raw, out in zip(dry, sources):
            write_padded_wav(raw, out, pad_sec)

    written = []
    for index, (source, lead, harmony) in enumerate(zip(sources, leads, harmonies)):
        check()
        out_mid = _midi_path(lead)
        wait_unlocked(out_mid)
        if _only_bleed(lead, leads[1 - index]):
            _write_midi([], out_mid, options["midi_tempo"])
        else:
            transcribe_main_vocal(
                source, out_mid, backing_audio_path=harmony, use_gpu=use_gpu,
                step=step.sub(index / len(leads), (index + 1) / len(leads)), **options,
            )
        written.append(out_mid)
    return written


def write_duet_harmony_midi(outputs, lead_midis, use_gpu, check, **options):
    """兩位歌手的和聲各轉一份 MIDI。options 傳給 transcribe_backing_vocal。回傳寫出的檔。"""
    leads, written = outputs[0::2], []
    for index, (lead, harmony) in enumerate(zip(leads, outputs[1::2])):
        check()
        out_mid = _midi_path(harmony)
        wait_unlocked(out_mid)
        lead_mid = _midi_path(lead)
        if _only_bleed(harmony, leads[1 - index]):
            _write_midi([], out_mid, options["midi_tempo"])
        else:
            transcribe_backing_vocal(
                harmony, out_mid, main_audio_path=lead,
                main_mid_path=lead_mid if lead_mid in lead_midis else None, use_gpu=use_gpu, **options,
            )
        written.append(out_mid)
    return written
