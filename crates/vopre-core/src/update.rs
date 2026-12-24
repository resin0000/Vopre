//! Checking for and installing a new version of the app, as Settings shows it.

use std::path::PathBuf;

use vopre_env::{CancelToken, Progress, ReleaseUpdate, UpdateAsset};

use crate::closing::Work;

#[derive(Debug, Default)]
pub struct UpdateState {
    pub available: Option<ReleaseUpdate>,
    pub checking: bool,
    /// The last check found nothing newer.
    pub up_to_date: bool,
    /// Download progress (0–100) while an update is being installed.
    pub installing: Option<u8>,
    /// Installing failed (e.g. the app folder isn't writable), so offer the release page instead.
    pub install_failed: bool,
}

impl UpdateState {
    pub fn new(available: Option<ReleaseUpdate>) -> Self {
        Self {
            available,
            ..Self::default()
        }
    }

    /// Returns `false` when a check is already running.
    pub fn begin_check(&mut self) -> bool {
        if self.checking {
            return false;
        }
        self.checking = true;
        self.up_to_date = false;
        true
    }

    pub fn finish_check(&mut self, found: Option<ReleaseUpdate>) {
        self.checking = false;
        if found.is_some() {
            self.available = found;
        } else {
            self.up_to_date = true;
        }
    }

    pub fn can_install(&self) -> bool {
        self.available
            .as_ref()
            .is_some_and(|u| u.installer.is_some())
            && !self.install_failed
    }

    /// Returns what to pass to [`download_and_apply`], or `None` when there is nothing to
    /// install or it can't be done now.
    pub fn begin_install(&mut self, job_busy: bool) -> Option<UpdateAsset> {
        let asset = self.available.as_ref()?.installer.clone()?;
        if self.installing.is_some() || job_busy {
            return None;
        }
        self.installing = Some(0);
        self.install_failed = false;
        Some(asset)
    }

    pub fn on_install_progress(&mut self, batch: Vec<Progress>) {
        for p in batch {
            if let Progress::Download { done, total, .. } = p
                && total > 0
            {
                self.installing = Some((done.min(total) * 100 / total) as u8);
            }
        }
    }

    pub fn finish_install(&mut self, ok: bool) {
        self.installing = None;
        self.install_failed = !ok;
    }

    /// What closing the app would cut short.
    pub fn unfinished(&self) -> Option<Work> {
        self.installing.map(|_| Work::Update)
    }
}

/// Blocking: download the new version and swap it in. Returns the executable to start.
pub fn download_and_apply(
    asset: &UpdateAsset,
    report: &mut dyn FnMut(Progress),
) -> Result<PathBuf, vopre_env::Error> {
    let new_exe = vopre_env::download_update(asset, &CancelToken::new(), report)?;
    Ok(vopre_env::apply_update(&new_exe)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(installer: bool) -> ReleaseUpdate {
        ReleaseUpdate {
            version: "9.0.0".into(),
            url: "https://example.com".into(),
            installer: installer.then(|| UpdateAsset {
                url: "https://example.com/vopre.exe".into(),
                size: 1,
                sha256_url: "https://example.com/vopre.exe.sha256".into(),
            }),
        }
    }

    #[test]
    fn a_check_keeps_an_update_found_before() {
        let mut u = UpdateState::new(Some(release(true)));
        assert!(u.begin_check());
        assert!(!u.begin_check());
        u.finish_check(None);
        assert!(u.up_to_date && u.available.is_some());
        assert!(u.begin_check());
        assert!(!u.up_to_date);
        u.finish_check(Some(release(false)));
        assert!(!u.can_install(), "only the release page is offered");
        assert_eq!(u.begin_install(false), None);
    }

    #[test]
    fn installing_waits_for_the_job_and_falls_back_after_a_failure() {
        let mut u = UpdateState::new(Some(release(true)));
        assert_eq!(u.begin_install(true), None);
        assert!(u.begin_install(false).is_some());
        assert_eq!(u.begin_install(false), None);
        let bytes = |done, total| Progress::Download {
            what: "vopre.exe".into(),
            done,
            total,
        };
        u.on_install_progress(vec![bytes(1, 4)]);
        assert_eq!(u.installing, Some(25));
        u.on_install_progress(vec![bytes(1, 0), bytes(9, 4)]);
        assert_eq!(u.installing, Some(100));
        assert!(u.can_install());
        assert_eq!(u.unfinished(), Some(Work::Update));
        u.finish_install(false);
        assert_eq!((u.installing, u.unfinished()), (None, None));
        assert!(!u.can_install());
    }
}
