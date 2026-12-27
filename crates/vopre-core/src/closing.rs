//! Whether closing the app now would throw work away. Each state type answers for itself with an
//! `unfinished()`.

/// Work that closing the app cuts short, so the user is asked first.
///
/// Not work: starting the engine, looking things up, and what the user has cancelled already.
/// Nor is deleting (a song, a model, the cache): it takes a moment, and the question would be
/// gone before it is read. (A restart for an update of the app does wait for it, as nobody is asked
/// then.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// A job is processing.
    Job,
    /// Models are downloading: for a job, in the library or in setup.
    Models,
    /// Setup is installing what the engine needs.
    Setup,
    /// A new version of the app is being installed.
    Update,
}
