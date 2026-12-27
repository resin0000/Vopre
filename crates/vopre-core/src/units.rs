//! Human-readable sizes and durations. Numbers are not localized (see the i18n guide); the
//! unit symbols are the same in every UI language.

use std::time::Duration;

/// `1536` → `1.5 KB`, `1_181_116_006` → `1.1 GB`. Binary multiples, as file managers show.
pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut value = n as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// An approximate size given in MB (as the model catalog does), e.g. `1130` → `1.1 GB`.
pub fn megabytes(mb: u64) -> String {
    bytes(mb.saturating_mul(1024 * 1024))
}

/// `65 s` → `1:05`, `3725 s` → `1:02:05`.
pub fn elapsed(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Percentage for a progress bar (0–100); 0 when the total is unknown.
pub fn percent(done: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        ((done as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1023 B");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(bytes(250 * 1024 * 1024), "250 MB");
        assert_eq!(megabytes(1130), "1.1 GB");
        assert_eq!(megabytes(0), "0 B");
    }

    #[test]
    fn durations() {
        assert_eq!(elapsed(Duration::from_secs(5)), "0:05");
        assert_eq!(elapsed(Duration::from_secs(65)), "1:05");
        assert_eq!(elapsed(Duration::from_secs(3725)), "1:02:05");
    }

    #[test]
    fn percentages() {
        assert_eq!(percent(0, 0), 0.0);
        assert_eq!(percent(50, 200), 25.0);
        assert_eq!(percent(300, 200), 100.0);
    }
}
