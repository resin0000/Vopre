//! Open folders, files and links in the system's own programs.

use std::ffi::OsStr;

/// A folder or file, in the file manager or its default program.
pub fn path(path: impl AsRef<OsStr>) {
    detached(path.as_ref());
}

/// A web page, in the browser.
pub fn url(url: &str) {
    detached(OsStr::new(url));
}

fn detached(what: &OsStr) {
    if let Err(err) = open::that_detached(what) {
        log::warn!("could not open {}: {err}", what.display());
    }
}
