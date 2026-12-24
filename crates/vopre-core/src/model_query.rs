//! The model library's logic without any UI: which models a search and the filters show, in
//! what order, what a selection adds up to, and how far a multi-model download has got.

use std::cmp::Ordering;
use std::collections::HashMap;

use vopre_protocol::{SepStep, SeparatorInfo};

/// Which Custom-mode step the listed models fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepFilter {
    #[default]
    All,
    /// Step 1: song → vocals + instrumental.
    Vocals,
    /// Step 2: vocals → lead + backing.
    Karaoke,
    /// Step 3: de-reverb.
    Dereverb,
    /// Fits no step (drums, bass, denoise, ...): download only.
    Other,
}

impl StepFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Vocals,
        Self::Karaoke,
        Self::Dereverb,
        Self::Other,
    ];

    pub fn for_step(step: SepStep) -> Self {
        match step {
            SepStep::Vocals => Self::Vocals,
            SepStep::Karaoke => Self::Karaoke,
            SepStep::Dereverb => Self::Dereverb,
        }
    }

    pub fn accepts(self, steps: &[SepStep]) -> bool {
        match self {
            Self::All => true,
            Self::Vocals => steps.contains(&SepStep::Vocals),
            Self::Karaoke => steps.contains(&SepStep::Karaoke),
            Self::Dereverb => steps.contains(&SepStep::Dereverb),
            Self::Other => steps.is_empty(),
        }
    }
}

/// Does the model match the search text? Every word of `query` must appear (ignoring case)
/// in the name, the id (file name), the architecture or one of the stems. An empty query
/// matches everything.
pub fn matches_query(id: &str, info: &SeparatorInfo, query: &str) -> bool {
    let haystack = format!(
        "{}\n{}\n{}\n{}",
        info.name,
        id,
        info.arch,
        info.stems.join("\n")
    )
    .to_lowercase();
    query
        .split_whitespace()
        .all(|word| haystack.contains(&word.to_lowercase()))
}

/// The benchmark score shown in the list: vocals SDR in dB, when audio-separator has one.
pub fn vocals_sdr(info: &SeparatorInfo) -> Option<f64> {
    info.sdr.get("vocals").copied().filter(|v| v.is_finite())
}

/// List order: best vocals score first, unscored models after, then by name (as
/// `ModelCatalog::separators_for` orders them), then by id so the order is total.
pub fn list_order(a: (&str, &SeparatorInfo), b: (&str, &SeparatorInfo)) -> Ordering {
    let (sa, sb) = (vocals_sdr(a.1), vocals_sdr(b.1));
    match (sa, sb) {
        (Some(x), Some(y)) => y.partial_cmp(&x).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
    .then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()))
    .then_with(|| a.0.cmp(b.0))
}

/// What the list shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub query: String,
    pub step: StepFilter,
    pub installed_only: bool,
}

impl Filter {
    pub fn is_default(&self) -> bool {
        self.query.trim().is_empty() && self.step == StepFilter::All && !self.installed_only
    }

    pub fn accepts(&self, id: &str, info: &SeparatorInfo, installed: bool) -> bool {
        (!self.installed_only || installed)
            && self.step.accepts(&info.steps)
            && matches_query(id, info, &self.query)
    }
}

/// A model's download size as far as the library knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    /// Still being looked up.
    Pending,
    Known(u64),
    /// The server didn't say.
    Unknown,
}

/// What the selected models add up to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SelectionTotal {
    pub count: usize,
    /// Sum of the sizes that are known.
    pub bytes: u64,
    /// How many have no size (yet).
    pub unknown: usize,
}

pub fn selection_total<'a>(
    selected: impl IntoIterator<Item = &'a String>,
    sizes: &HashMap<String, Size>,
) -> SelectionTotal {
    let mut total = SelectionTotal::default();
    for id in selected {
        total.count += 1;
        match sizes.get(id) {
            Some(Size::Known(bytes)) => total.bytes += bytes,
            _ => total.unknown += 1,
        }
    }
    total
}

/// Bytes received during a download of several models, each of one or more files. The
/// downloader reports `done`/`total` per file, restarting at 0 for each file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ByteTally {
    /// Bytes of the models already finished or given up on.
    previous_models: u64,
    /// Bytes of the current model's finished files.
    previous_files: u64,
    file_done: u64,
    file_total: u64,
}

impl ByteTally {
    /// A progress report for the current file.
    pub fn on_file_progress(&mut self, done: u64, total: u64) {
        let new_file = done < self.file_done || (total != self.file_total && self.file_total > 0);
        if new_file {
            self.previous_files += self.file_total.max(self.file_done);
        }
        self.file_done = done;
        self.file_total = total;
    }

    /// The current model is done (installed or failed); `size` is its full size when known.
    /// A failed model counts the bytes it got, so the bar never goes back.
    pub fn finish_model(&mut self, size: Option<u64>) {
        let received = self.previous_files + self.file_done;
        self.previous_models += size.unwrap_or(received).max(received);
        self.previous_files = 0;
        self.file_done = 0;
        self.file_total = 0;
    }

    pub fn done(&self) -> u64 {
        self.previous_models + self.previous_files + self.file_done
    }

    /// Only the models finished or given up on.
    pub fn finished(&self) -> u64 {
        self.previous_models
    }

    /// The current file's progress, for its own bar.
    pub fn file(&self) -> (u64, u64) {
        (self.file_done, self.file_total)
    }
}

/// Overall fraction (0–1) of a multi-model download: by bytes when every size is known,
/// otherwise by models, with the current file filling in its share.
pub fn overall_fraction(
    tally: &ByteTally,
    total_bytes: Option<u64>,
    models_done: usize,
    models_total: usize,
) -> f64 {
    let fraction = match total_bytes {
        Some(total) if total > 0 => tally.done() as f64 / total as f64,
        _ if models_total > 0 => {
            let (done, total) = tally.file();
            let current = if total > 0 {
                done as f64 / total as f64
            } else {
                0.0
            };
            (models_done as f64 + current) / models_total as f64
        }
        _ => 0.0,
    };
    fraction.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        ByteTally, Filter, Size, StepFilter, list_order, matches_query, overall_fraction,
        selection_total,
    };
    use std::collections::HashMap;
    use vopre_protocol::{SepStep, SeparatorInfo};

    fn info(
        name: &str,
        arch: &str,
        stems: &[&str],
        sdr: Option<f64>,
        steps: &[SepStep],
    ) -> SeparatorInfo {
        serde_json::from_value(serde_json::json!({
            "name": name,
            "arch": arch,
            "stems": stems,
            "sdr": sdr.map(|v| BTreeMap::from([("vocals".to_string(), v)])).unwrap_or_default(),
            "steps": steps,
        }))
        .unwrap()
    }

    #[test]
    fn search_matches_name_id_arch_and_stems() {
        let m = info(
            "UVR-MDX-NET Karaoke 2",
            "MDX",
            &["vocals", "instrumental"],
            None,
            &[SepStep::Karaoke],
        );
        let id = "UVR_MDXNET_KARA_2.onnx";
        assert!(matches_query(id, &m, ""));
        assert!(matches_query(id, &m, "   "));
        assert!(matches_query(id, &m, "karaoke"));
        assert!(matches_query(id, &m, "KARA_2"));
        assert!(matches_query(id, &m, "mdx"));
        assert!(matches_query(id, &m, "instrumental"));
        assert!(matches_query(id, &m, "karaoke  onnx"));
        assert!(!matches_query(id, &m, "karaoke roformer"));
        assert!(!matches_query(id, &m, "drums"));
    }

    #[test]
    fn step_and_installed_filters() {
        let vocals = info("A", "MDXC", &[], Some(10.0), &[SepStep::Vocals]);
        let both = info("B", "MDXC", &[], None, &[SepStep::Vocals, SepStep::Karaoke]);
        let other = info("Drums", "Demucs", &["drums"], None, &[]);
        assert!(StepFilter::Vocals.accepts(&both.steps));
        assert!(StepFilter::Karaoke.accepts(&both.steps));
        assert!(!StepFilter::Karaoke.accepts(&vocals.steps));
        assert!(StepFilter::Other.accepts(&other.steps));
        assert!(!StepFilter::Other.accepts(&vocals.steps));
        assert!(StepFilter::All.accepts(&other.steps));
        assert_eq!(StepFilter::for_step(SepStep::Karaoke), StepFilter::Karaoke);
        let dry = info(
            "De-Reverb",
            "VR",
            &["no reverb"],
            None,
            &[SepStep::Dereverb],
        );
        assert!(StepFilter::Dereverb.accepts(&dry.steps));
        assert!(!StepFilter::Other.accepts(&dry.steps));
        assert!(!StepFilter::Dereverb.accepts(&both.steps));
        assert_eq!(
            StepFilter::for_step(SepStep::Dereverb),
            StepFilter::Dereverb
        );

        let f = Filter {
            query: "drum".into(),
            step: StepFilter::Other,
            installed_only: true,
        };
        assert!(!f.is_default());
        assert!(f.accepts("d.th", &other, true));
        assert!(!f.accepts("d.th", &other, false));
        assert!(!f.accepts("a.ckpt", &vocals, true));
        assert!(Filter::default().is_default());
        assert!(Filter::default().accepts("a.ckpt", &vocals, false));
    }

    #[test]
    fn best_score_first_then_name() {
        let hi = info("Zeta", "MDXC", &[], Some(12.0), &[]);
        let lo = info("Alpha", "MDX", &[], Some(9.0), &[]);
        let none_a = info("alpha unscored", "VR", &[], None, &[]);
        let none_b = info("Beta unscored", "VR", &[], None, &[]);
        let mut list = [("b", &none_b), ("lo", &lo), ("a", &none_a), ("hi", &hi)];
        list.sort_by(|a, b| list_order(*a, *b));
        let ids: Vec<&str> = list.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, ["hi", "lo", "a", "b"]);
    }

    #[test]
    fn selection_totals_count_unknown_sizes() {
        let sizes = HashMap::from([
            ("a".to_string(), Size::Known(100)),
            ("b".to_string(), Size::Known(50)),
            ("c".to_string(), Size::Pending),
            ("d".to_string(), Size::Unknown),
        ]);
        let selected = ["a", "b", "c", "d", "e"].map(String::from);
        let t = selection_total(&selected, &sizes);
        assert_eq!((t.count, t.bytes, t.unknown), (5, 150, 3));
        let t = selection_total(&selected[..2], &sizes);
        assert_eq!((t.count, t.bytes, t.unknown), (2, 150, 0));
        assert_eq!(selection_total(&[], &sizes).count, 0);
    }

    #[test]
    fn tally_adds_files_and_models() {
        let mut t = ByteTally::default();
        // Model 1: two files of 100 and 50 bytes.
        t.on_file_progress(40, 100);
        t.on_file_progress(100, 100);
        assert_eq!(t.done(), 100);
        t.on_file_progress(0, 50);
        assert_eq!(t.done(), 100);
        t.on_file_progress(50, 50);
        assert_eq!(t.done(), 150);
        t.finish_model(Some(150));
        assert_eq!(t.done(), 150);
        // Model 2 fails half way: what it got still counts.
        t.on_file_progress(30, 200);
        assert_eq!(t.done(), 180);
        t.finish_model(None);
        assert_eq!(t.done(), 180);
        assert_eq!(t.file(), (0, 0));
        // Model 3: one file; installed size known.
        t.on_file_progress(10, 20);
        assert_eq!(t.file(), (10, 20));
        t.finish_model(Some(20));
        assert_eq!(t.done(), 200);
    }

    #[test]
    fn overall_fraction_by_bytes_or_models() {
        let mut t = ByteTally::default();
        t.on_file_progress(50, 100);
        assert_eq!(overall_fraction(&t, Some(200), 0, 2), 0.25);
        // Sizes unknown: one of four models done, the current one half way.
        assert_eq!(overall_fraction(&t, None, 1, 4), 0.375);
        assert_eq!(overall_fraction(&t, None, 0, 0), 0.0);
        t.on_file_progress(100, 100);
        assert_eq!(overall_fraction(&t, Some(50), 0, 1), 1.0);
    }
}
