//! Vopre's app logic without any UI: what the screens decide, not how they look.
//!
//! - State types ([`job::JobModel`], [`library::Library`], [`setup::SetupModel`],
//!   [`installed::InstalledModels`], [`update::UpdateState`]) change through plain method calls
//!   and never block or spawn. The app does the blocking work on its own threads (with the
//!   blocking functions here and in `vopre-env`) and feeds the results back.
//! - Nothing here is translated. Problems come back as typed values the app has a text for.

pub mod bar;
pub mod cache_prune;
pub mod closing;
pub mod engine;
pub mod installed;
pub mod job;
pub mod job_steps;
pub mod library;
pub mod model_query;
pub mod settings;
pub mod setup;
pub mod songs;
pub mod stages;
pub mod storage;
pub mod units;
pub mod update;
