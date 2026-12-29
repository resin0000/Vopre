"""The official instrumental can be a YouTube link: downloaded only when the song is separated again."""
import os
import threading

import pytest

from vopre_sidecar import pipeline, song_cache


@pytest.fixture
def env(tmp_path, monkeypatch):
    monkeypatch.setattr(song_cache, "BASE_OUTPUT_DIR", str(tmp_path / "songs"))
    monkeypatch.setattr(song_cache, "SONG_CACHE_DIR", str(tmp_path / "cache"))

    def probe(url, uploaded, **_):
        if url == "https://youtu.be/inst":
            return "Inst", "youtube:inst"
        return "Song", "youtube:song"

    downloads, separations = [], []

    def download(url, uploaded, work_dir):
        downloads.append((url, work_dir))
        path = os.path.join(work_dir, "raw_audio.wav")
        open(path, "wb").close()
        return path

    def separate(paths, source_id, url, source_file, use_gpu, device_label, temp_dir, progress, mode_info,
                 cancel_event, inst_file=None, inst_source_id=None):
        separations.append((inst_file, inst_source_id))
        os.makedirs(paths.raw_stems_dir, exist_ok=True)
        for target in (paths.raw_inst_target, paths.raw_main_target, paths.raw_backing_target):
            open(target, "wb").close()
        song_cache.save_meta(paths, {"source_id": source_id, "sep_quality": mode_info["quality_name"],
                                     "inst_source_id": inst_source_id})

    monkeypatch.setattr(pipeline, "probe_source", probe)
    monkeypatch.setattr(pipeline, "prepare_source_wav", download)
    monkeypatch.setattr(pipeline, "_separate_new_stems", separate)
    temp = tmp_path / "job"
    temp.mkdir()
    return downloads, separations, str(temp)


def prepare(temp, inst_url):
    return pipeline._prepare_stems(
        "https://youtu.be/song", None, "fast", None, None, True, None,
        False, "", temp, None, threading.Event(), inst_url=inst_url,
    )


def test_link_is_downloaded_into_its_own_folder_and_used(env):
    downloads, separations, temp = env
    _, reused = prepare(temp, "https://youtu.be/inst")
    assert not reused
    assert [url for url, _ in downloads] == ["https://youtu.be/inst"]
    assert downloads[0][1] == os.path.join(temp, "official_inst")
    inst_file, inst_id = separations[0]
    assert inst_file == os.path.join(temp, "official_inst", "raw_audio.wav")
    assert inst_id == "youtube:inst"


def test_cached_stems_with_the_same_link_skip_the_download(env):
    downloads, separations, temp = env
    prepare(temp, "https://youtu.be/inst")
    _, reused = prepare(temp, "https://youtu.be/inst")
    assert reused
    assert len(downloads) == 1 and len(separations) == 1


def test_adding_a_link_later_separates_again(env):
    downloads, separations, temp = env
    prepare(temp, None)
    _, reused = prepare(temp, "https://youtu.be/inst")
    assert not reused
    assert [s[1] for s in separations] == [None, "youtube:inst"]
