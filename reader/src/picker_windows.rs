// Asks Windows to let the reader choose something. Its window chooses files or folders,
// never both at once, so a shelf has a key of its own: Ctrl+Shift+O.

use std::error::Error;
use std::path::PathBuf;

use rfd::FileDialog;

/// Waits until something is chosen, so this belongs on its own thread. None when the
/// reader changed their mind.
pub fn ask(folder: bool) -> Result<Option<PathBuf>, Box<dyn Error>> {
    let window = FileDialog::new().set_title("Open");
    Ok(if folder {
        window.pick_folder()
    } else {
        window.add_filter("Nox books", &["nox"]).pick_file()
    })
}
