//! The blocking steps. With the feature `demo`, `preview` can stand in for them.

use std::path::Path;

use vopre_core::engine::Engine;
use vopre_env::{CancelToken, DataDir, Progress, Ready, SourceMode};
use vopre_protocol::{Language, ModelCatalog};
use vopre_sidecar::Event;

pub fn prepare_environment(
    root: &Path,
    source: &SourceMode,
    cancel: &CancelToken,
    report: &mut dyn FnMut(Progress),
) -> Result<Ready, vopre_env::Error> {
    #[cfg(feature = "demo")]
    if let Some(preview) = super::preview::Preview::wanted() {
        return preview.prepare_environment(root, cancel, report);
    }
    vopre_core::setup::prepare_environment(root, source, cancel, report)
}

pub fn start_engine(
    ready: Ready,
    language: Language,
) -> Result<(Engine, flume::Receiver<Event>), vopre_sidecar::Error> {
    #[cfg(feature = "demo")]
    if let Some(preview) = super::preview::Preview::wanted() {
        return preview.start_engine(&ready, language);
    }
    Engine::start(ready, language)
}

pub fn download_models(
    data: &DataDir,
    catalog: &ModelCatalog,
    ids: &[String],
    cancel: &CancelToken,
    report: &mut dyn FnMut(Progress),
) -> Result<(), vopre_env::Error> {
    #[cfg(feature = "demo")]
    if let Some(preview) = super::preview::Preview::wanted() {
        preview.before_download(report)?;
    }
    Engine::download(data, catalog, ids, cancel, report)
}
