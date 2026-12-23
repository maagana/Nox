// The bookshelf: every book in one folder, by its cover. It only reads.

use std::error::Error;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use fontdue::Font;
use image::imageops::FilterType;

use crate::{Raster, TEXT_PX, Theme, blit_glyph, fill_rect, sane_scale, under_selection};

const COVER_W: f64 = 200.0;
/// A place on the shelf is this much taller than wide. Covers keep their own shape in it.
const COVER_RATIO: f64 = 1.52;
const GAP: f64 = 16.0;
const MARGIN: f64 = 28.0;

pub struct Shelf {
    books: Vec<Book>,
    /// The size covers were asked for in, and where they arrive.
    size: (u32, u32),
    arrivals: Option<Receiver<(usize, Face)>>,
    /// Pixels rolled down from the top.
    scroll: f64,
}

struct Book {
    path: PathBuf,
    title: String,
    face: Face,
}

enum Face {
    Waiting,
    Cover(Cover),
    /// No cover in the file. The title stands in for it.
    Plain,
}

struct Cover {
    width: u32,
    height: u32,
    pixels: Vec<u32>,
}

struct Grid {
    margin: i32,
    gap: i32,
    w: i32,
    h: i32,
    columns: i32,
}

impl Grid {
    fn new(width: u32, scale: f64) -> Self {
        let px = |size: f64| (size * sane_scale(scale)).round().max(1.0) as i32;
        let (margin, gap, w) = (px(MARGIN), px(GAP), px(COVER_W));
        let room = width as i32 - 2 * margin + gap;
        Self {
            margin,
            gap,
            w,
            h: px(COVER_W * COVER_RATIO),
            columns: (room / (w + gap)).max(1),
        }
    }

    fn spot(&self, index: usize) -> (i32, i32) {
        let (row, column) = (index as i32 / self.columns, index as i32 % self.columns);
        (
            self.margin + column * (self.w + self.gap),
            self.margin + row * (self.h + self.gap),
        )
    }

    fn height(&self, books: usize) -> i32 {
        let rows = (books as i32 + self.columns - 1) / self.columns;
        2 * self.margin + rows * (self.h + self.gap) - self.gap
    }
}

impl Shelf {
    /// The books directly in this folder, by title.
    pub fn read(folder: &Path) -> io::Result<Self> {
        let mut books = Vec::new();
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            let is_book = path.extension().is_some_and(|end| end.eq_ignore_ascii_case("nox"));
            let Some(title) = path.file_stem().map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            if is_book && !title.starts_with('.') && path.is_file() {
                books.push(Book {
                    path,
                    title,
                    face: Face::Waiting,
                });
            }
        }
        books.sort_by_key(|book| (book.title.to_lowercase(), book.path.clone()));
        Ok(Self {
            books,
            size: (0, 0),
            arrivals: None,
            scroll: 0.0,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.books.is_empty()
    }

    /// Covers are read on another thread, one after the other, so a full shelf shows at
    /// once. It stops by itself when the shelf is gone.
    pub fn fetch_covers(&mut self, width: u32, scale: f64, arrived: impl Fn() + Send + 'static) {
        let grid = Grid::new(width, scale);
        let size = (grid.w as u32, grid.h as u32);
        if self.size == size {
            return;
        }
        self.size = size;
        for book in &mut self.books {
            book.face = Face::Waiting;
        }
        let paths: Vec<PathBuf> = self.books.iter().map(|book| book.path.clone()).collect();
        let (sender, receiver) = channel();
        self.arrivals = Some(receiver);
        thread::spawn(move || {
            for (index, path) in paths.iter().enumerate() {
                let face = read_cover(path, size).map_or(Face::Plain, Face::Cover);
                if sender.send((index, face)).is_err() {
                    return;
                }
                arrived();
            }
        });
    }

    /// Puts the covers that have arrived in their places. True if there were any.
    pub fn take_covers(&mut self) -> bool {
        let Some(arrivals) = &self.arrivals else {
            return false;
        };
        let mut any = false;
        for (index, face) in arrivals.try_iter() {
            self.books[index].face = face;
            any = true;
        }
        any
    }

    pub fn roll(&mut self, by: f64) {
        self.scroll += by;
    }

    fn clamp(&mut self, grid: &Grid, height: u32) {
        let most = (grid.height(self.books.len()) - height as i32).max(0);
        self.scroll = self.scroll.clamp(0.0, most as f64);
    }

    /// Where a book stands: left, top, width, height. Books stand on their lower edge.
    fn stand(&self, index: usize, grid: &Grid) -> (i32, i32, i32, i32) {
        let (x, y) = grid.spot(index);
        let y = y - self.scroll.round() as i32;
        let (w, h) = match &self.books[index].face {
            Face::Cover(cover) => (cover.width as i32, cover.height as i32),
            _ => (grid.w, grid.h),
        };
        (x + (grid.w - w) / 2, y + grid.h - h, w, h)
    }

    pub fn book_at(&self, (px, py): (f64, f64), width: u32, scale: f64) -> Option<&Path> {
        let grid = Grid::new(width, scale);
        let index = (0..self.books.len()).find(|index| {
            let (x, y, w, h) = self.stand(*index, &grid);
            (x as f64..(x + w) as f64).contains(&px) && (y as f64..(y + h) as f64).contains(&py)
        })?;
        Some(&self.books[index].path)
    }

    pub fn paint(
        &mut self,
        buffer: &mut [u32],
        width: u32,
        height: u32,
        scale: f64,
        font: &Font,
        theme: Theme,
    ) {
        buffer.fill(theme.paper());
        let grid = Grid::new(width, scale);
        self.clamp(&grid, height);
        for (index, book) in self.books.iter().enumerate() {
            let (x, y, w, h) = self.stand(index, &grid);
            if y >= height as i32 || y + h <= 0 {
                continue;
            }
            if let Face::Cover(cover) = &book.face {
                blit_cover(buffer, width, height, cover, x, y);
                continue;
            }
            let board = under_selection(theme.paper(), theme);
            fill_rect(buffer, width, height, x, y, w as u32, h as u32, board);
            if matches!(book.face, Face::Plain) {
                let inside = (x + grid.gap, y + grid.gap, w - 2 * grid.gap, h - 2 * grid.gap);
                write_centered(buffer, width, height, scale, font, &book.title, inside, theme);
            }
        }
    }
}

fn read_cover(book: &Path, (width, height): (u32, u32)) -> Result<Cover, Box<dyn Error>> {
    let mut archive = zip::ZipArchive::new(File::open(book)?)?;
    let mut bytes = Vec::new();
    archive.by_name("cover.jpg")?.read_to_end(&mut bytes)?;
    let image = image::load_from_memory(&bytes)?
        .resize(width, height, FilterType::Triangle)
        .into_rgb8();
    Ok(Cover {
        width: image.width(),
        height: image.height(),
        pixels: image
            .pixels()
            .map(|pixel| u32::from_be_bytes([0, pixel[0], pixel[1], pixel[2]]))
            .collect(),
    })
}

fn blit_cover(buffer: &mut [u32], width: u32, height: u32, cover: &Cover, x: i32, y: i32) {
    // The part of the cover that is inside the window.
    let left = (-x).clamp(0, cover.width as i32);
    let right = (width as i32 - x).clamp(left, cover.width as i32);
    for row in 0..cover.height as i32 {
        if y + row < 0 || y + row >= height as i32 || left == right {
            continue;
        }
        let from = row as usize * cover.width as usize;
        let to = (y + row) as usize * width as usize + (x + left) as usize;
        let line = &cover.pixels[from + left as usize..from + right as usize];
        buffer[to..to + line.len()].copy_from_slice(line);
    }
}

/// A few words in the middle of a box, on as many lines as they need.
pub fn write_centered(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    scale: f64,
    font: &Font,
    text: &str,
    (x, y, w, h): (i32, i32, i32, i32),
    theme: Theme,
) {
    let px = (TEXT_PX * sane_scale(scale)) as f32;
    let line_h = px * 1.4;
    let lines = wrap(font, px, text, w as f32);
    let mut top = y as f32 + ((h as f32 - line_h * lines.len() as f32) / 2.0).max(0.0);
    for (line, long) in lines {
        if top + line_h > (y + h) as f32 + 1.0 {
            return;
        }
        let mut pen = x as f32 + (w as f32 - long) / 2.0;
        let baseline = (top + px * 1.05).round() as i32;
        for ch in line.chars() {
            let raster = Raster::new(font, ch, px);
            let at = pen.round() as i32;
            blit_glyph(buffer, width, height, &raster, at, baseline, theme.ink());
            pen += font.metrics(ch, px).advance_width;
        }
        top += line_h;
    }
}

/// Breaks between words, and inside a word only when it is wider than a line.
fn wrap(font: &Font, px: f32, text: &str, room: f32) -> Vec<(String, f32)> {
    let long = |text: &str| -> f32 {
        text.chars().map(|ch| font.metrics(ch, px).advance_width).sum()
    };
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        if let Some(line) = lines.last_mut() {
            let longer = format!("{line} {word}");
            if long(&longer) <= room {
                *line = longer;
                continue;
            }
        }
        lines.push(String::new());
        for ch in word.chars() {
            let line = &lines[lines.len() - 1];
            if !line.is_empty() && long(&format!("{line}{ch}")) > room {
                lines.push(String::new());
            }
            lines.last_mut().unwrap().push(ch);
        }
    }
    let measured = |line: String| {
        let wide = long(&line);
        (line, wide)
    };
    lines.into_iter().map(measured).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ROMAN, load_font};
    use std::io::{Cursor, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use zip::write::SimpleFileOptions;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let name = format!(
                "nox-shelf-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn book(&self, name: &str, cover: Option<(u32, u32)>) {
            let plain = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            let mut zip = zip::ZipWriter::new(File::create(self.0.join(name)).unwrap());
            zip.start_file("words.txt", plain).unwrap();
            zip.write_all(b"Some words.").unwrap();
            if let Some((w, h)) = cover {
                let mut jpeg = Cursor::new(Vec::new());
                image::RgbImage::from_pixel(w, h, image::Rgb([200, 30, 30]))
                    .write_to(&mut jpeg, image::ImageFormat::Jpeg)
                    .unwrap();
                zip.start_file("cover.jpg", plain).unwrap();
                zip.write_all(jpeg.get_ref()).unwrap();
            }
            zip.finish().unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn loaded(folder: &Folder, width: u32) -> Shelf {
        let mut shelf = Shelf::read(&folder.0).unwrap();
        shelf.fetch_covers(width, 1.0, || {});
        let started = Instant::now();
        while shelf.books.iter().any(|book| matches!(book.face, Face::Waiting)) {
            shelf.take_covers();
            assert!(started.elapsed() < Duration::from_secs(20), "covers never came");
            thread::sleep(Duration::from_millis(2));
        }
        shelf
    }

    #[test]
    fn only_books_stand_on_the_shelf_and_by_title() {
        let folder = Folder::new();
        for name in ["zeta.nox", "Alpha.nox", "beta.NOX", ".Alpha.nox.saving", ".hidden.nox"] {
            folder.book(name, None);
        }
        fs::write(folder.0.join("paper.pdf"), "x").unwrap();
        fs::create_dir(folder.0.join("folder.nox")).unwrap();
        let shelf = Shelf::read(&folder.0).unwrap();
        let titles: Vec<_> = shelf.books.iter().map(|book| book.title.as_str()).collect();
        assert_eq!(titles, ["Alpha", "beta", "zeta"]);
        assert!(Shelf::read(&folder.0.join("folder.nox")).unwrap().is_empty());
        assert!(Shelf::read(&folder.0.join("missing")).is_err());
    }

    #[test]
    fn covers_keep_their_shape_and_a_click_finds_them() {
        let folder = Folder::new();
        folder.book("a.nox", Some((790, 1200)));
        folder.book("b.nox", Some((300, 300)));
        folder.book("c.nox", None);
        fs::write(folder.0.join("d.nox"), "damaged").unwrap();
        let mut shelf = loaded(&folder, 960);
        let grid = Grid::new(960, 1.0);
        assert_eq!(shelf.stand(0, &grid), (28, 28, 200, 304));
        assert_eq!(shelf.stand(1, &grid), (244, 132, 200, 200));
        let hit = |shelf: &Shelf, x, y| {
            let path = shelf.book_at((x, y), 960, 1.0)?;
            Some(path.file_stem()?.to_str()?.to_owned())
        };
        for (x, y, name) in [(30.0, 30.0, "a"), (250.0, 200.0, "b"), (470.0, 40.0, "c")] {
            assert_eq!(hit(&shelf, x, y).as_deref(), Some(name));
        }
        // Above the short one, and between two.
        assert_eq!(hit(&shelf, 250.0, 60.0), None);
        assert_eq!(hit(&shelf, 236.0, 200.0), None);

        for theme in [Theme::Dark, Theme::Light] {
            let mut buffer = vec![0x00FF_00FF; 960 * 400];
            shelf.paint(&mut buffer, 960, 400, 1.0, &load_font(ROMAN), theme);
            let at = |x: usize, y: usize| buffer[y * 960 + x].to_be_bytes();
            assert!(at(100, 100)[1] > 180 && at(100, 100)[2] < 60, "the cover has no color");
            assert_eq!(buffer[5], theme.paper());
            // The book without a cover, and the damaged one, have no color of their own.
            let gray = |x: usize, y: usize| at(x, y)[1] == at(x, y)[2] && at(x, y)[2] == at(x, y)[3];
            assert!((460..930).all(|x| (28..332).all(|y| gray(x, y))));
            assert!((28..332).any(|y| (460..660).any(|x| buffer[y * 960 + x] == theme.ink())));
        }
    }

    #[test]
    fn a_long_shelf_rolls_and_stops_at_its_ends() {
        let folder = Folder::new();
        for n in 0..30 {
            folder.book(&format!("{n:02}.nox"), None);
        }
        let mut shelf = Shelf::read(&folder.0).unwrap();
        let font = load_font(ROMAN);
        // Any size is safe to draw, even one narrower than a book.
        for (w, h, scale) in [(960, 600, 1.0), (90, 70, 1.0), (1500, 900, 2.0), (1, 1, 1.0)] {
            let mut buffer = vec![0; (w * h) as usize];
            shelf.roll(1e9);
            shelf.paint(&mut buffer, w, h, scale, &font, Theme::Light);
            let grid = Grid::new(w, scale);
            let (_, y, _, tall) = shelf.stand(29, &grid);
            assert_eq!(y + tall + grid.margin, h as i32, "the last row ends the shelf");
            shelf.roll(-1e9);
            shelf.paint(&mut buffer, w, h, scale, &font, Theme::Light);
            assert_eq!(shelf.stand(0, &grid).1, grid.margin);
        }
    }

    #[test]
    fn a_long_title_stays_on_its_cover() {
        let font = load_font(ROMAN);
        for text in ["Cause, Principle and Unity", "Pneumonoultramicroscopicsilicovolcanoconiosis", ""] {
            let lines = wrap(&font, 18.0, text, 120.0);
            assert!(lines.iter().all(|(_, wide)| *wide <= 120.0), "{lines:?}");
            let letters = |text: &str| text.replace(' ', "");
            let all: String = lines.iter().map(|(line, _)| line.as_str()).collect();
            assert_eq!(letters(&all), letters(text));
        }
    }
}
