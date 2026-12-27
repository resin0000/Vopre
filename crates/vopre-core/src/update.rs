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
    /// The new version is in place of this one: the executable to start. Nothing more can be
    /// installed until then, as the files can be swapped only once while the app runs.
    pub installed: Option<PathBuf>,
}

impl UpdateState {
    /// The app looked for a newer release by itself when it started. The user may have begun another
    /// check since, which goes on, or an install.
    pub fn found_at_start(&mut self, found: Option<ReleaseUpdate>) {
        if found.is_some() && !self.is_settled() {
            self.available = found;
        }
    }

    /// `available` names what is being installed, or is installed already: it has to stay.
    fn is_settled(&self) -> bool {
        self.installing.is_some() || self.installed.is_some()
    }

    /// Returns `false` when a check is already running, or an install, or after one.
    pub fn begin_check(&mut self) -> bool {
        if self.checking || self.is_settled() {
            return false;
        }
        self.checking = true;
        self.up_to_date = false;
        true
    }

    /// It may have begun before an install that runs now, or has ended since.
    pub fn finish_check(&mut self, found: Option<ReleaseUpdate>) {
        self.checking = false;
        if self.is_settled() {
            return;
        }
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
            && self.installed.is_none()
    }

    /// Returns what to pass to [`download_and_apply`], or `None` when there is nothing to
    /// install or it can't be done now.
    pub fn begin_install(&mut self, job_busy: bool) -> Option<UpdateAsset> {
        let asset = self.available.as_ref()?.installer.clone()?;
        if self.is_settled() || job_busy {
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

    /// `installed` is what [`download_and_apply`] returned, `None` when it failed.
    pub fn finish_install(&mut self, installed: Option<PathBuf>) {
        self.installing = None;
        self.install_failed = installed.is_none();
        self.installed = installed;
    }

    /// What closing the app would cut short. Not an update that is installed: the next start is the
    /// new version.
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

    /// With an update that can be installed.
    fn found() -> UpdateState {
        UpdateState {
            available: Some(release(true)),
            ..UpdateState::default()
        }
    }

    fn newer() -> Option<ReleaseUpdate> {
        Some(ReleaseUpdate {
            version: "9.1.0".into(),
            ..release(true)
        })
    }

    #[test]
    fn a_check_that_ends_during_an_install_only_ends() {
        for result in [None, newer()] {
            let mut u = found();
            assert!(u.begin_check());
            assert!(u.begin_install(false).is_some());
            u.finish_check(result);
            assert!(!u.checking && !u.up_to_date);
            assert_eq!(u.available, Some(release(true)));
            assert_eq!(u.installing, Some(0));
            assert!(!u.begin_check(), "no new one until the install ends");
            u.finish_install(None);
            assert!(u.begin_check());
        }
    }

    #[test]
    fn an_installed_update_only_waits_for_the_restart() {
        for result in [None, newer()] {
            let mut u = found();
            assert!(u.begin_check());
            assert!(u.begin_install(false).is_some());
            u.finish_install(Some("vopre.exe".into()));
            assert_eq!((u.installing, u.unfinished()), (None, None));
            assert!(!u.install_failed && !u.can_install());
            u.found_at_start(result.clone());
            u.finish_check(result);
            assert!(!u.checking && !u.up_to_date);
            assert_eq!(
                u.available,
                Some(release(true)),
                "it names what is installed"
            );
            assert!(!u.begin_check());
            assert_eq!(u.begin_install(false), None);
            assert_eq!(u.installed, Some("vopre.exe".into()));
        }
    }

    #[test]
    fn the_check_at_start_leaves_an_install_and_another_check_alone() {
        for result in [None, newer()] {
            let mut u = found();
            assert!(u.begin_install(false).is_some());
            u.found_at_start(result);
            assert_eq!(u.available, Some(release(true)));
        }
        let mut u = UpdateState::default();
        assert!(u.begin_check());
        u.found_at_start(None);
        assert!(u.checking && !u.up_to_date && u.available.is_none());
        u.found_at_start(newer());
        assert!(u.checking);
        assert_eq!(u.available, newer());
        u.found_at_start(None);
        assert_eq!(u.available, newer());
        assert!(u.begin_install(false).is_some());
        u.found_at_start(Some(release(true)));
        assert!(u.checking);
        assert_eq!(u.available, newer());
    }

    #[test]
    fn a_check_keeps_an_update_found_before() {
        let mut u = found();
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
        let mut u = found();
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
        u.finish_install(None);
        assert_eq!((u.installing, u.unfinished()), (None, None));
        assert!(!u.can_install());
    }
}
