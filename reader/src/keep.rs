// What Nox remembers. The bookmark and highlights belong to the book, so they are
// written inside the .nox. The theme belongs to the app, so it sits in the app's own folder.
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

const BOOKMARK: &str = "marks/bookmark.txt";
const HIGHLIGHTS: &str = "marks/highlights.txt";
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

/// The highlights in the book, one to a line, oldest first.
pub fn read_highlights(book: &Path) -> Vec<String> {
    let read = || -> Fallible<Vec<String>> { lines(&mut ZipArchive::new(File::open(book)?)?) };
    read().unwrap_or_default()
}

fn lines(archive: &mut ZipArchive<File>) -> Fallible<Vec<String>> {
    if archive.index_for_name(HIGHLIGHTS).is_none() {
        return Ok(Vec::new());
    }
    let text = String::from_utf8(entry(archive, HIGHLIGHTS)?)?;
    Ok(text.lines().map(str::to_owned).collect())
}

/// What the reader left in the book.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    pub bookmark: usize,
    pub highlights: Vec<String>,
}

/// Writes a whole new copy beside the book, checks it, and only then swaps it in.
/// Whatever goes wrong before the swap, the book on disk is the one from before.
fn write_marks(book: &Path, marks: &Marks, words: u64) -> Fallible<()> {
    // A link should keep pointing at the book, not be replaced by one.
    let book = fs::canonicalize(book)?;
    let folder = book.parent().ok_or("the book has no folder")?;
    let name = book.file_name().ok_or("the book has no name")?;
    let mut hidden = OsString::from(".");
    hidden.push(name);
    hidden.push(".saving");
    let copy = folder.join(hidden);

    let file = claim(&copy)?;
    let written = fill(&book, file, marks, words).and_then(|()| {
        fs::set_permissions(&copy, fs::metadata(&book)?.permissions())?;
        check(&book, &copy, marks, words)?;
        fs::rename(&copy, &book)?;
        Ok(())
    });
    if written.is_err() {
        let _ = fs::remove_file(&copy);
        return written;
    }
    // The swap itself is a change to the folder. Windows cannot open one to sync it.
    #[cfg(not(windows))]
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

fn fill(book: &Path, copy: File, marks: &Marks, words: u64) -> Fallible<()> {
    let mut old = ZipArchive::new(File::open(book)?)?;
    if fingerprint(&entry(&mut old, WORDS)?) != words {
        return Err("the words in the file are not the ones on screen".into());
    }
    let mut new = ZipWriter::new(copy);
    for index in 0..old.len() {
        let part = old.by_index_raw(index)?;
        if ![BOOKMARK, HIGHLIGHTS].contains(&&*part.name()?) {
            new.raw_copy_file(part)?;
        }
    }
    let plain = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    new.start_file(BOOKMARK, plain)?;
    writeln!(new, "byte: {}", marks.bookmark)?;
    if !marks.highlights.is_empty() {
        new.start_file(HIGHLIGHTS, plain)?;
        for line in &marks.highlights {
            writeln!(new, "{line}")?;
        }
    }
    new.finish()?.sync_all()?;
    Ok(())
}

/// Reading a part to its end also checks the checksum stored with it.
fn check(book: &Path, copy: &Path, marks: &Marks, words: u64) -> Fallible<()> {
    let mut old = ZipArchive::new(File::open(book)?)?;
    let mut new = ZipArchive::new(File::open(copy)?)?;
    for index in 0..new.len() {
        io::copy(&mut new.by_index(index)?, &mut io::sink())?;
    }
    for index in 0..old.len() {
        let part = old.by_index_raw(index)?;
        let (name, crc, size) = (part.name()?.into_owned(), part.crc32(), part.size());
        if name == BOOKMARK || name == HIGHLIGHTS {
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
    if entry(&mut new, BOOKMARK)? != format!("byte: {}\n", marks.bookmark).as_bytes() {
        return Err("the bookmark did not reach the copy".into());
    }
    if lines(&mut new)? != marks.highlights {
        return Err("the highlights did not reach the copy".into());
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
    marks: Option<Sender<Marks>>,
    thread: Option<JoinHandle<()>>,
}

impl Keeper {
    /// `known` is what this window read from the book and understood.
    pub fn new(book: PathBuf, words: &str, known: Vec<String>) -> Self {
        let words = fingerprint(words.as_bytes());
        let (marks, asked) = channel();
        let thread = thread::spawn(move || keep(&book, words, known, &asked));
        Self {
            marks: Some(marks),
            thread: Some(thread),
        }
    }

    pub fn save(&self, marks: Marks) {
        if let Some(sender) = &self.marks {
            let _ = sender.send(marks);
        }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.marks = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn keep(book: &Path, words: u64, mut known: Vec<String>, asked: &Receiver<Marks>) {
    while let Ok(mut marks) = asked.recv() {
        // Only the newest matters.
        while let Ok(newer) = asked.try_recv() {
            marks = newer;
        }
        let ours = marks.highlights.clone();
        // A line this window never knew came from another window, or a newer Nox. It
        // is not ours to drop.
        let others = read_highlights(book)
            .into_iter()
            .filter(|line| !known.contains(line) && !ours.contains(line));
        marks.highlights.extend(others);
        match write_marks(book, &marks, words) {
            Ok(()) => known = ours,
            Err(err) => eprintln!("book: {err}"),
        }
    }
}

/// The app's own folder for this user. Nothing here is needed to run.
pub fn theme_file() -> Option<PathBuf> {
    #[cfg(windows)]
    let folder = state_folder(std::env::var_os("LOCALAPPDATA"), None);
    #[cfg(not(windows))]
    let folder = state_folder(
        std::env::var_os("XDG_STATE_HOME"),
        std::env::var_os("HOME"),
    );
    folder.map(|folder| folder.join("nox").join("theme"))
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

    fn place(bookmark: usize) -> Marks {
        Marks {
            bookmark,
            ..Marks::default()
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
            write_marks(&book, &place(at), fingerprint(words.as_bytes())).unwrap();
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
        assert!(write_marks(&book, &place(4), fingerprint(b"other words")).is_err());
        assert_eq!(fs::read(&book).unwrap(), before);
        assert_eq!(desk.files(), 1);

        // Another window is in the middle of saving.
        fs::write(desk.0.join(".A Book.nox.saving"), "").unwrap();
        assert!(write_marks(&book, &place(4), fingerprint(words.as_bytes())).is_err());
        assert_eq!(fs::read(&book).unwrap(), before);
    }

    #[test]
    fn a_bookmark_that_makes_no_sense_opens_at_the_front() {
        let desk = Desk::new("nonsense");
        let words = "é words";
        let book = desk.book(words);
        // Inside a letter, then past the end.
        for at in [1, 500] {
            write_marks(&book, &place(at), fingerprint(words.as_bytes())).unwrap();
            assert_eq!(read_bookmark(&book, words), 0);
        }
        assert_eq!(read_bookmark(&desk.0.join("missing.nox"), words), 0);
    }

    #[test]
    fn closing_waits_for_the_newest_place() {
        let desk = Desk::new("closing");
        let words = "A longer line of words to move through.";
        let book = desk.book(words);
        let keeper = Keeper::new(book.clone(), words, Vec::new());
        for at in 0..20 {
            keeper.save(place(at));
        }
        drop(keeper);
        assert_eq!(read_bookmark(&book, words), 19);
    }

    #[cfg(not(windows))]
    #[test]
    fn the_theme_goes_in_the_folder_the_system_sets_aside() {
        let path = |text: &str| Some(OsString::from(text));
        let folder = |state, home| state_folder(state, home);
        assert_eq!(folder(path("/s"), path("/h")), Some("/s".into()));
        assert_eq!(folder(None, path("/h")), Some("/h/.local/state".into()));
        assert_eq!(folder(path("odd"), path("/h")), Some("/h/.local/state".into()));
        assert_eq!(folder(None, None), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_theme_goes_in_the_users_own_folder() {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
        assert_eq!(theme_file(), Some(local.join("nox").join("theme")));
    }

    #[test]
    fn highlights_are_kept_beside_the_bookmark() {
        let desk = Desk::new("highlights");
        let words = "Some words to mark.";
        let book = desk.book(words);
        let print = fingerprint(words.as_bytes());
        let mut marks = place(5);
        for highlights in [vec!["yellow 0-4", "blue 5-10"], vec!["blue 5-10"], vec![]] {
            marks.highlights = highlights.into_iter().map(str::to_owned).collect();
            write_marks(&book, &marks, print).unwrap();
            assert_eq!(read_highlights(&book), marks.highlights);
            assert_eq!(read_bookmark(&book, words), 5);
        }
        assert_eq!(desk.files(), 1);
    }

    #[test]
    fn a_line_from_elsewhere_is_never_dropped() {
        let desk = Desk::new("elsewhere");
        let words = "Some words to mark.";
        let book = desk.book(words);
        let lines = |all: &[&str]| all.iter().map(|one| one.to_string()).collect::<Vec<_>>();
        let marks = |all: &[&str]| Marks {
            bookmark: 0,
            highlights: lines(all),
        };
        let print = fingerprint(words.as_bytes());
        write_marks(&book, &marks(&["yellow 0-4", "glitter 0-4"]), print).unwrap();
        // This window understood the yellow one, erased it, and added a blue one.
        let keeper = Keeper::new(book.clone(), words, lines(&["yellow 0-4"]));
        keeper.save(marks(&["blue 5-10"]));
        drop(keeper);
        assert_eq!(read_highlights(&book), lines(&["blue 5-10", "glitter 0-4"]));
    }
}
