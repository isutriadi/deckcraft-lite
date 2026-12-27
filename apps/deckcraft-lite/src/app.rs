//! The window: its state, commands, files and dialogs.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use deckcraft_engine::{DocState, EngineError, Session, Target, ToolKind, UiRequest};
use serde_json::{Value as Json, json};
use x11rb::connection::Connection;
use x11rb::protocol::Event;

use crate::answers::{self, Steps};
use crate::canvas::{Canvas, R};
use crate::chrome::{Face, Frame, Popup, Status};
use crate::dialogs;
use crate::files::{Chosen, Files};
use crate::fonts::{self, fonts};
use crate::form::{self, Field, Form, Reply};
use crate::lang::{fill, tr};
use crate::panes::{Flow, Outline, Thumbs};
use crate::show::Show;
use crate::view::{self, Marks, View};
use crate::xwin::{Pointer, Window};
use crate::{Result, TITLE, menu};

/// Most events handled before the window is painted again.
const BATCH: usize = 64;
pub(crate) const SHIFT: u8 = 1;
pub(crate) const CTRL: u8 = 2;
pub(crate) const ALT: u8 = 4;
/// Undo keeps this much, which leaves room for the presentation itself on 256 MB.
const UNDO: (usize, usize) = (50, 24 << 20);
/// Small pictures wait until nothing was typed or clicked for this long.
const QUIET: Duration = Duration::from_millis(400);
/// Slides are drawn as pictures for a PDF. The engine's 200 would take 200 MB for eight slides, this takes 95.
/// Pictures in one photo album.
const ALBUM: usize = 60;
const PDF_DPI: u32 = 120;
const NAP: Duration = Duration::from_millis(40);

/// Keys with a window action. The engine's own shortcuts cover the rest.
const KEYS: [(&str, &str); 38] = [
    ("Ctrl+N", "ui:new"),
    ("Ctrl+O", "ui:open"),
    ("Ctrl+S", "ui:save"),
    ("Ctrl+Shift+S", "ui:saveAs"),
    ("F12", "ui:saveAs"),
    ("Ctrl+P", "ui:print"),
    ("Ctrl+W", "ui:close"),
    ("Ctrl+F4", "ui:close"),
    ("Alt+F4", "ui:exit"),
    ("Ctrl+F", "ui:find"),
    ("Ctrl+H", "ui:replace"),
    ("Ctrl+K", "ui:link"),
    ("Ctrl+T", "ui:font"),
    ("Ctrl+M", "ui:newSlide"),
    ("Ctrl+X", "ui:cut"),
    ("Ctrl+C", "ui:copy"),
    ("Ctrl+V", "ui:paste"),
    ("Shift+Insert", "ui:paste"),
    ("Ctrl+Insert", "ui:copy"),
    ("Shift+Delete", "ui:cut"),
    ("Ctrl+Z", "edit.undo"),
    ("Ctrl+Y", "edit.redo"),
    ("Ctrl+D", "edit.duplicate"),
    ("Ctrl+G", "arrange.group"),
    ("Ctrl+Shift+G", "arrange.ungroup"),
    ("Ctrl+B", "format.bold"),
    ("Ctrl+I", "format.italic"),
    ("Ctrl+U", "format.underline"),
    ("F1", "ui:keys"),
    ("F5", "show.fromStart"),
    ("Shift+F5", "show.fromCurrent"),
    ("F6", "ui:next"),
    ("F7", "ui:spelling"),
    ("F10", "ui:menu"),
    ("Shift+F10", "ui:context"),
    ("PageUp", "slide.previous"),
    ("PageDown", "slide.next"),
    ("Ctrl+Tab", "ui:window"),
];

/// What to do once a presentation is saved or its changes are given up.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Then {
    #[default]
    Stay,
    Close,
    Exit,
}

/// Which part of the window has the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Focus {
    #[default]
    Slide,
    Outline,
    /// Whole slides, in the pane beside the slide or in the sorter.
    Slides,
    Notes,
}

/// What has a scroll bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    Slide,
    Across,
    Pane,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Drag {
    /// The engine's tool on the slide.
    Tool,
    /// Marking text in the outline or the notes.
    Text,
    /// A scroll bar's thumb, and where in it the pointer is.
    Bar(Place, i32),
    /// Slides pressed at a place, and the gap they would go to.
    Slides(i32, i32, Option<usize>),
}

pub(crate) struct App {
    pub s: Session,
    pub win: Window,
    pub c: Canvas,
    pub frame: Frame,
    pub view: View,
    pub marks: Marks,
    pub outline: Outline,
    pub thumbs: Thumbs,
    pub notes: Flow,
    /// The presentation, slide and width the notes were laid out for.
    noted: Option<(Arc<deckcraft_model::Presentation>, usize, i32)>,
    pub show: Option<Show>,
    pub focus: Focus,
    pub sorter: bool,
    pub with_pane: bool,
    pub with_notes: bool,
    /// The pane shows the slides and not the outline.
    pub slides_tab: bool,
    pub pane_at: i32,
    pub notes_at: i32,
    /// The slide a drag of the scroll bar would go to.
    pub slide_ahead: Option<usize>,
    pub keys: HashMap<(u8, String), &'static str>,
    pub popup: Option<Popup>,
    pub form: Option<Form>,
    pub files: Option<Files>,
    then: Then,
    dir: PathBuf,
    /// The file whose slides are offered.
    source: PathBuf,
    /// Words the spelling check passes over, and the one it asks about.
    ignored: Vec<String>,
    misspelt: Json,
    pub drag: Option<Drag>,
    /// Time, place and count of the last click.
    pub click: (u32, i32, i32, u8),
    pub tool: Option<(usize, usize)>,
    /// The toolbar has the keyboard.
    pub on_bar: bool,
    pub notice: String,
    /// What the last save could not keep, as told.
    lost: String,
    /// The session, view or window changed since the last sync.
    pub touched: bool,
    /// Scroll to the caret or the slide.
    pub follow: bool,
    /// The formatting at the caret, for the toolbar, and what it was read from.
    pub format: Json,
    formatted: Option<(Arc<deckcraft_model::Presentation>, deckcraft_engine::Selection)>,
    shown: Shown,
    pub faces: Vec<Vec<Face>>,
    pub status: Status,
    pub damage: Vec<R>,
    /// The window lost its picture, so all of the damage goes out.
    pub exposed: bool,
    /// When the last key or click came.
    active: Instant,
    pub quit: bool,
}

/// What the panes last showed.
#[derive(Clone, Default, PartialEq)]
struct Shown {
    uid: u64,
    slide: usize,
    target: Option<Target>,
    slides: Vec<deckcraft_model::SlideId>,
    text: Option<deckcraft_engine::TextSel>,
    focus: Focus,
    frame: Frame,
}

/// The character a key types.
pub(crate) fn printable(key: u32) -> Option<char> {
    match key {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(key),
        0x0100_0100..=0x0110_ffff => char::from_u32(key & 0xff_ffff),
        0x20ac => Some('€'),
        0xffb0..=0xffb9 => char::from_u32(key - 0xffb0 + 48),
        0xffaa..=0xffaf => char::from_u32(key - 0xff80),
        _ => None,
    }
}

/// A key's name in the engine's shortcut spelling.
pub(crate) fn key_name(base: u32) -> Option<String> {
    let name = match base {
        form::BACKSPACE => "Backspace",
        form::TAB | form::BACKTAB => "Tab",
        form::ENTER | form::PAD_ENTER => "Enter",
        form::ESCAPE => "Escape",
        form::HOME => "Home",
        form::LEFT => "Left",
        form::UP => "Up",
        form::RIGHT => "Right",
        form::DOWN => "Down",
        form::PAGE_UP => "PageUp",
        form::PAGE_DOWN => "PageDown",
        form::END => "End",
        form::DELETE => "Delete",
        0xff63 => "Insert",
        0x20 => "Space",
        0xffbe..=0xffc9 => return Some(format!("F{}", base - 0xffbd)),
        _ => return printable(base).map(|c| c.to_uppercase().collect()),
    };
    Some(name.to_owned())
}

/// `Ctrl+Shift+K` as modifiers and a key.
fn shortcut(text: &str) -> (u8, String) {
    let mut parts: Vec<&str> = text.split('+').collect();
    let key = parts.pop().unwrap_or_default().to_owned();
    let mods = parts.iter().map(|m| match *m {
        "Ctrl" => CTRL,
        "Shift" => SHIFT,
        _ => ALT,
    });
    (mods.fold(0, |a, b| a | b), key)
}

fn shortcuts() -> HashMap<(u8, String), &'static str> {
    KEYS.iter().map(|(key, act)| (shortcut(key), *act)).collect()
}

/// An empty title slide for a 4:3 screen, in a font that is on the system.
fn blank(s: &mut Session) -> deckcraft_engine::Result<()> {
    s.execute("file.new", &json!({"size": [720, 540]}))?;
    if let Some(d) = s.active_mut() {
        let doc = Arc::make_mut(&mut d.doc);
        for master in &mut doc.masters {
            let fonts = &mut Arc::make_mut(master).theme.fonts;
            for font in [&mut fonts.major, &mut fonts.minor] {
                font.latin = "Arial".into();
            }
            for shape in &mut Arc::make_mut(master).shapes {
                let runs = shape.text.iter_mut().flat_map(|t| &mut t.paragraphs).flat_map(|p| &mut p.runs);
                runs.filter(|r| r.text.starts_with("Click to")).for_each(|r| r.text = tr(&r.text).into());
            }
        }
        d.saved_doc = d.doc.clone();
        d.history.undo.clear();
    }
    Ok(())
}

/// A message of the engine without its prefix, in the user's language when that is known.
pub(crate) fn told(e: &EngineError) -> String {
    match e {
        EngineError::BadParams { msg, .. } => tr(msg).to_owned(),
        e => tr(&e.to_string()).to_owned(),
    }
}

/// Run the commands as one undo step.
pub(crate) fn execute(s: &mut Session, steps: &Steps) -> deckcraft_engine::Result<Json> {
    let before = s.active().map_or(0, |d| d.history.undo.len());
    let mut done = Ok(Json::Null);
    for (id, params) in steps {
        done = s.execute(id, params);
        if done.is_err() {
            break;
        }
    }
    if let Some(d) = s.active_mut().filter(|_| steps.len() > 1) {
        // The first entry holds the presentation as it was before all of them.
        d.history.undo.truncate(before.max(1) + usize::from(before > 0));
    }
    done
}

pub(crate) fn run(files: &[PathBuf]) -> Result<()> {
    let win = Window::new(800, 560)?;
    let mut s = Session::new();
    s.prefs.author = std::env::var("USER").unwrap_or_default();
    s.prefs.undo_limit = UNDO.0;
    s.prefs.units = deckcraft_geom::Unit::Centimeters;
    let dir = std::env::current_dir().ok().filter(|d| d.parent().is_some()).or_else(|| std::env::var_os("HOME").map(PathBuf::from));
    let mut app = App {
        s,
        win,
        c: Canvas::new(1, 1),
        frame: Frame::default(),
        view: View::default(),
        marks: Marks::default(),
        outline: Outline::default(),
        thumbs: Thumbs::default(),
        notes: Flow::default(),
        noted: None,
        show: None,
        focus: Focus::Slide,
        sorter: false,
        with_pane: true,
        with_notes: true,
        slides_tab: false,
        pane_at: 0,
        notes_at: 0,
        slide_ahead: None,
        keys: shortcuts(),
        popup: None,
        form: None,
        files: None,
        then: Then::Stay,
        dir: dir.unwrap_or_else(|| "/".into()),
        source: PathBuf::new(),
        ignored: Vec::new(),
        misspelt: Json::Null,
        drag: None,
        click: (0, 0, 0, 0),
        tool: None,
        on_bar: false,
        notice: String::new(),
        lost: String::new(),
        touched: true,
        follow: true,
        format: Json::Null,
        formatted: None,
        shown: Shown::default(),
        faces: Vec::new(),
        status: Status::default(),
        damage: Vec::new(),
        exposed: true,
        active: Instant::now(),
        quit: false,
    };
    app.c.resize(800, 560);
    blank(&mut app.s)?;
    if !fonts::installed() {
        app.notice = tr("No fonts found. Install font-liberation or font-dejavu.").into();
    }
    for file in files {
        app.open(&std::path::absolute(file).unwrap_or_else(|_| file.clone()));
    }
    app.arrange();
    app.win.show()?;
    app.events()
}

impl App {
    fn events(&mut self) -> Result<()> {
        while !self.quit {
            let Some(first) = self.next_event()? else { continue };
            let mut batch = vec![first];
            while batch.len() < BATCH
                && let Some(event) = self.win.conn.poll_for_event()?
            {
                batch.push(event);
            }
            for i in 0..batch.len() {
                // Only the newest of several pointer positions matters.
                let stale = matches!((&batch[i], batch.get(i + 1)), (Event::MotionNotify(_), Some(Event::MotionNotify(_))));
                if !stale && !self.event(&batch[i])? {
                    return Ok(());
                }
            }
            self.active = Instant::now();
            self.sync()?;
            self.paint()?;
        }
        Ok(())
    }

    /// The next event, or nothing after some work that waited for a quiet moment.
    fn next_event(&mut self) -> Result<Option<Event>> {
        if let Some(event) = self.win.conn.poll_for_event()? {
            return Ok(Some(event));
        }
        if self.show.is_some() {
            let wait = self.show_wait();
            if self.show_busy() || wait.is_some_and(|d| d.is_zero()) {
                self.show_idle()?;
                return Ok(None);
            }
            if let Some(wait) = wait {
                std::thread::sleep(wait.min(NAP));
                return Ok(None);
            }
        } else if let Some(slide) = self.undrawn() {
            let quiet = self.active.elapsed();
            if quiet < QUIET {
                std::thread::sleep((QUIET - quiet).min(NAP));
            } else {
                self.thumbs.draw_slide(slide);
                self.mark(self.tiles().place(slide).cut(self.frame.pane));
                self.paint()?;
            }
            return Ok(None);
        }
        Ok(Some(self.win.conn.wait_for_event()?))
    }

    /// A slide whose small picture shows and is not up to date.
    fn undrawn(&self) -> Option<usize> {
        let n = self.s.active().filter(|_| self.on_tiles())?.doc.slides.len();
        let (tiles, pane) = (self.tiles(), self.frame.pane);
        self.thumbs.missing(tiles.visible(n).filter(|i| !tiles.place(*i).cut(pane).empty()))
    }

    /// Handle one event. False once the window is gone.
    fn event(&mut self, event: &Event) -> Result<bool> {
        let show = self.show.is_some();
        match event {
            Event::KeyPress(k) if show => {
                let (sym, base) = self.win.keysym(k);
                self.show_key(crate::input::off_keypad(sym), crate::input::off_keypad(base))?;
            }
            Event::ButtonPress(b) if show => self.show_press(b)?,
            Event::MotionNotify(m) if show => self.show_motion(m.event_x, m.event_y)?,
            Event::Expose(e) if self.on_stage(e.window) => self.show_expose()?,
            Event::ConfigureNotify(e) if self.on_stage(e.window) => {}
            // The show's window closes itself, so this is about one that is gone already.
            Event::DestroyNotify(e) if self.win.is_other(e.window) => {}
            Event::KeyPress(k) => self.key(k)?,
            Event::ButtonPress(b) => self.press(b)?,
            Event::ButtonRelease(b) if b.detail == 1 => self.release(b.event_x.into(), b.event_y.into(), b.state)?,
            Event::MotionNotify(m) => self.motion(m.event_x.into(), m.event_y.into(), m.state)?,
            Event::ConfigureNotify(e) if !self.win.is_other(e.window) => self.resize(e.width.into(), e.height.into()),
            Event::Expose(e) if !self.win.is_other(e.window) => {
                self.exposed = true;
                self.mark(R::new(e.x.into(), e.y.into(), e.width.into(), e.height.into()));
            }
            Event::MappingNotify(_) => self.win.remap()?,
            Event::SelectionRequest(e) => self.win.answer(e)?,
            Event::SelectionClear(_) => {
                // Another program copied something, so our copied objects are no longer what pastes.
                self.win.lost_clipboard();
                self.s.clipboard = deckcraft_engine::Clipboard::default();
            }
            Event::SelectionNotify(e) => match self.win.pasted(e) {
                Ok(Some(text)) => self.paste_text(&text)?,
                Ok(None) => self.say("The clipboard has no text"),
                Err(e) => self.say(&e.to_string()),
            },
            Event::ClientMessage(e) if self.win.closes(e) => self.act("ui:exit")?,
            Event::DestroyNotify(_) => return Ok(false),
            Event::Error(e) => return Err(format!("X11: {e:?}").into()),
            _ => {}
        }
        Ok(true)
    }

    pub fn mark(&mut self, r: R) {
        let r = r.cut(self.c.bounds());
        if r.empty() {
            return;
        }
        match self.damage.iter_mut().find(|d| !d.cut(r).empty()) {
            Some(d) => *d = d.join(r),
            None => self.damage.push(r),
        }
    }

    pub fn say(&mut self, text: &str) {
        let text = tr(text);
        if let Some(form) = &mut self.form {
            text.clone_into(&mut form.message);
            let r = form.r;
            self.mark(r);
        } else {
            text.clone_into(&mut self.notice);
            self.touched = true;
        }
    }

    fn resize(&mut self, w: i32, h: i32) {
        if (w, h) == (self.c.w, self.c.h) || w < 1 || h < 1 {
            return;
        }
        self.c.resize(w, h);
        if let Some(form) = &mut self.form {
            form.place(R::new(0, 0, w, h));
        }
        if let Some(files) = &mut self.files {
            files.place(R::new(0, 0, w, h));
        }
        self.popup = None;
        self.exposed = true;
        self.arrange();
    }

    /// Draw everything again.
    pub fn arrange(&mut self) {
        self.touched = true;
        self.follow = true;
        self.mark(self.c.bounds());
    }

    // ---- Keeping up with the session ----

    /// Bring the window's picture up to date after a batch of events.
    fn sync(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.touched) || self.show.is_some() {
            return Ok(());
        }
        self.s.journal.clear();
        let follow = std::mem::take(&mut self.follow);
        if let Some(d) = self.s.active_mut() {
            (d.history.limit, d.history.byte_limit) = UNDO;
        }
        self.settle_focus();
        self.lay_out();
        // A drag moves only outlines; the slide is drawn when it ends.
        let dragging = self.drag == Some(Drag::Tool) && self.s.tool.dragging();
        if !self.sorter && !dragging {
            if follow && self.focus == Focus::Slide {
                view::follow_caret(&mut self.view, &self.s);
            }
            if let Some(part) = self.s.active().map(|d| self.view.update(d)) {
                self.mark(part);
            }
        }
        let marks = if self.sorter { Marks::default() } else { Marks::new(&self.s, &self.view) };
        if marks != self.marks {
            let (old, new) = (self.marks.extent(), marks.extent());
            self.marks = marks;
            self.mark(old.cut(self.frame.slide));
            self.mark(new.cut(self.frame.slide));
        }
        if !dragging {
            self.sync_panes(follow);
            self.read_format();
        }
        self.sync_bars()
    }

    /// The part with the keyboard follows what was selected.
    fn settle_focus(&mut self) {
        let Some(d) = self.s.active() else { return };
        let text = d.selection.text.as_ref();
        let slides = d.selection.target == Target::Slides;
        self.focus = match (self.focus, text) {
            _ if self.sorter => Focus::Slides,
            (_, Some(t)) if t.notes && self.with_notes => Focus::Notes,
            (Focus::Outline, Some(_)) if self.with_pane && !self.slides_tab && slides => Focus::Outline,
            (Focus::Outline, None) if self.with_pane && !self.slides_tab && slides && d.selection.shapes.is_empty() => Focus::Outline,
            (Focus::Slides, None) if self.with_pane && self.slides_tab && slides && d.selection.shapes.is_empty() => Focus::Slides,
            _ => Focus::Slide,
        };
    }

    fn sync_panes(&mut self, follow: bool) {
        let Some(d) = self.s.active() else { return };
        let (doc, slide, text) = (d.doc.clone(), d.selection.slide, d.selection.text.clone());
        let new = Shown {
            uid: d.uid,
            slide,
            target: Some(d.selection.target),
            slides: d.selection.slides.clone(),
            text: text.clone(),
            focus: self.focus,
            frame: self.frame,
        };
        let f = self.frame;
        let turned = (new.uid, new.slide) != (self.shown.uid, self.shown.slide);
        if new.uid != self.shown.uid || self.focus != self.shown.focus && self.focus == Focus::Slides {
            self.pane_at = self.pane_at.min(self.shown.frame.pane.h.max(0));
        }
        let mut pane = new != self.shown;
        self.thumbs.update(&doc);
        if self.on_tiles() {
            pane |= self.undrawn().is_some();
            if turned || follow {
                self.pane_at = self.tiles().reveal(slide);
            }
        } else if self.on_slides() {
            pane |= self.outline.update(&doc, f.pane.w.max(60));
            if follow || turned {
                let block =
                    text.as_ref().filter(|_| self.focus == Focus::Outline).and_then(|t| self.outline.block_of(slide, t).map(|b| (b, t.caret)));
                let row = block.and_then(|(b, caret)| self.outline.flow.row_of(b, caret)).map(|r| self.outline.flow.rows[r].y);
                if let Some(y) = row.or_else(|| self.outline.top_of(slide)) {
                    self.pane_at = shift(self.pane_at, y, f.pane.h, self.outline.flow.height());
                }
            }
        }
        if pane {
            self.mark(f.pane);
        }
        self.sync_notes(&doc, slide, text.as_ref(), follow);
        if new.target != self.shown.target || new.frame != self.shown.frame {
            self.mark(f.body);
        }
        self.shown = new;
    }

    fn sync_notes(&mut self, doc: &Arc<deckcraft_model::Presentation>, slide: usize, text: Option<&deckcraft_engine::TextSel>, follow: bool) {
        let r = self.frame.notes;
        if r.empty() {
            return;
        }
        let same = self.noted.as_ref().is_some_and(|(d, s, w)| {
            let notes = |d: &deckcraft_model::Presentation, s: usize| d.slides.get(s).cloned();
            *w == r.w && *s == slide && (Arc::ptr_eq(d, doc) || notes(d, *s).zip(notes(doc, slide)).is_some_and(|(a, b)| a.notes == b.notes))
        });
        if !same && let Some(s) = doc.slides.get(slide) {
            self.notes = crate::panes::notes(&s.notes, r.w);
            if self.noted.as_ref().is_none_or(|n| n.1 != slide) {
                self.notes_at = 0;
            }
        }
        self.noted = Some((doc.clone(), slide, r.w));
        let caret = text.filter(|t| t.notes);
        if follow && let Some(row) = caret.and_then(|t| self.notes.row_of(0, t.caret)) {
            self.notes_at = shift(self.notes_at, self.notes.rows[row].y, r.h, self.notes.height());
        }
        if !same || caret.is_some() || self.shown.text.as_ref().is_some_and(|t| t.notes) {
            self.mark(r);
        }
    }

    fn read_format(&mut self) {
        let Some(d) = self.s.active() else { return };
        let same = self.formatted.as_ref().is_some_and(|(doc, sel)| Arc::ptr_eq(doc, &d.doc) && *sel == d.selection);
        if !same {
            self.formatted = Some((d.doc.clone(), d.selection.clone()));
            self.format = self.s.execute("format.state", &json!({})).unwrap_or_default();
        }
    }

    /// The master and its layouts: name, depth and target.
    pub fn masters(&self) -> Vec<(String, i32, Target)> {
        let Some(d) = self.s.active() else { return Vec::new() };
        let mut out = Vec::new();
        for (master, m) in d.doc.masters.iter().enumerate() {
            let name = if m.name.is_empty() { m.theme.name.clone() } else { m.name.clone() };
            out.push((name, 0, Target::Master { master }));
            out.extend(m.layouts.iter().enumerate().map(|(layout, l)| (l.name.clone(), 1, Target::Layout { master, layout })));
        }
        out
    }

    /// Whole slides are selected and not something on them.
    pub fn on_thumbs(&self) -> bool {
        self.focus == Focus::Slides
    }

    /// Per cent of the size on paper, or as large as fits.
    pub fn set_zoom(&mut self, percent: Option<i32>) {
        self.view.zoom = percent.map(|p| p.clamp(10, 400));
        self.touched = true;
        self.follow = true;
        self.mark(self.frame.body);
    }

    // ---- Commands ----

    /// Run a menu, toolbar or key action.
    pub fn act(&mut self, act: &str) -> Result<()> {
        self.close_popup();
        self.touched = true;
        self.notice.clear();
        if let Some(name) = act.strip_prefix("ui:") {
            return self.ui(name);
        }
        let (id, mut params) = menu::parse(act);
        if self.on_thumbs() && matches!(id, "edit.delete" | "edit.selectAll") {
            params["scope"] = json!("slides");
        }
        let id = if self.on_thumbs() && id == "edit.duplicate" { "slide.duplicate" } else { id };
        self.command(id, &params)
    }

    /// Run an engine command and take care of what it asks of the window.
    pub fn command(&mut self, id: &str, params: &Json) -> Result<()> {
        self.touched = true;
        self.follow = true;
        let done = self.s.execute(id, params);
        self.after(done)
    }

    /// Say what went wrong and answer the engine's requests.
    pub fn after(&mut self, done: deckcraft_engine::Result<Json>) -> Result<()> {
        if let Err(e) = done {
            self.say(&told(&e));
        }
        self.touched = true;
        for request in std::mem::take(&mut self.s.ui_requests) {
            match request {
                UiRequest::StartShow { from } => self.start_show(from, from == 0)?,
                UiRequest::Dialog { id, .. } => self.dialog(&id),
                UiRequest::Message { text } => self.say(&text),
                UiRequest::Pane { .. } | UiRequest::PickFile { .. } | UiRequest::Media { .. } => {
                    self.say("This needs the desktop version of DeckCraft");
                }
            }
        }
        Ok(())
    }

    fn dialog(&mut self, name: &str) {
        match dialogs::build(&mut self.s, name) {
            Some(form) => self.show(form),
            None if name == "chartData" && dialogs::chosen(&self.s).is_some() => self.say("This chart has too many series to edit here"),
            None => self.say(dialogs::needs(name)),
        }
    }

    fn ui(&mut self, name: &str) -> Result<()> {
        if let Some(tool) = name.strip_prefix("tool ") {
            let preset = if tool == "arrow" { "straightConnector1" } else { tool };
            return self.take_tool(ToolKind::Shape { preset: preset.into() });
        }
        match name {
            "new" => {
                if let Err(e) = blank(&mut self.s) {
                    self.fail(&told(&e));
                }
                self.sorter = false;
                self.arrange();
            }
            "open" => self.file_dialog("open"),
            "saveAs" => self.file_dialog("saveAs"),
            "pdf" => self.file_dialog("pdf"),
            "png" => self.file_dialog("png"),
            "picture" => self.file_dialog("picture"),
            "reuse" => self.file_dialog("reuse"),
            "template" | "outlineOut" | "outlineIn" | "album" | "backgroundPicture" => self.file_dialog(match name {
                "template" => "template",
                "outlineOut" => "outlineOut",
                "outlineIn" => "outlineIn",
                "album" => "album",
                _ => "backgroundPicture",
            }),
            "connect" => return self.connect(),
            "save" => self.save(),
            "close" | "exit" => {
                self.then = if name == "exit" { Then::Exit } else { Then::Close };
                self.leave();
            }
            "window" => {
                let n = self.s.documents().len();
                self.s.set_active((self.s.active_index().unwrap_or(0) + 1) % n.max(1));
                self.arrange();
            }
            "cut" | "copy" => return self.copy(name == "cut"),
            "paste" => return self.paste(),
            "menu" => self.open_menu(0),
            "drawMenu" => self.draw_menu(),
            "context" => {
                let at = if self.on_thumbs() { self.frame.pane } else { self.marks.extent().cut(self.frame.slide) };
                let at = if at.empty() { self.frame.slide } else { at };
                self.context(at.x + at.w / 2, at.y + at.h / 2);
            }
            "next" => return self.next_part(),
            "normal" | "sorter" | "master" => return self.turn_view(name),
            "pane" | "notes" => {
                let on = if name == "pane" { &mut self.with_pane } else { &mut self.with_notes };
                *on = !*on;
                if self.s.active().is_some_and(|d| d.selection.text.as_ref().is_some_and(|t| t.notes)) {
                    self.command("text.exit", &json!({}))?;
                }
                self.arrange();
            }
            "painter" => {
                if self.s.painter.take().is_none() {
                    return self.command("format.painter", &json!({"on": true}));
                }
            }
            "select" => return self.take_tool(ToolKind::Select),
            "textBox" => return self.take_tool(ToolKind::TextBox),
            "shadow" => {
                let on = dialogs::chosen(&self.s).is_some_and(|s| s.effects.as_ref().is_some_and(|e| e.outer_shadow.is_some()));
                return self.command("shape.effects", &json!({"shadow": if on { "none" } else { "outer" }}));
            }
            "merge" => {
                let Some((id, from, to)) = self.s.active().and_then(|d| d.selection.cells) else {
                    self.say("Mark the cells to merge first");
                    return Ok(());
                };
                let ends = |a: usize, b: usize| (a.min(b), a.max(b));
                let ((top, bottom), (left, right)) = (ends(from.0, to.0), ends(from.1, to.1));
                return self.command("table.merge", &json!({"id": id, "from": [top, left], "to": [bottom, right]}));
            }
            "zoom" | "zoomList" => self.drop("zoomList"),
            "fontList" | "sizeList" | "weightList" | "dashList" | "arrowList" | "fillList" | "lineList" | "colorList" => self.drop(name),
            "spelling" => {
                let found = self.s.execute("review.dictionary", &json!({})).unwrap_or_default();
                if found["available"] == true {
                    self.spelling();
                } else {
                    self.say("No spelling dictionary. Install hunspell-id or hunspell-en");
                }
            }
            _ => self.dialog(name),
        }
        Ok(())
    }

    /// Join two marked shapes with a line that stays on them.
    fn connect(&mut self) -> Result<()> {
        let marked = self.s.active().map(|d| d.selection.shapes.clone()).unwrap_or_default();
        let [from, to] = marked[..] else {
            self.say("Select two objects first");
            return Ok(());
        };
        self.command("shape.connect", &json!({"from": from.0, "to": to.0}))
    }

    fn turn_view(&mut self, name: &str) -> Result<()> {
        let master = !self.on_slides();
        self.sorter = name == "sorter";
        self.pane_at = 0;
        if master != (name == "master") {
            self.command(if master { "view.closeMaster" } else { "view.slideMaster" }, &json!({}))?;
        } else if name != "master" && self.s.active().is_some_and(|d| !d.selection.shapes.is_empty() || d.selection.text.is_some()) {
            self.command("edit.deselect", &json!({}))?;
        }
        self.arrange();
        Ok(())
    }

    /// Draw with a tool, or put it down when it is taken a second time.
    fn take_tool(&mut self, kind: ToolKind) -> Result<()> {
        if self.sorter {
            self.turn_view("normal")?;
        }
        let kind = if self.s.tool.kind == kind { ToolKind::Select } else { kind };
        if kind != ToolKind::Select {
            self.say("Drag on the slide to draw");
        }
        self.s.set_tool(kind);
        self.focus = Focus::Slide;
        Ok(())
    }

    /// Whether a toolbar button's tool is in hand.
    pub fn tool_down(&self, act: &str) -> bool {
        match (&self.s.tool.kind, act.strip_prefix("ui:")) {
            (ToolKind::Select, Some("select")) | (ToolKind::TextBox, Some("textBox")) => true,
            (ToolKind::Shape { preset }, Some(act)) => {
                act.strip_prefix("tool ").is_some_and(|t| t == preset || t == "arrow" && preset == "straightConnector1")
            }
            _ => false,
        }
    }

    // ---- Clipboard ----

    fn copy(&mut self, cut: bool) -> Result<()> {
        let mut params = json!({});
        if self.on_thumbs() {
            params["scope"] = json!("slides");
        }
        match self.s.execute(if cut { "edit.cut" } else { "edit.copy" }, &params) {
            // Objects without text take the clipboard too, so that pasting gives them.
            Ok(v) => self.win.offer(v["text"].as_str().unwrap_or_default().to_owned())?,
            Err(e) => self.say(&told(&e)),
        }
        self.follow = true;
        Ok(())
    }

    fn paste(&mut self) -> Result<()> {
        if self.win.offered().is_none() {
            return self.win.ask_clipboard();
        }
        let params = if self.on_thumbs() { json!({"scope": "slides"}) } else { json!({}) };
        self.command("edit.paste", &params)
    }

    pub fn paste_text(&mut self, text: &str) -> Result<()> {
        self.touched = true;
        if let Some(files) = &mut self.files {
            files.text(text);
            let r = files.r;
            self.mark(r);
        } else if self.form.is_some() {
            let window = self.c.bounds();
            for c in text.lines().next().unwrap_or_default().chars().filter(|c| !c.is_control()) {
                if let Some(form) = &mut self.form {
                    form.key(0, Some(c), window);
                }
            }
            let r = self.form.as_ref().map(Form::extent).unwrap_or_default();
            self.mark(r);
        } else {
            return self.command("edit.paste", &json!({"text": text.replace('\r', "")}));
        }
        Ok(())
    }

    // ---- Files ----

    pub fn show(&mut self, mut form: Form) {
        self.hide();
        form.place(self.c.bounds());
        self.mark(form.r);
        self.form = Some(form);
    }

    pub fn hide(&mut self) {
        if let Some(form) = self.form.take() {
            self.mark(form.extent());
        }
        if let Some(files) = self.files.take() {
            self.mark(files.r);
        }
    }

    /// Say in a box of its own that something did not work.
    pub fn fail(&mut self, text: &str) {
        self.then = Then::Stay;
        self.tell(tr(text));
    }

    /// Say something in a box of its own, in lines that fit it.
    fn tell(&mut self, text: &str) {
        let words = text.split_whitespace();
        let mut lines: Vec<String> = vec![String::new()];
        for word in words {
            let line = lines.last().map(|l| format!("{l} {word}")).unwrap_or_default();
            if fonts().width(fonts::UI, &line) > 400 {
                lines.push(word.to_owned());
            } else if let Some(last) = lines.last_mut() {
                line.trim_start().clone_into(last);
            }
        }
        self.ask("message", &lines, &["OK"]);
    }

    fn ask(&mut self, name: &'static str, lines: &[String], buttons: &[&'static str]) {
        self.show(Form::new(name, TITLE, lines.iter().map(Field::note).collect(), buttons));
    }

    fn path(&self) -> Option<PathBuf> {
        self.s.active().and_then(|d| d.path.as_ref()).map(PathBuf::from)
    }

    fn file_dialog(&mut self, name: &'static str) {
        let path = self.path();
        let stem = path.as_deref().and_then(Path::file_stem).map_or_else(|| self.name(), |s| s.to_string_lossy().into_owned());
        let slide = self.s.active().map_or(0, |d| d.selection.slide) + 1;
        let suggested = match name {
            "saveAs" => match path.as_deref().filter(|p| writable(p)).and_then(Path::file_name) {
                Some(n) => n.to_string_lossy().into_owned(),
                None => stem + ".pptx",
            },
            "pdf" => stem + ".pdf",
            "png" => format!("{stem}-{slide}.png"),
            "template" => stem + ".potx",
            "outlineOut" => stem + ".rtf",
            _ => String::new(),
        };
        self.hide();
        let mut files = Files::new(name, &self.dir, &suggested, path.as_deref());
        files.place(self.c.bounds());
        self.mark(files.r);
        self.files = Some(files);
    }

    fn open(&mut self, path: &Path) {
        let Some(text) = path.to_str() else { return self.fail("That file name is not valid text") };
        // An untouched new presentation makes way for the opened one.
        let unused = self.s.active().filter(|d| self.s.documents().len() == 1 && d.path.is_none() && !d.is_dirty() && d.history.undo.is_empty());
        let unused = unused.map(|d| d.uid);
        match self.s.execute("file.open", &json!({"path": text})) {
            Ok(_) => {
                if let Some(i) = unused.and_then(|uid| self.s.documents().iter().position(|d| d.uid == uid)) {
                    self.s.close_document(i);
                }
                self.hide();
                self.view.zoom = None;
                self.s.ui_requests.clear();
                self.arrange();
            }
            Err(e) => self.fail(&told(&e)),
        }
    }

    fn save(&mut self) {
        match self.path().filter(|p| writable(p)) {
            Some(path) => self.write("saveAs", &path),
            None => self.file_dialog("saveAs"),
        }
    }

    /// Save or export to `path`, then go on closing if that is why it was saved.
    fn write(&mut self, name: &str, path: &Path) {
        let Some(text) = path.to_str() else { return self.fail("That file name is not valid text") };
        let slide = self.s.active().map_or(0, |d| d.selection.slide);
        let done = match name {
            "saveAs" => self.s.execute("file.saveAs", &json!({"path": text})),
            "png" => self.s.execute("file.export", &json!({"path": text, "format": "png", "slide": slide, "scale": 2})),
            "template" => self.s.execute("file.saveTemplate", &json!({"path": text})),
            "outlineOut" => self.s.execute("file.export", &json!({"path": text, "format": "rtf"})),
            _ => self.s.execute("file.export", &json!({"path": text, "format": "pdf", "dpi": PDF_DPI})),
        };
        let done = match done {
            Ok(d) => d,
            Err(e) => return self.fail(&told(&e)),
        };
        self.hide();
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.say(&fill(tr("{0} saved"), &[&file]));
        if name == "saveAs" {
            let lost: Vec<&str> = done["notKept"].as_array().into_iter().flatten().filter_map(Json::as_str).map(tr).collect();
            let lost = lost.join("; ");
            // Said once, not at every save.
            if self.then == Then::Stay && !lost.is_empty() && lost != self.lost {
                self.tell(&fill(tr("{0} saved, but this format does not hold everything as it is: {1}. Save as .pptx to keep it."), &[&file, &lost]));
            }
            self.lost = lost;
            self.finish();
        }
    }

    fn take_outline(&mut self, path: &Path) {
        // A text outline is small; anything larger is not one.
        let text = std::fs::metadata(path).ok().filter(|m| m.len() <= 4 << 20).and_then(|_| std::fs::read(path).ok());
        let Some(text) = text else { return self.fail("The outline cannot be read") };
        let markdown = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"));
        let p = json!({"text": String::from_utf8_lossy(&text), "markdown": markdown});
        match self.s.execute("slide.fromOutline", &p) {
            Ok(_) => self.follow = true,
            Err(e) => self.fail(&told(&e)),
        }
    }

    /// A photo album of the pictures beside the chosen one, in the order of their names.
    fn take_album(&mut self, path: &Path) {
        let picture = |p: &Path| p.extension().and_then(|e| e.to_str()).is_some_and(|e| dialogs::PICTURES.iter().any(|k| k.eq_ignore_ascii_case(e)));
        let folder = path.parent().and_then(|d| std::fs::read_dir(d).ok());
        let mut found: Vec<PathBuf> =
            folder.into_iter().flatten().filter_map(|e| Some(e.ok()?.path())).filter(|p| p.is_file() && picture(p)).collect();
        found.sort();
        // As many as the Pi can hold.
        let all = found.len();
        found.truncate(ALBUM);
        let pictures: Vec<Json> = found.iter().map(|p| json!({"path": p})).collect();
        match self.s.execute("insert.photoAlbum", &json!({"pictures": pictures, "captions": false})) {
            Ok(_) => {
                self.arrange();
                if all > ALBUM {
                    self.say(&fill(tr("Only the first {0} pictures were taken"), &[&ALBUM.to_string()]));
                }
            }
            Err(e) => self.fail(&told(&e)),
        }
    }

    fn take_background(&mut self, path: &Path) {
        let data = std::fs::metadata(path).ok().filter(|m| m.len() <= 32 << 20).and_then(|_| std::fs::read(path).ok());
        let Some(data) = data else { return self.fail("The picture cannot be read") };
        match self.s.execute("design.background", &json!({"picture": crate::tools::base64(&data)})) {
            Ok(_) => self.follow = true,
            Err(e) => self.fail(&told(&e)),
        }
    }

    /// Ask about unsaved changes, or close.
    fn leave(&mut self) {
        let dirty = |d: &DocState| d.is_dirty();
        if self.then == Then::Exit
            && !self.s.active().is_some_and(dirty)
            && let Some(i) = self.s.documents().iter().position(dirty)
        {
            self.s.set_active(i);
            self.arrange();
        }
        if self.s.active().is_some_and(dirty) {
            let lines = [fill(tr("Save the changes to {0}?"), &[&self.name()])];
            self.ask("unsaved", &lines, &["Save", "Don't Save", "Cancel"]);
        } else {
            self.finish();
        }
    }

    /// The presentation is safe: do what was waiting for that.
    fn finish(&mut self) {
        match std::mem::take(&mut self.then) {
            Then::Stay => {}
            Then::Close => {
                if let Some(i) = self.s.active_index() {
                    self.s.close_document(i);
                }
                if self.s.documents().is_empty()
                    && let Err(e) = blank(&mut self.s)
                {
                    self.fail(&told(&e));
                }
                self.arrange();
            }
            Then::Exit if self.s.documents().iter().any(DocState::is_dirty) => {
                self.then = Then::Exit;
                self.leave();
            }
            Then::Exit => self.quit = true,
        }
    }

    pub fn name(&self) -> String {
        self.s.active().map(title).unwrap_or_default()
    }

    fn print(&mut self, form: &Form) -> std::result::Result<(), String> {
        let found = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("lp").is_file()));
        if !found {
            return Err("No lp program. Install cups-client, or use Export PDF".into());
        }
        let copies = form.num("copies")?;
        if !(1.0..=99.0).contains(&copies) {
            return Err(fill(tr("Enter {0} to {1}"), &["1", "99"]));
        }
        let (layout, each) = dialogs::value_of(&dialogs::PRINTS, &form.get("what")).and_then(|v| v.split_once(' ')).unwrap_or(("slides", "1"));
        let mut params = json!({"format": "pdf", "dpi": PDF_DPI, "layout": layout, "perPage": each.parse::<u32>().unwrap_or(1), "paper": dialogs::value_of(&dialogs::PAPERS, &form.get("page"))});
        match form.get("range").as_str() {
            "Current Slide" => params["slides"] = json!([self.s.active().map_or(0, |d| d.selection.slide)]),
            "Slides:" => params["slides"] = json!(form.get("slides")),
            _ => {}
        }
        // A new private folder, so nobody can plant a link at the file's name.
        let version = self.s.active().map_or(0, |d| d.revision);
        let dir = std::env::temp_dir().join(format!("deckcraft-lite-{}-{version}", std::process::id()));
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        let file = dir.join("print.pdf");
        params["path"] = json!(file);
        let sent = self.s.execute("file.export", &params).map_err(|e| told(&e)).and_then(|_| {
            let run = std::process::Command::new("lp").arg("-n").arg(form::number(copies.floor())).arg("--").arg(&file).output();
            let out = run.map_err(|e| e.to_string())?;
            let problem = String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("Printing failed").to_owned();
            if out.status.success() { Ok(()) } else { Err(problem) }
        });
        let _ = std::fs::remove_dir_all(&dir);
        sent
    }

    // ---- Dialogs ----

    pub fn reply(&mut self, reply: Reply) -> Result<()> {
        let Some(mut form) = self.form.take() else { return Ok(()) };
        self.mark(form.extent());
        let button = match reply {
            Reply::Stay => {
                self.form = Some(form);
                return Ok(());
            }
            Reply::Press(b) => b,
            Reply::Cancel => {
                self.then = Then::Stay;
                self.touched = true;
                return Ok(());
            }
            Reply::Pick(id) => {
                picked(&mut form, id);
                // Another line of the order shows its own settings.
                if form.name == "animation"
                    && id == "order"
                    && let Some(next) = dialogs::animation_at(&mut self.s, form.at("order"))
                {
                    self.show(next);
                    return Ok(());
                }
                self.form = Some(form);
                return Ok(());
            }
            Reply::Open(_) => 0,
        };
        self.touched = true;
        self.answer(form, button)
    }

    /// Do what a dialog's button says. The dialog stays open when that fails.
    fn answer(&mut self, form: Form, button: usize) -> Result<()> {
        match (form.name, button) {
            ("message", _) => {}
            ("unsaved", 0) => self.save(),
            ("unsaved", 1) => {
                // Give up this presentation, then look at the others.
                if let Some(d) = self.s.active_mut() {
                    d.saved_doc = d.doc.clone();
                }
                self.finish();
            }
            ("print", 0) => match self.print(&form) {
                Ok(()) => self.say("Sent to the printer"),
                Err(e) => self.keep(form, &e),
            },
            ("design", 1) => self.file_dialog("theme"),
            ("find", 0) | ("replace", 0..=2) => self.find(form, button),
            ("spelling", 0..=2) => self.respell(form, button),
            ("reuse", 0 | 1) => {
                let mut params = json!({"path": self.source, "keepFormatting": form.on("keep")});
                if button == 0 {
                    params["slides"] = json!([form.at("list")]);
                }
                match self.s.execute("slide.reuse", &params) {
                    // One slide after another can be taken.
                    Ok(_) if button == 0 => self.keep(form, "Inserted"),
                    Ok(_) => {}
                    Err(e) => self.keep(form, &told(&e)),
                }
                self.follow = true;
            }
            ("shapes", 0) => {
                let shape = answers::shape_named(&form.get("group"), &form.get("list")).unwrap_or("rect");
                return match shape.strip_prefix("button ") {
                    Some(kind) => self.command("insert.actionButton", &json!({"kind": kind})),
                    None => self.take_tool(ToolKind::Shape { preset: shape.into() }),
                };
            }
            (name, b) if b == last(name) => self.then = Then::Stay,
            ("customShows", 2) => {
                let typed = form.get("name");
                let name = if typed.is_empty() { form.get("list") } else { typed };
                return self.start_custom(&name);
            }
            _ => return self.submit(form, button),
        }
        Ok(())
    }

    /// Put a dialog back with a message.
    fn keep(&mut self, form: Form, text: &str) {
        self.mark(form.r);
        self.form = Some(form);
        self.say(text);
    }

    fn submit(&mut self, form: Form, button: usize) -> Result<()> {
        let steps = match answers::submit(&self.s, &form, button) {
            Ok(steps) => steps,
            Err(e) => {
                self.keep(form, &e);
                return Ok(());
            }
        };
        self.follow = true;
        match execute(&mut self.s, &steps) {
            Ok(_) => match form.name {
                "symbol" => self.form = Some(form),
                // The numbers it came with are samples.
                "chart" => self.dialog("chartData"),
                "table" => {
                    if let Some(id) = dialogs::chosen(&self.s).map(|s| s.id) {
                        let done = self.s.execute("text.edit", &json!({"id": id, "cell": [0, 0]}));
                        return self.after(done);
                    }
                }
                // The order of the animations is changed step by step.
                "animation" if button > 0 => {
                    let to = steps.first().and_then(|s| s.1["to"].as_u64());
                    let next = match to {
                        Some(to) => dialogs::animation_at(&mut self.s, to as usize),
                        None => dialogs::build(&mut self.s, "animation"),
                    };
                    if let Some(next) = next {
                        self.show(next);
                    }
                }
                _ => {}
            },
            Err(e) => self.keep(form, &told(&e)),
        }
        self.after(Ok(Json::Null))
    }

    fn spelling(&mut self) {
        match dialogs::spelling(&mut self.s, &self.ignored) {
            Some((form, hit)) => {
                // Show the word in its place, behind the dialog.
                let _ = self.s.execute("slide.go", &json!({"index": hit["slide"]}));
                let mut at = json!({"id": hit["shape"]});
                if hit["row"].is_u64() {
                    at["cell"] = json!([hit["row"], hit["col"]]);
                }
                let _ = self.s.execute("text.edit", &at);
                let _ = self.s.execute("text.select", &json!({"anchor": [hit["para"], hit["start"]], "caret": [hit["para"], hit["end"]]}));
                self.misspelt = hit;
                self.sorter = false;
                self.show(form);
            }
            None => {
                self.hide();
                self.say("Spelling check complete");
            }
        }
        self.follow = true;
        self.touched = true;
    }

    fn respell(&mut self, form: Form, button: usize) {
        let word = form.get("from");
        let done = match button {
            0 => {
                let mut p = json!({"word": word, "to": form.get("word")});
                for key in ["shape", "para", "start", "row", "col"].iter().filter(|k| !self.misspelt[**k].is_null()) {
                    p[*key] = self.misspelt[*key].clone();
                }
                self.s.execute("review.spellingChange", &p)
            }
            1 => {
                self.ignored.push(word);
                Ok(Json::Null)
            }
            _ => self.s.execute("review.addToDictionary", &json!({"word": word})),
        };
        match done {
            Ok(_) => self.spelling(),
            Err(e) => self.keep(form, &told(&e)),
        }
    }

    fn find(&mut self, form: Form, button: usize) {
        // Spaces count here, so read the fields as typed.
        let raw = |id: &str| form.fields.iter().find(|f| f.id == id).map(|f| f.text.clone()).unwrap_or_default();
        if raw("text").is_empty() {
            return self.keep(form, "Type the text to find");
        }
        let params = json!({"text": raw("text"), "matchCase": form.on("case"), "wholeWords": form.on("whole")});
        let mut message = String::new();
        if button > 0 {
            let mut p = params.clone();
            p["with"] = json!(raw("with"));
            let current = self.found_here(&params);
            if button == 1 {
                p["at"] = current.clone().unwrap_or_default();
            }
            if button == 2 || current.is_some() {
                match self.s.execute("text.replace", &p) {
                    Ok(v) => message = fill(tr("{0} replaced"), &[&v["replaced"].to_string()]),
                    Err(e) => return self.keep(form, &told(&e)),
                }
            }
        }
        if button < 2 {
            message = if self.find_next(&params) { String::new() } else { tr("The text was not found").to_owned() };
        }
        self.follow = true;
        self.keep(form, &message);
        self.dodge();
    }

    /// The place of the marked text among those found.
    fn found_here(&mut self, params: &Json) -> Option<Json> {
        let d = self.s.active()?;
        let (slide, t) = (d.selection.slide, d.selection.text.clone().filter(|t| t.is_range())?);
        let (a, b) = t.ordered();
        let all = self.s.execute("text.find", params).ok()?;
        let here = |m: &&Json| {
            m["slide"] == slide
                && (m["shape"] == json!(t.shape) || m["shape"].is_null() && t.notes)
                && m["cell"].as_array().map(|c| (c[0].as_u64(), c[1].as_u64())) == t.cell.map(|c| (Some(c.0 as u64), Some(c.1 as u64)))
                && (&m["para"], &m["start"], &m["end"]) == (&json!(a.0), &json!(a.1), &json!(b.1))
        };
        all.as_array()?.iter().find(here).cloned()
    }

    /// Mark the next place of a text after the marked one, starting over at the end.
    fn find_next(&mut self, params: &Json) -> bool {
        let all = self.s.execute("text.find", params).unwrap_or_default();
        let Some(all) = all.as_array().filter(|a| !a.is_empty()) else { return false };
        let now = self.found_here(params);
        let slide = self.s.active().map_or(0, |d| d.selection.slide) as u64;
        let at = match now {
            Some(now) => (all.iter().position(|m| *m == now).unwrap_or(0) + 1) % all.len(),
            None => all.iter().position(|m| m["slide"].as_u64() >= Some(slide)).unwrap_or(0),
        };
        let hit = &all[at];
        let mut edit = json!({});
        if hit["shape"].is_null() {
            edit["notes"] = json!(true);
        } else {
            edit["id"] = hit["shape"].clone();
        }
        if hit["cell"].is_array() {
            edit["cell"] = hit["cell"].clone();
        }
        self.sorter = false;
        let steps = [
            ("slide.go", json!({"index": hit["slide"]})),
            ("text.edit", edit),
            ("text.select", json!({"anchor": [hit["para"], hit["start"]], "caret": [hit["para"], hit["end"]]})),
        ];
        steps.iter().all(|(id, p)| self.s.execute(id, p).is_ok())
    }

    /// Move the dialog off the text that was found.
    fn dodge(&mut self) {
        self.touched = true;
        let shape = dialogs::chosen(&self.s).map(|s| s.id);
        let Some(top) = shape.and_then(|id| self.view.place_of(self.s.active()?, id)) else { return };
        let area = self.frame.slide;
        let Some(form) = &mut self.form else { return };
        let old = form.r;
        if !old.cut(top).empty() {
            let low = top.y + top.h / 2 > area.y + area.h / 2;
            form.shift_to(if low { area.y } else { self.c.h - old.h });
            let new = form.r;
            self.mark(old);
            self.mark(new);
        }
    }

    /// What a key or click did to the file dialog.
    pub fn choose_file(&mut self, chosen: Chosen) -> Result<()> {
        let Some(name) = self.files.as_ref().map(|f| f.name) else { return Ok(()) };
        let path = match chosen {
            Chosen::Nothing => {
                self.mark(self.files.as_ref().map(|f| f.r).unwrap_or_default());
                return Ok(());
            }
            Chosen::Cancel => {
                self.then = Then::Stay;
                self.hide();
                return Ok(());
            }
            Chosen::File(path) => path,
        };
        self.hide();
        self.touched = true;
        if let Some(dir) = path.parent() {
            self.dir = dir.to_path_buf();
        }
        match name {
            "open" => self.open(&path),
            "saveAs" | "pdf" | "png" | "template" | "outlineOut" => self.write(name, &path),
            "outlineIn" => self.take_outline(&path),
            "album" => self.take_album(&path),
            "backgroundPicture" => self.take_background(&path),
            "reuse" => match self.s.execute("slide.reuseList", &json!({"path": path})) {
                Ok(v) => {
                    let title = |s: &Json| format!("{}. {}", s["index"].as_u64().unwrap_or(0) + 1, s["title"].as_str().unwrap_or_default());
                    let titles = v["slides"].as_array().into_iter().flatten().map(title).collect();
                    self.source = path;
                    self.show(dialogs::reuse(titles));
                }
                Err(e) => self.fail(&told(&e)),
            },
            _ => {
                let id = if name == "theme" { "design.browseTheme" } else { "insert.picture" };
                match self.s.execute(id, &json!({"path": path})) {
                    Ok(_) => self.follow = true,
                    Err(e) => self.fail(&told(&e)),
                }
            }
        }
        Ok(())
    }

    /// Give the pointer the shape that goes with what is under it.
    pub fn point(&mut self, x: i32, y: i32) -> Result<()> {
        let f = self.frame;
        let shape = if self.form.is_some() || self.files.is_some() || self.popup.is_some() {
            Pointer::Arrow
        } else if f.slide.has(x, y) {
            view::shape_at(&self.s, &self.view, (x, y))
        } else if f.notes.has(x, y) || f.pane.has(x, y) && !self.on_tiles() && self.on_slides() {
            Pointer::Text
        } else {
            Pointer::Arrow
        };
        self.win.point(shape)
    }
}

/// A presentation's name. An unsaved one has a name of the engine's.
pub(crate) fn title(d: &DocState) -> String {
    let title = d.title();
    match title.strip_prefix("Presentation") {
        Some(n) if d.path.is_none() => format!("{}{n}", tr("Presentation")),
        _ => title,
    }
}

/// Scroll as little as needed to have the row at `y` in a pane of height `h`.
fn shift(at: i32, y: i32, h: i32, all: i32) -> i32 {
    let row = crate::panes::ROW_H + 4;
    at.max(y + row - h).min(y - 4).clamp(0, (all - h).max(0))
}

/// A list took a new value: fill the fields that go with it.
fn picked(form: &mut Form, id: &str) {
    let value = form.get(id);
    match (form.name, id) {
        ("shapes" | "changeShape", "group") => {
            let table = dialogs::SHAPES.iter().find(|g| g.0 == value).map(|g| dialogs::names(g.1)).unwrap_or_default();
            if let Some(f) = form.field("list") {
                f.list.items = table;
                (f.list.sel, f.list.top) = (Some(0), 0);
            }
        }
        ("spelling", "list") => {
            if let Some(f) = form.field("word") {
                f.set(value);
            }
        }
        ("pageSetup", "page") => {
            let size = dialogs::value_of(&dialogs::PAGES, &value).and_then(|v| v.split_once('x'));
            for (id, v) in size.map(|(w, h)| [("w", w), ("h", h)]).into_iter().flatten() {
                if let Some(f) = form.field(id) {
                    f.set(form::number(v.parse::<f64>().unwrap_or(720.0) / dialogs::PT_PER_CM));
                }
            }
        }
        _ => {}
    }
}

/// The button that closes a dialog without doing anything.
fn last(name: &str) -> usize {
    match name {
        "replace" | "spelling" | "animation" | "customShows" | "comments" => 3,
        "guides" | "autocorrect" | "diagramChange" | "background" | "design" | "headerFooter" | "transition" | "link" | "pictureFormat" | "reuse"
        | "unsaved" => 2,
        "keys" | "about" => 0,
        _ => 1,
    }
}

/// The engine can write this kind of file.
fn writable(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| dialogs::SAVES.iter().any(|s| s.eq_ignore_ascii_case(e)))
}

#[cfg(test)]
mod tests {
    use super::{ALT, CTRL, KEYS, SHIFT, blank, execute, shortcut, shortcuts};
    use deckcraft_engine::Session;
    use serde_json::json;

    #[test]
    fn every_key_leads_to_something_that_exists() {
        assert_eq!(shortcut("Ctrl+Shift+G"), (CTRL | SHIFT, "G".into()));
        assert_eq!(shortcut("Alt+F4"), (ALT, "F4".into()));
        assert_eq!(shortcuts().len(), KEYS.len());
        for act in shortcuts().values().filter(|a| !a.starts_with("ui:")) {
            assert!(deckcraft_engine::find_command(act).is_some(), "{act}");
        }
    }

    #[test]
    fn a_new_presentation_keeps_its_size_and_font_in_a_file() {
        let mut s = Session::new();
        blank(&mut s).expect("a presentation");
        assert!(!s.active().expect("open").is_dirty());
        s.execute("text.edit", &json!({"id": s.active().expect("open").doc.slides[0].shapes[0].id})).expect("a title");
        s.type_text("Rapat desa").expect("typed");
        let path = std::env::temp_dir().join(format!("deckcraft-lite-{}.pptx", std::process::id()));
        s.execute("file.saveAs", &json!({"path": path})).expect("saved");
        s.execute("file.open", &json!({"path": path})).expect("opened");
        std::fs::remove_file(path).expect("removed");
        let doc = s.active().expect("open").doc.clone();
        assert_eq!((doc.slide_size.width, doc.slide_size.height), (720.0, 540.0));
        assert_eq!(doc.masters[0].theme.fonts.minor.latin, "Arial");
        assert_eq!(doc.slides[0].title(), "Rapat desa");
    }

    #[test]
    fn what_the_file_menus_ask_of_the_engine_is_done() {
        // One white dot.
        const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR4nGP4DwQACfsD/fteaysAAAAASUVORK5CYII=";
        let dir = std::env::temp_dir().join(format!("deckcraft-lite-menus-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let mut s = Session::new();
        blank(&mut s).expect("a presentation");
        s.execute("slide.fromOutline", &json!({"text": "Satu\n\tisi\nDua", "markdown": false})).expect("outline");
        s.execute("design.background", &json!({"picture": DOT})).expect("background");
        for (command, params) in
            [("file.saveTemplate", json!({"path": dir.join("a.potx")})), ("file.export", json!({"path": dir.join("a.rtf"), "format": "rtf"}))]
        {
            s.execute(command, &params).expect(command);
        }
        assert!(std::fs::read_to_string(dir.join("a.rtf")).expect("written").contains("Dua"));
        s.execute("file.export", &json!({"path": dir.join("a.png"), "format": "png", "slide": 0})).expect("a picture");
        let before = s.active().expect("open").doc.slides.len();
        s.execute("insert.photoAlbum", &json!({"pictures": [{"path": dir.join("a.png")}], "captions": false})).expect("album");
        let slides = s.active().map_or(0, |d| d.doc.slides.len());
        std::fs::remove_dir_all(&dir).expect("removed");
        assert!(slides > before, "the album is added after the slides there were");
    }

    #[test]
    fn several_commands_are_one_undo_step() {
        for steps in 0..3 {
            let mut s = Session::new();
            blank(&mut s).expect("a presentation");
            for _ in 0..steps {
                s.execute("slide.new", &json!({})).expect("a slide");
            }
            s.execute("shape.insert", &json!({"preset": "rect", "rect": [10, 10, 50, 50]})).expect("a shape");
            let before = s.active().expect("open").doc.clone();
            execute(
                &mut s,
                &vec![("shape.fill", json!({"color": "#FF0000"})), ("shape.line", json!({"width": 4})), ("shape.rotate", json!({"deg": 20}))],
            )
            .expect("done");
            assert_ne!(*before, *s.active().expect("open").doc);
            s.execute("edit.undo", &json!({})).expect("undone");
            assert!(*before == *s.active().expect("open").doc, "after {steps}");
        }
    }
}
