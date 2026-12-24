// One window, dark or light. Ctrl+/ switches. It always opens empty.
// Ctrl+O opens a book, or a folder of books as a shelf of covers. On Windows the folder
// is Ctrl+Shift+O. A click on a cover
// opens that book, on a page the same color as the window around it.
// The wheel and the arrow keys turn that page sideways.
// Escape goes back one step. The book keeps its place, even after Nox closes.
// A drag across the words selects them. Ctrl+C copies that selection.
// H highlights it. Each press is the next ink in a fixed order, and plain comes last.

// Without this, Windows opens a console beside the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod highlight;
mod keep;
#[cfg_attr(windows, path = "picker_windows.rs")]
mod picker;
mod shelf;
#[cfg(windows)]
mod title_bar;

use std::collections::HashMap;
use std::error::Error;
use std::fs::File;
use std::io::Read;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use crate::highlight::{Cycle, Highlight, ink_at, lay, shade};
use crate::shelf::{Shelf, write_centered};
use arboard::Clipboard;
#[cfg(not(windows))]
use arboard::{LinuxClipboardKind, SetExtLinux};
use fontdue::{Font, FontSettings};
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{
    ElementState, KeyEvent, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
#[cfg(not(windows))]
use winit::platform::wayland::WindowAttributesExtWayland;
use winit::window::{CursorIcon, Window, WindowId};

#[cfg(not(windows))]
mod fonts {
    pub const ROMAN: &str = "/usr/share/fonts/noto/NotoSerif-Regular.ttf";
    pub const ITALIC: &str = "/usr/share/fonts/noto/NotoSerif-Italic.ttf";
    pub const BOLD: &str = "/usr/share/fonts/noto/NotoSerif-Bold.ttf";
    pub const BOLD_ITALIC: &str = "/usr/share/fonts/noto/NotoSerif-BoldItalic.ttf";
}

/// Georgia comes with Windows. Noto Serif does not.
#[cfg(windows)]
mod fonts {
    pub const ROMAN: &str = r"C:\Windows\Fonts\georgia.ttf";
    pub const ITALIC: &str = r"C:\Windows\Fonts\georgiai.ttf";
    pub const BOLD: &str = r"C:\Windows\Fonts\georgiab.ttf";
    pub const BOLD_ITALIC: &str = r"C:\Windows\Fonts\georgiaz.ttf";
}

use fonts::{BOLD, BOLD_ITALIC, ITALIC, ROMAN};

/// Where copied words go.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Copied {
    /// Selected words, for a middle click. Windows has no such place.
    Selection,
    /// Ctrl+C.
    Clipboard,
}

/// One notch of the wheel on the shelf.
const NOTCH: f64 = 80.0;

const TEXT_PX: f64 = 18.0;
const PAGE_MARGIN: f64 = 36.0;
const MEASURE: f64 = 640.0;
const PAGE_FRAME: f64 = 48.0;
const PAGE_RATIO: f64 = 0.66;
/// One sheet hands off to the next. Long enough for the settle to be visible.
const TURN: Duration = Duration::from_millis(340);
/// How long a page stays open before its place is written into the book.
const PAUSE: Duration = Duration::from_secs(3);
/// How long after the last H a highlight is. Pressing through the inks is one save.
const DRY: Duration = Duration::from_secs(1);
/// How long the mouse lies still before the pointer leaves the page.
const STILL: Duration = Duration::from_secs(3);
/// The pace of a held arrow key, one page each.
const HOLD: Duration = Duration::from_millis(200);
/// How gently a held key comes up to that pace.
const HOLD_RAMP: f64 = 0.12;

/// The window and the page both take `paper`, so no edge shows between them.
/// Every color here is a gray. Color belongs to the works, not to the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Theme {
    Dark,
    Light,
}

/// Everything besides the words that decides how a page is drawn.
#[derive(Clone, Copy)]
struct Dress<'a> {
    theme: Theme,
    highlights: &'a [Highlight],
    /// Goes up with every change to the highlights.
    revision: u32,
}

impl Dress<'_> {
    fn worn(&self) -> Worn {
        (self.theme, self.revision)
    }
}

/// What a picture was drawn with, to tell whether it is out of date.
type Worn = (Theme, u32);

impl Theme {
    fn paper(self) -> u32 {
        match self {
            Theme::Dark => 0x0000_0000,
            Theme::Light => 0x00FF_FFFF,
        }
    }

    fn ink(self) -> u32 {
        match self {
            Theme::Dark => 0x00FF_FFFF,
            Theme::Light => 0x0000_0000,
        }
    }

    /// How much ink the selection lays over the page, out of 255. A faint gray is
    /// easier to see on white than on black, so dark needs a little more.
    fn selection(self) -> u32 {
        match self {
            Theme::Dark => 46,
            Theme::Light => 33,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Theme::Dark => "dark",
            Theme::Light => "light",
        }
    }

    /// Anything unreadable is dark, the way Nox first opens.
    fn read(file: &Path) -> Self {
        match std::fs::read_to_string(file) {
            Ok(text) if text.trim() == Theme::Light.name() => Theme::Light,
            _ => Theme::Dark,
        }
    }

    fn other(self) -> Self {
        match self {
            Theme::Dark => Theme::Light,
            Theme::Light => Theme::Dark,
        }
    }
}

struct Placed {
    bold: bool,
    italic: bool,
    ch: char,
    x: f32,
    w: f32,
    /// Byte of this letter in the book. Carets and copying use it.
    at: usize,
}

struct Line {
    at: usize,
    glyphs: Vec<Placed>,
    px: f32,
    ascent: f32,
    line_h: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Body,
    Title,
    Label,
    Place,
}

struct Faces<'a> {
    roman: &'a Font,
    italic: &'a Font,
    bold: &'a Font,
    bold_italic: &'a Font,
}

impl Faces<'_> {
    fn pick(&self, bold: bool, italic: bool) -> &Font {
        match (bold, italic) {
            (true, true) => self.bold_italic,
            (true, false) => self.bold,
            (false, true) => self.italic,
            (false, false) => self.roman,
        }
    }
}

struct Look {
    px: f32,
    ascent: f32,
    line_h: f32,
    bold: bool,
    center: bool,
}

struct Frame {
    px: f32,
    margin_x: f32,
    margin_y: f32,
    measure: f32,
    room: f32,
}

struct Page {
    start: usize,
    end: usize,
    lines: Vec<Line>,
    width: u32,
    height: u32,
    margin_x: f32,
    margin_y: f32,
    /// The sheet, drawn once. A turn copies this picture.
    picture: Vec<u32>,
    /// The colors in that picture. None until it is drawn.
    drawn_in: Option<Worn>,
}

#[derive(Clone, Copy)]
struct Mark {
    at: usize,
    role: Role,
    italic: bool,
}

struct Spread {
    width: u32,
    height: u32,
    scale_bits: u64,
    /// Where each page begins, from the front of the book through `current`. Pages
    /// are only worked out front to back. Going back looks the start up here.
    starts: Vec<usize>,
    current: Page,
    next: Option<Page>,
    prev: Option<Page>,
    /// The sheet past `next` or `prev`. Built while the page sits still, so a
    /// turn only copies pictures and the landing does no layout.
    staged_next: Option<Page>,
    staged_prev: Option<Page>,
}

impl Spread {
    fn start_before(&self, start: usize) -> Option<usize> {
        let index = self.starts.binary_search(&start).ok()?;
        Some(self.starts[index.checked_sub(1)?])
    }

    /// A page that shows at this shift but is out of date.
    fn stale_on_screen(&mut self, worn: Worn, shift: f64) -> Option<&mut Page> {
        let beside = if shift > 0.0 {
            self.next.as_mut()
        } else if shift < 0.0 {
            self.prev.as_mut()
        } else {
            None
        };
        [Some(&mut self.current), beside]
            .into_iter()
            .flatten()
            .find(|page| page.drawn_in != Some(worn))
    }

    /// Any page that is out of date, nearest first.
    fn stale(&mut self, worn: Worn) -> Option<&mut Page> {
        [
            Some(&mut self.current),
            self.next.as_mut(),
            self.prev.as_mut(),
            self.staged_next.as_mut(),
            self.staged_prev.as_mut(),
        ]
        .into_iter()
        .flatten()
        .find(|page| page.drawn_in != Some(worn))
    }
}

struct Glide {
    from: f64,
    to: f64,
    started: Instant,
    duration: Duration,
}

/// Pages moving under a held arrow key. Nothing is queued: it runs while the key is
/// down, and letting go settles the page already in motion.
struct Flow {
    dir: i32,
    /// Pixels a second, always positive.
    speed: f64,
    last: Instant,
}

/// How far a click grows. A drag keeps the unit of the click that started it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SelectBy {
    Letter,
    Word,
    Paragraph,
}

#[derive(Clone, Copy)]
struct Click {
    at: Instant,
    x: f64,
    y: f64,
    n: u8,
}

struct App {
    theme: Theme,
    /// Covers the window until the next key or click. It says why nothing opened.
    notice: Option<String>,
    /// The folder that was opened. Escape in a book comes back to it.
    shelf: Option<Shelf>,
    /// The desktop's picker is open, and what was chosen arrives here.
    picking: Option<Receiver<Result<Option<PathBuf>, String>>>,
    /// Wakes the window from another thread. None in a test.
    wake: Option<EventLoopProxy<()>>,
    /// The open book. Empty before the first one.
    words: String,
    marks: Vec<Mark>,
    roman: Font,
    italic: Font,
    bold: Font,
    bold_italic: Font,
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    cursor: (f64, f64),
    reading: bool,
    /// Byte where the settled page begins.
    place: usize,
    /// Byte where the reader last turned to. A resize shows the page that holds it,
    /// and does not move it, so returning to a size returns to the same page.
    kept: usize,
    /// The place already in the file, and when the reader last moved from it.
    saved: usize,
    moved: Option<Instant>,
    /// Oldest first. No two share a word.
    highlights: Vec<Highlight>,
    revision: u32,
    /// The words H is working on. While it is, the selection is not drawn over them.
    cycle: Option<Cycle>,
    /// When H last changed something that is not in the file yet.
    marked: Option<Instant>,
    /// Both are None in a test, so a test never writes to the real ones.
    keeper: Option<keep::Keeper>,
    theme_file: Option<PathBuf>,
    /// Pixels toward the next page. Positive slides the current page left.
    shift: f64,
    spread: Option<Spread>,
    glide: Option<Glide>,
    flow: Option<Flow>,
    /// Pages owed past the committed sheet. A press adds one. The glide eases
    /// toward as many of those as already have pictures.
    goal: i32,
    dragging: bool,
    quiet: Option<Instant>,
    rasters: HashMap<(bool, bool, u32, char), Raster>,
    /// The two ends of the selection, as bytes into `words`. Order follows the drag.
    anchor: Option<usize>,
    focus: Option<usize>,
    selecting: bool,
    select_by: SelectBy,
    last_click: Option<Click>,
    mods: ModifiersState,
    clipboard: Option<Clipboard>,
    /// The pointer is an I-beam. Remembered so a move does not reset it every time.
    beam: bool,
    /// When the hand last left the mouse, and whether the pointer is gone since.
    stirred: Option<Instant>,
    hidden: bool,
}

struct Raster {
    xmin: i32,
    ymin: i32,
    width: usize,
    height: usize,
    bitmap: Vec<u8>,
}

impl Raster {
    fn new(font: &Font, ch: char, px: f32) -> Self {
        let (metrics, bitmap) = font.rasterize(ch, px);
        Self {
            xmin: metrics.xmin,
            ymin: metrics.ymin,
            width: metrics.width,
            height: metrics.height,
            bitmap,
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let attributes = Window::default_attributes()
            .with_title("nox")
            .with_inner_size(LogicalSize::new(960.0, 600.0));
        #[cfg(not(windows))]
        let attributes = attributes.with_name("nox", "nox");
        // Hidden until its title bar is ready, so it does not flash.
        #[cfg(windows)]
        let attributes = attributes
            .with_theme(Some(title_bar::shade(self.theme)))
            .with_visible(false);
        let window = event_loop
            .create_window(attributes)
            .expect("the desktop did not open a window");

        #[cfg(windows)]
        {
            title_bar::clear(&window);
            title_bar::paint(&window, self.theme);
            window.set_visible(true);
        }

        let window = Rc::new(window);
        let context = Context::new(window.clone()).expect("the window has no drawing surface");
        let surface =
            Surface::new(&context, window.clone()).expect("the window cannot be drawn on");

        window.request_redraw();
        self.window = Some(window);
        self.surface = Some(surface);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.leave_book();
                event_loop.exit();
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let to = (position.x, position.y);
                // The desktop can report the same spot again. That is not a hand.
                if to != self.cursor {
                    self.stir(Instant::now());
                }
                self.cursor = to;
                self.aim();
                self.drag_selection();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.stir(Instant::now());
                match state {
                    ElementState::Pressed => self.press_left(),
                    ElementState::Released => self.release_left(),
                }
            }
            // The release goes to another window, so stop here.
            WindowEvent::Focused(false) => {
                self.let_go();
                self.save_marks();
            }
            WindowEvent::ModifiersChanged(mods) => self.mods = mods.state(),
            WindowEvent::MouseWheel { delta, phase, .. } => self.turn_page(delta, phase),
            WindowEvent::KeyboardInput { event, .. } => self.on_key(event),
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }

    /// Another thread has something: a choice from the picker, or a cover.
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, (): ()) {
        self.hear();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.pump(event_loop);
    }
}

impl App {
    fn new(words: String) -> Self {
        let marks = mark_paragraphs(&words);
        Self {
            theme: Theme::Dark,
            notice: None,
            shelf: None,
            picking: None,
            wake: None,
            words,
            marks,
            roman: load_font(ROMAN),
            italic: load_font(ITALIC),
            bold: load_font(BOLD),
            bold_italic: load_font(BOLD_ITALIC),
            window: None,
            surface: None,
            cursor: (0.0, 0.0),
            reading: false,
            place: 0,
            kept: 0,
            saved: 0,
            moved: None,
            highlights: Vec::new(),
            revision: 0,
            cycle: None,
            marked: None,
            keeper: None,
            theme_file: None,
            shift: 0.0,
            spread: None,
            glide: None,
            flow: None,
            goal: 0,
            dragging: false,
            quiet: None,
            rasters: HashMap::new(),
            anchor: None,
            focus: None,
            selecting: false,
            select_by: SelectBy::Letter,
            last_click: None,
            mods: ModifiersState::empty(),
            clipboard: None,
            beam: false,
            stirred: None,
            hidden: false,
        }
    }

    /// Ctrl+O. The desktop's own window does the choosing, and this one stays as it is
    /// until something is chosen. `folder` matters only where files and folders are
    /// chosen apart.
    fn pick(&mut self, folder: bool) {
        if self.picking.is_some() {
            return;
        }
        let Some(wake) = self.wake.clone() else {
            return;
        };
        let (sender, receiver) = channel();
        self.picking = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(picker::ask(folder).map_err(|err| err.to_string()));
            let _ = wake.send_event(());
        });
    }

    fn hear(&mut self) {
        if let Some(Ok(choice)) = self.picking.as_ref().map(|picking| picking.try_recv()) {
            self.picking = None;
            match choice {
                Ok(Some(path)) => self.open(&path),
                Ok(None) => {}
                Err(err) => {
                    eprintln!("picker: {err}");
                    self.tell("The desktop has no file picker for Nox to ask.".to_owned());
                }
            }
        }
        if self.shelf.as_mut().is_some_and(Shelf::take_covers) {
            self.ask_frame();
        }
    }

    fn tell(&mut self, notice: String) {
        self.notice = Some(notice);
        self.ask_frame();
    }

    /// A folder becomes the shelf. A file goes straight to the page.
    fn open(&mut self, path: &Path) {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        if !path.is_dir() {
            match read_words(path) {
                Ok(words) => self.open_book(path, words),
                Err(err) => {
                    eprintln!("{}: {err}", path.display());
                    self.tell(format!("{name} is not a book Nox can open."));
                }
            }
            return;
        }
        match Shelf::read(path) {
            Ok(shelf) if shelf.is_empty() => self.tell(format!("There are no books in {name}.")),
            Ok(shelf) => {
                self.leave_book();
                self.notice = None;
                self.shelf = Some(shelf);
                self.ask_frame();
            }
            Err(err) => {
                eprintln!("{}: {err}", path.display());
                self.tell(format!("{name} cannot be opened."));
            }
        }
    }

    /// Opens where the reader left off.
    fn open_book(&mut self, path: &Path, words: String) {
        self.leave_book();
        // Waits for the last save, so the same book opened again has its newest marks.
        self.keeper = None;
        self.marks = mark_paragraphs(&words);
        self.words = words;
        self.spread = None;
        self.place = 0;
        self.kept = keep::read_bookmark(path, &self.words);
        self.saved = self.kept;
        self.highlights.clear();
        self.revision = self.revision.wrapping_add(1);
        let known = self.open_highlights(&keep::read_highlights(path));
        self.keeper = Some(keep::Keeper::new(path.to_owned(), &self.words, known));
        self.notice = None;
        self.show_book();
    }

    fn show_book(&mut self) {
        self.reading = true;
        self.ask_frame();
    }

    /// Escape: from a notice to what it covers, from a book to its shelf, from a shelf
    /// to the empty window.
    fn step_back(&mut self) {
        if self.notice.take().is_none() {
            if self.reading {
                self.leave_book();
            } else {
                self.shelf = None;
            }
        }
        self.ask_frame();
    }

    /// There is nothing to confirm, because nothing waits to be saved.
    fn leave_book(&mut self) {
        if !self.reading {
            return;
        }
        // Pages already asked for count, so the book opens where it was headed.
        self.let_go();
        while self.goal > 0 && self.commit_forward() {
            self.goal -= 1;
        }
        while self.goal < 0 && self.commit_back() {
            self.goal += 1;
        }
        self.goal = 0;
        self.shift = 0.0;
        self.glide = None;
        self.dragging = false;
        self.quiet = None;
        self.anchor = None;
        self.focus = None;
        self.selecting = false;
        self.cycle = None;
        self.last_click = None;
        self.reading = false;
        self.save_marks();
        self.stir(Instant::now());
        self.aim();
        self.ask_frame();
    }

    fn arrow_page(&mut self, event: KeyEvent) {
        if !self.reading {
            return;
        }
        let dir = match event.logical_key {
            Key::Named(NamedKey::ArrowRight) => 1,
            Key::Named(NamedKey::ArrowLeft) => -1,
            _ => return,
        };
        self.arrow(dir, event.state, event.repeat, Instant::now());
    }

    /// Each tap owes one page. The repeats the keyboard sends for a held key owe
    /// nothing. They only say that the key is still down.
    fn arrow(&mut self, dir: i32, state: ElementState, repeat: bool, now: Instant) {
        match state {
            ElementState::Pressed if repeat => self.hold(dir, now),
            ElementState::Pressed => {
                self.let_go();
                self.nudge(dir);
            }
            ElementState::Released => {
                if self.flow.as_ref().is_some_and(|flow| flow.dir == dir) {
                    self.let_go();
                }
            }
        }
    }

    fn hold(&mut self, dir: i32, now: Instant) {
        if self.flow.is_some() || self.dragging {
            return;
        }
        self.fit();
        self.goal = 2 * dir;
        self.clamp_goal_to_book();
        if self.goal.abs() < 2 {
            // The book ends within a page. That is an ordinary turn.
            self.retarget();
            return;
        }
        let speed = (self.glide_speed() * dir as f64).max(0.0);
        self.glide = None;
        self.flow = Some(Flow {
            dir,
            speed,
            last: now,
        });
        self.ask_frame();
    }

    fn step_flow(&mut self, now: Instant) {
        let pace = self.sheet_step() / HOLD.as_secs_f64();
        let Some(flow) = &mut self.flow else {
            return;
        };
        let dir = flow.dir;
        // A late frame moves at most a little, so the pages never leap.
        let dt = now.duration_since(flow.last).as_secs_f64().min(0.05);
        flow.last = now;
        flow.speed += (pace - flow.speed) * (1.0 - (-dt / HOLD_RAMP).exp());
        self.goal = 2 * dir;
        let ahead = dir as f64 * flow.speed * dt;
        self.clamp_goal_to_book();
        if self.goal.abs() < 2 {
            self.settle(self.goal);
            return;
        }
        self.shift += ahead;
    }

    /// The key came up. Finish the page in motion and owe nothing more.
    fn let_go(&mut self) {
        let Some(flow) = &self.flow else {
            return;
        };
        let moving = self.shift * flow.dir as f64 >= 1.0;
        self.settle(if moving { flow.dir } else { 0 });
    }

    /// Slow down from the pace of the flow. `ease_out` leaves at three times its
    /// average speed, so this length starts at the speed the page already has.
    fn settle(&mut self, goal: i32) {
        let Some(flow) = self.flow.take() else {
            return;
        };
        self.goal = goal;
        let to = goal as f64 * self.sheet_step();
        let secs = 3.0 * (to - self.shift).abs() / flow.speed.max(1.0);
        self.glide = Some(Glide {
            from: self.shift,
            to,
            started: flow.last,
            duration: Duration::from_secs_f64(secs.clamp(0.05, 0.6)),
        });
        self.ask_frame();
    }

    fn glide_speed(&self) -> f64 {
        let Some(glide) = &self.glide else {
            return 0.0;
        };
        let dur = glide.duration.as_secs_f64();
        let t = if dur <= 1e-6 {
            1.0
        } else {
            glide.started.elapsed().as_secs_f64() / dur
        };
        glide_velocity(glide.from, glide.to, t, glide.duration)
    }

    /// Match the pages to the window. A test has no window and sizes them itself.
    fn fit(&mut self) {
        if let Some(window) = self.window.clone() {
            let size = window.inner_size();
            self.ensure_spread(size.width, size.height, window.scale_factor());
        }
    }

    fn ask_frame(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn turn_page(&mut self, delta: MouseScrollDelta, phase: TouchPhase) {
        let Some(window) = self.window.clone() else {
            return;
        };
        if !self.reading {
            if let Some(shelf) = &mut self.shelf {
                shelf.roll(match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y as f64 * NOTCH * window.scale_factor(),
                    MouseScrollDelta::PixelDelta(pos) => -pos.y,
                });
                window.request_redraw();
            }
            return;
        }
        let width = window.inner_size().width as f64;
        if width <= 0.0 {
            return;
        }
        self.let_go();
        match delta {
            MouseScrollDelta::LineDelta(x, y) => {
                let toward_next = if x.abs() >= y.abs() { -x } else { -y };
                if toward_next > 0.0 {
                    self.nudge(1);
                } else if toward_next < 0.0 {
                    self.nudge(-1);
                }
            }
            MouseScrollDelta::PixelDelta(pos) => {
                if phase == TouchPhase::Started {
                    self.glide = None;
                    self.goal = 0;
                }
                // A positive wheel delta moves the text down or right, back toward earlier pages.
                self.shift -= pos.x + pos.y;
                self.clamp_shift();
                self.dragging = true;
                self.quiet = Some(Instant::now());
                window.request_redraw();
            }
        }
    }

    fn nudge(&mut self, dir: i32) {
        if dir == 0 {
            return;
        }
        self.fit();
        if dir < 0 {
            self.ensure_prev();
        }
        let next_goal = self.goal + dir;
        if next_goal > 0 && self.goal >= 0 && self.furthest_forward() == Some(0) {
            return;
        }
        if next_goal < 0 && self.goal <= 0 && self.place == 0 {
            return;
        }
        self.goal = next_goal;
        self.clamp_goal_to_book();
        self.retarget();
    }

    /// Point the glide at the pages owed. A press that arrives mid-slide moves
    /// the destination. It does not wait for this slide to rest and start another.
    fn retarget(&mut self) {
        if self.dragging || self.flow.is_some() {
            return;
        }
        self.fit();
        if self.goal < 0 {
            self.ensure_prev();
        }
        self.clamp_goal_to_book();
        let target = self.pixel_goal();
        if self
            .glide
            .as_ref()
            .is_some_and(|glide| (glide.to - target).abs() < 0.5)
        {
            return;
        }
        if self.glide.is_none() && (self.shift - target).abs() < 0.5 {
            return;
        }
        let velocity = self.glide_speed();
        let step = self.sheet_step().max(1.0);
        self.glide = Some(Glide {
            from: self.shift,
            to: target,
            started: Instant::now(),
            duration: glide_duration(target - self.shift, velocity, step),
        });
        self.ask_frame();
    }

    /// The display asks for the next frame. A timer at 16ms drifts off the refresh.
    fn pump(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = self.window.clone() else {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };
        if self.dragging
            && self
                .quiet
                .is_some_and(|quiet| quiet.elapsed() >= Duration::from_millis(90))
        {
            let step = self.sheet_step();
            let commit = step * 0.18;
            self.dragging = false;
            self.quiet = None;
            if self.shift > commit {
                self.goal = 1;
            } else if self.shift < -commit {
                self.goal = -1;
            } else {
                self.goal = 0;
            }
            self.retarget();
        }
        if self.dragging {
            if let Some(quiet) = self.quiet {
                event_loop
                    .set_control_flow(ControlFlow::WaitUntil(quiet + Duration::from_millis(90)));
                return;
            }
        }
        if self.glide.is_some() || self.flow.is_some() {
            window.request_redraw();
        }
        let now = Instant::now();
        let waits = [self.save_after_pause(now), self.rest_pointer(now)];
        event_loop.set_control_flow(match waits.into_iter().flatten().min() {
            Some(later) => ControlFlow::WaitUntil(later),
            None => ControlFlow::Wait,
        });
    }

    /// The mouse was touched, so the pointer is wanted.
    fn stir(&mut self, now: Instant) {
        self.stirred = Some(now);
        self.show_pointer(true);
    }

    /// Takes the pointer off the page once the mouse has been still. The desktop
    /// draws the pointer, so it keeps the reader's own style and is only hidden.
    /// Until then, answers when to look again.
    fn rest_pointer(&mut self, now: Instant) -> Option<Instant> {
        if !self.reading || self.hidden || self.selecting {
            return None;
        }
        let due = self.stirred? + STILL;
        if now < due {
            return Some(due);
        }
        self.show_pointer(false);
        None
    }

    fn show_pointer(&mut self, show: bool) {
        if self.hidden != show {
            return;
        }
        self.hidden = !show;
        if let Some(window) = &self.window {
            window.set_cursor_visible(show);
        }
    }

    /// Saves once the reader has stayed on a page. Until then, answers when to look again.
    fn save_after_pause(&mut self, now: Instant) -> Option<Instant> {
        let moved = self.moved.map(|at| at + PAUSE);
        let marked = self.marked.map(|at| at + DRY);
        let due = [moved, marked].into_iter().flatten().min()?;
        if now < due {
            return Some(due);
        }
        self.save_marks();
        None
    }

    fn save_marks(&mut self) {
        self.moved = None;
        if self.kept == self.saved && self.marked.is_none() {
            return;
        }
        self.marked = None;
        self.saved = self.kept;
        if let Some(keeper) = &self.keeper {
            keeper.save(keep::Marks {
                bookmark: self.kept,
                highlights: self.highlights.iter().map(Highlight::line).collect(),
            });
        }
    }

    /// Takes in the lines it understands and answers with those. Should two of them
    /// share a word, the later line wins, as it would have on the page.
    fn open_highlights(&mut self, lines: &[String]) -> Vec<String> {
        let mut known = Vec::new();
        for line in lines {
            if let Some(one) = Highlight::read(line, &self.words) {
                let ink = Some(one.ink);
                self.highlights = lay(&self.highlights, one.from, one.to, ink, &self.words);
                known.push(line.clone());
            }
        }
        known
    }

    /// H. Moves the selected words, or the highlight that was clicked, to the next ink.
    fn press_h(&mut self, now: Instant) {
        if !self.reading || self.selecting {
            return;
        }
        if self.cycle.is_none() {
            self.cycle = match self.selection() {
                Some((lo, hi)) => Cycle::on_words(lo, hi, &self.words, &self.highlights),
                None => self.focus.and_then(|at| Cycle::on_click(at, &self.words, &self.highlights)),
            };
        }
        // After a page turn the words may be out of sight. Nothing changes unseen.
        let page = self.spread.as_ref().map(|spread| &spread.current);
        let seen = |cycle: &&mut Cycle| page.is_some_and(|page| cycle.touches(page.start, page.end));
        let Some(cycle) = self.cycle.as_mut().filter(seen) else {
            self.cycle = None;
            return;
        };
        cycle.press(&self.words, &mut self.highlights);
        self.revision = self.revision.wrapping_add(1);
        self.marked = Some(now);
        self.ask_frame();
    }

    fn step_glide(&mut self) {
        let Some(glide) = &self.glide else {
            return;
        };
        let from = glide.from;
        let to = glide.to;
        let dur = glide.duration.as_secs_f64();
        let t = if dur <= 1e-6 {
            1.0
        } else {
            glide.started.elapsed().as_secs_f64() / dur
        };
        if t >= 1.0 {
            self.shift = to;
            self.glide = None;
        } else {
            let eased = ease_out(t);
            self.shift = from + (to - from) * eased;
        }
    }

    /// A sheet that has reached the center is committed, and the glide keeps going
    /// in the new coordinate. The eye stays on one continuous slide.
    fn cross_pages(&mut self) {
        let step = self.sheet_step();
        if step < 1.0 {
            return;
        }
        while self.shift >= step - 1.0 {
            if !self.cross_forward(step) {
                break;
            }
        }
        while self.shift <= -step + 1.0 {
            if !self.cross_back(step) {
                break;
            }
        }
        if self.glide.is_none() && self.goal == 0 && self.shift.abs() < 1.0 {
            self.shift = 0.0;
        }
    }

    fn cross_forward(&mut self, step: f64) -> bool {
        let more_after = self.goal > 1;
        let staged = self
            .spread
            .as_ref()
            .is_some_and(|spread| spread.staged_next.is_some());
        let has_next = self
            .spread
            .as_ref()
            .is_some_and(|spread| spread.next.is_some());
        if !has_next {
            self.goal = self.goal.min(0);
            self.shift = self.shift.min(0.0);
            self.glide = None;
            return false;
        }
        if more_after && !staged {
            self.shift = step - 1.0;
            self.glide = None;
            return false;
        }
        let remainder = self.shift - step;
        if !self.commit_forward() {
            self.goal = self.goal.min(0);
            self.glide = None;
            return false;
        }
        self.shift = remainder;
        self.goal -= 1;
        if let Some(glide) = &mut self.glide {
            glide.from -= step;
            glide.to -= step;
        }
        true
    }

    fn cross_back(&mut self, step: f64) -> bool {
        let more_after = self.goal < -1;
        let staged = self
            .spread
            .as_ref()
            .is_some_and(|spread| spread.staged_prev.is_some());
        let has_prev = self.place > 0
            && self
                .spread
                .as_ref()
                .is_some_and(|spread| spread.prev.is_some());
        if !has_prev {
            self.goal = self.goal.max(0);
            self.shift = self.shift.max(0.0);
            self.glide = None;
            return false;
        }
        if more_after && !staged {
            self.shift = -step + 1.0;
            self.glide = None;
            return false;
        }
        let remainder = self.shift + step;
        if !self.commit_back() {
            self.goal = self.goal.max(0);
            self.glide = None;
            return false;
        }
        self.shift = remainder;
        self.goal += 1;
        if let Some(glide) = &mut self.glide {
            glide.from += step;
            glide.to += step;
        }
        true
    }

    /// Runs after the frame is on screen. A press that outruns the pictures
    /// waits here, one new sheet a frame, then the same glide continues. The answer
    /// is whether another frame is needed.
    fn after_frame(&mut self) -> bool {
        self.clamp_goal_to_book();
        if self.recolor_one_hidden() {
            return true;
        }
        if self.runway_short() {
            self.prepare_far_page();
            self.retarget();
        } else if self.glide.is_none() && !self.dragging {
            self.prepare_far_page();
        }
        self.glide.is_some() || self.flow.is_some()
    }

    fn commit_forward(&mut self) -> bool {
        let fallback = {
            let Some(spread) = &mut self.spread else {
                return false;
            };
            let Some(arrived) = spread.next.take() else {
                return false;
            };
            let left = std::mem::replace(&mut spread.current, arrived);
            spread.prev = Some(left);
            spread.staged_prev = None;
            let staged = spread.staged_next.take();
            self.place = spread.current.start;
            self.kept = self.place;
            self.moved = Some(Instant::now());
            if spread.starts.last().is_some_and(|last| *last < self.place) {
                spread.starts.push(self.place);
            }
            if let Some(page) = staged {
                spread.next = Some(page);
                return true;
            }
            let end = spread.current.end;
            if end >= self.words.len() {
                spread.next = None;
                return true;
            }
            (end, spread.width, spread.height, spread.scale_bits)
        };
        let (end, width, height, bits) = fallback;
        let mut next = layout_sheet(
            &self.words,
            end,
            &self.roman,
            &self.italic,
            &self.bold,
            &self.bold_italic,
            &self.marks,
            width,
            height,
            f64::from_bits(bits),
        );
        stamp_page(
            &mut next,
            &self.roman,
            &self.italic,
            &self.bold,
            &self.bold_italic,
            &mut self.rasters,
            Dress {
                theme: self.theme,
                highlights: &self.highlights,
                revision: self.revision,
            },
        );
        if let Some(spread) = &mut self.spread {
            spread.next = Some(next);
        }
        true
    }

    fn commit_back(&mut self) -> bool {
        let Some(spread) = &mut self.spread else {
            return false;
        };
        let Some(prev) = spread.prev.take() else {
            return false;
        };
        let left = std::mem::replace(&mut spread.current, prev);
        spread.next = Some(left);
        spread.staged_next = None;
        spread.prev = spread.staged_prev.take();
        self.place = spread.current.start;
        self.kept = self.place;
        self.moved = Some(Instant::now());
        self.ensure_prev();
        true
    }

    fn redraw(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let size = window.inner_size();
        let scale = window.scale_factor();
        let Some(width) = NonZeroU32::new(size.width) else {
            return;
        };
        let Some(height) = NonZeroU32::new(size.height) else {
            return;
        };
        if self.reading {
            self.ensure_spread(width.get(), height.get(), scale);
            self.step_flow(Instant::now());
            self.step_glide();
            if !self.dragging {
                self.cross_pages();
            }
            self.clamp_shift();
            self.recolor_on_screen();
            self.aim();
        }
        let selected = if self.reading && self.cycle.is_none() {
            self.selection()
        } else {
            None
        };
        if let (Some(shelf), Some(wake)) = (&mut self.shelf, &self.wake) {
            let wake = wake.clone();
            shelf.fetch_covers(width.get(), scale, move || {
                let _ = wake.send_event(());
            });
        }
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        surface
            .resize(width, height)
            .expect("the window refused a size");
        let mut buffer = surface.buffer_mut().expect("the window refused a frame");
        if let Some(notice) = &self.notice {
            buffer.fill(self.theme.paper());
            let (w, h) = (width.get() as i32, height.get() as i32);
            let edge = w / 10;
            write_centered(
                &mut buffer,
                width.get(),
                height.get(),
                scale,
                &self.roman,
                notice,
                (edge, 0, w - 2 * edge, h),
                self.theme,
            );
        } else if self.reading {
            buffer.fill(self.theme.paper());
            let shift = self.shift;
            let (page_x, page_y, _, _) = sheet_box(width.get(), height.get(), scale);
            let step = turn_step(width.get(), page_x);
            let (here, ahead, behind) = neighbor_x(page_x, step, shift);
            let spread = self.spread.as_ref().expect("the book has no page");
            blit_sheet(
                &mut buffer,
                width.get(),
                height.get(),
                &spread.current,
                here,
                page_y,
                selected,
                self.theme,
            );
            if shift > 0.0 {
                if let Some(next) = &spread.next {
                    blit_sheet(
                        &mut buffer,
                        width.get(),
                        height.get(),
                        next,
                        ahead,
                        page_y,
                        selected,
                        self.theme,
                    );
                }
            } else if shift < 0.0 {
                if let Some(prev) = &spread.prev {
                    blit_sheet(
                        &mut buffer,
                        width.get(),
                        height.get(),
                        prev,
                        behind,
                        page_y,
                        selected,
                        self.theme,
                    );
                }
            }
        } else if let Some(shelf) = &mut self.shelf {
            shelf.paint(
                &mut buffer,
                width.get(),
                height.get(),
                scale,
                &self.roman,
                self.theme,
            );
        } else {
            buffer.fill(self.theme.paper());
        }
        buffer.present().expect("the window refused the frame");
        if self.reading {
            if self.after_frame() {
                window.request_redraw();
            }
        }
    }

    fn ensure_spread(&mut self, width: u32, height: u32, scale: f64) {
        let scale = sane_scale(scale);
        let bits = scale.to_bits();
        let same = self.spread.as_ref().is_some_and(|spread| {
            spread.width == width && spread.height == height && spread.scale_bits == bits
        });
        if same {
            return;
        }
        if self
            .spread
            .as_ref()
            .is_some_and(|spread| spread.scale_bits != bits)
        {
            self.rasters.clear();
        }
        self.shift = 0.0;
        self.glide = None;
        self.goal = 0;
        self.dragging = false;
        let (_, _, page_w, page_h) = sheet_box(width, height, scale);
        let faces = Faces {
            roman: &self.roman,
            italic: &self.italic,
            bold: &self.bold,
            bold_italic: &self.bold_italic,
        };
        let starts = page_starts(
            &self.words,
            self.kept,
            &faces,
            &self.marks,
            page_w,
            page_h,
            scale,
        );
        let mut current = layout_sheet(
            &self.words,
            starts[starts.len() - 1],
            &self.roman,
            &self.italic,
            &self.bold,
            &self.bold_italic,
            &self.marks,
            width,
            height,
            scale,
        );
        let mut next = if current.end < self.words.len() {
            Some(layout_sheet(
                &self.words,
                current.end,
                &self.roman,
                &self.italic,
                &self.bold,
                &self.bold_italic,
                &self.marks,
                width,
                height,
                scale,
            ))
        } else {
            None
        };
        stamp_page(
            &mut current,
            &self.roman,
            &self.italic,
            &self.bold,
            &self.bold_italic,
            &mut self.rasters,
            Dress {
                theme: self.theme,
                highlights: &self.highlights,
                revision: self.revision,
            },
        );
        if let Some(page) = &mut next {
            stamp_page(
                page,
                &self.roman,
                &self.italic,
                &self.bold,
                &self.bold_italic,
                &mut self.rasters,
                Dress {
                    theme: self.theme,
                    highlights: &self.highlights,
                    revision: self.revision,
                },
            );
        }
        self.place = current.start;
        self.spread = Some(Spread {
            width,
            height,
            scale_bits: bits,
            starts,
            current,
            next,
            prev: None,
            staged_next: None,
            staged_prev: None,
        });
        self.ensure_prev();
    }

    fn sheet_step(&self) -> f64 {
        let Some(spread) = &self.spread else {
            return 1.0;
        };
        let scale = f64::from_bits(spread.scale_bits);
        let (page_x, _, _, _) = sheet_box(spread.width, spread.height, scale);
        turn_step(spread.width, page_x)
    }

    fn pixel_goal(&self) -> f64 {
        let step = self.sheet_step();
        let pages = if self.goal >= 0 {
            self.goal.min(self.reachable_forward())
        } else {
            -((-self.goal).min(self.reachable_back()))
        };
        pages as f64 * step
    }

    fn reachable_forward(&self) -> i32 {
        let Some(spread) = &self.spread else {
            return 0;
        };
        match (&spread.next, &spread.staged_next) {
            (None, _) => 0,
            (Some(_), None) => 1,
            (Some(_), Some(_)) => 2,
        }
    }

    fn reachable_back(&self) -> i32 {
        if self.place == 0 {
            return 0;
        }
        let Some(spread) = &self.spread else {
            return 0;
        };
        match (&spread.prev, &spread.staged_prev) {
            (None, _) => 0,
            (Some(_), None) => 1,
            (Some(_), Some(_)) => 2,
        }
    }

    /// `Some` when the book itself ends within the pages we already hold.
    fn furthest_forward(&self) -> Option<i32> {
        let spread = self.spread.as_ref()?;
        match &spread.next {
            None => Some(0),
            Some(next) if next.end >= self.words.len() => Some(1),
            Some(_) => None,
        }
    }

    fn furthest_back(&self) -> Option<i32> {
        if self.place == 0 {
            return Some(0);
        }
        let spread = self.spread.as_ref()?;
        match &spread.prev {
            None => None,
            Some(prev) if prev.start == 0 => Some(-1),
            Some(_) => None,
        }
    }

    fn clamp_goal_to_book(&mut self) {
        if let Some(limit) = self.furthest_forward() {
            if self.goal > limit {
                self.goal = limit;
            }
        }
        if let Some(limit) = self.furthest_back() {
            if self.goal < limit {
                self.goal = limit;
            }
        }
    }

    fn runway_short(&self) -> bool {
        if self.dragging {
            return false;
        }
        self.goal > self.reachable_forward() || self.goal < -self.reachable_back()
    }

    /// One sheet past the neighbor. During a burst this runs after the frame is
    /// up, so the slide itself still only copies pictures.
    fn prepare_far_page(&mut self) {
        if self.dragging {
            return;
        }
        let forward = if self.goal != 0 {
            self.goal > 0
        } else {
            self.shift >= 0.0
        };
        if forward {
            self.stage_after_next();
        } else {
            self.stage_before_prev();
        }
    }

    fn stage_after_next(&mut self) {
        let Some(end) = self.spread.as_ref().and_then(|spread| {
            if spread.staged_next.is_some() {
                return None;
            }
            let next = spread.next.as_ref()?;
            (next.end < self.words.len()).then_some(next.end)
        }) else {
            return;
        };
        let Some(page) = self.layout_at(end) else {
            return;
        };
        if let Some(spread) = &mut self.spread {
            spread.staged_next = Some(page);
        }
    }

    fn stage_before_prev(&mut self) {
        let Some(start) = self.spread.as_ref().and_then(|spread| {
            if spread.staged_prev.is_some() {
                return None;
            }
            spread.start_before(spread.prev.as_ref()?.start)
        }) else {
            return;
        };
        let page = self.layout_at(start);
        if let Some(spread) = &mut self.spread {
            spread.staged_prev = page;
        }
    }

    fn layout_at(&mut self, start: usize) -> Option<Page> {
        let spread = self.spread.as_ref()?;
        let width = spread.width;
        let height = spread.height;
        let scale = f64::from_bits(spread.scale_bits);
        let mut page = layout_sheet(
            &self.words,
            start,
            &self.roman,
            &self.italic,
            &self.bold,
            &self.bold_italic,
            &self.marks,
            width,
            height,
            scale,
        );
        stamp_page(
            &mut page,
            &self.roman,
            &self.italic,
            &self.bold,
            &self.bold_italic,
            &mut self.rasters,
            Dress {
                theme: self.theme,
                highlights: &self.highlights,
                revision: self.revision,
            },
        );
        Some(page)
    }

    fn ensure_prev(&mut self) {
        let Some(start) = self.spread.as_ref().and_then(|spread| {
            if spread.prev.is_some() {
                return None;
            }
            spread.start_before(spread.current.start)
        }) else {
            return;
        };
        let page = self.layout_at(start);
        if let Some(spread) = &mut self.spread {
            spread.prev = page;
        }
    }

    fn clamp_shift(&mut self) {
        if self.shift < 0.0 {
            self.ensure_prev();
        }
        let step = self.sheet_step();
        let min = if self.place == 0 { 0.0 } else { -step };
        let max = if self
            .spread
            .as_ref()
            .is_some_and(|spread| spread.next.is_some())
        {
            step
        } else {
            0.0
        };
        if self.shift < min {
            self.shift = min;
        }
        if self.shift > max {
            self.shift = max;
        }
    }

    fn click_shelf(&mut self) {
        let (Some(window), Some(shelf)) = (&self.window, &self.shelf) else {
            return;
        };
        let (width, scale) = (window.inner_size().width, window.scale_factor());
        if let Some(book) = shelf.book_at(self.cursor, width, scale) {
            let book = book.to_owned();
            self.open(&book);
        }
    }

    fn press_left(&mut self) {
        if self.notice.is_some() {
            self.step_back();
            return;
        }
        if !self.reading {
            self.click_shelf();
            return;
        }
        self.fit();
        self.cycle = None;
        let Some(at) = self.caret_at_cursor() else {
            self.anchor = None;
            self.focus = None;
            self.selecting = false;
            self.last_click = None;
            self.ask_frame();
            return;
        };
        let n = self.note_click();
        self.select_by = match n {
            2 => SelectBy::Word,
            3 => SelectBy::Paragraph,
            _ => SelectBy::Letter,
        };
        self.anchor = Some(at);
        self.focus = Some(at);
        self.selecting = true;
        self.ask_frame();
    }

    fn release_left(&mut self) {
        if !self.selecting {
            return;
        }
        self.selecting = false;
        // Middle-click paste reads the primary selection. Ctrl+C is separate.
        self.publish(Copied::Selection);
    }

    fn drag_selection(&mut self) {
        if !self.selecting {
            return;
        }
        let Some(at) = self.caret_at_cursor() else {
            return;
        };
        if self.focus == Some(at) {
            return;
        }
        self.focus = Some(at);
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn on_key(&mut self, event: KeyEvent) {
        if event.state != ElementState::Pressed {
            self.arrow_page(event);
            return;
        }
        let ctrl = self.mods.control_key() && !self.mods.alt_key();
        // Holding the keys down would flicker, so only the first press counts.
        if ctrl && matches!(&event.logical_key, Key::Character(text) if text == "/") {
            if !event.repeat {
                self.switch_theme();
            }
            return;
        }
        if ctrl
            && matches!(&event.logical_key, Key::Character(text) if text.eq_ignore_ascii_case("o"))
        {
            if !event.repeat {
                self.pick(self.mods.shift_key());
            }
            return;
        }
        if self.notice.is_some() || event.logical_key == Key::Named(NamedKey::Escape) {
            if event.repeat {
                return;
            }
            self.step_back();
            return;
        }
        let plain = !self.mods.control_key() && !self.mods.alt_key() && !self.mods.super_key();
        if plain && matches!(&event.logical_key, Key::Character(text) if text.eq_ignore_ascii_case("h"))
        {
            if !event.repeat {
                self.press_h(Instant::now());
            }
            return;
        }
        let copy = ctrl
            && matches!(&event.logical_key, Key::Character(text) if text.eq_ignore_ascii_case("c"));
        if copy {
            self.publish(Copied::Clipboard);
            return;
        }
        self.arrow_page(event);
    }

    /// Only the choice changes here. Each page knows the colors it was drawn in, so
    /// the next frame redraws what shows and later frames catch up on the rest.
    fn switch_theme(&mut self) {
        self.theme = self.theme.other();
        if let Some(file) = &self.theme_file {
            keep::write_theme(file, self.theme.name());
        }
        if let Some(window) = &self.window {
            #[cfg(windows)]
            title_bar::paint(window, self.theme);
            window.request_redraw();
        }
    }

    fn recolor_on_screen(&mut self) {
        let Some(spread) = &mut self.spread else {
            return;
        };
        while let Some(page) = spread.stale_on_screen((self.theme, self.revision), self.shift) {
            stamp_page(
                page,
                &self.roman,
                &self.italic,
                &self.bold,
                &self.bold_italic,
                &mut self.rasters,
                Dress {
                    theme: self.theme,
                    highlights: &self.highlights,
                    revision: self.revision,
                },
            );
        }
    }

    /// One hidden page a frame, so a turn right after a switch stays smooth.
    fn recolor_one_hidden(&mut self) -> bool {
        let Some(page) = self
            .spread
            .as_mut()
            .and_then(|spread| spread.stale((self.theme, self.revision)))
        else {
            return false;
        };
        stamp_page(
            page,
            &self.roman,
            &self.italic,
            &self.bold,
            &self.bold_italic,
            &mut self.rasters,
            Dress {
                theme: self.theme,
                highlights: &self.highlights,
                revision: self.revision,
            },
        );
        true
    }

    /// One, two, three: a letter, the word around it, the paragraph around it.
    /// The next click in the same spot starts over. A click elsewhere starts at one.
    fn note_click(&mut self) -> u8 {
        let scale = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        let slop = (12.0 * sane_scale(scale)).max(8.0);
        let (x, y) = self.cursor;
        let now = Instant::now();
        let n = match self.last_click {
            Some(prev)
                if now.duration_since(prev.at) < Duration::from_millis(400)
                    && (prev.x - x).abs() <= slop
                    && (prev.y - y).abs() <= slop =>
            {
                prev.n % 3 + 1
            }
            _ => 1,
        };
        self.last_click = Some(Click { at: now, x, y, n });
        n
    }

    fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        let focus = self.focus?;
        selection_range(&self.words, anchor, focus, self.select_by)
    }

    /// The window is the page, so every point in it belongs to some letter. While a
    /// page slides, that is a letter on whichever page is nearer.
    fn caret_at_cursor(&self) -> Option<usize> {
        let spread = self.spread.as_ref()?;
        let scale = f64::from_bits(spread.scale_bits);
        let (page_x, page_y, _, _) = sheet_box(spread.width, spread.height, scale);
        let step = turn_step(spread.width, page_x);
        let (here, ahead, behind) = neighbor_x(page_x, step, self.shift);
        let beside = if self.shift > 0.0 {
            spread.next.as_ref().map(|page| (page, ahead))
        } else if self.shift < 0.0 {
            spread.prev.as_ref().map(|page| (page, behind))
        } else {
            None
        };
        let (cx, cy) = self.cursor;
        let away = |(page, x): (&Page, f64)| (x - cx).max(cx - x - page.width as f64).max(0.0);
        let (page, x) = match beside {
            Some(other) if away(other) < away((&spread.current, here)) => other,
            _ => (&spread.current, here),
        };
        let local_x = (cx - x.round()) as f32;
        let local_y = (cy - page_y.round()) as f32;
        Some(caret_on_page(page, local_x, local_y))
    }

    fn aim(&mut self) {
        let over = self.reading;
        if over == self.beam {
            return;
        }
        self.beam = over;
        if let Some(window) = &self.window {
            window.set_cursor(if over {
                CursorIcon::Text
            } else {
                CursorIcon::Default
            });
        }
    }

    fn publish(&mut self, to: Copied) {
        // Selecting must not replace what was copied with Ctrl+C.
        if cfg!(windows) && to == Copied::Selection {
            return;
        }
        let Some((lo, hi)) = self.selection() else {
            return;
        };
        let text = selected_text(&self.words, lo, hi);
        if text.is_empty() {
            return;
        }
        if self.clipboard.is_none() {
            self.clipboard = Clipboard::new().ok();
        }
        let Some(clipboard) = self.clipboard.as_mut() else {
            return;
        };
        // Owning the clipboard would freeze the window until the next copy.
        // The setter hands the text to a short-lived process and returns.
        #[cfg(not(windows))]
        let setter = clipboard.set().clipboard(match to {
            Copied::Selection => LinuxClipboardKind::Primary,
            Copied::Clipboard => LinuxClipboardKind::Clipboard,
        });
        #[cfg(windows)]
        let setter = clipboard.set();
        if let Err(err) = setter.text(text) {
            eprintln!("clipboard: {err}");
        }
    }
}

fn sane_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// Cubic ease-out. The sheet leaves promptly and uses the rest of the turn to settle.
fn ease_out(t: f64) -> f64 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

fn glide_velocity(from: f64, to: f64, t: f64, duration: Duration) -> f64 {
    let dur = duration.as_secs_f64();
    if dur <= 1e-6 {
        return 0.0;
    }
    let u = 1.0 - t.clamp(0.0, 1.0);
    (to - from) * 3.0 * u * u / dur
}

/// How long the remaining distance should take. A sheet that is already moving
/// keeps that speed when it would arrive sooner than one turn per step. A press
/// that finds the sheet nearly stopped takes the one-step pace, so it does not crawl.
fn glide_duration(remaining: f64, velocity: f64, step: f64) -> Duration {
    let distance = remaining.abs();
    let step = step.max(1.0);
    if distance < 0.5 {
        return Duration::from_millis(1);
    }
    let per_step = TURN.as_secs_f64() * (distance / step);
    let same_way = velocity.signum() == remaining.signum() && velocity.abs() > 1.0;
    let secs = if same_way {
        let matched = 3.0 * distance / velocity.abs();
        matched.min(per_step)
    } else {
        per_step
    };
    Duration::from_secs_f64(secs.clamp(0.05, 8.0))
}

/// How far a sheet travels to trade places with its neighbor.
/// The neighbor rests just off the window's edge, so the black already beside
/// the page is the gap, and the next page does not pop into that margin.
fn turn_step(window_w: u32, page_x: f64) -> f64 {
    (window_w as f64 - page_x).max(1.0)
}

/// Current sheet, the one ahead, and the one behind, for a shift toward the next page.
fn neighbor_x(page_x: f64, step: f64, shift: f64) -> (f64, f64, f64) {
    (page_x - shift, page_x + step - shift, page_x - step - shift)
}

/// The white page, centered in the black window. Wider windows keep the book shape
/// and leave the extra black at the sides.
fn sheet_box(width: u32, height: u32, scale: f64) -> (f64, f64, u32, u32) {
    let scale = sane_scale(scale);
    let frame = (PAGE_FRAME * scale).max(8.0);
    let max_w = (width as f64 - frame * 2.0).max(1.0);
    let max_h = (height as f64 - frame * 2.0).max(1.0);
    let mut page_h = max_h;
    let mut page_w = page_h * PAGE_RATIO;
    if page_w > max_w {
        page_w = max_w;
        page_h = page_w / PAGE_RATIO;
    }
    let page_w = page_w.round().max(1.0) as u32;
    let page_h = page_h.round().max(1.0) as u32;
    let x = (width as f64 - page_w as f64) / 2.0;
    let y = (height as f64 - page_h as f64) / 2.0;
    (x, y, page_w, page_h)
}

fn layout_sheet(
    words: &str,
    start: usize,
    roman: &Font,
    italic: &Font,
    bold: &Font,
    bold_italic: &Font,
    marks: &[Mark],
    width: u32,
    height: u32,
    scale: f64,
) -> Page {
    let faces = Faces {
        roman,
        italic,
        bold,
        bold_italic,
    };
    let (_, _, page_w, page_h) = sheet_box(width, height, scale);
    layout_page(words, start, &faces, marks, page_w, page_h, scale)
}

struct Tok {
    italic: bool,
    ch: char,
    w: f32,
    at: usize,
}

fn frame_for(roman: &Font, width: u32, height: u32, scale: f64) -> Frame {
    let scale = sane_scale(scale);
    let px = (TEXT_PX * scale) as f32;
    let base_line = match roman.horizontal_line_metrics(px) {
        Some(metrics) => metrics.new_line_size,
        None => px * 1.2,
    };
    let line_h = (base_line * 1.15).max(1.0);
    let margin_x = (PAGE_MARGIN * scale).max(8.0) as f32;
    let margin_y = margin_x;
    let mut measure = width as f32 - margin_x * 2.0;
    let cap = (MEASURE * scale) as f32;
    if measure > cap {
        measure = cap;
    }
    if measure < px * 4.0 {
        measure = (width as f32 * 0.9).max(px);
    }
    let room = (height as f32 - margin_y * 2.0).max(line_h);
    Frame {
        px,
        margin_x,
        margin_y,
        measure,
        room,
    }
}

fn layout_page(
    words: &str,
    start: usize,
    faces: &Faces,
    marks: &[Mark],
    width: u32,
    height: u32,
    scale: f64,
) -> Page {
    let frame = frame_for(faces.roman, width, height, scale);
    let start = floor_char(words, start.min(words.len()));
    let (lines, end) = break_lines(words, start, &frame, faces, marks);
    Page {
        start,
        end,
        lines,
        width,
        height,
        margin_x: frame.margin_x,
        margin_y: frame.margin_y,
        picture: Vec::new(),
        drawn_in: None,
    }
}

/// Where every page begins, front to back, through the page that holds `through`.
/// Each page starts exactly where the one before it stopped, so no word can fall
/// between two pages or land on both.
fn page_starts(
    words: &str,
    through: usize,
    faces: &Faces,
    marks: &[Mark],
    width: u32,
    height: u32,
    scale: f64,
) -> Vec<usize> {
    let frame = frame_for(faces.roman, width, height, scale);
    let mut starts = vec![0];
    let mut at = 0;
    loop {
        let (_, end) = break_lines(words, at, &frame, faces, marks);
        if end <= at || end > through || end >= words.len() {
            return starts;
        }
        starts.push(end);
        at = end;
    }
}

fn break_lines(
    words: &str,
    start: usize,
    frame: &Frame,
    faces: &Faces,
    marks: &[Mark],
) -> (Vec<Line>, usize) {
    let max_height = frame.room;
    let looks = looks_for(frame, faces);
    // This runs for every letter, so plain letters skip the hashing.
    let mut plain = [[f32::NAN; 128]; 8];
    let mut widths: HashMap<(usize, char), f32> = HashMap::new();
    let mut here = role_at(marks, start);
    let mut ahead = marks.partition_point(|mark| mark.at <= start);
    let mut lines = Vec::new();
    let mut line: Vec<Tok> = Vec::new();
    let mut line_w = 0.0f32;
    let mut line_at: Option<usize> = None;
    let mut italic_on = italic_near(words, marks, start);
    let mut last_space: Option<usize> = None;
    let mut byte = start;

    for ch in words[start..].chars() {
        let at = byte;
        byte += ch.len_utf8();
        if ch == '\r' {
            continue;
        }
        // The file marks author italics with ‹ ›. The reader draws those words
        // in italic and does not draw the marks.
        if ch == '\u{2039}' {
            italic_on = true;
            continue;
        }
        if ch == '\u{203a}' {
            italic_on = false;
            continue;
        }
        if ch == '\n' {
            let begin = line_at.unwrap_or(at);
            let role = role_at(&marks, begin);
            if !emit(
                &mut lines,
                &mut line,
                begin,
                true,
                role,
                &looks,
                frame.measure,
                max_height,
            ) {
                return (lines, begin);
            }
            line_w = 0.0;
            line_at = None;
            last_space = None;
            continue;
        }

        while let Some(mark) = marks.get(ahead).filter(|mark| mark.at <= at) {
            here = mark.role;
            ahead += 1;
        }
        let role = here;
        let look = &looks[role as usize];
        let style = role as usize * 2 + italic_on as usize;
        let measure = || {
            faces
                .pick(look.bold, italic_on)
                .metrics(ch, look.px)
                .advance_width
        };
        let w = if ch.is_ascii() {
            let slot = &mut plain[style][ch as usize];
            if slot.is_nan() {
                *slot = measure();
            }
            *slot
        } else {
            *widths.entry((style, ch)).or_insert_with(measure)
        };
        if ch != ' ' && line_w + w > frame.measure && !line.is_empty() {
            let begin = line_at.unwrap_or(at);
            if let Some(space) = last_space {
                let mut rest = line.split_off(space + 1);
                line.pop();
                if !emit(
                    &mut lines,
                    &mut line,
                    begin,
                    false,
                    role,
                    &looks,
                    frame.measure,
                    max_height,
                ) {
                    return (lines, begin);
                }
                while rest.first().is_some_and(|tok| tok.ch == ' ') {
                    rest.remove(0);
                }
                line = rest;
                line_w = line.iter().map(|tok| tok.w).sum();
                line_at = line.first().map(|tok| tok.at);
            } else {
                if !emit(
                    &mut lines,
                    &mut line,
                    begin,
                    false,
                    role,
                    &looks,
                    frame.measure,
                    max_height,
                ) {
                    return (lines, begin);
                }
                line_w = 0.0;
                line_at = None;
            }
            last_space = None;
            if !line.is_empty() && !fits(&lines, look.line_h, max_height) {
                let end = line[0].at;
                return (lines, end);
            }
        }
        if line_at.is_none() {
            line_at = Some(at);
        }
        if ch == ' ' {
            last_space = Some(line.len());
        }
        line.push(Tok {
            italic: italic_on,
            ch,
            w,
            at,
        });
        line_w += w;
    }

    if !line.is_empty() {
        let begin = line_at.unwrap_or(start);
        let role = role_at(&marks, begin);
        if !emit(
            &mut lines,
            &mut line,
            begin,
            false,
            role,
            &looks,
            frame.measure,
            max_height,
        ) {
            return (lines, begin);
        }
    }
    (lines, words.len())
}

fn fits(lines: &[Line], line_h: f32, max_height: f32) -> bool {
    lines.is_empty()
        || lines.iter().map(|line| line.line_h).sum::<f32>() + line_h <= max_height + 0.5
}

fn emit(
    lines: &mut Vec<Line>,
    line: &mut Vec<Tok>,
    begin: usize,
    keep_empty: bool,
    role: Role,
    looks: &[Look; 4],
    measure: f32,
    max_height: f32,
) -> bool {
    let look = if line.is_empty() {
        &looks[Role::Body as usize]
    } else {
        &looks[role as usize]
    };
    if !fits(lines, look.line_h, max_height) {
        return false;
    }
    if line.is_empty() {
        if keep_empty {
            lines.push(Line {
                at: begin,
                glyphs: Vec::new(),
                px: look.px,
                ascent: look.ascent,
                line_h: look.line_h,
            });
        }
        return true;
    }
    while line.last().is_some_and(|tok| tok.ch == ' ') {
        line.pop();
    }
    let width = line.iter().map(|tok| tok.w).sum::<f32>();
    let shift = if look.center {
        ((measure - width) / 2.0).max(0.0)
    } else {
        0.0
    };
    let mut x = shift;
    let mut glyphs = Vec::with_capacity(line.len());
    for tok in line.drain(..) {
        glyphs.push(Placed {
            bold: look.bold,
            italic: tok.italic,
            ch: tok.ch,
            x,
            w: tok.w,
            at: tok.at,
        });
        x += tok.w;
    }
    lines.push(Line {
        at: begin,
        glyphs,
        px: look.px,
        ascent: look.ascent,
        line_h: look.line_h,
    });
    true
}

fn looks_for(frame: &Frame, faces: &Faces) -> [Look; 4] {
    let body = look_at(frame.px, false, false, faces.roman);
    let title = look_at(frame.px * 1.45, true, true, faces.bold);
    let label = look_at(frame.px * 1.05, true, true, faces.bold);
    let place = look_at(frame.px * 0.92, false, true, faces.roman);
    [body, title, label, place]
}

fn look_at(px: f32, bold: bool, center: bool, font: &Font) -> Look {
    let (ascent, base_line) = match font.horizontal_line_metrics(px) {
        Some(metrics) => (metrics.ascent, metrics.new_line_size),
        None => (px * 0.8, px * 1.2),
    };
    Look {
        px,
        ascent,
        line_h: (base_line * 1.15).max(1.0),
        bold,
        center,
    }
}

fn mark_paragraphs(words: &str) -> Vec<Mark> {
    let mut marks = Vec::new();
    let mut after_chapter = false;
    let mut italic = false;
    let mut start = 0usize;
    let bytes = words.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'\n' && index + 1 < bytes.len() && bytes[index + 1] == b'\n' {
            if start < index {
                let role = classify(&words[start..index], after_chapter);
                after_chapter = role == Role::Label;
                marks.push(Mark {
                    at: start,
                    role,
                    italic,
                });
                italic = italic_scan(&words[start..index], italic);
            }
            index += 2;
            start = index;
            continue;
        }
        index += 1;
    }
    if start < words.len() {
        marks.push(Mark {
            at: start,
            role: classify(&words[start..], after_chapter),
            italic,
        });
    }
    marks
}

fn classify(text: &str, after_chapter: bool) -> Role {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown: String = flat
        .chars()
        .filter(|ch| *ch != '\u{2039}' && *ch != '\u{203a}')
        .collect();
    let shown = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    if shown.starts_with("CHAPTER ") {
        return Role::Label;
    }
    if after_chapter {
        return Role::Title;
    }
    if shown.starts_with("Prologue:")
        || shown.starts_with("Epilogue:")
        || shown.starts_with("Appendix:")
        || shown == "A Note on Translation"
        || shown == "Notes"
        || shown == "Bibliography"
        || shown == "Index"
    {
        return Role::Title;
    }
    let letters: Vec<char> = shown.chars().filter(|ch| ch.is_alphabetic()).collect();
    if letters.len() >= 4
        && letters.iter().all(|ch| ch.is_uppercase())
        && shown.chars().count() < 100
    {
        return Role::Place;
    }
    Role::Body
}

fn role_at(marks: &[Mark], at: usize) -> Role {
    match marks.binary_search_by_key(&at, |mark| mark.at) {
        Ok(index) => marks[index].role,
        Err(0) => Role::Body,
        Err(index) => marks[index - 1].role,
    }
}

fn italic_near(words: &str, marks: &[Mark], start: usize) -> bool {
    let start = start.min(words.len());
    let (from, on) = match marks.binary_search_by_key(&start, |mark| mark.at) {
        Ok(index) => return marks[index].italic,
        Err(0) => (0, false),
        Err(index) => (marks[index - 1].at, marks[index - 1].italic),
    };
    italic_scan(&words[from..start], on)
}

fn italic_scan(text: &str, mut on: bool) -> bool {
    for ch in text.chars() {
        if ch == '\u{2039}' {
            on = true;
        } else if ch == '\u{203a}' {
            on = false;
        }
    }
    on
}

fn floor_char(words: &str, mut index: usize) -> usize {
    if index > words.len() {
        return words.len();
    }
    while index > 0 && !words.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn stamp_page(
    page: &mut Page,
    roman: &Font,
    italic: &Font,
    bold: &Font,
    bold_italic: &Font,
    rasters: &mut HashMap<(bool, bool, u32, char), Raster>,
    dress: Dress,
) {
    let faces = Faces {
        roman,
        italic,
        bold,
        bold_italic,
    };
    page.picture = stamp(page, &faces, rasters, dress);
    page.drawn_in = Some(dress.worn());
}

fn stamp(
    page: &Page,
    faces: &Faces,
    rasters: &mut HashMap<(bool, bool, u32, char), Raster>,
    dress: Dress,
) -> Vec<u32> {
    let mut picture = vec![0; (page.width as usize).saturating_mul(page.height as usize)];
    paint_page(
        &mut picture,
        page.width,
        page.height,
        page,
        0.0,
        0.0,
        faces,
        rasters,
        dress,
    );
    picture
}

fn blit_sheet(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    page: &Page,
    origin_x: f64,
    origin_y: f64,
    selected: Option<(usize, usize)>,
    theme: Theme,
) {
    blit_picture(
        buffer,
        width,
        height,
        &page.picture,
        page.width,
        page.height,
        origin_x,
        origin_y,
    );
    if let Some((lo, hi)) = selected {
        paint_selection(
            buffer, width, height, page, origin_x, origin_y, lo, hi, theme,
        );
    }
}

fn blit_picture(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    picture: &[u32],
    pic_w: u32,
    pic_h: u32,
    origin_x: f64,
    origin_y: f64,
) {
    if picture.is_empty() || pic_w == 0 || pic_h == 0 {
        return;
    }
    let x0 = origin_x.round() as i32;
    let y0 = origin_y.round() as i32;
    for row in 0..pic_h {
        let dest_y = y0 + row as i32;
        if dest_y < 0 || dest_y >= height as i32 {
            continue;
        }
        let mut src_x = 0i32;
        let mut dest_x = x0;
        let mut span = pic_w as i32;
        if dest_x < 0 {
            src_x -= dest_x;
            span += dest_x;
            dest_x = 0;
        }
        if dest_x + span > width as i32 {
            span = width as i32 - dest_x;
        }
        if span <= 0 {
            continue;
        }
        let src = row as usize * pic_w as usize + src_x as usize;
        let dest = dest_y as usize * width as usize + dest_x as usize;
        buffer[dest..dest + span as usize].copy_from_slice(&picture[src..src + span as usize]);
    }
}

fn paint_page(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    page: &Page,
    origin_x: f64,
    origin_y: f64,
    faces: &Faces,
    rasters: &mut HashMap<(bool, bool, u32, char), Raster>,
    dress: Dress,
) {
    fill_rect(
        buffer,
        width,
        height,
        origin_x.round() as i32,
        origin_y.round() as i32,
        page.width,
        page.height,
        dress.theme.paper(),
    );
    let near: Vec<Highlight> = dress
        .highlights
        .iter()
        .filter(|one| one.from < page.end && page.start < one.to)
        .copied()
        .collect();
    let left = origin_x + page.margin_x as f64;
    let mut top = origin_y as f32 + page.margin_y;
    for line in &page.lines {
        let baseline = top + line.ascent;
        top += line.line_h;
        if baseline < -line.line_h {
            continue;
        }
        if baseline - line.ascent > height as f32 {
            break;
        }
        // Ink first, letters over it. Letters in the same ink share one band.
        if !near.is_empty() {
            for band in line.glyphs.chunk_by(|a, b| ink_at(&near, a.at) == ink_at(&near, b.at)) {
                let Some(ink) = ink_at(&near, band[0].at) else {
                    continue;
                };
                let last = &band[band.len() - 1];
                let x0 = (left + band[0].x as f64).round() as i32;
                let x1 = (left + (last.x + last.w) as f64).round() as i32;
                let y0 = (top - line.line_h).round() as i32;
                let y1 = top.round() as i32;
                fill_rect(
                    buffer,
                    width,
                    height,
                    x0,
                    y0,
                    (x1 - x0).max(0) as u32,
                    (y1 - y0).max(0) as u32,
                    shade(ink, dress.theme),
                );
            }
        }
        for glyph in &line.glyphs {
            let px_bits = line.px.to_bits();
            let raster = rasters
                .entry((glyph.bold, glyph.italic, px_bits, glyph.ch))
                .or_insert_with(|| {
                    Raster::new(faces.pick(glyph.bold, glyph.italic), glyph.ch, line.px)
                });
            blit_glyph(
                buffer,
                width,
                height,
                raster,
                (left + glyph.x as f64).round() as i32,
                baseline.round() as i32,
                dress.theme.ink(),
            );
        }
    }
}

fn fill_rect(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    rect_w: u32,
    rect_h: u32,
    color: u32,
) {
    for row in 0..rect_h {
        let dest_y = y + row as i32;
        if dest_y < 0 || dest_y >= height as i32 {
            continue;
        }
        let dest_row = dest_y as u32 * width;
        for col in 0..rect_w {
            let dest_x = x + col as i32;
            if dest_x < 0 || dest_x >= width as i32 {
                continue;
            }
            buffer[(dest_row + dest_x as u32) as usize] = color;
        }
    }
}

fn blit_glyph(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    raster: &Raster,
    pen_x: i32,
    baseline: i32,
    color: u32,
) {
    if raster.width == 0 || raster.height == 0 {
        return;
    }
    let origin_x = pen_x + raster.xmin;
    let origin_y = baseline - raster.ymin - raster.height as i32;
    for row in 0..raster.height {
        let dest_y = origin_y + row as i32;
        if dest_y < 0 || dest_y >= height as i32 {
            continue;
        }
        let dest_row = dest_y as u32 * width;
        for col in 0..raster.width {
            let dest_x = origin_x + col as i32;
            if dest_x < 0 || dest_x >= width as i32 {
                continue;
            }
            let alpha = raster.bitmap[row * raster.width + col];
            if alpha == 0 {
                continue;
            }
            let index = (dest_row + dest_x as u32) as usize;
            buffer[index] = mix(buffer[index], color, alpha as u32);
        }
    }
}

/// A selection is a byte span. Letter mode uses the two carets. Word and paragraph
/// mode grow both ends out to the unit under each caret, then take the outside edges.
fn selection_range(
    words: &str,
    anchor: usize,
    focus: usize,
    by: SelectBy,
) -> Option<(usize, usize)> {
    let (lo, hi) = match by {
        SelectBy::Letter => (anchor.min(focus), anchor.max(focus)),
        SelectBy::Word => {
            let (a0, a1) = word_bounds(words, anchor);
            let (b0, b1) = word_bounds(words, focus);
            (a0.min(b0), a1.max(b1))
        }
        SelectBy::Paragraph => {
            let (a0, a1) = paragraph_bounds(words, anchor);
            let (b0, b1) = paragraph_bounds(words, focus);
            (a0.min(b0), a1.max(b1))
        }
    };
    let lo = floor_char(words, lo.min(words.len()));
    let hi = floor_char(words, hi.min(words.len()));
    (lo < hi).then_some((lo, hi))
}

fn selected_text(words: &str, lo: usize, hi: usize) -> String {
    let lo = floor_char(words, lo.min(hi).min(words.len()));
    let mut hi = floor_char(words, hi.max(lo).min(words.len()));
    if hi < lo {
        hi = lo;
    }
    let mut out = String::with_capacity(hi - lo);
    for ch in words[lo..hi].chars() {
        if ch == '\u{2039}' || ch == '\u{203a}' || ch == '\r' {
            continue;
        }
        out.push(ch);
    }
    out
}

/// The caret is a boundary between letters. The click belongs to the nearer side
/// of the glyph, measured across its advance, not across its ink.
fn caret_on_page(page: &Page, x: f32, y: f32) -> usize {
    if page.lines.is_empty() {
        return page.start;
    }
    // Well above the text is its start, and well below is its end. Half a line of
    // slack keeps a drag along the first or last line from jumping.
    let first = &page.lines[0];
    if y < page.margin_y - first.line_h * 0.5 {
        return caret_on_line(first, f32::MIN);
    }
    let last = &page.lines[page.lines.len() - 1];
    let foot = page.margin_y + page.lines.iter().map(|line| line.line_h).sum::<f32>();
    if y > foot + last.line_h * 0.5 {
        return caret_on_line(last, f32::MAX);
    }
    let mut top = page.margin_y;
    for (index, line) in page.lines.iter().enumerate() {
        let bottom = top + line.line_h;
        let last = index + 1 == page.lines.len();
        if y < bottom || last {
            return caret_on_line(line, x - page.margin_x);
        }
        top = bottom;
    }
    page.end
}

fn caret_on_line(line: &Line, local_x: f32) -> usize {
    for glyph in &line.glyphs {
        if local_x < glyph.x + glyph.w * 0.5 {
            return glyph.at;
        }
    }
    match line.glyphs.last() {
        Some(glyph) => glyph.at + glyph.ch.len_utf8(),
        None => line.at,
    }
}

struct Run {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

fn selection_runs(page: &Page, lo: usize, hi: usize) -> Vec<Run> {
    if lo >= hi {
        return Vec::new();
    }
    let mut runs = Vec::new();
    let mut top = page.margin_y;
    for line in &page.lines {
        let mut run_x: Option<f32> = None;
        let mut run_end = 0.0f32;
        for glyph in &line.glyphs {
            let inside = glyph.at >= lo && glyph.at < hi;
            if inside {
                if run_x.is_none() {
                    run_x = Some(glyph.x);
                }
                run_end = glyph.x + glyph.w;
            } else if let Some(start) = run_x.take() {
                runs.push(Run {
                    x: page.margin_x + start,
                    y: top,
                    w: run_end - start,
                    h: line.line_h,
                });
            }
        }
        if let Some(start) = run_x {
            runs.push(Run {
                x: page.margin_x + start,
                y: top,
                w: run_end - start,
                h: line.line_h,
            });
        }
        top += line.line_h;
    }
    runs
}

fn word_bounds(words: &str, at: usize) -> (usize, usize) {
    let at = floor_char(words, at.min(words.len()));
    let seed = if char_at(words, at).is_some_and(|(_, ch)| is_word_char(ch)) {
        at
    } else if let Some((prev, ch)) = prev_char(words, at) {
        if is_word_char(ch) {
            prev
        } else {
            return (at, at);
        }
    } else {
        return (at, at);
    };
    let mut start = seed;
    while let Some((prev, ch)) = prev_char(words, start) {
        if !is_word_char(ch) {
            break;
        }
        start = prev;
    }
    let mut end = seed;
    while let Some((next, ch)) = char_at(words, end) {
        if !is_word_char(ch) {
            break;
        }
        end = next + ch.len_utf8();
    }
    (start, end)
}

fn paragraph_bounds(words: &str, at: usize) -> (usize, usize) {
    let at = floor_char(words, at.min(words.len()));
    let start = words[..at]
        .rfind("\n\n")
        .map(|index| index + 2)
        .unwrap_or(0);
    let end = words[at..]
        .find("\n\n")
        .map(|index| at + index)
        .unwrap_or(words.len());
    (start, end)
}

fn is_word_char(ch: char) -> bool {
    !ch.is_whitespace() && ch != '\u{2039}' && ch != '\u{203a}'
}

fn char_at(words: &str, at: usize) -> Option<(usize, char)> {
    let at = floor_char(words, at.min(words.len()));
    if at >= words.len() {
        return None;
    }
    words[at..].chars().next().map(|ch| (at, ch))
}

fn prev_char(words: &str, at: usize) -> Option<(usize, char)> {
    if at == 0 {
        return None;
    }
    let mut index = at - 1;
    while index > 0 && !words.is_char_boundary(index) {
        index -= 1;
    }
    words[index..].chars().next().map(|ch| (index, ch))
}

/// The sheet is already ink on paper. Tinting that picture, where it is copied
/// onto the window, leaves the raster alone while the pointer moves.
fn paint_selection(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    page: &Page,
    origin_x: f64,
    origin_y: f64,
    lo: usize,
    hi: usize,
    theme: Theme,
) {
    for run in selection_runs(page, lo, hi) {
        let x0 = (origin_x + run.x as f64).round() as i32;
        let y0 = (origin_y + run.y as f64).round() as i32;
        let x1 = (origin_x + (run.x + run.w) as f64).round() as i32;
        let y1 = (origin_y + (run.y + run.h) as f64).round() as i32;
        tint_rect(buffer, width, height, x0, y0, x1, y1, theme);
    }
}

fn tint_rect(
    buffer: &mut [u32],
    width: u32,
    height: u32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    theme: Theme,
) {
    let left = x0.max(0) as u32;
    let top = y0.max(0) as u32;
    let right = (x1.max(0) as u32).min(width);
    let bottom = (y1.max(0) as u32).min(height);
    for y in top..bottom {
        let row = y * width;
        for x in left..right {
            let index = (row + x) as usize;
            buffer[index] = under_selection(buffer[index], theme);
        }
    }
}

/// A thin layer of the ink color over whatever is there. Letters are already that
/// color, so they stay sharp. Anything colored underneath still shows through.
fn under_selection(pixel: u32, theme: Theme) -> u32 {
    mix(pixel, theme.ink(), theme.selection())
}

/// `amount` runs from 0, all `under`, to 255, all `over`.
fn mix(under: u32, over: u32, amount: u32) -> u32 {
    let channel = |shift: u32| {
        let a = (under >> shift) & 255;
        let b = (over >> shift) & 255;
        ((b * amount + a * (255 - amount)) / 255) << shift
    };
    channel(16) | channel(8) | channel(0)
}

fn load_font(path: &str) -> Font {
    let bytes = std::fs::read(path).unwrap_or_else(|err| panic!("cannot read {path}: {err}"));
    let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    Font::from_bytes(bytes, FontSettings::default())
        .unwrap_or_else(|err| panic!("cannot use {path}: {err}"))
}

fn read_words(book: &Path) -> Result<String, Box<dyn Error>> {
    let mut archive = zip::ZipArchive::new(File::open(book)?)?;
    let mut words = String::new();
    archive.by_name("words.txt")?.read_to_string(&mut words)?;
    if words.trim().is_empty() {
        return Err("there are no words in it".into());
    }
    Ok(words)
}

fn main() {
    let event_loop = EventLoop::new().expect("the desktop has no event loop");
    let mut app = App::new(String::new());
    app.wake = Some(event_loop.create_proxy());
    app.theme_file = keep::theme_file();
    if let Some(file) = &app.theme_file {
        app.theme = Theme::read(file);
    }
    event_loop.run_app(&mut app).expect("the window stopped");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bare(theme: Theme) -> Dress<'static> {
        Dress {
            theme,
            highlights: &[],
            revision: 0,
        }
    }

    struct Loaded {
        roman: Font,
        italic: Font,
        bold: Font,
        bold_italic: Font,
    }

    impl Loaded {
        fn new() -> Self {
            Self {
                roman: load_font(ROMAN),
                italic: load_font(ITALIC),
                bold: load_font(BOLD),
                bold_italic: load_font(BOLD_ITALIC),
            }
        }

        fn faces(&self) -> Faces<'_> {
            Faces {
                roman: &self.roman,
                italic: &self.italic,
                bold: &self.bold,
                bold_italic: &self.bold_italic,
            }
        }
    }

    fn laid(
        words: &str,
        start: usize,
        faces: &Faces,
        marks: &[Mark],
        width: u32,
        height: u32,
    ) -> Page {
        layout_page(words, start, faces, marks, width, height, 1.0)
    }

    fn starts(words: &str, faces: &Faces, marks: &[Mark], width: u32, height: u32) -> Vec<usize> {
        page_starts(words, words.len(), faces, marks, width, height, 1.0)
    }

    #[test]
    fn italics_are_marks_and_blank_lines_stay() {
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let words = "To Professoressa Hilary\n\nA word ‹italic› here\n";
        let marks = mark_paragraphs(words);
        let page = laid(words, 0, &faces, &marks, 900, 400);
        let line = |n: usize| {
            page.lines[n]
                .glyphs
                .iter()
                .map(|glyph| glyph.ch)
                .collect::<String>()
        };
        assert_eq!(line(0), "To Professoressa Hilary");
        assert!(page.lines[1].glyphs.is_empty());
        assert_eq!(line(2), "A word italic here");
        assert!(
            page.lines[2]
                .glyphs
                .iter()
                .any(|glyph| glyph.italic && glyph.ch == 'i')
        );
        assert!(
            page.lines[2]
                .glyphs
                .iter()
                .any(|glyph| !glyph.italic && glyph.ch == 'A')
        );
    }

    #[test]
    fn a_capital_t_sits_on_the_baseline() {
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let marks = mark_paragraphs("To");
        let page = laid("To", 0, &faces, &marks, 400, 80);
        let mut rasters = HashMap::new();
        let picture = stamp(&page, &faces, &mut rasters, bare(Theme::Light));
        let mut buffer = vec![0u32; 400 * 80];
        blit_picture(
            &mut buffer,
            400,
            80,
            &picture,
            page.width,
            page.height,
            0.0,
            0.0,
        );
        let rows: Vec<usize> = (0..80)
            .filter(|y| (0..400).any(|x| buffer[y * 400 + x] != Theme::Light.paper()))
            .collect();
        let baseline = (page.margin_y + page.lines[0].ascent).round() as usize;
        assert!(!rows.is_empty(), "T drew nothing");
        assert!(
            rows[0] < baseline,
            "T is below its baseline: rows {rows:?} baseline {baseline}"
        );
        assert!(
            *rows.last().unwrap() <= baseline + 2,
            "T hangs far below its baseline: rows {rows:?}"
        );
    }

    #[test]
    fn a_page_ends_where_the_next_one_begins() {
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let words = (0..80)
            .map(|n| format!("line {n} of the book"))
            .collect::<Vec<_>>()
            .join("\n");
        let marks = mark_paragraphs(&words);
        let page = laid(&words, 0, &faces, &marks, 400, 200);
        assert!(page.end > page.start);
        assert!(page.end < words.len());
        let next = laid(&words, page.end, &faces, &marks, 400, 200);
        assert_eq!(next.start, page.end);
        let starts = starts(&words, &faces, &marks, 400, 200);
        assert_eq!(starts[..3], [page.start, next.start, next.end]);
    }

    #[test]
    fn italic_carries_onto_the_next_page() {
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let words = format!("Hello ‹{}› end", "word ".repeat(200));
        let marks = mark_paragraphs(&words);
        let page = laid(&words, 0, &faces, &marks, 320, 180);
        assert!(page.end < words.len());
        let next = laid(&words, page.end, &faces, &marks, 320, 180);
        assert!(
            next.lines
                .iter()
                .flat_map(|line| &line.glyphs)
                .any(|glyph| glyph.italic)
        );
    }

    #[test]
    fn names_are_set_apart_from_the_body_and_from_verse() {
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let words = "\
A Note on Translation\n\n\
The translations are all my own.\n\n\
Prologue: The Hooded Friar\n\n\
February 17 marks a holiday.\n\n\
CHAPTER ONE\n\n\
A Most Solemn Act of Justice\n\n\
CAMPO DE' FIORI, ROME\n\n\
Into the woods young Actaeon unleashed\n\n";
        let marks = mark_paragraphs(words);
        let page = laid(words, 0, &faces, &marks, 900, 1400);
        let text = |line: &Line| line.glyphs.iter().map(|glyph| glyph.ch).collect::<String>();
        let find = |needle: &str| {
            page.lines
                .iter()
                .find(|line| text(line) == needle)
                .unwrap_or_else(|| panic!("missing {needle}"))
        };
        let note = find("A Note on Translation");
        let body = find("The translations are all my own.");
        let prologue = find("Prologue: The Hooded Friar");
        let chapter = find("CHAPTER ONE");
        let title = find("A Most Solemn Act of Justice");
        let place = find("CAMPO DE' FIORI, ROME");
        let verse = find("Into the woods young Actaeon unleashed");
        assert!(note.glyphs[0].bold && note.px > body.px && note.glyphs[0].x > 1.0);
        assert!(!body.glyphs[0].bold && body.glyphs[0].x < 1.0);
        assert!(prologue.glyphs[0].bold && prologue.px > body.px && prologue.glyphs[0].x > 1.0);
        assert!(chapter.glyphs[0].bold && chapter.glyphs[0].x > 1.0 && chapter.px < title.px);
        assert!(title.glyphs[0].bold && title.glyphs[0].x > 1.0);
        assert!(!place.glyphs[0].bold && place.glyphs[0].x > 1.0);
        assert!(!verse.glyphs[0].bold && verse.glyphs[0].x < 1.0);
    }

    #[test]
    fn opening_the_book_measures_two_pages() {
        let words = long_book();
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let marks = mark_paragraphs(&words);
        let started = Instant::now();
        let page = laid(&words, 0, &faces, &marks, 960, 600);
        let next = laid(&words, page.end, &faces, &marks, 960, 600);
        let elapsed = started.elapsed();
        assert!(page.lines.len() < 80, "the first page held the book");
        assert!(next.end < words.len() / 4, "two pages reached {}", next.end);
        assert!(
            elapsed < Duration::from_millis(80),
            "two pages took {elapsed:?}"
        );
        let again = laid(&words, page.start, &faces, &marks, 1200, 800);
        assert_eq!(again.start, page.start);
        assert!(again.end >= page.end);
        let mut rasters = HashMap::new();
        let warm = Instant::now();
        let _ = stamp(&page, &faces, &mut rasters, bare(Theme::Light));
        let _ = stamp(&next, &faces, &mut rasters, bare(Theme::Light));
        let third = laid(&words, next.end, &faces, &marks, 960, 600);
        let _ = stamp(&third, &faces, &mut rasters, bare(Theme::Light));
        let late = laid(&words, words.len() / 2, &faces, &marks, 960, 600);
        assert!(late.end > late.start);
        let turn = warm.elapsed();
        assert!(
            turn < Duration::from_millis(80),
            "a later turn took {turn:?}"
        );
    }

    #[test]
    fn a_turn_lands_the_next_sheet_where_this_one_sat() {
        let page_x = 100.0;
        let window_w = 500u32;
        let step = turn_step(window_w, page_x);
        let (_, ahead, behind) = neighbor_x(page_x, step, 0.0);
        assert!(
            (ahead - window_w as f64).abs() < 1e-9,
            "the next sheet starts just off the right edge"
        );
        assert!((behind - (page_x - step)).abs() < 1e-9);
        let (here, ahead, _) = neighbor_x(page_x, step, step);
        assert!(
            (ahead - page_x).abs() < 1e-9,
            "the next sheet lands where this one sat"
        );
        assert!((here - (page_x - step)).abs() < 1e-9);
    }

    #[test]
    fn the_turn_eases_out() {
        assert!((ease_out(0.0) - 0.0).abs() < 1e-9);
        assert!((ease_out(1.0) - 1.0).abs() < 1e-9);
        assert!(ease_out(0.5) > 0.5);
    }

    #[test]
    fn one_page_from_rest_keeps_the_turn() {
        let step = 800.0;
        let duration = glide_duration(step, 0.0, step);
        assert!((duration.as_secs_f64() - TURN.as_secs_f64()).abs() < 1e-6);
    }

    #[test]
    fn a_second_press_at_launch_keeps_the_speed() {
        let step = 800.0;
        let launch = glide_velocity(0.0, step, 0.0, TURN);
        let duration = glide_duration(2.0 * step, launch, step);
        assert!((duration.as_secs_f64() - 2.0 * TURN.as_secs_f64()).abs() < 1e-6);
        let continued = glide_velocity(0.0, 2.0 * step, 0.0, duration);
        assert!((continued - launch).abs() < 1.0);
    }

    #[test]
    fn a_press_during_the_settle_does_not_crawl() {
        let step = 800.0;
        let slow = 0.2 * step / TURN.as_secs_f64();
        let remaining = 1.2 * step;
        let duration = glide_duration(remaining, slow, step);
        let per_step = TURN.as_secs_f64() * 1.2;
        assert!((duration.as_secs_f64() - per_step).abs() < 1e-6);
    }

    #[test]
    fn a_pointer_selects_the_letter_it_lands_on() {
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let words = "Hello";
        let marks = mark_paragraphs(words);
        let page = laid(words, 0, &faces, &marks, 400, 120);
        let line = &page.lines[0];
        let y = page.margin_y + line.line_h * 0.5;
        let first = &line.glyphs[0];
        assert_eq!(first.ch, 'H');
        assert_eq!(first.at, 0);
        assert_eq!(
            caret_on_page(&page, page.margin_x + first.x + 0.1, y),
            first.at
        );
        let second = &line.glyphs[1];
        assert_eq!(
            caret_on_page(&page, page.margin_x + first.x + first.w - 0.1, y),
            second.at
        );
        let last = line.glyphs.last().unwrap();
        assert_eq!(
            caret_on_page(&page, page.margin_x + last.x + last.w - 0.1, y),
            last.at + last.ch.len_utf8()
        );
        let runs = selection_runs(&page, 0, words.len());
        assert_eq!(runs.len(), 1);
        let width = line.glyphs.iter().map(|glyph| glyph.w).sum::<f32>();
        assert!((runs[0].w - width).abs() < 0.1);
        assert!((runs[0].y - page.margin_y).abs() < 0.1);
    }

    #[test]
    fn italic_brackets_are_not_what_gets_copied() {
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let words = "A ‹b› c";
        let marks = mark_paragraphs(words);
        let page = laid(words, 0, &faces, &marks, 400, 120);
        let glyph = page.lines[0]
            .glyphs
            .iter()
            .find(|glyph| glyph.ch == 'b')
            .unwrap();
        assert_eq!(glyph.at, words.find('b').unwrap());
        let lo = glyph.at;
        let hi = glyph.at + glyph.ch.len_utf8();
        assert_eq!(selected_text(words, lo, hi), "b");
        assert_eq!(selected_text(words, 0, words.len()), "A b c");
    }

    #[test]
    fn a_soft_wrap_keeps_the_space_between_the_lines() {
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let words = "Hello world this wraps";
        let marks = mark_paragraphs(words);
        let page = laid(words, 0, &faces, &marks, 160, 400);
        assert!(page.lines.len() >= 2, "the line did not wrap");
        let first = &page.lines[0];
        let second = &page.lines[1];
        let end_first = {
            let glyph = first.glyphs.last().unwrap();
            glyph.at + glyph.ch.len_utf8()
        };
        let start_second = second.glyphs[0].at;
        assert!(end_first < start_second);
        assert_eq!(&words[end_first..start_second], " ");
        let copied = selected_text(words, first.glyphs[0].at, start_second);
        assert!(copied.contains(' ') && !copied.contains('\n'), "{copied}");
        let runs = selection_runs(&page, 0, words.len());
        assert!(runs.len() >= 2);
    }

    #[test]
    fn a_word_and_a_paragraph_grow_from_the_caret() {
        let words = "alpha beta\n\ngamma delta";
        let (start, end) = word_bounds(words, words.find('b').unwrap());
        assert_eq!(&words[start..end], "beta");
        let after = end;
        assert_eq!(word_bounds(words, after), (start, end));
        let range = selection_range(
            words,
            words.find('a').unwrap(),
            words.find('b').unwrap(),
            SelectBy::Word,
        );
        assert_eq!(range.map(|(lo, hi)| &words[lo..hi]), Some("alpha beta"));
        let paragraph = selection_range(
            words,
            words.find('g').unwrap(),
            words.find('g').unwrap(),
            SelectBy::Paragraph,
        );
        assert_eq!(
            paragraph.map(|(lo, hi)| &words[lo..hi]),
            Some("gamma delta")
        );
        assert_eq!(selection_range(words, 3, 3, SelectBy::Letter), None);
    }

    #[test]
    fn selection_color_replaces_paper_and_leaves_ink() {
        for theme in [Theme::Dark, Theme::Light] {
            assert_ne!(under_selection(theme.paper(), theme), theme.paper());
            assert_eq!(under_selection(theme.ink(), theme), theme.ink());
        }
    }

    #[test]
    fn a_page_has_no_edge_against_the_window() {
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let words = "Hello";
        let marks = mark_paragraphs(words);
        let page = laid(words, 0, &faces, &marks, 400, 120);
        let mut rasters = HashMap::new();
        for theme in [Theme::Dark, Theme::Light] {
            let picture = stamp(&page, &faces, &mut rasters, bare(theme));
            let (w, h) = (page.width as usize, page.height as usize);
            for y in 0..h {
                assert_eq!(picture[y * w], theme.paper());
                assert_eq!(picture[y * w + w - 1], theme.paper());
            }
            assert!(picture[..w].iter().all(|pixel| *pixel == theme.paper()));
            assert!(picture[(h - 1) * w..].iter().all(|pixel| *pixel == theme.paper()));
            assert!(picture.contains(&theme.ink()), "no letters in {theme:?}");
        }
        assert_eq!(Theme::Dark.other().other(), Theme::Dark);
    }

    #[test]
    fn the_selection_tints_the_paper_behind_the_letters() {
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let words = "Hello";
        let marks = mark_paragraphs(words);
        let mut page = laid(words, 0, &faces, &marks, 400, 120);
        let mut rasters = HashMap::new();
        page.picture = stamp(&page, &faces, &mut rasters, bare(Theme::Light));
        let mut buffer = vec![0u32; 400 * 120];
        blit_sheet(&mut buffer, 400, 120, &page, 0.0, 0.0, Some((0, words.len())), Theme::Light);
        let run = &selection_runs(&page, 0, words.len())[0];
        let left = run.x.round().max(0.0) as u32;
        let top = run.y.round().max(0.0) as u32;
        let right = (run.x + run.w).round().min(400.0) as u32;
        let bottom = (run.y + run.h).round().min(120.0) as u32;
        let mut paper = false;
        let mut ink = false;
        for y in top..bottom {
            for x in left..right {
                let pixel = buffer[(y * 400 + x) as usize];
                paper |= pixel == under_selection(Theme::Light.paper(), Theme::Light);
                ink |= pixel == 0;
            }
        }
        assert!(paper, "the paper behind the word did not take the selection");
        assert!(ink, "the letters were painted over");
    }

    #[test]
    fn crossing_a_page_keeps_the_same_glide() {
        let step = 500.0;
        let from = 0.0;
        let to = 2.0 * step;
        let t = 0.3;
        let shift = from + (to - from) * ease_out(t);
        assert!(shift > step);
        let still = (from - step) + ((to - step) - (from - step)) * ease_out(t);
        assert!((still - (shift - step)).abs() < 1e-6);
    }

    #[test]
    fn a_switch_redraws_what_shows_before_what_is_hidden() {
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let words = "Hello";
        let marks = mark_paragraphs(words);
        let mut rasters = HashMap::new();
        let mut draw = |page: &mut Page, theme: Theme| {
            stamp_page(
                page,
                &loaded.roman,
                &loaded.italic,
                &loaded.bold,
                &loaded.bold_italic,
                &mut rasters,
                bare(theme),
            );
        };
        let mut dark = || {
            let mut page = laid(words, 0, &faces, &marks, 400, 120);
            assert_eq!(page.drawn_in, None);
            draw(&mut page, Theme::Dark);
            page
        };
        let mut spread = Spread {
            width: 400,
            height: 120,
            scale_bits: 1.0f64.to_bits(),
            starts: vec![0],
            current: dark(),
            next: Some(dark()),
            prev: Some(dark()),
            staged_next: Some(dark()),
            staged_prev: None,
        };
        assert!(spread.stale((Theme::Dark, 0)).is_none());

        // At rest only the page in view has to change before the frame.
        draw(spread.stale_on_screen((Theme::Light, 0), 0.0).unwrap(), Theme::Light);
        assert_eq!(spread.current.picture[0], Theme::Light.paper());
        assert!(spread.stale_on_screen((Theme::Light, 0), 0.0).is_none());

        // A turn that starts at once must not show the old colors.
        draw(spread.stale_on_screen((Theme::Light, 0), 5.0).unwrap(), Theme::Light);
        assert_eq!(spread.next.as_ref().unwrap().drawn_in, Some((Theme::Light, 0)));
        assert!(spread.stale_on_screen((Theme::Light, 0), 5.0).is_none());
        assert!(spread.stale_on_screen((Theme::Light, 0), -5.0).is_some());

        let mut hidden = 0;
        while let Some(page) = spread.stale((Theme::Light, 0)) {
            draw(page, Theme::Light);
            hidden += 1;
        }
        assert_eq!(hidden, 2);
    }

    /// Headings, verse, italics, blank lines, and paragraphs long enough to cross a page.
    fn small_book() -> String {
        let mut book = String::new();
        for chapter in 1..=6 {
            book += &format!("CHAPTER {chapter}\n\nThe Title of Part {chapter}\n\n");
            for part in 0..5 {
                for n in 0..(20 + part * 37) {
                    book += &format!("word{chapter}x{part}x{n} ‹slanted› ");
                }
                book += "\n\na line of verse\nand another under it\n\n";
            }
        }
        book
    }

    /// As long as a real book. NOX_BOOK=<file> tests with a real one instead.
    fn long_book() -> String {
        if let Some(book) = std::env::var_os("NOX_BOOK") {
            return read_words(Path::new(&book)).unwrap();
        }
        small_book().repeat(7)
    }

    fn app_with(words: String) -> App {
        App::new(words)
    }

    fn drawn(page: &Page) -> String {
        page.lines
            .iter()
            .flat_map(|line| line.glyphs.iter().map(|glyph| glyph.ch))
            .filter(|ch| !ch.is_whitespace())
            .collect()
    }

    #[test]
    fn going_back_shows_the_same_pages_as_going_forward() {
        let words = small_book();
        let whole: String = words
            .chars()
            .filter(|ch| !ch.is_whitespace() && *ch != '\u{2039}' && *ch != '\u{203a}')
            .collect();
        for (width, height) in [(500, 420), (640, 700)] {
            let mut app = app_with(words.clone());
            app.ensure_spread(width, height, 1.0);
            let page = |app: &App| {
                let current = &app.spread.as_ref().unwrap().current;
                (current.start, current.end, drawn(current))
            };
            let mut forward = vec![page(&app)];
            while app.commit_forward() {
                // Every third turn has the far page ready, as a slow reader would.
                if forward.len() % 3 == 0 {
                    app.stage_after_next();
                }
                forward.push(page(&app));
            }
            assert!(forward.len() > 10, "only {} pages", forward.len());
            let seen: String = forward.iter().map(|(_, _, text)| text.as_str()).collect();
            assert_eq!(seen, whole, "a letter was lost or repeated going forward");

            let mut back = vec![page(&app)];
            while app.commit_back() {
                if back.len() % 3 == 0 {
                    app.stage_before_prev();
                }
                back.push(page(&app));
            }
            back.reverse();
            assert_eq!(back, forward);
        }
    }

    #[test]
    fn a_resize_keeps_the_reader_on_the_same_words() {
        let mut app = app_with(small_book());
        app.ensure_spread(500, 420, 1.0);
        for _ in 0..7 {
            assert!(app.commit_forward());
        }
        let reading = app.place;
        for (width, height) in [(640, 700), (420, 380), (900, 600)] {
            app.ensure_spread(width, height, 1.0);
            let spread = app.spread.as_ref().unwrap();
            assert!(spread.current.start <= reading && reading < spread.current.end);
            assert_eq!(spread.prev.as_ref().unwrap().end, spread.current.start);
        }
        app.ensure_spread(500, 420, 1.0);
        assert_eq!(app.place, reading, "the first size came back to another page");
    }

    #[test]
    fn the_whole_book_is_on_its_pages_once() {
        let words = long_book();
        let loaded = Loaded::new();
        let faces = loaded.faces();
        let marks = mark_paragraphs(&words);
        let starts = starts(&words, &faces, &marks, 713, 1080);
        let mut seen = 0;
        for (index, start) in starts.iter().enumerate() {
            let page = laid(&words, *start, &faces, &marks, 713, 1080);
            let next = starts.get(index + 1).copied().unwrap_or(words.len());
            assert_eq!(page.end, next, "page {index} does not meet the next one");
            seen += drawn(&page).chars().count();
        }
        let whole = words
            .chars()
            .filter(|ch| !ch.is_whitespace() && *ch != '\u{2039}' && *ch != '\u{203a}')
            .count();
        assert_eq!(seen, whole);
    }

    /// The turning half of a redraw, sixty times a second, without a window.
    fn frames(app: &mut App, now: &mut Instant, count: usize) {
        for _ in 0..count {
            *now += Duration::from_micros(16_667);
            app.step_flow(*now);
            app.cross_pages();
            app.clamp_shift();
            app.after_frame();
        }
    }

    /// Jump to the end of the glide and count the pages it lands on.
    fn finish(app: &mut App) {
        for _ in 0..20 {
            if let Some(glide) = &mut app.glide {
                glide.duration = Duration::ZERO;
            }
            app.step_glide();
            app.cross_pages();
            app.clamp_shift();
            app.after_frame();
        }
        assert!(app.glide.is_none() && app.flow.is_none());
        assert_eq!((app.goal, app.shift), (0, 0.0));
    }

    fn page_number(app: &App) -> usize {
        let spread = app.spread.as_ref().unwrap();
        spread.starts.binary_search(&app.place).unwrap()
    }

    #[test]
    fn a_held_key_stops_when_it_comes_up() {
        let mut app = app_with(small_book());
        app.ensure_spread(500, 420, 1.0);
        let mut now = Instant::now();
        app.arrow(1, ElementState::Pressed, false, now);
        finish(&mut app);
        assert_eq!(page_number(&app), 1);

        // One second held, with the keyboard repeating 25 times.
        for _ in 0..25 {
            app.arrow(1, ElementState::Pressed, true, now);
            frames(&mut app, &mut now, 2);
            assert!(app.goal <= 2, "{} pages were queued", app.goal);
        }
        frames(&mut app, &mut now, 10);
        let held = page_number(&app);
        assert!((4..=6).contains(&held), "a second reached page {held}");

        app.arrow(1, ElementState::Released, false, now);
        assert!(app.flow.is_none());
        assert!(app.glide.as_ref().unwrap().duration <= Duration::from_millis(600));
        finish(&mut app);
        assert!(page_number(&app) <= held + 1, "it kept turning after release");

        // The same the other way, down to the first page and no further.
        app.arrow(-1, ElementState::Pressed, false, now);
        for _ in 0..80 {
            app.arrow(-1, ElementState::Pressed, true, now);
            frames(&mut app, &mut now, 2);
        }
        app.arrow(-1, ElementState::Released, false, now);
        finish(&mut app);
        assert_eq!(app.place, 0);
    }

    #[test]
    fn every_tap_still_counts() {
        let mut app = app_with(small_book());
        app.ensure_spread(500, 420, 1.0);
        let now = Instant::now();
        for _ in 0..4 {
            app.arrow(1, ElementState::Pressed, false, now);
            app.arrow(1, ElementState::Released, false, now);
        }
        assert_eq!(app.goal, 4);
        finish(&mut app);
        assert_eq!(page_number(&app), 4);
    }

    #[test]
    fn letting_go_does_not_jolt_the_page() {
        let mut app = app_with(small_book());
        app.ensure_spread(500, 420, 1.0);
        let mut now = Instant::now();
        app.arrow(1, ElementState::Pressed, true, now);
        frames(&mut app, &mut now, 45);
        while app.shift < app.sheet_step() * 0.4 || app.shift > app.sheet_step() * 0.8 {
            frames(&mut app, &mut now, 1);
        }
        let before = app.flow.as_ref().unwrap().speed;
        app.arrow(1, ElementState::Released, false, now);
        let glide = app.glide.as_ref().unwrap();
        let after = glide_velocity(glide.from, glide.to, 0.0, glide.duration);
        assert!((after - before).abs() < before * 0.02, "{before} became {after}");
    }

    #[test]
    fn the_app_itself_has_no_color() {
        for theme in [Theme::Dark, Theme::Light] {
            for color in [theme.paper(), theme.ink(), under_selection(theme.paper(), theme)] {
                let [_, r, g, b] = color.to_be_bytes();
                assert!(r == g && g == b, "{color:06x} in {theme:?} is not a gray");
            }
        }
    }

    #[test]
    fn a_color_shows_through_the_selection() {
        let yellow = 0x00FF_E066;
        for theme in [Theme::Dark, Theme::Light] {
            let over = under_selection(yellow, theme);
            assert_ne!(over, yellow, "the selection does not show over a color");
            let [_, r, _, b] = over.to_be_bytes();
            assert!(r > b + 60, "{over:06x} in {theme:?} lost its color");
        }
    }

    #[test]
    fn escape_goes_home_and_the_book_keeps_its_place() {
        let mut app = app_with(small_book());
        app.leave_book();
        assert!(!app.reading, "escape at home does nothing");

        app.show_book();
        app.ensure_spread(500, 420, 1.0);
        let now = Instant::now();
        // Escape comes before three quick taps have finished turning.
        for _ in 0..3 {
            app.arrow(1, ElementState::Pressed, false, now);
        }
        app.anchor = Some(app.place);
        app.focus = Some(app.place + 5);
        app.leave_book();
        assert!(!app.reading);
        assert!(app.selection().is_none());
        assert!(app.glide.is_none() && app.flow.is_none());
        assert_eq!((app.goal, app.shift), (0, 0.0));
        assert_eq!(page_number(&app), 3);

        // A new theme and size at home do not lose the page either.
        let reading = app.place;
        app.switch_theme();
        app.show_book();
        app.ensure_spread(640, 700, 1.0);
        let current = &app.spread.as_ref().unwrap().current;
        assert!(app.reading && current.start <= reading && reading < current.end);

        // Escape while an arrow is held stops there too.
        app.arrow(-1, ElementState::Pressed, true, now);
        app.leave_book();
        assert!(app.flow.is_none() && app.glide.is_none() && !app.reading);
    }

    #[test]
    fn a_place_is_saved_after_a_pause_and_on_the_way_out() {
        let mut app = app_with(small_book());
        app.show_book();
        app.ensure_spread(500, 420, 1.0);
        assert_eq!(app.save_after_pause(Instant::now()), None, "nothing moved yet");

        app.commit_forward();
        let turned = app.moved.unwrap();
        assert_eq!(app.save_after_pause(turned), Some(turned + PAUSE));
        assert_eq!(app.saved, 0, "it saved while the page had just turned");
        assert_eq!(app.save_after_pause(turned + PAUSE), None);
        assert_eq!(app.saved, app.place);

        app.commit_forward();
        app.leave_book();
        assert_eq!(app.saved, app.place);
        assert_eq!(app.save_after_pause(Instant::now()), None, "nothing left to save");
    }

    #[test]
    fn a_bookmark_opens_the_page_that_holds_it() {
        let words = small_book();
        let mut app = app_with(words.clone());
        app.ensure_spread(500, 420, 1.0);
        for _ in 0..9 {
            app.commit_forward();
        }
        let left = app.kept;
        let mut again = app_with(words);
        again.kept = left;
        again.show_book();
        again.ensure_spread(500, 420, 1.0);
        assert_eq!(again.place, left);
        assert_eq!(page_number(&again), 9);
    }

    #[test]
    fn the_theme_comes_back() {
        let folder = std::env::temp_dir().join(format!("nox-test-{}-theme", std::process::id()));
        let file = folder.join("nox").join("theme");
        assert_eq!(Theme::read(&file), Theme::Dark);
        let mut app = app_with(small_book());
        app.theme_file = Some(file.clone());
        for _ in 0..3 {
            app.switch_theme();
            assert_eq!(Theme::read(&file), app.theme);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_whole_window_selects_like_the_page() {
        let mut app = app_with(small_book());
        app.show_book();
        app.ensure_spread(1400, 700, 1.0);
        app.commit_forward();
        let (page_x, page_y, page_w, _) = sheet_box(1400, 700, 1.0);
        let page = &app.spread.as_ref().unwrap().current;
        let end = |line: &Line| {
            let glyph = line.glyphs.last().unwrap();
            glyph.at + glyph.ch.len_utf8()
        };
        let row = page.lines.iter().position(|line| line.glyphs.len() > 10).unwrap();
        let above: f32 = page.lines[..row].iter().map(|line| line.line_h).sum();
        let line = &page.lines[row];
        let y = page_y + (page.margin_y + above + line.line_h * 0.5) as f64;
        let (line_start, line_end) = (line.glyphs[0].at, end(line));
        let written = |line: &&Line| !line.glyphs.is_empty();
        let first = page.lines.first().filter(written).map(|line| line.glyphs[0].at);
        let last = page.lines.last().filter(written).map(end);
        assert!(page_x > 100.0, "this window has no margin to test");

        // From one edge of the window to the other is exactly that line.
        app.cursor = (1.0, y);
        app.press_left();
        assert_eq!(app.selection(), None, "a plain click selected something");
        app.cursor = (1399.0, y);
        app.drag_selection();
        assert_eq!(app.selection(), Some((line_start, line_end)));
        app.release_left();

        // The corners reach the ends of the page.
        app.cursor = (page_x + page_w as f64 + 50.0, 0.0);
        let top = app.caret_at_cursor().unwrap();
        app.cursor = (1.0, 699.0);
        let bottom = app.caret_at_cursor().unwrap();
        assert_eq!(top, first.unwrap_or(app.place));
        assert!(bottom >= line_end && last.is_none_or(|last| bottom == last));

        // A click in empty space clears what was selected.
        app.last_click = None;
        app.press_left();
        assert_eq!(app.selection(), None);
    }

    #[test]
    fn a_still_pointer_leaves_the_page_and_comes_back() {
        let mut app = app_with(small_book());
        let now = Instant::now();
        app.stir(now);
        assert_eq!(app.rest_pointer(now + STILL), None);
        assert!(!app.hidden, "home keeps its pointer");

        app.show_book();
        app.ensure_spread(500, 420, 1.0);
        assert_eq!(app.rest_pointer(now), Some(now + STILL));
        app.rest_pointer(now + STILL);
        assert!(app.hidden);

        // Turning pages by key leaves it hidden. Touching the mouse does not.
        app.arrow(1, ElementState::Pressed, false, now);
        assert!(app.hidden);
        app.stir(now + STILL * 2);
        assert!(!app.hidden);

        // A drag held still is still a drag.
        app.press_left();
        app.rest_pointer(now + STILL * 9);
        assert!(!app.hidden);
        app.release_left();
        app.rest_pointer(now + STILL * 9);
        assert!(app.hidden);

        app.leave_book();
        assert!(!app.hidden, "escape gives the pointer back");
    }

    #[test]
    fn h_highlights_the_selection_and_the_book_hears_of_it_once() {
        let mut app = app_with(small_book());
        app.show_book();
        app.ensure_spread(900, 700, 1.0);
        let now = Instant::now();
        app.press_h(now);
        assert!(app.highlights.is_empty(), "H without a selection does nothing");

        let from = app.words.find("word1x0x3").unwrap();
        (app.anchor, app.focus) = (Some(from), Some(from + 9));
        app.press_h(now);
        assert_eq!(app.highlights, [Highlight { from, to: from + 9, ink: 0 }]);
        app.press_h(now);
        assert_eq!(app.highlights.len(), 1);
        assert_eq!(app.highlights[0].ink, 1);

        // The page takes the ink on its next frame, and only where the words are.
        app.recolor_on_screen();
        let picture = &app.spread.as_ref().unwrap().current.picture;
        let orange = shade(1, Theme::Dark);
        assert!(picture.contains(&orange));
        assert!(!picture.contains(&shade(0, Theme::Dark)), "the first ink stayed behind");

        assert_eq!(app.save_after_pause(now), Some(now + DRY));
        assert_eq!(app.save_after_pause(now + DRY), None);
        assert!(app.marked.is_none());

        // A click on it later goes on from orange, and plain comes after the last ink.
        app.cycle = None;
        (app.anchor, app.focus) = (Some(from + 2), Some(from + 2));
        app.press_h(now);
        assert_eq!(app.highlights[0].ink, 2);
        for _ in 0..3 {
            app.press_h(now);
        }
        assert!(app.highlights.is_empty());
        app.recolor_on_screen();
        assert!(!app.spread.as_ref().unwrap().current.picture.contains(&orange));
    }

    #[test]
    fn h_leaves_words_on_another_page_alone() {
        let mut app = app_with(small_book());
        app.show_book();
        app.ensure_spread(500, 420, 1.0);
        let from = app.words.find("word1x0x0").unwrap();
        (app.anchor, app.focus) = (Some(from), Some(from + 9));
        while app.place <= from + 9 {
            app.commit_forward();
        }
        app.press_h(Instant::now());
        assert!(app.highlights.is_empty() && app.marked.is_none());
    }

    #[test]
    fn overlaps_already_in_a_book_open_with_the_newest_on_top() {
        let mut app = app_with(small_book());
        let from = app.words.find("word1x0x3").unwrap();
        let lines = [
            format!("yellow {from}-{}", from + 9),
            "not a highlight".to_owned(),
            format!("purple {}-{}", from + 4, from + 9),
        ];
        let known = app.open_highlights(&lines);
        assert_eq!(known, [lines[0].clone(), lines[2].clone()]);
        assert_eq!(ink_at(&app.highlights, from), Some(0));
        assert_eq!(ink_at(&app.highlights, from + 4), Some(2));
        assert_eq!(app.highlights.len(), 2);
    }

    /// A folder with one book in it, gone when the test ends.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str, words: &str) -> Self {
            use std::io::Write;
            let folder =
                std::env::temp_dir().join(format!("nox-open-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let mut zip = zip::ZipWriter::new(File::create(folder.join("One.nox")).unwrap());
            let plain = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            zip.start_file("words.txt", plain).unwrap();
            zip.write_all(words.as_bytes()).unwrap();
            zip.finish().unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_folder_opens_as_a_shelf_and_escape_goes_back_one_step() {
        let folder = Folder::new("steps", &small_book());
        let mut app = app_with(String::new());
        app.open(&folder.0);
        assert!(app.shelf.is_some() && !app.reading);
        app.open(&folder.0.join("One.nox"));
        assert!(app.reading);
        app.step_back();
        assert!(app.shelf.is_some() && !app.reading);
        app.step_back();
        assert!(app.shelf.is_none() && !app.reading);
        app.step_back();

        // Straight to a file, there is no shelf to go back to.
        app.open(&folder.0.join("One.nox"));
        assert!(app.reading);
        app.step_back();
        assert!(app.shelf.is_none() && !app.reading);
    }

    #[test]
    fn each_book_keeps_its_own_place_and_highlights() {
        let folders = [Folder::new("mine", &small_book()), Folder::new("other", "Other words.")];
        let [one, two] = folders.each_ref().map(|folder| folder.0.join("One.nox"));
        let mut app = app_with(String::new());
        app.open(&one);
        app.ensure_spread(500, 420, 1.0);
        for _ in 0..3 {
            app.commit_forward();
        }
        let start = app.place;
        (app.anchor, app.focus) = (Some(start), Some(start + 9));
        app.press_h(Instant::now());
        let (kept, highlights) = (app.kept, app.highlights.clone());
        assert!(kept > 0 && highlights.len() == 1);

        // Straight from one book into another, and back again.
        app.open(&two);
        assert_eq!((app.words.as_str(), app.kept), ("Other words.", 0));
        assert!(app.highlights.is_empty() && app.selection().is_none());
        app.ensure_spread(500, 420, 1.0);
        app.open(&one);
        assert_eq!((app.kept, &app.highlights), (kept, &highlights));
    }

    #[test]
    fn what_cannot_open_says_so_and_changes_nothing() {
        let folder = Folder::new("notice", &small_book());
        std::fs::write(folder.0.join("paper.pdf"), "%PDF").unwrap();
        std::fs::create_dir(folder.0.join("empty")).unwrap();
        let mut app = app_with(String::new());
        app.open(&folder.0.join("One.nox"));
        app.ensure_spread(500, 420, 1.0);
        let words = app.words.clone();
        for name in ["paper.pdf", "empty", "missing.nox"] {
            app.open(&folder.0.join(name));
            assert!(app.notice.as_ref().unwrap().contains(name));
            app.step_back();
            assert!(app.notice.is_none() && app.reading && app.words == words);
        }
    }

    #[test]
    fn a_choice_from_the_picker_opens_and_a_change_of_mind_does_not() {
        let folder = Folder::new("picker", &small_book());
        let mut app = app_with(String::new());
        for (choice, opened) in [(None, false), (Some(folder.0.join("One.nox")), true)] {
            let (sender, receiver) = channel();
            app.picking = Some(receiver);
            app.hear();
            assert!(app.picking.is_some(), "it stopped waiting");
            sender.send(Ok(choice)).unwrap();
            app.hear();
            assert!(app.picking.is_none());
            assert_eq!(app.reading, opened);
        }
    }

    #[test]
    fn a_click_on_the_empty_window_does_nothing() {
        let mut app = app_with(String::new());
        app.cursor = (480.0, 300.0);
        app.press_left();
        app.release_left();
        assert!(!app.reading && app.selection().is_none());
    }
}
