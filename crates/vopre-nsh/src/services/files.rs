//! The system's file and folder dialogs. Await them in a task of the screen's scope
//! (`work::spawn_in`). `None` when the user cancelled or the dialog failed (which is logged).

use std::path::PathBuf;

use nsh_core::prelude::*;

/// Pick one audio file. `prompt` names what is asked for.
pub async fn pick_audio(prompt: String) -> Option<PathBuf> {
    let audio = FileFilter::new("WAV / FLAC / MP3", ["wav", "flac", "mp3"]);
    chosen(file_dialog().title(prompt).filter(audio).open_file().await)
}

/// Pick one folder, starting in `from` when it is given.
pub async fn pick_folder(prompt: String, from: Option<PathBuf>) -> Option<PathBuf> {
    let mut dialog = file_dialog().title(prompt);
    if let Some(from) = from.filter(|dir| dir.is_dir()) {
        dialog = dialog.directory(from);
    }
    chosen(dialog.open_folder().await)
}

fn chosen(answer: Result<Option<PathBuf>, String>) -> Option<PathBuf> {
    answer.unwrap_or_else(|err| {
        log::warn!("file dialog: {err}");
        None
    })
}
