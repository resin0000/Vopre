# Sidecar protocol (version 5)

The app talks to the Python sidecar with **JSON-RPC 2.0** over the sidecar's stdin/stdout:
one UTF-8 JSON object per line. Implementations:

- Python server: `sidecar/src/vopre_sidecar/rpc.py` (transport) and `api.py` (methods)
- Rust types: `crates/vopre-protocol`; Rust client: `crates/vopre-sidecar`

Change all three together, and bump `PROTOCOL_VERSION` (both sides) on any incompatible change.

## Streams

| Stream | Use |
|---|---|
| stdin | requests and notifications from the app |
| stdout | responses and notifications from the sidecar, **nothing else** |
| stderr | logs, warnings, tracebacks. The app appends them to `<data>/logs/sidecar.log` and shows them in its debug view |

Before importing anything, the sidecar keeps private copies of fd 0 and fd 1 for the protocol,
points fd 1 at stderr and fd 0 at NUL (including the Windows standard handles). So `print()`,
native libraries and child processes such as ffmpeg can neither corrupt the stream nor read from it.

## Lifecycle

1. The app starts `python -m vopre_sidecar` (see `vopre_env::sidecar_command` for the environment).
2. `ping` answers right away. Call `initialize` and **wait for its reply** before anything else:
   it imports torch and the model libraries (3 to 60 s). Other methods answer `NOT_INITIALIZED` until then.
3. `shutdown` replies and exits. The sidecar also exits when stdin closes. On Windows the app holds it
   in a Job Object, so the whole process tree dies with the app even after a crash.

Requests run concurrently on a small thread pool. The **exclusive** methods (`job.run`, `songs.delete`) run one
at a time: a second call gets `BUSY` right away rather than waiting in a hidden queue.

## Methods

| Method | Before `initialize` | Exclusive | Params | Result |
|---|---|---|---|---|
| `ping` | ✓ | | – | `"pong"` |
| `initialize` | ✓ | | `{protocol: 5, language?: "zhtw"\|"zhcn"\|"en"\|"ja"\|"ko"}` | engine info, see below |
| `set_language` | ✓ | | `{language}` | `null` |
| `models.catalog` | | | – | every model file and where it comes from, see [Models](#models) |
| `songs.list` | | | – | `{songs: [{name, dir, …}]}`, see [Songs](#songs) |
| `songs.info` | | | `{name, dir?}` (from `songs.list`) | what is known of the song, see [Songs](#songs) |
| `songs.delete` | | ✓ | `{name, dir}` (from `songs.list`, or a job result's `song` and `song_dir`) | `{kept: [file name]}`, see [Songs](#songs) |
| `job.run` | | ✓ | see below | see below |
| `shutdown` | ✓ | | – | `null` |

`initialize` result:

```json
{"protocol": 5, "pid": 1234, "sidecar_version": "0.1.0+0fea0815", "python": "3.11.18",
 "torch": "2.7.1+cu128", "onnxruntime": "1.24.4",
 "device": {"status": "cuda", "use_gpu": true, "gpu_name": "NVIDIA GeForce RTX 5080"},
 "cpu_threads": 16, "paths": {"data": "…", "models": "…", "songs": "…"}, "load_seconds": 2.8}
```

`device.status` is `cuda`, `mps` (Apple Silicon Metal Performance Shaders), `cpu_build` (the CPU
build was installed on purpose) or `no_gpu` (CUDA build but no usable GPU, often an old driver).
`language` sets the language of text the sidecar writes (Song Info, error messages). The job
result's `summary_md` and `key` come in every language (`zhtw`, `zhcn`, `en`, `ja`, `ko`), so a
finished job follows a later language switch. UI text belongs to the app.

`job.run` params:

```json
{"source": {"file": "D:/song.flac"},
 "mode": "separate",
 "sep_mode": "fast",
 "dereverb": "UVR-DeEcho-DeReverb.pth",
 "duet": null,
 "reuse_stem_cache": true,
 "keep_video": false,
 "run_main_midi": true,
 "run_backing_midi": true,
 "use_gpu": true,
 "gpu_limit_pct": 100,
 "output_dir": null,
 "inst_file": null,
 "inst_url": null,
 "lyric": {"enabled": false, "language": "ja", "include_romanization": false, "reference_lyrics": ""},
 "mmo_backing_gain_db": 0.0,
 "mmo_format": "wav",
 "midi": {"game_model_size": "small", "auto_backing_voices": true, "backing_voices": 2,
          "manual_bpm": 0, "remember_bpm": false, "quantize_strength": 0.5, "quantize_mode": "smart", "quantize_grid_div": 4,
          "export_formats": ["dawproject", "rpp", "musicxml"]}}
```

`mode` is `separate` (default: three-stem separation and optional MIDI/exports) or `mmo` (Music Minus
One: mixes Instrumental + Backing Vocal into one file with `mmo_backing_gain_db` and `mmo_format`
`wav` | `flac` | `mp3`, omitting Main Vocal and MIDI). `run_main_midi` and `run_backing_midi`
independently enable lead and harmony MIDI (both default to `true` when omitted, and are ignored in
`mmo` mode). `use_gpu` (default `true`) and `gpu_limit_pct` (`25..100`, default `100`) control GPU
usage and duty-cycle throttling. `output_dir` optionally overrides the base output folder for this
run. `lyric` optionally enables `08_Lyrics.txt` export (and lyric alignment to notes when
`run_main_midi` is `true`, using `language` `zh` | `ja`, `include_romanization` and optional
`reference_lyrics`).

`keep_video` (default `false`), for a `url` source, also writes the video without sound as
`00_Video.mp4` (`<song>_MMO.mp4` in `mmo` mode): up to 1080p H.264, with black frames at the start
for the same lead-in as the stems, and as long as they are. It goes into the `.rpp`, not the
`.dawproject`. A video already in the song folder is remade whenever the lead-in changes. A video
failure is reported in `summary_md` and doesn't fail the job.

The tempo of a `separate` job is the first of: `manual_bpm` when it is 20 or more, the tempo of the MIDI file
that is kept, the song's corrected tempo, the detected one, 120.

A MIDI file is kept when the job makes only one of the two and the folder it writes to already has the other one,
with notes in it. The two have to fit each other and the stems. So the job fails before it writes anything, with a
message for the user, when `manual_bpm` differs from the tempo of the kept file. The stems and the new MIDI get the
lead-in of the kept file; when that isn't known (see `midi_lead_in_sec` in [Songs](#songs)) it is worked out as usual.

The corrected tempo is `"bpm"` in the `.vopre.json` of the song's folder
(20 to 400, anything else is ignored). `remember_bpm` (default `false`) saves `manual_bpm` there once the
job has written everything; a cancelled or failed job leaves it as it was. Choosing the detected tempo
removes the corrected one instead. The corrected tempo is kept when the cache is cleared, goes along
when the song is written to another folder, and applies to any later job for the same source.

`quantize_strength` 0 turns quantizing off (0.8 at most). `quantize_mode` is `smart` (re-notate each
phrase as readable note values; strength sets how simple) or `soft` (pull note starts part of the
way to the grid; strength sets how far). `quantize_grid_div` is the grid per beat: 4 (1/16 notes),
8 (1/32) or 16 (1/64); smart mode refines it by itself for very short notes.

`sep_mode` is `fast`, `balanced`, `quality` (the tiers of `sep_modes`) or `custom`. Custom needs
`"custom_sep": {"vocals": id, "karaoke": id}`, two keys of the catalog's `separators`: `vocals`
is the step 1 model (song → vocals + instrumental) and must have `"vocals"` in its `steps`,
`karaoke` is the step 2 model (vocals → lead + backing) and must have `"karaoke"`. Anything else
is `INVALID_PARAMS` with a message saying which id is wrong and why. Leave `custom_sep` out for
the presets (it is ignored). Cached stems are reused only when they were made by the same two
models (a custom pair equal to a preset counts as that preset).

`dereverb` is step 3, optional: the model that takes reverb off a copy of the lead vocal before
it becomes MIDI (the stems in the result stay as separated; the backing vocal is never de-reverbed,
since de-reverb strips harmony as if it were reverb). It is a key of the
catalog's `separators` with `"dereverb"` in its `steps` (each tier's are in `dereverb_tiers`), or
`null` to turn de-reverb off and make MIDI from the stems as they are. Anything else is
`INVALID_PARAMS`. Leaving the key out uses `UVR-DeEcho-DeReverb.pth`, which is what every job did
before protocol 4. It applies to `{"song": …}` too. The de-reverbed copies are cached per song
and made again when another model is asked for.

`duet` is optional (default `null` = off): `male_female` or `singers`, to also split the vocals into
two singers (the catalog's `duet_models` names the model each needs) and each singer into lead and
harmony with the karaoke model of `sep_mode`. It adds four files to the song folder,
`09_Male_Lead.wav`, `10_Male_Harmony.wav`, `11_Female_Lead.wav`, `12_Female_Harmony.wav`
(`09_Singer1_Lead.wav` … `12_Singer2_Harmony.wav` for `singers`), padded like the other stems; when
main or backing MIDI is enabled, each singer also gets matching `.mid` files (`09_Male_Lead.mid` …
`12_Female_Harmony.mid`), empty for a singer who never sings. The three stems and whole-song MIDI are
unchanged. DAW projects get the four audio stems as muted tracks and any duet MIDI files as tracks.
Making the other mode's files deletes the ones already in the folder. A later job with `null` leaves
them as they are (`preview` lists them only while their lead-in matches). Ignored for `{"song": …}`,
which rewrites the duet files in the folder with its own lead-in, and in `mmo` mode; any other value
is `INVALID_PARAMS`.

`inst_file` / `inst_url` are optional (mutually exclusive): a local path or http(s) YouTube link to
the official instrumental of the same song. It is time-aligned to the source and kept as the
instrumental stem, and its level-matched copy is subtracted from the source before step 1 so the
vocal split is cleaner. Changing it re-separates the song. Ignored for `{"song": …}`; an invalid
path/URL or passing both is `INVALID_PARAMS`.

`source` is exactly one of `{"file": path}`, `{"url": youtube_url}` or `{"song": name, "dir": path}`.
The last one works from cached stems. `dir` is the song's folder from `songs.list`: the job writes there and
nowhere else. Without `dir` (optional) it is the folder the cache remembers. Such a job fails before it writes
anything, with a message for the user, when the stems of that song are gone, when the folder now holds
another song, or when the folder *above* it is missing (an unplugged drive). A song folder that was
deleted is made again. The result holds `song`, `song_dir`, `reused_stems`,
`summary_md`, `bpm`, `key`, `pad_sec`, `backing_voices`,
`stems: {instrumental, main_vocal, backing_vocal}` and `midi: {main_vocal, backing_vocal}`; the paths are absolute.
`summary_md` (Markdown) and `key` are objects with one string per language: `{"zhtw": …, "zhcn": …, "en": …, "ja": …, "ko": …}`.
`bpm` is a string: a detected tempo is rounded to the nearest integer (149.92 → `"150"`), a manual one is kept.
Audio never travels over the protocol, only paths in the data folder.

`preview` lists what the app can play, in display order: `[{kind, path, lead_in_sec}]` with `kind`
`original`, `instrumental`, `main_vocal`, `backing_vocal`, `mmo`, or after a duet separation
`male_lead`, `male_harmony`, `female_lead`, `female_harmony` (`singer1_lead` … `singer2_harmony`). All of them share the timeline of
the output files; `lead_in_sec` is the silence before a file starts on it (the original has no
lead-in of its own). Songs cached before the original was kept have no `original` entry.
Before any work, `job.run` checks that the models it needs are in the models folder: the
`sep_mode` pair or the two `custom_sep` ids (not for `{"song": …}`, which reuses cached stems),
the `dereverb` model when it isn't `null`, `game:<game_model_size>` and `shared`. If any is
missing it fails with `MODELS_MISSING` and
`data: {"missing": [id]}`. In Custom mode without `audio-separator:lists` installed the ids can't be
checked, so the error lists `audio-separator:lists` and both custom ids.

It also fails at the start (-32603, with a message for the user) when the temp folder's or the
output folder's drive has less than 1 GB free.

If a separation model writes something other than one vocal output plus one other output, the
job fails with an internal error whose message (in the session language) names the model and the
files it wrote. Step 1 takes the `(Vocals)` output as vocals and the other as the instrumental
(`(Instrumental)`, `(Other)`, `(No Vocals)`…). Step 2 takes `(Vocals)` as the lead vocal and the
other output as the backing vocals: every karaoke / BVE model audio-separator lists labels them
`Vocals` and `Instrumental`. De-reverb keeps the dry output: `(No Reverb)`, `(noreverb)`,
`(Dry)` or `(No Echo)`; a model without exactly one of those fails the same way.

## Songs

A song is a pair of `name` and `dir`. The name alone isn't enough: two sources can have the same title in
different output folders. New jobs don't add to those: a name that a listed song of another source has,
in any folder, counts as taken (`Song_2`).

`songs.list` has the songs with cached stems, and those whose cache is gone but whose folder has a
`.vopre.json` and at least one finished file, newest first:

```json
{"songs": [{"name": "Song", "dir": "D:/songs/Song", "modified": 1766534400,
            "has_stems": true, "has_midi": true, "has_lyrics": false, "has_mmo": false, "can_redo": true}]}
```

- `modified`: Unix seconds, when the newest finished file was written; without any, the cache's time.
- `has_stems`, `has_midi`, `has_lyrics`, `has_mmo`: at least one such file is in the folder.
- `can_redo`: a job with `{"song": name, "dir": dir}` can run. It needs the cached stems (or a folder from the
  very old versions that kept the raw stems there), and `dir` must be the song's to write to. Also
  false while files that decide this can't be opened; the job then fails with the reason.
- Finished files are looked for in the default songs folder and in the folders of
  `<data>/song_folders.json` (`{"folders": [path], "filled": bool}`). Each job adds the folder it writes to,
  except the default one. The folders of earlier jobs are added from the caches, also those that are missing
  now (an unplugged drive). `filled` says that this is done; it stays false, and the next list tries again, while
  a file that decides it can't be opened, or a missing folder has the same name as the default one (it could belong
  to the data folder this one was copied from). Folders that are missing now are skipped, not removed.
- The same source under the same name in two folders is listed once: the folder the cache remembers while
  it exists, else the one with the newest finished file.
- When the folder above a cached song's is missing (an unplugged drive), the song keeps its `dir`, and
  `can_redo` and `can_delete` are false.
- `songs.list` and `songs.info` also answer during a job. While no job or deletion runs they also tidy up what
  old versions left: they move caches out of song folders and write missing `.vopre.json` files.

The cache folder is found by the name, but belongs to one song only: the one in the folder it remembers
(the default songs folder if it remembers none), unless the `.vopre.json` there names another source.
Another song of the same name has no `original`, no redo, and leaves the cache alone when it is deleted.

`songs.info` describes a song from the files that are in its folder now, without running anything. Without
`dir` it takes the song of this name that has the cache, else the newest one. A song that isn't in
`songs.list` is `INVALID_PARAMS`, here and for `songs.delete`; the message is then text for the user, in the
session language.

```json
{"dir": "…", "bpm": "140", "can_delete": true, "can_redo": true,
 "has_midi": true, "has_main_midi": true, "has_backing_midi": false,
 "lead_in_sec": 0.71, "key": {"zhtw": "…", "zhcn": "…", "en": "A Minor", "ja": "…", "ko": "…"}, "backing_voices": 2,
 "preview": [{"kind": "original", "path": "…", "lead_in_sec": 0.71}]}
```

- `bpm`: the tempo in the newest MIDI file, `""` without one that can be read.
- `can_delete`: whether `songs.delete` would accept the song (songs from old versions have no `.vopre.json`
  until a job writes one).
- `lead_in_sec`, `key`, `backing_voices`: left out when not known. `lead_in_sec` is the silence at the start of
  the finished stems and MIDI. `backing_voices` is what the last job with backing MIDI found (0: no harmony).
- `preview`: as in a job result. With stems and an MMO file in the folder it lists the stems first, then the
  newest MMO file; it is empty when none of them is left. When there are stems but their lead-in isn't
  known, `original` and `mmo` are left out, as they would be out of step.

`songs.delete` removes the files Vopre writes for a song, and its cache when that belongs to it. Files it
didn't write stay, along with the folder, and are returned in `kept`; `.vopre.json` then keeps only the
source and fields it doesn't know. It fails without deleting anything when the folder has no readable
`.vopre.json`, when the folder above it is missing, or when another program holds one of the files open.

`.vopre.json` in a song's folder survives clearing the cache. It holds `source_id`, `bpm` (the corrected
tempo), `lead_in_sec` (of the stems in that folder), `midi_lead_in_sec` (of the MIDI files that the last job
wrote there; missing for songs from before this field and after a job that stopped while it made the MIDI), `key`
(`"A minor"`, the same in every language) and `backing_voices`. Unknown fields are kept. When a song is written to
another folder, `bpm`, `key` and `backing_voices` go along; `lead_in_sec` and `midi_lead_in_sec` don't.

A file that is open elsewhere is tried again for up to 2 seconds before a job or a deletion gives up.

## Models

The sidecar never downloads models (protocol 1 had `models.status`, `models.download` and
`models.progress`; they are gone). The app downloads the files listed by `models.catalog` into
the models folder, then calls `job.run`.

```json
{"sep_modes": {"fast": ["Kim_Vocal_2.onnx", "UVR_MDXNET_KARA_2.onnx"],
               "balanced": ["UVR-MDX-NET-Voc_FT.onnx", "bs_roformer_karaoke_anvuew.ckpt"], "quality": ["…", "…"]},
 "dereverb_tiers": {
   "fast": {"balanced": "UVR-De-Reverb-aufr33-jarredou.pth", "heavy": "UVR-DeEcho-DeReverb.pth"},
   "balanced": {"balanced": "dereverb_mel_band_roformer_less_aggressive_anvuew_sdr_18.8050.ckpt",
                "heavy": "dereverb_mel_band_roformer_anvuew_sdr_19.1729.ckpt"},
   "quality": {"balanced": "…", "heavy": "…"}},
 "duet_models": {"male_female": ["bs_roformer_male_female_by_aufr33_sdr_7.2889.ckpt"],
                 "singers": ["model_mel_band_roformer_ep_0_sdr_7.9319_fixed.ckpt"]},
 "game_sizes": {"small": ["game:small"], "medium": ["game:medium"], "large": ["game:large"]},
 "shared": ["audio-separator:lists", "beat_this", "dettato"],
 "models": {
   "Kim_Vocal_2.onnx": {"name": "Kim Vocal 2", "size_mb": 67, "files": [
     {"url": "https://github.com/nomadkaraoke/python-audio-separator/releases/download/model-configs/Kim_Vocal_2.onnx",
      "mirrors": ["https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/Kim_Vocal_2.onnx"],
      "path": "Kim_Vocal_2.onnx", "size": null, "sha256": "ce74ef3b…"}]},
   "game:small": {"name": "GAME small", "size_mb": 44, "files": [
     {"url": "https://github.com/openvpi/GAME/releases/download/v1.0.3/GAME-1.0.3-small-onnx.zip",
      "path": "GAME-1.0.3-small-onnx.zip", "size": 45676364, "sha256": "00ba0c64…"}],
     "unpacked_dirs": ["GAME-1.0.3-small-onnx"]},
   "…": {}},
 "separators": {
   "UVR_MDXNET_KARA_2.onnx": {"name": "UVR-MDX-NET Karaoke 2", "arch": "MDX",
     "stems": ["instrumental", "vocals"], "sdr": {"instrumental": 14.77, "vocals": 5.43}, "steps": ["karaoke"]},
   "htdemucs_ft.yaml": {"name": "htdemucs_ft", "arch": "Demucs",
     "stems": ["vocals", "drums", "bass", "other"], "sdr": {"vocals": 10.79, "drums": 10.02, "bass": 12.02}, "steps": []},
   "…": {}}}
```

- A job needs `sep_modes[sep_mode] + duet_models[duet] + dereverb + game_sizes[size] + shared`, or for Custom the
  two `custom_sep` ids instead of the `sep_modes` pair; no de-reverb model when `dereverb` is
  `null` (`ModelCatalog::required` in Rust). Before protocol 4 the de-reverb model was in `shared`.
  A model is installed when all its `files` exist. Each file downloads from `url`, then from each
  of `mirrors` (other servers with the same file; may be empty or left out) when one fails.
- `models[id].name` is the display name (for separators the same as `separators[id].name`),
  `arch` its runtime or architecture label (`MDXC`, `ONNX`, `PyTorch`, `Catalog`, …), and
  `role` what jobs use it for (`vocals`, `karaoke`, `dereverb`, `duet`, `transcription`,
  `harmony_transcription`, `beat_detection`, `sep_lists`, `lyric_align`, `lyric_asr`,
  `lyric_g2p`, omitted for download-only separators). Older sidecars leave them out; clients fall
  back to the id and built-in defaults.
- `separators` lists the models the installed audio-separator can load (from
  `Separator.list_supported_model_files`), keyed by model id (its filename; Demucs models by their
  yaml). Every key is also in `models` with its files; `size_mb` is 0 for most (unknown).
  `name` is the display name without the `<Arch> Model:` prefix, `arch` is `VR`, `MDX`, `MDXC`
  (MDX23C and RoFormer) or `Demucs`, `stems` the lower-case output stems (empty when
  audio-separator doesn't say), `sdr` the benchmark SDR per stem when scored.
- UVR's VIP models ("Model VIP" in the display name, meant for UVR's paying subscribers) are left
  out of both `separators` and `models`: they come from a separate repo where some files are gone.
  That leaves about 158 of audio-separator's 169.
- `steps` says which Custom step a model fits, by a heuristic on its name and stems: karaoke /
  BVE models → `["karaoke"]`; de-reverb / de-echo models with one dry stem (`no reverb`,
  `noreverb`, `dry`, `no echo`), or unlisted stems and a de-reverb / de-echo name →
  `["dereverb"]`; two-stem models with a `vocals` stem, or unlisted stems and a
  vocal / instrumental name → `["vocals"]`; de-noise, crowd, single instruments, multi-stem
  Demucs, male/female and similar → `[]` (download only).
- `path` is relative to the models folder, with `/` separators. Download to a temporary name
  and rename when complete. `size` and `sha256` are `null` when unknown; check them when given.
  audio-separator checks the SHA-256 of separation models again when it loads them.
- The separation entries come from the installed audio-separator: the sidecar runs its own
  download lookup without downloading, so the list includes everything it would fetch, such as
  RoFormer yaml configs. `audio-separator:lists` holds the small JSON lists it reads on every model
  load (`download_checks.json`, `vr_model_data.json`, `mdx_model_data.json`).
- Building the catalog needs no network once `download_checks.json` is in the models folder.
  Before that (first run) the sidecar fetches that one list (about 30 KB) into memory to work out
  the file list; it writes nothing.
- GAME files are the official release zips; the engine reads them without unpacking. A folder
  unpacked by an older version (`GAME-1.0.3-small-onnx/`) is still used if present.

## Notifications

| Direction | Method | Params |
|---|---|---|
| app → sidecar | `$/cancel` | `{id}`: the request stops after its current step and fails with `REQUEST_CANCELLED` |
| sidecar → app | `job.progress` | `{request, fraction, stage, step_fraction, song?, song_dir?}` |

`stage` values, in order: `probe_source`, `prepare_audio`, `sep_vocals`, `sep_karaoke`,
`duet`, `dereverb`, `beat_grid`, `analyze_key`, `pad_stems`, `main_midi`, `backing_midi`, `mix_mmo`, `video`, `export`.
Stages can be skipped: separation when cached stems are reused, `dereverb` when de-reverb is off
or its cached copies fit, `beat_grid` and `analyze_key` when the cached analysis is still valid.
The app owns their display text. Clients must ignore notifications and stage values they don't know.

`fraction` is the whole job (0 to 1). `step_fraction` is progress inside `stage` (0 to 1), or
`null` (or absent) for stages that can't measure it. The first message of a stage that measures
progress has `step_fraction: 0`. Those stages are `sep_vocals`, `sep_karaoke`, `duet` and `dereverb`
(audio-separator's chunk loops) and `main_midi` (GAME slices). Messages within a stage are
throttled to about 1 % steps and at most ten a second, and `step_fraction` never goes down.

`song` and `song_dir` are the result's, and are in every message from the moment they are known. The first of
those is sent before the job writes any file of the song, so that the app can close the files it plays. It has
the stage `probe_source`, also for `{"song": …}`.

To stop **now** instead of after the current step, the app kills the process. Every finished
step is cached, so the next run continues from there.

## Errors

| Code | Meaning |
|---|---|
| -32700 / -32600 / -32601 / -32602 | parse error / invalid request / unknown method / bad params. The `message` is in English and not meant for the user, except when `songs.info` or `songs.delete` can't find the song |
| -32603 | the request failed; `data` = `{type, traceback}` when there is one. For causes `job.run` and `songs.delete` know (download, disk space, missing stems, a missing or taken folder, a file in use) `message` is text for the user in the session language, otherwise `Type: text`. For those causes `job.run` also sends the text in every language as `data.messages` (`{"zhtw": …, "zhcn": …, "en": …, "ja": …, "ko": …}`), so a failed job follows a later language switch |
| -32001 | `BUSY`: another exclusive job is running |
| -32002 | `NOT_INITIALIZED` |
| -32003 | `MODELS_MISSING`: `job.run` needs models that aren't installed; `data` = `{missing: [id]}` |
| -32800 | `REQUEST_CANCELLED`; `data` = `{after_stage}` |
