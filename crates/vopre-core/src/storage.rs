//! Measuring and clearing the caches in the data folder. Everything here blocks.

use std::path::{Path, PathBuf};

use vopre_env::DataDir;

use crate::cache_prune::{self, dir_size};

/// What "clear cache" covers: the per-song caches (always in the data folder), leftovers of
/// interrupted jobs, and old-layout `.cache` folders still sitting in the default song folder
/// (the sidecar moves those into the song cache when it next touches the song).
struct CacheDirs {
    song_cache: PathBuf,
    tmp: PathBuf,
    legacy_songs: PathBuf,
}

fn cache_dirs(data: &DataDir) -> CacheDirs {
    CacheDirs {
        song_cache: data.song_cache(),
        tmp: data.tmp(),
        legacy_songs: data.songs(),
    }
}

/// Size of everything [`clear_cache`] would delete.
pub fn cache_bytes(data: &DataDir) -> u64 {
    measure_cache_bytes(&cache_dirs(data))
}

/// Delete all caches; returns the bytes left.
pub fn clear_cache(data: &DataDir) -> u64 {
    let dirs = cache_dirs(data);
    remove_cache_dirs(&dirs);
    measure_cache_bytes(&dirs)
}

/// Trim the song cache to `limit_mb` (0: no limit), and empty `tmp` when `clear_tmp` is set (only
/// safe while no job runs). `keep` is the name of the song that is open; its cache stays. Returns
/// how many songs were deleted and the cache bytes left.
pub fn auto_clean(
    data: &DataDir,
    limit_mb: u32,
    clear_tmp: bool,
    keep: Option<&str>,
) -> (usize, u64) {
    let dirs = cache_dirs(data);
    if clear_tmp {
        clear_dir(&dirs.tmp);
    }
    let removed = if limit_mb == 0 {
        0
    } else {
        let limit = cache_prune::limit_bytes(limit_mb);
        cache_prune::prune_song_cache(&dirs.song_cache, limit, keep)
    };
    (removed, measure_cache_bytes(&dirs))
}

fn legacy_song_caches(songs_dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(songs_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join(".cache"))
        .filter(|cache| cache.is_dir())
}

fn measure_cache_bytes(dirs: &CacheDirs) -> u64 {
    legacy_song_caches(&dirs.legacy_songs)
        .map(|cache| dir_size(&cache))
        .fold(
            dir_size(&dirs.song_cache).saturating_add(dir_size(&dirs.tmp)),
            u64::saturating_add,
        )
}

/// Empty a folder but keep it (the sidecar expects it to exist).
fn clear_dir(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = entry.path();
        if p.is_dir() {
            let _ = std::fs::remove_dir_all(p);
        } else {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn remove_cache_dirs(dirs: &CacheDirs) {
    clear_dir(&dirs.tmp);
    clear_dir(&dirs.song_cache);
    for cache in legacy_song_caches(&dirs.legacy_songs) {
        let _ = std::fs::remove_dir_all(cache);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_measure_and_cleanup_preserve_song_exports() {
        let root =
            std::env::temp_dir().join(format!("vopre-settings-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dirs = CacheDirs {
            song_cache: root.join("cache").join("songs"),
            tmp: root.join("tmp"),
            legacy_songs: root.join("songs"),
        };
        let song_cache = dirs.song_cache.join("demo");
        let legacy_cache = dirs.legacy_songs.join("old").join(".cache");
        std::fs::create_dir_all(&song_cache).unwrap();
        std::fs::create_dir_all(&legacy_cache).unwrap();
        std::fs::create_dir_all(&dirs.tmp).unwrap();

        let export_file = dirs.legacy_songs.join("old").join("01_Instrumental.wav");
        std::fs::write(&export_file, vec![1u8; 10]).unwrap();
        std::fs::write(song_cache.join("stem.flac"), vec![2u8; 25]).unwrap();
        std::fs::write(legacy_cache.join("meta.json"), vec![4u8; 5]).unwrap();
        std::fs::write(dirs.tmp.join("partial.bin"), vec![3u8; 15]).unwrap();

        assert_eq!(measure_cache_bytes(&dirs), 45);
        remove_cache_dirs(&dirs);
        assert_eq!(measure_cache_bytes(&dirs), 0);
        assert!(export_file.is_file());
        assert!(!song_cache.exists());
        assert!(!legacy_cache.exists());
        assert!(dirs.song_cache.is_dir() && dirs.tmp.is_dir());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn auto_clean_empties_tmp_only_when_asked() {
        let root = std::env::temp_dir().join(format!("vopre-auto-clean-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = DataDir::open(&root).unwrap();
        for (dir, bytes) in [(data.tmp(), 5), (data.song_cache().join("demo"), 20)] {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("file.bin"), vec![0u8; bytes]).unwrap();
        }
        assert_eq!(auto_clean(&data, 0, false, None), (0, 25));
        assert_eq!(auto_clean(&data, 200, true, None), (0, 20));
        assert_eq!(cache_bytes(&data), 20);
        assert_eq!(clear_cache(&data), 0);
        let _ = std::fs::remove_dir_all(&root);
    }
}
