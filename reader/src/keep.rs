// What Nox remembers. The bookmark belongs to the book, so it is written inside the
// .nox. The theme belongs to the app, so it sits in the app's own folder.
// This is the only file that writes to a book.

use std::error::Error;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

type Fallible<T> = Result<T, Box<dyn Error>>;

/// A bookmark is a mark, so it lives beside the highlights to come.
const BOOKMARK: &str = "marks/bookmark.txt";
const WORDS: &str = "words.txt";

/// The byte in the words where the reader left off. A book without a readable
/// bookmark opens at the front.
pub fn read_bookmark(book: &Path, words: &str) -> usize {
    let read = || -> Fallible<usize> {
        let mut archive = ZipArchive::new(File::open(book)?)?;
        let mut text = String::new();
        archive.by_name(BOOKMARK)?.read_to_string(&mut text)?;
        let at = text.trim().strip_prefix("byte:").ok_or("no byte")?;
        Ok(at.trim().parse()?)
    };
    match read() {
        Ok(at) if at < words.len() && words.is_char_boundary(at) => at,
        _ => 0,
    }
}

/// Writes a whole new copy beside the book, checks it, and only then swaps it in.
/// Whatever goes wrong before the swap, the book on disk is the one from before.
fn write_bookmark(book: &Path, at: usize, words: u64) -> Fallible<()> {
    // A link should keep pointing at the book, not be replaced by one.
    let book = fs::canonicalize(book)?;
    let folder = book.parent().ok_or("the book has no folder")?;
    let name = book.file_name().ok_or("the book has no name")?;
    let mut hidden = OsString::from(".");
    hidden.push(name);
    hidden.push(".saving");
    let copy = folder.join(hidden);

    let file = claim(&copy)?;
    let written = fill(&book, file, at, words).and_then(|()| {
        fs::set_permissions(&copy, fs::metadata(&book)?.permissions())?;
        check(&book, &copy, at, words)?;
        fs::rename(&copy, &book)?;
        Ok(())
    });
    if written.is_err() {
        let _ = fs::remove_file(&copy);
        return written;
    }
    // The swap itself is a change to the folder.
    File::open(folder)?.sync_all()?;
    Ok(())
}

/// Only one save at a time. A copy left by a crash is old, and is cleared away.
fn claim(copy: &Path) -> Fallible<File> {
    let open = || OpenOptions::new().write(true).create_new(true).open(copy);
    match open() {
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let age = fs::metadata(copy)?.modified()?.elapsed().unwrap_or_default();
            if age < Duration::from_secs(60) {
                return Err("another window is saving this book".into());
            }
            fs::remove_file(copy)?;
            Ok(open()?)
        }
        other => Ok(other?),
    }
}

fn fill(book: &Path, copy: File, at: usize, words: u64) -> Fallible<()> {
    let mut old = ZipArchive::new(File::open(book)?)?;
    if fingerprint(&entry(&mut old, WORDS)?) != words {
        return Err("the words in the file are not the ones on screen".into());
    }
    let mut new = ZipWriter::new(copy);
    for index in 0..old.len() {
        let part = old.by_index_raw(index)?;
        if part.name()? != BOOKMARK {
            new.raw_copy_file(part)?;
        }
    }
    let plain = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    new.start_file(BOOKMARK, plain)?;
    writeln!(new, "byte: {at}")?;
    new.finish()?.sync_all()?;
    Ok(())
}

/// Reading a part to its end also checks the checksum stored with it.
fn check(book: &Path, copy: &Path, at: usize, words: u64) -> Fallible<()> {
    let mut old = ZipArchive::new(File::open(book)?)?;
    let mut new = ZipArchive::new(File::open(copy)?)?;
    for index in 0..new.len() {
        io::copy(&mut new.by_index(index)?, &mut io::sink())?;
    }
    for index in 0..old.len() {
        let part = old.by_index_raw(index)?;
        let (name, crc, size) = (part.name()?.into_owned(), part.crc32(), part.size());
        if name == BOOKMARK {
            continue;
        }
        let same = new.by_name(&name)?;
        if (same.crc32(), same.size()) != (crc, size) {
            return Err(format!("{name} changed in the copy").into());
        }
    }
    if fingerprint(&entry(&mut new, WORDS)?) != words {
        return Err("the words changed in the copy".into());
    }
    if entry(&mut new, BOOKMARK)? != format!("byte: {at}\n").as_bytes() {
        return Err("the bookmark did not reach the copy".into());
    }
    Ok(())
}

fn entry(archive: &mut ZipArchive<File>, name: &str) -> Fallible<Vec<u8>> {
    let mut bytes = Vec::new();
    archive.by_name(name)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Saves on its own thread, because a slow disk must not hold up a page turn.
/// Dropping it waits for the last save, so closing the window loses nothing.
pub struct Keeper {
    places: Option<Sender<usize>>,
    thread: Option<JoinHandle<()>>,
}

impl Keeper {
    pub fn new(book: PathBuf, words: &str) -> Self {
        let words = fingerprint(words.as_bytes());
        let (places, asked) = channel();
        let thread = thread::spawn(move || keep(&book, words, &asked));
        Self {
            places: Some(places),
            thread: Some(thread),
        }
    }

    pub fn bookmark(&self, at: usize) {
        if let Some(places) = &self.places {
            let _ = places.send(at);
        }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.places = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn keep(book: &Path, words: u64, asked: &Receiver<usize>) {
    while let Ok(mut at) = asked.recv() {
        // Only the newest place matters.
        while let Ok(newer) = asked.try_recv() {
            at = newer;
        }
        if let Err(err) = write_bookmark(book, at, words) {
            eprintln!("bookmark: {err}");
        }
    }
}

/// The app's own folder for this user. Nothing here is needed to run.
pub fn theme_file() -> Option<PathBuf> {
    state_folder(
        std::env::var_os("XDG_STATE_HOME"),
        std::env::var_os("HOME"),
    )
    .map(|folder| folder.join("nox").join("theme"))
}

fn state_folder(state: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let absolute = |path: OsString| Some(PathBuf::from(path)).filter(|path| path.is_absolute());
    state
        .and_then(absolute)
        .or_else(|| Some(home.and_then(absolute)?.join(".local/state")))
}

pub fn write_theme(file: &Path, name: &str) {
    let write = || -> io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(file, name)
    };
    if let Err(err) = write() {
        eprintln!("theme: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small book in a folder of its own, gone when the test ends.
    struct Desk(PathBuf);

    impl Desk {
        fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("nox-test-{}-{name}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn book(&self, words: &str) -> PathBuf {
            let path = self.0.join("A Book.nox");
            let mut zip = ZipWriter::new(File::create(&path).unwrap());
            let plain = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            zip.start_file(WORDS, plain).unwrap();
            zip.write_all(words.as_bytes()).unwrap();
            zip.start_file("cover.jpg", plain).unwrap();
            zip.write_all(&[7; 5000]).unwrap();
            zip.add_directory("marks/", plain).unwrap();
            zip.finish().unwrap();
            path
        }

        fn files(&self) -> usize {
            fs::read_dir(&self.0).unwrap().count()
        }
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_bookmark_is_kept_and_the_rest_of_the_book_is_untouched() {
        let desk = Desk::new("kept");
        let words = "One page. ‹Another› page.";
        let book = desk.book(words);
        assert_eq!(read_bookmark(&book, words), 0);
        for at in [4, 10, 0, 4] {
            write_bookmark(&book, at, fingerprint(words.as_bytes())).unwrap();
            assert_eq!(read_bookmark(&book, words), at);
        }
        let mut archive = ZipArchive::new(File::open(&book).unwrap()).unwrap();
        assert_eq!(archive.len(), 4, "bookmarks piled up");
        assert_eq!(entry(&mut archive, WORDS).unwrap(), words.as_bytes());
        assert_eq!(entry(&mut archive, "cover.jpg").unwrap(), [7; 5000]);
        assert_eq!(desk.files(), 1, "a working copy was left behind");
    }

    #[test]
    fn a_failed_save_leaves_the_book_as_it_was() {
        let desk = Desk::new("failed");
        let words = "The words on the page.";
        let book = desk.book(words);
        let before = fs::read(&book).unwrap();
        // The file no longer holds the words on screen.
        assert!(write_bookmark(&book, 4, fingerprint(b"other words")).is_err());
        assert_eq!(fs::read(&book).unwrap(), before);
        assert_eq!(desk.files(), 1);

        // Another window is in the middle of saving.
        fs::write(desk.0.join(".A Book.nox.saving"), "").unwrap();
        assert!(write_bookmark(&book, 4, fingerprint(words.as_bytes())).is_err());
        assert_eq!(fs::read(&book).unwrap(), before);
    }

    #[test]
    fn a_bookmark_that_makes_no_sense_opens_at_the_front() {
        let desk = Desk::new("nonsense");
        let words = "é words";
        let book = desk.book(words);
        // Inside a letter, then past the end.
        for at in [1, 500] {
            write_bookmark(&book, at, fingerprint(words.as_bytes())).unwrap();
            assert_eq!(read_bookmark(&book, words), 0);
        }
        assert_eq!(read_bookmark(&desk.0.join("missing.nox"), words), 0);
    }

    #[test]
    fn closing_waits_for_the_newest_place() {
        let desk = Desk::new("closing");
        let words = "A longer line of words to move through.";
        let book = desk.book(words);
        let keeper = Keeper::new(book.clone(), words);
        for at in 0..20 {
            keeper.bookmark(at);
        }
        drop(keeper);
        assert_eq!(read_bookmark(&book, words), 19);
    }

    #[test]
    fn the_theme_goes_in_the_folder_the_system_sets_aside() {
        let path = |text: &str| Some(OsString::from(text));
        let folder = |state, home| state_folder(state, home);
        assert_eq!(folder(path("/s"), path("/h")), Some("/s".into()));
        assert_eq!(folder(None, path("/h")), Some("/h/.local/state".into()));
        assert_eq!(folder(path("odd"), path("/h")), Some("/h/.local/state".into()));
        assert_eq!(folder(None, None), None);
    }
}
