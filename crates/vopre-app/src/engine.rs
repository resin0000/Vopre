//! The running sidecar plus what it told us at start (device, model catalog), and the data
//! folder it works in. Shared read-only by the views; requests go through `sidecar`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use rust_i18n::t;
use vopre_env::{CancelToken, DataDir, Progress, Ready};
use vopre_protocol::{
    DeviceInfo, DeviceStatus, Empty, Initialize, InitializeParams, InitializeResult, JobMode,
    Language, ModelCatalog, ModelsCatalog, SepMode,
};
use vopre_sidecar::{Event, Sidecar};

/// First start of a fresh environment compiles bytecode and loads torch; be generous.
const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(300);
const CATALOG_TIMEOUT: Duration = Duration::from_secs(120);

pub struct Engine {
    pub sidecar: Arc<Sidecar>,
    pub info: InitializeResult,
    pub catalog: ModelCatalog,
    pub ready: Ready,
}

impl Engine {
    /// Blocking: start the sidecar, `initialize` it, fetch the model catalog.
    pub fn start(
        ready: Ready,
        language: Language,
    ) -> Result<(Self, flume::Receiver<Event>), vopre_sidecar::Error> {
        let (sidecar, events) = Sidecar::spawn(ready.sidecar_command())?;
        let info = sidecar
            .request::<Initialize>(&InitializeParams::new(Some(language)))?
            .wait_timeout(INITIALIZE_TIMEOUT)?;
        let catalog = sidecar
            .request::<ModelsCatalog>(&Empty {})?
            .wait_timeout(CATALOG_TIMEOUT)?;
        Ok((
            Self {
                sidecar: Arc::new(sidecar),
                info,
                catalog,
                ready,
            },
            events,
        ))
    }

    pub fn data(&self) -> &DataDir {
        &self.ready.data
    }

    /// Separation model ids a tier (Fast / Balanced / Quality) needs that aren't installed yet.
    /// MIDI and de-reverb models download on demand when the user first enables MIDI.
    pub fn missing_for_separation(&self, sep: SepMode) -> Vec<String> {
        let ids = self
            .catalog
            .required_for(JobMode::Separate, sep, None, None);
        self.missing(&ids)
    }

    pub fn missing(&self, ids: &[&str]) -> Vec<String> {
        vopre_env::missing_models(self.data(), &self.catalog, ids)
            .into_iter()
            .map(|id| id.to_string())
            .collect()
    }

    /// Approximate download size of these models, in MB.
    pub fn size_mb(&self, ids: &[String]) -> u64 {
        ids.iter()
            .filter_map(|id| self.catalog.models.get(id))
            .map(|m| u64::from(m.size_mb))
            .sum()
    }

    /// Blocking: download models (resumable; cancellable through `cancel`).
    pub fn download(
        data: &DataDir,
        catalog: &ModelCatalog,
        ids: &[String],
        cancel: &CancelToken,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<(), vopre_env::Error> {
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        vopre_env::download_models(data, catalog, &ids, cancel, progress)
    }

    pub fn log_path(&self) -> std::path::PathBuf {
        self.data().logs().join("sidecar.log")
    }
}

/// Download size of `ids` in bytes: the exact size where `known` has it (see
/// `vopre_env::known_sizes`), else the catalog's approximate `size_mb`. Also returns how many
/// of the models have no size at all.
pub fn download_bytes(
    catalog: &ModelCatalog,
    ids: &[String],
    known: &BTreeMap<String, u64>,
) -> (u64, usize) {
    let mut total = 0u64;
    let mut unknown = 0usize;
    for id in ids {
        let approx = catalog
            .models
            .get(id)
            .map(|m| u64::from(m.size_mb) * 1024 * 1024)
            .filter(|b| *b > 0);
        match known.get(id).copied().or(approx) {
            Some(bytes) => total += bytes,
            None => unknown += 1,
        }
    }
    (total, unknown)
}

/// One line about the compute device, for the header.
pub fn device_text(device: &DeviceInfo) -> String {
    match device.status {
        DeviceStatus::Cuda => t!(
            "device.cuda",
            name = device.gpu_name.as_deref().unwrap_or("NVIDIA")
        )
        .into_owned(),
        DeviceStatus::Mps => t!(
            "device.mps",
            name = device.gpu_name.as_deref().unwrap_or("Apple GPU")
        )
        .into_owned(),
        DeviceStatus::CpuBuild => t!("device.cpu_build").into_owned(),
        DeviceStatus::NoGpu => t!("device.no_gpu").into_owned(),
        DeviceStatus::Unknown => t!("device.unknown").into_owned(),
    }
}
