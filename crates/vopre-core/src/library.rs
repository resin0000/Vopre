//! The model library without any UI: the list with its filter and sort order, the selection,
//! what is installed, and the state of a download or delete.
//!
//! A download goes through a [`DownloadQueue`] that [`download_queue`] empties on a thread of its
//! own: [`Library::enqueue`] adds to it at any time.

mod queue;

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use vopre_env::{CancelToken, DataDir};
use vopre_protocol::{ModelCatalog, SepMode};

use crate::closing::Work;
use crate::model_query::{
    ByteTally, Filter, Size, list_order, overall_fraction, selection_total, vocals_sdr,
};

pub use self::queue::{DownloadQueue, download_queue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Arch,
    Stems,
    Sdr,
    Size,
    Status,
}

impl SortBy {
    fn default_descending(self) -> bool {
        matches!(self, Self::Sdr)
    }
}

/// One model as the list shows it; built once from the catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub arch: String,
    pub stems: String,
    pub sdr: Option<f64>,
    /// Presets (Fast / Balanced / Quality) that use this model.
    pub presets: Vec<SepMode>,
}

/// The presets that use the model for separation or de-reverb, fastest first.
pub fn presets_using(catalog: &ModelCatalog, id: &str) -> Vec<SepMode> {
    [SepMode::Fast, SepMode::Balanced, SepMode::Quality]
        .into_iter()
        .filter(|m| {
            catalog
                .sep_modes
                .get(m.as_str())
                .is_some_and(|ids| ids.iter().any(|x| x == id))
                || catalog
                    .dereverb_tiers
                    .get(m.as_str())
                    .is_some_and(|tier| tier.values().any(|x| x == id))
        })
        .collect()
}

/// Reported by [`download_queue`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadEvent {
    Started(String),
    Bytes { done: u64, total: u64 },
    Installed(String),
    Failed(String, String),
}

pub struct Download {
    /// Every model of this download in order: the finished ones, the current one, the waiting ones.
    pub queue: Vec<String>,
    /// What the thread still has to take of `queue`.
    waiting: DownloadQueue,
    /// Models finished or failed so far.
    pub processed: usize,
    pub current: Option<String>,
    pub tally: ByteTally,
    /// Sum of the queued models' sizes, when all are known.
    pub total_bytes: Option<u64>,
    pub cancel: CancelToken,
}

/// How a download ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadOutcome {
    Installed,
    Cancelled,
    Failed(String),
    /// Some models failed; `name` and `detail` are the first one's.
    SomeFailed {
        count: usize,
        name: String,
        detail: String,
    },
}

/// What [`Library::enqueue`] did.
#[derive(Debug)]
#[must_use = "a new download has to be run"]
pub enum Enqueued {
    /// A download starts: run [`download_queue`] with these.
    Start(DownloadQueue, CancelToken),
    /// It waits for its turn.
    Waiting,
    /// It is installed, in the queue already, or the models are in use.
    Refused,
}

/// A model's row in the list, besides its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState<'a> {
    NotInstalled,
    /// In the queue; [`Library::remove_waiting`] takes it out.
    Waiting,
    Downloading,
    /// The last download couldn't get it, and why.
    Failed(&'a str),
    Installed,
    Deleting,
}

/// The running download in numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct DownloadProgress {
    /// The model being downloaded, counted from 1, of `total`.
    pub number: usize,
    pub total: usize,
    /// Its name; `None` between two models.
    pub current: Option<String>,
    /// The current file's bytes, done and total (0: unknown).
    pub file: (u64, u64),
    pub received: u64,
    /// `None` while a size isn't known.
    pub bytes: Option<u64>,
    /// 0 to 1
    pub fraction: f64,
    pub cancelling: bool,
}

pub struct Library {
    pub rows: Vec<Row>,
    /// Indexes into `rows` that pass the filter, in list order.
    pub visible: Vec<usize>,
    /// The clicked column and whether it sorts descending; `None` is the default catalog order.
    pub sort: Option<(SortBy, bool)>,
    /// Call [`Self::apply_filter`] after changing it.
    pub filter: Filter,
    pub installed: HashSet<String>,
    pub sizes: HashMap<String, Size>,
    pub selected: BTreeSet<String>,
    /// Models the last download couldn't get, and why.
    pub failed: BTreeMap<String, String>,
    pub download: Option<Download>,
    /// Added when the running download no longer took any: for the next one.
    late: Vec<String>,
    /// How the last download ended, until it is dismissed or the next one starts.
    outcome: Option<DownloadOutcome>,
    pub deleting: Option<String>,
}

impl Library {
    pub fn new(data: &DataDir, catalog: &ModelCatalog) -> Self {
        let mut this = Self::from_catalog(catalog);
        this.refresh_installed(data, catalog);
        let known = vopre_env::known_sizes(data, catalog, &this.all_ids());
        this.set_known_sizes(&known);
        this.apply_filter(catalog);
        this
    }

    pub(crate) fn from_catalog(catalog: &ModelCatalog) -> Self {
        let mut list: Vec<_> = catalog
            .separators
            .iter()
            .map(|(id, info)| (id.as_str(), info))
            .collect();
        list.sort_by(|a, b| list_order(*a, *b));
        let rows = list
            .into_iter()
            .map(|(id, info)| Row {
                id: id.to_string(),
                name: info.name.clone(),
                arch: info.arch.clone(),
                stems: info.stems.join(", "),
                sdr: vocals_sdr(info),
                presets: presets_using(catalog, id),
            })
            .collect();
        Self {
            rows,
            visible: Vec::new(),
            sort: None,
            filter: Filter::default(),
            installed: HashSet::new(),
            sizes: HashMap::new(),
            selected: BTreeSet::new(),
            failed: BTreeMap::new(),
            download: None,
            late: Vec::new(),
            outcome: None,
            deleting: None,
        }
    }

    // -- data ---------------------------------------------------------------------------

    fn all_ids(&self) -> Vec<&str> {
        self.rows.iter().map(|r| r.id.as_str()).collect()
    }

    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.id == id)
    }

    pub fn display_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.row(id).map_or(id, |r| &r.name)
    }

    pub fn known_size(&self, id: &str) -> Option<u64> {
        match self.sizes.get(id) {
            Some(Size::Known(bytes)) => Some(*bytes),
            _ => None,
        }
    }

    /// Check which models are on disk.
    pub fn refresh_installed(&mut self, data: &DataDir, catalog: &ModelCatalog) {
        let ids = self.all_ids();
        let missing: HashSet<&str> = vopre_env::missing_models(data, catalog, &ids)
            .into_iter()
            .collect();
        let installed = ids
            .into_iter()
            .filter(|id| !missing.contains(id))
            .map(str::to_string)
            .collect();
        self.set_installed(installed, catalog);
    }

    fn set_installed(&mut self, installed: HashSet<String>, catalog: &ModelCatalog) {
        // Installed models can't be selected for download.
        self.selected.retain(|id| !installed.contains(id));
        self.installed = installed;
        if self.filter.installed_only {
            self.apply_filter(catalog);
        }
    }

    fn set_known_sizes(&mut self, known: &BTreeMap<String, u64>) {
        self.sizes = self
            .rows
            .iter()
            .map(|r| {
                let size = known.get(&r.id).map_or(Size::Pending, |b| Size::Known(*b));
                (r.id.clone(), size)
            })
            .collect();
    }

    /// The models whose size still has to be asked from the servers.
    pub fn pending_sizes(&self) -> Vec<String> {
        self.sizes
            .iter()
            .filter(|(_, s)| **s == Size::Pending)
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub fn on_sizes(&mut self, batch: Vec<(String, u64)>) {
        for (id, bytes) in batch {
            self.sizes.insert(id, Size::Known(bytes));
        }
    }

    /// The lookup of `ids` ended: those still pending have no size. A cancelled one leaves them
    /// for the next lookup.
    pub fn finish_size_lookup(&mut self, ids: &[String], result: Result<(), vopre_env::Error>) {
        match result {
            Err(vopre_env::Error::Cancelled) => return,
            Err(err) => log::warn!("model sizes: {err}"),
            Ok(()) => {}
        }
        for id in ids {
            if let Some(s @ Size::Pending) = self.sizes.get_mut(id) {
                *s = Size::Unknown;
            }
        }
    }

    // -- filtering and selection --------------------------------------------------------

    /// Refill `visible` from the filter and the sort order.
    pub fn apply_filter(&mut self, catalog: &ModelCatalog) {
        self.visible = self.filter_rows(catalog);
    }

    fn filter_rows(&self, catalog: &ModelCatalog) -> Vec<usize> {
        let mut indices: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                catalog.separators.get(&row.id).is_some_and(|info| {
                    self.filter
                        .accepts(&row.id, info, self.installed.contains(&row.id))
                })
            })
            .map(|(ix, _)| ix)
            .collect();
        if let Some((by, descending)) = self.sort {
            indices.sort_by(|&a, &b| self.compare(&self.rows[a], &self.rows[b], by, descending));
        }
        indices
    }

    /// Models without the value sorted by come last in either direction.
    fn compare(&self, a: &Row, b: &Row, by: SortBy, descending: bool) -> Ordering {
        let ord = match by {
            SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortBy::Arch => a.arch.cmp(&b.arch),
            SortBy::Stems => a.stems.cmp(&b.stems),
            SortBy::Sdr => match (a.sdr, b.sdr) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
                (None, None) => Ordering::Equal,
            },
            SortBy::Size => match (self.known_size(&a.id), self.known_size(&b.id)) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
                (None, None) => Ordering::Equal,
            },
            // Installed first.
            SortBy::Status => {
                let installed = |r: &Row| self.installed.contains(&r.id);
                installed(b).cmp(&installed(a))
            }
        };
        if descending { ord.reverse() } else { ord }
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    }

    /// A column header was clicked: sort by it, or turn its order around.
    pub fn toggle_sort(&mut self, by: SortBy, catalog: &ModelCatalog) {
        self.sort = Some(match self.sort {
            Some((current, desc)) if current == by => (by, !desc),
            _ => (by, by.default_descending()),
        });
        self.apply_filter(catalog);
    }

    pub fn select(&mut self, id: &str, selected: bool) {
        if selected {
            self.selected.insert(id.to_string());
        } else {
            self.selected.remove(id);
        }
    }

    /// Nothing else is touching the models.
    pub fn can_modify(&self, job_busy: bool) -> bool {
        !job_busy && self.download.is_none() && self.deleting.is_none()
    }

    /// What closing the app would cut short.
    pub fn unfinished(&self) -> Option<Work> {
        let download = self.download.as_ref()?;
        let goes_on = !download.cancel.is_cancelled() || !self.late.is_empty();
        goes_on.then_some(Work::Models)
    }

    // -- download -----------------------------------------------------------------------

    /// Queue the selected models. Returns what to pass to [`download_queue`], or `None` when
    /// nothing is selected or something else is using the models.
    pub fn begin_download(&mut self, job_busy: bool) -> Option<(DownloadQueue, CancelToken)> {
        if !self.can_modify(job_busy) || self.selected.is_empty() {
            return None;
        }
        // In list order, so the progress follows what the user sees.
        let queue: Vec<String> = self
            .rows
            .iter()
            .filter(|r| self.selected.contains(&r.id))
            .map(|r| r.id.clone())
            .collect();
        self.failed.clear();
        Some(self.start_download(queue))
    }

    fn start_download(&mut self, queue: Vec<String>) -> (DownloadQueue, CancelToken) {
        let waiting = DownloadQueue::new(queue.iter().cloned());
        let cancel = CancelToken::new();
        self.download = Some(Download {
            queue,
            waiting: waiting.clone(),
            processed: 0,
            current: None,
            tally: ByteTally::default(),
            total_bytes: None,
            cancel: cancel.clone(),
        });
        self.count_bytes();
        self.outcome = None;
        (waiting, cancel)
    }

    /// The size of the download, after its queue changed.
    fn count_bytes(&mut self) {
        if let Some(download) = &mut self.download {
            // The finished ones count what they really were, also those that failed half way.
            let left = download.queue.iter().skip(download.processed);
            let left = selection_total(left, &self.sizes);
            download.total_bytes =
                (left.unknown == 0).then_some(download.tally.finished() + left.bytes);
        }
    }

    /// Whether a model can be added to the queue now.
    pub fn can_enqueue(&self, job_busy: bool) -> bool {
        !job_busy && self.deleting.is_none()
    }

    /// Download `id`: now, or after the ones before it.
    pub fn enqueue(&mut self, id: &str, job_busy: bool) -> Enqueued {
        let wanted = matches!(
            self.row_state(id),
            RowState::NotInstalled | RowState::Failed(_)
        );
        if !wanted || !self.can_enqueue(job_busy) {
            return Enqueued::Refused;
        }
        let Some(download) = &mut self.download else {
            self.failed.clear();
            let (queue, cancel) = self.start_download(vec![id.to_string()]);
            return Enqueued::Start(queue, cancel);
        };
        if !download.cancel.is_cancelled() && download.waiting.add(id) {
            download.queue.push(id.to_string());
            self.count_bytes();
        } else {
            // The thread is done, but `finish_download` hasn't been called yet.
            self.late.push(id.to_string());
        }
        self.failed.remove(id);
        Enqueued::Waiting
    }

    /// Take a waiting model out of the queue. Returns `false` when its download has begun.
    pub fn remove_waiting(&mut self, id: &str) -> bool {
        if let Some(at) = self.late.iter().position(|x| x == id) {
            self.late.remove(at);
            return true;
        }
        let Some(download) = &mut self.download else {
            return false;
        };
        let removed = download.waiting.remove(id);
        if removed {
            if let Some(at) = download.queue.iter().rposition(|x| x == id) {
                download.queue.remove(at);
            }
            self.count_bytes();
        }
        removed
    }

    /// Stop the download and forget the models that wait.
    pub fn cancel_download(&mut self) {
        self.late.clear();
        if let Some(download) = &mut self.download {
            download.cancel.cancel();
            download.waiting.close();
        }
    }

    pub fn row_state(&self, id: &str) -> RowState<'_> {
        if self.deleting.as_deref() == Some(id) {
            return RowState::Deleting;
        }
        if self.installed.contains(id) {
            return RowState::Installed;
        }
        if self.late.iter().any(|x| x == id) {
            return RowState::Waiting;
        }
        if let Some(download) = &self.download {
            // A model that failed can be in the queue a second time.
            let at = download.queue.iter().rposition(|x| x == id);
            match at {
                Some(at) if at == download.processed => return RowState::Downloading,
                Some(at) if at > download.processed && !download.cancel.is_cancelled() => {
                    return RowState::Waiting;
                }
                _ => {}
            }
        }
        match self.failed.get(id) {
            Some(why) => RowState::Failed(why),
            None => RowState::NotInstalled,
        }
    }

    pub fn download_progress(&self) -> Option<DownloadProgress> {
        let download = self.download.as_ref()?;
        let total = download.queue.len();
        let (tally, bytes) = (&download.tally, download.total_bytes);
        let current = download.current.as_deref();
        Some(DownloadProgress {
            number: (download.processed + 1).min(total),
            total,
            current: current.map(|id| self.display_name(id).to_string()),
            file: tally.file(),
            received: tally.done().min(bytes.unwrap_or(u64::MAX)),
            bytes,
            fraction: overall_fraction(tally, bytes, download.processed, total),
            cancelling: download.cancel.is_cancelled(),
        })
    }

    /// How the last download ended, until it is dismissed.
    pub fn outcome(&self) -> Option<&DownloadOutcome> {
        self.outcome.as_ref()
    }

    /// The failed models keep their reason in the list.
    pub fn dismiss_outcome(&mut self) {
        self.outcome = None;
    }

    /// Call it right after [`Self::finish_download`]: models that were added too late for that
    /// download start the next one. Run [`download_queue`] with what it returns.
    pub fn next_download(&mut self) -> Option<(DownloadQueue, CancelToken)> {
        if self.late.is_empty() || self.download.is_some() {
            return None;
        }
        let queue = std::mem::take(&mut self.late);
        Some(self.start_download(queue))
    }

    /// Returns whether a model was installed.
    pub fn on_download_events(&mut self, batch: Vec<DownloadEvent>) -> bool {
        let mut changed = false;
        for event in batch {
            let size = match &event {
                DownloadEvent::Installed(id) => self.known_size(id),
                _ => None,
            };
            let Some(download) = &mut self.download else {
                break;
            };
            match event {
                DownloadEvent::Started(id) => download.current = Some(id),
                DownloadEvent::Bytes { done, total } => {
                    download.tally.on_file_progress(done, total)
                }
                DownloadEvent::Installed(id) => {
                    download.tally.finish_model(size);
                    download.processed += 1;
                    download.current = None;
                    self.selected.remove(&id);
                    self.installed.insert(id);
                    changed = true;
                }
                DownloadEvent::Failed(id, err) => {
                    download.tally.finish_model(None);
                    download.processed += 1;
                    download.current = None;
                    self.failed.insert(id, err);
                }
            }
        }
        changed
    }

    /// [`download_queue`] returned. Call [`Self::refresh_installed`] too, then
    /// [`Self::next_download`].
    pub fn finish_download(&mut self, result: Result<(), vopre_env::Error>) -> DownloadOutcome {
        self.download = None;
        let outcome = self.outcome_of(result);
        self.outcome = Some(outcome.clone());
        outcome
    }

    fn outcome_of(&self, result: Result<(), vopre_env::Error>) -> DownloadOutcome {
        match result {
            Err(vopre_env::Error::Cancelled) => DownloadOutcome::Cancelled,
            Err(err) => DownloadOutcome::Failed(err.to_string()),
            Ok(()) => match self.failed.iter().next() {
                Some((id, err)) => DownloadOutcome::SomeFailed {
                    count: self.failed.len(),
                    name: self.display_name(id).to_string(),
                    detail: err.clone(),
                },
                None => DownloadOutcome::Installed,
            },
        }
    }

    // -- delete -------------------------------------------------------------------------

    /// Returns whether deleting may go on; clear `deleting` when it has ended.
    pub fn begin_delete(&mut self, id: &str, job_busy: bool) -> bool {
        let can = self.can_modify(job_busy);
        if can {
            self.deleting = Some(id.to_string());
        }
        can
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::model_query::StepFilter;

    fn catalog() -> ModelCatalog {
        serde_json::from_value(json!({
            "sep_modes": {"fast": ["a"], "quality": ["a", "b"]},
            "dereverb_tiers": {"balanced": {"heavy": "c"}},
            "game_sizes": {}, "shared": [], "models": {},
            "separators": {
                "a": {"name": "Alpha", "arch": "MDX", "stems": ["vocals"],
                      "sdr": {"vocals": 9.0}, "steps": ["vocals"]},
                "b": {"name": "beta", "arch": "VR", "stems": ["drums"],
                      "sdr": {"vocals": 12.0}, "steps": ["karaoke"]},
                "c": {"name": "Gamma", "arch": "MDX", "stems": [],
                      "sdr": {}, "steps": ["dereverb"]}
            }
        }))
        .unwrap()
    }

    fn library() -> Library {
        let catalog = catalog();
        let mut lib = Library::from_catalog(&catalog);
        lib.set_known_sizes(&BTreeMap::from([("a".into(), 100), ("b".into(), 50)]));
        lib.apply_filter(&catalog);
        lib
    }

    fn shown(lib: &Library) -> Vec<&str> {
        lib.visible.iter().map(|&i| &*lib.rows[i].id).collect()
    }

    #[test]
    fn rows_come_in_catalog_order_with_their_presets() {
        let lib = library();
        assert_eq!(shown(&lib), ["b", "a", "c"]);
        assert_eq!(
            lib.row("a").unwrap().presets,
            [SepMode::Fast, SepMode::Quality]
        );
        assert_eq!(lib.row("c").unwrap().presets, [SepMode::Balanced]);
        assert_eq!(lib.display_name("a"), "Alpha");
        assert_eq!(lib.display_name("gone"), "gone");
    }

    #[test]
    fn sorting_toggles_and_keeps_models_without_a_value_last() {
        let catalog = catalog();
        let mut lib = library();
        lib.toggle_sort(SortBy::Name, &catalog);
        assert_eq!(shown(&lib), ["a", "b", "c"]);
        lib.toggle_sort(SortBy::Name, &catalog);
        assert_eq!(shown(&lib), ["c", "b", "a"]);
        // The score starts with the best.
        lib.toggle_sort(SortBy::Sdr, &catalog);
        assert_eq!(shown(&lib), ["b", "a", "c"]);
        lib.toggle_sort(SortBy::Sdr, &catalog);
        assert_eq!(shown(&lib), ["a", "b", "c"]);
        lib.toggle_sort(SortBy::Size, &catalog);
        assert_eq!(shown(&lib), ["b", "a", "c"]);
        lib.set_installed(HashSet::from(["c".to_string()]), &catalog);
        lib.toggle_sort(SortBy::Status, &catalog);
        assert_eq!(shown(&lib), ["c", "a", "b"]);
    }

    #[test]
    fn filters_and_installed_models() {
        let catalog = catalog();
        let mut lib = library();
        lib.filter.step = StepFilter::Karaoke;
        lib.apply_filter(&catalog);
        assert_eq!(shown(&lib), ["b"]);

        lib.filter = Filter {
            installed_only: true,
            ..Filter::default()
        };
        lib.apply_filter(&catalog);
        assert!(lib.visible.is_empty());
        lib.select("a", true);
        lib.select("b", true);
        lib.set_installed(HashSet::from(["a".to_string()]), &catalog);
        assert_eq!(shown(&lib), ["a"], "the installed filter follows");
        assert_eq!(lib.selected, BTreeSet::from(["b".to_string()]));
    }

    #[test]
    fn size_lookup_marks_the_rest_unknown_unless_cancelled() {
        let mut lib = library();
        let ids = lib.pending_sizes();
        assert_eq!(ids, ["c"]);
        lib.finish_size_lookup(&ids, Err(vopre_env::Error::Cancelled));
        assert_eq!(lib.pending_sizes(), ["c"]);
        lib.finish_size_lookup(&ids, Ok(()));
        assert_eq!(lib.sizes["c"], Size::Unknown);
        lib.on_sizes(vec![("c".into(), 7)]);
        assert_eq!(lib.known_size("c"), Some(7));
    }

    #[test]
    fn download_goes_in_list_order_and_counts_failures() {
        let mut lib = library();
        assert!(lib.begin_download(false).is_none(), "nothing selected");
        lib.select("a", true);
        lib.select("b", true);
        assert!(lib.begin_download(true).is_none(), "a job is running");
        assert!(lib.begin_download(false).is_some());
        let download = lib.download.as_ref().unwrap();
        assert_eq!(download.queue, ["b", "a"]);
        assert_eq!(download.total_bytes, Some(150));
        assert!(!lib.can_modify(false));
        assert_eq!(lib.unfinished(), Some(Work::Models));
        assert!(lib.begin_download(false).is_none(), "already downloading");

        assert!(!lib.on_download_events(vec![
            DownloadEvent::Started("b".into()),
            DownloadEvent::Bytes {
                done: 20,
                total: 50
            },
        ]));
        assert!(lib.on_download_events(vec![
            DownloadEvent::Installed("b".into()),
            DownloadEvent::Started("a".into()),
            DownloadEvent::Failed("a".into(), "404".into()),
        ]));
        let d = lib.download.as_ref().unwrap();
        assert_eq!((d.processed, d.tally.done()), (2, 50));
        assert!(lib.installed.contains("b"));
        assert_eq!(lib.selected, BTreeSet::from(["a".to_string()]));

        assert_eq!(
            lib.finish_download(Ok(())),
            DownloadOutcome::SomeFailed {
                count: 1,
                name: "Alpha".into(),
                detail: "404".into()
            }
        );
        assert!(lib.can_modify(false));
        assert_eq!(lib.unfinished(), None);

        // Trying again forgets the old failure.
        let (_, cancel) = lib.begin_download(false).unwrap();
        assert!(lib.failed.is_empty());
        cancel.cancel();
        assert_eq!(lib.unfinished(), None, "the user stopped it");
        assert_eq!(lib.finish_download(Ok(())), DownloadOutcome::Installed);
        lib.begin_download(false).unwrap();
        assert_eq!(
            lib.finish_download(Err(vopre_env::Error::Cancelled)),
            DownloadOutcome::Cancelled
        );
    }

    /// Empty the queue as the thread would; `during` runs while each model downloads.
    fn run(
        lib: &mut Library,
        queue: &DownloadQueue,
        cancel: &CancelToken,
        during: impl Fn(&mut Library, &str) -> Result<(), vopre_env::Error>,
    ) -> Result<(), vopre_env::Error> {
        let lib = std::cell::RefCell::new(lib);
        let mut report = |event| {
            lib.borrow_mut().on_download_events(vec![event]);
        };
        queue::drain(queue, cancel, &mut report, |id, _| {
            during(&mut lib.borrow_mut(), id)
        })
    }

    fn start(lib: &mut Library, id: &str) -> (DownloadQueue, CancelToken) {
        match lib.enqueue(id, false) {
            Enqueued::Start(queue, cancel) => (queue, cancel),
            other => panic!("expected a new download, not {other:?}"),
        }
    }

    #[test]
    fn models_join_a_running_download() {
        let mut lib = library();
        assert!(matches!(lib.enqueue("a", true), Enqueued::Refused));
        let (queue, cancel) = start(&mut lib, "a");
        assert_eq!(lib.row_state("a"), RowState::Downloading);
        let result = run(&mut lib, &queue, &cancel, |lib, id| {
            if id == "a" {
                assert!(matches!(lib.enqueue("b", false), Enqueued::Waiting));
                assert!(matches!(lib.enqueue("b", false), Enqueued::Refused));
                assert!(matches!(lib.enqueue("a", false), Enqueued::Refused));
                assert_eq!(lib.row_state("b"), RowState::Waiting);
                let progress = lib.download_progress().unwrap();
                assert_eq!((progress.number, progress.total), (1, 2));
                assert_eq!(progress.bytes, Some(150), "the size follows");
                assert_eq!(progress.current.as_deref(), Some("Alpha"));
            }
            Ok(())
        });
        assert_eq!(lib.finish_download(result), DownloadOutcome::Installed);
        assert!(lib.next_download().is_none());
        assert_eq!(lib.row_state("b"), RowState::Installed);
        assert!(matches!(lib.enqueue("b", false), Enqueued::Refused));
        assert_eq!(lib.outcome(), Some(&DownloadOutcome::Installed));
        lib.dismiss_outcome();
        assert_eq!(lib.outcome(), None);
    }

    #[test]
    fn a_model_added_as_the_download_ends_starts_the_next_one() {
        let mut lib = library();
        let (queue, cancel) = start(&mut lib, "a");
        let result = run(&mut lib, &queue, &cancel, |_, _| Ok(()));
        // The thread is done, but the library doesn't know yet.
        assert!(matches!(lib.enqueue("b", false), Enqueued::Waiting));
        assert_eq!(lib.row_state("b"), RowState::Waiting);
        assert!(matches!(lib.enqueue("b", false), Enqueued::Refused));
        assert!(lib.next_download().is_none(), "one at a time");
        lib.finish_download(result);
        let (queue, cancel) = lib.next_download().unwrap();
        assert_eq!(lib.outcome(), None);
        let result = run(&mut lib, &queue, &cancel, |_, _| Ok(()));
        assert_eq!(lib.finish_download(result), DownloadOutcome::Installed);
        assert_eq!(lib.row_state("b"), RowState::Installed);
        assert!(lib.next_download().is_none());
    }

    #[test]
    fn a_waiting_model_can_be_taken_out() {
        let mut lib = library();
        assert!(!lib.remove_waiting("a"));
        let (queue, cancel) = start(&mut lib, "a");
        let result = run(&mut lib, &queue, &cancel, |lib, id| {
            assert_eq!(id, "a", "the other one was taken out");
            assert!(matches!(lib.enqueue("b", false), Enqueued::Waiting));
            assert!(lib.remove_waiting("b"));
            assert!(!lib.remove_waiting("a"), "already downloading");
            assert_eq!(lib.row_state("b"), RowState::NotInstalled);
            let progress = lib.download_progress().unwrap();
            assert_eq!((progress.total, progress.bytes), (1, Some(100)));
            Ok(())
        });
        // Nor is one that came too late kept against the user's will.
        assert!(matches!(lib.enqueue("b", false), Enqueued::Waiting));
        assert!(lib.remove_waiting("b"));
        lib.finish_download(result);
        assert!(lib.next_download().is_none());
    }

    #[test]
    fn a_failed_model_can_be_tried_again_in_the_same_download() {
        let mut lib = library();
        let tries = std::cell::Cell::new(0);
        let (queue, cancel) = start(&mut lib, "a");
        let result = run(&mut lib, &queue, &cancel, |lib, id| {
            if id == "a" {
                tries.set(tries.get() + 1);
                if tries.get() == 1 {
                    assert!(matches!(lib.enqueue("b", false), Enqueued::Waiting));
                    return Err(vopre_env::Error::Unsupported("404".into()));
                }
            } else {
                assert_eq!(lib.row_state("a"), RowState::Failed("404"));
                assert!(matches!(lib.enqueue("a", false), Enqueued::Waiting));
                assert_eq!(lib.row_state("a"), RowState::Waiting);
            }
            Ok(())
        });
        assert_eq!(tries.get(), 2);
        assert_eq!(lib.finish_download(result), DownloadOutcome::Installed);

        // One that stays failed is named, and doesn't stop the others.
        let mut lib = library();
        let (queue, cancel) = start(&mut lib, "a");
        assert!(matches!(lib.enqueue("b", false), Enqueued::Waiting));
        let result = run(&mut lib, &queue, &cancel, |_, id| match id {
            "a" => Err(vopre_env::Error::Unsupported("404".into())),
            _ => Ok(()),
        });
        let outcome = lib.finish_download(result);
        assert!(matches!(
            outcome,
            DownloadOutcome::SomeFailed { count: 1, .. }
        ));
        assert_eq!(lib.row_state("a"), RowState::Failed("404"));
        assert_eq!(lib.row_state("b"), RowState::Installed);
        let _ = start(&mut lib, "a");
        assert_eq!(lib.row_state("a"), RowState::Downloading);
    }

    #[test]
    fn cancelling_drops_everything_that_waits() {
        let mut lib = library();
        let (queue, cancel) = start(&mut lib, "a");
        let result = run(&mut lib, &queue, &cancel, |lib, id| {
            assert_eq!(id, "a");
            assert!(matches!(lib.enqueue("b", false), Enqueued::Waiting));
            lib.cancel_download();
            assert_eq!(lib.row_state("b"), RowState::NotInstalled);
            assert!(lib.download_progress().unwrap().cancelling);
            assert_eq!(lib.unfinished(), None);
            // Changed their mind: that is a new download.
            assert!(matches!(lib.enqueue("c", false), Enqueued::Waiting));
            assert_eq!(lib.unfinished(), Some(Work::Models));
            Err(vopre_env::Error::Cancelled)
        });
        assert_eq!(lib.finish_download(result), DownloadOutcome::Cancelled);
        assert!(lib.next_download().is_some());
        assert_eq!(lib.download.as_ref().unwrap().queue, ["c"]);
        lib.cancel_download();
        lib.finish_download(Err(vopre_env::Error::Cancelled));
        assert!(lib.next_download().is_none());
    }

    #[test]
    fn deleting_blocks_everything_else() {
        let mut lib = library();
        assert!(!lib.begin_delete("a", true));
        assert!(lib.begin_delete("a", false));
        assert!(!lib.begin_delete("b", false));
        assert_eq!(lib.row_state("a"), RowState::Deleting);
        assert!(matches!(lib.enqueue("b", false), Enqueued::Refused));
        lib.select("b", true);
        assert!(lib.begin_download(false).is_none());
        lib.deleting = None;
        assert!(lib.can_modify(false));
    }
}
