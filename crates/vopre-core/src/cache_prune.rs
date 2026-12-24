//! Automatic song-cache cleanup: keep `cache/songs` under a size limit by deleting the songs
//! used longest ago. The sidecar touches `<song>/.last_used` whenever a job uses a song; caches
//! made before that file existed fall back to `meta.json` and then the folder itself.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Marker file the sidecar touches when a job uses a song's cache.
const LAST_USED: &str = ".last_used";

/// Limits offered in Settings, in MB; 0 turns automatic cleanup off.
pub const CACHE_LIMIT_CHOICES_MB: [u32; 6] = [0, 200, 500, 1024, 2048, 5120];
pub const DEFAULT_CACHE_LIMIT_MB: u32 = 200;

/// "500 MB", "1 GB", … for the Settings buttons.
pub fn limit_label(limit_mb: u32) -> String {
    if limit_mb >= 1024 && limit_mb.is_multiple_of(1024) {
        format!("{} GB", limit_mb / 1024)
    } else {
        format!("{limit_mb} MB")
    }
}

pub fn limit_bytes(limit_mb: u32) -> u64 {
    u64::from(limit_mb) * 1024 * 1024
}

pub fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                total = total.saturating_add(dir_size(&p));
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn last_used(dir: &Path) -> SystemTime {
    [
        dir.join(LAST_USED),
        dir.join("meta.json"),
        dir.to_path_buf(),
    ]
    .iter()
    .filter_map(|p| p.metadata().ok()?.modified().ok())
    .max()
    .unwrap_or(UNIX_EPOCH)
}

/// Delete the least recently used songs until `song_cache` is at most `limit` bytes. The most
/// recently used song is always kept, even when it alone is over the limit, so the song just
/// processed can still be redone. So is `keep`, the name of the song that is open. Returns how
/// many songs were deleted.
pub fn prune_song_cache(song_cache: &Path, limit: u64, keep: Option<&str>) -> usize {
    let mut songs: Vec<(SystemTime, u64, PathBuf)> = std::fs::read_dir(song_cache)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| p.is_dir())
        .map(|p| (last_used(&p), dir_size(&p), p))
        .collect();
    let mut total: u64 = songs.iter().map(|(_, size, _)| size).sum();
    if total <= limit {
        return 0;
    }
    // Newest first; drop from the end (oldest), never the first one.
    songs.sort_by_key(|s| std::cmp::Reverse(s.0));
    let mut removed = 0;
    while total > limit && songs.len() > 1 {
        let (_, size, path) = songs.pop().expect("len > 1");
        if keep.is_some() && path.file_name().and_then(|name| name.to_str()) == keep {
            continue;
        }
        match std::fs::remove_dir_all(&path) {
            Ok(()) => {
                total = total.saturating_sub(size);
                removed += 1;
            }
            Err(err) => log::warn!("could not remove {}: {err}", path.display()),
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn song(root: &Path, name: &str, bytes: usize, age_secs: u64) {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("stems")).unwrap();
        std::fs::write(dir.join("stems").join("a.flac"), vec![0u8; bytes]).unwrap();
        let marker = dir.join(LAST_USED);
        let file = std::fs::File::create(&marker).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(age_secs))
            .unwrap();
    }

    #[test]
    fn deletes_oldest_until_under_limit_and_keeps_newest() {
        let root = std::env::temp_dir().join(format!("vopre-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        song(&root, "old", 400, 300);
        song(&root, "mid", 400, 200);
        song(&root, "new", 400, 100);

        assert_eq!(prune_song_cache(&root, 10_000, None), 0);
        assert_eq!(prune_song_cache(&root, 900, None), 1);
        assert!(!root.join("old").exists());
        assert!(root.join("mid").exists() && root.join("new").exists());

        // Even a limit smaller than one song keeps the newest.
        assert_eq!(prune_song_cache(&root, 10, None), 1);
        assert!(root.join("new").exists());
        assert!(!root.join("mid").exists());

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_open_song_is_kept() {
        let root = std::env::temp_dir().join(format!("vopre-prune-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (name, age) in [("open", 300), ("mid", 200), ("new", 100)] {
            song(&root, name, 400, age);
            // The folder's own time counts too: keep the three apart.
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(prune_song_cache(&root, 10, Some("open")), 1);
        assert!(root.join("open").exists() && root.join("new").exists());
        assert!(!root.join("mid").exists());
        assert_eq!(prune_song_cache(&root, 10, Some("gone")), 1);
        assert!(!root.join("open").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn missing_folder_is_fine() {
        let nowhere = Path::new("Z:/no/such/vopre/cache");
        assert_eq!(prune_song_cache(nowhere, 0, None), 0);
    }
}
